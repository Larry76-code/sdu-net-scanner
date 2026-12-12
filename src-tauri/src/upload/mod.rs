//! 报告上传（API-07）：配置内 HMAC 令牌（Bearer）+ 超时 15s + 重试 3 次（2/5/10s）
//! + 失败兜底导出（BR-11 / BR-12）。
//!
//! 客户端不生成令牌，只使用签名配置中的 token.value；上传前解析令牌 exp 做快速过期判定。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub mod pending;

use crate::config::default_server;
use crate::encoding;
use crate::ipc::{codes, AppError};
use crate::timeutil;

/// 上传单次请求超时（契约：15s）。
pub const UPLOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// 重试间隔（共 3 次重试，初始尝试 + 3 次重试）。
pub const DEFAULT_RETRY_DELAYS: [u64; 3] = [2, 5, 10];

/// 重试策略（测试可注入零延迟）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryPolicy {
    /// 每次重试前的等待时长。
    pub delays: Vec<Duration>,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            delays: DEFAULT_RETRY_DELAYS
                .iter()
                .map(|seconds| Duration::from_secs(*seconds))
                .collect(),
        }
    }
}

impl RetryPolicy {
    /// 零延迟策略（单元测试用）。
    pub fn immediate() -> Self {
        Self {
            delays: vec![Duration::ZERO; DEFAULT_RETRY_DELAYS.len()],
        }
    }
}

/// 上传令牌 payload（contract.md §3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadTokenPayload {
    /// 工单 id（只来自令牌）。
    pub tid: i64,
    /// 令牌 jti。
    pub jti: String,
    /// HMAC 密钥 kid。
    pub kid: String,
    /// 过期时间（RFC3339）。
    pub exp: String,
}

/// 解析 HMAC 上传令牌（v1.<b64url(payload)>.<hex hmac>）。
pub fn parse_token(token: &str) -> Result<UploadTokenPayload, AppError> {
    let mut parts = token.trim().split('.');
    let version = parts.next().unwrap_or_default();
    if version != "v1" {
        return Err(AppError::new(
            codes::UPLOAD_FAILED,
            "上传令牌版本不支持（必须为 v1）",
        ));
    }
    let payload_b64 = parts
        .next()
        .ok_or_else(|| AppError::new(codes::UPLOAD_FAILED, "上传令牌缺少 payload"))?;
    let mac = parts
        .next()
        .ok_or_else(|| AppError::new(codes::UPLOAD_FAILED, "上传令牌缺少 HMAC"))?;
    if parts.next().is_some() || payload_b64.is_empty() || mac.is_empty() {
        return Err(AppError::new(codes::UPLOAD_FAILED, "上传令牌格式无效"));
    }
    let payload_bytes = encoding::decode_b64url(payload_b64).ok_or_else(|| {
        AppError::new(codes::UPLOAD_FAILED, "上传令牌 payload 不是合法 base64url")
    })?;
    serde_json::from_slice(&payload_bytes)
        .map_err(|_| AppError::new(codes::UPLOAD_FAILED, "上传令牌 payload 结构无效"))
}

/// 上传前快速过期判定（解析失败不拦截，交服务端判定）。
pub fn token_expired(token: &str) -> bool {
    match parse_token(token) {
        Ok(payload) => timeutil::is_expired(&payload.exp),
        Err(_) => false,
    }
}

/// Authorization 头值。
pub fn authorization_header(token: &str) -> String {
    format!("Bearer {}", token.trim())
}

/// 一次上传请求参数。
#[derive(Debug, Clone, Copy)]
pub struct UploadRequest<'a> {
    /// 配置中的 server.base_url。
    pub base_url: &'a str,
    /// 配置中的 server.upload_path。
    pub upload_path: &'a str,
    /// 配置中的 token.value。
    pub token: &'a str,
    /// 报告 canonical JSON 字节。
    pub report_bytes: &'a [u8],
    /// 报告 hash（用于日志/幂等对照）。
    pub report_hash: &'a str,
    /// 工具版本（X-Net-Tool-Version）。
    pub tool_version: &'a str,
}

