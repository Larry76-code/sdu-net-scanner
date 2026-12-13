//! LibreSpeed 测速客户端（architecture §6.8，ipc-contract §2A.1 speed 分区）。
//!
//! 协议：/backend/getIP.php（出口信息）、/backend/garbage.php?ckSize=N（下载）、
//! /backend/empty.php（上传 POST + ping）。默认站点 test.sdu.edu.cn，可配置。
//! 约 5 秒下行 + 5 秒上行；速率整数 kbps（禁止 float）；失败 status=unreachable，不阻断其它流程。

use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use serde_json::Value;

/// 默认测速站（architecture §6.8）。
pub const DEFAULT_SPEED_SERVER: &str = "test.sdu.edu.cn";
/// 默认下行秒数（D17）。
pub const DEFAULT_DOWN_SECONDS: u32 = 5;
/// 默认上行秒数（D17）。
pub const DEFAULT_UP_SECONDS: u32 = 5;
/// 默认 ping 轮数。
pub const DEFAULT_PING_ROUNDS: u32 = 5;
/// 默认下载分片（MB，garbage.php ckSize）。
pub const DEFAULT_DOWNLOAD_CHUNK_MB: u32 = 25;
/// 默认上传分片（字节）。
pub const DEFAULT_UPLOAD_CHUNK_BYTES: usize = 1_048_576;

/// 测速异步返回类型。
pub type SpeedFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 测速参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeedConfig {
    /// 站点基地址（如 https://test.sdu.edu.cn）。
    pub base_url: String,
    /// 站点名（报告 server 字段）。
    pub server: String,
    /// 下行时长。
    pub down_duration: Duration,
    /// 上行时长。
    pub up_duration: Duration,
    /// ping 轮数。
    pub ping_rounds: u32,
    /// 下载分片（MB）。
    pub download_chunk_mb: u32,
    /// 上传分片（字节）。
    pub upload_chunk_bytes: usize,
}

impl SpeedConfig {
    /// 默认站点参数（https + 5s/5s）。
    pub fn for_server(server: &str) -> Self {
        Self {
            base_url: format!("https://{}", server.trim().trim_end_matches('/')),
            server: server.to_string(),
            down_duration: Duration::from_secs(u64::from(DEFAULT_DOWN_SECONDS)),
            up_duration: Duration::from_secs(u64::from(DEFAULT_UP_SECONDS)),
            ping_rounds: DEFAULT_PING_ROUNDS,
            download_chunk_mb: DEFAULT_DOWNLOAD_CHUNK_MB,
            upload_chunk_bytes: DEFAULT_UPLOAD_CHUNK_BYTES,
        }
    }

    /// 依据配置的下行/上行秒数构造（0 使用默认值；上限 15s）。
    pub fn from_seconds(server: &str, down_seconds: u32, up_seconds: u32) -> Self {
        let mut config = Self::for_server(server);
        if down_seconds > 0 {
            config.down_duration = Duration::from_secs(u64::from(down_seconds.min(15)));
        }
        if up_seconds > 0 {
            config.up_duration = Duration::from_secs(u64::from(up_seconds.min(15)));
        }
        config
    }

    /// 测试/组件用：显式基地址与时长。
    pub fn with_base_url(base_url: &str, server: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            server: server.to_string(),
            ..Self::for_server(server)
        }
    }
}

/// 测速结果（整数 kbps）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpeedSummary {
    /// 状态：ok / unreachable / skipped。
    pub status: String,
    /// 下行 kbps。
    pub down_kbps: u64,
    /// 上行 kbps。
    pub up_kbps: u64,
    /// ping 毫秒。
    pub ping_ms: u64,
    /// 抖动毫秒。
    pub jitter_ms: u64,
    /// 测速站。
    pub server: String,
    /// 耗时毫秒。
    pub elapsed_ms: u64,
}

impl SpeedSummary {
    /// 不可达（B6：标注后继续其它流程）。
    pub fn unreachable(server: &str) -> Self {
        Self {
            status: "unreachable".to_string(),
            server: server.to_string(),
            ..Default::default()
        }
    }
}

/// 测速抽象（组件测试可注入 mock 后端）。
pub trait SpeedProbe: Send + Sync {
    /// 执行一次完整测速。
    fn measure(&self, config: &SpeedConfig) -> SpeedFuture<'_, SpeedSummary>;
}

fn join_url(base_url: &str, path: &str) -> String {
    format!("{}{}", base_url.trim_end_matches('/'), path)
}

/// 解析 getIP.php 响应（LibreSpeed 返回 JSON；任意 2xx 也视为站点可达）。
pub fn parse_get_ip(bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value
        .get("ip")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            value
                .get("processedString")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
}

