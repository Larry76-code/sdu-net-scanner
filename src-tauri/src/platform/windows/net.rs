//! Windows 网卡 / 路由 / ICMP 采集（GetAdaptersAddresses、GetIpForwardTable2、IcmpSendEcho2）。

use std::ffi::c_void;
use std::mem::size_of;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, HANDLE, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2, Icmp6CreateFile, Icmp6SendEcho2,
    IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, IcmpSendEcho2, GAA_FLAG_INCLUDE_GATEWAYS,
    GAA_FLAG_INCLUDE_PREFIX, GET_ADAPTERS_ADDRESSES_FLAGS, ICMPV6_ECHO_REPLY_LH, ICMP_ECHO_REPLY,
    IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IF_TYPE_PPP, IF_TYPE_SOFTWARE_LOOPBACK,
    IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_DNS_SERVER_ADDRESS_XP,
    IP_ADAPTER_GATEWAY_ADDRESS_LH, IP_ADAPTER_UNICAST_ADDRESS_LH, IP_OPTION_INFORMATION,
    MIB_IPFORWARD_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, IN6_ADDR, IN6_ADDR_0, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS,
};

use super::super::{
    sanitize_link_speed_kbps, AdapterSnapshot, DriverInfo, Ipv4Config, PlatformError, RouteSnapshot,
};
use super::util::{failed, pstr_to_string, pwstr_to_string, reg_enum_subkeys, reg_string_hklm};

/// NDIS TransmitLinkSpeed（bit/s）-> 合理 kbps；0 / u64::MAX 等未知值返回 None（A05）。
fn link_speed_kbps_from_bps(bits_per_second: u64) -> Option<u64> {
    sanitize_link_speed_kbps(Some(bits_per_second / 1_000))
}

fn format_mac(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    Some(
        bytes
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":"),
    )
}

fn classify_adapter(if_type: u32, description: &str) -> (String, bool) {
    let lowered = description.to_lowercase();
    let virtual_keywords = [
        "virtual",
        "vmware",
        "hyper-v",
        "virtualbox",
        "vethernet",
        "tap-",
        " tap",
        "tun",
        "vpn",
        "wsl",
        "npcap",
        "wireguard",
        "zerotier",
        "tailscale",
        "docker",
    ];
    let virtual_by_name = virtual_keywords
        .iter()
        .any(|keyword| lowered.contains(keyword));
    let is_wifi = if_type == IF_TYPE_IEEE80211;
    let is_vpn = if_type == IF_TYPE_PPP
        || if_type == IF_TYPE_TUNNEL
        || lowered.contains("vpn")
        || lowered.contains("wireguard")
        || lowered.contains("zerotier")
        || lowered.contains("tailscale");
    let is_ethernet =
        matches!(if_type, 6 | 7 | 26 | 62 | 69 | 117 | 125) || if_type == IF_TYPE_ETHERNET_CSMACD;
    if is_wifi {
        ("wifi".to_string(), false)
    } else if is_vpn {
        ("vpn".to_string(), true)
    } else if is_ethernet && !virtual_by_name {
        ("ethernet".to_string(), false)
    } else if virtual_by_name {
        ("virtual".to_string(), true)
    } else {
        ("other".to_string(), false)
    }
}

fn driver_for(description: &str) -> Option<DriverInfo> {
    const CLASS_KEY: &str =
        "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e972-e325-11ce-bfc1-08002be10318}";
    for subkey in reg_enum_subkeys("HKLM", CLASS_KEY) {
        let base = format!("{CLASS_KEY}\\{subkey}");
        let driver_desc = reg_string_hklm(&base, "DriverDesc");
        if driver_desc.as_deref() != Some(description) {
            continue;
        }
        let name = reg_string_hklm(&base, "ProviderName").unwrap_or_default();
        let version = reg_string_hklm(&base, "DriverVersion").unwrap_or_default();
        let date = reg_string_hklm(&base, "DriverDate").unwrap_or_default();
        return Some(DriverInfo {
            name: if name.is_empty() {
                description.to_string()
            } else {
                name
            },
            version,
            date,
        });
    }
    None
}