/// 上传成功响应（API-07）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadSuccess {
    /// 报告短码（DIAG-XXXXXX）。
    pub code: Option<String>,
    /// 工单号。
    pub ticket_no: Option<String>,
    /// 严重级别。
    pub verdict_level: Option<String>,
    /// 摘要。
    pub summary: Option<String>,
    /// 异常数。
    pub issue_count: Option<u64>,
    /// 工单相对 URL（/tickets/123，可省略）。
    pub ticket_url: Option<String>,
}

/// 上传失败类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadErrorKind {
    /// 令牌过期/无效（B11，提示重新导入配置）。
    TokenExpired,
    /// 工单已结束（B12）。
    TicketClosed,
    /// 其它失败（重试耗尽/网络/结构）。
    Failed,
}

/// 上传错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadError {
    /// 错误类别。
    pub kind: UploadErrorKind,
    /// 说明。
    pub message: String,
}

impl UploadError {
    fn new(kind: UploadErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// IPC 错误码。
    pub fn code(&self) -> &'static str {
        match self.kind {
            UploadErrorKind::TokenExpired => codes::UPLOAD_TOKEN_EXPIRED,
            UploadErrorKind::TicketClosed => codes::UPLOAD_TICKET_CLOSED,
            UploadErrorKind::Failed => codes::UPLOAD_FAILED,
        }
    }
}

/// 拼接上传 URL（server.base_url + upload_path）。
pub fn upload_url(base_url: &str, upload_path: &str) -> Result<Url, AppError> {
    let base = Url::parse(base_url)
        .map_err(|_| AppError::new(codes::UPLOAD_FAILED, "配置中的上报地址不是合法 URL"))?;
    let path = upload_path.trim();
    let joined = format!(
        "{}{}{}",
        base.as_str().trim_end_matches('/'),
        if path.starts_with('/') { "" } else { "/" },
        path
    );
    let url = Url::parse(&joined)
        .map_err(|_| AppError::new(codes::UPLOAD_FAILED, "配置中的上报路径不是合法 URL"))?;
    if !default_server::is_safe_report_url(&url) {
        return Err(AppError::new(
            codes::UPLOAD_FAILED,
            "上报地址必须为 HTTPS（debug/测试仅允许 loopback http）",
        ));
    }
    Ok(url)
}

enum SendOutcome {
    Success(UploadSuccess),
    Retryable(String),
    Fatal(UploadError),
}

/// 上传报告（含重试与失败分类）。
pub async fn upload_report(
    client: &reqwest::Client,
    request: UploadRequest<'_>,
    retry: &RetryPolicy,
) -> Result<UploadSuccess, UploadError> {
    if token_expired(request.token) {
        return Err(UploadError::new(
            UploadErrorKind::TokenExpired,
            "报告凭证已过期，请重新复制配置",
        ));
    }
    let url = upload_url(request.base_url, request.upload_path)
        .map_err(|err| UploadError::new(UploadErrorKind::Failed, err.message))?;
    let attempts = retry.delays.len() + 1;
    let mut last_message = String::from("上传失败");
    for attempt in 0..attempts {
        let outcome = send_once(client, &url, &request).await;
        match outcome {
            SendOutcome::Success(success) => return Ok(success),
            SendOutcome::Fatal(error) => return Err(error),
            SendOutcome::Retryable(message) => {
                last_message = message;
                if attempt + 1 < attempts {
                    if let Some(delay) = retry.delays.get(attempt) {
                        tokio::time::sleep(*delay).await;
                    }
                }
            }
        }
    }
    Err(UploadError::new(
        UploadErrorKind::Failed,
        format!(
            "上传失败（已重试 {} 次）: {last_message}",
            retry.delays.len()
        ),
    ))
}

async fn send_once(
    client: &reqwest::Client,
    url: &Url,
    request: &UploadRequest<'_>,
) -> SendOutcome {
    let response = client
        .post(url.clone())
        .timeout(UPLOAD_TIMEOUT)
        .header("Authorization", authorization_header(request.token))
        .header("X-Net-Tool-Version", request.tool_version)
        .header("Content-Type", "application/json")
        .body(request.report_bytes.to_vec())
        .send()
        .await;
    let response = match response {
        Ok(response) => response,
        Err(err) => {
            return SendOutcome::Retryable(format!("网络错误: {err}"));
        }
    };
    let status = response.status().as_u16();
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(err) => return SendOutcome::Retryable(format!("读取响应失败: {err}")),
    };
    classify_response(status, &bytes)
}