async fn get_ip_reachable(client: &reqwest::Client, config: &SpeedConfig) -> bool {
    let url = join_url(&config.base_url, "/backend/getIP.php");
    match client
        .get(&url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
    {
        Ok(response) => response.status().is_success(),
        Err(_) => false,
    }
}

async fn measure_ping(client: &reqwest::Client, config: &SpeedConfig) -> (u64, u64) {
    let url = join_url(&config.base_url, "/backend/empty.php");
    let mut samples: Vec<Option<u32>> = Vec::with_capacity(config.ping_rounds as usize);
    for _ in 0..config.ping_rounds.max(1) {
        let start = Instant::now();
        let success = match client
            .get(&url)
            .timeout(Duration::from_secs(3))
            .send()
            .await
        {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        };
        samples.push(if success {
            Some(start.elapsed().as_millis() as u32)
        } else {
            None
        });
    }
    let stats = crate::probe::latency::stats(&samples);
    (u64::from(stats.median_ms), u64::from(stats.jitter_ms))
}

async fn measure_download(client: &reqwest::Client, config: &SpeedConfig) -> u64 {
    if config.down_duration.is_zero() {
        return 0;
    }
    let started = Instant::now();
    let deadline = started + config.down_duration;
    let url = join_url(
        &config.base_url,
        &format!(
            "/backend/garbage.php?ckSize={}",
            config.download_chunk_mb.max(1)
        ),
    );
    let mut total: u64 = 0;
    let request_timeout = config.down_duration + Duration::from_secs(5);
    'outer: while Instant::now() < deadline {
        let Ok(response) = client.get(&url).timeout(request_timeout).send().await else {
            break;
        };
        if !response.status().is_success() {
            break;
        }
        let mut response = response;
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    total = total.saturating_add(chunk.len() as u64);
                    if Instant::now() >= deadline {
                        break 'outer;
                    }
                }
                Ok(None) => break,
                Err(_) => break 'outer,
            }
        }
    }
    let elapsed_ms = started.elapsed().as_millis().max(1) as u64;
    total.saturating_mul(8) / elapsed_ms
}

async fn measure_upload(client: &reqwest::Client, config: &SpeedConfig) -> u64 {
    if config.up_duration.is_zero() {
        return 0;
    }
    let url = join_url(&config.base_url, "/backend/empty.php");
    let payload = vec![0u8; config.upload_chunk_bytes.max(1024)];
    let started = Instant::now();
    let deadline = started + config.up_duration;
    let mut total: u64 = 0;
    let request_timeout = config.up_duration + Duration::from_secs(5);
    while Instant::now() < deadline {
        match client
            .post(&url)
            .timeout(request_timeout)
            .body(payload.clone())
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => {
                total = total.saturating_add(payload.len() as u64);
            }
            _ => break,
        }
    }
    let elapsed_ms = started.elapsed().as_millis().max(1) as u64;
    total.saturating_mul(8) / elapsed_ms
}

/// 执行一次完整测速（getIP -> ping -> down -> up）。
pub async fn run(client: &reqwest::Client, config: &SpeedConfig) -> SpeedSummary {
    let started = Instant::now();
    let mut summary = SpeedSummary::unreachable(&config.server);
    if !get_ip_reachable(client, config).await {
        summary.elapsed_ms = started.elapsed().as_millis() as u64;
        return summary;
    }
    let (ping_ms, jitter_ms) = measure_ping(client, config).await;
    summary.ping_ms = ping_ms;
    summary.jitter_ms = jitter_ms;
    summary.down_kbps = measure_download(client, config).await;
    summary.up_kbps = measure_upload(client, config).await;
    summary.status = if summary.down_kbps > 0 && summary.up_kbps > 0 {
        "ok".to_string()
    } else {
        "unreachable".to_string()
    };
    summary.elapsed_ms = started.elapsed().as_millis() as u64;
    summary
}

/// 真实测速实现（复用应用 HTTP 客户端）。
pub struct SystemSpeedProbe {
    client: reqwest::Client,
}

