//! 平台抽象层：唯一按 target_os 分派平台实现的边界。
//!
//! Step 1 实现 Windows / Android 采集能力；macOS 按 D35 返回
//! Unsupported { reason: "deferred_to_step2" }，其它宿主返回保守占位。
//! 所有数值为整数（kbps / e6 坐标 / 分米精度），禁止 float（D38）。

use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 平台支持状态（与 ipc-contract §2.1 的 platform_status 一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlatformStatus {
    /// 平台实现可用。
    Supported,
    /// 平台在 Step 1 不实现，给出可审计的原因。
    Unsupported { reason: &'static str },
}

/// 平台 API 调用错误。
#[derive(Debug, Error)]
pub enum PlatformError {
    /// 当前平台/构建不提供该能力。
    #[error("平台能力不可用: {0}")]
    Unsupported(&'static str),
    /// 平台 API 调用失败。
    #[error("平台调用失败: {0}")]
    Failed(String),
}

impl PlatformError {
    /// 构造平台调用失败错误。
    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed(message.into())
    }
}

/// 链路速率合理性过滤（A05）。
///
/// Windows `TransmitLinkSpeed` 在网卡 down/未知时可能是 0 或 `u64::MAX`；
/// 后者换算成 kbps 会得到 `18446744073709551`（异常巨大值）。统一把 0 与
/// 超过 1 Tbps 的值视为未知（None），避免写入报告/UI。
pub fn sanitize_link_speed_kbps(value: Option<u64>) -> Option<u64> {
    // 1 Tbps = 10^12 kbps；超过即视为异常值。
    const MAX_REASONABLE_KBPS: u64 = 1_000_000_000_000;
    value.filter(|kbps| *kbps > 0 && *kbps <= MAX_REASONABLE_KBPS)
}

/// 单个 IPv4 地址配置。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ipv4Config {
    /// IPv4 地址。
    pub address: String,
    /// 前缀长度。
    pub prefix: u8,
    /// 网关（若该网卡存在 IPv4 默认网关）。
    pub gateway: Option<String>,
}

/// 驱动信息（注册表读取，不调用系统命令）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverInfo {
    /// 驱动名称。
    pub name: String,
    /// 驱动版本。
    pub version: String,
    /// 驱动日期。
    pub date: String,
}

/// 网卡快照（只读采集）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterSnapshot {
    /// 友好名称（如 WLAN）。
    pub name: String,
    /// 描述（驱动/硬件描述）。
    pub description: String,
    /// 类型：wifi / ethernet / virtual / vpn / other。
    pub adapter_type: String,
    /// MAC 地址（大写冒号分隔）。
    pub mac: Option<String>,
    /// 驱动信息。
    pub driver: Option<DriverInfo>,
    /// 状态：up / down。
    pub status: String,
    /// 链路速率（kbps，整数）。
    pub link_speed_kbps: Option<u64>,
    /// MTU。
    pub mtu: u32,
    /// 是否为虚拟/VPN 网卡。
    pub is_virtual: bool,
    /// IPv4 地址列表。
    pub ipv4: Vec<Ipv4Config>,
    /// IPv6 地址列表。
    pub ipv6: Vec<String>,
    /// 网关列表（v4/v6 混合字符串）。
    pub gateways: Vec<String>,
    /// DNS 服务器列表。
    pub dns: Vec<String>,
    /// 接口 GUID（设置 DNS 用）。
    pub guid: Option<String>,
    /// 接口索引（路由表映射用）。
    pub if_index: u32,
}

/// 路由表项。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteSnapshot {
    /// 目标（CIDR，如 0.0.0.0/0）。
    pub dst: String,
    /// 网关。
    pub gateway: Option<String>,
    /// 出接口名称。
    pub iface: String,
    /// 度量值。
    pub metric: u32,
}

