//! DNS 修复（architecture §7.4 / service_logic §3.6.3，BR-09，D19 预设）。
//!
//! 检测：读取系统 DNS 服务器，逐个做自研 UDP/TCP 53 查询（www.sdu.edu.cn）；
//! 全部不可用判为异常。修复：预设（10.2.12.153 / 223.5.5.5 / 119.29.29.29 /
//! 114.114.114.114）或自定义 IP；先验证所选 DNS 可达再提权应用，失败回滚原值。

use std::net::IpAddr;

use serde_json::{json, Value};

use super::helper::HelperOp;
use super::{
    make_result, FixApplyRequest, FixApplyResult, FixEnvironment, FixItem, FixOption, OPTION_GUIDE,
};

/// 修复项 key。
pub const KEY: &str = "dns";
/// 选项：使用预设 DNS。
pub const OPTION_PRESET: &str = "preset";
/// 选项：自定义 DNS。
pub const OPTION_CUSTOM: &str = "custom";
/// D19 预设 DNS 列表。
pub const PRESETS: [&str; 4] = [
    "10.2.12.153",
    "223.5.5.5",
    "119.29.29.29",
    "114.114.114.114",
];
/// 验证 DNS 时使用的域名（校内站点）。
pub const VERIFY_DOMAIN: &str = "www.sdu.edu.cn";
/// 检测时最多探测的 DNS 数量。
pub const MAX_PROBE_SERVERS: usize = 4;

/// 校验并规范化 DNS 服务器 IP。
pub fn parse_server_ip(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("DNS 服务器为空".to_string());
    }
    let address: IpAddr = trimmed
        .parse()
        .map_err(|_| "DNS 服务器不是合法 IP".to_string())?;
    Ok(address.to_string())
}

/// 是否在 D19 预设列表中。
pub fn is_preset(text: &str) -> bool {
    PRESETS.contains(&text.trim())
}

/// 原始值（报告 fixes.original）。
pub fn original_value(servers: &[String]) -> Value {
    json!({"servers": servers})
}