fn classify_response(status: u16, body: &[u8]) -> SendOutcome {
    let json: Option<Value> = serde_json::from_slice(body).ok();
    let server_code = json
        .as_ref()
        .and_then(|value| value.get("code"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let server_message = json
        .as_ref()
        .and_then(|value| value.get("message").or_else(|| value.get("error")))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    if (200..300).contains(&status) {
        // 严格成功判定：必须是 JSON 且 code 非空，ok 不得为 false（防“假成功”）。
        let Some(payload) = json.as_ref() else {
            return SendOutcome::Retryable("上传响应不是合法 JSON".to_string());
        };
        if payload.get("ok").and_then(Value::as_bool) == Some(false) {
            return SendOutcome::Retryable("上传响应声明失败".to_string());
        }
        let code_value = payload
            .get("code")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|code| !code.is_empty());
        if code_value.is_none() {
            return SendOutcome::Retryable("上传响应缺少报告短码".to_string());
        }
        let success = UploadSuccess {
            code: code_value.map(str::to_string),
            ticket_no: json
                .as_ref()
                .and_then(|value| value.get("ticket_no"))
                .and_then(Value::as_str)
                .map(str::to_string),
            verdict_level: json
                .as_ref()
                .and_then(|value| value.get("verdict_level"))
                .and_then(Value::as_str)
                .map(str::to_string),
            summary: json
                .as_ref()
                .and_then(|value| value.get("summary"))
                .and_then(Value::as_str)
                .map(str::to_string),
            issue_count: json
                .as_ref()
                .and_then(|value| value.get("issue_count"))
                .and_then(Value::as_u64),
            ticket_url: json
                .as_ref()
                .and_then(|value| value.get("ticket_url"))
                .and_then(Value::as_str)
                .map(str::to_string),
        };
        return SendOutcome::Success(success);
    }

    let fallback_message = if server_message.is_empty() {
        format!("HTTP {status}")
    } else {
        server_message
    };
    match status {
        400 if server_code == "invalid_token" => SendOutcome::Fatal(UploadError::new(
            UploadErrorKind::TokenExpired,
            "报告凭证已过期，请重新复制配置",
        )),
        409 if server_code == "ticket_closed" => SendOutcome::Fatal(UploadError::new(
            UploadErrorKind::TicketClosed,
            "该工单已结束，无法上传报告",
        )),
        400 | 403 | 404 | 413 => {
            SendOutcome::Fatal(UploadError::new(UploadErrorKind::Failed, fallback_message))
        }
        _ => SendOutcome::Retryable(fallback_message),
    }
}

/// 兜底导出报告（BR-12）：exports/sdu-net-scanner-<ticket|standalone>-<时间>.json。
pub fn export_report_at(
    root: &Path,
    report_bytes: &[u8],
    ticket_no: Option<&str>,
) -> Result<PathBuf, AppError> {
    let directory = root.join("exports");
    fs::create_dir_all(&directory)
        .map_err(|err| AppError::new(codes::EXPORT_FAILED, format!("创建导出目录失败: {err}")))?;
    let ticket = ticket_no
        .map(sanitize_filename)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "standalone".to_string());
    let filename = format!(
        "sdu-net-scanner-{ticket}-{}.json",
        timeutil::file_timestamp()
    );
    let path = directory.join(filename);
    fs::write(&path, report_bytes)
        .map_err(|err| AppError::new(codes::EXPORT_FAILED, format!("写入报告失败: {err}")))?;
    Ok(path)
}

/// 兜底导出报告（应用数据目录）。
pub fn export_report(report_bytes: &[u8], ticket_no: Option<&str>) -> Result<PathBuf, AppError> {
    export_report_at(&default_server::data_root(), report_bytes, ticket_no)
}

