//! 最小 DNS 客户端（UDP 53，超时回退 TCP 53）：预检/解析/修复验证用，不调用系统命令。
//!
//! 实现 A/AAAA 记录解析与响应头校验（ID、QR、RCODE）；用于自研 tracert 的域名解析、
//! 延迟探测目标解析与修复后的 DNS 验证。禁止 float。

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use uuid::Uuid;

/// DNS 查询错误。
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DnsError {
    /// 查询构造非法（空域名/超长）。
    #[error("DNS 查询名非法: {0}")]
    InvalidName(String),
    /// 网络/超时错误。
    #[error("DNS 查询网络错误: {0}")]
    Network(String),
    /// 响应非法或 RCODE 非 0。
    #[error("DNS 响应错误: {0}")]
    BadResponse(String),
}

fn random_id() -> u16 {
    let bytes = Uuid::new_v4().into_bytes();
    u16::from_be_bytes([bytes[0], bytes[1]])
}

/// 构造 DNS A 查询报文。
pub fn build_query(id: u16, name: &str) -> Result<Vec<u8>, DnsError> {
    build_query_typed(id, name, 1)
}

/// 构造指定 QTYPE 的 DNS 查询报文（1=A、28=AAAA）。
pub fn build_query_typed(id: u16, name: &str, qtype: u16) -> Result<Vec<u8>, DnsError> {
    let trimmed = name.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return Err(DnsError::InvalidName("name 为空".to_string()));
    }
    let mut packet = Vec::with_capacity(64);
    packet.extend_from_slice(&id.to_be_bytes());
    packet.extend_from_slice(&[0x01, 0x00]); // RD=1
    packet.extend_from_slice(&[0x00, 0x01]); // QDCOUNT=1
    packet.extend_from_slice(&[0x00, 0x00]); // ANCOUNT
    packet.extend_from_slice(&[0x00, 0x00]); // NSCOUNT
    packet.extend_from_slice(&[0x00, 0x00]); // ARCOUNT
    for label in trimmed.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(DnsError::InvalidName(trimmed.to_string()));
        }
        packet.push(label.len() as u8);
        packet.extend_from_slice(label.as_bytes());
    }
    packet.push(0);
    packet.extend_from_slice(&qtype.to_be_bytes()); // QTYPE
    packet.extend_from_slice(&[0x00, 0x01]); // QCLASS=IN
    if packet.len() > 512 {
        return Err(DnsError::InvalidName(trimmed.to_string()));
    }
    Ok(packet)
}

/// 校验 DNS 响应：ID 匹配、QR=1、RCODE=0。
pub fn validate_response(bytes: &[u8], expected_id: u16) -> Result<(), DnsError> {
    if bytes.len() < 12 {
        return Err(DnsError::BadResponse("响应长度不足".to_string()));
    }
    let id = u16::from_be_bytes([bytes[0], bytes[1]]);
    if id != expected_id {
        return Err(DnsError::BadResponse("响应 ID 不匹配".to_string()));
    }
    let flags = u16::from_be_bytes([bytes[2], bytes[3]]);
    let is_response = flags & 0x8000 != 0;
    if !is_response {
        return Err(DnsError::BadResponse("不是响应报文".to_string()));
    }
    let rcode = flags & 0x000F;
    if rcode != 0 {
        return Err(DnsError::BadResponse(format!("RCODE={rcode}")));
    }
    let question_count = u16::from_be_bytes([bytes[4], bytes[5]]);
    if question_count == 0 {
        return Err(DnsError::BadResponse("缺少问题区".to_string()));
    }
    Ok(())
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, DnsError> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| DnsError::BadResponse("报文截断".to_string()))?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

