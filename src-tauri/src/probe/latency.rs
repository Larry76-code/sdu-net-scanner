//! 延迟 / 抖动 / 丢包探测引擎（architecture §6.6，ipc-contract §2A.1 perf 分区）。
//!
//! 每目标默认 10 次采样、间隔 200ms、超时 1000ms；ICMP 走平台 API
//! （Windows IcmpSendEcho），被屏蔽时回退 TCP connect 并把 method 标注为 tcp。
//! 统计量（min/median/p90/max/jitter/loss）全部为整数毫秒，禁止 float（D38）。

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::dns;

/// 单次探测默认采样次数（architecture §6.6）。
pub const DEFAULT_SAMPLES: u32 = 10;
/// 采样间隔。
pub const DEFAULT_INTERVAL_MS: u64 = 200;
/// 单次探测超时。
pub const DEFAULT_TIMEOUT_MS: u64 = 1_000;
/// 采样次数上限（配置可调，防滥用）。
pub const MAX_SAMPLES: u32 = 20;

/// 探测异步返回类型。
pub type LatencyFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 延迟探测抽象（单元/组件测试可注入脚本化结果）。
pub trait LatencyProbe: Send + Sync {
    /// 单次 ICMP 探测；返回 RTT 毫秒，超时/不可用返回 None。
    fn ping(&self, target: Ipv4Addr, timeout: Duration) -> LatencyFuture<'_, Option<u32>>;
    /// 单次 TCP connect 探测（ICMP 被屏蔽时的 fallback）。
    fn tcp_connect(
        &self,
        target: Ipv4Addr,
        port: u16,
        timeout: Duration,
    ) -> LatencyFuture<'_, Option<u32>>;
    /// 解析目标为 IPv4（域名走自研 DNS，失败回退系统解析 API）。
    fn resolve(
        &self,
        host: String,
        dns_servers: Vec<Ipv4Addr>,
    ) -> LatencyFuture<'_, Option<Ipv4Addr>>;
}

/// 探测参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatencyConfig {
    /// 采样次数。
    pub samples: u32,
    /// 采样间隔。
    pub interval: Duration,
    /// 单次探测超时。
    pub timeout: Duration,
}

impl Default for LatencyConfig {
    fn default() -> Self {
        Self {
            samples: DEFAULT_SAMPLES,
            interval: Duration::from_millis(DEFAULT_INTERVAL_MS),
            timeout: Duration::from_millis(DEFAULT_TIMEOUT_MS),
        }
    }
}

impl LatencyConfig {
    /// 依据配置的采样次数构造（0 用默认值，超过上限截断）。
    pub fn for_samples(samples: u32) -> Self {
        let samples = if samples == 0 {
            DEFAULT_SAMPLES
        } else {
            samples.min(MAX_SAMPLES)
        };
        Self {
            samples,
            ..Self::default()
        }
    }

    /// 测试/真机快速验证用（可调间隔与超时）。
    pub fn fast(samples: u32, interval: Duration, timeout: Duration) -> Self {
        Self {
            samples: samples.clamp(1, MAX_SAMPLES),
            interval,
            timeout,
        }
    }
}

/// 单个目标的统计结果（整数毫秒）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PingSummary {
    /// 目标 key（gateway / campus_dns_0 ...）。
    pub key: String,
    /// 目标主机。
    pub host: String,
    /// 方法：icmp / tcp。
    pub method: String,
    /// 发送次数。
    pub sent: u32,
    /// 接收次数。
    pub received: u32,
    /// 丢包率（0-100 整数）。
    pub loss_pct: u32,
    /// 最小 RTT。
    pub min_ms: u32,
    /// 中位 RTT。
    pub median_ms: u32,
    /// P90 RTT。
    pub p90_ms: u32,
    /// 最大 RTT。
    pub max_ms: u32,
    /// 抖动（相邻接收样本 RTT 差的平均值）。
    pub jitter_ms: u32,
}

/// 有序样本（None 表示丢包）的统计量。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// 发送次数。
    pub sent: u32,
    /// 接收次数。
    pub received: u32,
    /// 丢包率。
    pub loss_pct: u32,
    /// 最小 RTT。
    pub min_ms: u32,
    /// 中位 RTT。
    pub median_ms: u32,
    /// P90 RTT。
    pub p90_ms: u32,
    /// 最大 RTT。
    pub max_ms: u32,
    /// 抖动。
    pub jitter_ms: u32,
}