fn sanitize_filename(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .take(48)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::{spawn_http_mock, MockResponse, TempDir};

    const TOKEN: &str = "v1.eyJleHAiOiIyMDk5LTEyLTIwVDAwOjAwOjAwWiIsImp0aSI6InRlc3QiLCJraWQiOiJ0ZXN0IiwidGlkIjoxMjN9.deadbeef";

    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("构建 HTTP 客户端")
    }

    fn request<'a>(base_url: &'a str, token: &'a str, body: &'a [u8]) -> UploadRequest<'a> {
        UploadRequest {
            base_url,
            upload_path: "/api/net-tool/report",
            token,
            report_bytes: body,
            report_hash: "hash",
            tool_version: "0.1.0",
        }
    }

    #[test]
    fn parses_token_payload() {
        let payload = parse_token(TOKEN).expect("令牌应可解析");
        assert_eq!(payload.tid, 123);
        assert_eq!(payload.exp, "2099-12-20T00:00:00Z");
        assert!(!token_expired(TOKEN));
    }

    #[test]
    fn detects_expired_token() {
        let token = "v1.eyJleHAiOiIyMDAwLTAxLTAxVDAwOjAwOjAwWiIsImp0aSI6InQxIiwia2lkIjoidCIsInRpZCI6MX0.aGFzaA";
        assert!(token_expired(token));
    }

    #[test]
    fn rejects_malformed_token() {
        assert!(parse_token("bad-token").is_err());
        assert!(!authorization_header("abc").is_empty());
        assert_eq!(authorization_header("abc"), "Bearer abc");
    }

    #[tokio::test]
    async fn uploads_and_reads_success_response() {
        let body = serde_json::json!({
            "ok": true,
            "code": "DIAG-ABC123",
            "ticket_no": "ZX-20260308-0001",
            "verdict_level": "warn",
            "summary": "已连上校园网，但无法访问外网",
            "issue_count": 4,
            "ticket_url": "/tickets/123"
        })
        .to_string();
        let server = spawn_http_mock(vec![MockResponse::json(200, body)]).await;
        let report = b"{\"schema_version\":1}";
        let success = upload_report(
            &client(),
            request(&server.base_url, TOKEN, report),
            &RetryPolicy::immediate(),
        )
        .await
        .expect("上传应成功");
        assert_eq!(success.code.as_deref(), Some("DIAG-ABC123"));
        assert_eq!(success.ticket_no.as_deref(), Some("ZX-20260308-0001"));
        assert_eq!(success.issue_count, Some(4));
        assert_eq!(success.ticket_url.as_deref(), Some("/tickets/123"));

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "POST");
        assert_eq!(requests[0].path, "/api/net-tool/report");
        assert_eq!(
            requests[0].header("authorization"),
            Some(format!("Bearer {TOKEN}").as_str())
        );
        assert_eq!(requests[0].header("x-net-tool-version"), Some("0.1.0"));
        assert_eq!(requests[0].body, report);
    }

    #[tokio::test]
    async fn retries_on_server_error_then_succeeds() {
        let error_body = serde_json::json!({"ok": false, "message": "boom"}).to_string();
        let ok_body = serde_json::json!({"ok": true, "code": "DIAG-X"}).to_string();
        let server = spawn_http_mock(vec![
            MockResponse::json(500, error_body.clone()),
            MockResponse::json(500, error_body),
            MockResponse::json(200, ok_body),
        ])
        .await;
        let success = upload_report(
            &client(),
            request(&server.base_url, TOKEN, b"{}"),
            &RetryPolicy::immediate(),
        )
        .await
        .expect("重试后应成功");
        assert_eq!(success.code.as_deref(), Some("DIAG-X"));
        assert_eq!(server.requests().len(), 3);
    }

    #[tokio::test]
    async fn exhausts_retries_and_fails() {
        let body = serde_json::json!({"ok": false, "message": "boom"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(500, body)]).await;
        let error = upload_report(
            &client(),
            request(&server.base_url, TOKEN, b"{}"),
            &RetryPolicy::immediate(),
        )
        .await
        .expect_err("必须失败");
        assert_eq!(error.kind, UploadErrorKind::Failed);
        assert_eq!(error.code(), codes::UPLOAD_FAILED);
        // 初始尝试 + 3 次重试 = 4 次请求
        assert_eq!(server.requests().len(), 4);
    }

    #[tokio::test]
    async fn maps_invalid_token_without_retry() {
        let body = serde_json::json!({"ok": false, "code": "invalid_token"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(400, body)]).await;
        let error = upload_report(
            &client(),
            request(&server.base_url, TOKEN, b"{}"),
            &RetryPolicy::immediate(),
        )
        .await
        .expect_err("必须失败");
        assert_eq!(error.kind, UploadErrorKind::TokenExpired);
        assert_eq!(error.code(), codes::UPLOAD_TOKEN_EXPIRED);
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn maps_ticket_closed() {
        let body = serde_json::json!({"ok": false, "code": "ticket_closed"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(409, body)]).await;
        let error = upload_report(
            &client(),
            request(&server.base_url, TOKEN, b"{}"),
            &RetryPolicy::immediate(),
        )
        .await
        .expect_err("必须失败");
        assert_eq!(error.kind, UploadErrorKind::TicketClosed);
        assert_eq!(error.code(), codes::UPLOAD_TICKET_CLOSED);
    }

    #[tokio::test]
    async fn rejects_fake_success_responses() {
        let cases = [
            MockResponse {
                status: 200,
                content_type: "text/html".to_string(),
                body: "<html>OK</html>".to_string(),
            },
            MockResponse::json(200, "{}".to_string()),
            MockResponse::json(200, "{\"ok\":true,\"code\":\"\"}".to_string()),
        ];
        for response in cases {
            let server = spawn_http_mock(vec![response]).await;
            let error = upload_report(
                &client(),
                request(&server.base_url, TOKEN, b"{}"),
                &RetryPolicy::immediate(),
            )
            .await
            .expect_err("假成功必须失败");
            assert_eq!(error.kind, UploadErrorKind::Failed);
            assert_eq!(server.requests().len(), 4, "假成功应重试后兜底导出");
        }
    }

    #[test]
    fn exports_report_file() {
        let dir = TempDir::new();
        let path = export_report_at(
            dir.path(),
            b"{\"schema_version\":1}",
            Some("ZX-20260308-0001"),
        )
        .expect("导出应成功");
        assert!(path.exists());
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        assert!(name.starts_with("sdu-net-scanner-ZX-20260308-0001-"));
        assert!(name.ends_with(".json"));
    }

    #[test]
    fn export_filename_is_sanitized() {
        assert_eq!(sanitize_filename("ZX/../../evil"), "ZXevil");
        assert_eq!(sanitize_filename(""), "");
    }

    /// A11（组件/单测层）：mock 服务端持续 500 → 上传失败 → 导出文件为合法报告 JSON。
    #[tokio::test]
    async fn mock_upload_failure_exports_valid_report_json() {
        let body = serde_json::json!({"ok": false, "message": "boom"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(500, body)]).await;
        let built = crate::report::build_trimmed(crate::report::ReportInput {
            ticket_no: Some("ZX-20260308-0001"),
            snapshot: None,
        })
        .expect("组装报告");
        let error = upload_report(
            &client(),
            request(&server.base_url, TOKEN, &built.bytes),
            &RetryPolicy::immediate(),
        )
        .await
        .expect_err("mock 持续 500 必须失败");
        assert_eq!(error.code(), codes::UPLOAD_FAILED);
        assert_eq!(server.requests().len(), 4, "初始 + 3 次重试");

        // 失败兜底：导出文件存在且为合法报告 JSON（schema_version/ticket 可读）。
        let dir = TempDir::new();
        let path = export_report_at(dir.path(), &built.bytes, built.ticket_no.as_deref())
            .expect("失败必须导出兜底文件");
        assert!(path.exists());
        let value: Value = serde_json::from_slice(&std::fs::read(&path).expect("读取导出文件"))
            .expect("导出文件必须是合法 JSON");
        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["ticket"]["no"], "ZX-20260308-0001");
    }
}
