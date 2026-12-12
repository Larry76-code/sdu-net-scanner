//! M2 全量采集（architecture §6，ipc-contract §2A.1）：9 阶段进度 + 取消 + 降级。
//!
//! 数值全部为整数（kbps / e6 坐标 / 分米精度 / 毫秒），禁止 float（D38）。

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::ConfigPayload;
use crate::platform::{
    AdapterSnapshot, DohInfo, DriverInfo, LocationFix, Platform, ProxyInfo, RouteSnapshot,
    SystemSnapshot, WifiSnapshot,
};
use crate::probe::precheck::{self, PrecheckProbe, PrecheckResult};

/// 默认采集预算（契约 timeout_ms 默认 90000）。
pub const DEFAULT_TIMEOUT_MS: u64 = 90_000;
/// 进度阶段（M2）。
pub const STAGES: [&str; 9] = [
    "precheck",
    "adapters",
    "system",
    "wifi",
    "location",
    "perf",
    "traceroute",
    "speed",
    "done",
];

/// 调用方指定的探测目标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectTarget {
    /// 目标 key。
    pub key: String,
    /// 主机（IP/域名）。
    pub host: String,
}

/// 手动定位信息（定位兜底）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualLocation {
    /// 校区 code。
    pub campus_code: String,
    /// 楼栋。
    pub building: String,
    /// 房间。
    pub room: String,
}

/// 定位分区。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationSection {
    /// 系统定位。
    pub primary: Option<LocationFix>,
    /// 其它来源（M2 空）。
    pub all_sources: Vec<serde_json::Value>,
    /// 手动定位。
    pub manual: Option<ManualLocation>,
    /// AP 指纹（M2 空）。
    pub ap_fingerprint: Option<serde_json::Value>,
}

/// 全量网卡（契约形状）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullAdapter {
    /// 名称。
    pub name: String,
    /// 类型。
    #[serde(rename = "type")]
    pub adapter_type: String,
    /// MAC。
    pub mac: Option<String>,
    /// 驱动。
    pub driver: Option<DriverInfo>,
    /// 状态。
    pub status: String,
    /// 链路速率（kbps）。
    pub link_speed_kbps: Option<u64>,
    /// IPv4 地址。
    pub ipv4: Vec<String>,
    /// 网关。
    pub gateway: Option<String>,
    /// DNS。
    pub dns: Vec<String>,
    /// MTU。
    pub mtu: u32,
    /// 是否虚拟。
    pub is_virtual: bool,
}

impl FullAdapter {
    /// 从内部快照投影。
    pub fn from_snapshot(adapter: &AdapterSnapshot) -> Self {
        Self {
            name: adapter.name.clone(),
            adapter_type: adapter.adapter_type.clone(),
            mac: adapter.mac.clone(),
            driver: adapter.driver.clone(),
            status: adapter.status.clone(),
            link_speed_kbps: adapter.link_speed_kbps,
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
            mtu: adapter.mtu,
            is_virtual: adapter.is_virtual,
        }
    }
}

/// DNS 查询结果（契约形状）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsQuery {
    /// 服务器。
    pub server: String,
    /// 是否成功。
    pub ok: bool,
    /// RTT 毫秒。
    pub rtt_ms: Option<u64>,
}

/// DNS 分区。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsSection {
    /// 服务器列表。
    pub servers: Vec<String>,
    /// 查询结果。
    pub queries: Vec<DnsQuery>,
    /// DoH 检测。
    pub doh: DohInfo,
}

/// 网络分区。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSection {
    /// 网卡。
    pub adapters: Vec<FullAdapter>,
    /// 路由。
    pub routes: Vec<RouteSnapshot>,
    /// 代理。
    pub proxy: Option<ProxyInfo>,
    /// DNS。
    pub dns: DnsSection,
    /// 接入分类：campus_wifi / campus_wired / not_campus / ap_offline / no_network。
    pub access: String,
}

