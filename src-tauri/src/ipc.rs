//! 客户端 IPC 共享边界：错误类型、命令 DTO 与 Tauri 命令实现。
//!
//! 命令名/字段严格按 docs/step1/ipc-contract.md 实现（snake_case、无 float）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use thiserror::Error;

use crate::collect::full::{
    self as full_collect, CollectContext, CollectFull, CollectTarget, ManualLocation,
    OwnedCollectEngines,
};
use crate::collect::{self, CollectSnapshot, NetworkTargets};
use crate::config::import::{self, ImportPreview, PendingImport};
use crate::config::store::ConfigStore;
use crate::config::{default_server, CurrentConfigView};
use crate::fix::{self, FixApplyRequest, FixApplyResult, FixItem};
use crate::platform::{self, PlatformStatus};
use crate::probe::precheck::SystemProbe;
use crate::report::{self, BuiltReport};
use crate::upload::{self, RetryPolicy};
use crate::version::{self, VersionInfo};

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
    /// 应用数据目录（配置/报告导出/未上传报告同根）。
    data_root: std::path::PathBuf,
    /// 当前配置存储。
    pub store: ConfigStore,
    /// 待确认导入（内存，不落盘；最多 8 条）。
    pending: Mutex<Vec<PendingImport>>,
    /// 预览 id 序号。
    pending_seq: AtomicU64,
    /// 复用 HTTP 客户端（超时 15s）。
    pub http: reqwest::Client,
    /// 最近一次采集快照（T13 采集命令填充）。
    last_collect: Mutex<Option<CollectSnapshot>>,
    /// 最近一次组装的报告（上传失败导出时保证同一 hash）。
    last_report: Mutex<Option<BuiltReport>>,
    /// 最近一次全量采集（T16/T17，供报告组装）。
    last_full: Mutex<Option<CollectFull>>,
    /// 正在进行的采集取消令牌（run_id -> AtomicBool）。
    collect_cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// 手动定位（location_manual_set 写入报告草稿）。
    manual_location: Mutex<Option<ManualLocation>>,
    /// 修复记录（fix_apply 写入报告 fixes 分区）。
    fixes: Mutex<Vec<serde_json::Value>>,
}

impl AppState {
    /// 创建应用状态（安装 rustls 默认 provider）。
    pub fn new() -> Self {
        Self::with_data_root(crate::config::default_server::data_root())
    }

    /// 使用指定数据目录创建应用状态（测试/注入用；配置、导出与未上传报告同根）。
    pub fn with_data_root(root: std::path::PathBuf) -> Self {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let http = crate::http::client_with_timeout(Duration::from_secs(15));
        Self {
            store: ConfigStore::at(root.clone()),
            data_root: root,
            pending: Mutex::new(Vec::new()),
            pending_seq: AtomicU64::new(0),
            http,
            last_collect: Mutex::new(None),
            last_report: Mutex::new(None),
            last_full: Mutex::new(None),
            collect_cancels: Mutex::new(HashMap::new()),
            manual_location: Mutex::new(None),
            fixes: Mutex::new(Vec::new()),
        }
    }

    /// 应用数据目录（报告导出 / 未上传报告 / 配置同根）。
    pub fn data_root(&self) -> &std::path::Path {
        &self.data_root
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

    /// 更新最近一次采集快照（T13 collect_minimal 使用）。
    pub fn set_collect(&self, snapshot: CollectSnapshot) {
        if let Ok(mut slot) = self.last_collect.lock() {
            *slot = Some(snapshot);
        }
        // 新采集后失效旧报告，避免导出/上传复用上一轮报告。
        if let Ok(mut slot) = self.last_report.lock() {
            *slot = None;
        }
    }

    /// 读取最近一次采集快照。
    pub fn collect_snapshot(&self) -> Option<CollectSnapshot> {
        self.last_collect.lock().ok().and_then(|slot| slot.clone())
    }

    /// 缓存最近一次组装的报告。
    pub fn cache_report(&self, built: BuiltReport) {
        if let Ok(mut slot) = self.last_report.lock() {
            *slot = Some(built);
        }
    }

    /// 读取缓存的报告。
    pub fn cached_report(&self) -> Option<BuiltReport> {
        self.last_report.lock().ok().and_then(|slot| slot.clone())
    }

    /// 保存最近一次全量采集结果。
    pub fn set_full(&self, full: CollectFull) {
        if let Ok(mut slot) = self.last_full.lock() {
            *slot = Some(full);
        }
        if let Ok(mut slot) = self.last_report.lock() {
            *slot = None;
        }
    }

    /// 读取最近一次全量采集结果。
    pub fn full_snapshot(&self) -> Option<CollectFull> {
        self.last_full.lock().ok().and_then(|slot| slot.clone())
    }

    /// 注册采集取消令牌。
    pub fn register_collect(&self, run_id: &str) -> Arc<AtomicBool> {
        let token = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.collect_cancels.lock() {
            map.insert(run_id.to_string(), token.clone());
        }
        token
    }

    /// 请求取消采集（返回是否找到对应 run）。
    pub fn request_cancel(&self, run_id: &str) -> bool {
        self.collect_cancels
            .lock()
            .ok()
            .and_then(|map| map.get(run_id).cloned())
            .map(|token| {
                token.store(true, Ordering::SeqCst);
                true
            })
            .unwrap_or(false)
    }

    /// 采集结束后清理取消令牌。
    pub fn clear_collect_cancel(&self, run_id: &str) {
        if let Ok(mut map) = self.collect_cancels.lock() {
            map.remove(run_id);
        }
    }

    /// 写入手动定位（T17 location_manual_set 使用），并同步最近一次全量采集。
    pub fn set_manual_location(&self, manual: ManualLocation) {
        if let Ok(mut slot) = self.manual_location.lock() {
            *slot = Some(manual.clone());
        }
        if let Ok(mut slot) = self.last_full.lock() {
            if let Some(full) = slot.as_mut() {
                full.location.manual = Some(manual);
            }
        }
    }

    /// 读取手动定位。
    pub fn manual_location(&self) -> Option<ManualLocation> {
        self.manual_location
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    /// 追加一条修复记录（报告 fixes 分区，并同步最近一次全量采集）。
    pub fn record_fix(&self, record: serde_json::Value) {
        if let Ok(mut list) = self.fixes.lock() {
            list.push(record);
            let snapshot = list.clone();
            if let Ok(mut slot) = self.last_full.lock() {
                if let Some(full) = slot.as_mut() {
                    full.fixes = snapshot;
                }
            }
        }
        // 修复后旧报告（上传失败导出缓存）失效，重新组装以包含 fixes。
        if let Ok(mut slot) = self.last_report.lock() {
            *slot = None;
        }
    }

    /// 读取修复记录（按执行顺序）。
    pub fn fixes(&self) -> Vec<serde_json::Value> {
        self.fixes
            .lock()
            .map(|list| list.clone())
            .unwrap_or_default()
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
#[tauri::command(rename_all = "snake_case")]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: env!("CARGO_PKG_NAME").to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: platform::current().name().to_string(),
        platform_status: platform::current().status(),
    }
}

/// ipc-contract §2.2：当前配置；独立模式返回 null。
#[tauri::command(rename_all = "snake_case")]
pub fn config_current(state: State<'_, AppState>) -> Result<Option<CurrentConfigView>, AppError> {
    state.store.current_view()
}

/// ipc-contract §2.3：解析导入文本并返回预览（不落盘）。
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
pub fn config_clear(state: State<'_, AppState>) -> Result<(), AppError> {
    state.store.clear()
}

/// report_build_and_upload 返回结构（ipc-contract §2.7）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportUploadResult {
    /// 是否上传成功。
    pub ok: bool,
    /// 报告短码。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// 工单号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket_no: Option<String>,
    /// 严重级别。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict_level: Option<String>,
    /// 摘要。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// 异常数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_count: Option<u64>,
    /// 报告字节数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_bytes: Option<usize>,
    /// 报告 hash。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_hash: Option<String>,
    /// 工单 URL（相对路径，服务端可省略）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket_url: Option<String>,
    /// 失败兜底导出路径（失败时非空）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_path: Option<String>,
    /// 失败错误。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<AppError>,
}

impl ReportUploadResult {
    /// 成功结果。
    pub fn success(built: &BuiltReport, success: upload::UploadSuccess) -> Self {
        Self {
            ok: true,
            code: success.code,
            ticket_no: success.ticket_no.or_else(|| built.ticket_no.clone()),
            verdict_level: success
                .verdict_level
                .or_else(|| Some(built.verdict_level.clone())),
            summary: success.summary.or_else(|| Some(built.summary.clone())),
            issue_count: success.issue_count.or(Some(built.issue_count)),
            report_bytes: Some(built.bytes.len()),
            report_hash: Some(built.hash.clone()),
            ticket_url: success.ticket_url,
            saved_path: None,
            error: None,
        }
    }