/// 检测 DNS 异常（BR-09）：无 DNS 或全部不可用。
pub async fn detect(env: &dyn FixEnvironment) -> FixItem {
    let servers = env.dns_servers();
    let mut ok = false;
    for server in servers.iter().take(MAX_PROBE_SERVERS) {
        if env.probe_dns(server.clone()).await {
            ok = true;
            break;
        }
    }
    let abnormal = servers.is_empty() || !ok;
    let options = if abnormal {
        if env.can_elevate() {
            vec![
                FixOption::with_values(
                    OPTION_PRESET,
                    "使用预设 DNS",
                    PRESETS.iter().map(|value| value.to_string()).collect(),
                ),
                FixOption::with_value(OPTION_CUSTOM, "自定义", "ip"),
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
        detected: json!({"servers": servers, "ok": ok}),
        needs_privilege: abnormal && env.can_elevate(),
        options,
    }
}

/// 解析用户选择的 DNS（option_id = preset/custom）。
pub fn selected_server(option_id: &str, value: Option<&str>) -> Result<String, String> {
    match option_id {
        OPTION_PRESET => {
            let Some(value) = value else {
                return Err("缺少预设 DNS 值（values 之一）".to_string());
            };
            if !is_preset(value) {
                return Err(format!("{} 不是预设 DNS", value.trim()));
            }
            parse_server_ip(value)
        }
        OPTION_CUSTOM => {
            let Some(value) = value else {
                return Err("缺少自定义 DNS（ip）".to_string());
            };
            parse_server_ip(value)
        }
        other => Err(format!("未知 DNS 修复选项: {other}")),
    }
}

/// 回滚原 DNS（原列表为空时无法回滚，返回 false）。
pub async fn restore(
    env: &dyn FixEnvironment,
    adapter_guid: &str,
    original_servers: &[String],
) -> bool {
    if original_servers.is_empty() {
        return false;
    }
    matches!(
        env.apply_privileged(HelperOp::SetDns {
            adapter_guid: adapter_guid.to_string(),
            servers: original_servers.to_vec(),
        })
        .await,
        super::helper::HelperOutcome::Ok
    )
}

/// 应用 DNS 修复：先验证所选 DNS 可达，提权应用后验证解析；失败回滚原值。
pub async fn apply(env: &dyn FixEnvironment, request: &FixApplyRequest) -> FixApplyResult {
    let original_servers = env.dns_servers();
    let original = original_value(&original_servers);
    if request.option_id == OPTION_GUIDE {
        return make_result(
            KEY,
            "skipped",
            "当前平台不支持自动修改 DNS，请按引导在系统设置中修改",
            original,
            false,
        );
    }
    let server = match selected_server(&request.option_id, request.value.as_deref()) {
        Ok(server) => server,
        Err(error) => {
            return make_result(KEY, "failed", error, original, false);
        }
    };
    let Some(adapter_guid) = env.adapter_guid() else {
        return make_result(
            KEY,
            "failed",
            "未找到可设置 DNS 的网卡（接口 GUID 缺失）",
            original,
            false,
        );
    };
    if !env.probe_dns(server.clone()).await {
        return make_result(
            KEY,
            "failed",
            format!("所选 DNS {server} 不可达（UDP/TCP 53 查询失败），已拒绝设置"),
            original,
            false,
        );
    }
    let target = HelperOp::SetDns {
        adapter_guid: adapter_guid.clone(),
        servers: vec![server.clone()],
    };
    match env.apply_privileged(target).await {
        super::helper::HelperOutcome::Denied => make_result(
            KEY,
            "denied",
            "已取消授权（UAC），DNS 设置未修改",
            original,
            true,
        ),
        super::helper::HelperOutcome::Failed(error) => {
            let restored = restore(env, &adapter_guid, &original_servers).await;
            make_result(
                KEY,
                "failed",
                format!("设置 DNS 失败：{error}"),
                original,
                restored,
            )
        }
        super::helper::HelperOutcome::Ok => {
            let present = env.dns_servers().iter().any(|item| item == &server);
            let verified =
                present && env.probe_dns(server.clone()).await && env.verify_resolution().await;
            if verified {
                make_result(
                    KEY,
                    "changed",
                    format!("已设置 DNS 为 {server} 并验证解析"),
                    original,
                    false,
                )
            } else {
                let restored = restore(env, &adapter_guid, &original_servers).await;
                make_result(
                    KEY,
                    "failed",
                    "DNS 应用后验证失败，已恢复原 DNS",
                    original,
                    restored,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fix::test_support::MockEnvironment;

    fn request(option_id: &str, value: Option<&str>) -> FixApplyRequest {
        FixApplyRequest {
            key: KEY.to_string(),
            option_id: option_id.to_string(),
            value: value.map(str::to_string),
        }
    }

    fn guid() -> String {
        "{4D36E972-E325-11CE-BFC1-08002BE10318}".to_string()
    }

    #[tokio::test]
    async fn detect_marks_all_dns_down_as_abnormal() {
        let env = MockEnvironment::new()
            .with_dns(vec!["10.2.12.153".to_string()])
            .with_dns_reachable(false)
            .with_elevation();
        let item = detect(&env).await;
        assert!(item.abnormal);
        assert_eq!(item.detected["ok"], false);
        let option_ids: Vec<&str> = item
            .options
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        assert_eq!(option_ids, vec![OPTION_PRESET, OPTION_CUSTOM]);
        assert_eq!(item.options[0].values.as_ref().map(Vec::len), Some(4));
        assert_eq!(item.options[1].requires_value.as_deref(), Some("ip"));
    }

    #[tokio::test]
    async fn detect_marks_partial_availability_as_ok() {
        let env = MockEnvironment::new()
            .with_dns(vec!["10.2.12.153".to_string()])
            .with_dns_reachable(true)
            .with_elevation();
        let item = detect(&env).await;
        assert!(!item.abnormal);
        assert!(item.options.is_empty());
    }

    #[tokio::test]
    async fn detect_without_privilege_shows_guide() {
        let env = MockEnvironment::new()
            .without_elevation()
            .with_dns(Vec::new())
            .with_dns_reachable(false);
        let item = detect(&env).await;
        assert!(item.abnormal);
        assert!(!item.needs_privilege);
        assert_eq!(item.options[0].id, OPTION_GUIDE);
    }

    #[tokio::test]
    async fn apply_preset_succeeds() {
        let env = MockEnvironment::new()
            .with_dns(vec!["1.1.1.1".to_string()])
            .with_dns_reachable(true)
            .with_resolution(true)
            .with_guid(guid())
            .with_elevation();
        let result = apply(&env, &request(OPTION_PRESET, Some("10.2.12.153"))).await;
        assert_eq!(result.result, "changed", "detail={}", result.detail);
        assert!(!result.restored);
        assert_eq!(env.dns_servers(), vec!["10.2.12.153".to_string()]);
        assert!(matches!(
            &env.applied_ops()[0],
            HelperOp::SetDns { servers, .. } if servers == &vec!["10.2.12.153".to_string()]
        ));
    }

    #[tokio::test]
    async fn apply_custom_succeeds() {
        let env = MockEnvironment::new()
            .with_dns(Vec::new())
            .with_dns_reachable(true)
            .with_resolution(true)
            .with_guid(guid())
            .with_elevation();
        let result = apply(&env, &request(OPTION_CUSTOM, Some("223.5.5.5"))).await;
        assert_eq!(result.result, "changed");
    }

    #[tokio::test]
    async fn apply_rejects_invalid_or_unreachable_dns() {
        let env = MockEnvironment::new()
            .with_dns(Vec::new())
            .with_dns_reachable(false)
            .with_guid(guid())
            .with_elevation();
        let result = apply(&env, &request(OPTION_PRESET, Some("8.8.8.8"))).await;
        assert_eq!(result.result, "failed");
        assert!(result.detail.contains("不是预设"));
        let result = apply(&env, &request(OPTION_CUSTOM, Some("not-ip"))).await;
        assert_eq!(result.result, "failed");
        let result = apply(&env, &request(OPTION_PRESET, Some("10.2.12.153"))).await;
        assert_eq!(result.result, "failed");
        assert!(result.detail.contains("不可达"));
        assert!(env.applied_ops().is_empty(), "不可达 DNS 不得应用");
    }

    #[tokio::test]
    async fn apply_dns_denied_by_uac() {
        let env = MockEnvironment::new()
            .with_dns(vec!["1.1.1.1".to_string()])
            .with_dns_reachable(true)
            .with_guid(guid())
            .with_elevation()
            .with_outcome(super::super::helper::HelperOutcome::Denied);
        let result = apply(&env, &request(OPTION_PRESET, Some("10.2.12.153"))).await;
        assert_eq!(result.result, "denied");
        assert!(result.restored);
    }

    #[tokio::test]
    async fn apply_dns_verification_failure_rolls_back() {
        let env = MockEnvironment::new()
            .with_dns(vec!["1.1.1.1".to_string()])
            .with_dns_reachable(true)
            .with_resolution(false)
            .with_guid(guid())
            .with_elevation();
        let result = apply(&env, &request(OPTION_PRESET, Some("10.2.12.153"))).await;
        assert_eq!(result.result, "failed");
        assert!(result.restored);
        let applied = env.applied_ops();
        assert_eq!(applied.len(), 2, "应用 + 回滚: {applied:?}");
        assert!(matches!(
            &applied[1],
            HelperOp::SetDns { servers, .. } if servers == &vec!["1.1.1.1".to_string()]
        ));
    }

    #[tokio::test]
    async fn apply_without_adapter_guid_fails() {
        let env = MockEnvironment::new()
            .with_dns(Vec::new())
            .with_dns_reachable(true)
            .with_elevation();
        let result = apply(&env, &request(OPTION_PRESET, Some("10.2.12.153"))).await;
        assert_eq!(result.result, "failed");
        assert!(result.detail.contains("网卡"));
    }

    #[tokio::test]
    async fn apply_guide_returns_skipped() {
        let env = MockEnvironment::new().with_elevation();
        let result = apply(&env, &request(OPTION_GUIDE, None)).await;
        assert_eq!(result.result, "skipped");
    }

    #[test]
    fn validates_dns_presets_and_custom() {
        assert!(is_preset("10.2.12.153"));
        assert!(is_preset(" 223.5.5.5 "));
        assert!(!is_preset("8.8.8.8"));
        assert_eq!(
            selected_server(OPTION_PRESET, Some("10.2.12.153")).expect("合法"),
            "10.2.12.153"
        );
        assert!(selected_server(OPTION_PRESET, Some("8.8.8.8")).is_err());
        assert!(selected_server(OPTION_PRESET, None).is_err());
        assert_eq!(
            selected_server(OPTION_CUSTOM, Some(" 223.5.5.5 ")).expect("合法"),
            "223.5.5.5"
        );
        assert_eq!(
            selected_server(OPTION_CUSTOM, Some("2001:4860:4860::8888")).expect("合法"),
            "2001:4860:4860::8888"
        );
        assert!(selected_server(OPTION_CUSTOM, Some("not-ip")).is_err());
        assert!(selected_server(OPTION_CUSTOM, None).is_err());
        assert!(selected_server("unknown", Some("10.2.12.153")).is_err());
    }

    #[test]
    fn original_value_contains_servers() {
        let value = original_value(&["10.2.12.153".to_string()]);
        assert_eq!(value["servers"][0], "10.2.12.153");
    }
}
