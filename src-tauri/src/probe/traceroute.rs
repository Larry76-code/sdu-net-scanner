//! 自研 Tracert 链路探测引擎（architecture §6.7，ipc-contract §2A.1 traceroute 分区）。
//!
//! 硬性约束：不调用系统 tracert/traceroute，全部走平台 ICMP API：
//! - IPv4：IcmpSendEcho2 + IP_OPTION_INFORMATION.Ttl，读 11013（TTL 过期）取路由器地址；
//! - IPv6：Icmp6SendEcho2 + HopLimit。
//!
//! TTL/HopLimit 1..30，每跳 5 次探测；超时记 *（addrs 为空）并继续；到达目标停止。
//! 统计逐跳 sent/recv/loss/min/median/max/jitter（整数毫秒，禁止 float）。

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::dns;
use super::latency;

/// 单次探测异步返回类型。
pub type TraceFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 逐跳探测抽象（单元/组件测试可注入脚本化响应）。
pub trait TraceProbe: Send + Sync {
    /// IPv4 带 TTL 的探测；返回（响应地址, RTT 毫秒）。
    fn probe_v4(
        &self,
        target: Ipv4Addr,
        ttl: u8,
        timeout: Duration,
    ) -> TraceFuture<'_, Option<(Ipv4Addr, u32)>>;
    /// IPv6 带 HopLimit 的探测。
    fn probe_v6(
        &self,
        target: Ipv6Addr,
        hop_limit: u8,
        timeout: Duration,
    ) -> TraceFuture<'_, Option<(Ipv6Addr, u32)>>;

    /// 探测方式标注（报告 traceroute[].method）：icmp / udp / unavailable。
    ///
    /// Android 无提权能力时可能退到 UDP + IP_RECVERR；两者均不可用返回 unavailable
    /// （报告如实标注，不构造假跳）。
    fn method(&self) -> &'static str {
        "icmp"
    }
}

/// Tracert 参数（architecture §6.7 / §13.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceConfig {
    /// 最大跳数（1..=30）。
    pub max_hops: u8,
    /// 每跳探测次数。
    pub probes_per_hop: u32,
    /// 单次探测超时。
    pub probe_timeout: Duration,
    /// 单目标总预算（13.3：≤20s）。
    pub per_target_deadline: Duration,
}

impl Default for TraceConfig {
    fn default() -> Self {
        Self {
            max_hops: 30,
            probes_per_hop: 5,
            probe_timeout: Duration::from_millis(1_000),
            per_target_deadline: Duration::from_secs(20),
        }
    }
}

impl TraceConfig {
    /// 从配置参数构造（0 使用默认值；越界截断）。
    pub fn for_config(max_hops: u32, probes_per_hop: u32) -> Self {
        let default = Self::default();
        Self {
            max_hops: if max_hops == 0 {
                default.max_hops
            } else {
                max_hops.clamp(1, 30) as u8
            },
            probes_per_hop: if probes_per_hop == 0 {
                default.probes_per_hop
            } else {
                probes_per_hop.min(10)
            },
            ..default
        }
    }

    /// 真机快速验证用。
    pub fn fast(max_hops: u8, probes_per_hop: u32, timeout: Duration, deadline: Duration) -> Self {
        Self {
            max_hops: max_hops.clamp(1, 30),
            probes_per_hop: probes_per_hop.clamp(1, 10),
            probe_timeout: timeout,
            per_target_deadline: deadline,
        }
    }
}

/// 单跳统计（整数）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HopSummary {
    /// TTL / HopLimit。
    pub ttl: u8,
    /// 响应地址（同跳多地址表示路径变化）。
    pub addrs: Vec<String>,
    /// 发送次数。
    pub sent: u32,
    /// 接收次数。
    pub recv: u32,
    /// 丢包率。
    pub loss_pct: u32,
    /// 最小 RTT。
    pub min_ms: u32,
    /// 中位 RTT。
    pub median_ms: u32,
    /// 最大 RTT。
    pub max_ms: u32,
    /// 抖动。
    pub jitter_ms: u32,
}