    /// 失败结果（必须有非空 saved_path，BR-12）。
    pub fn failure(code: &str, message: &str, saved_path: std::path::PathBuf) -> Self {
        Self {
            ok: false,
            code: None,
            ticket_no: None,
            verdict_level: None,
            summary: None,
            issue_count: None,
            report_bytes: None,
            report_hash: None,
            ticket_url: None,
            saved_path: Some(saved_path.to_string_lossy().to_string()),
            error: Some(AppError::new(code, message)),
        }
    }
}

/// report_export 返回结构（ipc-contract §2.8）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportExportResult {
    /// 导出文件路径。
    pub path: String,
    /// 文件字节数。
    pub bytes: usize,
}

/// 组装报告所需的上下文（上传/导出/未上传报告持久化共用）。
struct AssembledReport {
    /// 已组装并裁剪的报告。
    built: BuiltReport,
    /// 当前配置（独立模式/配置损坏时为 None）。
    config: Option<crate::config::store::LoadedConfig>,
    /// 配置读取错误（损坏/过期时为 Some，用于失败兜底）。
    load_error: Option<AppError>,
}

/// 从当前应用状态组装报告（缓存快照 -> report -> 修复记录 -> 裁剪）。
fn assemble_report(state: &AppState) -> Result<AssembledReport, AppError> {
    let loaded = state.store.load();
    let (config, load_error) = match loaded {
        Ok(config) => (config, None),
        Err(err) => (None, Some(err)),
    };
    let ticket_no = config
        .as_ref()
        .map(|loaded| loaded.payload.ticket_no().to_string());
    let snapshot = state.collect_snapshot();
    let mut report_model = match state.full_snapshot() {
        Some(full) => report::build_from_full(ticket_no.as_deref(), &full),
        None => report::build_report(report::ReportInput {
            ticket_no: ticket_no.as_deref(),
            snapshot: snapshot.as_ref(),
        }),
    };
    // T17：修复记录写入报告 fixes 分区（BR-20 / ipc-contract §2A.3）。
    report_model.fixes = state.fixes();
    let limit = config
        .as_ref()
        .map(|loaded| loaded.payload.upload_max_bytes() as usize)
        .unwrap_or(report::MAX_REPORT_BYTES)
        .min(report::MAX_REPORT_BYTES);
    let built = report::finalize(report_model, limit)?;
    Ok(AssembledReport {
        built,
        config,
        load_error,
    })
}

/// 把报告写入 `pending-report.json`（A18/B10）；失败只记日志，不阻断主流程。
fn persist_pending_report(state: &AppState, built: &BuiltReport) {
    let record =
        match upload::pending::PendingReport::from_built(built, crate::timeutil::now_rfc3339()) {
            Ok(record) => record,
            Err(err) => {
                tracing::warn!(code = %err.code, "未上传报告构造失败，跳过落盘");
                return;
            }
        };
    match upload::pending::write_at(state.data_root(), &record) {
        Ok(path) => tracing::debug!(path = %path.display(), "未上传报告已落盘"),
        Err(err) => tracing::warn!(code = %err.code, "未上传报告落盘失败（不阻断主流程）"),
    }
}

/// 采集完成即落盘未上传报告：应用中途退出后下次启动可提示续传/重采（A18）。
fn persist_pending_after_collect(state: &AppState) {
    match assemble_report(state) {
        Ok(assembled) => persist_pending_report(state, &assembled.built),
        Err(err) => tracing::warn!(code = %err.code, "采集完成但报告组装失败，未落盘未上传报告"),
    }
}

/// 上传成功后清除未上传报告（失败只记日志）。
fn clear_pending_report(state: &AppState) {
    match upload::pending::clear_at(state.data_root()) {
        Ok(true) => tracing::info!("未上传报告已清除（上传成功）"),
        Ok(false) => {}
        Err(err) => tracing::warn!(code = %err.code, "清除未上传报告失败"),
    }
}

/// ipc-contract §2.7：组装报告并上传；失败时兜底导出（saved_path 非空）。
#[tauri::command(rename_all = "snake_case")]
pub async fn report_build_and_upload(
    state: State<'_, AppState>,
) -> Result<ReportUploadResult, AppError> {
    build_and_upload_report(state.inner(), None).await
}

/// `report_build_and_upload` 的核心实现（命令体；集成测试可注入上报基地址）。
///
/// - `base_url_override`：仅供自动化验收注入不可达地址（A11 失败兜底），正常调用为 None；
/// - 组装报告后先落盘 `pending-report.json`，上传成功再清除（A18/B10 中途退出续传）。
pub async fn build_and_upload_report(
    state: &AppState,
    base_url_override: Option<&str>,
) -> Result<ReportUploadResult, AppError> {
    let AssembledReport {
        built,
        config,
        load_error,
    } = assemble_report(state)?;
    state.cache_report(built.clone());
    // A18：先落盘未上传报告（上传/退出/导出失败都保留），上传成功后清除。
    persist_pending_report(state, &built);

    if let Some(err) = load_error {
        let path =
            upload::export_report_at(state.data_root(), &built.bytes, built.ticket_no.as_deref())?;
        let _ = crate::log::write_event(
            "warn",
            "upload",
            &[("result", "config_invalid"), ("code", &err.code)],
        );
        return Ok(ReportUploadResult::failure(&err.code, &err.message, path));
    }
    let Some(config) = config else {
        let path =
            upload::export_report_at(state.data_root(), &built.bytes, built.ticket_no.as_deref())?;
        let _ = crate::log::write_event("info", "upload", &[("result", "standalone_export")]);
        return Ok(ReportUploadResult::failure(
            codes::UPLOAD_FAILED,
            "未导入工单配置，无法自动上报（报告已导出，请登录网页上传）",
            path,
        ));
    };

    let request = upload::UploadRequest {
        base_url: base_url_override.unwrap_or(&config.payload.server.base_url),
        upload_path: &config.payload.server.upload_path,
        token: &config.payload.token.value,
        report_bytes: &built.bytes,
        report_hash: &built.hash,
        tool_version: report::TOOL_VERSION,
    };
    match upload::upload_report(&state.http, request, &RetryPolicy::default()).await {
        Ok(success) => {
            clear_pending_report(state);
            let bytes_text = built.bytes.len().to_string();
            let _ = crate::log::write_event(
                "info",
                "upload",
                &[("result", "ok"), ("bytes", bytes_text.as_str())],
            );
            Ok(ReportUploadResult::success(&built, success))
        }
        Err(err) => {
            // 失败保留 pending-report.json，同时导出兜底文件（BR-12 / A11）。
            let path = upload::export_report_at(
                state.data_root(),
                &built.bytes,
                built.ticket_no.as_deref(),
            )?;
            let _ = crate::log::write_event(
                "warn",
                "upload",
                &[("result", "failed"), ("code", err.code())],
            );
            Ok(ReportUploadResult::failure(err.code(), &err.message, path))
        }
    }
}