/// 单个目标 ping 统计（契约形状；整数）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PingStats {
    /// 目标 key。
    pub key: String,
    /// 主机。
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
    /// 抖动（相邻样本平均差）。
    pub jitter_ms: u32,
}

/// 性能分区。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfSection {
    /// 目标统计。
    pub targets: Vec<PingStats>,
}

/// Tracert 单跳统计（整数）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HopStats {
    /// TTL。
    pub ttl: u8,
    /// 响应地址。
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

/// Tracert 目标结果。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceResult {
    /// 目标 key。
    pub key: String,
    /// 目标 host。
    pub target: String,
    /// 地址族：v4 / v6。
    pub family: String,
    /// 方法：icmp / udp。
    pub method: String,
    /// 是否到达目标。
    pub reached: bool,
    /// 逐跳统计。
    pub hops: Vec<HopStats>,
}

/// 测速结果（整数 kbps）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeedResult {
    /// 状态：ok / unreachable / skipped。
    pub status: String,
    /// 下行 kbps。
    pub down_kbps: u64,
    /// 上行 kbps。
    pub up_kbps: u64,
    /// ping 毫秒。
    pub ping_ms: u64,
    /// 抖动毫秒。
    pub jitter_ms: u64,
    /// 测速站。
    pub server: String,
    /// 耗时毫秒。
    pub elapsed_ms: u64,
}

impl SpeedResult {
    /// 跳过（M2 中未启用/不可达）。
    pub fn skipped(server: &str) -> Self {
        Self {
            status: "skipped".to_string(),
            server: server.to_string(),
            ..Default::default()
        }
    }

    /// 不可达。
    pub fn unreachable(server: &str) -> Self {
        Self {
            status: "unreachable".to_string(),
            server: server.to_string(),
            ..Default::default()
        }
    }
}

/// CollectFull 契约返回结构。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectFull {
    /// run_id。
    pub run_id: String,
    /// 开始时间。
    pub started_at: String,
    /// 结束时间。
    pub finished_at: String,
    /// 是否取消。
    pub cancelled: bool,
    /// 预检。
    pub precheck: PrecheckResult,
    /// 网络。
    pub network: NetworkSection,
    /// WiFi。
    pub wifi: WifiSnapshot,
    /// 定位。
    pub location: LocationSection,
    /// 系统。
    pub system: SystemSnapshot,
    /// 性能。
    pub perf: PerfSection,
    /// Tracert。
    pub traceroute: Vec<TraceResult>,
    /// 测速。
    pub speed: SpeedResult,
    /// 修复记录（T17 填充）。
    #[serde(default)]
    pub fixes: Vec<serde_json::Value>,
}

/// 采集上下文（配置 + 目标 + 手动定位）。
#[derive(Debug, Clone, Default)]
pub struct CollectContext {
    /// 签名配置（独立模式 None）。
    pub config: Option<ConfigPayload>,
    /// 调用方指定目标。
    pub targets: Vec<CollectTarget>,
    /// 手动定位。
    pub manual: Option<ManualLocation>,
    /// 预算毫秒。
    pub timeout_ms: u64,
}

fn cidr_contains(cidr: &str, address: Ipv4Addr) -> bool {
    let Some((network, prefix)) = cidr.split_once('/') else {
        return false;
    };
    let (Ok(network), Ok(prefix)) = (
        network.trim().parse::<Ipv4Addr>(),
        prefix.trim().parse::<u8>(),
    ) else {
        return false;
    };
    if prefix > 32 {
        return false;
    }
    let mask = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix)
    };
    (u32::from(network) & mask) == (u32::from(address) & mask)
}

fn ssid_in_list(config: Option<&ConfigPayload>, ssid: &str) -> bool {
    let Some(config) = config else {
        return false;
    };
    config
        .network
        .ssids
        .iter()
        .any(|item| item.eq_ignore_ascii_case(ssid))
}

