//! 最近一次未上传报告的持久化（A18 / B10 中途退出续传）。
//!
//! 文件位置：`<应用数据目录>/pending-report.json`（与导出目录同根）。
//! 触发写入：报告组装后（上传失败/独立模式导出）与采集完成后（应用退出未上传）；
//! 上传成功或用户选择「丢弃」时清除。
//!
//! 文件结构（schema_version=1）：
//! ```json
//! {
//!   "schema_version": 1,
//!   "created_at": "2026-12-13T04:00:00+08:00",
//!   "ticket_no": "ZX-20260308-0001",
//!   "bytes": 12345,
//!   "hash": "<sha256(canonical bytes)>",
//!   "verdict_level": "warn",
//!   "summary": "…",
//!   "issue_count": 4,
//!   "report": { …canonical 报告 JSON… }
//! }
//! ```
//!
//! 续传必须复用同一报告：`to_built` 重新 canonical 编码并校验 sha256 与 `hash`
//! 一致，保证重试上传的 bytes/hash 与本机保存的完全一致（服务端幂等）。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::canonical;
use crate::ipc::{codes, AppError};
use crate::report::BuiltReport;

/// 未上传报告文件名。
pub const PENDING_FILE: &str = "pending-report.json";
/// pending 文件 schema 版本。
pub const PENDING_SCHEMA_VERSION: u32 = 1;

/// 未上传报告记录（pending-report.json 的完整内容）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReport {
    /// 文件 schema 版本（1）。
    pub schema_version: u32,
    /// 生成时间（RFC3339）。
    pub created_at: String,
    /// 工单号（独立模式为 null）。
    #[serde(default)]
    pub ticket_no: Option<String>,
    /// 报告字节数。
    pub bytes: usize,
    /// 报告 canonical bytes 的 sha256。
    pub hash: String,
    /// 严重级别（ok/warn/bad），用于续传成功后的结果展示。
    #[serde(default)]
    pub verdict_level: String,
    /// 一句话摘要。
    #[serde(default)]
    pub summary: String,
    /// 异常数。
    #[serde(default)]
    pub issue_count: u64,
    /// 报告 JSON（canonical 报告原文的对象形态）。
    pub report: Value,
}

impl PendingReport {
    /// 由已组装报告构造 pending 记录。
    pub fn from_built(
        report: &BuiltReport,
        created_at: impl Into<String>,
    ) -> Result<Self, AppError> {
        let value: Value = serde_json::from_slice(&report.bytes).map_err(|err| {
            AppError::new(
                codes::UPLOAD_FAILED,
                format!("未上传报告不是合法 JSON: {err}"),
            )
        })?;
        Ok(Self {
            schema_version: PENDING_SCHEMA_VERSION,
            created_at: created_at.into(),
            ticket_no: report.ticket_no.clone(),
            bytes: report.bytes.len(),
            hash: report.hash.clone(),
            verdict_level: report.verdict_level.clone(),
            summary: report.summary.clone(),
            issue_count: report.issue_count,
            report: value,
        })
    }

    /// 还原为可上传的 `BuiltReport`（canonical 重编码 + hash 校验，保证同一 bytes/hash）。
    pub fn to_built(&self) -> Result<BuiltReport, AppError> {
        if self.schema_version != PENDING_SCHEMA_VERSION {
            return Err(AppError::new(
                codes::UPLOAD_FAILED,
                format!("未上传报告版本不支持: {}", self.schema_version),
            ));
        }
        let bytes = canonical::canonical_bytes(&self.report).map_err(|err| {
            AppError::new(
                codes::UPLOAD_FAILED,
                format!("未上传报告无法恢复为 canonical JSON: {err}"),
            )
        })?;
        let hash = canonical::sha256_hex(&bytes);
        if hash != self.hash {
            return Err(AppError::new(
                codes::UPLOAD_FAILED,
                "未上传报告内容与保存的 hash 不一致，已拒绝续传（请重新采集）",
            ));
        }
        if bytes.len() != self.bytes {
            return Err(AppError::new(
                codes::UPLOAD_FAILED,
                "未上传报告大小与保存记录不一致，已拒绝续传（请重新采集）",
            ));
        }
        Ok(BuiltReport {
            bytes,
            hash,
            summary: self.summary.clone(),
            verdict_level: self.verdict_level.clone(),
            issue_count: self.issue_count,
            ticket_no: self.ticket_no.clone(),
        })
    }

    /// `pending_report_found` 事件 payload（只含前端提示所需字段）。
    pub fn event_payload(&self) -> Value {
        serde_json::json!({
            "bytes": self.bytes,
            "ticket_no": self.ticket_no,
            "created_at": self.created_at,
        })
    }
}

/// 指定数据目录下的 pending 文件路径。
pub fn path_at(root: &Path) -> PathBuf {
    root.join(PENDING_FILE)
}

/// 应用数据目录下的 pending 文件路径。
pub fn path() -> PathBuf {
    path_at(&crate::config::default_server::data_root())
}

/// 写入未上传报告（原子写；覆盖旧 pending）。
pub fn write_at(root: &Path, report: &PendingReport) -> Result<PathBuf, AppError> {
    fs::create_dir_all(root)
        .map_err(|err| AppError::new(codes::EXPORT_FAILED, format!("创建数据目录失败: {err}")))?;
    let path = path_at(root);
    let bytes = serde_json::to_vec(report).map_err(|err| {
        AppError::new(codes::EXPORT_FAILED, format!("序列化未上传报告失败: {err}"))
    })?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &bytes)
        .map_err(|err| AppError::new(codes::EXPORT_FAILED, format!("写入未上传报告失败: {err}")))?;
    if path.exists() {
        fs::remove_file(&path).map_err(|err| {
            AppError::new(codes::EXPORT_FAILED, format!("更新未上传报告失败: {err}"))
        })?;
    }
    fs::rename(&tmp, &path)
        .map_err(|err| AppError::new(codes::EXPORT_FAILED, format!("提交未上传报告失败: {err}")))?;
    Ok(path)
}

