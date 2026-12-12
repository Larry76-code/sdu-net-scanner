//! 最小 DNS 客户端（UDP 53，超时回退 TCP 53）：预检/修复验证用，不调用系统命令。
//!
//! 仅实现 A 记录查询与响应头校验（RCODE=0 视为 DNS 服务可用）。

use std::net::{Ipv4Addr, SocketAddr};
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
    packet.extend_from_slice(&[0x00, 0x01]); // QTYPE=A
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

async fn query_udp(server: Ipv4Addr, name: &str, timeout: Duration) -> Result<u64, DnsError> {
    let socket = UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let id = random_id();
    let query = build_query(id, name)?;
    let start = Instant::now();
    socket
        .send_to(&query, SocketAddr::from((server, 53)))
        .await
        .map_err(|err| DnsError::Network(err.to_string()))?;
    let mut buffer = [0u8; 1024];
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
    validate_response(&buffer[..length], id)?;
    Ok(start.elapsed().as_millis() as u64)
}

async fn query_tcp(server: Ipv4Addr, name: &str, timeout: Duration) -> Result<u64, DnsError> {
    let id = random_id();
    let query = build_query(id, name)?;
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
    validate_response(&buffer, id)?;
    Ok(start.elapsed().as_millis() as u64)
}

/// 查询 A 记录：UDP 优先，失败/超时回退 TCP；返回 RTT 毫秒。
pub async fn query_a(server: Ipv4Addr, name: &str, timeout: Duration) -> Result<u64, DnsError> {
    match query_udp(server, name, timeout).await {
        Ok(rtt) => Ok(rtt),
        Err(udp_error) => match query_tcp(server, name, timeout).await {
            Ok(rtt) => Ok(rtt),
            Err(tcp_error) => Err(DnsError::Network(format!(
                "UDP 失败（{udp_error}），TCP 失败（{tcp_error}）"
            ))),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