unsafe fn sockaddr_to_string(address: &SOCKET_ADDRESS) -> Option<String> {
    if address.lpSockaddr.is_null() || address.iSockaddrLength <= 0 {
        return None;
    }
    unsafe {
        let sockaddr = &*address.lpSockaddr;
        if sockaddr.sa_family == AF_INET {
            let sockaddr_in = &*(address.lpSockaddr as *const SOCKADDR_IN);
            let raw = sockaddr_in.sin_addr.S_un.S_addr;
            Some(Ipv4Addr::from(u32::from_be(raw)).to_string())
        } else if sockaddr.sa_family == AF_INET6 {
            let sockaddr_in6 = &*(address.lpSockaddr as *const SOCKADDR_IN6);
            Some(Ipv6Addr::from(sockaddr_in6.sin6_addr.u.Byte).to_string())
        } else {
            None
        }
    }
}

/// 采集网卡全量信息。
pub fn collect_adapters() -> Result<Vec<AdapterSnapshot>, PlatformError> {
    let flags =
        GET_ADAPTERS_ADDRESSES_FLAGS(GAA_FLAG_INCLUDE_GATEWAYS.0 | GAA_FLAG_INCLUDE_PREFIX.0);
    let mut buffer: Vec<u8> = Vec::new();
    let mut size: u32 = 16 * 1024;
    unsafe {
        loop {
            buffer.resize(size as usize, 0);
            let result = GetAdaptersAddresses(
                u32::from(AF_UNSPEC.0),
                flags,
                None,
                Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );
            if result == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            if result != NO_ERROR.0 {
                return Err(failed(format!(
                    "GetAdaptersAddresses 失败（错误码 {result}）"
                )));
            }
            break;
        }

        let mut adapters = Vec::new();
        let mut current = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !current.is_null() {
            let adapter = &*current;
            current = adapter.Next;
            if adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }

            let name = pwstr_to_string(adapter.FriendlyName);
            let description = pwstr_to_string(adapter.Description);
            let (adapter_type, virtual_by_name) = classify_adapter(adapter.IfType, &description);
            let is_virtual = virtual_by_name || adapter_type == "vpn";
            let if_index = adapter.Anonymous1.Anonymous.IfIndex;
            let guid = {
                let text = pstr_to_string(adapter.AdapterName);
                if text.is_empty() {
                    None
                } else {
                    Some(text)
                }
            };

            let mut ipv6 = Vec::new();
            let mut unicast = adapter.FirstUnicastAddress;
            while !unicast.is_null() {
                let entry: &IP_ADAPTER_UNICAST_ADDRESS_LH = &*unicast;
                unicast = entry.Next;
                if let Some(address) = sockaddr_to_string(&entry.Address) {
                    if address.contains(':') {
                        ipv6.push(address);
                    }
                }
            }

            let mut gateways = Vec::new();
            let mut gateway = adapter.FirstGatewayAddress;
            while !gateway.is_null() {
                let entry: &IP_ADAPTER_GATEWAY_ADDRESS_LH = &*gateway;
                gateway = entry.Next;
                if let Some(address) = sockaddr_to_string(&entry.Address) {
                    gateways.push(address);
                }
            }
            let ipv4_gateway = gateways
                .iter()
                .find(|address| !address.contains(':'))
                .cloned();

            let mut ipv4 = Vec::new();
            let mut unicast = adapter.FirstUnicastAddress;
            while !unicast.is_null() {
                let entry: &IP_ADAPTER_UNICAST_ADDRESS_LH = &*unicast;
                unicast = entry.Next;
                let Some(address) = sockaddr_to_string(&entry.Address) else {
                    continue;
                };
                if address.contains(':') {
                    continue;
                }
                ipv4.push(Ipv4Config {
                    address,
                    prefix: entry.OnLinkPrefixLength,
                    gateway: ipv4_gateway.clone(),
                });
            }

            let mut dns = Vec::new();
            let mut dns_entry = adapter.FirstDnsServerAddress;
            while !dns_entry.is_null() {
                let entry: &IP_ADAPTER_DNS_SERVER_ADDRESS_XP = &*dns_entry;
                dns_entry = entry.Next;
                if let Some(address) = sockaddr_to_string(&entry.Address) {
                    dns.push(address);
                }
            }

            let mac_length = (adapter.PhysicalAddressLength as usize).min(8);
            let mac = format_mac(&adapter.PhysicalAddress[..mac_length]);
            let operate_up = adapter.OperStatus.0 == IfOperStatusUp.0;
            let link_speed_kbps = link_speed_kbps_from_bps(adapter.TransmitLinkSpeed);
            let driver = driver_for(&description);

            adapters.push(AdapterSnapshot {
                name,
                description,
                adapter_type,
                mac,
                driver,
                status: if operate_up {
                    "up".to_string()
                } else {
                    "down".to_string()
                },
                link_speed_kbps,
                mtu: adapter.Mtu,
                is_virtual,
                ipv4,
                ipv6,
                gateways,
                dns,
                guid,
                if_index,
            });
        }
        Ok(adapters)
    }
}

