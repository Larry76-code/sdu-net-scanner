//! 配置导入识别与预览（深链 / 剪贴板文本 / 离线信封 / 裸导入码）。
//!
//! 契约：ipc-contract §2.3-2.4；导入先预览（不落盘），用户确认后由 store 保存。
//! 深链格式：sdunetscanner://import?code=<code>&srv=<base64url(https://...)>
//! 离线信封可通过深链 cfg=<base64url(envelope JSON)> 或直接粘贴 JSON。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::config::default_server;
use crate::config::exchange;
use crate::config::signature::{self, VerifiedEnvelope};
use crate::config::store::ConfigStore;
use crate::config::{ConfigPayload, CurrentConfigView};
use crate::encoding;
use crate::ipc::{codes, AppError};

/// 导入类型（ipc-contract §2.3 的 kind 取值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    /// 深链/剪贴板中的一次性导入码。
    ImportCodeLink,
    /// 离线签名信封（无需联网）。
    OfflineEnvelope,
    /// 裸导入码（使用内置默认服务地址换取）。
    RawCode,
}

impl ImportKind {
    /// 契约字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImportCodeLink => "import_code_link",
            Self::OfflineEnvelope => "offline_envelope",
            Self::RawCode => "raw_code",
        }
    }
}

/// 识别结果。
#[derive(Debug, Clone, PartialEq)]
pub enum DetectedInput {
    /// 深链：code 或 cfg（内联信封）。
    DeepLink {
        /// 一次性导入码。
        code: Option<String>,
        /// base64url 编码的服务地址。
        srv: Option<String>,
        /// 内联信封 JSON。
        envelope: Option<Value>,
    },
    /// 直接粘贴的签名信封 JSON。
    Envelope(Value),
    /// 裸导入码。
    RawCode(String),
}

/// 导入预览（ipc-contract §2.3）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportPreview {
    /// 预览 id（确认时回传）。
    pub import_id: String,
    /// 导入类型。
    pub kind: String,
    /// 工单号。
    pub ticket_no: String,
    /// 校区 code。
    pub campus_code: String,
    /// 校区名称。
    pub campus_name: String,
    /// 上报服务器主机。
    pub server_host: String,
    /// 配置过期时间。
    pub expires_at: String,
    /// 签名 kid。
    pub kid: String,
    /// 是否需要联网换取（导入码为 true）。
    pub requires_network: bool,
    /// 警告列表（M1 恒为空）。
    pub warnings: Vec<String>,
}

/// 待确认导入（内存中保存，不落盘）。
#[derive(Debug, Clone)]
pub struct PendingImport {
    /// 预览。
    pub preview: ImportPreview,
    /// 已验证信封。
    pub verified: VerifiedEnvelope,
}

/// 导入识别：把剪贴板/深链文本分类。
pub fn detect(text: &str) -> Result<DetectedInput, AppError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(AppError::config_invalid("配置内容为空"));
    }
    if trimmed.starts_with('{') {
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|err| AppError::config_invalid(format!("配置 JSON 无法解析: {err}")))?;
        return Ok(DetectedInput::Envelope(value));
    }
    if let Some(link) = extract_deep_link(trimmed) {
        return parse_deep_link(link);
    }
    if is_raw_code(trimmed) {
        return Ok(DetectedInput::RawCode(trimmed.to_string()));
    }
    Err(AppError::config_invalid(
        "剪贴板内容不是有效的配置链接/配置",
    ))
}

fn extract_deep_link(text: &str) -> Option<&str> {
    const PREFIX: &str = "sdunetscanner://";
    let start = text.find(PREFIX)?;
    let candidate = &text[start..];
    let end = candidate
        .find(|ch: char| ch.is_whitespace())
        .unwrap_or(candidate.len());
    let mut link = &candidate[..end];
    while let Some(last) = link.chars().last() {
        let is_trailing = matches!(
            last,
            '。' | '，' | '；' | '！' | '？' | '、' | '）' | '】' | '」' | '》'
        );
        if is_trailing {
            link = &link[..link.len() - last.len_utf8()];
        } else {
            break;
        }
    }
    if link.is_empty() {
        None
    } else {
        Some(link)
    }
}

