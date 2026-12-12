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
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
        // D44/G16：全部可达 = ok（正常），A/B/C 保持原故障语义。
        return ("ok".to_string(), "internet_ok".to_string());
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

use std::future::Future;
use std::net::Ipv4Addr;
use std::pin::Pin;
use std::time::{Duration, Instant};

use crate::platform;

/// 预检探测异步返回类型。
pub type ProbeFuture<'a> = Pin<Box<dyn Future<Output = PrecheckStep> + Send + 'a>>;

/// 预检探测器抽象（单元/组件测试可注入三态结果）。
pub trait PrecheckProbe: Send + Sync {
    /// 默认网关可达性。
    fn gateway(&self, gateway: Option<Ipv4Addr>) -> ProbeFuture<'_>;
    /// 校内 DNS 可用性。
    fn campus_dns(&self, servers: Vec<Ipv4Addr>) -> ProbeFuture<'_>;
    /// 校内站点可用性。
    fn campus_site(&self, sites: Vec<String>) -> ProbeFuture<'_>;
    /// 公网可用性。
    fn internet(&self, sites: Vec<String>) -> ProbeFuture<'_>;
}

/// 真实探测器：ICMP/TCP 网关、自研 DNS、HTTPS。
pub struct SystemProbe {
    client: reqwest::Client,
}

impl SystemProbe {
    /// 创建探测器（单请求超时 3s）。
    pub fn new() -> Self {
        let client = crate::http::client_builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_default();
        Self { client }
    }
}

impl Default for SystemProbe {
    fn default() -> Self {
        Self::new()
    }
}

async fn https_reachable(client: &reqwest::Client, url: &str) -> Option<u64> {
    let start = Instant::now();
    let response = client
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    let status = response.status().as_u16();
    if status < 600 {
        Some(start.elapsed().as_millis() as u64)
    } else {
        None
    }
}

impl PrecheckProbe for SystemProbe {
    fn gateway(&self, gateway: Option<Ipv4Addr>) -> ProbeFuture<'_> {
        Box::pin(async move {
            let Some(gateway) = gateway else {
                return PrecheckStep::failed("gateway", "no_default_gateway");
            };
            // 1) ICMP（Windows IcmpSendEcho；无权限时回退 TCP）
            let icmp = tokio::task::spawn_blocking(move || {
                platform::current().ping_v4(gateway, Duration::from_secs(2))
            })
            .await
            .ok()
            .flatten();
            if let Some(rtt) = icmp {
                return PrecheckStep::ok("gateway", Some(rtt));
            }
            // 2) TCP 443/80（不调用系统命令）
            for port in [443u16, 80u16] {
                let start = Instant::now();
                let connect =
                    tokio::net::TcpStream::connect(std::net::SocketAddr::from((gateway, port)));
                if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(2), connect).await {
                    return PrecheckStep::ok("gateway", Some(start.elapsed().as_millis() as u64));
                }
            }
            PrecheckStep::failed("gateway", "timeout")
        })
    }

    fn campus_dns(&self, servers: Vec<Ipv4Addr>) -> ProbeFuture<'_> {
        Box::pin(async move {
            if servers.is_empty() {
                return PrecheckStep::failed("campus_dns", "no_dns_configured");
            }
            let mut last_error = String::from("timeout");
            for server in servers {
                match crate::probe::dns::query_a(server, "www.sdu.edu.cn", Duration::from_secs(3))
                    .await
                {
                    Ok(rtt) => return PrecheckStep::ok("campus_dns", Some(rtt)),
                    Err(err) => last_error = err.to_string(),
                }
            }
            PrecheckStep::failed("campus_dns", last_error)
        })
    }

    fn campus_site(&self, sites: Vec<String>) -> ProbeFuture<'_> {
        Box::pin(async move {
            if sites.is_empty() {
                return PrecheckStep::failed("campus_site", "no_site_configured");
            }
            for site in sites {
                if let Some(rtt) = https_reachable(&self.client, &site).await {
                    return PrecheckStep::ok("campus_site", Some(rtt));
                }
            }
            PrecheckStep::failed("campus_site", "timeout")
        })
    }

    fn internet(&self, sites: Vec<String>) -> ProbeFuture<'_> {
        Box::pin(async move {
            if sites.is_empty() {
                return PrecheckStep::failed("internet", "no_site_configured");
            }
            for site in sites {
                if let Some(rtt) = https_reachable(&self.client, &site).await {
                    return PrecheckStep::ok("internet", Some(rtt));
                }
            }
            PrecheckStep::failed("internet", "timeout")
        })
    }
}

/// 串行执行四层预检并分类（顺序：网关 -> 校内 DNS -> 校内站点 -> 公网）。
pub async fn run_precheck<P: PrecheckProbe + ?Sized>(
    prober: &P,
    gateway: Option<Ipv4Addr>,
    campus_dns: Vec<Ipv4Addr>,
    campus_sites: Vec<String>,
    internet_sites: Vec<String>,
) -> PrecheckResult {
    let gateway_step = prober.gateway(gateway).await;
    let dns_step = prober.campus_dns(campus_dns).await;
    let site_step = prober.campus_site(campus_sites).await;
    let internet_step = prober.internet(internet_sites).await;
    build_result(gateway_step, dns_step, site_step, internet_step)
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
    fn classifies_all_ok_as_ok() {
        let value = result(true, true, true, true);
        assert_eq!(value.classification, "ok");
        assert_eq!(value.status, "internet_ok");
    }
}