/// 跳过一个 DNS 名字（支持压缩指针），返回名字之后的偏移。
fn skip_name(bytes: &[u8], mut offset: usize) -> Result<usize, DnsError> {
    loop {
        let length = *bytes
            .get(offset)
            .ok_or_else(|| DnsError::BadResponse("名字越界".to_string()))?;
        if length == 0 {
            return Ok(offset + 1);
        }
        if length & 0xC0 == 0xC0 {
            // 压缩指针占 2 字节且不再展开（解析答案时无需取名字）。
            return offset
                .checked_add(2)
                .filter(|value| *value <= bytes.len())
                .ok_or_else(|| DnsError::BadResponse("压缩指针越界".to_string()));
        }
        if length & 0xC0 != 0 {
            return Err(DnsError::BadResponse("非法名字标签".to_string()));
        }
        offset = offset
            .checked_add(1 + length as usize)
            .filter(|value| *value <= bytes.len())
            .ok_or_else(|| DnsError::BadResponse("名字越界".to_string()))?;
    }
}

/// 解析指定 QTYPE 的答案记录负载（只取 IN 类、指定类型的 RDATA）。
fn parse_records(bytes: &[u8], expected_id: u16, qtype: u16) -> Result<Vec<Vec<u8>>, DnsError> {
    validate_response(bytes, expected_id)?;
    let question_count = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let answer_count = u16::from_be_bytes([bytes[6], bytes[7]]) as usize;
    let mut offset = 12usize;
    for _ in 0..question_count {
        offset = skip_name(bytes, offset)?;
        offset = offset
            .checked_add(4)
            .filter(|value| *value <= bytes.len())
            .ok_or_else(|| DnsError::BadResponse("问题区截断".to_string()))?;
    }
    let mut records = Vec::new();
    for _ in 0..answer_count {
        offset = skip_name(bytes, offset)?;
        let record_type = read_u16(bytes, offset)?;
        let record_class = read_u16(bytes, offset + 2)?;
        let data_length = read_u16(bytes, offset + 8)? as usize;
        offset += 10;
        let data = bytes
            .get(offset..offset + data_length)
            .ok_or_else(|| DnsError::BadResponse("答案数据截断".to_string()))?;
        if record_type == qtype && record_class == 1 {
            records.push(data.to_vec());
        }
        offset += data_length;
    }
    Ok(records)
}

/// 解析 A 记录地址列表（校验响应头 + 跳过问题区/其它记录）。
pub fn parse_a_records(bytes: &[u8], expected_id: u16) -> Result<Vec<Ipv4Addr>, DnsError> {
    parse_records(bytes, expected_id, 1)?
        .into_iter()
        .map(|data| {
            if data.len() != 4 {
                return Err(DnsError::BadResponse("A 记录长度非法".to_string()));
            }
            Ok(Ipv4Addr::new(data[0], data[1], data[2], data[3]))
        })
        .collect()
}

/// 解析 AAAA 记录地址列表。
pub fn parse_aaaa_records(bytes: &[u8], expected_id: u16) -> Result<Vec<Ipv6Addr>, DnsError> {
    parse_records(bytes, expected_id, 28)?
        .into_iter()
        .map(|data| {
            if data.len() != 16 {
                return Err(DnsError::BadResponse("AAAA 记录长度非法".to_string()));
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&data);
            Ok(Ipv6Addr::from(octets))
        })
        .collect()
}

async fn udp_exchange(
    server: Ipv4Addr,
    name: &str,
    qtype: u16,
    timeout: Duration,
) -> Result<(Vec<u8>, u16, u64), DnsError> {
    let socket = UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let id = random_id();
    let query = build_query_typed(id, name, qtype)?;
    let start = Instant::now();
    socket
        .send_to(&query, SocketAddr::from((server, 53)))
        .await
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let mut buffer = [0u8; 2048];
    let (length, peer) = tokio::time::timeout(timeout, socket.recv_from(&mut buffer))
        .await
        .map_err(|_| DnsError::Network("UDP 查询超时".to_string()))?
        .map_err(|err| DnsError::Network(err.to_string()))?;
    // 防本地伪造响应：源地址必须等于所探测的 DNS 服务器。
    if peer.ip() != std::net::IpAddr::V4(server) {
        return Err(DnsError::BadResponse(format!(
            "响应源地址不匹配: {}",
            peer.ip()
        )));
    }
    let elapsed = start.elapsed().as_millis() as u64;
    Ok((buffer[..length].to_vec(), id, elapsed))
}

