//! Windows 平台适配（T13 最小采集 + T16 全量采集 + T17 探测/修复能力）。

mod location;
mod net;
mod privileged;
mod protocol;
mod system;
mod util;
mod wifi;

use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use super::{
    AdapterSnapshot, DohInfo, LocationFix, Platform, PlatformError, ProxyInfo, RouteSnapshot,
    SystemSnapshot, WifiSnapshot,
};

/// Windows 平台实现。
pub(crate) struct WindowsPlatform;

impl Platform for WindowsPlatform {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn adapters(&self) -> Result<Vec<AdapterSnapshot>, PlatformError> {
        net::collect_adapters()
    }

    fn routes(&self) -> Result<Vec<RouteSnapshot>, PlatformError> {
        net::collect_routes()
    }

    fn system_snapshot(&self) -> Result<SystemSnapshot, PlatformError> {
        system::collect_system()
    }

    fn wifi_snapshot(&self) -> WifiSnapshot {
        wifi::wifi_snapshot()
    }

    fn proxy_info(&self) -> Option<ProxyInfo> {
        system::proxy_info()
    }

    fn doh_info(&self) -> DohInfo {
        system::doh_info()
    }

    fn system_location(&self) -> Option<LocationFix> {
        location::system_location()
    }

    fn ping_v4(&self, target: Ipv4Addr, timeout: Duration) -> Option<u64> {
        net::icmp_ping(target, timeout)
    }

    fn ping_v4_ttl(&self, target: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(Ipv4Addr, u64)> {
        net::icmp_ping_ttl(target, ttl, timeout)
    }

    fn ping_v6_ttl(
        &self,
        target: Ipv6Addr,
        hop_limit: u8,
        timeout: Duration,
    ) -> Option<(Ipv6Addr, u64)> {
        net::icmp6_ping_ttl(target, hop_limit, timeout)
    }

    fn set_system_time(&self, epoch_secs: i64) -> Result<(), PlatformError> {
        privileged::set_system_time(epoch_secs)
    }

    fn set_dns_servers(&self, adapter_guid: &str, servers: &[String]) -> Result<(), PlatformError> {
        privileged::set_dns_servers(adapter_guid, servers)
    }

    fn set_wininet_proxy(
        &self,
        enabled: bool,
        server: Option<&str>,
        pac: Option<&str>,
    ) -> Result<(), PlatformError> {
        privileged::set_wininet_proxy(enabled, server, pac)
    }

    fn register_url_protocol(&self, scheme: &str, command: &str) -> Result<bool, PlatformError> {
        protocol::register_url_protocol(scheme, command)
    }
}