/// 最近秩百分位（入参必须升序；空切片返回 0）。
pub fn percentile_nearest_rank(sorted: &[u32], pct: u32) -> u32 {
    if sorted.is_empty() {
        return 0;
    }
    let pct = pct.min(100);
    let rank = ((pct as usize) * sorted.len()).div_ceil(100);
    let index = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[index]
}

/// 中位数（入参必须升序）。
pub fn median(sorted: &[u32]) -> u32 {
    percentile_nearest_rank(sorted, 50)
}

/// 抖动：相邻接收样本 RTT 差的平均值（整数毫秒）。
pub fn jitter(samples_ms: &[u32]) -> u32 {
    if samples_ms.len() < 2 {
        return 0;
    }
    let total: u64 = samples_ms
        .windows(2)
        .map(|pair| pair[0].abs_diff(pair[1]) as u64)
        .sum();
    (total / (samples_ms.len() as u64 - 1)) as u32
}

/// 对有序样本（None=丢包）求统计量。
pub fn stats(samples: &[Option<u32>]) -> Stats {
    let received: Vec<u32> = samples.iter().filter_map(|value| *value).collect();
    let sent = samples.len() as u32;
    if sent == 0 {
        return Stats::default();
    }
    let loss_pct = ((sent - received.len() as u32) * 100 + sent / 2) / sent;
    if received.is_empty() {
        return Stats {
            sent,
            received: 0,
            loss_pct: 100,
            ..Stats::default()
        };
    }
    let mut sorted = received.clone();
    sorted.sort_unstable();
    Stats {
        sent,
        received: received.len() as u32,
        loss_pct,
        min_ms: sorted[0],
        median_ms: median(&sorted),
        p90_ms: percentile_nearest_rank(&sorted, 90),
        max_ms: *sorted.last().expect("非空"),
        jitter_ms: jitter(&received),
    }
}

async fn tcp_rtt<P: LatencyProbe + ?Sized>(
    probe: &P,
    target: Ipv4Addr,
    timeout: Duration,
) -> Option<u32> {
    // 校内站点通常 443/80 至少有一个可达；均失败记为丢包。
    for port in [443u16, 80u16] {
        if let Some(rtt) = probe.tcp_connect(target, port, timeout).await {
            return Some(rtt);
        }
    }
    None
}

/// 对单目标执行完整采样并统计（可取消；取消时保留已采样本）。
pub async fn measure<P: LatencyProbe + ?Sized>(
    probe: &P,
    key: &str,
    host: &str,
    dns_servers: &[Ipv4Addr],
    config: LatencyConfig,
    cancel: &AtomicBool,
) -> PingSummary {
    let resolved = probe.resolve(host.to_string(), dns_servers.to_vec()).await;
    let mut samples: Vec<Option<u32>> = Vec::with_capacity(config.samples as usize);
    let mut method = "icmp".to_string();
    match resolved {
        None => {
            // 解析失败：不探测，全部记为丢包（loss=100），method 保持 icmp。
            samples.resize(config.samples as usize, None);
        }
        Some(target) => {
            let mut use_tcp = false;
            if cancel.load(Ordering::Relaxed) {
                return summary(key, host, &method, &samples);
            }
            let first = probe.ping(target, config.timeout).await;
            if let Some(rtt) = first {
                samples.push(Some(rtt));
            } else {
                // ICMP 被屏蔽：本目标整体回退 TCP（标注 method=tcp）。
                use_tcp = true;
                method = "tcp".to_string();
                samples.push(tcp_rtt(probe, target, config.timeout).await);
            }
            for _ in 1..config.samples {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                tokio::time::sleep(config.interval).await;
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let value = if use_tcp {
                    tcp_rtt(probe, target, config.timeout).await
                } else {
                    probe.ping(target, config.timeout).await
                };
                samples.push(value);
            }
        }
    }
    summary(key, host, &method, &samples)
}

