//! 客户端 IPC 共享边界：错误类型、命令 DTO 与 Tauri 命令实现。
//!
//! 命令名/字段严格按 docs/step1/ipc-contract.md 实现（snake_case、无 float）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use thiserror::Error;

use crate::config::import::{self, ImportPreview, PendingImport};
use crate::config::store::ConfigStore;
use crate::config::CurrentConfigView;
use crate::platform::{self, PlatformStatus};

/// IPC 错误码（与 ipc-contract §1 保持一致；覆盖全部命令，分任务逐步使用）。
#[allow(dead_code)]
pub mod codes {
    /// 配置结构非法。
    pub const CONFIG_INVALID: &str = "config_invalid";
    /// 配置签名被篡改。
    pub const CONFIG_TAMPERED: &str = "config_tampered";
    /// 配置已过期。
    pub const CONFIG_EXPIRED: &str = "config_expired";
    /// 导入码已过期。
    pub const CONFIG_CODE_EXPIRED: &str = "config_code_expired";
    /// 导入码已使用。
    pub const CONFIG_CODE_USED: &str = "config_code_used";
    /// 配置网络请求失败。
    pub const CONFIG_NETWORK: &str = "config_network";
    /// 服务地址不在白名单/非 https。
    pub const CONFIG_SERVER_UNSAFE: &str = "config_server_unsafe";
    /// 导入/兑换时工单已结束。
    pub const CONFIG_TICKET_CLOSED: &str = "config_ticket_closed";
    /// 采集失败。
    pub const COLLECT_FAILED: &str = "collect_failed";
    /// 上传失败。
    pub const UPLOAD_FAILED: &str = "upload_failed";
    /// 上传令牌过期。
    pub const UPLOAD_TOKEN_EXPIRED: &str = "upload_token_expired";
    /// 工单已结束。
    pub const UPLOAD_TICKET_CLOSED: &str = "upload_ticket_closed";
    /// 导出报告失败。
    pub const EXPORT_FAILED: &str = "export_failed";
    /// 内部错误。
    pub const INTERNAL: &str = "internal";
}

/// IPC 命令错误：序列化为 {"code": "...", "message": "..."}。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[error("{code}: {message}")]
pub struct AppError {
    /// 机器可读错误码。
    pub code: String,
    /// 面向日志/调试的说明（前端需映射为 service_logic §6 文案）。
    pub message: String,
}

impl AppError {
    /// 构造错误。
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// 配置结构非法。
    pub fn config_invalid(message: impl Into<String>) -> Self {
        Self::new(codes::CONFIG_INVALID, message)
    }

    /// 配置签名被篡改。
    pub fn config_tampered(message: impl Into<String>) -> Self {
        Self::new(codes::CONFIG_TAMPERED, message)
    }

    /// 配置已过期。
    pub fn config_expired(message: impl Into<String>) -> Self {
        Self::new(codes::CONFIG_EXPIRED, message)
    }

    /// 服务地址不安全。
    pub fn config_server_unsafe(message: impl Into<String>) -> Self {
        Self::new(codes::CONFIG_SERVER_UNSAFE, message)
    }

    /// 配置网络请求失败。
    pub fn config_network(message: impl Into<String>) -> Self {
        Self::new(codes::CONFIG_NETWORK, message)
    }

    /// 内部错误。
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(codes::INTERNAL, message)
    }
}

/// 应用级共享状态（Tauri manage）。
pub struct AppState {
    /// 当前配置存储。
    pub store: ConfigStore,
    /// 待确认导入（内存，不落盘；最多 8 条）。
    pending: Mutex<Vec<PendingImport>>,
    /// 预览 id 序号。
    pending_seq: AtomicU64,
    /// 复用 HTTP 客户端（超时 15s）。
    pub http: reqwest::Client,
}

impl AppState {
    /// 创建应用状态（安装 rustls 默认 provider）。
    pub fn new() -> Self {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .expect("构建 HTTP 客户端失败");
        Self {
            store: ConfigStore::default_store(),
            pending: Mutex::new(Vec::new()),
            pending_seq: AtomicU64::new(0),
            http,
        }
    }

