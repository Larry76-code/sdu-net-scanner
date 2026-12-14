//! Windows 系统信息 / 代理 / DoH 采集（注册表 + Win32 API，不调用系统命令）。

use std::ffi::c_void;
use std::mem::size_of;

use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
use windows::Win32::Networking::WinHttp::WinHttpGetIEProxyConfigForCurrentUser;
use windows::Win32::Networking::WinHttp::WINHTTP_CURRENT_USER_IE_PROXY_CONFIG;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetTickCount64, GlobalMemoryStatusEx, RelationProcessorCore,
    MEMORYSTATUSEX, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use super::super::{DohInfo, PlatformError, ProxyInfo, SystemSnapshot};
use super::util::{
    pwstr_to_string, reg_dword_hkcu, reg_dword_hklm, reg_read_dword, reg_string_hkcu,
    reg_string_hklm, u16_array_to_string, wide,
};

fn reg_read_string_any(subkey: &str, value: &str) -> Option<String> {
    reg_string_hklm(subkey, value)
}

fn current_timezone() -> String {
    let mut info = TIME_ZONE_INFORMATION::default();
    let result = unsafe { GetTimeZoneInformation(&mut info) };
    let name = if result == 2 {
        u16_array_to_string(&info.DaylightName)
    } else {
        u16_array_to_string(&info.StandardName)
    };
    if name.is_empty() {
        "UTC".to_string()
    } else {
        name
    }
}

fn timezone_to_iana(windows_name: &str, utc_offset_min: i32) -> String {
    // Windows 本地化时区名 -> IANA 名（常用映射；未知时回退为 UTC±HH:MM，保证与 offset 一致）。
    let mapped = match windows_name {
        "China Standard Time" => Some("Asia/Shanghai"),
        "Tokyo Standard Time" => Some("Asia/Tokyo"),
        "Korea Standard Time" => Some("Asia/Seoul"),
        "Singapore Standard Time" => Some("Asia/Singapore"),
        "Taipei Standard Time" => Some("Asia/Taipei"),
        "India Standard Time" => Some("Asia/Kolkata"),
        "UTC" | "Coordinated Universal Time" => Some("UTC"),
        "GMT Standard Time" => Some("Europe/London"),
        "W. Europe Standard Time" => Some("Europe/Berlin"),
        "Central Europe Standard Time" => Some("Europe/Budapest"),
        "Romance Standard Time" => Some("Europe/Paris"),
        "Moscow Standard Time" => Some("Europe/Moscow"),
        "Eastern Standard Time" => Some("America/New_York"),
        "Central Standard Time" => Some("America/Chicago"),
        "Mountain Standard Time" => Some("America/Denver"),
        "Pacific Standard Time" => Some("America/Los_Angeles"),
        "AUS Eastern Standard Time" => Some("Australia/Sydney"),
        _ => None,
    };
    if let Some(name) = mapped {
        return name.to_string();
    }
    let sign = if utc_offset_min < 0 { '-' } else { '+' };
    let minutes = utc_offset_min.abs();
    format!("UTC{sign}{:02}:{:02}", minutes / 60, minutes % 60)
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

fn gpu_description() -> Option<String> {
    let mut device = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    let ok = unsafe { EnumDisplayDevicesW(PCWSTR::null(), 0, &mut device, 0) };
    if !ok.as_bool() {
        return None;
    }
    let text = u16_array_to_string(&device.DeviceString);
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn display_screen() -> String {
    let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let dpi = unsafe { GetDpiForSystem() };
    let scale = if dpi == 0 {
        1
    } else {
        ((dpi as f64) / 96.0).round() as u32
    };
    format!("{width}x{height}@{scale}")
}

fn locale_language() -> String {
    let mut buffer = [0u16; 85];
    let length = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    if length <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..(length as usize - 1)])
}

