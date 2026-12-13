//! Android 无提权 ICMP / UDP 探测（T21；architecture §3.5/§6.7）。
//!
//! 优先级：
//! 1. ICMP datagram ping socket（`SOCK_DGRAM/IPPROTO_ICMP`，内核 `ping_group_range`
//!    允许且套接字回环自测通过）；
//! 2. UDP + `IP_TTL` + `IP_RECVERR`（读取 ICMP Time Exceeded 错误队列，非 root）；
//! 3. 均不可用 → `method() == "unavailable"`，报告侧如实标注。
//!
//! 全部为 libc 套接字调用；**不 fork/exec 任何系统命令**（含 ping/traceroute）。

use std::mem::size_of;
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use libc::{c_int, c_void, sockaddr, sockaddr_in, sockaddr_storage, socklen_t, timeval};

const ICMP_ECHO_REQUEST: u8 = 8;
const ICMP_ECHO_REPLY: u8 = 0;
const ICMP_TIME_EXCEEDED: u8 = 11;
const ICMP_DEST_UNREACH: u8 = 3;
const RECV_BUFFER: usize = 1500;

/// 探测方式（决定 traceroute 报告 method 字段）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Method {
    /// ICMP datagram ping socket。
    Icmp,
    /// UDP + IP_RECVERR 兜底。
    Udp,
    /// 均不可用。
    Unavailable,
}

static METHOD: OnceLock<Method> = OnceLock::new();
static SEQUENCE: AtomicU16 = AtomicU16::new(0);

/// 探测方式字符串（traceroute 报告 method：icmp / udp / unavailable）。
pub(super) fn method() -> &'static str {
    match detect() {
        Method::Icmp => "icmp",
        Method::Udp => "udp",
        Method::Unavailable => "unavailable",
    }
}

fn detect() -> Method {
    *METHOD.get_or_init(|| {
        if icmp_selftest() {
            Method::Icmp
        } else if udp_selftest() {
            Method::Udp
        } else {
            Method::Unavailable
        }
    })
}

fn next_seq() -> u16 {
    SEQUENCE.fetch_add(1, Ordering::Relaxed)
}

/// 读取 `/proc/sys/net/ipv4/ping_group_range` 判断当前 gid 是否允许 ICMP datagram。
/// 只读文件（不是系统命令）；不可读时返回 None（继续用套接字自测）。
fn ping_group_allowed() -> Option<bool> {
    let text = std::fs::read_to_string("/proc/sys/net/ipv4/ping_group_range").ok()?;
    let mut parts = text.split_whitespace();
    let low: i64 = parts.next()?.parse().ok()?;
    let high: i64 = parts.next()?.parse().ok()?;
    let gid = unsafe { libc::getgid() } as i64;
    Some((low..=high).contains(&gid))
}