/// 系统信息快照（只读；整数/字符串，禁止 float）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemSnapshot {
    /// OS 名称。
    pub os_name: String,
    /// OS 版本（如 10.0.22631）。
    pub os_version: String,
    /// OS Build（含 UBR）。
    pub os_build: String,
    /// CPU 架构（x86_64）。
    pub arch: String,
    /// 时区名（标准名称）。
    pub timezone: String,
    /// 本地时间（RFC3339）。
    pub local_time: String,
    /// UTC 偏移（分钟）。
    pub utc_offset_min: i32,
    /// 开机时长（秒）。
    pub uptime_seconds: u64,
    /// 物理内存总量（MB）。
    pub memory_total_mb: u64,
    /// 系统盘总量（GB）。
    pub disk_total_gb: u64,
    /// 系统盘可用（GB）。
    pub disk_free_gb: u64,
    /// 是否存在电池。
    pub battery_present: bool,
    /// 电池电量百分比（0-100）。
    pub battery_percent: Option<u8>,
    /// 是否正在充电。
    pub battery_charging: Option<bool>,
    /// CPU 型号。
    pub cpu_model: String,
    /// 逻辑 CPU 核数。
    pub cpu_cores_logical: u32,
    /// 物理 CPU 核数（尽力而为）。
    pub cpu_cores_physical: Option<u32>,
    /// 设备厂商。
    pub device_manufacturer: String,
    /// 设备型号。
    pub device_model: String,
    /// 设备类型：laptop / desktop / phone。
    pub device_type: String,
    /// 是否虚拟机。
    pub is_vm: bool,
    /// GPU 描述。
    pub gpu: Option<String>,
    /// 屏幕（如 1920x1080@1）。
    pub display_screen: String,
    /// 系统语言（如 zh-CN）。
    pub language: String,
}

/// WiFi BSS 条目。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiBss {
    /// SSID（隐藏网络为空）。
    pub ssid: String,
    /// BSSID（大写冒号分隔）。
    pub bssid: String,
    /// RSSI（dBm）。
    pub rssi_dbm: i32,
    /// 中心频率（MHz）。
    pub frequency_mhz: u32,
    /// 频段：2.4G / 5G / 6G。
    pub band: String,
    /// 信道。
    pub channel: u32,
    /// 带宽（MHz）。
    pub width_mhz: u32,
    /// WiFi 标准（11a/11b/11g/11n/11ac/11ax/11be）。
    pub standard: String,
    /// 安全描述。
    pub security: String,
    /// 是否隐藏网络。
    pub hidden: bool,
    /// 协商速率（kbps）。
    pub link_speed_kbps: Option<u64>,
}

/// 当前连接 AP。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiCurrent {
    /// SSID。
    pub ssid: String,
    /// BSSID。
    pub bssid: String,
    /// RSSI（dBm）。
    pub rssi_dbm: i32,
    /// 频率（MHz）。
    pub frequency_mhz: u32,
    /// 信道。
    pub channel: u32,
    /// 带宽（MHz）。
    pub width_mhz: u32,
    /// 标准。
    pub standard: String,
    /// 安全描述。
    pub security: String,
    /// 协商速率（kbps）。
    pub link_speed_kbps: Option<u64>,
}

/// WiFi 快照。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiSnapshot {
    /// 扫描状态：ok / denied / no_hardware。
    pub scan_status: String,
    /// 当前 AP。
    pub current: Option<WifiCurrent>,
    /// 扫描列表。
    pub scan: Vec<WifiBss>,
}

impl WifiSnapshot {
    /// 无无线网卡。
    pub fn no_hardware() -> Self {
        Self {
            scan_status: "no_hardware".to_string(),
            current: None,
            scan: Vec::new(),
        }
    }

    /// 权限被拒/不可用。
    pub fn denied() -> Self {
        Self {
            scan_status: "denied".to_string(),
            current: None,
            scan: Vec::new(),
        }
    }
}

/// 代理信息。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyInfo {
    /// 是否启用。
    pub enabled: bool,
    /// 类型：http / socks / pac。
    #[serde(rename = "type")]
    pub proxy_type: String,
    /// 主机。
    pub host: String,
    /// 端口。
    pub port: u16,
    /// PAC 地址。
    pub pac: String,
    /// 来源：wininet / winhttp / env。
    pub sources: Vec<String>,
    /// 是否可达（TCP+CONNECT 探测结果）。
    pub reachable: Option<bool>,
}

