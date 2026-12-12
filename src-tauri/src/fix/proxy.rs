//! 代理修复（architecture §7.3 / service_logic §3.6.2，BR-08）。
//!
//! 检测：读取 WinINET/WinHTTP/环境变量代理，对非 PAC 代理做 TCP + HTTP CONNECT 可达性验证。
//! 修复：用户选择【禁用代理】或【设置新代理】；新地址必须先验证 TCP 可达 + CONNECT 成功，
//! 不可达直接拒绝设置；应用前保存原值，失败/取消回滚。

use serde_json::{json, Value};

use crate::platform::ProxyInfo;

use super::helper::{HelperOp, HelperOutcome};
use super::{
    make_result, FixApplyRequest, FixApplyResult, FixEnvironment, FixItem, FixOption, OPTION_GUIDE,
};

/// 修复项 key。
pub const KEY: &str = "proxy";
/// 选项：禁用代理。
pub const OPTION_DISABLE: &str = "disable";
/// 选项：设置新代理。
pub const OPTION_SET: &str = "set";

/// 解析 host:port（允许 http(s):// 与 socks= 前缀；返回不含 scheme 的 host 与端口）。
pub fn parse_host_port(text: &str) -> Result<(String, u16), String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("代理地址为空".to_string());
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err("代理地址包含空白或控制字符".to_string());
    }
    let mut value = trimmed;
    for prefix in ["http://", "https://", "socks5://", "socks://"] {
        if let Some(rest) = value.strip_prefix(prefix) {
            value = rest;
            break;
        }
    }
    for prefix in ["socks5=", "socks=", "http=", "https="] {
        if let Some(rest) = value.strip_prefix(prefix) {
            value = rest;
            break;
        }
    }
    let value = value.trim_end_matches('/');
    let (host, port) = value
        .rsplit_once(':')
        .ok_or_else(|| "代理地址必须为 host:port".to_string())?;
    if host.is_empty() {
        return Err("代理主机为空".to_string());
    }
    if host.len() > 255 {
        return Err("代理主机过长".to_string());
    }
    if host
        .chars()
        .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':' | '[' | ']' | '_')))
    {
        return Err("代理主机包含非法字符".to_string());
    }
    let port: u16 = port
        .parse()
        .map_err(|_| "代理端口不是合法数字".to_string())?;
    if port == 0 {
        return Err("代理端口必须为 1..65535".to_string());
    }
    Ok((host.to_string(), port))
}