/// 单目标探测结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraceSummary {
    /// 目标 key。
    pub key: String,
    /// 目标主机（原始输入）。
    pub target: String,
    /// 地址族：v4 / v6。
    pub family: String,
    /// 方法：icmp（当前实现；平台不可用时为空 hops）。
    pub method: String,
    /// 是否到达目标。
    pub reached: bool,
    /// 逐跳统计。
    pub hops: Vec<HopSummary>,
}

/// 解析目标域名/IP 的 v4 与 v6 地址（自研 DNS，失败回退系统解析 API）。
pub async fn resolve_target(
    host: &str,
    dns_servers: &[Ipv4Addr],
) -> (Option<Ipv4Addr>, Option<Ipv6Addr>) {
    let text = host.trim();
    if let Ok(address) = text.parse::<Ipv4Addr>() {
        return (Some(address), None);
    }
    if let Ok(address) = text.parse::<Ipv6Addr>() {
        return (None, Some(address));
    }
    let mut v4 = None;
    let mut v6 = None;
    for server in dns_servers {
        if v4.is_none() {
            if let Ok((addresses, _)) =
                dns::query_a_record(*server, text, Duration::from_secs(2)).await
            {
                v4 = addresses.into_iter().next();
            }
        }
        if v6.is_none() {
            if let Ok((addresses, _)) =
                dns::query_aaaa_record(*server, text, Duration::from_secs(2)).await
            {
                v6 = addresses.into_iter().next();
            }
        }
        if v4.is_some() || v6.is_some() {
            break;
        }
    }
    if v4.is_none() || v6.is_none() {
        if let Ok(addresses) = tokio::net::lookup_host((text, 443)).await {
            for address in addresses {
                match address.ip() {
                    IpAddr::V4(address) if v4.is_none() => v4 = Some(address),
                    IpAddr::V6(address) if v6.is_none() => v6 = Some(address),
                    _ => {}
                }
            }
        }
    }
    (v4, v6)
}

fn summarize_hop(ttl: u8, addrs: Vec<String>, samples: &[Option<u32>]) -> HopSummary {
    let stats = latency::stats(samples);
    HopSummary {
        ttl,
        addrs,
        sent: stats.sent,
        recv: stats.received,
        loss_pct: stats.loss_pct,
        min_ms: stats.min_ms,
        median_ms: stats.median_ms,
        max_ms: stats.max_ms,
        jitter_ms: stats.jitter_ms,
    }
}

async fn trace_v4<P: TraceProbe + ?Sized>(
    probe: &P,
    key: &str,
    host: &str,
    target: Ipv4Addr,
    config: &TraceConfig,
    cancel: &AtomicBool,
) -> TraceSummary {
    let method = probe.method();
    if method == "unavailable" {
        return TraceSummary {
            key: key.to_string(),
            target: host.to_string(),
            family: "v4".to_string(),
            method: method.to_string(),
            reached: false,
            hops: Vec::new(),
        };
    }
    let deadline = Instant::now() + config.per_target_deadline;
    let mut hops = Vec::new();
    let mut reached = false;
    for ttl in 1..=config.max_hops {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            break;
        }
        let mut samples: Vec<Option<u32>> = Vec::with_capacity(config.probes_per_hop as usize);
        let mut addrs: Vec<String> = Vec::new();
        for _ in 0..config.probes_per_hop {
            if Instant::now() >= deadline {
                break;
            }
            match probe.probe_v4(target, ttl, config.probe_timeout).await {
                Some((address, rtt)) => {
                    samples.push(Some(rtt));
                    let text = address.to_string();
                    if !addrs.contains(&text) {
                        addrs.push(text);
                    }
                    if address == target {
                        reached = true;
                    }
                }
                None => samples.push(None),
            }
        }
        hops.push(summarize_hop(ttl, addrs, &samples));
        if reached {
            break;
        }
    }
    TraceSummary {
        key: key.to_string(),
        target: host.to_string(),
        family: "v4".to_string(),
        method: method.to_string(),
        reached,
        hops,
    }
}