unsafe fn sockaddr_inet_to_string(
    address: &windows::Win32::Networking::WinSock::SOCKADDR_INET,
) -> String {
    unsafe {
        if address.si_family == AF_INET {
            let raw = address.Ipv4.sin_addr.S_un.S_addr;
            Ipv4Addr::from(u32::from_be(raw)).to_string()
        } else if address.si_family == AF_INET6 {
            Ipv6Addr::from(address.Ipv6.sin6_addr.u.Byte).to_string()
        } else {
            String::new()
        }
    }
}

/// 采集默认路由表（GetIpForwardTable2，不调用系统命令）。
pub fn collect_routes() -> Result<Vec<RouteSnapshot>, PlatformError> {
    let adapters = collect_adapters().unwrap_or_default();
    let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    let result = unsafe { GetIpForwardTable2(AF_UNSPEC, &mut table) };
    if result.0 != 0 {
        return Err(failed(format!(
            "GetIpForwardTable2 失败（错误码 {}）",
            result.0
        )));
    }
    if table.is_null() {
        return Ok(Vec::new());
    }
    let mut routes = Vec::new();
    unsafe {
        let count = (*table).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), count);
        for row in rows {
            if row.DestinationPrefix.PrefixLength != 0 || row.Loopback != 0 {
                continue;
            }
            let family = row.DestinationPrefix.Prefix.si_family;
            if family != AF_INET && family != AF_INET6 {
                continue;
            }
            let gateway = sockaddr_inet_to_string(&row.NextHop);
            if gateway.is_empty() || gateway == "0.0.0.0" || gateway == "::" {
                continue;
            }
            let iface = adapters
                .iter()
                .find(|adapter| adapter.if_index == row.InterfaceIndex)
                .map(|adapter| adapter.name.clone())
                .unwrap_or_default();
            routes.push(RouteSnapshot {
                dst: if family == AF_INET {
                    "0.0.0.0/0".to_string()
                } else {
                    "::/0".to_string()
                },
                gateway: Some(gateway),
                iface,
                metric: row.Metric,
            });
        }
        FreeMibTable(table as *const c_void);
    }
    Ok(routes)
}

/// 单次 IPv4 ICMP 探测（IcmpSendEcho）。
pub fn icmp_ping(target: Ipv4Addr, timeout: Duration) -> Option<u64> {
    let timeout_ms = timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
    unsafe {
        let handle: HANDLE = IcmpCreateFile().ok()?;
        let payload = [0u8; 32];
        let mut reply_buffer = vec![0u8; size_of::<ICMP_ECHO_REPLY>() + 64];
        let destination = u32::from_ne_bytes(target.octets());
        let replies = IcmpSendEcho(
            handle,
            destination,
            payload.as_ptr() as *const c_void,
            payload.len() as u16,
            None,
            reply_buffer.as_mut_ptr() as *mut c_void,
            reply_buffer.len() as u32,
            timeout_ms,
        );
        let _ = IcmpCloseHandle(handle);
        if replies == 0 {
            return None;
        }
        let reply = &*(reply_buffer.as_ptr() as *const ICMP_ECHO_REPLY);
        if reply.Status == 0 {
            Some(u64::from(reply.RoundTripTime))
        } else {
            None
        }
    }
}

