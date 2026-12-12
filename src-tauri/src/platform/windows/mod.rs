//! Windows 平台适配（T13 最小采集 + 系统信息 + 自研 ICMP 探测）。
//!
//! 全部通过 Win32 API / 注册表读取实现，不调用任何系统命令（BR-15）。

use std::ffi::c_void;
use std::mem::size_of;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, HANDLE, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, GAA_FLAG_INCLUDE_GATEWAYS,
    GAA_FLAG_INCLUDE_PREFIX, GET_ADAPTERS_ADDRESSES_FLAGS, ICMP_ECHO_REPLY,
    IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IF_TYPE_PPP, IF_TYPE_SOFTWARE_LOOPBACK,
    IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_DNS_SERVER_ADDRESS_XP,
    IP_ADAPTER_GATEWAY_ADDRESS_LH, IP_ADAPTER_UNICAST_ADDRESS_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

use super::{AdapterSnapshot, Ipv4Config, Platform, PlatformError, SystemSnapshot};

/// Windows 平台实现。
pub(crate) struct WindowsPlatform;

impl Platform for WindowsPlatform {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn adapters(&self) -> Result<Vec<AdapterSnapshot>, PlatformError> {
        collect_adapters()
    }

    fn system_snapshot(&self) -> Result<SystemSnapshot, PlatformError> {
        collect_system()
    }

    fn ping_v4(&self, target: Ipv4Addr, timeout: Duration) -> Option<u64> {
        icmp_ping(target, timeout)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { ptr.to_string().unwrap_or_default() }
}

fn u16_array_to_string(data: &[u16]) -> String {
    let end = data
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(data.len());
    String::from_utf16_lossy(&data[..end])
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

fn collect_adapters() -> Result<Vec<AdapterSnapshot>, PlatformError> {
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
                return Err(PlatformError::failed(format!(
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
            let link_speed_mbps = if adapter.TransmitLinkSpeed > 0 {
                Some(adapter.TransmitLinkSpeed / 1_000_000)
            } else {
                None
            };

            adapters.push(AdapterSnapshot {
                name,
                description,
                adapter_type,
                mac,
                status: if operate_up {
                    "up".to_string()
                } else {
                    "down".to_string()
                },
                link_speed_mbps,
                mtu: adapter.Mtu,
                is_virtual,
                ipv4,
                ipv6,
                gateways,
                dns,
            });
        }
        Ok(adapters)
    }
}

fn reg_read_string(subkey: &str, value: &str) -> Option<String> {
    unsafe {
        let subkey_wide = wide(subkey);
        let value_wide = wide(value);
        let mut size: u32 = 0;
        let status = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey_wide.as_ptr()),
            PCWSTR::from_raw(value_wide.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        );
        if status.0 != 0 || size == 0 {
            return None;
        }
        let mut buffer = vec![0u8; size as usize + 2];
        let mut actual = buffer.len() as u32;
        let status = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey_wide.as_ptr()),
            PCWSTR::from_raw(value_wide.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut c_void),
            Some(&mut actual),
        );
        if status.0 != 0 {
            return None;
        }
        let units: Vec<u16> = buffer
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes(*chunk))
            .collect();
        let text = u16_array_to_string(&units);
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }
}

fn reg_read_dword(subkey: &str, value: &str) -> Option<u32> {
    unsafe {
        let subkey_wide = wide(subkey);
        let value_wide = wide(value);
        let mut data: u32 = 0;
        let mut size: u32 = size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey_wide.as_ptr()),
            PCWSTR::from_raw(value_wide.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        );
        if status.0 != 0 {
            None
        } else {
            Some(data)
        }
    }
}

fn current_timezone() -> (String, i32) {
    let mut info = TIME_ZONE_INFORMATION::default();
    let result = unsafe { GetTimeZoneInformation(&mut info) };
    let name = if result == 2 {
        u16_array_to_string(&info.DaylightName)
    } else {
        u16_array_to_string(&info.StandardName)
    };
    let name = if name.is_empty() {
        "UTC".to_string()
    } else {
        name
    };
    (name, -info.Bias)
}

fn disk_space() -> (u64, u64) {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let path = wide(&format!("{drive}\\"));
    let mut free_available: u64 = 0;
    let mut total: u64 = 0;
    let mut total_free: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR::from_raw(path.as_ptr()),
            Some(&mut free_available),
            Some(&mut total),
            Some(&mut total_free),
        )
        .is_ok()
    };
    if !ok {
        return (0, 0);
    }
    let gb = 1024 * 1024 * 1024;
    (total / gb, total_free / gb)
}