fn vm_hint_hits(hint: &str) -> bool {
    [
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
    .any(|keyword| hint.contains(keyword))
}

/// 纠正 OS 显示名（A06）：Windows 11 的注册表 ProductName 仍是 "Windows 10 ..."，
/// 自 build 22000 起按 build 号显示为 Windows 11（保留 Pro/Home 等后缀；版本/Build 不变）。
pub(crate) fn normalize_os_name(product: &str, build: &str) -> String {
    let Ok(build_number) = build.trim().parse::<u32>() else {
        return product.to_string();
    };
    if build_number >= 22_000 {
        if let Some(rest) = product.strip_prefix("Windows 10") {
            return format!("Windows 11{rest}");
        }
    }
    product.to_string()
}

/// 物理核数（A06）：GetLogicalProcessorInformationEx + RelationProcessorCore。
///
/// 每个 RelationProcessorCore 条目代表一个物理核（含其逻辑处理器掩码）；
/// 取不到时返回 None（UI 只显示线程数，不显示 0 核）。
fn physical_core_count() -> Option<u32> {
    let mut length: u32 = 0;
    // 首次调用只查询所需缓冲区大小（预期返回 ERROR_INSUFFICIENT_BUFFER）。
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut length);
    }
    if length == 0 {
        return None;
    }
    // 用 u64 分配保证 4/8 字节对齐（结构体含 u32/i32 字段）。
    let words = (length as usize).div_ceil(size_of::<u64>());
    let mut buffer = vec![0u64; words];
    let result = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(buffer.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
            &mut length,
        )
    };
    if result.is_err() {
        return None;
    }
    let total = (length as usize).min(buffer.len() * size_of::<u64>());
    // 变长条目：每条只有 Relationship + Size 是定长头部（8 字节），Size 包含自身全部字节。
    // 注意不能用 size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>()（含 GroupMask 的
    // 最大布局，通常大于单组条目），否则会漏掉最后一条。
    const ENTRY_HEADER_BYTES: usize = size_of::<u32>() * 2;
    let mut offset = 0usize;
    let mut cores = 0u32;
    while offset + ENTRY_HEADER_BYTES <= total {
        let entry = unsafe {
            &*(buffer.as_ptr().cast::<u8>().add(offset)
                as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)
        };
        let entry_size = entry.Size as usize;
        if entry_size < ENTRY_HEADER_BYTES || offset + entry_size > total {
            break;
        }
        if entry.Relationship == RelationProcessorCore {
            cores += 1;
        }
        offset += entry_size;
    }
    if cores == 0 {
        None
    } else {
        Some(cores)
    }
}

/// 采集系统信息。
pub fn collect_system() -> Result<SystemSnapshot, PlatformError> {
    let now = OffsetDateTime::now_utc();
    let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
    let local = now.to_offset(offset);
    let local_time = local.format(&Rfc3339).unwrap_or_default();
    let timezone = current_timezone();
    let utc_offset_min = i32::from(offset.whole_minutes());
    let timezone = timezone_to_iana(&timezone, utc_offset_min);

    let subkey = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let product =
        reg_read_string_any(subkey, "ProductName").unwrap_or_else(|| "Windows".to_string());
    let build = reg_read_string_any(subkey, "CurrentBuild").unwrap_or_default();
    let ubr = reg_read_dword("HKLM", subkey, "UBR").unwrap_or(0);
    let major = reg_read_dword("HKLM", subkey, "CurrentMajorVersionNumber").unwrap_or(10);
    let minor = reg_read_dword("HKLM", subkey, "CurrentMinorVersionNumber").unwrap_or(0);
    let os_version = if build.is_empty() {
        format!("{major}.{minor}")
    } else {
        format!("{major}.{minor}.{build}")
    };
    // A06：Windows 11（build >= 22000）纠正 ProductName 的 "Windows 10" 误标。
    let os_name = normalize_os_name(&product, &build);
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

    let cpu_model = reg_read_string_any(
        "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0",
        "ProcessorNameString",
    )
    .unwrap_or_default();
    let cpu_cores_logical = std::thread::available_parallelism()
        .map(|value| value.get() as u32)
        .unwrap_or(1);
    // A06：注册表 NumberOfProcessors 不可靠（Windows 通常不写该值）；改用系统 API 取物理核。
    let cpu_cores_physical = physical_core_count();
    let device_manufacturer =
        reg_read_string_any("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemManufacturer")
            .unwrap_or_default();
    let device_model =
        reg_read_string_any("HARDWARE\\DESCRIPTION\\System\\BIOS", "SystemProductName")
            .unwrap_or_default();
    let vm_hint = format!("{device_manufacturer} {device_model} {cpu_model}").to_lowercase();
    let is_vm = vm_hint_hits(&vm_hint);
    let device_type = if battery_present { "laptop" } else { "desktop" };

    Ok(SystemSnapshot {
        os_name,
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
        cpu_cores_physical,
        device_manufacturer,
        device_model,
        device_type: device_type.to_string(),
        is_vm,
        gpu: gpu_description(),
        display_screen: display_screen(),
        language: locale_language(),
    })
}