/// ipc-contract §2.8：导出报告 JSON（独立模式/上传失败兜底）。
#[tauri::command(rename_all = "snake_case")]
pub fn report_export(state: State<'_, AppState>) -> Result<ReportExportResult, AppError> {
    export_current_report(&state)
}

/// `report_export` 的核心实现（命令体；单元测试直接调用）。
///
/// 报告来源优先级（A27 独立模式导出必须与 UI/上传报告一致，不得是空壳 minimal）：
/// 1. 最近一次上传尝试缓存的报告——保证上传失败导出的文件与上传尝试同一 bytes/hash（BR-12）；
///    该缓存由 `build_and_upload_report` 组装，本身已优先使用 full 快照；
/// 2. 无缓存时重新组装 `assemble_report`：**full 快照优先**（`report::build_from_full`，
///    含 precheck/network.adapters/wifi/location/system/perf/traceroute/speed 真实分区，
///    ≤2MB 按 BR-16 裁剪）；
/// 3. 仅在无 full 快照时回退 minimal 采集快照（BR-05 降级 / 未采集）。
///
/// 导出成功后同步更新 `pending-report.json`（A18/B10：与 T27 续传逻辑一致）。
pub fn export_current_report(state: &AppState) -> Result<ReportExportResult, AppError> {
    let built = match state.cached_report() {
        Some(built) => built,
        None => assemble_report(state)?.built,
    };
    // 独立模式导出同样视为“未上传报告”，供下次启动续传提示（A18）。
    persist_pending_report(state, &built);
    let path =
        upload::export_report_at(state.data_root(), &built.bytes, built.ticket_no.as_deref())?;
    Ok(ReportExportResult {
        path: path.to_string_lossy().to_string(),
        bytes: built.bytes.len(),
    })
}

/// 未上传报告信息（`pending_report_get` 返回；不含完整报告内容）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReportInfo {
    /// 报告字节数。
    pub bytes: usize,
    /// 报告 canonical sha256（续传复用同一 hash）。
    pub hash: String,
    /// 工单号（独立模式为 None）。
    pub ticket_no: Option<String>,
    /// 报告生成时间（RFC3339）。
    pub created_at: String,
    /// 本机 pending 文件路径（UI 兜底提示用）。
    pub path: String,
}

/// ipc-contract §2.10：读取最近一次未上传报告；不存在/损坏返回 null（不阻塞启动）。
#[tauri::command(rename_all = "snake_case")]
pub fn pending_report_get(
    state: State<'_, AppState>,
) -> Result<Option<PendingReportInfo>, AppError> {
    pending_report_info(&state)
}

/// `pending_report_get` 的核心实现。
pub fn pending_report_info(state: &AppState) -> Result<Option<PendingReportInfo>, AppError> {
    match upload::pending::read_at(state.data_root()) {
        Ok(Some(record)) => Ok(Some(PendingReportInfo {
            bytes: record.bytes,
            hash: record.hash,
            ticket_no: record.ticket_no,
            created_at: record.created_at,
            path: upload::pending::path_at(state.data_root())
                .to_string_lossy()
                .to_string(),
        })),
        Ok(None) => Ok(None),
        Err(err) => {
            tracing::warn!(code = %err.code, "读取未上传报告失败（按无报告处理）");
            Ok(None)
        }
    }
}

/// ipc-contract §2.11：用同一报告 bytes/hash 重试上传；成功清除，失败保留 pending。
#[tauri::command(rename_all = "snake_case")]
pub async fn pending_report_retry(
    state: State<'_, AppState>,
) -> Result<ReportUploadResult, AppError> {
    retry_pending_report(&state).await
}

/// `pending_report_retry` 的核心实现（命令体；单元测试直接调用）。
pub async fn retry_pending_report(state: &AppState) -> Result<ReportUploadResult, AppError> {
    let pending_path = upload::pending::path_at(state.data_root());
    let Some(record) = upload::pending::read_at(state.data_root())? else {
        return Err(AppError::new(
            codes::UPLOAD_FAILED,
            "没有待续传的未上传报告",
        ));
    };
    // 续传必须复用同一报告：canonical 重编码 + hash 校验。
    let built = record.to_built()?;
    state.cache_report(built.clone());

    let loaded = state.store.load();
    let (config, load_error) = match loaded {
        Ok(config) => (config, None),
        Err(err) => (None, Some(err)),
    };
    if let Some(err) = load_error {
        let _ = crate::log::write_event(
            "warn",
            "upload",
            &[
                ("result", "pending_retry_config_invalid"),
                ("code", &err.code),
            ],
        );
        return Ok(ReportUploadResult::failure(
            &err.code,
            &err.message,
            pending_path,
        ));
    }
    let Some(config) = config else {
        return Ok(ReportUploadResult::failure(
            codes::UPLOAD_FAILED,
            "未导入工单配置，无法自动续传（未上传报告已保留，可导出后登录网页上传）",
            pending_path,
        ));
    };

    let request = upload::UploadRequest {
        base_url: &config.payload.server.base_url,
        upload_path: &config.payload.server.upload_path,
        token: &config.payload.token.value,
        report_bytes: &built.bytes,
        report_hash: &built.hash,
        tool_version: report::TOOL_VERSION,
    };
    match upload::upload_report(&state.http, request, &RetryPolicy::default()).await {
        Ok(success) => {
            clear_pending_report(state);
            let _ = crate::log::write_event("info", "upload", &[("result", "pending_retry_ok")]);
            Ok(ReportUploadResult::success(&built, success))
        }
        Err(err) => {
            // 失败保持 pending：报告未上传，下次启动/再次点击仍可续传（A18）。
            let _ = crate::log::write_event(
                "warn",
                "upload",
                &[("result", "pending_retry_failed"), ("code", err.code())],
            );
            Ok(ReportUploadResult::failure(
                err.code(),
                &err.message,
                pending_path,
            ))
        }
    }
}

/// ipc-contract §2.12：丢弃未上传报告；返回 {ok, cleared}。
#[tauri::command(rename_all = "snake_case")]
pub fn pending_report_discard(state: State<'_, AppState>) -> Result<serde_json::Value, AppError> {
    let cleared = discard_pending_report(&state)?;
    Ok(serde_json::json!({"ok": true, "cleared": cleared}))
}

/// `pending_report_discard` 的核心实现。
pub fn discard_pending_report(state: &AppState) -> Result<bool, AppError> {
    let cleared = upload::pending::clear_at(state.data_root())?;
    let _ = crate::log::write_event(
        "info",
        "upload",
        &[(
            "result",
            if cleared {
                "pending_discarded"
            } else {
                "pending_absent"
            },
        )],
    );
    Ok(cleared)
}

/// 启动时检测未上传报告：存在则 emit `pending_report_found`（A18/B10）。
///
/// 事件在 webview 完成前端订阅后送达（延迟 600ms）；前端启动时也会调用
/// `pending_report_get` 兜底，二者任一存在即可展示续传提示。
pub fn setup_pending_report(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        let state = handle.state::<AppState>();
        match upload::pending::read_at(state.data_root()) {
            Ok(Some(record)) => {
                let payload = record.event_payload();
                match handle.emit("pending_report_found", payload) {
                    Ok(()) => tracing::info!(
                        bytes = record.bytes,
                        ticket_no = record.ticket_no.as_deref().unwrap_or(""),
                        "启动发现未上传报告，已通知前端续传提示"
                    ),
                    Err(err) => tracing::warn!(%err, "emit pending_report_found 失败"),
                }
            }
            Ok(None) => {}
            Err(err) => tracing::warn!(code = %err.code, "启动检测未上传报告失败"),
        }
    });
}