/// 带 TTL 的 IPv4 ICMP 探测（Tracert 用）：返回响应地址与 RTT。
pub fn icmp_ping_ttl(target: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(Ipv4Addr, u64)> {
    let timeout_ms = timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
    unsafe {
        let handle: HANDLE = IcmpCreateFile().ok()?;
        let payload = [0u8; 32];
        let mut reply_buffer = vec![0u8; size_of::<ICMP_ECHO_REPLY>() + 64];
        let destination = u32::from_ne_bytes(target.octets());
        let options = IP_OPTION_INFORMATION {
            Ttl: ttl,
            ..Default::default()
        };
        let replies = IcmpSendEcho2(
            handle,
            None,
            None,
            None,
            destination,
            payload.as_ptr() as *const c_void,
            payload.len() as u16,
            Some(&options),
            reply_buffer.as_mut_ptr() as *mut c_void,
            reply_buffer.len() as u32,
            timeout_ms,
        );
        let _ = IcmpCloseHandle(handle);
        if replies == 0 {
            return None;
        }
        let reply = &*(reply_buffer.as_ptr() as *const ICMP_ECHO_REPLY);
        // 0 = IP_SUCCESS（到达目标），11013 = TTL 过期（中间跳）
        if reply.Status == 0 || reply.Status == 11013 {
            let address = Ipv4Addr::from(reply.Address.to_ne_bytes());
            Some((address, u64::from(reply.RoundTripTime)))
        } else {
            None
        }
    }
}

/// 带 HopLimit 的 IPv6 ICMP 探测（Tracert 用，Icmp6SendEcho2 + IP_OPTION_INFORMATION.Ttl）。
pub fn icmp6_ping_ttl(
    target: Ipv6Addr,
    hop_limit: u8,
    timeout: Duration,
) -> Option<(Ipv6Addr, u64)> {
    let timeout_ms = timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
    unsafe {
        let handle: HANDLE = Icmp6CreateFile().ok()?;
        let payload = [0u8; 32];
        let mut reply_buffer = vec![0u8; size_of::<ICMPV6_ECHO_REPLY_LH>() + payload.len() + 64];
        // Icmp6SendEcho2 的源地址使用未指定地址，由系统选择出口；HopLimit 通过 Ttl 字段传递。
        let source = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            ..Default::default()
        };
        let destination = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            sin6_addr: IN6_ADDR {
                u: IN6_ADDR_0 {
                    Byte: target.octets(),
                },
            },
            ..Default::default()
        };
        let options = IP_OPTION_INFORMATION {
            Ttl: hop_limit,
            ..Default::default()
        };
        let replies = Icmp6SendEcho2(
            handle,
            None,
            None,
            None,
            &source,
            &destination,
            payload.as_ptr() as *const c_void,
            payload.len() as u16,
            Some(&options),
            reply_buffer.as_mut_ptr() as *mut c_void,
            reply_buffer.len() as u32,
            timeout_ms,
        );
        let _ = IcmpCloseHandle(handle);
        if replies == 0 {
            return None;
        }
        let reply = &*(reply_buffer.as_ptr() as *const ICMPV6_ECHO_REPLY_LH);
        // 0 = IP_SUCCESS（到达目标），11013 = 传输中 TTL 过期（中间跳）。
        if reply.Status != 0 && reply.Status != 11013 {
            return None;
        }
        // IPV6_ADDRESS_EX 为 packed 结构，按值拷贝后再取地址（避免非对齐引用）。
        let address = reply.Address;
        Some((ipv6_address(&address), u64::from(reply.RoundTripTime)))
    }
}