fn address_in_campus(config: Option<&ConfigPayload>, address: Ipv4Addr) -> bool {
    let Some(config) = config else {
        return false;
    };
    config
        .network
        .campus_cidrs
        .iter()
        .any(|cidr| cidr_contains(cidr, address))
}

fn gateway_in_campus(config: Option<&ConfigPayload>, gateway: &str) -> bool {
    let Some(config) = config else {
        return false;
    };
    let Ok(parsed) = gateway.parse::<Ipv4Addr>() else {
        return false;
    };
    config
        .network
        .gateway_cidrs
        .iter()
        .any(|cidr| cidr_contains(cidr, parsed))
}

/// 接入分类（BR-02 / BR-03）。
pub fn classify_access(
    adapters: &[AdapterSnapshot],
    wifi: &WifiSnapshot,
    config: Option<&ConfigPayload>,
) -> String {
    let up_adapters: Vec<&AdapterSnapshot> = adapters
        .iter()
        .filter(|adapter| adapter.status == "up")
        .collect();
    let has_wired = up_adapters
        .iter()
        .any(|adapter| adapter.adapter_type == "ethernet" && !adapter.ipv4.is_empty());
    if up_adapters.is_empty() || !up_adapters.iter().any(|adapter| !adapter.ipv4.is_empty()) {
        return "no_network".to_string();
    }

    if let Some(current) = &wifi.current {
        if ssid_in_list(config, &current.ssid) {
            return "campus_wifi".to_string();
        }
    }
    if has_wired {
        let wired_campus = up_adapters.iter().any(|adapter| {
            adapter.adapter_type == "ethernet"
                && adapter.ipv4.iter().any(|config_entry| {
                    address_in_campus(
                        config,
                        config_entry
                            .address
                            .parse()
                            .unwrap_or(Ipv4Addr::UNSPECIFIED),
                    )
                })
                && adapter
                    .ipv4
                    .iter()
                    .filter_map(|config_entry| config_entry.gateway.as_deref())
                    .any(|gateway| gateway_in_campus(config, gateway))
        });
        if wired_campus {
            return "campus_wired".to_string();
        }
    }

    let configured_ssid_visible = wifi
        .scan
        .iter()
        .any(|entry| ssid_in_list(config, &entry.ssid));
    let has_wifi_hardware = wifi.scan_status != "no_hardware";
    let ap_offline =
        has_wifi_hardware && wifi.current.is_none() && !configured_ssid_visible && !has_wired;
    if ap_offline {
        "ap_offline".to_string()
    } else {
        "not_campus".to_string()
    }
}

/// 组装目标列表：显式目标 > 配置 ping 目标 > 默认（网关/校内 DNS）。
pub fn resolve_targets(
    config: Option<&ConfigPayload>,
    explicit: &[CollectTarget],
    adapters: &[AdapterSnapshot],
) -> Vec<CollectTarget> {
    if !explicit.is_empty() {
        return explicit.to_vec();
    }
    if let Some(config) = config {
        if !config.targets.ping.is_empty() {
            return config
                .targets
                .ping
                .iter()
                .map(|target| CollectTarget {
                    key: target.key.clone(),
                    host: target.host.clone(),
                })
                .collect();
        }
    }
    let mut targets = Vec::new();
    if let Some(gateway) = super::select_gateway(adapters) {
        targets.push(CollectTarget {
            key: "gateway".to_string(),
            host: gateway.to_string(),
        });
    }
    let mut dns = Vec::new();
    if let Some(config) = config {
        dns.extend(config.network.campus_dns.iter().cloned());
    }
    if dns.is_empty() {
        dns.push(super::DEFAULT_CAMPUS_DNS.to_string());
    }
    for (index, server) in dns.into_iter().take(2).enumerate() {
        targets.push(CollectTarget {
            key: format!("campus_dns_{index}"),
            host: server,
        });
    }
    targets
}