fn icmp_socket() -> Option<OwnedFd> {
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, libc::IPPROTO_ICMP) };
    if fd < 0 {
        None
    } else {
        Some(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

fn udp_socket() -> Option<OwnedFd> {
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, libc::IPPROTO_UDP) };
    if fd < 0 {
        None
    } else {
        Some(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

/// ICMP 可用性自测：向回环地址发一次 echo 并等待回复（400ms）。
fn icmp_selftest() -> bool {
    if ping_group_allowed() == Some(false) {
        return false;
    }
    let Some(socket) = icmp_socket() else {
        return false;
    };
    set_recv_timeout(socket.as_raw_fd(), Duration::from_millis(400));
    if send_echo(socket.as_raw_fd(), Ipv4Addr::LOCALHOST, next_seq()).is_err() {
        return false;
    }
    let mut buffer = [0u8; RECV_BUFFER];
    let (read, _) = recv_from(socket.as_raw_fd(), &mut buffer);
    read > 0 && buffer[0] == ICMP_ECHO_REPLY
}

/// UDP 兜底可用性：能创建并设置 IP_RECVERR 即可（非 root）。
fn udp_selftest() -> bool {
    let Some(socket) = udp_socket() else {
        return false;
    };
    set_recoverr(socket.as_raw_fd())
}

/// IPv4 ICMP echo（仅 ICMP 方式可用时；UDP 方式返回 None 由上层回退 TCP）。
pub(super) fn ping_v4(target: Ipv4Addr, timeout: Duration) -> Option<u64> {
    if detect() != Method::Icmp {
        return None;
    }
    let socket = icmp_socket()?;
    set_recv_timeout(socket.as_raw_fd(), timeout);
    let started = Instant::now();
    send_echo(socket.as_raw_fd(), target, next_seq()).ok()?;
    let mut buffer = [0u8; RECV_BUFFER];
    let (read, _) = recv_from(socket.as_raw_fd(), &mut buffer);
    if read <= 0 || buffer[0] != ICMP_ECHO_REPLY {
        return None;
    }
    Some(started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
}

/// 带 TTL 的 IPv4 探测（Tracert）：返回（响应地址, RTT 毫秒）。
pub(super) fn ping_v4_ttl(target: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(Ipv4Addr, u64)> {
    match detect() {
        Method::Icmp => {
            icmp_ttl_probe(target, ttl, timeout).or_else(|| udp_ttl_probe(target, ttl, timeout))
        }
        Method::Udp => udp_ttl_probe(target, ttl, timeout),
        Method::Unavailable => None,
    }
}

fn icmp_ttl_probe(target: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(Ipv4Addr, u64)> {
    let socket = icmp_socket()?;
    let fd = socket.as_raw_fd();
    set_ip_ttl(fd, ttl);
    if !set_recoverr(fd) {
        return None;
    }
    let started = Instant::now();
    send_echo(fd, target, next_seq()).ok()?;
    let deadline = started + timeout;
    let mut buffer = [0u8; RECV_BUFFER];
    for _ in 0..8 {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        if remaining.is_zero() {
            return None;
        }
        if !wait_for(fd, remaining) {
            return None;
        }
        let (read, source) = recv_from(fd, &mut buffer);
        if read > 0 && buffer[0] == ICMP_ECHO_REPLY {
            if let Some(address) = source {
                return Some((address, elapsed_ms(started)));
            }
        }
        if let Some(address) = read_error_queue(fd) {
            return Some((address, elapsed_ms(started)));
        }
    }
    None
}

fn udp_ttl_probe(target: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(Ipv4Addr, u64)> {
    let socket = udp_socket()?;
    let fd = socket.as_raw_fd();
    set_ip_ttl(fd, ttl);
    if !set_recoverr(fd) {
        return None;
    }
    let started = Instant::now();
    // 每跳使用递增目的端口，便于内核把错误关联到本次探测。
    let destination = sockaddr_in_for(target, 33_434u16 + u16::from(ttl));
    let payload = [0u8; 1];
    let sent = unsafe {
        libc::sendto(
            fd,
            payload.as_ptr() as *const c_void,
            payload.len(),
            0,
            &destination as *const _ as *const sockaddr,
            size_of::<sockaddr_in>() as socklen_t,
        )
    };
    if sent < 0 {
        return None;
    }
    let deadline = started + timeout;
    for _ in 0..8 {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        if remaining.is_zero() {
            return None;
        }
        if !wait_for(fd, remaining) {
            return None;
        }
        if let Some(address) = read_error_queue(fd) {
            return Some((address, elapsed_ms(started)));
        }
    }
    None
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

/// 等待套接字可读/出错；返回是否就绪。
fn wait_for(fd: RawFd, remaining: Duration) -> bool {
    let mut poll_fd = libc::pollfd {
        fd,
        events: libc::POLLIN | libc::POLLERR,
        revents: 0,
    };
    let millis = remaining.as_millis().clamp(1, i32::MAX as u128) as c_int;
    let ready = unsafe { libc::poll(&mut poll_fd, 1, millis) };
    ready > 0
}

/// 读取 IP_RECVERR 错误队列，返回 ICMP 错误来源地址（路由器或目标）。
fn read_error_queue(fd: RawFd) -> Option<Ipv4Addr> {
    let mut data = [0u8; 256];
    let mut control = [0u8; 512];
    let mut source: sockaddr_storage = unsafe { std::mem::zeroed() };
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr() as *mut c_void,
        iov_len: data.len(),
    };
    let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
    message.msg_name = &mut source as *mut _ as *mut c_void;
    message.msg_namelen = size_of::<sockaddr_storage>() as socklen_t;
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr() as *mut c_void;
    message.msg_controllen = control.len() as _;
    let read = unsafe { libc::recvmsg(fd, &mut message, libc::MSG_ERRQUEUE) };
    if read < 0 {
        return None;
    }
    let mut header = unsafe { libc::CMSG_FIRSTHDR(&message) };
    while !header.is_null() {
        let control_header = unsafe { &*header };
        if control_header.cmsg_level == libc::SOL_IP && control_header.cmsg_type == libc::IP_RECVERR
        {
            let extended = unsafe { &*(libc::CMSG_DATA(header) as *const libc::sock_extended_err) };
            if extended.ee_origin == libc::SO_EE_ORIGIN_ICMP
                && (extended.ee_type == ICMP_TIME_EXCEEDED || extended.ee_type == ICMP_DEST_UNREACH)
            {
                return address_from_storage(&source);
            }
        }
        header = unsafe { libc::CMSG_NXTHDR(&message, header) };
    }
    None
}

fn address_from_storage(storage: &sockaddr_storage) -> Option<Ipv4Addr> {
    if storage.ss_family as c_int != libc::AF_INET {
        return None;
    }
    let address = unsafe { &*(storage as *const sockaddr_storage as *const sockaddr_in) };
    Some(Ipv4Addr::from(address.sin_addr.s_addr.to_ne_bytes()))
}

fn send_echo(fd: RawFd, target: Ipv4Addr, sequence: u16) -> Result<(), ()> {
    let mut packet = [0u8; 16];
    packet[0] = ICMP_ECHO_REQUEST;
    packet[4] = (sequence >> 8) as u8;
    packet[5] = sequence as u8;
    let checksum = icmp_checksum(&packet);
    packet[2] = (checksum >> 8) as u8;
    packet[3] = checksum as u8;
    let destination = sockaddr_in_for(target, 0);
    let sent = unsafe {
        libc::sendto(
            fd,
            packet.as_ptr() as *const c_void,
            packet.len(),
            0,
            &destination as *const _ as *const sockaddr,
            size_of::<sockaddr_in>() as socklen_t,
        )
    };
    if sent < 0 {
        Err(())
    } else {
        Ok(())
    }
}

fn recv_from(fd: RawFd, buffer: &mut [u8]) -> (isize, Option<Ipv4Addr>) {
    let mut source: sockaddr_in = unsafe { std::mem::zeroed() };
    let mut length = size_of::<sockaddr_in>() as socklen_t;
    let read = unsafe {
        libc::recvfrom(
            fd,
            buffer.as_mut_ptr() as *mut c_void,
            buffer.len(),
            0,
            &mut source as *mut _ as *mut sockaddr,
            &mut length,
        )
    };
    if read > 0 && source.sin_family as c_int == libc::AF_INET {
        (
            read,
            Some(Ipv4Addr::from(source.sin_addr.s_addr.to_ne_bytes())),
        )
    } else {
        (read, None)
    }
}

fn sockaddr_in_for(address: Ipv4Addr, port: u16) -> sockaddr_in {
    sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: port.to_be(),
        sin_addr: libc::in_addr {
            s_addr: u32::from_ne_bytes(address.octets()),
        },
        sin_zero: [0; 8],
    }
}

fn set_recv_timeout(fd: RawFd, timeout: Duration) {
    let value = timeval {
        tv_sec: timeout.as_secs() as libc::time_t,
        tv_usec: timeout.subsec_micros() as libc::suseconds_t,
    };
    unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &value as *const _ as *const c_void,
            size_of::<timeval>() as socklen_t,
        );
    }
}

fn set_ip_ttl(fd: RawFd, ttl: u8) {
    let value: c_int = c_int::from(ttl);
    unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IP,
            libc::IP_TTL,
            &value as *const _ as *const c_void,
            size_of::<c_int>() as socklen_t,
        );
    }
}

fn set_recoverr(fd: RawFd) -> bool {
    let enabled: c_int = 1;
    let result = unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IP,
            libc::IP_RECVERR,
            &enabled as *const _ as *const c_void,
            size_of::<c_int>() as socklen_t,
        )
    };
    result == 0
}