    /// 生成预览 id（imp-1、imp-2 ...）。
    pub fn next_import_id(&self) -> String {
        let value = self.pending_seq.fetch_add(1, Ordering::Relaxed) + 1;
        format!("imp-{value}")
    }

    /// 暂存待确认导入（超过 8 条丢弃最旧）。
    pub fn push_pending(&self, pending: PendingImport) -> Result<(), AppError> {
        let mut list = self
            .pending
            .lock()
            .map_err(|_| AppError::internal("待确认导入状态锁不可用"))?;
        list.push(pending);
        if list.len() > 8 {
            list.remove(0);
        }
        Ok(())
    }

    /// 取出并移除待确认导入。
    pub fn take_pending(&self, import_id: &str) -> Option<PendingImport> {
        let mut list = self.pending.lock().ok()?;
        let position = list
            .iter()
            .position(|pending| pending.preview.import_id == import_id)?;
        Some(list.remove(position))
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// app_info 返回结构（ipc-contract §2.1）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    /// 应用名（Cargo 包名）。
    pub name: String,
    /// 应用版本（Cargo 包版本）。
    pub version: String,
    /// 当前平台标识。
    pub platform: String,
    /// 平台支持状态：{"kind":"supported"} 或 {"kind":"unsupported","reason":"..."}。
    pub platform_status: PlatformStatus,
}

/// ipc-contract §2.1：应用名 / 版本 / 平台 / 平台状态。
#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: env!("CARGO_PKG_NAME").to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: platform::current().name().to_string(),
        platform_status: platform::current().status(),
    }
}

/// ipc-contract §2.2：当前配置；独立模式返回 null。
#[tauri::command]
pub fn config_current(state: State<'_, AppState>) -> Result<Option<CurrentConfigView>, AppError> {
    state.store.current_view()
}

/// ipc-contract §2.3：解析导入文本并返回预览（不落盘）。
#[tauri::command]
pub async fn config_import_preview(
    state: State<'_, AppState>,
    text: String,
) -> Result<ImportPreview, AppError> {
    let import_id = state.next_import_id();
    let pending = import::prepare(&state.http, &text, import_id).await?;
    let preview = pending.preview.clone();
    state.push_pending(pending)?;
    Ok(preview)
}

/// ipc-contract §2.4：用户确认后保存为单一当前配置。
#[tauri::command]
pub fn config_import_confirm(
    state: State<'_, AppState>,
    import_id: String,
) -> Result<CurrentConfigView, AppError> {
    let pending = state
        .take_pending(&import_id)
        .ok_or_else(|| AppError::config_invalid("导入预览不存在或已失效，请重新导入"))?;
    import::commit(&state.store, &pending)
}

/// ipc-contract §2.5：清除配置，返回 null（独立模式）。
#[tauri::command]
pub fn config_clear(state: State<'_, AppState>) -> Result<(), AppError> {
    state.store.clear()
}

/// 注册深链处理器：收到 sdunetscanner:// 链接时准备预览并 emit import_pending。
pub fn setup_deep_link(app: &AppHandle) {
    use tauri_plugin_deep_link::DeepLinkExt;

    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        for url in event.urls() {
            let text = url.to_string();
            let handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                handle_deep_link(&handle, text).await;
            });
        }
    });
}