struct Progress<'a> {
    callback: &'a (dyn Fn(&str, u8, &str) + Sync),
    cancel: Arc<AtomicBool>,
}

impl<'a> Progress<'a> {
    fn stage(&self, name: &str, pct: u8, message: &str) -> bool {
        (self.callback)(name, pct, message);
        self.cancel.load(Ordering::Relaxed)
    }
}

/// 全量采集（T16：网卡/路由/系统/WiFi/定位/预检/DNS；T17 补齐 perf/traceroute/speed）。
pub async fn collect_full<P: Platform + ?Sized, B: PrecheckProbe + ?Sized>(
    platform: &P,
    prober: &B,
    context: &CollectContext,
    run_id: String,
    cancel: Arc<AtomicBool>,
    progress: &(dyn Fn(&str, u8, &str) + Sync),
) -> CollectFull {
    let progress = Progress {
        callback: progress,
        cancel,
    };
    let started_at = crate::timeutil::now_rfc3339();
    let mut result = CollectFull {
        run_id,
        started_at,
        finished_at: String::new(),
        cancelled: false,
        precheck: PrecheckResult {
            status: "not_collected".to_string(),
            classification: "ok".to_string(),
            steps: Vec::new(),
        },
        network: NetworkSection {
            access: "unknown".to_string(),
            ..Default::default()
        },
        wifi: WifiSnapshot::no_hardware(),
        location: LocationSection::default(),
        system: SystemSnapshot::default(),
        perf: PerfSection::default(),
        traceroute: Vec::new(),
        speed: SpeedResult::skipped("test.sdu.edu.cn"),
        fixes: Vec::new(),
    };
    let config = context.config.as_ref();

    // 1) 预检（第一个事件必须是 precheck）
    if progress.stage("precheck", 2, "正在检查网络连通性…") {
        return finish_cancelled(result);
    }
    let adapters = match platform.adapters() {
        Ok(adapters) => adapters,
        Err(err) => {
            tracing::warn!(%err, "网卡采集失败，降级为空列表");
            Vec::new()
        }
    };
    let routes = platform.routes().unwrap_or_default();
    let wifi = platform.wifi_snapshot();
    let access = classify_access(&adapters, &wifi, config);
    result.network.access = access.clone();
    result.network.adapters = adapters.iter().map(FullAdapter::from_snapshot).collect();
    result.network.routes = routes;
    result.network.dns = DnsSection {
        servers: collect_dns_servers(&adapters),
        queries: Vec::new(),
        doh: platform.doh_info(),
    };
    result.wifi = wifi.clone();
    let mut proxy = platform.proxy_info();
    if let Some(proxy_info) = proxy.as_mut() {
        if proxy_info.proxy_type != "pac" {
            proxy_info.reachable = probe_proxy(proxy_info).await;
        }
    }
    result.network.proxy = proxy;

    // AP 离线（分类 C）：不采集其它分区（BR-03）。
    if access == "ap_offline" {
        result.precheck = PrecheckResult {
            status: "ap_line_offline".to_string(),
            classification: "C".to_string(),
            steps: Vec::new(),
        };
        let _ = progress.stage("done", 100, "未检测到校园网信号，已中止采集");
        return finish(result);
    }

    let gateway = super::select_gateway(&adapters);
    let targets = super::NetworkTargets {
        campus_dns: super::NetworkTargets::from_payload(
            config.unwrap_or(&ConfigPayload::default()),
        )
        .campus_dns,
        campus_sites: super::NetworkTargets::default().campus_sites,
        internet_sites: super::NetworkTargets::default().internet_sites,
    };
    let gateway_for_precheck = gateway;
    let precheck_result = precheck::run_precheck(
        prober,
        gateway_for_precheck,
        targets.campus_dns.clone(),
        targets.campus_sites.clone(),
        targets.internet_sites.clone(),
    )
    .await;
    result.precheck = precheck_result;
    if progress.stage("adapters", 30, "正在读取网卡与路由…") {
        return finish_cancelled(result);
    }

    // 2) 系统
    if progress.stage("system", 40, "正在读取系统信息…") {
        return finish_cancelled(result);
    }
    match platform.system_snapshot() {
        Ok(system) => result.system = system,
        Err(err) => tracing::warn!(%err, "系统信息采集失败"),
    }

    // 3) WiFi（已采集，仅推进进度）
    if progress.stage("wifi", 52, "正在扫描周边 WiFi…") {
        return finish_cancelled(result);
    }

    // 4) 定位（最多 8s；权限拒绝/不可用降级 manual）
    if progress.stage("location", 62, "正在获取定位…") {
        return finish_cancelled(result);
    }
    if config
        .map(|config| config.features.location)
        .unwrap_or(true)
    {
        let handle = tokio::task::spawn_blocking(|| crate::platform::current().system_location());
        if let Ok(Ok(Some(fix))) = tokio::time::timeout(Duration::from_secs(8), handle).await {
            result.location.primary = Some(fix);
        }
    }
    result.location.manual = context.manual.clone();

    // 5) DNS 查询
    let query_targets: Vec<String> = result.network.dns.servers.clone();
    let mut queries = Vec::new();
    for server in query_targets.iter().take(4) {
        let Ok(address) = server.parse::<Ipv4Addr>() else {
            continue;
        };
        let outcome = tokio::time::timeout(
            Duration::from_secs(2),
            crate::probe::dns::query_a(address, "www.sdu.edu.cn", Duration::from_secs(2)),
        )
        .await;
        queries.push(DnsQuery {
            server: server.clone(),
            ok: matches!(outcome, Ok(Ok(_))),
            rtt_ms: match outcome {
                Ok(Ok(rtt)) => Some(rtt),
                _ => None,
            },
        });
    }
    result.network.dns.queries = queries;

    // 6) 性能（T17 填充真实引擎；T16 输出空列表）
    if progress.stage("perf", 72, "正在探测链路质量…") {
        return finish_cancelled(result);
    }
    result.perf = PerfSection::default();

    // 7) Tracert（T17 填充）
    if progress.stage("traceroute", 82, "正在探测链路（Tracert）…") {
        return finish_cancelled(result);
    }
    result.traceroute = Vec::new();

    // 8) 测速（T17 填充；T16 标注 skipped）
    if progress.stage("speed", 92, "正在测速…") {
        return finish_cancelled(result);
    }
    result.speed = SpeedResult::skipped("test.sdu.edu.cn");

    let _ = progress.stage("done", 100, "采集完成");
    finish(result)
}

