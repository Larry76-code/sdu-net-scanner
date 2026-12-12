//! 预检：网关 / 校内 DNS / 校内站点 / 公网三态分类（architecture §6.1，BR-04）。
//!
//! T12 定义数据结构与纯分类逻辑（供报告组装与单元测试）；
//! T13 补充真实探测器（TCP/ICMP、DNS 客户端、HTTPS）与 IPC 采集流程。

use serde::{Deserialize, Serialize};

/// 单个预检步骤结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrecheckStep {
    /// 步骤 key：gateway / campus_dns / campus_site / internet。
    pub key: String,
    /// 是否可达。
    pub ok: bool,
    /// RTT 毫秒（可达时）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u64>,
    /// 错误摘要（不可达时）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl PrecheckStep {
    /// 可达步骤。
    pub fn ok(key: &str, rtt_ms: Option<u64>) -> Self {
        Self {
            key: key.to_string(),
            ok: true,
            rtt_ms,
            error: None,
        }
    }

    /// 不可达步骤。
    pub fn failed(key: &str, error: impl Into<String>) -> Self {
        Self {
            key: key.to_string(),
            ok: false,
            rtt_ms: None,
            error: Some(error.into()),
        }
    }
}

/// 预检结果（写入报告 precheck 分区与 IPC CollectSummary）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrecheckResult {
    /// 状态：internet_ok / campus_no_internet / campus_dns_down / campus_service_down / ap_line_offline。
    pub status: String,
    /// 分类：A / B / C。
    pub classification: String,
    /// 四步探测结果（固定顺序）。
    pub steps: Vec<PrecheckStep>,
}

/// 依据各层可达性计算分类与状态。
///
/// 分类（architecture §6.1）：
/// - C：网关不可达（接入层故障）
/// - B：网关可达但校内 DNS 与校内站点均不可达（终端配置问题）
/// - A：其余（含出口/认证故障；全部可达时为 internet_ok）
pub fn classify(
    gateway_ok: bool,
    campus_dns_ok: bool,
    campus_site_ok: bool,
    internet_ok: bool,
) -> (String, String) {
    if !gateway_ok {
        return ("C".to_string(), "ap_line_offline".to_string());
    }
    if !campus_dns_ok && !campus_site_ok {
        return ("B".to_string(), "campus_dns_down".to_string());
    }
    if internet_ok {
        return ("A".to_string(), "internet_ok".to_string());
    }
    let status = if !campus_dns_ok {
        "campus_dns_down"
    } else if !campus_site_ok {
        "campus_service_down"
    } else {
        "campus_no_internet"
    };
    ("A".to_string(), status.to_string())
}

/// 构建 PrecheckResult（steps 按固定顺序：gateway / campus_dns / campus_site / internet）。
pub fn build_result(
    gateway: PrecheckStep,
    campus_dns: PrecheckStep,
    campus_site: PrecheckStep,
    internet: PrecheckStep,
) -> PrecheckResult {
    let (classification, status) = classify(gateway.ok, campus_dns.ok, campus_site.ok, internet.ok);
    PrecheckResult {
        status,
        classification,
        steps: vec![gateway, campus_dns, campus_site, internet],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(gateway: bool, dns: bool, site: bool, internet: bool) -> PrecheckResult {
        build_result(
            if gateway {
                PrecheckStep::ok("gateway", Some(2))
            } else {
                PrecheckStep::failed("gateway", "timeout")
            },
            if dns {
                PrecheckStep::ok("campus_dns", Some(9))
            } else {
                PrecheckStep::failed("campus_dns", "timeout")
            },
            if site {
                PrecheckStep::ok("campus_site", Some(30))
            } else {
                PrecheckStep::failed("campus_site", "timeout")
            },
            if internet {
                PrecheckStep::ok("internet", Some(20))
            } else {
                PrecheckStep::failed("internet", "timeout")
            },
        )
    }

    #[test]
    fn classifies_campus_no_internet_as_a() {
        let value = result(true, true, true, false);
        assert_eq!(value.classification, "A");
        assert_eq!(value.status, "campus_no_internet");
        assert_eq!(value.steps.len(), 4);
    }

    #[test]
    fn classifies_terminal_config_as_b() {
        let value = result(true, false, false, false);
        assert_eq!(value.classification, "B");
        assert_eq!(value.status, "campus_dns_down");
    }

    #[test]
    fn classifies_gateway_down_as_c() {
        let value = result(false, false, false, false);
        assert_eq!(value.classification, "C");
        assert_eq!(value.status, "ap_line_offline");
    }

    #[test]
    fn classifies_campus_service_down_as_a() {
        let value = result(true, true, false, false);
        assert_eq!(value.classification, "A");
        assert_eq!(value.status, "campus_service_down");
    }

    #[test]
    fn classifies_all_ok_as_internet_ok() {
        let value = result(true, true, true, true);
        assert_eq!(value.classification, "A");
        assert_eq!(value.status, "internet_ok");
    }
}