async fn handle_deep_link(app: &AppHandle, text: String) {
    let state = app.state::<AppState>();
    let import_id = state.next_import_id();
    match import::prepare(&state.http, &text, import_id).await {
        Ok(pending) => {
            let preview = pending.preview.clone();
            if state.push_pending(pending).is_err() {
                tracing::warn!("待确认导入队列写入失败，跳过 import_pending 事件");
                return;
            }
            // 事件 payload：{import_id, preview}（preview 为完整 ImportPreview）。
            let payload = serde_json::json!({
                "import_id": preview.import_id,
                "preview": preview,
            });
            if let Err(err) = app.emit("import_pending", payload) {
                tracing::warn!(%err, "emit import_pending 失败");
            }
        }
        Err(err) => {
            tracing::info!(code = %err.code, "深链导入预览失败");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::signature;
    use crate::config::test_support::{base_payload, TestSigner};
    use proptest::prelude::*;

    #[test]
    fn error_serializes_to_contract_shape() {
        let error = AppError::config_invalid("bad");
        let value = serde_json::to_value(&error).expect("必须可序列化");
        assert_eq!(
            value,
            serde_json::json!({"code": "config_invalid", "message": "bad"})
        );
    }

    #[test]
    fn app_info_matches_contract() {
        let info = app_info();
        assert_eq!(info.name, env!("CARGO_PKG_NAME"));
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.platform, platform::current().name());
        let value = serde_json::to_value(&info).expect("必须可序列化");
        assert_eq!(value["platform"], serde_json::json!(info.platform));
        assert_eq!(
            value["platform_status"]["kind"],
            serde_json::json!("supported")
        );
    }

    proptest! {
        #[test]
        fn app_info_json_contains_contract_fields(
            name in "[a-zA-Z0-9 _-]{1,32}",
            version in "[0-9]{1,3}[.][0-9]{1,3}[.][0-9]{1,3}",
        ) {
            let info = AppInfo {
                name,
                version,
                platform: "windows".to_string(),
                platform_status: PlatformStatus::Supported,
            };
            let value = serde_json::to_value(&info).expect("序列化 AppInfo 必须成功");
            prop_assert_eq!(value["name"].as_str(), Some(info.name.as_str()));
            prop_assert_eq!(value["version"].as_str(), Some(info.version.as_str()));
            prop_assert_eq!(value["platform_status"]["kind"].as_str(), Some("supported"));
        }
    }

    #[test]
    fn pending_import_queue_roundtrip() {
        let state = AppState::new();
        let signer = TestSigner::new("test-ipc-pending");
        let verified =
            signature::verify_envelope(&signer.envelope(base_payload())).expect("合法信封");
        let pending = import::PendingImport {
            preview: import::ImportPreview {
                import_id: "imp-1".to_string(),
                kind: "offline_envelope".to_string(),
                ticket_no: "ZX-20260308-0001".to_string(),
                campus_code: "ZX".to_string(),
                campus_name: "中心校区".to_string(),
                server_host: "net-tool.test.invalid".to_string(),
                expires_at: "2026-12-20T00:00:00Z".to_string(),
                kid: "test-ipc-pending".to_string(),
                requires_network: false,
                warnings: Vec::new(),
            },
            verified,
        };
        state.push_pending(pending).expect("入队应成功");
        assert!(state.take_pending("imp-1").is_some());
        assert!(state.take_pending("imp-1").is_none());
    }

    #[test]
    fn pending_import_queue_caps_entries() {
        let state = AppState::new();
        for index in 0..10 {
            let signer = TestSigner::new(&format!("test-ipc-cap-{index}"));
            let verified =
                signature::verify_envelope(&signer.envelope(base_payload())).expect("合法信封");
            state
                .push_pending(import::PendingImport {
                    preview: import::ImportPreview {
                        import_id: format!("imp-{index}"),
                        kind: "offline_envelope".to_string(),
                        ticket_no: "ZX-20260308-0001".to_string(),
                        campus_code: "ZX".to_string(),
                        campus_name: "中心校区".to_string(),
                        server_host: "net-tool.test.invalid".to_string(),
                        expires_at: "2026-12-20T00:00:00Z".to_string(),
                        kid: format!("test-ipc-cap-{index}"),
                        requires_network: false,
                        warnings: Vec::new(),
                    },
                    verified,
                })
                .expect("入队应成功");
        }
        assert!(state.take_pending("imp-0").is_none(), "最旧预览应被丢弃");
        assert!(state.take_pending("imp-9").is_some());
    }
}