fn parse_deep_link(link: &str) -> Result<DetectedInput, AppError> {
    let url = Url::parse(link).map_err(|_| AppError::config_invalid("配置链接格式无效"))?;
    if url.scheme() != "sdunetscanner" {
        return Err(AppError::config_invalid("配置链接协议不是 sdunetscanner"));
    }
    if let Some(host) = url.host_str() {
        if host != "import" {
            return Err(AppError::config_invalid("配置链接入口不是 import"));
        }
    }
    let mut code: Option<String> = None;
    let mut srv: Option<String> = None;
    let mut envelope: Option<Value> = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" if !value.trim().is_empty() => code = Some(value.trim().to_string()),
            "srv" if !value.trim().is_empty() => srv = Some(value.trim().to_string()),
            "cfg" if !value.trim().is_empty() => {
                let decoded = encoding::decode_b64url_string(&value).ok_or_else(|| {
                    AppError::config_invalid("配置链接中的内联配置不是合法 base64url")
                })?;
                let parsed: Value = serde_json::from_str(&decoded)
                    .map_err(|_| AppError::config_invalid("配置链接中的内联配置不是合法 JSON"))?;
                envelope = Some(parsed);
            }
            _ => {}
        }
    }
    if envelope.is_some() {
        return Ok(DetectedInput::DeepLink {
            code: None,
            srv,
            envelope,
        });
    }
    if code.is_none() {
        return Err(AppError::config_invalid("配置链接缺少导入码"));
    }
    Ok(DetectedInput::DeepLink {
        code,
        srv,
        envelope: None,
    })
}

fn is_raw_code(text: &str) -> bool {
    let mut has_letter = false;
    for ch in text.chars() {
        if ch.is_ascii_uppercase() {
            has_letter = true;
        } else if !ch.is_ascii_digit() {
            return false;
        }
    }
    has_letter && (6..=64).contains(&text.chars().count())
}

/// 解析并校验 srv 参数（base64url 或明文 URL）；返回受信任的服务地址。
fn resolve_server(srv: Option<&str>) -> Result<Url, AppError> {
    match srv {
        Some(raw) => {
            let decoded = encoding::decode_b64url_string(raw).unwrap_or_else(|| raw.to_string());
            default_server::validate_server_hint(&decoded)
        }
        None => default_server::effective_base_url().ok_or_else(|| {
            AppError::config_server_unsafe("无法确定配置服务地址，请使用工单页复制完整配置链接")
        }),
    }
}

/// 处理导入文本：识别 -> （导入码则联网换取）-> 验签 -> 生成预览（不落盘）。
pub async fn prepare(
    client: &reqwest::Client,
    text: &str,
    import_id: String,
) -> Result<PendingImport, AppError> {
    let detected = detect(text)?;
    match detected {
        DetectedInput::Envelope(envelope) => {
            let verified = signature::verify_envelope(&envelope)?;
            Ok(build_pending(
                import_id,
                ImportKind::OfflineEnvelope,
                verified,
            ))
        }
        DetectedInput::DeepLink {
            code,
            srv,
            envelope,
        } => {
            if let Some(envelope) = envelope {
                let verified = signature::verify_envelope(&envelope)?;
                return Ok(build_pending(
                    import_id,
                    ImportKind::OfflineEnvelope,
                    verified,
                ));
            }
            let code = code.ok_or_else(|| AppError::config_invalid("配置链接缺少导入码"))?;
            let server = resolve_server(srv.as_deref())?;
            let envelope = exchange::exchange_code(client, &server, &code).await?;
            let verified = signature::verify_envelope(&envelope)?;
            Ok(build_pending(
                import_id,
                ImportKind::ImportCodeLink,
                verified,
            ))
        }
        DetectedInput::RawCode(code) => {
            let server = resolve_server(None)?;
            let envelope = exchange::exchange_code(client, &server, &code).await?;
            let verified = signature::verify_envelope(&envelope)?;
            Ok(build_pending(import_id, ImportKind::RawCode, verified))
        }
    }
}

