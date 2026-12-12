//! 平台抽象层：唯一按 target_os 分派平台实现的边界。
//!
//! Step 1 仅实现 Windows / Android 采集能力；macOS 按 D35 返回
//! Unsupported { reason: "deferred_to_step2" }，其它宿主返回保守占位。

use std::net::Ipv4Addr;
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

/// 单个 IPv4 地址配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ipv4Config {
    /// IPv4 地址。
    pub address: String,
    /// 前缀长度。
    pub prefix: u8,
    /// 网关（若该网卡存在 IPv4 默认网关）。
    pub gateway: Option<String>,
}

/// 网卡快照（只读采集）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterSnapshot {
    /// 友好名称（如 WLAN）。
    pub name: String,
    /// 描述（驱动/硬件描述）。
    pub description: String,
    /// 类型：wifi / ethernet / virtual / vpn / other。
    pub adapter_type: String,
    /// MAC 地址（大写冒号分隔）。
    pub mac: Option<String>,
    /// 状态：up / down。
    pub status: String,
    /// 链路速率（Mbps）。
    pub link_speed_mbps: Option<u64>,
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
}

/// 系统信息快照（只读；整数/字符串，禁止 float）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// 设备厂商。
    pub device_manufacturer: String,
    /// 设备型号。
    pub device_model: String,
    /// 是否虚拟机。
    pub is_vm: bool,
}

/// 平台能力抽象；后续任务在各平台模块中补充具体方法。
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

    /// 采集系统信息快照（只读）。
    fn system_snapshot(&self) -> Result<SystemSnapshot, PlatformError> {
        Err(PlatformError::Unsupported("system_snapshot"))
    }

    /// IPv4 ICMP 探测（返回 RTT 毫秒；平台不支持时返回 None，由上层回退 TCP）。
    fn ping_v4(&self, _target: Ipv4Addr, _timeout: Duration) -> Option<u64> {
        None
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
        // 仅在 macOS 构建上校验 D35 占位；其它宿主不执行。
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
}