/// collect_minimal 返回结构（ipc-contract §2.6）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectSummary {
    /// 采集 run_id。
    pub run_id: String,
    /// 开始时间。
    pub started_at: String,
    /// 结束时间。
    pub finished_at: String,
    /// 预检摘要。
    pub precheck: CollectPrecheckSummary,
    /// 网卡摘要。
    pub adapters: Vec<CollectAdapterSummary>,
    /// 系统信息摘要。
    pub system: CollectSystemSummary,
    /// 是否取消（M1 恒 false）。
    pub cancelled: bool,
}

/// 预检摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectPrecheckSummary {
    /// 分类 A/B/C。
    pub classification: String,
    /// 步骤。
    pub steps: Vec<CollectPrecheckStep>,
}

/// 预检步骤摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectPrecheckStep {
    /// 步骤 key。
    pub key: String,
    /// 是否可达。
    pub ok: bool,
    /// RTT 毫秒。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u64>,
}

/// 网卡摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectAdapterSummary {
    /// 名称。
    pub name: String,
    /// 类型。
    #[serde(rename = "type")]
    pub adapter_type: String,
    /// MAC。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    /// IPv4 地址。
    pub ipv4: Vec<String>,
    /// 网关。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway: Option<String>,
    /// DNS。
    pub dns: Vec<String>,
}

/// 系统信息摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectSystemSummary {
    /// OS 名称。
    pub os_name: String,
    /// OS 版本。
    pub os_version: String,
    /// CPU 架构。
    pub arch: String,
}

impl CollectSummary {
    /// 从采集快照投影为 IPC 摘要。
    pub fn from_snapshot(snapshot: &CollectSnapshot) -> Self {
        let precheck = snapshot
            .precheck
            .as_ref()
            .map(|precheck| CollectPrecheckSummary {
                classification: precheck.classification.clone(),
                steps: precheck
                    .steps
                    .iter()
                    .map(|step| CollectPrecheckStep {
                        key: step.key.clone(),
                        ok: step.ok,
                        rtt_ms: step.rtt_ms,
                    })
                    .collect(),
            })
            .unwrap_or_else(|| CollectPrecheckSummary {
                classification: "A".to_string(),
                steps: Vec::new(),
            });
        let adapters = snapshot
            .adapters
            .iter()
            .map(|adapter| CollectAdapterSummary {
                name: adapter.name.clone(),
                adapter_type: adapter.adapter_type.clone(),
                mac: adapter.mac.clone(),
                ipv4: adapter
                    .ipv4
                    .iter()
                    .map(|config| config.address.clone())
                    .collect(),
                gateway: adapter
                    .ipv4
                    .iter()
                    .find_map(|config| config.gateway.clone())
                    .or_else(|| adapter.gateways.first().cloned()),
                dns: adapter.dns.clone(),
            })
            .collect();
        let system = snapshot
            .system
            .as_ref()
            .map(|system| CollectSystemSummary {
                os_name: system.os_name.clone(),
                os_version: system.os_version.clone(),
                arch: system.arch.clone(),
            })
            .unwrap_or_else(|| CollectSystemSummary {
                os_name: std::env::consts::OS.to_string(),
                os_version: String::new(),
                arch: std::env::consts::ARCH.to_string(),
            });
        Self {
            run_id: snapshot.run_id.clone(),
            started_at: snapshot.started_at.clone(),
            finished_at: snapshot.finished_at.clone(),
            precheck,
            adapters,
            system,
            cancelled: snapshot.cancelled,
        }
    }
}