/// 规范化回写用的服务器字符串（保留 socks 类型信息，供恢复原代理使用）。
pub fn server_text(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

/// 原始值（报告 fixes.original）。
pub fn original_value(proxy: Option<&ProxyInfo>) -> Value {
    match proxy {
        None => Value::Null,
        Some(proxy) => json!({
            "enabled": proxy.enabled,
            "type": proxy.proxy_type,
            "host": proxy.host,
            "port": proxy.port,
            "pac": proxy.pac,
            "sources": proxy.sources,
        }),
    }
}

fn detected_value(proxy: Option<&ProxyInfo>, reachable: Option<bool>) -> Value {
    let enabled = proxy.map(|info| info.enabled).unwrap_or(false);
    json!({"enabled": enabled, "reachable": reachable})
}

/// 检测代理异常（BR-08）：配置了非 PAC 代理但 TCP/CONNECT 不可达。
pub async fn detect(env: &dyn FixEnvironment) -> FixItem {
    let proxy = env.proxy();
    let (reachable, probe_needed) = match &proxy {
        None => (None, false),
        Some(info) if info.proxy_type == "pac" => (None, false),
        Some(info) => (None, info.enabled && info.port > 0),
    };
    let reachable = if probe_needed {
        let info = proxy.as_ref().expect("非空");
        Some(env.probe_proxy(info.host.clone(), info.port).await)
    } else {
        reachable
    };
    let abnormal = proxy
        .as_ref()
        .map(|info| info.enabled && info.proxy_type != "pac")
        .unwrap_or(false)
        && reachable == Some(false);
    let options = if abnormal {
        if env.can_elevate() {
            vec![
                FixOption::new(OPTION_DISABLE, "禁用代理"),
                FixOption::with_value(OPTION_SET, "设置新代理", "host:port"),
            ]
        } else {
            vec![FixOption::guide()]
        }
    } else {
        Vec::new()
    };
    FixItem {
        key: KEY.to_string(),
        abnormal,
        detected: if proxy
            .as_ref()
            .map(|info| info.proxy_type == "pac")
            .unwrap_or(false)
        {
            detected_value(proxy.as_ref(), None)
        } else {
            detected_value(proxy.as_ref(), reachable)
        },
        needs_privilege: abnormal && env.can_elevate(),
        options,
    }
}

/// 恢复原代理（助手应用失败/验证失败时回滚）；返回是否恢复成功。
pub async fn restore(env: &dyn FixEnvironment, original: Option<&ProxyInfo>) -> bool {
    let op = match original {
        None => super::helper::HelperOp::SetProxy {
            enabled: false,
            server: None,
            pac: None,
        },
        Some(info) if !info.pac.is_empty() => super::helper::HelperOp::SetProxy {
            enabled: true,
            server: None,
            pac: Some(info.pac.clone()),
        },
        Some(info) if info.host.is_empty() || info.port == 0 => super::helper::HelperOp::SetProxy {
            enabled: false,
            server: None,
            pac: None,
        },
        Some(info) => {
            let server = if info.proxy_type == "socks" {
                format!("socks={}", server_text(&info.host, info.port))
            } else {
                server_text(&info.host, info.port)
            };
            super::helper::HelperOp::SetProxy {
                enabled: true,
                server: Some(server),
                pac: None,
            }
        }
    };
    matches!(env.apply_privileged(op).await, HelperOutcome::Ok)
}

/// 应用代理修复：新地址先验证 TCP 可达 + CONNECT，失败/取消回滚原值。
pub async fn apply(env: &dyn FixEnvironment, request: &FixApplyRequest) -> FixApplyResult {
    let original_info = env.proxy();
    let original = original_value(original_info.as_ref());
    match request.option_id.as_str() {
        OPTION_GUIDE => make_result(
            KEY,
            "skipped",
            "当前平台不支持自动修复代理，请按引导手动修改",
            original,
            false,
        ),
        OPTION_DISABLE => {
            let target = HelperOp::SetProxy {
                enabled: false,
                server: None,
                pac: None,
            };
            match env.apply_privileged(target).await {
                HelperOutcome::Denied => make_result(
                    KEY,
                    "denied",
                    "已取消授权（UAC），代理设置未修改",
                    original,
                    true,
                ),
                HelperOutcome::Failed(error) => {
                    let restored = restore(env, original_info.as_ref()).await;
                    make_result(
                        KEY,
                        "failed",
                        format!("禁用代理失败：{error}"),
                        original,
                        restored,
                    )
                }
                HelperOutcome::Ok => {
                    let disabled = match env.proxy() {
                        None => true,
                        Some(info) => !info.enabled,
                    };
                    if disabled {
                        make_result(KEY, "disabled", "已禁用系统代理", original, false)
                    } else {
                        let restored = restore(env, original_info.as_ref()).await;
                        make_result(
                            KEY,
                            "failed",
                            "代理禁用后校验失败，已尝试恢复原值",
                            original,
                            restored,
                        )
                    }
                }
            }
        }
        OPTION_SET => {
            let Some(raw_value) = request.value.as_deref() else {
                return make_result(
                    KEY,
                    "failed",
                    "缺少新代理地址（host:port）",
                    original,
                    false,
                );
            };
            let (host, port) = match parse_host_port(raw_value) {
                Ok(parsed) => parsed,
                Err(error) => {
                    return make_result(
                        KEY,
                        "failed",
                        format!("代理地址非法：{error}"),
                        original,
                        false,
                    );
                }
            };
            let server = server_text(&host, port);
            if !env.probe_proxy(host.clone(), port).await {
                return make_result(
                    KEY,
                    "failed",
                    format!("新代理 {server} 不可达（TCP/CONNECT 失败），已拒绝设置"),
                    original,
                    false,
                );
            }
            let target = HelperOp::SetProxy {
                enabled: true,
                server: Some(server.clone()),
                pac: None,
            };
            match env.apply_privileged(target).await {
                HelperOutcome::Denied => make_result(
                    KEY,
                    "denied",
                    "已取消授权（UAC），代理设置未修改",
                    original,
                    true,
                ),
                HelperOutcome::Failed(error) => {
                    let restored = restore(env, original_info.as_ref()).await;
                    make_result(
                        KEY,
                        "failed",
                        format!("设置新代理失败：{error}"),
                        original,
                        restored,
                    )
                }
                HelperOutcome::Ok => {
                    let applied = match env.proxy() {
                        Some(info) => info.enabled && info.host == host && info.port == port,
                        None => false,
                    };
                    let verified = applied && env.probe_proxy(host.clone(), port).await;
                    if verified {
                        make_result(
                            KEY,
                            "changed",
                            format!("已设置新代理 {server} 并验证可达"),
                            original,
                            false,
                        )
                    } else {
                        let restored = restore(env, original_info.as_ref()).await;
                        make_result(
                            KEY,
                            "failed",
                            "新代理应用后验证失败，已恢复原代理",
                            original,
                            restored,
                        )
                    }
                }
            }
        }
        other => make_result(
            KEY,
            "failed",
            format!("未知代理修复选项: {other}"),
            original,
            false,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fix::helper::HelperOp;
    use crate::fix::test_support::MockEnvironment;
    use crate::platform::ProxyInfo;

    fn request(option_id: &str, value: Option<&str>) -> FixApplyRequest {
        FixApplyRequest {
            key: KEY.to_string(),
            option_id: option_id.to_string(),
            value: value.map(str::to_string),
        }
    }

    fn unreachable_proxy() -> ProxyInfo {
        ProxyInfo {
            enabled: true,
            proxy_type: "http".to_string(),
            host: "127.0.0.1".to_string(),
            port: 7890,
            pac: String::new(),
            sources: vec!["wininet".to_string()],
            reachable: Some(false),
        }
    }

    #[tokio::test]
    async fn detect_marks_unreachable_proxy_abnormal() {
        let env = MockEnvironment::new()
            .with_proxy(unreachable_proxy())
            .with_proxy_reachable(false)
            .with_elevation();
        let item = detect(&env).await;
        assert!(item.abnormal);
        assert_eq!(item.detected["enabled"], true);
        assert_eq!(item.detected["reachable"], false);
        assert!(item.needs_privilege);
        let option_ids: Vec<&str> = item
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        assert_eq!(option_ids, vec![OPTION_DISABLE, OPTION_SET]);
        assert_eq!(item.options[1].requires_value.as_deref(), Some("host:port"));
    }

    #[tokio::test]
    async fn detect_reachable_proxy_is_normal() {
        let env = MockEnvironment::new()
            .with_proxy(unreachable_proxy())
            .with_proxy_reachable(true)
            .with_elevation();
        let item = detect(&env).await;
        assert!(!item.abnormal);
        assert!(item.options.is_empty());
        assert!(!item.needs_privilege);
    }

    #[tokio::test]
    async fn detect_without_privilege_shows_guide() {
        let env = MockEnvironment::new()
            .without_elevation()
            .with_proxy(unreachable_proxy())
            .with_proxy_reachable(false);
        let item = detect(&env).await;
        assert!(item.abnormal);
        assert!(!item.needs_privilege);
        assert_eq!(item.options[0].id, OPTION_GUIDE);
    }

    #[tokio::test]
    async fn apply_disable_proxy_succeeds() {
        let env = MockEnvironment::new()
            .with_proxy(unreachable_proxy())
            .with_elevation();
        let result = apply(&env, &request(OPTION_DISABLE, None)).await;
        assert_eq!(result.result, "disabled");
        assert!(!result.restored);
        assert!(matches!(
            env.applied_ops()[0],
            HelperOp::SetProxy { enabled: false, .. }
        ));
    }

    #[tokio::test]
    async fn apply_disable_proxy_denied_by_uac() {
        let env = MockEnvironment::new()
            .with_proxy(unreachable_proxy())
            .with_elevation()
            .with_outcome(HelperOutcome::Denied);
        let result = apply(&env, &request(OPTION_DISABLE, None)).await;
        assert_eq!(result.result, "denied");
        assert!(result.restored);
    }

    #[tokio::test]
    async fn apply_set_rejects_invalid_or_unreachable_proxy() {
        let env = MockEnvironment::new()
            .with_proxy(unreachable_proxy())
            .with_proxy_reachable(false)
            .with_elevation();
        let result = apply(&env, &request(OPTION_SET, Some("bad address"))).await;
        assert_eq!(result.result, "failed");
        assert!(env.applied_ops().is_empty(), "非法地址不得触发提权");
        let result = apply(&env, &request(OPTION_SET, Some("127.0.0.1:7891"))).await;
        assert_eq!(result.result, "failed");
        assert!(result.detail.contains("不可达"));
        assert!(env.applied_ops().is_empty(), "不可达代理不得应用");
    }

    #[tokio::test]
    async fn apply_set_proxy_succeeds_after_verification() {
        let env = MockEnvironment::new()
            .with_proxy(unreachable_proxy())
            .with_elevation()
            .with_proxy_reachable(true);
        let result = apply(&env, &request(OPTION_SET, Some("10.2.12.10:8080"))).await;
        assert_eq!(result.result, "changed");
        assert!(!result.restored);
        let applied = env.applied_ops();
        assert!(matches!(
            &applied[0],
            HelperOp::SetProxy {
                enabled: true,
                server: Some(server),
                pac: None
            } if server == "10.2.12.10:8080"
        ));
    }

    #[tokio::test]
    async fn apply_set_proxy_verification_failure_rolls_back() {
        let env = MockEnvironment::new()
            .with_proxy(unreachable_proxy())
            .with_elevation()
            .with_proxy_reachable(true)
            .without_apply_effect();
        let result = apply(&env, &request(OPTION_SET, Some("10.2.12.10:8080"))).await;
        assert_eq!(result.result, "failed");
        assert!(result.restored);
        let applied = env.applied_ops();
        assert_eq!(applied.len(), 2, "应用 + 回滚各一次: {applied:?}");
        assert!(matches!(
            &applied[1],
            HelperOp::SetProxy {
                enabled: true,
                server: Some(server),
                ..
            } if server == "127.0.0.1:7890"
        ));
    }

    #[tokio::test]
    async fn apply_guide_and_unknown_options() {
        let env = MockEnvironment::new().with_elevation();
        let result = apply(&env, &request(OPTION_GUIDE, None)).await;
        assert_eq!(result.result, "skipped");
        let result = apply(&env, &request("bogus", None)).await;
        assert_eq!(result.result, "failed");
        assert!(env.applied_ops().is_empty());
    }

    #[test]
    fn parses_proxy_host_and_port() {
        assert_eq!(
            parse_host_port("127.0.0.1:7890").expect("合法"),
            ("127.0.0.1".to_string(), 7890)
        );
        assert_eq!(
            parse_host_port("http://proxy.sdu.edu.cn:8080/").expect("合法"),
            ("proxy.sdu.edu.cn".to_string(), 8080)
        );
        assert_eq!(
            parse_host_port("socks=127.0.0.1:1080").expect("合法"),
            ("127.0.0.1".to_string(), 1080)
        );
        assert!(parse_host_port("").is_err());
        assert!(parse_host_port("127.0.0.1").is_err());
        assert!(parse_host_port("127.0.0.1:0").is_err());
        assert!(parse_host_port("127.0.0.1:99999").is_err());
        assert!(parse_host_port("bad host:8080").is_err());
    }

    #[test]
    fn original_value_is_null_without_proxy() {
        assert_eq!(original_value(None), Value::Null);
        let proxy = ProxyInfo {
            enabled: true,
            proxy_type: "http".to_string(),
            host: "127.0.0.1".to_string(),
            port: 7890,
            pac: String::new(),
            sources: vec!["wininet".to_string()],
            reachable: None,
        };
        let value = original_value(Some(&proxy));
        assert_eq!(value["enabled"], true);
        assert_eq!(value["host"], "127.0.0.1");
        assert_eq!(value["port"], 7890);
    }
}