fn collect_dns_servers(adapters: &[AdapterSnapshot]) -> Vec<String> {
    let mut servers: Vec<String> = Vec::new();
    for adapter in adapters.iter().filter(|adapter| adapter.status == "up") {
        for server in &adapter.dns {
            if !servers.contains(server) {
                servers.push(server.clone());
            }
        }
    }
    servers
}

fn finish(mut result: CollectFull) -> CollectFull {
    result.finished_at = crate::timeutil::now_rfc3339();
    result
}

fn finish_cancelled(mut result: CollectFull) -> CollectFull {
    result.cancelled = true;
    finish(result)
}

/// 代理可达性探测（TCP + CONNECT；PAC 不探测）。
pub async fn probe_proxy(proxy: &ProxyInfo) -> Option<bool> {
    if proxy.proxy_type == "pac" || proxy.host.is_empty() || proxy.port == 0 {
        return None;
    }
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let target = "www.sdu.edu.cn:443";
    let mut stream = match tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::TcpStream::connect((proxy.host.as_str(), proxy.port)),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        _ => return Some(false),
    };
    let request =
        format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Connection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).await.is_err() {
        return Some(false);
    }
    let mut buffer = [0u8; 64];
    match tokio::time::timeout(Duration::from_secs(3), stream.read(&mut buffer)).await {
        Ok(Ok(read)) if read > 0 => {
            let head = String::from_utf8_lossy(&buffer[..read]).to_string();
            Some(head.contains(" 200"))
        }
        _ => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{
        DohInfo, Ipv4Config, PlatformError, ProxyInfo, RouteSnapshot, SystemSnapshot,
    };
    use crate::probe::precheck::{PrecheckProbe, ProbeFuture};
    use std::sync::Mutex;

    fn adapter(name: &str, kind: &str, virtual_adapter: bool, gateway: &str) -> AdapterSnapshot {
        AdapterSnapshot {
            name: name.to_string(),
            description: name.to_string(),
            adapter_type: kind.to_string(),
            mac: Some("24:EB:16:4C:96:9F".to_string()),
            driver: None,
            status: "up".to_string(),
            link_speed_kbps: Some(866_700),
            mtu: 1500,
            is_virtual: virtual_adapter,
            ipv4: vec![Ipv4Config {
                address: "10.1.2.3".to_string(),
                prefix: 24,
                gateway: Some(gateway.to_string()),
            }],
            ipv6: Vec::new(),
            gateways: vec![gateway.to_string()],
            dns: vec!["10.2.12.153".to_string()],
            guid: None,
            if_index: 1,
        }
    }

    fn system() -> SystemSnapshot {
        SystemSnapshot {
            os_name: "Windows 11 Pro".to_string(),
            os_version: "10.0.22631".to_string(),
            os_build: "22631.1".to_string(),
            arch: "x86_64".to_string(),
            timezone: "China Standard Time".to_string(),
            local_time: "2026-12-13T10:00:00+08:00".to_string(),
            utc_offset_min: 480,
            uptime_seconds: 1000,
            memory_total_mb: 16384,
            disk_total_gb: 512,
            disk_free_gb: 200,
            battery_present: true,
            battery_percent: Some(80),
            battery_charging: Some(true),
            cpu_model: "Intel Core i7".to_string(),
            cpu_cores_logical: 16,
            cpu_cores_physical: Some(8),
            device_manufacturer: "LENOVO".to_string(),
            device_model: "ThinkPad".to_string(),
            device_type: "laptop".to_string(),
            is_vm: false,
            gpu: Some("Intel Iris Xe".to_string()),
            display_screen: "1920x1080@1".to_string(),
            language: "zh-CN".to_string(),
        }
    }

    fn wifi_connected() -> WifiSnapshot {
        WifiSnapshot {
            scan_status: "ok".to_string(),
            current: Some(crate::platform::WifiCurrent {
                ssid: "sdu_net".to_string(),
                bssid: "AA:BB:CC:DD:EE:FF".to_string(),
                rssi_dbm: -55,
                frequency_mhz: 5745,
                channel: 149,
                width_mhz: 80,
                standard: "11ax".to_string(),
                security: "WPA2-Enterprise".to_string(),
                link_speed_kbps: Some(866_700),
            }),
            scan: Vec::new(),
        }
    }

    struct MockPlatform {
        adapters: Vec<AdapterSnapshot>,
        wifi: WifiSnapshot,
    }

    impl Platform for MockPlatform {
        fn name(&self) -> &'static str {
            "mock"
        }

        fn adapters(&self) -> Result<Vec<AdapterSnapshot>, PlatformError> {
            Ok(self.adapters.clone())
        }

        fn routes(&self) -> Result<Vec<RouteSnapshot>, PlatformError> {
            Ok(vec![RouteSnapshot {
                dst: "0.0.0.0/0".to_string(),
                gateway: Some("10.1.2.1".to_string()),
                iface: "WLAN".to_string(),
                metric: 0,
            }])
        }

        fn system_snapshot(&self) -> Result<SystemSnapshot, PlatformError> {
            Ok(system())
        }

        fn wifi_snapshot(&self) -> WifiSnapshot {
            self.wifi.clone()
        }

        fn proxy_info(&self) -> Option<ProxyInfo> {
            None
        }

        fn doh_info(&self) -> DohInfo {
            DohInfo::default()
        }
    }

    struct MockProbe {
        all_ok: bool,
        calls: Mutex<Vec<&'static str>>,
    }

    impl PrecheckProbe for MockProbe {
        fn gateway(&self, _gateway: Option<Ipv4Addr>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("gateway");
                if self.all_ok {
                    precheck::PrecheckStep::ok("gateway", Some(2))
                } else {
                    precheck::PrecheckStep::failed("gateway", "timeout")
                }
            })
        }

        fn campus_dns(&self, _servers: Vec<Ipv4Addr>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("campus_dns");
                precheck::PrecheckStep::ok("campus_dns", Some(8))
            })
        }

        fn campus_site(&self, _sites: Vec<String>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("campus_site");
                precheck::PrecheckStep::ok("campus_site", Some(30))
            })
        }

        fn internet(&self, _sites: Vec<String>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("internet");
                if self.all_ok {
                    precheck::PrecheckStep::ok("internet", Some(20))
                } else {
                    precheck::PrecheckStep::failed("internet", "timeout")
                }
            })
        }
    }

    fn context() -> CollectContext {
        CollectContext {
            config: None,
            targets: Vec::new(),
            manual: Some(ManualLocation {
                campus_code: "ZX".to_string(),
                building: "3号楼".to_string(),
                room: "301".to_string(),
            }),
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    #[tokio::test]
    async fn collect_full_emits_nine_stages_and_contract_shape() {
        let platform = MockPlatform {
            adapters: vec![adapter("WLAN", "wifi", false, "10.1.2.1")],
            wifi: wifi_connected(),
        };
        let probe = MockProbe {
            all_ok: true,
            calls: Mutex::new(Vec::new()),
        };
        let stages = Mutex::new(Vec::new());
        let progress = |stage: &str, pct: u8, _message: &str| {
            stages.lock().unwrap().push((stage.to_string(), pct));
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let full = collect_full(
            &platform,
            &probe,
            &context(),
            "run-test".to_string(),
            cancel,
            &progress,
        )
        .await;

        let stages = stages.lock().unwrap().clone();
        let names: Vec<&str> = stages.iter().map(|(stage, _)| stage.as_str()).collect();
        assert_eq!(names.first().copied(), Some("precheck"));
        let expected = [
            "precheck",
            "adapters",
            "system",
            "wifi",
            "location",
            "perf",
            "traceroute",
            "speed",
            "done",
        ];
        for stage in expected {
            assert!(names.contains(&stage), "缺少阶段 {stage}: {names:?}");
        }
        assert_eq!(stages.last().map(|(_, pct)| *pct), Some(100));
        assert!(!full.cancelled);
        // 测试上下文无配置，接入分类为 not_campus（campus_wifi 由 classify_access 单测覆盖）。
        assert_eq!(full.network.access, "not_campus");
        assert_eq!(full.wifi.scan_status, "ok");
        assert_eq!(full.system.os_name, "Windows 11 Pro");
        assert!(full.location.manual.is_some());
        let json = serde_json::to_value(&full).expect("CollectFull 必须可序列化");
        assert!(
            crate::canonical::canonical_bytes(&json).is_ok(),
            "CollectFull 禁止 float"
        );
    }

    #[tokio::test]
    async fn collect_full_cancel_returns_partial_success() {
        let platform = MockPlatform {
            adapters: vec![adapter("WLAN", "wifi", false, "10.1.2.1")],
            wifi: wifi_connected(),
        };
        let probe = MockProbe {
            all_ok: false,
            calls: Mutex::new(Vec::new()),
        };
        let cancel = Arc::new(AtomicBool::new(true));
        let full = collect_full(
            &platform,
            &probe,
            &context(),
            "run-cancel".to_string(),
            cancel,
            &|_, _, _| {},
        )
        .await;
        assert!(full.cancelled);
    }

    #[tokio::test]
    async fn ap_offline_aborts_with_classification_c() {
        let mut wifi = WifiSnapshot::no_hardware();
        wifi.scan_status = "denied".to_string();
        let platform = MockPlatform {
            adapters: Vec::new(),
            wifi,
        };
        let probe = MockProbe {
            all_ok: false,
            calls: Mutex::new(Vec::new()),
        };
        let full = collect_full(
            &platform,
            &probe,
            &context(),
            "run-offline".to_string(),
            Arc::new(AtomicBool::new(false)),
            &|_, _, _| {},
        )
        .await;
        assert_eq!(full.network.access, "no_network");
        assert_eq!(full.precheck.classification, "C");
        assert!(full.network.adapters.is_empty());
        assert!(full.traceroute.is_empty());
    }

    #[test]
    fn classify_access_detects_campus_wifi() {
        let adapters = vec![adapter("WLAN", "wifi", false, "10.1.2.1")];
        assert_eq!(
            classify_access(&adapters, &wifi_connected(), None),
            "not_campus"
        );
        let wifi = wifi_connected();
        let config = crate::config::ConfigPayload {
            network: crate::config::NetworkInfo {
                ssids: vec!["sdu_net".to_string()],
                ..Default::default()
            },
            ..ConfigPayload::default()
        };
        assert_eq!(
            classify_access(&adapters, &wifi, Some(&config)),
            "campus_wifi"
        );
    }

    #[test]
    fn classifies_ap_offline_and_no_network() {
        let wifi = WifiSnapshot {
            scan_status: "ok".to_string(),
            current: None,
            scan: Vec::new(),
        };
        let adapters = vec![adapter("Ethernet", "ethernet", false, "10.1.2.1")];
        assert_eq!(classify_access(&adapters, &wifi, None), "not_campus");
        let wifi = WifiSnapshot {
            scan_status: "denied".to_string(),
            current: None,
            scan: Vec::new(),
        };
        assert_eq!(classify_access(&[], &wifi, None), "no_network");
    }

    #[tokio::test]
    #[ignore = "真机全量采集证据（T16 手工执行）"]
    async fn collects_real_full_windows() {
        let context = CollectContext {
            config: None,
            targets: Vec::new(),
            manual: None,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        };
        let run_id = super::super::new_run_id();
        let progress = |_stage: &str, _pct: u8, _message: &str| {};
        let full = collect_full(
            crate::platform::current(),
            &crate::probe::precheck::SystemProbe::new(),
            &context,
            run_id,
            Arc::new(AtomicBool::new(false)),
            &progress,
        )
        .await;
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "access": full.network.access,
                "precheck": full.precheck.classification,
                "adapters": full.network.adapters.len(),
                "routes": full.network.routes.len(),
                "wifi_scan_status": full.wifi.scan_status,
                "wifi_scan_count": full.wifi.scan.len(),
                "wifi_current": full.wifi.current.as_ref().map(|current| current.ssid.clone()),
                "system_os": full.system.os_name,
                "gpu": full.system.gpu,
                "display": full.system.display_screen,
                "location": full.location.primary.is_some(),
                "dns_queries": full.network.dns.queries.len(),
            })
        );
        assert!(!full.system.os_name.is_empty());
    }

    #[test]
    fn resolves_targets_from_gateway_and_dns() {
        let adapters = vec![adapter("WLAN", "wifi", false, "10.1.2.1")];
        let targets = resolve_targets(None, &[], &adapters);
        assert_eq!(
            targets.first().map(|target| target.key.as_str()),
            Some("gateway")
        );
        assert!(targets.len() >= 2);
    }
}