fn battery_status() -> (bool, Option<u8>, Option<bool>) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return (false, None, None);
    }
    let present = status.BatteryFlag != 128 && status.BatteryFlag != 255;
    let percent = if present && status.BatteryLifePercent <= 100 {
        Some(status.BatteryLifePercent)
    } else {
        None
    };
    let charging = if present {
        Some(status.ACLineStatus == 1)
    } else {
        None
    };
    (present, percent, charging)
}

fn collect_system() -> Result<SystemSnapshot, PlatformError> {
    let now = OffsetDateTime::now_utc();
    let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
    let local = now.to_offset(offset);
    let local_time = local.format(&Rfc3339).unwrap_or_default();
    let (timezone, fallback_bias) = current_timezone();
    let utc_offset_min = i32::from(offset.whole_minutes());

    let subkey = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let product = reg_read_string(subkey, "ProductName").unwrap_or_else(|| "Windows".to_string());
    let build = reg_read_string(subkey, "CurrentBuild").unwrap_or_default();
    let ubr = reg_read_dword(subkey, "UBR").unwrap_or(0);
    let major = reg_read_dword(subkey, "CurrentMajorVersionNumber").unwrap_or(10);
    let minor = reg_read_dword(subkey, "CurrentMinorVersionNumber").unwrap_or(0);
    let os_version = if build.is_empty() {
        format!("{major}.{minor}")
    } else {
        format!("{major}.{minor}.{build}")
    };
    let os_build = if build.is_empty() {
        String::new()
    } else if ubr > 0 {
        format!("{build}.{ubr}")
    } else {
        build
    };

    let memory_total_mb = {
        let mut memory = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
            memory.ullTotalPhys / (1024 * 1024)
        } else {
            0
        }
    };
    let uptime_seconds = unsafe { GetTickCount64() } / 1000;
    let (disk_total_gb, disk_free_gb) = disk_space();
    let (battery_present, battery_percent, battery_charging) = battery_status();

    let cpu_model = reg_read_string(
        "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0",
        "ProcessorNameString",
    )
    .unwrap_or_default();
    let cpu_cores_logical = std::thread::available_parallelism()
        .map(|value| value.get() as u32)
        .unwrap_or(1);
    let device_manufacturer =
        reg_read_string("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemManufacturer")
            .unwrap_or_default();
    let device_model = reg_read_string("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemProductName")
        .unwrap_or_default();
    let vm_hint = format!("{device_manufacturer} {device_model} {cpu_model}").to_lowercase();
    let is_vm = [
        "vmware",
        "virtualbox",
        "virtual machine",
        "qemu",
        "kvm",
        "xen",
        "hyper-v",
        "bochs",
    ]
    .iter()
    .any(|keyword| vm_hint.contains(keyword));

    let _ = fallback_bias;
    Ok(SystemSnapshot {
        os_name: product,
        os_version,
        os_build,
        arch: std::env::consts::ARCH.to_string(),
        timezone,
        local_time,
        utc_offset_min,
        uptime_seconds,
        memory_total_mb,
        disk_total_gb,
        disk_free_gb,
        battery_present,
        battery_percent,
        battery_charging,
        cpu_model,
        cpu_cores_logical,
        device_manufacturer,
        device_model,
        is_vm,
    })
}

fn icmp_ping(target: Ipv4Addr, timeout: Duration) -> Option<u64> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn collects_real_adapters_on_windows() {
        // 真机功能验证：至少应采集到一个非回环网卡（T13 验收）。
        let adapters = collect_adapters().expect("GetAdaptersAddresses 应成功");
        assert!(!adapters.is_empty(), "至少应采集到一个网卡");
        assert!(
            adapters.iter().any(|adapter| !adapter.ipv4.is_empty()),
            "至少一个网卡应有 IPv4 地址"
        );
    }

    #[test]
    fn collects_system_snapshot_fields() {
        let system = collect_system().expect("系统信息采集应成功");
        assert!(!system.os_name.is_empty());
        assert!(!system.arch.is_empty());
        assert!(system.memory_total_mb > 0);
        assert!(system.cpu_cores_logical >= 1);
    }
}