impl SystemSpeedProbe {
    /// 创建测速实现。
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl SpeedProbe for SystemSpeedProbe {
    fn measure(&self, config: &SpeedConfig) -> SpeedFuture<'_, SpeedSummary> {
        let client = self.client.clone();
        let config = config.clone();
        Box::pin(async move { run(&client, &config).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    fn find_headers_end(bytes: &[u8]) -> Option<usize> {
        bytes.windows(4).position(|window| window == b"\r\n\r\n")
    }

    async fn serve_mock(socket: &mut TcpStream) -> std::io::Result<()> {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        let headers_end = loop {
            let read = socket.read(&mut chunk).await?;
            if read == 0 {
                return Ok(());
            }
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = find_headers_end(&buffer) {
                break position;
            }
            if buffer.len() > 64 * 1024 {
                return Ok(());
            }
        };
        let header_text = String::from_utf8_lossy(&buffer[..headers_end]).to_string();
        let request_line = header_text.lines().next().unwrap_or("").to_string();
        let mut content_length = 0usize;
        for line in header_text.lines().skip(1) {
            if let Some((name, value)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("content-length") {
                    content_length = value.trim().parse().unwrap_or(0);
                }
            }
        }
        let mut have = buffer.len().saturating_sub(headers_end + 4);
        while have < content_length {
            let read = socket.read(&mut chunk).await?;
            if read == 0 {
                break;
            }
            have += read;
        }
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("GET").to_string();
        let path = parts.next().unwrap_or("/").to_string();
        if method == "GET" && path.starts_with("/backend/empty.php") {
            // 让 ping 采样可测（loopback 上真实 RTT 可能为 0ms）。
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let (content_type, body): (&str, Vec<u8>) = if path.starts_with("/backend/getIP.php") {
            (
                "application/json",
                br#"{"ip":"127.0.0.1","processedString":"127.0.0.1 - mock"}"#.to_vec(),
            )
        } else if path.starts_with("/backend/garbage.php") {
            ("application/octet-stream", vec![b'x'; 64 * 1024])
        } else {
            ("text/plain", b"ok".to_vec())
        };
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        socket.write_all(headers.as_bytes()).await?;
        socket.write_all(&body).await?;
        socket.shutdown().await?;
        Ok(())
    }

    async fn spawn_mock_server() -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("mock 服务器应可绑定");
        let address = listener.local_addr().expect("本地地址");
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let _ = serve_mock(&mut socket).await;
                });
            }
        });
        (format!("http://{address}"), handle)
    }

    fn fast_config(base_url: &str) -> SpeedConfig {
        SpeedConfig {
            base_url: base_url.to_string(),
            server: "mock.sdu.edu.cn".to_string(),
            down_duration: Duration::from_millis(300),
            up_duration: Duration::from_millis(300),
            ping_rounds: 3,
            download_chunk_mb: 1,
            upload_chunk_bytes: 64 * 1024,
        }
    }

    #[test]
    fn parses_get_ip_response() {
        let bytes = br#"{"ip":"10.1.2.3","processedString":"10.1.2.3 - SDU"}"#;
        assert_eq!(parse_get_ip(bytes).as_deref(), Some("10.1.2.3"));
        let bytes = br#"{"processedString":"10.1.2.3 - SDU"}"#;
        assert_eq!(parse_get_ip(bytes).as_deref(), Some("10.1.2.3 - SDU"));
        assert_eq!(parse_get_ip(b"not-json"), None);
    }

    #[tokio::test]
    async fn measures_against_mock_librespeed_server() {
        let (base_url, handle) = spawn_mock_server().await;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("client");
        let summary = run(&client, &fast_config(&base_url)).await;
        handle.abort();
        assert_eq!(summary.status, "ok", "summary={summary:?}");
        assert!(summary.down_kbps > 0, "down={}", summary.down_kbps);
        assert!(summary.up_kbps > 0, "up={}", summary.up_kbps);
        assert!(summary.ping_ms > 0);
        assert!(summary.elapsed_ms > 0);
        assert_eq!(summary.server, "mock.sdu.edu.cn");
    }

    #[tokio::test]
    async fn unreachable_server_reports_status() {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .expect("client");
        let mut config = fast_config("http://127.0.0.1:1");
        config.down_duration = Duration::from_millis(10);
        config.up_duration = Duration::from_millis(10);
        let summary = run(&client, &config).await;
        assert_eq!(summary.status, "unreachable");
        assert_eq!(summary.down_kbps, 0);
        assert_eq!(summary.up_kbps, 0);
    }

    #[test]
    fn config_defaults_follow_d17() {
        let config = SpeedConfig::for_server(DEFAULT_SPEED_SERVER);
        assert_eq!(config.base_url, "https://test.sdu.edu.cn");
        assert_eq!(config.server, "test.sdu.edu.cn");
        assert_eq!(config.down_duration, Duration::from_secs(5));
        assert_eq!(config.up_duration, Duration::from_secs(5));
        let config = SpeedConfig::from_seconds("test.sdu.edu.cn", 3, 4);
        assert_eq!(config.down_duration, Duration::from_secs(3));
        assert_eq!(config.up_duration, Duration::from_secs(4));
        assert_eq!(
            SpeedConfig::from_seconds("x", 0, 0).down_duration,
            Duration::from_secs(5)
        );
        assert_eq!(
            SpeedConfig::from_seconds("x", 99, 99).up_duration,
            Duration::from_secs(15)
        );
    }
}