fn summary(key: &str, host: &str, method: &str, samples: &[Option<u32>]) -> PingSummary {
    let stats = stats(samples);
    PingSummary {
        key: key.to_string(),
        host: host.to_string(),
        method: method.to_string(),
        sent: stats.sent,
        received: stats.received,
        loss_pct: stats.loss_pct,
        min_ms: stats.min_ms,
        median_ms: stats.median_ms,
        p90_ms: stats.p90_ms,
        max_ms: stats.max_ms,
        jitter_ms: stats.jitter_ms,
    }
}

/// 真实探测实现：平台 ICMP API + tokio TCP + 自研 DNS 解析。
pub struct SystemLatencyProbe;

impl LatencyProbe for SystemLatencyProbe {
    fn ping(&self, target: Ipv4Addr, timeout: Duration) -> LatencyFuture<'_, Option<u32>> {
        Box::pin(async move {
            let rtt = tokio::task::spawn_blocking(move || {
                crate::platform::current().ping_v4(target, timeout)
            })
            .await
            .ok()
            .flatten()?;
            Some(rtt as u32)
        })
    }

    fn tcp_connect(
        &self,
        target: Ipv4Addr,
        port: u16,
        timeout: Duration,
    ) -> LatencyFuture<'_, Option<u32>> {
        Box::pin(async move {
            let start = Instant::now();
            let address = SocketAddr::from((target, port));
            match tokio::time::timeout(timeout, tokio::net::TcpStream::connect(address)).await {
                Ok(Ok(_)) => Some(start.elapsed().as_millis() as u32),
                _ => None,
            }
        })
    }

    fn resolve(
        &self,
        host: String,
        dns_servers: Vec<Ipv4Addr>,
    ) -> LatencyFuture<'_, Option<Ipv4Addr>> {
        Box::pin(async move {
            if let Ok(address) = host.trim().parse::<Ipv4Addr>() {
                return Some(address);
            }
            for server in &dns_servers {
                if let Ok((addresses, _)) =
                    dns::query_a_record(*server, &host, Duration::from_secs(2)).await
                {
                    if let Some(address) = addresses.into_iter().next() {
                        return Some(address);
                    }
                }
            }
            // 自研 DNS 均失败时回退系统解析 API（仍不调用任何系统命令）。
            let lookup = tokio::net::lookup_host((host.as_str(), 443)).await.ok()?;
            lookup.into_iter().find_map(|address| match address.ip() {
                IpAddr::V4(address) => Some(address),
                IpAddr::V6(_) => None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[test]
    fn statistics_for_ordered_samples() {
        let samples = [Some(10), Some(20), Some(30), Some(40), None, Some(50)];
        let stats = stats(&samples);
        assert_eq!(stats.sent, 6);
        assert_eq!(stats.received, 5);
        assert_eq!(stats.loss_pct, 17); // 1/6 -> 17
        assert_eq!(stats.min_ms, 10);
        assert_eq!(stats.median_ms, 30);
        assert_eq!(stats.p90_ms, 50);
        assert_eq!(stats.max_ms, 50);
        // 相邻差：10 + 10 + 10 + 10 = 40 / 4 = 10
        assert_eq!(stats.jitter_ms, 10);
    }

    #[test]
    fn statistics_with_all_loss_and_empty() {
        let all_lost = stats(&[None, None, None]);
        assert_eq!(all_lost.sent, 3);
        assert_eq!(all_lost.received, 0);
        assert_eq!(all_lost.loss_pct, 100);
        assert_eq!(all_lost.max_ms, 0);
        assert_eq!(stats(&[]), Stats::default());
    }

    #[test]
    fn percentile_and_median_rounding() {
        let sorted = [1u32, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        assert_eq!(median(&sorted), 5);
        assert_eq!(percentile_nearest_rank(&sorted, 90), 9);
        assert_eq!(percentile_nearest_rank(&sorted, 100), 10);
        assert_eq!(percentile_nearest_rank(&[], 50), 0);
        assert_eq!(jitter(&[5]), 0);
    }

    struct MockLatencyProbe {
        ping_results: Mutex<VecDeque<Option<u32>>>,
        tcp_results: Mutex<VecDeque<Option<u32>>>,
        resolved: Option<Ipv4Addr>,
    }

    impl MockLatencyProbe {
        fn new(
            ping_results: Vec<Option<u32>>,
            tcp_results: Vec<Option<u32>>,
            resolved: Option<Ipv4Addr>,
        ) -> Self {
            Self {
                ping_results: Mutex::new(ping_results.into()),
                tcp_results: Mutex::new(tcp_results.into()),
                resolved,
            }
        }
    }

    impl LatencyProbe for MockLatencyProbe {
        fn ping(&self, _target: Ipv4Addr, _timeout: Duration) -> LatencyFuture<'_, Option<u32>> {
            Box::pin(async move {
                self.ping_results
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or(None)
            })
        }

        fn tcp_connect(
            &self,
            _target: Ipv4Addr,
            _port: u16,
            _timeout: Duration,
        ) -> LatencyFuture<'_, Option<u32>> {
            Box::pin(async move { self.tcp_results.lock().unwrap().pop_front().unwrap_or(None) })
        }

        fn resolve(
            &self,
            _host: String,
            _dns_servers: Vec<Ipv4Addr>,
        ) -> LatencyFuture<'_, Option<Ipv4Addr>> {
            let resolved = self.resolved;
            Box::pin(async move { resolved })
        }
    }

    fn fast_config(samples: u32) -> LatencyConfig {
        LatencyConfig::fast(samples, Duration::ZERO, Duration::from_millis(50))
    }

    #[tokio::test]
    async fn measures_icmp_sequence() {
        let probe = MockLatencyProbe::new(
            vec![Some(2), Some(3), None, Some(5), Some(6)],
            Vec::new(),
            Some(Ipv4Addr::new(10, 0, 0, 1)),
        );
        let summary = measure(
            &probe,
            "gateway",
            "10.0.0.1",
            &[],
            fast_config(5),
            &AtomicBool::new(false),
        )
        .await;
        assert_eq!(summary.method, "icmp");
        assert_eq!(summary.sent, 5);
        assert_eq!(summary.received, 4);
        assert_eq!(summary.loss_pct, 20);
        assert_eq!(summary.min_ms, 2);
        assert_eq!(summary.max_ms, 6);
    }

    #[tokio::test]
    async fn falls_back_to_tcp_when_icmp_blocked() {
        // 首个 ICMP 失败 -> 整体回退 TCP；TCP 首包与后续均成功。
        let probe = MockLatencyProbe::new(
            vec![None],
            vec![Some(7), Some(8), Some(9)],
            Some(Ipv4Addr::new(223, 5, 5, 5)),
        );
        let summary = measure(
            &probe,
            "public",
            "223.5.5.5",
            &[],
            fast_config(3),
            &AtomicBool::new(false),
        )
        .await;
        assert_eq!(summary.method, "tcp");
        assert_eq!(summary.sent, 3);
        assert_eq!(summary.received, 3);
        assert_eq!(summary.loss_pct, 0);
        assert_eq!(summary.min_ms, 7);
        assert_eq!(summary.max_ms, 9);
    }

    #[tokio::test]
    async fn unresolved_target_reports_total_loss() {
        let probe = MockLatencyProbe::new(Vec::new(), Vec::new(), None);
        let summary = measure(
            &probe,
            "campus_site",
            "www.sdu.edu.cn",
            &[],
            fast_config(4),
            &AtomicBool::new(false),
        )
        .await;
        assert_eq!(summary.sent, 4);
        assert_eq!(summary.received, 0);
        assert_eq!(summary.loss_pct, 100);
    }

    #[tokio::test]
    async fn cancellation_keeps_collected_samples() {
        let probe = MockLatencyProbe::new(
            vec![Some(1), Some(1), Some(1), Some(1), Some(1)],
            Vec::new(),
            Some(Ipv4Addr::new(10, 0, 0, 1)),
        );
        let cancel = AtomicBool::new(true);
        let summary = measure(&probe, "gateway", "10.0.0.1", &[], fast_config(5), &cancel).await;
        // 采集前即取消：没有任何样本。
        assert_eq!(summary.sent, 0);
        assert_eq!(summary.loss_pct, 0);
    }

    #[test]
    fn default_config_uses_architecture_budget() {
        let config = LatencyConfig::default();
        assert_eq!(config.samples, 10);
        assert_eq!(config.interval, Duration::from_millis(200));
        assert_eq!(config.timeout, Duration::from_millis(1000));
        assert_eq!(LatencyConfig::for_samples(0).samples, 10);
        assert_eq!(LatencyConfig::for_samples(99).samples, MAX_SAMPLES);
    }
}