fn build_pending(import_id: String, kind: ImportKind, verified: VerifiedEnvelope) -> PendingImport {
    let payload = &verified.payload;
    let preview = ImportPreview {
        import_id,
        kind: kind.as_str().to_string(),
        ticket_no: payload.ticket_no().to_string(),
        campus_code: payload.campus_code().to_string(),
        campus_name: payload.campus_name(),
        server_host: payload.server_host(),
        expires_at: payload.exp.clone(),
        kid: verified.kid.clone(),
        requires_network: matches!(kind, ImportKind::ImportCodeLink | ImportKind::RawCode),
        warnings: Vec::new(),
    };
    PendingImport { preview, verified }
}

/// 用户确认后保存为当前配置（覆盖旧配置，D30）。
pub fn commit(store: &ConfigStore, pending: &PendingImport) -> Result<CurrentConfigView, AppError> {
    store.save(&pending.verified, &pending.preview.kind)
}

/// 供展示的当前配置（payload + kid）。
pub fn payload_of(verified: &VerifiedEnvelope) -> &ConfigPayload {
    &verified.payload
}

/// 错误码入口（导入相关 409 映射）。
pub fn ticket_closed_code() -> &'static str {
    codes::CONFIG_TICKET_CLOSED
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::{
        base_payload, spawn_http_mock, vector_envelope, MockResponse, TempDir, TestSigner,
    };
    use crate::encoding;
    use serde_json::json;

    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("构建 HTTP 客户端")
    }

    fn link_with_srv(code: &str, srv: &str) -> String {
        format!(
            "sdunetscanner://import?code={}&srv={}",
            code,
            encoding::encode_b64url(srv.as_bytes())
        )
    }

    #[test]
    fn detects_deep_link_with_code() {
        let detected =
            detect(&link_with_srv("K7F3Q2M9XZ", "http://127.0.0.1:8765")).expect("深链应识别");
        match detected {
            DetectedInput::DeepLink {
                code,
                srv,
                envelope,
            } => {
                assert_eq!(code.as_deref(), Some("K7F3Q2M9XZ"));
                assert!(srv.is_some());
                assert!(envelope.is_none());
            }
            other => panic!("识别结果错误: {other:?}"),
        }
    }

    #[test]
    fn detects_clipboard_wrapper_text() {
        let text = format!(
            "【SDU 网络诊断配置】工单 ZX-20260308-0001；打开工具后从剪贴板导入。{}",
            link_with_srv("K7F3Q2M9XZ", "http://127.0.0.1:8765")
        );
        let detected = detect(&text).expect("包装文本应识别出深链");
        assert!(matches!(detected, DetectedInput::DeepLink { .. }));
    }

    #[test]
    fn detects_raw_code() {
        let detected = detect("K7F3Q2M9XZ").expect("裸导入码应识别");
        assert_eq!(detected, DetectedInput::RawCode("K7F3Q2M9XZ".to_string()));
    }

    #[test]
    fn detects_offline_envelope_json() {
        let text = serde_json::to_string(&vector_envelope()).expect("序列化");
        let detected = detect(&text).expect("离线信封应识别");
        assert!(matches!(detected, DetectedInput::Envelope(_)));
    }

    #[test]
    fn detects_inline_cfg_deep_link() {
        let envelope = vector_envelope();
        let cfg =
            encoding::encode_b64url(serde_json::to_vec(&envelope).expect("序列化").as_slice());
        let link = format!("sdunetscanner://import?cfg={cfg}");
        let detected = detect(&link).expect("内联配置深链应识别");
        match detected {
            DetectedInput::DeepLink { envelope, .. } => assert!(envelope.is_some()),
            other => panic!("识别结果错误: {other:?}"),
        }
    }

    #[test]
    fn rejects_unrelated_text() {
        let error = detect("hello world").expect_err("无关文本必须拒绝");
        assert_eq!(error.code, codes::CONFIG_INVALID);
    }

    #[tokio::test]
    async fn previews_offline_envelope_without_network() {
        let signer = TestSigner::new("test-import-offline");
        let envelope = signer.envelope(base_payload());
        let text = serde_json::to_string(&envelope).expect("序列化");
        let pending = prepare(&client(), &text, "imp-test".to_string())
            .await
            .expect("离线信封预览应成功");
        assert_eq!(pending.preview.kind, "offline_envelope");
        assert!(!pending.preview.requires_network);
        assert_eq!(pending.preview.ticket_no, "ZX-20260308-0001");
        assert_eq!(pending.preview.campus_name, "中心校区");
        assert_eq!(pending.preview.server_host, "net-tool.test.invalid");
    }

    #[tokio::test]
    async fn rejects_tampered_offline_envelope() {
        let signer = TestSigner::new("test-import-tampered");
        let mut envelope = signer.envelope(base_payload());
        envelope["payload"]["ticket"]["no"] = json!("ZX-19990101-9999");
        let error = prepare(
            &client(),
            &serde_json::to_string(&envelope).expect("序列化"),
            "imp-test".to_string(),
        )
        .await
        .expect_err("篡改必须拒绝");
        assert_eq!(error.code, codes::CONFIG_TAMPERED);
    }

    #[tokio::test]
    async fn rejects_unsafe_srv() {
        let link = link_with_srv("K7F3Q2M9XZ", "https://evil.example.com");
        let error = prepare(&client(), &link, "imp-test".to_string())
            .await
            .expect_err("非白名单 srv 必须拒绝");
        assert_eq!(error.code, codes::CONFIG_SERVER_UNSAFE);
    }

    #[tokio::test]
    async fn previews_import_code_via_loopback_server() {
        let signer = TestSigner::new("test-import-code");
        let envelope = signer.envelope(base_payload());
        let body = json!({"ok": true, "config": envelope}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(200, body)]).await;
        let link = link_with_srv("K7F3Q2M9XZ", &server.base_url);
        let pending = prepare(&client(), &link, "imp-test".to_string())
            .await
            .expect("导入码预览应成功");
        assert_eq!(pending.preview.kind, "import_code_link");
        assert!(pending.preview.requires_network);
        assert_eq!(pending.preview.kid, "test-import-code");
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/api/net-tool/import");
    }

    #[tokio::test]
    async fn failed_import_keeps_existing_config() {
        let dir = TempDir::new();
        let store = ConfigStore::at(dir.path());
        let signer = TestSigner::new("test-import-keep");
        let valid = signer.envelope(base_payload());
        let verified = signature::verify_envelope(&valid).expect("合法");
        store.save(&verified, "initial").expect("保存初始配置");

        // 篡改导入失败：不落盘、不改原配置。
        let mut tampered = signer.envelope(base_payload());
        tampered["payload"]["ticket"]["no"] = json!("ZX-19990101-9999");
        let error = prepare(
            &client(),
            &serde_json::to_string(&tampered).expect("序列化"),
            "imp-bad".to_string(),
        )
        .await
        .expect_err("必须失败");
        assert_eq!(error.code, codes::CONFIG_TAMPERED);
        let current = store.load().expect("读取原配置").expect("原配置必须存在");
        assert_eq!(current.payload.ticket.no, "ZX-20260308-0001");
        assert_eq!(current.source, "initial");
    }

    #[tokio::test]
    async fn confirm_commits_pending_import() {
        let dir = TempDir::new();
        let store = ConfigStore::at(dir.path());
        let signer = TestSigner::new("test-import-confirm");
        let envelope = signer.envelope(base_payload());
        let text = serde_json::to_string(&envelope).expect("序列化");
        let pending = prepare(&client(), &text, "imp-1".to_string())
            .await
            .expect("预览应成功");
        let view = commit(&store, &pending).expect("确认保存应成功");
        assert_eq!(view.ticket_no, "ZX-20260308-0001");
        let loaded = store.load().expect("读取").expect("必须存在");
        assert_eq!(loaded.source, "offline_envelope");
    }
}