fn parse_proxy_server(server: &str) -> Option<(String, u16, String)> {
    let text = server.trim();
    if text.is_empty() {
        return None;
    }
    let mut parts: Vec<(&str, &str)> = Vec::new();
    for item in text.split(';') {
        if let Some((scheme, value)) = item.split_once('=') {
            parts.push((scheme.trim(), value.trim()));
        } else if !item.trim().is_empty() {
            parts.push(("", item.trim()));
        }
    }
    let (scheme, value) = parts
        .iter()
        .find(|(scheme, _)| scheme.eq_ignore_ascii_case("https"))
        .or_else(|| parts.first())
        .copied()?;
    let proxy_type =
        if value.to_lowercase().starts_with("socks") || scheme.eq_ignore_ascii_case("socks") {
            "socks"
        } else {
            "http"
        };
    let value = value
        .trim_start_matches("http://")
        .trim_start_matches("https://");
    let (host, port) = match value.rsplit_once(':') {
        Some((host, port)) => (
            host.trim_matches(['[', ']']).to_string(),
            port.parse::<u16>().ok()?,
        ),
        None => (value.to_string(), 8080),
    };
    if host.is_empty() {
        None
    } else {
        Some((proxy_type.to_string(), port, host))
    }
}

/// 读取代理配置（WinINET + WinHTTP + 环境变量；不做可达性探测）。
pub fn proxy_info() -> Option<ProxyInfo> {
    const IE_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";
    let mut enabled = false;
    let mut proxy_type = String::new();
    let mut host = String::new();
    let mut port = 0u16;
    let mut pac = String::new();
    let mut sources: Vec<String> = Vec::new();

    let ie_enabled = reg_dword_hkcu(IE_KEY, "ProxyEnable").unwrap_or(0) != 0;
    let ie_server = reg_string_hkcu(IE_KEY, "ProxyServer").unwrap_or_default();
    let ie_pac = reg_string_hkcu(IE_KEY, "AutoConfigURL").unwrap_or_default();
    if ie_enabled || !ie_pac.is_empty() {
        sources.push("wininet".to_string());
        if !ie_pac.is_empty() {
            enabled = true;
            proxy_type = "pac".to_string();
            pac = ie_pac;
        } else if let Some((kind, parsed_port, parsed_host)) = parse_proxy_server(&ie_server) {
            enabled = true;
            proxy_type = kind;
            host = parsed_host;
            port = parsed_port;
        }
    }

    unsafe {
        let mut config = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        if WinHttpGetIEProxyConfigForCurrentUser(&mut config).is_ok() {
            let auto_config = pwstr_to_string(config.lpszAutoConfigUrl);
            let proxy = pwstr_to_string(config.lpszProxy);
            if !auto_config.is_empty() && pac.is_empty() {
                sources.push("winhttp".to_string());
                enabled = true;
                proxy_type = "pac".to_string();
                pac = auto_config.clone();
            } else if !proxy.is_empty() && host.is_empty() {
                if let Some((kind, parsed_port, parsed_host)) = parse_proxy_server(&proxy) {
                    sources.push("winhttp".to_string());
                    enabled = true;
                    proxy_type = kind;
                    host = parsed_host;
                    port = parsed_port;
                }
            }
            for pointer in [
                config.lpszAutoConfigUrl.0,
                config.lpszProxy.0,
                config.lpszProxyBypass.0,
            ] {
                if !pointer.is_null() {
                    let _ = GlobalFree(Some(HGLOBAL(pointer as *mut c_void)));
                }
            }
        }
    }

    for var in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(value) = std::env::var(var) {
            if value.trim().is_empty() {
                continue;
            }
            if let Some((kind, parsed_port, parsed_host)) = parse_proxy_server(&value) {
                if host.is_empty() {
                    sources.push("env".to_string());
                    enabled = true;
                    proxy_type = kind;
                    host = parsed_host;
                    port = parsed_port;
                }
                break;
            }
        }
    }

    if !enabled {
        return None;
    }
    if proxy_type == "pac" {
        host.clear();
        port = 0;
    }
    sources.sort();
    sources.dedup();
    Some(ProxyInfo {
        enabled: true,
        proxy_type,
        host,
        port,
        pac,
        sources,
        reachable: None,
    })
}

