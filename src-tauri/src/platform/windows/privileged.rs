//! Windows 提权助手可执行动作（仅白名单 op；进程内被助手调用）。
//! 注意：这些函数只在提权助手进程中调用，主进程不直接修改系统设置。

use windows::core::PWSTR;
use windows::Win32::NetworkManagement::IpHelper::{
    SetInterfaceDnsSettings, DNS_INTERFACE_SETTINGS,
};
use windows::Win32::System::SystemInformation::SetSystemTime;

use super::super::PlatformError;
use super::util::{failed, parse_guid, reg_write_dword, reg_write_string, wide};

/// 设置系统时间（epoch 秒，UTC）。
pub fn set_system_time(epoch_secs: i64) -> Result<(), PlatformError> {
    let datetime = time::OffsetDateTime::from_unix_timestamp(epoch_secs)
        .map_err(|_| failed("时间戳非法"))?
        .to_offset(time::UtcOffset::UTC);
    let system_time = windows::Win32::Foundation::SYSTEMTIME {
        wYear: datetime.year() as u16,
        wMonth: datetime.month() as u16,
        wDayOfWeek: datetime.weekday() as u16,
        wDay: datetime.day() as u16,
        wHour: datetime.hour() as u16,
        wMinute: datetime.minute() as u16,
        wSecond: datetime.second() as u16,
        wMilliseconds: (datetime.nanosecond() / 1_000_000) as u16,
    };
    unsafe { SetSystemTime(&system_time) }
        .map_err(|err| failed(format!("SetSystemTime 失败: {err}")))
}

/// 设置接口 DNS（Win10 1809+，SetInterfaceDnsSettings；不使用 netsh）。
pub fn set_dns_servers(adapter_guid: &str, servers: &[String]) -> Result<(), PlatformError> {
    let guid = parse_guid(adapter_guid).ok_or_else(|| failed("接口 GUID 非法"))?;
    let joined = servers
        .iter()
        .map(|server| server.trim())
        .filter(|server| !server.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if joined.is_empty() {
        return Err(failed("DNS 服务器列表为空"));
    }
    let mut wide_servers = wide(&joined);
    let settings = DNS_INTERFACE_SETTINGS {
        Version: 1,
        Flags: 2, // DNS_SETTING_NAMESERVER
        NameServer: PWSTR::from_raw(wide_servers.as_mut_ptr()),
        ..Default::default()
    };
    let status = unsafe { SetInterfaceDnsSettings(guid, &settings) };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(failed(format!(
            "SetInterfaceDnsSettings 失败（错误码 {}）",
            status.0
        )))
    }
}

const IE_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";

/// 设置 WinINET 代理（HKCU，用户级；无需提权）。
pub fn set_wininet_proxy(
    enabled: bool,
    server: Option<&str>,
    pac: Option<&str>,
) -> Result<(), PlatformError> {
    if let Some(pac_url) = pac {
        if !reg_write_string("HKCU", IE_KEY, "AutoConfigURL", pac_url) {
            return Err(failed("写入 AutoConfigURL 失败"));
        }
        let _ = reg_write_dword("HKCU", IE_KEY, "ProxyEnable", 0);
        return Ok(());
    }
    if enabled {
        let Some(server) = server.map(str::trim).filter(|value| !value.is_empty()) else {
            return Err(failed("代理服务器为空"));
        };
        if !reg_write_dword("HKCU", IE_KEY, "ProxyEnable", 1) {
            return Err(failed("写入 ProxyEnable 失败"));
        }
        if !reg_write_string("HKCU", IE_KEY, "ProxyServer", server) {
            return Err(failed("写入 ProxyServer 失败"));
        }
        Ok(())
    } else {
        if !reg_write_dword("HKCU", IE_KEY, "ProxyEnable", 0) {
            return Err(failed("写入 ProxyEnable 失败"));
        }
        let _ = reg_write_string("HKCU", IE_KEY, "ProxyServer", "");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_guid() {
        assert!(set_dns_servers("not-a-guid", &["10.2.12.153".to_string()]).is_err());
    }

    #[test]
    fn rejects_empty_dns_list() {
        let guid = "{4D36E972-E325-11CE-BFC1-08002BE10318}";
        assert!(set_dns_servers(guid, &[]).is_err());
    }

    #[test]
    fn parses_guid_roundtrip() {
        let text = "{4D36E972-E325-11CE-BFC1-08002BE10318}";
        let guid = parse_guid(text).expect("GUID 应可解析");
        assert_eq!(super::super::util::guid_to_string(&guid), text);
    }
}
