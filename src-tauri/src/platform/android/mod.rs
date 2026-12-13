//! Android 平台适配（T21；architecture §3.2/§3.5）。
//!
//! 采集数据来自 Kotlin 移动插件（WifiManager / LocationManager / TelephonyManager /
//! ConnectivityManager，经 `run_mobile_plugin` 同步调用），网络探测来自 libc 套接字
//! （ICMP datagram / UDP + IP_RECVERR）。**不调用任何系统命令**（su/pm/netsh/ping/
//! traceroute 等一律不用），无提权：修复项只检测 + 引导（Intent API 跳转设置页）。

mod bridge;
mod ping;

use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use super::{
    AdapterSnapshot, DohInfo, LocationFix, Platform, PlatformError, PlatformStatus, ProxyInfo,
    RouteSnapshot, SystemSnapshot, WifiSnapshot,
};

/// Android 平台实现。
pub(crate) struct AndroidPlatform;

impl Platform for AndroidPlatform {
    fn name(&self) -> &'static str {
        "android"
    }

    fn status(&self) -> PlatformStatus {
        PlatformStatus::Supported
    }

    fn adapters(&self) -> Result<Vec<AdapterSnapshot>, PlatformError> {
        bridge::connectivity()
            .map(|payload| payload.adapters)
            .map_err(|err| PlatformError::failed(format!("Android 网卡采集失败: {err}")))
    }

    fn routes(&self) -> Result<Vec<RouteSnapshot>, PlatformError> {
        bridge::connectivity()
            .map(|payload| payload.routes)
            .map_err(|err| PlatformError::failed(format!("Android 路由采集失败: {err}")))
    }

    fn system_snapshot(&self) -> Result<SystemSnapshot, PlatformError> {
        match bridge::system() {
            Ok(snapshot) => Ok(snapshot),
            Err(err) => {
                // 桥不可用时仍给出可审计的保守占位，避免整个采集失败。
                tracing::warn!(%err, "Android 系统信息采集失败，使用保守占位");
                Ok(fallback_system())
            }
        }
    }

    fn wifi_snapshot(&self) -> WifiSnapshot {
        match bridge::wifi() {
            Ok(snapshot) => snapshot,
            Err(err) => {
                tracing::warn!(%err, "Android WiFi 采集失败，按 denied 降级");
                WifiSnapshot::denied()
            }
        }
    }

    fn proxy_info(&self) -> Option<ProxyInfo> {
        match bridge::connectivity() {
            Ok(payload) => payload.proxy,
            Err(err) => {
                tracing::warn!(%err, "Android 代理采集失败，按未启用处理");
                None
            }
        }
    }

    fn doh_info(&self) -> DohInfo {
        match bridge::connectivity() {
            Ok(payload) => payload.private_dns.unwrap_or_default(),
            Err(err) => {
                tracing::warn!(%err, "Android Private DNS 采集失败，按未检测处理");
                DohInfo::default()
            }
        }
    }

    fn system_location(&self) -> Option<LocationFix> {
        match bridge::location() {
            Ok(payload) if payload.available => payload.fix,
            Ok(payload) => {
                tracing::info!(
                    reason = payload.reason.as_deref().unwrap_or("unknown"),
                    "Android 定位不可用（报告降级 manual/无定位）"
                );
                None
            }
            Err(err) => {
                tracing::warn!(%err, "Android 定位调用失败");
                None
            }
        }
    }

    fn cell_info(&self) -> Vec<serde_json::Value> {
        match bridge::cell_info() {
            Ok(payload) => payload.cells,
            Err(err) => {
                tracing::warn!(%err, "Android CellInfo 采集失败，按空列表处理");
                Vec::new()
            }
        }
    }

    fn icmp_method(&self) -> &'static str {
        ping::method()
    }

    fn ping_v4(&self, target: Ipv4Addr, timeout: Duration) -> Option<u64> {
        ping::ping_v4(target, timeout)
    }

    fn ping_v4_ttl(&self, target: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(Ipv4Addr, u64)> {
        ping::ping_v4_ttl(target, ttl, timeout)
    }

    /// Android 无提权 Icmp6Socket 能力（v6 逐跳探测未实现：AVD/多数场景无全局 IPv6，
    /// 报告侧 v6 tracert 仅在存在全局 IPv6 地址时才执行，见 collect/full.rs）。
    fn ping_v6_ttl(
        &self,
        _target: Ipv6Addr,
        _hop_limit: u8,
        _timeout: Duration,
    ) -> Option<(Ipv6Addr, u64)> {
        None
    }

    /// Android 协议注册由 AndroidManifest intent-filter 完成（构建期注入），
    /// 无需运行时写注册表；返回 Ok(false) 表示「无需本进程写入」。
    fn register_url_protocol(&self, _scheme: &str, _command: &str) -> Result<bool, PlatformError> {
        Ok(false)
    }
}

fn fallback_system() -> SystemSnapshot {
    SystemSnapshot {
        os_name: "Android".to_string(),
        arch: std::env::consts::ARCH.to_string(),
        local_time: crate::timeutil::now_rfc3339(),
        device_type: "phone".to_string(),
        ..SystemSnapshot::default()
    }
}

/// 修复项「去设置中修改」引导：Intent API 打开对应系统设置页（不修改系统设置）。
pub(crate) fn open_settings_for_fix(target: &str) -> Result<(), String> {
    bridge::open_settings(target)
}