/// DoH/DoT 检测（尽力而为；读不到策略时 detected=false）。
pub fn doh_info() -> DohInfo {
    let mut evidence = Vec::new();
    let mut detected = false;
    let policy_key = "Software\\Policies\\Microsoft\\Windows NT\\DNSClient";
    if let Some(enable_auto_doh) = reg_read_dword("HKLM", policy_key, "EnableAutoDoh") {
        if enable_auto_doh == 2 {
            detected = true;
            evidence.push("policy:EnableAutoDoh=2".to_string());
        }
    }
    if let Some(doh_policy) = reg_read_dword("HKLM", policy_key, "DoHPolicy") {
        if doh_policy > 0 {
            detected = true;
            evidence.push(format!("policy:DoHPolicy={doh_policy}"));
        }
    }
    let dnscache = "SYSTEM\\CurrentControlSet\\Services\\Dnscache\\Parameters";
    if let Some(value) = reg_dword_hklm(dnscache, "EnableAutoDoh") {
        if value == 2 {
            detected = true;
            evidence.push("dnscache:EnableAutoDoh=2".to_string());
        }
    }
    DohInfo { detected, evidence }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proxy_servers() {
        let (kind, port, host) = parse_proxy_server("127.0.0.1:7890").expect("解析应成功");
        assert_eq!(kind, "http");
        assert_eq!(port, 7890);
        assert_eq!(host, "127.0.0.1");

        let (kind, port, host) =
            parse_proxy_server("http=127.0.0.1:8080;https=127.0.0.1:8443").expect("解析应成功");
        assert_eq!(kind, "http");
        assert_eq!(port, 8443);
        assert_eq!(host, "127.0.0.1");

        let (kind, _, _) = parse_proxy_server("socks=127.0.0.1:1080").expect("解析应成功");
        assert_eq!(kind, "socks");
        assert!(parse_proxy_server("").is_none());
    }

    #[test]
    fn collects_real_system_on_windows() {
        let system = collect_system().expect("系统信息采集应成功");
        assert!(!system.os_name.is_empty());
        assert!(!system.arch.is_empty());
        assert!(system.memory_total_mb > 0);
        assert!(system.cpu_cores_logical >= 1);
        assert!(
            system.cpu_cores_physical.unwrap_or(0) >= 1,
            "物理核必须由 GetLogicalProcessorInformationEx 取到: {:?}",
            system.cpu_cores_physical
        );
        assert!(
            system.cpu_cores_physical.unwrap_or(0) <= system.cpu_cores_logical,
            "物理核数不应超过逻辑线程数"
        );
        assert!(!system.display_screen.is_empty());
        assert!(!system.local_time.is_empty());
        // A06：Windows 11 不应再显示注册表的 "Windows 10 ..."。
        if std::env::consts::ARCH == "x86_64" {
            let build = system
                .os_build
                .split('.')
                .next()
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            if build >= 22_000 {
                // 真实 Win11 应显示 Windows 11；Windows Server（如 CI 的 Server 2025）保留原名，
                // 但都不应把 Win11 误标成 Windows 10。
                assert!(
                    system.os_name.starts_with("Windows 11") || system.os_name.contains("Server"),
                    "Windows 11/Server 显示名异常: {}",
                    system.os_name
                );
            }
        }
    }

    #[test]
    fn normalizes_windows_11_product_name_by_build() {
        // A06 单测：22000/22631/26300 应显示 Windows 11；19045 仍为 Windows 10。
        assert_eq!(
            normalize_os_name("Windows 10 Pro", "22000"),
            "Windows 11 Pro"
        );
        assert_eq!(
            normalize_os_name("Windows 10 Pro", "22631"),
            "Windows 11 Pro"
        );
        assert_eq!(
            normalize_os_name("Windows 10 Home", "26300"),
            "Windows 11 Home"
        );
        assert_eq!(
            normalize_os_name("Windows 10 Pro", "19045"),
            "Windows 10 Pro"
        );
        // build 缺失/非法：保持注册表原值，不做猜测。
        assert_eq!(normalize_os_name("Windows 10 Pro", ""), "Windows 10 Pro");
        assert_eq!(
            normalize_os_name("Windows 10 Pro", "unknown"),
            "Windows 10 Pro"
        );
        // 已是 Windows 11 的名称不重复替换。
        assert_eq!(
            normalize_os_name("Windows 11 Pro", "22631"),
            "Windows 11 Pro"
        );
    }

    #[test]
    fn reads_physical_core_count_from_api() {
        let cores = physical_core_count().expect("GetLogicalProcessorInformationEx 应成功");
        assert!(cores >= 1, "物理核至少 1 个");
        assert!(
            cores
                <= std::thread::available_parallelism()
                    .map(|value| value.get() as u32)
                    .unwrap_or(u32::MAX),
            "物理核数不应超过逻辑线程数: {cores}"
        );
    }

    #[test]
    fn proxy_info_is_consistent() {
        if let Some(proxy) = proxy_info() {
            assert!(proxy.enabled);
            assert!(!proxy.proxy_type.is_empty());
            if proxy.proxy_type != "pac" {
                assert!(!proxy.host.is_empty());
                assert!(proxy.port > 0);
            }
        }
    }

    #[test]
    fn doh_info_defaults_without_policy() {
        let info = doh_info();
        assert!(!info.detected || !info.evidence.is_empty());
    }
}