async fn trace_v6<P: TraceProbe + ?Sized>(
    probe: &P,
    key: &str,
    host: &str,
    target: Ipv6Addr,
    config: &TraceConfig,
    cancel: &AtomicBool,
) -> TraceSummary {
    let v6_method = probe.method();
    if v6_method == "unavailable" {
        return TraceSummary {
            key: key.to_string(),
            target: host.to_string(),
            family: "v6".to_string(),
            method: v6_method.to_string(),
            reached: false,
            hops: Vec::new(),
        };
    }
    let deadline = Instant::now() + config.per_target_deadline;
    let mut hops = Vec::new();
    let mut reached = false;
    for ttl in 1..=config.max_hops {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            break;
        }
        let mut samples: Vec<Option<u32>> = Vec::with_capacity(config.probes_per_hop as usize);
        let mut addrs: Vec<String> = Vec::new();
        for _ in 0..config.probes_per_hop {
            if Instant::now() >= deadline {
                break;
            }
            match probe.probe_v6(target, ttl, config.probe_timeout).await {
                Some((address, rtt)) => {
                    samples.push(Some(rtt));
                    let text = address.to_string();
                    if !addrs.contains(&text) {
                        addrs.push(text);
                    }
                    if address == target {
                        reached = true;
                    }
                }
                None => samples.push(None),
            }
        }
        hops.push(summarize_hop(ttl, addrs, &samples));
        if reached {
            break;
        }
    }
    TraceSummary {
        key: key.to_string(),
        target: host.to_string(),
        family: "v6".to_string(),
        method: v6_method.to_string(),
        reached,
        hops,
    }
}

/// 单目标双栈 tracert：有 v4 出口地址则执行 v4，有 AAAA 则执行 v6。
pub async fn trace<P: TraceProbe + ?Sized>(
    probe: &P,
    key: &str,
    host: &str,
    v4: Option<Ipv4Addr>,
    v6: Option<Ipv6Addr>,
    config: &TraceConfig,
    cancel: &AtomicBool,
) -> Vec<TraceSummary> {
    let mut results = Vec::new();
    if let Some(target) = v4 {
        results.push(trace_v4(probe, key, host, target, config, cancel).await);
    }
    if let Some(target) = v6 {
        results.push(trace_v6(probe, key, host, target, config, cancel).await);
    }
    results
}

/// 真实探测实现：Windows IcmpSendEcho2 / Icmp6SendEcho2（经平台 trait）。
pub struct SystemTraceProbe;