/// 写入未上传报告（应用数据目录）。
pub fn write(report: &PendingReport) -> Result<PathBuf, AppError> {
    write_at(&crate::config::default_server::data_root(), report)
}

/// 读取未上传报告；不存在返回 `None`，损坏/版本不符返回错误。
pub fn read_at(root: &Path) -> Result<Option<PendingReport>, AppError> {
    let path = path_at(root);
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .map_err(|err| AppError::new(codes::UPLOAD_FAILED, format!("读取未上传报告失败: {err}")))?;
    let report: PendingReport = serde_json::from_str(&text)
        .map_err(|err| AppError::new(codes::UPLOAD_FAILED, format!("未上传报告文件损坏: {err}")))?;
    if report.schema_version != PENDING_SCHEMA_VERSION {
        return Err(AppError::new(
            codes::UPLOAD_FAILED,
            format!("未上传报告文件版本不支持: {}", report.schema_version),
        ));
    }
    Ok(Some(report))
}

/// 读取未上传报告（应用数据目录）。
pub fn read() -> Result<Option<PendingReport>, AppError> {
    read_at(&crate::config::default_server::data_root())
}

/// 清除未上传报告；返回是否真的删除了文件。
pub fn clear_at(root: &Path) -> Result<bool, AppError> {
    let path = path_at(root);
    if !path.exists() {
        return Ok(false);
    }
    fs::remove_file(&path)
        .map_err(|err| AppError::new(codes::EXPORT_FAILED, format!("清除未上传报告失败: {err}")))?;
    Ok(true)
}

/// 清除未上传报告（应用数据目录）。
pub fn clear() -> Result<bool, AppError> {
    clear_at(&crate::config::default_server::data_root())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::TempDir;
    use crate::report::{self, ReportInput};

    fn built(ticket_no: Option<&str>) -> BuiltReport {
        report::build_trimmed(ReportInput {
            ticket_no,
            snapshot: None,
        })
        .expect("组装最小报告")
    }

    #[test]
    fn write_read_roundtrip_reuses_same_bytes_and_hash() {
        let dir = TempDir::new();
        let original = built(Some("ZX-20260308-0001"));
        let pending = PendingReport::from_built(&original, "2026-12-13T04:00:00+08:00")
            .expect("构造 pending");
        let path = write_at(dir.path(), &pending).expect("写入 pending");
        assert!(path.exists());
        assert_eq!(
            path.file_name().and_then(|value| value.to_str()),
            Some(PENDING_FILE)
        );

        let loaded = read_at(dir.path())
            .expect("读取 pending")
            .expect("pending 必须存在");
        assert_eq!(loaded.ticket_no.as_deref(), Some("ZX-20260308-0001"));
        assert_eq!(loaded.bytes, original.bytes.len());
        assert_eq!(loaded.created_at, "2026-12-13T04:00:00+08:00");

        // 续传复用同一报告：canonical bytes 与 hash 必须完全一致。
        let rebuilt = loaded.to_built().expect("续传报告应可恢复");
        assert_eq!(rebuilt.bytes, original.bytes);
        assert_eq!(rebuilt.hash, original.hash);
        assert_eq!(rebuilt.ticket_no, original.ticket_no);
        assert_eq!(rebuilt.verdict_level, original.verdict_level);
    }

    #[test]
    fn clear_removes_pending_file() {
        let dir = TempDir::new();
        let pending = PendingReport::from_built(&built(None), "2026-12-13T04:00:00+08:00")
            .expect("构造 pending");
        write_at(dir.path(), &pending).expect("写入 pending");
        assert!(read_at(dir.path()).expect("读取").is_some());
        assert!(clear_at(dir.path()).expect("清除"));
        assert!(read_at(dir.path()).expect("读取").is_none());
        assert!(!clear_at(dir.path()).expect("再次清除"), "文件已不存在");
    }

    #[test]
    fn missing_pending_returns_none() {
        let dir = TempDir::new();
        assert!(read_at(dir.path()).expect("读取").is_none());
        assert!(!clear_at(dir.path()).expect("清除"));
    }

    #[test]
    fn corrupt_pending_reports_error() {
        let dir = TempDir::new();
        std::fs::write(path_at(dir.path()), b"{not-json").expect("写坏文件");
        let error = read_at(dir.path()).expect_err("损坏 pending 必须报错");
        assert_eq!(error.code, codes::UPLOAD_FAILED);
    }

    #[test]
    fn tampered_report_hash_is_rejected() {
        let mut pending =
            PendingReport::from_built(&built(Some("ZX-20260308-0001")), "t").expect("构造 pending");
        pending.report["tool_version"] = Value::String("tampered".to_string());
        let error = pending.to_built().expect_err("hash 不一致必须拒绝续传");
        assert_eq!(error.code, codes::UPLOAD_FAILED);
    }

    #[test]
    fn event_payload_contains_only_required_fields() {
        let pending = PendingReport::from_built(&built(Some("ZX-20260308-0001")), "2026-12-13")
            .expect("构造 pending");
        let payload = pending.event_payload();
        assert!(payload.get("bytes").is_some());
        assert_eq!(payload["ticket_no"], "ZX-20260308-0001");
        assert_eq!(payload["created_at"], "2026-12-13");
        assert!(payload.get("report").is_none(), "事件不得携带完整报告");
        assert!(payload.get("hash").is_none());
    }
}
