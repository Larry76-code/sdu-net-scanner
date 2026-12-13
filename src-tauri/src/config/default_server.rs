//! 默认服务地址（D40）：构建期 NET_TOOL_DEFAULT_BASE_URL 注入；
//! 版本检查响应可更新并持久化（仅 https）；debug/测试允许 loopback http。
//!
//! 供版本检查/日志使用；报告上报使用签名配置中的 server.base_url。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use url::Url;

use crate::ipc::{codes, AppError};

/// 构建期默认服务地址环境变量名。
pub const ENV_DEFAULT_BASE_URL: &str = "NET_TOOL_DEFAULT_BASE_URL";
/// 测试/本地数据目录覆盖环境变量（不用于发布）。
pub const ENV_DATA_DIR: &str = "NET_TOOL_DATA_DIR";

const SETTINGS_FILE: &str = "settings.json";

/// Android 应用包名（与 tauri.conf.json 的 identifier 一致；有回归测试约束）。
pub const ANDROID_APP_ID: &str = "cn.edu.sdu.netscanner";

/// Android 应用内部存储根目录（config/logs/report 导出均落在应用私有目录）。
///
/// Android 上 `dirs::data_dir()` 返回 None（无 XDG/HOME），因此按 Android 应用私有
/// 存储约定探测可写目录（`/data/user/0/<pkg>/files`），**只做文件系统探测，不调用
/// 任何系统命令**；探测失败回退当前目录（独立模式仍可用，写失败会显式报错）。
#[cfg(target_os = "android")]
fn android_data_root() -> Option<PathBuf> {
    for base in ["/data/user/0", "/data/data"] {
        let candidate = PathBuf::from(base)
            .join(ANDROID_APP_ID)
            .join("files")
            .join("SDU")
            .join("NetScanner");
        if fs::create_dir_all(&candidate).is_ok() {
            return Some(candidate);
        }
    }
    None
}

/// 应用数据目录：NET_TOOL_DATA_DIR 覆盖，否则平台应用数据目录。
pub fn data_root() -> PathBuf {
    if let Ok(dir) = std::env::var(ENV_DATA_DIR) {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(target_os = "android")]
    if let Some(root) = android_data_root() {
        return root;
    }
    match dirs::data_dir() {
        Some(base) => base.join("SDU").join("NetScanner"),
        None => PathBuf::from(".").join("SDU").join("NetScanner"),
    }
}

/// 是否 loopback 主机。
pub fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host == "::1"
        || host == "0:0:0:0:0:0:0:1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .map(|addr| addr.is_loopback())
            .unwrap_or(false)
}

/// 上报地址安全规则：必须 https；debug/测试仅允许 loopback http（D40）。
pub fn is_safe_report_url(url: &Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => cfg!(debug_assertions) && url.host_str().map(is_loopback_host).unwrap_or(false),
        _ => false,
    }
}

/// 构建期注入的默认地址（未注入时为 None）。
pub fn build_time_base_url() -> Option<String> {
    option_env!("NET_TOOL_DEFAULT_BASE_URL")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn runtime_env_base_url() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var(ENV_DEFAULT_BASE_URL)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn validate_candidate(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    if is_safe_report_url(&url) {
        Some(url)
    } else {
        None
    }
}

fn settings_path_at(root: &Path) -> PathBuf {
    root.join(SETTINGS_FILE)
}

fn read_settings_at(root: &Path) -> Option<Value> {
    let text = fs::read_to_string(settings_path_at(root)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_settings_at(root: &Path, value: &Value) -> Result<(), AppError> {
    fs::create_dir_all(root)
        .map_err(|err| AppError::internal(format!("创建数据目录失败: {err}")))?;
    let path = settings_path_at(root);
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_vec(value)
        .map_err(|err| AppError::internal(format!("序列化设置失败: {err}")))?;
    fs::write(&tmp, &text).map_err(|err| AppError::internal(format!("写入设置失败: {err}")))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|err| AppError::internal(format!("更新设置失败: {err}")))
}

/// 读取持久化的默认服务地址（仅 https）。
pub fn persisted_base_url_at(root: &Path) -> Option<Url> {
    let settings = read_settings_at(root)?;
    let raw = settings.get("default_base_url")?.as_str()?;
    let url = Url::parse(raw).ok()?;
    if url.scheme() == "https" {
        Some(url)
    } else {
        None
    }
}

/// 读取持久化的默认服务地址。
pub fn persisted_base_url() -> Option<Url> {
    persisted_base_url_at(&data_root())
}

/// 生效的默认服务地址：持久化 > 运行时环境（debug）> 构建期注入。
pub fn effective_base_url() -> Option<Url> {
    if let Some(url) = persisted_base_url() {
        return Some(url);
    }
    if let Some(raw) = runtime_env_base_url() {
        if let Some(url) = validate_candidate(&raw) {
            return Some(url);
        }
    }
    build_time_base_url().and_then(|raw| validate_candidate(&raw))
}

/// 允许的 https 服务域名白名单（内置默认域 + 持久化更新域）。
pub fn allowed_https_hosts() -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    let mut push = |raw: Option<String>| {
        if let Some(raw) = raw {
            if let Ok(url) = Url::parse(&raw) {
                if url.scheme() == "https" {
                    if let Some(host) = url.host_str() {
                        let host = host.to_ascii_lowercase();
                        if !hosts.contains(&host) {
                            hosts.push(host);
                        }
                    }
                }
            }
        }
    };
    push(build_time_base_url());
    push(runtime_env_base_url());
    push(persisted_base_url().map(|url| url.to_string()));
    hosts
}

fn check_server_url(url: &Url, allowed_hosts: &[String]) -> Result<(), AppError> {
    if url.scheme() == "https" {
        let host = url
            .host_str()
            .ok_or_else(|| AppError::config_server_unsafe("服务地址缺少主机名"))?;
        if allowed_hosts
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(host))
        {
            return Ok(());
        }
        return Err(AppError::config_server_unsafe(
            "服务地址不在内置白名单内，已拒绝发送导入码",
        ));
    }
    if cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str().map(is_loopback_host).unwrap_or(false)
    {
        return Ok(());
    }
    Err(AppError::config_server_unsafe(
        "服务地址必须为 HTTPS 且域名在白名单内",
    ))
}

