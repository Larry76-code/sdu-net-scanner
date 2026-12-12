//! 本地日志（可关闭、无 PII）：写入应用数据目录 logs/net-scanner.log。
//!
//! 日志仅含工具版本/阶段/错误码/摘要，不含 SSID/MAC/位置/IP/令牌（隐私约束）。
//! 关闭方式：设置页写 settings.json 的 logs_enabled=false，或环境变量
//! SDU_NET_SCANNER_LOG_DISABLED=1（测试/运维）。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::config::default_server;
use crate::ipc::AppError;

/// tracing 过滤器环境变量名（缺省 info）。
pub const LOG_ENV_VAR: &str = "SDU_NET_SCANNER_LOG";
/// 文件日志禁用开关（环境变量）。
pub const ENV_LOG_DISABLED: &str = "SDU_NET_SCANNER_LOG_DISABLED";
/// 日志文件名。
pub const LOG_FILE: &str = "net-scanner.log";

/// 日志目录。
pub fn logs_dir() -> PathBuf {
    default_server::data_root().join("logs")
}

fn env_disabled() -> bool {
    matches!(
        std::env::var(ENV_LOG_DISABLED)
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn settings_path(root: &Path) -> PathBuf {
    root.join("settings.json")
}

fn read_settings(root: &Path) -> Value {
    fs::read_to_string(settings_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

fn write_settings(root: &Path, value: &Value) -> Result<(), AppError> {
    fs::create_dir_all(root)
        .map_err(|err| AppError::internal(format!("创建数据目录失败: {err}")))?;
    let path = settings_path(root);
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec(value)
        .map_err(|err| AppError::internal(format!("序列化设置失败: {err}")))?;
    fs::write(&tmp, bytes).map_err(|err| AppError::internal(format!("写入设置失败: {err}")))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|err| AppError::internal(format!("更新设置失败: {err}")))
}

/// 文件日志是否启用（env 覆盖 > settings.json > 默认 true）。
pub fn file_logging_enabled_at(root: &Path) -> bool {
    if env_disabled() {
        return false;
    }
    !matches!(
        read_settings(root)
            .get("logs_enabled")
            .and_then(Value::as_bool),
        Some(false)
    )
}

/// 文件日志是否启用（应用数据目录）。
pub fn file_logging_enabled() -> bool {
    file_logging_enabled_at(&default_server::data_root())
}

/// 设置文件日志开关（设置页调用；T18 接 UI）。
pub fn set_file_logging_enabled_at(root: &Path, enabled: bool) -> Result<(), AppError> {
    let mut settings = read_settings(root);
    if !settings.is_object() {
        settings = json!({});
    }
    settings["logs_enabled"] = Value::Bool(enabled);
    write_settings(root, &settings)
}

/// 设置文件日志开关（应用数据目录）。
pub fn set_file_logging_enabled(enabled: bool) -> Result<(), AppError> {
    set_file_logging_enabled_at(&default_server::data_root(), enabled)
}

/// 写入一条结构化日志（字段已脱敏；调用方保证无 PII）。
pub fn write_event(level: &str, event: &str, fields: &[(&str, &str)]) -> std::io::Result<()> {
    if !file_logging_enabled() {
        return Ok(());
    }
    write_event_unchecked(&logs_dir(), level, event, fields)
}

/// 写入日志到指定目录（测试/诊断用）。
pub fn write_event_at(
    dir: &Path,
    level: &str,
    event: &str,
    fields: &[(&str, &str)],
) -> std::io::Result<()> {
    // 关闭后不写文件（设置页/环境变量控制）。
    if !file_logging_enabled_at(dir) {
        return Ok(());
    }
    write_event_unchecked(dir, level, event, fields)
}

fn write_event_unchecked(
    dir: &Path,
    level: &str,
    event: &str,
    fields: &[(&str, &str)],
) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(LOG_FILE);
    let mut line = format!(
        "{} level={} event={}",
        crate::timeutil::now_rfc3339(),
        level,
        event
    );
    for (key, value) in fields {
        line.push(' ');
        line.push_str(key);
        line.push('=');
        line.push_str(value);
    }
    line.push('\n');
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}

/// tracing 初始化（控制台输出；文件日志由 write_event 记录关键事件）。
pub fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_env(LOG_ENV_VAR)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::TempDir;

    #[test]
    fn writes_structured_log_line() {
        let dir = TempDir::new();
        write_event_at(dir.path(), "info", "config_import", &[("result", "ok")])
            .expect("写日志应成功");
        let text = fs::read_to_string(dir.path().join(LOG_FILE)).expect("读取日志");
        assert!(text.contains("event=config_import"));
        assert!(text.contains("result=ok"));
        assert!(text.contains("level=info"));
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn disabled_logging_writes_nothing() {
        let dir = TempDir::new();
        set_file_logging_enabled_at(dir.path(), false).expect("关闭应成功");
        write_event_at(dir.path(), "info", "stage", &[("result", "ok")]).expect("调用应成功");
        assert!(!dir.path().join(LOG_FILE).exists(), "关闭后不得写日志文件");
    }

    #[test]
    fn settings_toggle_disables_logging() {
        let dir = TempDir::new();
        assert!(file_logging_enabled_at(dir.path()), "默认应启用");
        set_file_logging_enabled_at(dir.path(), false).expect("关闭应成功");
        assert!(!file_logging_enabled_at(dir.path()));
        set_file_logging_enabled_at(dir.path(), true).expect("开启应成功");
        assert!(file_logging_enabled_at(dir.path()));
    }

    #[test]
    fn init_tracing_is_idempotent() {
        init_tracing();
        init_tracing();
    }
}