fn icmp_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(2);
    for chunk in &mut chunks {
        sum += u32::from(u16::from_be_bytes([chunk[0], chunk[1]]));
    }
    if let Some(&last) = chunks.remainder().first() {
        sum += u32::from(last) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_of_zero_payload_is_all_ones() {
        // RFC 1071：全 0 数据的反码和为 0xFFFF。
        assert_eq!(icmp_checksum(&[0u8; 16]), 0xFFFF);
    }

    #[test]
    fn echoes_packet_round_trips_through_checksum() {
        let mut packet = [0u8; 8];
        packet[0] = ICMP_ECHO_REQUEST;
        packet[2] = (icmp_checksum(&packet) >> 8) as u8;
        packet[3] = icmp_checksum(&packet) as u8;
        // 校验和写入后整包校验和应为 0（无进位残留）。
        let mut sum: u32 = 0;
        for chunk in packet.chunks_exact(2) {
            sum += u32::from(u16::from_be_bytes([chunk[0], chunk[1]]));
        }
        while sum >> 16 != 0 {
            sum = (sum & 0xffff) + (sum >> 16);
        }
        assert_eq!(sum as u16, 0xFFFF);
    }

    #[test]
    fn method_is_one_of_contract_values() {
        assert!(["icmp", "udp", "unavailable"].contains(&method()));
    }

    #[test]
    fn sockaddr_keeps_network_byte_order() {
        let address = sockaddr_in_for(Ipv4Addr::new(127, 0, 0, 1), 0);
        assert_eq!(
            Ipv4Addr::from(address.sin_addr.s_addr.to_ne_bytes()),
            Ipv4Addr::new(127, 0, 0, 1)
        );
    }
}
