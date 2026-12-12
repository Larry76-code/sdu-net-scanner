//! Windows WiFi 采集：WLAN API（WlanOpenHandle/EnumInterfaces/GetAvailableNetworkList/
//! GetNetworkBssList/QueryInterface）+ BSS IE 解析（HT/VHT/HE/EHT -> 带宽/标准）。

use std::ffi::c_void;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, wlan_intf_opcode_current_connection, WlanCloseHandle, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetNetworkBssList, WlanOpenHandle, WlanQueryInterface, WLAN_BSS_ENTRY,
    WLAN_BSS_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};

use super::super::{WifiBss, WifiCurrent, WifiSnapshot};

const ERROR_ACCESS_DENIED: u32 = 5;

struct WlanHandle(HANDLE);

impl Drop for WlanHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = WlanCloseHandle(self.0, None);
        }
    }
}

fn ssid_to_string(ssid: &windows::Win32::NetworkManagement::WiFi::DOT11_SSID) -> String {
    let length = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
    String::from_utf8_lossy(&ssid.ucSSID[..length]).to_string()
}

fn mac_to_string(bytes: &[u8; 6]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn frequency_to_band(frequency_mhz: u32) -> String {
    if frequency_mhz < 2500 {
        "2.4G"
    } else if frequency_mhz < 5925 {
        "5G"
    } else {
        "6G"
    }
    .to_string()
}

fn frequency_to_channel(frequency_mhz: u32) -> u32 {
    if frequency_mhz < 2500 {
        frequency_mhz.saturating_sub(2407) / 5
    } else if frequency_mhz < 5925 {
        frequency_mhz.saturating_sub(5000) / 5
    } else {
        frequency_mhz.saturating_sub(5950) / 5
    }
}

fn security_label(auth: i32, cipher: i32, one_x: bool, security_enabled: bool) -> String {
    if !security_enabled {
        return "Open".to_string();
    }
    let base = match auth {
        3 | 4 => "WPA",
        6 | 7 => "WPA2",
        8 | 9 | 11 => "WPA3",
        10 => "OWE",
        _ => "WPA2",
    };
    let enterprise = one_x || matches!(auth, 3 | 6 | 11);
    let cipher_suffix = match cipher {
        1 => "WEP",
        2 => "TKIP",
        _ => "",
    };
    if !cipher_suffix.is_empty() {
        format!("{base}-{cipher_suffix}")
    } else if matches!(auth, 10) {
        "OWE".to_string()
    } else if matches!(base, "WPA3") {
        if enterprise {
            "WPA3-Enterprise".to_string()
        } else {
            "WPA3-Personal".to_string()
        }
    } else if enterprise {
        format!("{base}-Enterprise")
    } else {
        format!("{base}-Personal")
    }
}

struct IeSummary {
    width_mhz: u32,
    standard: String,
}

fn parse_ies(bytes: &[u8]) -> IeSummary {
    let mut ht = false;
    let mut vht = false;
    let mut he = false;
    let mut eht = false;
    let mut width: u32 = 20;
    let mut index = 0usize;
    while index + 2 <= bytes.len() {
        let id = bytes[index];
        let length = bytes[index + 1] as usize;
        if index + 2 + length > bytes.len() {
            break;
        }
        let data = &bytes[index + 2..index + 2 + length];
        match id {
            45 => {
                ht = true;
                if data.len() >= 2 {
                    let info = u16::from_le_bytes([data[0], data[1]]);
                    if (info >> 1) & 0x3 != 0 {
                        width = width.max(40);
                    }
                }
            }
            191 => {
                vht = true;
            }
            192 => {
                if let Some(value) = data.first() {
                    width = match value {
                        1 => 80,
                        2 | 3 => 160,
                        _ => width.max(40),
                    };
                }
            }
            255 => {
                if let Some(ext) = data.first() {
                    match *ext {
                        35 => he = true,
                        36 => {
                            he = true;
                            if data.len() >= 7 {
                                let vht_info = data[6];
                                if vht_info == 1 {
                                    width = width.max(80);
                                } else if vht_info >= 2 {
                                    width = width.max(160);
                                }
                            }
                        }
                        106 | 108 => {
                            eht = true;
                            width = width.max(160);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        index += 2 + length;
    }
    let standard = if eht {
        "11be"
    } else if he {
        "11ax"
    } else if vht {
        "11ac"
    } else if ht {
        "11n"
    } else {
        "11a"
    };
    IeSummary {
        width_mhz: width,
        standard: standard.to_string(),
    }
}

unsafe fn bss_entries<'a>(list: *const WLAN_BSS_LIST) -> &'a [WLAN_BSS_ENTRY] {
    if list.is_null() {
        return &[];
    }
    unsafe {
        let count = (*list).dwNumberOfItems as usize;
        let pointer = (*list).wlanBssEntries.as_ptr();
        std::slice::from_raw_parts(pointer, count)
    }
}

unsafe fn entry_ies(entry: &WLAN_BSS_ENTRY) -> &[u8] {
    unsafe {
        if entry.ulIeSize == 0 || entry.ulIeOffset == 0 {
            return &[];
        }
        let base = entry as *const WLAN_BSS_ENTRY as *const u8;
        std::slice::from_raw_parts(base.add(entry.ulIeOffset as usize), entry.ulIeSize as usize)
    }
}

fn bss_to_wifi(entry: &WLAN_BSS_ENTRY) -> WifiBss {
    let frequency_mhz = entry.ulChCenterFrequency / 1000;
    let (width_mhz, standard) = unsafe { parse_ies(entry_ies(entry)) }.into_width_standard();
    let rssi = entry.lRssi;
    WifiBss {
        ssid: ssid_to_string(&entry.dot11Ssid),
        bssid: mac_to_string(&entry.dot11Bssid),
        rssi_dbm: rssi,
        frequency_mhz,
        band: frequency_to_band(frequency_mhz),
        channel: frequency_to_channel(frequency_mhz),
        width_mhz,
        standard,
        security: String::new(),
        hidden: entry.dot11Ssid.uSSIDLength == 0,
        link_speed_kbps: None,
    }
}

impl IeSummary {
    fn into_width_standard(self) -> (u32, String) {
        (self.width_mhz, self.standard)
    }
}

unsafe fn open_wlan() -> Option<WlanHandle> {
    let mut negotiated: u32 = 0;
    let mut handle = HANDLE::default();
    let result = unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) };
    if result != 0 {
        return None;
    }
    Some(WlanHandle(handle))
}

unsafe fn interface_guids(list: *const WLAN_INTERFACE_INFO_LIST) -> Vec<windows::core::GUID> {
    if list.is_null() {
        return Vec::new();
    }
    unsafe {
        let count = (*list).dwNumberOfItems as usize;
        let pointer = (*list).InterfaceInfo.as_ptr();
        (0..count)
            .map(|index| (*pointer.add(index)).InterfaceGuid)
            .collect()
    }
}

unsafe fn current_connection(
    handle: &WlanHandle,
    guid: &windows::core::GUID,
) -> Option<WLAN_CONNECTION_ATTRIBUTES> {
    let mut size: u32 = 0;
    let mut data: *mut c_void = std::ptr::null_mut();
    let result = unsafe {
        WlanQueryInterface(
            handle.0,
            guid,
            wlan_intf_opcode_current_connection,
            None,
            &mut size,
            &mut data,
            None,
        )
    };
    if result != 0
        || data.is_null()
        || (size as usize) < std::mem::size_of::<WLAN_CONNECTION_ATTRIBUTES>()
    {
        if !data.is_null() {
            unsafe { WlanFreeMemory(data) };
        }
        return None;
    }
    let attributes = unsafe { *(data as *const WLAN_CONNECTION_ATTRIBUTES) };
    unsafe { WlanFreeMemory(data) };
    Some(attributes)
}

/// 采集 WiFi（扫描 + 当前 AP）。
pub fn wifi_snapshot() -> WifiSnapshot {
    unsafe { wifi_snapshot_inner() }
}

unsafe fn wifi_snapshot_inner() -> WifiSnapshot {
    let Some(handle) = (unsafe { open_wlan() }) else {
        return WifiSnapshot::no_hardware();
    };
    let mut interface_list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    let result = unsafe { WlanEnumInterfaces(handle.0, None, &mut interface_list) };
    if result != 0 {
        return WifiSnapshot::no_hardware();
    }
    let guids = unsafe { interface_guids(interface_list) };
    if !interface_list.is_null() {
        unsafe { WlanFreeMemory(interface_list as *const c_void) };
    }
    if guids.is_empty() {
        return WifiSnapshot::no_hardware();
    }

    let mut current: Option<WifiCurrent> = None;
    let mut scan_status = "ok";
    let mut scan: Vec<WifiBss> = Vec::new();

    for guid in &guids {
        let mut bss_list: *mut WLAN_BSS_LIST = std::ptr::null_mut();
        let bss_result = unsafe {
            WlanGetNetworkBssList(
                handle.0,
                guid,
                None,
                dot11_BSS_type_any,
                false,
                None,
                &mut bss_list,
            )
        };
        if bss_result == ERROR_ACCESS_DENIED {
            scan_status = "denied";
            if current.is_none() {
                current = unsafe { current_from(&handle, guid, &[]) };
            }
            continue;
        }
        if bss_result != 0 || bss_list.is_null() {
            continue;
        }
        let entries = unsafe { bss_entries(bss_list) };
        let wifi_entries: Vec<WifiBss> = entries.iter().map(bss_to_wifi).collect();
        if current.is_none() {
            current = unsafe { current_from(&handle, guid, &wifi_entries) };
        }
        scan.extend(wifi_entries);
        unsafe { WlanFreeMemory(bss_list as *const c_void) };
    }

    scan.sort_by_key(|entry| std::cmp::Reverse(entry.rssi_dbm));
    WifiSnapshot {
        scan_status: scan_status.to_string(),
        current,
        scan,
    }
}

unsafe fn current_from(
    handle: &WlanHandle,
    guid: &windows::core::GUID,
    entries: &[WifiBss],
) -> Option<WifiCurrent> {
    let attributes = unsafe { current_connection(handle, guid) }?;
    if attributes.isState.0 != 1 {
        return None;
    }
    let association = attributes.wlanAssociationAttributes;
    let ssid = ssid_to_string(&association.dot11Ssid);
    let bssid = mac_to_string(&association.dot11Bssid);
    let matching = entries
        .iter()
        .find(|entry| entry.bssid.eq_ignore_ascii_case(&bssid));
    let signal_quality = association.wlanSignalQuality.min(100) as i32;
    let rssi = signal_quality / 2 - 100;
    let frequency_mhz = matching.map(|entry| entry.frequency_mhz).unwrap_or(0);
    let security = security_label(
        attributes.wlanSecurityAttributes.dot11AuthAlgorithm.0,
        attributes.wlanSecurityAttributes.dot11CipherAlgorithm.0,
        attributes.wlanSecurityAttributes.bOneXEnabled.as_bool(),
        attributes.wlanSecurityAttributes.bSecurityEnabled.as_bool(),
    );
    Some(WifiCurrent {
        ssid,
        bssid,
        rssi_dbm: rssi,
        frequency_mhz,
        channel: if frequency_mhz == 0 {
            0
        } else {
            frequency_to_channel(frequency_mhz)
        },
        width_mhz: matching.map(|entry| entry.width_mhz).unwrap_or(20),
        standard: matching
            .map(|entry| entry.standard.clone())
            .unwrap_or_else(|| "11n".to_string()),
        security,
        link_speed_kbps: Some(u64::from(association.ulTxRate)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_frequency_band_channel() {
        assert_eq!(frequency_to_band(2412), "2.4G");
        assert_eq!(frequency_to_band(5745), "5G");
        assert_eq!(frequency_to_band(6115), "6G");
        assert_eq!(frequency_to_channel(2412), 1);
        assert_eq!(frequency_to_channel(5745), 149);
    }

    #[test]
    fn parses_ht_vht_ie_width() {
        // HT Capabilities (id 45, len 26) with secondary channel offset = 1 (40MHz)
        let mut ie = vec![45u8, 26u8];
        ie.extend_from_slice(&[0x1e, 0x00, 0x00, 0x00, 0x00, 0x00]);
        ie.extend_from_slice(&[0u8; 20]);
        let summary = parse_ies(&ie);
        assert_eq!(summary.width_mhz, 40);
        assert_eq!(summary.standard, "11n");

        // VHT Operation (id 192, len 5) width = 80MHz
        let vht = vec![
            191u8, 12u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 192, 5, 1, 42, 0, 0, 0,
        ];
        let summary = parse_ies(&vht);
        assert_eq!(summary.width_mhz, 80);
        assert_eq!(summary.standard, "11ac");
    }

    #[test]
    fn maps_security_labels() {
        assert_eq!(security_label(1, 0, false, false), "Open");
        assert_eq!(security_label(6, 4, true, true), "WPA2-Enterprise");
        assert_eq!(security_label(7, 4, false, true), "WPA2-Personal");
        assert_eq!(security_label(8, 8, false, true), "WPA3-Personal");
    }

    #[test]
    fn wifi_snapshot_is_contract_shaped() {
        let snapshot = wifi_snapshot();
        assert!(["ok", "denied", "no_hardware"].contains(&snapshot.scan_status.as_str()));
        if let Some(current) = &snapshot.current {
            assert!(!current.bssid.is_empty());
        }
    }
}