async fn tcp_exchange(
    server: Ipv4Addr,
    name: &str,
    qtype: u16,
    timeout: Duration,
) -> Result<(Vec<u8>, u16, u64), DnsError> {
    let id = random_id();
    let query = build_query_typed(id, name, qtype)?;
    let start = Instant::now();
    let connect = TcpStream::connect(SocketAddr::from((server, 53)));
    let mut stream = tokio::time::timeout(timeout, connect)
        .await
        .map_err(|_| DnsError::Network("TCP 连接超时".to_string()))?
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let mut framed = Vec::with_capacity(query.len() + 2);
    framed.extend_from_slice(&(query.len() as u16).to_be_bytes());
    framed.extend_from_slice(&query);
    stream
        .write_all(&framed)
        .await
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let mut length_bytes = [0u8; 2];
    tokio::time::timeout(timeout, stream.read_exact(&mut length_bytes))
        .await
        .map_err(|_| DnsError::Network("TCP 读取超时".to_string()))?
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let length = u16::from_be_bytes(length_bytes) as usize;
    let mut buffer = vec![0u8; length];
    tokio::time::timeout(timeout, stream.read_exact(&mut buffer))
        .await
        .map_err(|_| DnsError::Network("TCP 读取超时".to_string()))?
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let elapsed = start.elapsed().as_millis() as u64;
    Ok((buffer, id, elapsed))
}

/// UDP 优先，失败/超时回退 TCP；返回（响应报文, 查询 ID, RTT 毫秒）。
async fn exchange(
    server: Ipv4Addr,
    name: &str,
    qtype: u16,
    timeout: Duration,
) -> Result<(Vec<u8>, u16, u64), DnsError> {
    match udp_exchange(server, name, qtype, timeout).await {
        Ok(value) => Ok(value),
        Err(udp_error) => match tcp_exchange(server, name, qtype, timeout).await {
            Ok(value) => Ok(value),
            Err(tcp_error) => Err(DnsError::Network(format!(
                "UDP 失败（{udp_error}），TCP 失败（{tcp_error}）"
            ))),
        },
    }
}

/// 查询 A 记录是否存在：UDP 优先、TCP 回退；返回 RTT 毫秒（不解析地址）。
pub async fn query_a(server: Ipv4Addr, name: &str, timeout: Duration) -> Result<u64, DnsError> {
    let (bytes, id, rtt) = exchange(server, name, 1, timeout).await?;
    validate_response(&bytes, id)?;
    Ok(rtt)
}

/// 查询 A 记录并解析地址（自研解析，用于 tracert/延迟目标的域名解析）。
pub async fn query_a_record(
    server: Ipv4Addr,
    name: &str,
    timeout: Duration,
) -> Result<(Vec<Ipv4Addr>, u64), DnsError> {
    let (bytes, id, rtt) = exchange(server, name, 1, timeout).await?;
    Ok((parse_a_records(&bytes, id)?, rtt))
}