/// IPV6_ADDRESS_EX -> Ipv6Addr（16 字节按网络序存储，逐 u16 还原内存字节）。
fn ipv6_address(
    address: &windows::Win32::NetworkManagement::IpHelper::IPV6_ADDRESS_EX,
) -> Ipv6Addr {
    // packed 结构：按值拷贝字段，避免创建非对齐引用。
    let words: [u16; 8] = address.sin6_addr;
    let mut octets = [0u8; 16];
    for (index, word) in words.iter().enumerate() {
        octets[index * 2..index * 2 + 2].copy_from_slice(&word.to_ne_bytes());
    }
    Ipv6Addr::from(octets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_ipv6_address_ex() {
        // sin6_addr 在内存中按网络序保存 16 字节（packed 结构，按值拷贝后再转换）。
        let mut octets = [0u8; 16];
        octets[0] = 0x20;
        octets[1] = 0x01;
        octets[2] = 0x0d;
        octets[3] = 0xb8;
        octets[15] = 1;
        let mut address = windows::Win32::NetworkManagement::IpHelper::IPV6_ADDRESS_EX::default();
        unsafe {
            std::ptr::copy_nonoverlapping(
                octets.as_ptr(),
                std::ptr::addr_of_mut!(address.sin6_addr) as *mut u8,
                octets.len(),
            );
        }
        assert_eq!(ipv6_address(&address).to_string(), "2001:db8::1");
    }

    #[test]
    fn classifies_adapter_types() {
        assert_eq!(classify_adapter(IF_TYPE_IEEE80211, "Intel Wi-Fi").0, "wifi");
        assert_eq!(
            classify_adapter(IF_TYPE_ETHERNET_CSMACD, "Realtek PCIe GbE").0,
            "ethernet"
        );
        assert_eq!(
            classify_adapter(IF_TYPE_ETHERNET_CSMACD, "Hyper-V Virtual Ethernet Adapter").0,
            "virtual"
        );
        assert_eq!(
            classify_adapter(IF_TYPE_PPP, "WAN Miniport (PPTP)").0,
            "vpn"
        );
    }

    #[test]
    fn formats_mac_address() {
        assert_eq!(
            format_mac(&[0x24, 0xEB, 0x16, 0x4C, 0x96, 0x9F]),
            Some("24:EB:16:4C:96:9F".to_string())
        );
        assert_eq!(format_mac(&[]), None);
    }

    #[test]
    fn filters_abnormal_transmit_link_speed() {
        // 正常协商速率：866.7 Mbps = 866_700 kbps。
        assert_eq!(link_speed_kbps_from_bps(866_700_000), Some(866_700));
        // down/未知网卡：NDIS 返回 0 或 u64::MAX（换算后会得到 18446744073709551）。
        assert_eq!(link_speed_kbps_from_bps(0), None);
        assert_eq!(link_speed_kbps_from_bps(u64::MAX), None);
        // 已知异常中间值（原 A05 报告里的值）也必须过滤。
        assert_eq!(sanitize_link_speed_kbps(Some(18_446_744_073_709_551)), None);
    }

    #[test]
    fn collects_real_adapters_on_windows() {
        let adapters = collect_adapters().expect("GetAdaptersAddresses 应成功");
        assert!(!adapters.is_empty(), "至少应采集到一个网卡");
        for adapter in &adapters {
            assert!(!adapter.name.is_empty(), "网卡名不应为空");
            // IPv4 地址若存在则必须非空（离线/仅 IPv6 环境允许没有 IPv4）。
            for address in &adapter.ipv4 {
                assert!(!address.address.is_empty(), "IPv4 地址不应为空");
            }
            // 驱动信息来自注册表：CI 虚拟机 / 精简虚拟网卡可能读不到；读到则校验字段非空。
            if let Some(driver) = &adapter.driver {
                assert!(!driver.name.is_empty(), "驱动名不应为空");
            }
        }
    }

    #[test]
    fn collects_real_routes_on_windows() {
        let routes = collect_routes().expect("GetIpForwardTable2 应成功");
        // 真机通常至少有一条默认路由；无默认路由的离线环境允许为空。
        for route in &routes {
            assert!(route.dst.ends_with(&"/0".to_string()));
            assert!(route.gateway.is_some());
        }
    }
}
