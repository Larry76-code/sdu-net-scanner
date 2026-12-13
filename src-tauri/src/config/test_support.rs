//! 测试辅助（cfg(test)）：临时目录与临时 Ed25519 签名器。
//!
//! 临时密钥仅在进程内存中生成（不落盘、不硬编码），用于构造过期/篡改等边界信封。

use std::path::{Path, PathBuf};

use ed25519_dalek::Signer;
use serde_json::Value;
use uuid::Uuid;

use crate::canonical;
use crate::config::signature;
use crate::encoding;

/// 临时目录（drop 时删除）。
pub(crate) struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub(crate) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("sdu-net-scanner-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("创建测试临时目录");
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// 临时签名器：随机密钥 + 注册到测试公钥表。
pub(crate) struct TestSigner {
    pub(crate) kid: String,
    key: ed25519_dalek::SigningKey,
}

impl TestSigner {
    pub(crate) fn new(kid: &str) -> Self {
        let mut seed = [0u8; 32];
        seed[..16].copy_from_slice(Uuid::new_v4().as_bytes());
        seed[16..].copy_from_slice(Uuid::new_v4().as_bytes());
        let key = ed25519_dalek::SigningKey::try_from(&seed[..]).expect("种子长度合法");
        let public = key.verifying_key().to_bytes();
        signature::register_test_key(kid, public);
        Self {
            kid: kid.to_string(),
            key,
        }
    }

    /// 对 payload 生成签名信封。
    pub(crate) fn envelope(&self, payload: Value) -> Value {
        let canonical =
            canonical::canonical_bytes(&payload).expect("测试 payload 必须可 canonical 化");
        let signature = self.key.sign(&canonical);
        serde_json::json!({
            "envelope_version": 1,
            "alg": "Ed25519",
            "kid": self.kid,
            "payload": payload,
            "sig": encoding::encode_b64url(&signature.to_bytes()),
        })
    }
}

fn vector() -> Value {
    let raw = include_str!("../../../contract/vectors/config-envelope.test.json");
    serde_json::from_str(raw).expect("契约信封向量必须可解析")
}

/// 契约测试信封（ASCII 文件，含内置 test-2026-12 签名）。
pub(crate) fn vector_envelope() -> Value {
    vector()["envelope"].clone()
}

/// 契约向量 payload 的 canonical sha256（用于逐字节核对）。
pub(crate) fn vector_canonical_sha256() -> String {
    vector()["canonical_sha256"]
        .as_str()
        .expect("向量必须含 canonical_sha256")
        .to_string()
}

/// 契约 payload 的深拷贝（可修改后重新签名）。
pub(crate) fn base_payload() -> Value {
    vector()["envelope"]["payload"].clone()
}

/// 一次 mock HTTP 响应。
pub(crate) struct MockResponse {
    /// HTTP 状态码。
    pub(crate) status: u16,
    /// Content-Type。
    pub(crate) content_type: String,
    /// 响应体。
    pub(crate) body: String,
}

impl MockResponse {
    /// JSON 响应。
    pub(crate) fn json(status: u16, body: String) -> Self {
        Self {
            status,
            content_type: "application/json".to_string(),
            body,
        }
    }
}

/// 捕获到的 HTTP 请求（T12 上传测试也会使用 header/method）。
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct MockRequest {
    /// 方法。
    pub(crate) method: String,
    /// 路径（含查询串）。
    pub(crate) path: String,
    /// 请求头（名称小写）。
    pub(crate) headers: Vec<(String, String)>,
    /// 请求体。
    pub(crate) body: Vec<u8>,
}

impl MockRequest {
    /// 按名称读取请求头（大小写不敏感）。
    #[allow(dead_code)]
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// 本地 mock HTTP 服务。
pub(crate) struct MockServer {
    /// 基地址（http://127.0.0.1:port）。
    pub(crate) base_url: String,
    requests: std::sync::Arc<std::sync::Mutex<Vec<MockRequest>>>,
    #[allow(dead_code)]
    handle: tokio::task::JoinHandle<()>,
}

impl MockServer {
    /// 已捕获请求（按到达顺序）。
    pub(crate) fn requests(&self) -> Vec<MockRequest> {
        self.requests.lock().expect("mock 请求锁不可中毒").clone()
    }
}

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<MockRequest> {
    use tokio::io::AsyncReadExt;
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let read = socket.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = find_bytes(&buffer, b"\r\n\r\n") {
            break position;
        }
        if buffer.len() > 1024 * 1024 {
            return None;
        }
    };

    let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    let content_length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buffer[(header_end + 4).min(buffer.len())..].to_vec();
    while body.len() < content_length {
        let read = socket.read(&mut chunk).await.ok()?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    Some(MockRequest {
        method,
        path,
        headers,
        body,
    })
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// 启动本地 mock HTTP 服务（listener 地址自动分配）。
pub(crate) async fn spawn_http_mock(responses: Vec<MockResponse>) -> MockServer {
    use tokio::io::AsyncWriteExt;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("绑定 mock HTTP 端口");
    let address = listener.local_addr().expect("mock 地址");
    let requests: std::sync::Arc<std::sync::Mutex<Vec<MockRequest>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let shared = requests.clone();
    let handle = tokio::spawn(async move {
        let mut index = 0usize;
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            if let Some(request) = read_http_request(&mut socket).await {
                shared.lock().expect("mock 请求锁不可中毒").push(request);
            }
            let Some(response) = responses.get(index).or_else(|| responses.last()) else {
                index += 1;
                continue;
            };
            index += 1;
            let payload = response.body.as_bytes();
            let head = format!(
                "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response.status,
                if response.status < 400 { "OK" } else { "ERR" },
                response.content_type,
                payload.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(payload).await;
            let _ = socket.shutdown().await;
        }
    });
    MockServer {
        base_url: format!("http://{address}"),
        requests,
        handle,
    }
}