/// ipc-contract §2.6：最小采集（网卡 + 预检 + 系统信息），并 emit collect_progress。
#[tauri::command(rename_all = "snake_case")]
pub async fn collect_minimal(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CollectSummary, AppError> {
    let targets = state
        .store
        .load()
        .ok()
        .flatten()
        .map(|loaded| NetworkTargets::from_payload(&loaded.payload))
        .unwrap_or_default();
    let run_id = collect::new_run_id();
    let event_run_id = run_id.clone();
    let handle = app.clone();
    let progress = move |stage: &str, pct: u8, message: &str| {
        let payload = serde_json::json!({
            "run_id": event_run_id,
            "stage": stage,
            "pct": pct,
            "message": message,
        });
        if let Err(err) = handle.emit("collect_progress", payload) {
            tracing::warn!(%err, "emit collect_progress 失败");
        }
    };
    let prober = SystemProbe::new();
    let snapshot =
        collect::collect_minimal(platform::current(), &prober, &targets, run_id, &progress).await?;
    let summary = CollectSummary::from_snapshot(&snapshot);
    state.set_collect(snapshot);
    // A18/B10：采集完成即落盘未上传报告，应用中途退出后下次启动提示续传/重采。
    persist_pending_after_collect(&state);
    Ok(summary)
}

/// collect_full 的 IPC 返回投影（契约形状 §2A.1，Windows/Android 共用）。
///
/// 内部 `CollectFull` 的 `system` 是扁平 `SystemSnapshot`、部分可选字段为 null；
/// 契约要求嵌套 system/network 且字段类型固定（mac/gpu 等为字符串、proxy 非空）。
/// 这里统一投影：真实缺失值用空串/0/false 表达，避免 UI 因 null 崩溃，也保证
/// 报告与 UI 消费同一契约形状。
pub(crate) fn collect_full_contract(full: &CollectFull) -> serde_json::Value {
    let adapters: Vec<serde_json::Value> = full
        .network
        .adapters
        .iter()
        .map(|adapter| {
            serde_json::json!({
                "name": &adapter.name,
                "type": &adapter.adapter_type,
                "mac": adapter.mac.clone().unwrap_or_default(),
                "driver": adapter.driver.as_ref().map(|driver| serde_json::json!({
                    "name": &driver.name,
                    "version": &driver.version,
                    "date": &driver.date,
                })),
                "status": &adapter.status,
                // A05：异常链路速率（0 / u64::MAX 派生）以 0 表示未知，避免 UI 展示巨大值。
                "link_speed_kbps": crate::platform::sanitize_link_speed_kbps(
                    adapter.link_speed_kbps
                )
                .unwrap_or(0),
                "ipv4": &adapter.ipv4,
                "gateway": &adapter.gateway,
                "dns": &adapter.dns,
                "mtu": adapter.mtu,
                "is_virtual": adapter.is_virtual,
            })
        })
        .collect();
    let routes: Vec<serde_json::Value> = full
        .network
        .routes
        .iter()
        .map(|route| {
            serde_json::json!({
                "dst": &route.dst,
                "gateway": route.gateway.clone().unwrap_or_default(),
                "iface": &route.iface,
                "metric": route.metric,
            })
        })
        .collect();
    let proxy = full.network.proxy.as_ref().map_or_else(
        || {
            serde_json::json!({
                "enabled": false,
                "type": "http",
                "host": "",
                "port": 0,
                "pac": "",
                "sources": [],
                "reachable": false,
            })
        },
        |proxy| {
            serde_json::json!({
                "enabled": proxy.enabled,
                "type": &proxy.proxy_type,
                "host": &proxy.host,
                "port": proxy.port,
                "pac": &proxy.pac,
                "sources": &proxy.sources,
                "reachable": proxy.reachable.unwrap_or(false),
            })
        },
    );
    let system = &full.system;
    let system_value = serde_json::json!({
        // A06：系统信息采集失败原因（成功为 null）；UI 据此显示失败提示而不渲染 0 值。
        "collect_error": full.system_collect_error,
        "device": {
            "manufacturer": &system.device_manufacturer,
            "model": &system.device_model,
            "type": &system.device_type,
        },
        "cpu": {
            "model": &system.cpu_model,
            "arch": &system.arch,
            "cores_physical": system.cpu_cores_physical.unwrap_or(0),
            "cores_logical": system.cpu_cores_logical,
        },
        "memory_total_mb": system.memory_total_mb,
        "disk_total_gb": system.disk_total_gb,
        "disk_free_gb": system.disk_free_gb,
        "gpu": system.gpu.clone().unwrap_or_default(),
        "battery": {
            "present": system.battery_present,
            "percent": system.battery_percent.unwrap_or(0),
            "charging": system.battery_charging.unwrap_or(false),
        },
        "os": {
            "name": &system.os_name,
            "version": &system.os_version,
            "build": &system.os_build,
            "vm": system.is_vm,
        },
        "time": {
            "timezone": &system.timezone,
            "local": &system.local_time,
            "utc_offset_min": system.utc_offset_min,
            // 采集阶段不单独测时钟偏差（fix 子系统负责），契约字段置 0。
            "skew_sec": 0,
            "uptime_seconds": system.uptime_seconds,
        },
        "display": {
            "screen": &system.display_screen,
            "language": &system.language,
        },
    });
    let mut wifi = serde_json::to_value(&full.wifi).unwrap_or(serde_json::Value::Null);
    if let Some(current) = wifi
        .get_mut("current")
        .and_then(|value| value.as_object_mut())
    {
        if current
            .get("link_speed_kbps")
            .map(serde_json::Value::is_null)
            .unwrap_or(true)
        {
            current.insert(
                "link_speed_kbps".to_string(),
                serde_json::Value::from(0_u64),
            );
        }
    }
    serde_json::json!({
        "run_id": &full.run_id,
        "started_at": &full.started_at,
        "finished_at": &full.finished_at,
        "cancelled": full.cancelled,
        "precheck": &full.precheck,
        "network": {
            // A03：接入分类随 collect_full 下发（UI「结论摘要」展示接入方式）。
            "access": &full.network.access,
            "adapters": adapters,
            "routes": routes,
            "proxy": proxy,
            "dns": &full.network.dns,
        },
        "wifi": wifi,
        "location": &full.location,
        "system": system_value,
        "perf": { "targets": &full.perf.targets },
        "traceroute": &full.traceroute,
        "speed": &full.speed,
    })
}

/// ipc-contract §2A.1：全量采集（9 阶段进度 + 取消；AP 离线不采集）。
#[tauri::command(rename_all = "snake_case")]
pub async fn collect_full(
    app: AppHandle,
    state: State<'_, AppState>,
    targets: Option<Vec<CollectTarget>>,
    timeout_ms: Option<u64>,
) -> Result<serde_json::Value, AppError> {
    let config = state
        .store
        .load()
        .ok()
        .flatten()
        .map(|loaded| loaded.payload);
    let context = CollectContext {
        config,
        targets: targets.unwrap_or_default(),
        manual: state.manual_location(),
        timeout_ms: timeout_ms.unwrap_or(full_collect::DEFAULT_TIMEOUT_MS),
    };
    let run_id = collect::new_run_id();
    let cancel = state.register_collect(&run_id);
    let handle = app.clone();
    let event_run_id = run_id.clone();
    let progress = move |stage: &str, pct: u8, message: &str| {
        let payload = serde_json::json!({
            "run_id": event_run_id,
            "stage": stage,
            "pct": pct,
            "message": message,
        });
        if let Err(err) = handle.emit("collect_progress", payload) {
            tracing::warn!(%err, "emit collect_progress 失败");
        }
    };
    // T17：真实探测引擎（延迟 / Tracert / LibreSpeed 测速）。
    let owned_engines = OwnedCollectEngines::new(state.http.clone());
    let engines = owned_engines.engines();
    let result = full_collect::collect_full(
        platform::current(),
        &SystemProbe::new(),
        &engines,
        &context,
        run_id.clone(),
        cancel,
        &progress,
    )
    .await;
    state.clear_collect_cancel(&run_id);
    let view = collect_full_contract(&result);
    state.set_full(result);
    // A18/B10：采集完成即落盘未上传报告（新报告替换旧 pending），供退出后续传提示。
    persist_pending_after_collect(&state);
    Ok(view)
}

/// ipc-contract §2A.1：取消采集（返回 {cancelled:true}；已完成阶段保留）。
#[tauri::command(rename_all = "snake_case")]
pub fn cancel_collect(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<serde_json::Value, AppError> {
    state.request_cancel(&run_id);
    Ok(serde_json::json!({"cancelled": true}))
}

/// ipc-contract §2A.2：检测时钟/代理/DNS 异常与可修复方式。
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_detect(state: State<'_, AppState>) -> Result<Vec<FixItem>, AppError> {
    let env = fix::SystemFixEnvironment::new(state.http.clone());
    Ok(fix::detect_all(&env).await)
}

/// ipc-contract §2A.3：应用修复（先验证可达、保存原值、失败/取消回滚；写入报告 fixes）。
#[tauri::command(rename_all = "snake_case")]
pub async fn fix_apply(
    state: State<'_, AppState>,
    key: String,
    option_id: String,
    value: Option<String>,
) -> Result<FixApplyResult, AppError> {
    let env = fix::SystemFixEnvironment::new(state.http.clone());
    let request = FixApplyRequest {
        key,
        option_id,
        value,
    };
    let result = fix::apply(&env, &request).await;
    // T21：Android 无提权能力 → guide 项只检测+引导：Intent API 打开对应系统设置页，
    // 不尝试修改系统设置（结果保持 skipped 并如实记录）。
    #[cfg(target_os = "android")]
    if request.option_id == fix::OPTION_GUIDE && result.result == "skipped" {
        let target = request.key.clone();
        let jump =
            tokio::task::spawn_blocking(move || crate::platform::open_settings_for_fix(&target))
                .await;
        match jump {
            Ok(Ok(())) => tracing::info!(key = %result.key, "已跳转系统设置页（引导修复）"),
            _ => tracing::warn!(key = %result.key, "跳转系统设置页失败（保留引导文案）"),
        }
    }
    let record = serde_json::json!({
        "key": result.key.clone(),
        "option_id": request.option_id,
        "value": request.value,
        "result": result.result.clone(),
        "detail": result.detail.clone(),
        "original": result.original.clone(),
        "restored": result.restored,
        "at": crate::timeutil::now_rfc3339(),
    });
    state.record_fix(record);
    let _ = crate::log::write_event(
        "info",
        "fix",
        &[
            ("key", result.key.as_str()),
            ("result", result.result.as_str()),
        ],
    );
    Ok(result)
}

/// ipc-contract §2A.4：写入手动定位（报告草稿兜底）。
#[tauri::command(rename_all = "snake_case")]
pub fn location_manual_set(
    state: State<'_, AppState>,
    campus_code: String,
    building: String,
    room: String,
) -> Result<serde_json::Value, AppError> {
    state.set_manual_location(ManualLocation {
        campus_code,
        building,
        room,
    });
    Ok(serde_json::json!({"ok": true}))
}

/// 设置页：日志开关（本地日志可关闭、无 PII）。
#[tauri::command(rename_all = "snake_case")]
pub fn set_logging_enabled(enabled: bool) -> Result<serde_json::Value, AppError> {
    crate::log::set_file_logging_enabled(enabled)?;
    Ok(serde_json::json!({"ok": true}))
}

/// 设置页：读取日志开关。
#[tauri::command(rename_all = "snake_case")]
pub fn logging_enabled() -> Result<serde_json::Value, AppError> {
    Ok(serde_json::json!({"enabled": crate::log::file_logging_enabled()}))
}

/// ipc-contract §2.9：版本检查；失败返回 null（静默降级）。
#[tauri::command(rename_all = "snake_case")]
pub async fn version_check(state: State<'_, AppState>) -> Result<Option<VersionInfo>, AppError> {
    let Some(base_url) = default_server::effective_base_url() else {
        return Ok(None);
    };
    let info = version::check(&state.http, &base_url).await;
    if let Some(info) = &info {
        if let Some(raw) = &info.default_base_url {
            if let Ok(url) = url::Url::parse(raw) {
                if url.scheme() == "https" {
                    let _ = default_server::persist_default_base_url(&url);
                }
            }
        }
    }
    Ok(info)
}

/// T21：Android 启动后申请运行时权限并自动读取剪贴板（D32/BR-28，A32）。
///
/// - 权限：定位/周边 WiFi；拒绝时平台层降级并在报告 wifi.scan_status=denied 标注。
/// - 剪贴板：仅当内容能识别为配置链接/配置/导入码时才进入导入预览（emit import_pending），
///   用户确认后才保存（不落盘预览、不记录原文）。
#[cfg(target_os = "android")]
pub fn setup_android(app: &AppHandle) {
    use tauri_plugin_clipboard_manager::ClipboardExt;

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        // 等首帧渲染后再弹权限框（让用户看到上下文，也让 AVD 首屏截图先完成）。
        tokio::time::sleep(Duration::from_millis(900)).await;

        let permission = tauri::async_runtime::spawn_blocking(|| {
            tauri_plugin_android_sensors::call::<serde_json::Value>(
                "requestRuntimePermissions",
                serde_json::json!({}),
            )
        })
        .await;
        match permission {
            Ok(Ok(value)) => {
                tracing::info!(granted = %value, "Android 运行时权限申请完成");
            }
            Ok(Err(err)) => {
                tracing::warn!(reason = %err, "Android 运行时权限申请失败，采集降级");
            }
            Err(err) => tracing::warn!(reason = %err, "权限申请任务失败，采集降级"),
        }

        // 自动读剪贴板：Android 10+ 仅前台可读；读失败/非配置内容静默跳过。
        let clipboard_handle = handle.clone();
        let text = tauri::async_runtime::spawn_blocking(move || {
            clipboard_handle.clipboard().read_text().ok()
        })
        .await
        .ok()
        .flatten();
        let Some(text) = text else { return };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if crate::config::import::detect(trimmed).is_err() {
            tracing::debug!(source = "clipboard", "剪贴板内容不是配置导入格式，忽略");
            return;
        }
        tracing::info!(source = "clipboard", "剪贴板内容匹配配置格式，准备导入预览");
        handle_import_text(&handle, trimmed.to_string(), "clipboard").await;
    });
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

    // 首次启动即由协议唤起：deep-link 插件在自身 setup 中已缓存 URL 并 emit 事件
    // （此时本监听器尚未注册），因此启动时补读 get_current()，避免首实例深链被漏处理。
    match app.deep_link().get_current() {
        Ok(Some(urls)) => {
            for url in urls {
                let text = url.to_string();
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    handle_deep_link(&handle, text).await;
                });
            }
        }
        Ok(None) => {}
        Err(err) => tracing::warn!(reason = %err, "读取启动深链失败"),
    }
}