/// 查询 AAAA 记录并解析地址（双栈 tracert）。
pub async fn query_aaaa_record(
    server: Ipv4Addr,
    name: &str,
    timeout: Duration,
) -> Result<(Vec<Ipv6Addr>, u64), DnsError> {
    let (bytes, id, rtt) = exchange(server, name, 28, timeout).await?;
    Ok((parse_aaaa_records(&bytes, id)?, rtt))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer_response(id: u16, qtype: u16, rdata: &[u8]) -> Vec<u8> {
        let mut packet = Vec::new();
        packet.extend_from_slice(&id.to_be_bytes());
        packet.extend_from_slice(&0x8180u16.to_be_bytes()); // QR=1 RD RA RCODE=0
        packet.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
        packet.extend_from_slice(&1u16.to_be_bytes()); // ANCOUNT
        packet.extend_from_slice(&[0, 0, 0, 0]); // NS/AR
        packet.extend_from_slice(&[3]);
        packet.extend_from_slice(b"www");
        packet.extend_from_slice(&[3]);
        packet.extend_from_slice(b"sdu");
        packet.extend_from_slice(&[3]);
        packet.extend_from_slice(b"edu");
        packet.extend_from_slice(&[2]);
        packet.extend_from_slice(b"cn");
        packet.push(0);
        packet.extend_from_slice(&qtype.to_be_bytes());
        packet.extend_from_slice(&[0, 1]);
        // 答案：压缩指针 + TYPE/CLASS/TTL/RDLENGTH + RDATA
        packet.extend_from_slice(&[0xC0, 0x0C]);
        packet.extend_from_slice(&qtype.to_be_bytes());
        packet.extend_from_slice(&[0, 1]);
        packet.extend_from_slice(&[0, 0, 0, 60]);
        packet.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        packet.extend_from_slice(rdata);
        packet
    }

    #[test]
    fn builds_query_packet() {
        let packet = build_query(0x1234, "www.sdu.edu.cn").expect("构造应成功");
        assert_eq!(&packet[0..2], &[0x12, 0x34]);
        assert_eq!(&packet[2..4], &[0x01, 0x00]);
        assert_eq!(&packet[4..6], &[0x00, 0x01]);
        assert_eq!(packet[12], 3);
        assert_eq!(&packet[13..16], b"www");
        assert_eq!(&packet[packet.len() - 4..], &[0x00, 0x01, 0x00, 0x01]);
    }

    #[test]
    fn builds_aaaa_query_packet() {
        let packet = build_query_typed(0x4321, "www.sdu.edu.cn", 28).expect("构造应成功");
        assert_eq!(&packet[packet.len() - 4..], &[0x00, 28, 0x00, 0x01]);
    }

    #[test]
    fn rejects_invalid_names() {
        assert!(build_query(1, "").is_err());
        assert!(build_query(1, "a..b").is_err());
    }

    #[test]
    fn validates_response_flags() {
        let id = 0x1234u16;
        let mut response = vec![0u8; 12];
        response[0..2].copy_from_slice(&id.to_be_bytes());
        response[2..4].copy_from_slice(&0x8180u16.to_be_bytes()); // QR=1 RD RA RCODE=0
        response[4..6].copy_from_slice(&1u16.to_be_bytes());
        assert!(validate_response(&response, id).is_ok());
        assert!(validate_response(&response, id.wrapping_add(1)).is_err());

        let mut error_response = response.clone();
        error_response[3] = 0x03; // RCODE=3 (NXDOMAIN)
        assert!(validate_response(&error_response, id).is_err());
    }

    #[test]
    fn parses_a_records_with_compression_pointer() {
        let id = 0x1001u16;
        let response = answer_response(id, 1, &[10, 2, 12, 153]);
        let records = parse_a_records(&response, id).expect("应解析出 A 记录");
        assert_eq!(records, vec![Ipv4Addr::new(10, 2, 12, 153)]);
    }

    #[test]
    fn parses_aaaa_records() {
        let id = 0x1002u16;
        let mut rdata = [0u8; 16];
        rdata[0] = 0x20;
        rdata[1] = 0x01;
        rdata[15] = 1;
        let response = answer_response(id, 28, &rdata);
        let records = parse_aaaa_records(&response, id).expect("应解析出 AAAA 记录");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].octets()[0..2], [0x20, 0x01]);
    }

    #[test]
    fn ignores_answer_type_mismatch_and_truncated_packets() {
        let id = 0x1003u16;
        let response = answer_response(id, 28, &[0u8; 16]);
        assert!(parse_a_records(&response, id).expect("应成功").is_empty());
        assert!(parse_a_records(&response[..12], id).is_err());
        assert!(parse_a_records(&response[..response.len() - 2], id).is_err());
    }

    #[test]
    fn rejects_truncated_answer_pointer() {
        let id = 0x1004u16;
        let response = answer_response(id, 1, &[1, 2, 3, 4]);
        // 答案名压缩指针只剩 1 字节：必须报错而不是越界读取。
        let answer_start = response.len() - 4 - 10 - 2;
        let truncated = &response[..answer_start + 1];
        assert!(parse_a_records(truncated, id).is_err());
    }
}