/// DNS 查询结果（报告/采集用）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsQueryResult {
    /// DNS 服务器。
    pub server: String,
    /// 是否成功。
    pub ok: bool,
    /// RTT 毫秒。
    pub rtt_ms: Option<u64>,
}

/// DoH/DoT 检测提示。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DohInfo {
    /// 是否检测到加密 DNS。
    pub detected: bool,
    /// 证据（注册表项/策略名，不含 PII）。
    pub evidence: Vec<String>,
}

/// 定位结果（坐标 e6，精度分米）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationFix {
    /// 来源：system / cell / wifi / ip / manual。
    pub source: String,
    /// 纬度 × 1e6。
    pub lat_e6: i64,
    /// 经度 × 1e6。
    pub lng_e6: i64,
    /// 精度（分米）。
    pub accuracy_dm: Option<u64>,
    /// 时间戳（RFC3339）。
    pub timestamp: String,
}

/// 平台能力抽象。
pub trait Platform: Send + Sync {
    /// 平台标识（与 std::env::consts::OS 风格一致）。
    fn name(&self) -> &'static str;

    /// 当前构建下该平台的支持状态。
    fn status(&self) -> PlatformStatus {
        PlatformStatus::Supported
    }

    /// 枚举网卡（只读）。
    fn adapters(&self) -> Result<Vec<AdapterSnapshot>, PlatformError> {
        Err(PlatformError::Unsupported("adapters"))
    }

    /// 路由表。
    fn routes(&self) -> Result<Vec<RouteSnapshot>, PlatformError> {
        Err(PlatformError::Unsupported("routes"))
    }

    /// 系统信息快照（只读）。
    fn system_snapshot(&self) -> Result<SystemSnapshot, PlatformError> {
        Err(PlatformError::Unsupported("system_snapshot"))
    }

    /// WiFi 扫描与当前 AP。
    fn wifi_snapshot(&self) -> WifiSnapshot {
        WifiSnapshot::no_hardware()
    }

    /// 代理配置（未启用返回 None）。
    fn proxy_info(&self) -> Option<ProxyInfo> {
        None
    }

    /// DoH/DoT 检测提示。
    fn doh_info(&self) -> DohInfo {
        DohInfo::default()
    }

    /// 系统定位（1 次，最多 8s；失败/权限拒绝返回 None）。
    fn system_location(&self) -> Option<LocationFix> {
        None
    }