impl TraceProbe for SystemTraceProbe {
    fn probe_v4(
        &self,
        target: Ipv4Addr,
        ttl: u8,
        timeout: Duration,
    ) -> TraceFuture<'_, Option<(Ipv4Addr, u32)>> {
        Box::pin(async move {
            let outcome = tokio::task::spawn_blocking(move || {
                crate::platform::current().ping_v4_ttl(target, ttl, timeout)
            })
            .await
            .ok()
            .flatten()?;
            Some((outcome.0, outcome.1 as u32))
        })
    }

    fn probe_v6(
        &self,
        target: Ipv6Addr,
        hop_limit: u8,
        timeout: Duration,
    ) -> TraceFuture<'_, Option<(Ipv6Addr, u32)>> {
        Box::pin(async move {
            let outcome = tokio::task::spawn_blocking(move || {
                crate::platform::current().ping_v6_ttl(target, hop_limit, timeout)
            })
            .await
            .ok()
            .flatten()?;
            Some((outcome.0, outcome.1 as u32))
        })
    }

    fn method(&self) -> &'static str {
        crate::platform::current().icmp_method()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockTraceProbe {
        v4: Mutex<VecDeque<Option<(Ipv4Addr, u32)>>>,
        v6: Mutex<VecDeque<Option<(Ipv6Addr, u32)>>>,
    }

    impl TraceProbe for MockTraceProbe {
        fn probe_v4(
            &self,
            _target: Ipv4Addr,
            _ttl: u8,
            _timeout: Duration,
        ) -> TraceFuture<'_, Option<(Ipv4Addr, u32)>> {
            Box::pin(async move { self.v4.lock().unwrap().pop_front().unwrap_or(None) })
        }

        fn probe_v6(
            &self,
            _target: Ipv6Addr,
            _hop_limit: u8,
            _timeout: Duration,
        ) -> TraceFuture<'_, Option<(Ipv6Addr, u32)>> {
            Box::pin(async move { self.v6.lock().unwrap().pop_front().unwrap_or(None) })
        }
    }

    fn fast_config() -> TraceConfig {
        TraceConfig::fast(5, 2, Duration::from_millis(10), Duration::from_secs(5))
    }

    fn ip4(text: &str) -> Ipv4Addr {
        text.parse().expect("IPv4")
    }

    #[tokio::test]
    async fn state_machine_stops_when_target_reached() {
        let probe = MockTraceProbe::default();
        {
            let mut queue = probe.v4.lock().unwrap();
            // TTL 1: 网关；TTL 2: 中间路由；TTL 3: 到达目标。
            queue.push_back(Some((ip4("10.0.0.1"), 2)));
            queue.push_back(Some((ip4("10.0.0.1"), 3)));
            queue.push_back(Some((ip4("202.115.0.1"), 8)));
            queue.push_back(None);
            queue.push_back(Some((ip4("223.5.5.5"), 12)));
            queue.push_back(Some((ip4("223.5.5.5"), 14)));
        }
        let results = trace(
            &probe,
            "public",
            "223.5.5.5",
            Some(ip4("223.5.5.5")),
            None,
            &fast_config(),
            &AtomicBool::new(false),
        )
        .await;
        assert_eq!(results.len(), 1);
        let result = &results[0];
        assert!(result.reached);
        assert_eq!(result.family, "v4");
        assert_eq!(result.hops.len(), 3);
        assert_eq!(result.hops[0].addrs, vec!["10.0.0.1".to_string()]);
        assert_eq!(result.hops[0].sent, 2);
        assert_eq!(result.hops[0].recv, 2);
        assert_eq!(result.hops[1].recv, 1);
        assert_eq!(result.hops[1].loss_pct, 50);
        assert_eq!(result.hops[2].min_ms, 12);
        assert_eq!(result.hops[2].max_ms, 14);
    }

    #[tokio::test]
    async fn silent_hops_are_marked_and_continue_until_max() {
        let probe = MockTraceProbe::default();
        {
            let mut queue = probe.v4.lock().unwrap();
            queue.push_back(Some((ip4("10.0.0.1"), 1)));
            for _ in 0..4 {
                queue.push_back(None);
                queue.push_back(None);
            }
        }
        let results = trace(
            &probe,
            "target",
            "10.0.0.99",
            Some(ip4("10.0.0.99")),
            None,
            &fast_config(),
            &AtomicBool::new(false),
        )
        .await;
        let result = &results[0];
        assert!(!result.reached);
        assert_eq!(result.hops.len(), 5);
        assert!(result.hops[1].addrs.is_empty());
        assert_eq!(result.hops[1].recv, 0);
        assert_eq!(result.hops[1].loss_pct, 100);
    }

    #[tokio::test]
    async fn canceled_trace_returns_partial_hops() {
        let probe = MockTraceProbe::default();
        {
            let mut queue = probe.v4.lock().unwrap();
            queue.push_back(Some((ip4("10.0.0.1"), 1)));
        }
        let cancel = AtomicBool::new(true);
        let results = trace(
            &probe,
            "gateway",
            "10.0.0.1",
            Some(ip4("10.0.0.1")),
            None,
            &fast_config(),
            &cancel,
        )
        .await;
        assert_eq!(results[0].hops.len(), 0);
        assert!(!results[0].reached);
    }

    #[tokio::test]
    async fn dual_stack_runs_v6_when_aaaa_present() {
        let probe = MockTraceProbe::default();
        {
            let mut queue = probe.v6.lock().unwrap();
            let target: Ipv6Addr = "2001:db8::1".parse().expect("IPv6");
            queue.push_back(Some((target, 4)));
            queue.push_back(Some((target, 5)));
        }
        let results = trace(
            &probe,
            "v6-target",
            "v6.example",
            None,
            Some("2001:db8::1".parse().expect("IPv6")),
            &fast_config(),
            &AtomicBool::new(false),
        )
        .await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].family, "v6");
        assert!(results[0].reached);
        assert_eq!(results[0].hops.len(), 1);
    }

    #[tokio::test]
    async fn multiple_addresses_in_one_hop_mark_path_variation() {
        let probe = MockTraceProbe::default();
        {
            let mut queue = probe.v4.lock().unwrap();
            queue.push_back(Some((ip4("10.0.0.1"), 2)));
            queue.push_back(Some((ip4("10.0.0.2"), 3)));
            queue.push_back(Some((ip4("223.5.5.5"), 5)));
            queue.push_back(Some((ip4("223.5.5.5"), 6)));
        }
        let results = trace(
            &probe,
            "public",
            "223.5.5.5",
            Some(ip4("223.5.5.5")),
            None,
            &fast_config(),
            &AtomicBool::new(false),
        )
        .await;
        assert_eq!(results[0].hops[0].addrs.len(), 2);
    }

    #[test]
    fn config_defaults_follow_budget() {
        let config = TraceConfig::default();
        assert_eq!(config.max_hops, 30);
        assert_eq!(config.probes_per_hop, 5);
        assert_eq!(config.probe_timeout, Duration::from_millis(1000));
        assert_eq!(config.per_target_deadline, Duration::from_secs(20));
        assert_eq!(TraceConfig::for_config(0, 0).max_hops, 30);
        assert_eq!(TraceConfig::for_config(99, 99).max_hops, 30);
        assert_eq!(TraceConfig::for_config(99, 99).probes_per_hop, 10);
    }

    #[tokio::test]
    #[ignore = "真机测试：对默认网关与 223.5.5.5 做 ping + tracert，与系统对照（A17，需本机联网）"]
    async fn real_icmp_ping_and_trace() {
        use crate::platform;

        let adapters = platform::current().adapters().expect("网卡采集应成功");
        let gateway = crate::collect::select_gateway(&adapters);
        let mut targets: Vec<(String, String)> = Vec::new();
        if let Some(gateway) = gateway {
            targets.push(("gateway".to_string(), gateway.to_string()));
        }
        targets.push(("public".to_string(), "223.5.5.5".to_string()));
        assert!(!targets.is_empty(), "至少应有公网对照目标");

        let probe = latency::SystemLatencyProbe;
        let trace_probe = SystemTraceProbe;
        let latency_config = latency::LatencyConfig::fast(
            5,
            Duration::from_millis(200),
            Duration::from_millis(1_000),
        );
        let trace_config =
            TraceConfig::fast(30, 5, Duration::from_millis(1_000), Duration::from_secs(60));
        let dns_servers: Vec<Ipv4Addr> = adapters
            .iter()
            .filter(|adapter| adapter.status == "up")
            .flat_map(|adapter| adapter.dns.iter())
            .filter_map(|server| server.parse::<Ipv4Addr>().ok())
            .collect();
        let cancel = AtomicBool::new(false);

        for (key, host) in &targets {
            let ping =
                latency::measure(&probe, key, host, &dns_servers, latency_config, &cancel).await;
            let (v4, v6) = resolve_target(host, &dns_servers).await;
            let traces = trace(&trace_probe, key, host, v4, v6, &trace_config, &cancel).await;
            let hops: Vec<serde_json::Value> = traces
                .iter()
                .flat_map(|trace| trace.hops.iter())
                .map(|hop| {
                    serde_json::json!({
                        "ttl": hop.ttl,
                        "addrs": hop.addrs,
                        "sent": hop.sent,
                        "recv": hop.recv,
                        "loss_pct": hop.loss_pct,
                        "min_ms": hop.min_ms,
                        "median_ms": hop.median_ms,
                        "max_ms": hop.max_ms,
                        "jitter_ms": hop.jitter_ms,
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::json!({
                    "key": key,
                    "host": host,
                    "ping": {
                        "method": ping.method,
                        "sent": ping.sent,
                        "received": ping.received,
                        "loss_pct": ping.loss_pct,
                        "min_ms": ping.min_ms,
                        "median_ms": ping.median_ms,
                        "p90_ms": ping.p90_ms,
                        "max_ms": ping.max_ms,
                        "jitter_ms": ping.jitter_ms,
                    },
                    "trace_families": traces.iter().map(|trace| trace.family.clone()).collect::<Vec<_>>(),
                    "reached": traces.iter().any(|trace| trace.reached),
                    "hop_count": hops.len(),
                    "hops": hops,
                })
            );
        }
    }
}