/// 校验深链中的 srv 地址（§8.4：https + 内置白名单；debug 允许 loopback http）。
pub fn validate_server_hint(raw: &str) -> Result<Url, AppError> {
    let url = Url::parse(raw.trim())
        .map_err(|_| AppError::config_server_unsafe("服务地址不是合法 URL"))?;
    check_server_url(&url, &allowed_https_hosts())?;
    Ok(url)
}

/// 持久化版本检查返回的新默认服务地址（仅 https）。
pub fn persist_default_base_url_at(root: &Path, url: &Url) -> Result<(), AppError> {
    if url.scheme() != "https" {
        return Err(AppError::config_server_unsafe(
            "默认服务地址必须为 HTTPS，忽略本次更新",
        ));
    }
    let mut settings = read_settings_at(root).unwrap_or_else(|| json!({}));
    if !settings.is_object() {
        settings = json!({});
    }
    settings["default_base_url"] = Value::String(url.as_str().to_string());
    write_settings_at(root, &settings)
}

/// 持久化默认服务地址（应用数据目录）。
pub fn persist_default_base_url(url: &Url) -> Result<(), AppError> {
    persist_default_base_url_at(&data_root(), url)
}

/// 错误码入口（供调用方映射，避免重复定义）。
pub fn unsafe_code() -> &'static str {
    codes::CONFIG_SERVER_UNSAFE
}

#[cfg(test)]
mod tests {
    #[test]
    fn android_app_id_matches_tauri_identifier() {
        let config = include_str!("../../tauri.conf.json");
        assert!(
            config.contains(&format!("\"identifier\": \"{}\"", super::ANDROID_APP_ID)),
            "Android 包名常量必须与 tauri.conf.json identifier 一致"
        );
    }

    use super::*;
    use crate::config::test_support::TempDir;

    fn https(url: &str) -> Url {
        Url::parse(url).expect("测试 URL 合法")
    }

    #[test]
    fn safety_rules() {
        assert!(is_safe_report_url(&https("https://net-tool.test.invalid")));
        assert!(is_safe_report_url(&https("http://127.0.0.1:8765")));
        assert!(!is_safe_report_url(&https("http://net-tool.test.invalid")));
        assert!(!is_safe_report_url(&https("ftp://net-tool.test.invalid")));
    }

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("127.8.8.8"));
        assert!(!is_loopback_host("10.0.0.1"));
        assert!(!is_loopback_host("net-tool.test.invalid"));
    }

    #[test]
    fn server_hint_validation() {
        assert!(validate_server_hint("http://127.0.0.1:8765").is_ok());
        let error = validate_server_hint("https://evil.example.com").expect_err("非白名单必须拒绝");
        assert_eq!(error.code, codes::CONFIG_SERVER_UNSAFE);
        let error = validate_server_hint("http://net-tool.test.invalid")
            .expect_err("非 loopback http 必须拒绝");
        assert_eq!(error.code, codes::CONFIG_SERVER_UNSAFE);
        assert!(validate_server_hint("not a url").is_err());
    }

    #[test]
    fn allowlist_matching() {
        let allowed = vec!["net-tool.sdu.edu.cn".to_string()];
        let url = https("https://net-tool.sdu.edu.cn/api");
        assert!(check_server_url(&url, &allowed).is_ok());
        let other = https("https://evil.example.com");
        assert!(check_server_url(&other, &allowed).is_err());
    }

    #[test]
    fn persists_https_default_base_url() {
        let dir = TempDir::new();
        let url = https("https://net-tool.sdu.edu.cn");
        persist_default_base_url_at(dir.path(), &url).expect("持久化应成功");
        assert_eq!(
            persisted_base_url_at(dir.path()).map(|value| value.to_string()),
            Some(url.to_string())
        );
        let http = https("http://net-tool.sdu.edu.cn");
        assert!(persist_default_base_url_at(dir.path(), &http).is_err());
    }
}