/// 深链导入失败事件 payload：只含错误码，不含 URL/导入码等敏感信息。
pub(crate) fn import_failed_payload(code: &str) -> serde_json::Value {
    serde_json::json!({"code": code})
}

/// 深链统一处理入口（deep-link on_open_url 与单实例 argv 转发共用）。
pub(crate) async fn handle_deep_link(app: &AppHandle, text: String) {
    handle_import_text(app, text, "deep_link").await;
}

/// 导入文本统一处理入口（深链 / 剪贴板共用）：预览 -> 入队 -> emit import_pending。
pub(crate) async fn handle_import_text(app: &AppHandle, text: String, source: &'static str) {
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
            tracing::info!(source, code = %err.code, "导入预览失败（未落盘）");
            // 供前端提示（文案映射在 UI 批次）；只发错误码，不带 URL/导入码等敏感信息。
            let payload = import_failed_payload(&err.code);
            if let Err(emit_err) = app.emit("import_failed", payload) {
                tracing::warn!(%emit_err, "emit import_failed 失败");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::signature;
    use crate::config::test_support::{
        base_payload, spawn_http_mock, MockResponse, TempDir, TestSigner,
    };
    use proptest::prelude::*;

    /// 构造一个“令牌已过期”的上传令牌（上传前快速判定直接失败，测试无需真实网络）。
    fn expired_token_value() -> String {
        let payload = serde_json::json!({
            "tid": 1,
            "jti": "unit-test",
            "kid": "unit-test",
            "exp": "2000-01-01T00:00:00Z",
        });
        let bytes = serde_json::to_vec(&payload).expect("序列化令牌 payload");
        format!("v1.{}.deadbeef", crate::encoding::encode_b64url(&bytes))
    }

    /// 测试签名器 kid 计数器（并行测试必须使用不同 kid，避免公钥表覆盖）。
    static NEXT_KID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// 构造已保存配置的应用状态（数据目录 = 临时目录）。
    fn configured_state(dir: &TempDir, base_url: &str, token_value: &str) -> AppState {
        let state = AppState::with_data_root(dir.path().to_path_buf());
        let kid = format!(
            "test-ipc-a18-{}-{}",
            std::process::id(),
            NEXT_KID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let signer = TestSigner::new(&kid);
        let mut payload = base_payload();
        payload["server"]["base_url"] = serde_json::Value::String(base_url.to_string());
        payload["token"]["value"] = serde_json::Value::String(token_value.to_string());
        let verified = signature::verify_envelope(&signer.envelope(payload)).expect("合法信封");
        state.store.save(&verified, "unit-test").expect("保存配置");
        state
    }

    fn built_report() -> BuiltReport {
        report::build_trimmed(report::ReportInput {
            ticket_no: Some("ZX-20260308-0001"),
            snapshot: None,
        })
        .expect("组装最小报告")
    }

    fn write_pending(dir: &TempDir, built: &BuiltReport) {
        let record = upload::pending::PendingReport::from_built(built, "2026-12-13T04:00:00+08:00")
            .expect("构造 pending");
        upload::pending::write_at(dir.path(), &record).expect("写入 pending");
    }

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
    fn collect_summary_projects_empty_snapshot() {
        let snapshot = CollectSnapshot::empty();
        let summary = CollectSummary::from_snapshot(&snapshot);
        assert_eq!(summary.run_id, "run-empty");
        assert!(!summary.cancelled);
        assert!(summary.adapters.is_empty());
        assert_eq!(summary.precheck.classification, "A");
        assert_eq!(summary.system.arch, std::env::consts::ARCH);
    }

    #[test]
    fn all_commands_use_snake_case_args() {
        // 自检源码：所有命令属性都必须显式 rename_all = "snake_case"（前端按契约传 snake_case 参数）。
        let source = include_str!("ipc.rs");
        let command_attrs: Vec<&str> = source
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("#[tauri::command"))
            .collect();
        assert_eq!(
            command_attrs.len(),
            19,
            "命令数应为 19（ipc-contract §2.1-2.9 + §2A.1-2A.4 + 日志开关 + A18 未上传报告 3 命令）"
        );
        for attr in &command_attrs {
            assert!(
                attr.starts_with("#[tauri::command(rename_all = \"snake_case\")]"),
                "命令缺少 rename_all=snake_case: {attr}"
            );
        }
    }

    #[test]
    fn collect_full_contract_uses_nested_system_and_non_null_fields() {
        // Android 侧 MAC/GPU/代理可能缺失；契约形状必须给字符串/对象默认值，
        // 否则 UI 在 (mac|gpu).length / proxy.enabled 处崩溃（T22 AVD 实测）。
        let mut full = CollectFull {
            system: crate::platform::SystemSnapshot {
                os_name: "Android".to_string(),
                os_version: "17".to_string(),
                arch: "x86_64".to_string(),
                device_type: "phone".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        // A03/A06：契约投影必须携带接入分类与系统采集失败标记。
        full.network.access = "campus_wifi".to_string();
        full.system_collect_error = Some("系统信息采集失败".to_string());
        full.network
            .adapters
            .push(crate::collect::full::FullAdapter {
                name: "wlan0".to_string(),
                adapter_type: "wifi".to_string(),
                mac: None,
                driver: None,
                status: "up".to_string(),
                link_speed_kbps: None,
                ipv4: Vec::new(),
                gateway: None,
                dns: Vec::new(),
                mtu: 1500,
                is_virtual: false,
            });
        // A05：异常链路速率（u64::MAX 派生）在契约投影里以 0 表示未知。
        full.network
            .adapters
            .push(crate::collect::full::FullAdapter {
                name: "Down".to_string(),
                adapter_type: "ethernet".to_string(),
                mac: None,
                driver: None,
                status: "down".to_string(),
                link_speed_kbps: Some(18_446_744_073_709_551),
                ipv4: Vec::new(),
                gateway: None,
                dns: Vec::new(),
                mtu: 1500,
                is_virtual: false,
            });
        let view = collect_full_contract(&full);
        assert_eq!(view["system"]["cpu"]["arch"], "x86_64");
        assert_eq!(view["system"]["cpu"]["cores_physical"], 0);
        assert_eq!(
            view["system"]["collect_error"], "系统信息采集失败",
            "A06：系统采集失败原因必须随 collect_full 下发"
        );
        assert_eq!(
            view["network"]["access"], "campus_wifi",
            "A03：接入分类必须随 collect_full 下发"
        );
        assert_eq!(view["system"]["gpu"], "");
        assert_eq!(view["system"]["device"]["type"], "phone");
        assert_eq!(view["network"]["adapters"][0]["mac"], "");
        assert_eq!(
            view["network"]["adapters"][0]["link_speed_kbps"],
            serde_json::json!(0)
        );
        assert_eq!(
            view["network"]["adapters"][1]["link_speed_kbps"],
            serde_json::json!(0),
            "A05：异常链路速率不得进入 UI 契约"
        );
        assert_eq!(view["network"]["proxy"]["enabled"], false);
        assert!(view["network"]["proxy"]["sources"].is_array());
        assert!(view["network"]["dns"]["servers"].is_array());
        assert!(view["perf"]["targets"].is_array());
    }

    #[test]
    fn import_failed_payload_only_contains_code() {
        let value = import_failed_payload("config_expired");
        assert_eq!(value, serde_json::json!({"code": "config_expired"}));
        assert!(value.get("message").is_none(), "不得携带敏感说明文本");
        assert!(value.get("url").is_none());
    }

    #[test]
    fn app_state_records_fixes_in_order() {
        let state = AppState::new();
        assert!(state.fixes().is_empty());
        state.record_fix(serde_json::json!({"key": "clock", "result": "fixed"}));
        state.record_fix(serde_json::json!({"key": "dns", "result": "skipped"}));
        let fixes = state.fixes();
        assert_eq!(fixes.len(), 2);
        assert_eq!(fixes[0]["key"], "clock");
        assert_eq!(fixes[1]["result"], "skipped");
    }

    #[test]
    fn manual_location_propagates_to_full_snapshot() {
        let state = AppState::new();
        state.set_full(CollectFull::default());
        state.set_manual_location(ManualLocation {
            campus_code: "ZX".to_string(),
            building: "3号楼".to_string(),
            room: "301".to_string(),
        });
        let full = state.full_snapshot().expect("必须有全量快照");
        let manual = full.location.manual.expect("手动定位应写入全量快照");
        assert_eq!(manual.campus_code, "ZX");
        assert_eq!(manual.room, "301");
        assert_eq!(
            state.manual_location().map(|value| value.building),
            Some("3号楼".to_string())
        );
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

    #[test]
    fn pending_report_info_is_none_without_file() {
        let dir = TempDir::new();
        let state = AppState::with_data_root(dir.path().to_path_buf());
        assert!(pending_report_info(&state).expect("读取应成功").is_none());
    }

    #[test]
    fn pending_report_info_exposes_metadata_only() {
        let dir = TempDir::new();
        let state = AppState::with_data_root(dir.path().to_path_buf());
        let built = built_report();
        write_pending(&dir, &built);
        let info = pending_report_info(&state)
            .expect("读取应成功")
            .expect("pending 必须存在");
        assert_eq!(info.bytes, built.bytes.len());
        assert_eq!(info.hash, built.hash);
        assert_eq!(info.ticket_no.as_deref(), Some("ZX-20260308-0001"));
        assert!(info.path.ends_with("pending-report.json"));
    }

    #[tokio::test]
    async fn upload_success_clears_pending_report() {
        let dir = TempDir::new();
        let body = serde_json::json!({
            "ok": true,
            "code": "DIAG-TEST01",
            "ticket_no": "ZX-20260308-0001",
        })
        .to_string();
        let server = spawn_http_mock(vec![MockResponse::json(200, body)]).await;
        let state = configured_state(&dir, &server.base_url, "v1.not-a-token");
        let result = build_and_upload_report(&state, None)
            .await
            .expect("命令体必须返回结果");
        assert!(result.ok, "上传应成功");
        assert!(result.saved_path.is_none());
        let cached = state.cached_report().expect("上传后必须缓存报告");
        assert_eq!(result.report_hash.as_deref(), Some(cached.hash.as_str()));
        assert_eq!(result.report_bytes, Some(cached.bytes.len()));
        assert!(
            upload::pending::read_at(dir.path())
                .expect("读取 pending")
                .is_none(),
            "上传成功后应清除 pending-report.json"
        );
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn upload_failure_keeps_pending_and_returns_saved_path() {
        let dir = TempDir::new();
        let state = configured_state(&dir, "http://127.0.0.1:1", &expired_token_value());
        let result = build_and_upload_report(&state, None)
            .await
            .expect("命令体必须返回结果");
        assert!(!result.ok, "令牌过期必须失败");
        let saved_path = result
            .saved_path
            .clone()
            .expect("失败必须有兜底 saved_path");
        let saved = std::path::PathBuf::from(&saved_path);
        assert!(saved.exists(), "兜底导出文件必须存在: {saved_path}");
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&saved).expect("读取兜底文件"))
                .expect("兜底文件必须是合法 JSON");
        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["ticket"]["no"], "ZX-20260308-0001");

        let pending = upload::pending::read_at(dir.path())
            .expect("读取 pending")
            .expect("上传失败必须保留 pending-report.json");
        assert_eq!(pending.ticket_no.as_deref(), Some("ZX-20260308-0001"));
        let rebuilt = pending.to_built().expect("pending 必须可恢复");
        assert_eq!(rebuilt.hash.len(), 64);
    }

    #[tokio::test]
    async fn pending_retry_reuses_same_bytes_and_hash_then_clears() {
        let dir = TempDir::new();
        let body = serde_json::json!({"ok": true, "code": "DIAG-RETRY1"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(200, body)]).await;
        let state = configured_state(&dir, &server.base_url, "v1.not-a-token");
        let built = built_report();
        write_pending(&dir, &built);

        let info = pending_report_info(&state)
            .expect("读取应成功")
            .expect("pending 必须存在");
        assert_eq!(info.hash, built.hash);

        let result = retry_pending_report(&state)
            .await
            .expect("续传必须返回结果");
        assert!(result.ok, "续传应成功");
        assert_eq!(result.report_hash.as_deref(), Some(built.hash.as_str()));
        assert_eq!(result.report_bytes, Some(built.bytes.len()));

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].body, built.bytes, "续传必须复用同一报告 bytes");
        assert!(
            upload::pending::read_at(dir.path())
                .expect("读取 pending")
                .is_none(),
            "续传成功后应清除 pending"
        );
    }

    #[tokio::test]
    async fn pending_retry_failure_keeps_pending_and_saved_path() {
        let dir = TempDir::new();
        let state = configured_state(&dir, "http://127.0.0.1:1", &expired_token_value());
        let built = built_report();
        write_pending(&dir, &built);

        let result = retry_pending_report(&state)
            .await
            .expect("续传必须返回结果");
        assert!(!result.ok, "令牌过期必须失败");
        let saved_path = result.saved_path.clone().expect("失败必须返回兜底路径");
        assert!(saved_path.ends_with("pending-report.json"));
        assert!(
            upload::pending::read_at(dir.path())
                .expect("读取 pending")
                .is_some(),
            "续传失败必须保留 pending"
        );
    }

    #[test]
    fn discard_pending_report_removes_file() {
        let dir = TempDir::new();
        let state = AppState::with_data_root(dir.path().to_path_buf());
        let built = built_report();
        write_pending(&dir, &built);
        assert!(discard_pending_report(&state).expect("丢弃应成功"));
        assert!(upload::pending::read_at(dir.path())
            .expect("读取")
            .is_none());
        assert!(
            !discard_pending_report(&state).expect("重复丢弃应成功"),
            "已无文件"
        );
    }

    /// A27 回归：独立模式导出必须使用 full 快照的真实分区（不得导出空壳 minimal）。
    fn full_snapshot_fixture() -> CollectFull {
        use crate::collect::full::{CollectFull, FullAdapter};
        use crate::platform::WifiSnapshot;
        use crate::probe::precheck::{build_result, PrecheckStep};

        let mut full = CollectFull {
            run_id: "run-full-export".to_string(),
            precheck: build_result(
                PrecheckStep::ok("gateway", Some(2)),
                PrecheckStep::ok("campus_dns", Some(9)),
                PrecheckStep::ok("campus_site", Some(20)),
                PrecheckStep::failed("internet", "timeout"),
            ),
            wifi: WifiSnapshot {
                scan_status: "ok".to_string(),
                current: None,
                scan: Vec::new(),
            },
            ..CollectFull::default()
        };
        // A03：接入分类必须随 full 快照落盘到导出报告。
        full.network.access = "not_campus".to_string();
        full.network.adapters.push(FullAdapter {
            name: "WLAN".to_string(),
            adapter_type: "wifi".to_string(),
            mac: Some("24:EB:16:4C:96:9F".to_string()),
            driver: None,
            status: "up".to_string(),
            link_speed_kbps: Some(866_700),
            ipv4: vec!["10.1.2.3".to_string()],
            gateway: Some("10.1.2.1".to_string()),
            dns: vec!["10.2.12.153".to_string()],
            mtu: 1500,
            is_virtual: false,
        });
        // A05：down 网卡的异常巨大速率（u64::MAX/1000）不得写入导出报告。
        full.network.adapters.push(FullAdapter {
            name: "Down".to_string(),
            adapter_type: "ethernet".to_string(),
            mac: None,
            driver: None,
            status: "down".to_string(),
            link_speed_kbps: Some(18_446_744_073_709_551),
            ipv4: Vec::new(),
            gateway: None,
            dns: Vec::new(),
            mtu: 1500,
            is_virtual: false,
        });
        full
    }

    #[test]
    fn report_export_uses_full_snapshot_sections() {
        let dir = TempDir::new();
        let state = AppState::with_data_root(dir.path().to_path_buf());
        state.set_full(full_snapshot_fixture());

        let exported = export_current_report(&state).expect("full 快照导出必须成功");
        assert!(exported.bytes > 0);
        let file = std::fs::read(&exported.path).expect("读取导出文件");
        assert_eq!(file.len(), exported.bytes, "导出 bytes 必须与文件大小一致");
        let value: serde_json::Value =
            serde_json::from_slice(&file).expect("导出文件必须合法 JSON");
        assert_eq!(value["schema_version"], 1);

        // full 快照的真实分区必须出现在导出报告里（A27 缺陷回归）。
        let adapters = value["network"]["adapters"]
            .as_array()
            .expect("network.adapters 必须是数组");
        assert_eq!(adapters.len(), 2, "full 快照网卡必须写入导出报告");
        assert_eq!(adapters[0]["name"], "WLAN");
        assert_eq!(adapters[0]["type"], "wifi");
        assert_eq!(
            value["network"]["access"], "not_campus",
            "A03：导出报告必须带 network.access（与 classify_access 返回值一致）"
        );
        assert_eq!(
            adapters[0]["link_speed_kbps"], 866_700,
            "A05：正常链路速率必须保留"
        );
        assert!(
            adapters[1].get("link_speed_kbps").is_none(),
            "A05：down 网卡的异常速率不得写入导出报告: {}",
            adapters[1]
        );
        assert!(
            value["wifi"].is_object(),
            "full 快照 wifi 分区必须写入导出报告（不得为 null）"
        );
        assert_eq!(value["wifi"]["scan_status"], "ok");
        assert_eq!(value["precheck"]["classification"], "A");
        assert_ne!(value["precheck"]["status"], "not_collected");
        assert_eq!(
            value["precheck"]["steps"].as_array().map(Vec::len),
            Some(4),
            "full 快照预检四步必须写入导出报告"
        );

        // 导出后同步更新 pending-report（与 T27 续传逻辑一致，同一 bytes/hash）。
        let pending = upload::pending::read_at(dir.path())
            .expect("读取 pending")
            .expect("导出后必须写 pending-report.json");
        assert_eq!(pending.bytes, exported.bytes);
        assert_eq!(
            pending.to_built().expect("pending 可恢复").bytes,
            file,
            "pending 报告必须与导出文件为同一 bytes"
        );
    }

    #[test]
    fn report_export_falls_back_to_minimal_without_full() {
        let dir = TempDir::new();
        let state = AppState::with_data_root(dir.path().to_path_buf());
        // 只有最小采集快照（无 full，如 BR-05 降级）：回退 minimal 且不得 panic。
        state.set_collect(crate::collect::CollectSnapshot::empty());

        let exported = export_current_report(&state).expect("无 full 快照回退 minimal 不得失败");
        assert!(exported.bytes > 0);
        let file = std::fs::read(&exported.path).expect("读取导出文件");
        let value: serde_json::Value =
            serde_json::from_slice(&file).expect("导出文件必须合法 JSON");
        assert_eq!(value["schema_version"], 1);
        assert_eq!(
            value["precheck"]["status"], "not_collected",
            "无 full 快照时回退 minimal（未采集）"
        );
        assert!(value["ticket"].is_null(), "独立模式 ticket 为 null");
        assert_eq!(
            value["network"]["adapters"].as_array().map(Vec::len),
            Some(0),
            "minimal 回退不伪造网卡数据"
        );
        assert!(
            value["network"].get("access").is_none(),
            "minimal 回退不伪造接入分类（access 缺省不输出）"
        );

        let pending = upload::pending::read_at(dir.path())
            .expect("读取 pending")
            .expect("minimal 回退导出也必须写 pending");
        assert_eq!(pending.bytes, exported.bytes);
    }
}