    /// ICMP/Tracert 探测方式：icmp / udp / unavailable（Android 降级标注用）。
    ///
    /// Windows/macOS 固定 icmp；Android 按内核 ping_group_range 与套接字自测结果
    /// 选择 ICMP datagram 或 UDP + IP_RECVERR，均不可用时为 unavailable。
    fn icmp_method(&self) -> &'static str {
        "icmp"
    }

    /// CellInfo 原始数据（Android 实现：TelephonyManager.getAllCellInfo；其它平台为空）。
    fn cell_info(&self) -> Vec<serde_json::Value> {
        Vec::new()
    }

    /// IPv4 ICMP 探测（返回 RTT 毫秒；平台不支持时返回 None，由上层回退 TCP）。
    fn ping_v4(&self, _target: Ipv4Addr, _timeout: Duration) -> Option<u64> {
        None
    }

    /// 带 TTL 的 IPv4 ICMP 探测（Tracert 用）：返回响应地址与 RTT 毫秒。
    fn ping_v4_ttl(
        &self,
        _target: Ipv4Addr,
        _ttl: u8,
        _timeout: Duration,
    ) -> Option<(Ipv4Addr, u64)> {
        None
    }

    /// 带 HopLimit 的 IPv6 ICMP 探测（Tracert 用）：返回响应地址与 RTT 毫秒。
    ///
    /// Windows 使用 Icmp6SendEcho2 + IP_OPTION_INFORMATION.Ttl（HopLimit）。
    fn ping_v6_ttl(
        &self,
        _target: Ipv6Addr,
        _hop_limit: u8,
        _timeout: Duration,
    ) -> Option<(Ipv6Addr, u64)> {
        None
    }

    /// 设置系统时间（提权助手进程内调用；epoch 秒）。
    fn set_system_time(&self, _epoch_secs: i64) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("set_system_time"))
    }

    /// 设置接口 DNS（提权助手进程内调用）。
    fn set_dns_servers(
        &self,
        _adapter_guid: &str,
        _servers: &[String],
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("set_dns_servers"))
    }

    /// 注册自定义 URL 协议（T19；Windows 写 HKCU，免管理员）。
    ///
    /// 返回 Ok(true) 表示本次写入，Ok(false) 表示已存在且命令一致（幂等跳过）。
    fn register_url_protocol(&self, _scheme: &str, _command: &str) -> Result<bool, PlatformError> {
        Err(PlatformError::Unsupported("register_url_protocol"))
    }

    /// 设置 WinINET 代理（用户级，免提权）。
    fn set_wininet_proxy(
        &self,
        _enabled: bool,
        _server: Option<&str>,
        _pac: Option<&str>,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("set_wininet_proxy"))
    }
}

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "windows", target_os = "android", target_os = "macos")))]
mod unsupported;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
static CURRENT: windows::WindowsPlatform = windows::WindowsPlatform;
#[cfg(target_os = "android")]
static CURRENT: android::AndroidPlatform = android::AndroidPlatform;
#[cfg(target_os = "macos")]
static CURRENT: macos::MacOsPlatform = macos::MacOsPlatform;
#[cfg(not(any(target_os = "windows", target_os = "android", target_os = "macos")))]
static CURRENT: unsupported::UnsupportedPlatform = unsupported::UnsupportedPlatform;

/// 返回当前平台的静态实现。
pub fn current() -> &'static dyn Platform {
    &CURRENT
}

/// Android 修复项引导：Intent API 打开系统设置页（不修改系统设置）。
#[cfg(target_os = "android")]
pub(crate) use android::open_settings_for_fix;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_platform_has_known_name() {
        let known = ["windows", "android", "macos", "unsupported"];
        assert!(known.contains(&current().name()));
    }

    #[test]
    fn macos_is_deferred_to_step2() {
        #[cfg(target_os = "macos")]
        assert_eq!(
            current().status(),
            PlatformStatus::Unsupported {
                reason: "deferred_to_step2"
            }
        );
    }

    #[test]
    fn platform_status_matches_ipc_contract_shape() {
        let supported = serde_json::to_value(PlatformStatus::Supported).expect("必须可序列化");
        assert_eq!(supported, serde_json::json!({"kind": "supported"}));
        let unsupported = serde_json::to_value(PlatformStatus::Unsupported {
            reason: "deferred_to_step2",
        })
        .expect("必须可序列化");
        assert_eq!(
            unsupported,
            serde_json::json!({"kind": "unsupported", "reason": "deferred_to_step2"})
        );
    }

    #[test]
    fn wifi_snapshot_degradation_states() {
        assert_eq!(WifiSnapshot::no_hardware().scan_status, "no_hardware");
        assert_eq!(WifiSnapshot::denied().scan_status, "denied");
    }

    #[test]
    fn sanitizes_abnormal_link_speed() {
        // 正常速率保留。
        assert_eq!(sanitize_link_speed_kbps(Some(866_700)), Some(866_700));
        assert_eq!(
            sanitize_link_speed_kbps(Some(1_000_000_000_000)),
            Some(1_000_000_000_000)
        );
        // 0 / u64::MAX 派生值 / 超 1 Tbps 视为未知。
        assert_eq!(sanitize_link_speed_kbps(Some(0)), None);
        assert_eq!(sanitize_link_speed_kbps(None), None);
        assert_eq!(
            sanitize_link_speed_kbps(Some(18_446_744_073_709_551)),
            None,
            "u64::MAX/1000 的异常巨大值必须过滤"
        );
        assert_eq!(sanitize_link_speed_kbps(Some(u64::MAX)), None);
        assert_eq!(sanitize_link_speed_kbps(Some(1_000_000_000_001)), None);
    }
}
