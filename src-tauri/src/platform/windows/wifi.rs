//! Windows WiFi 采集：WLAN API（WlanOpenHandle/EnumInterfaces/GetAvailableNetworkList/
//! GetNetworkBssList/QueryInterface）+ BSS IE 解析（HT/VHT/HE/EHT -> 带宽/标准）。

use std::collections::HashSet;
use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_any, wlan_intf_opcode_current_connection, WlanCloseHandle, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetNetworkBssList, WlanOpenHandle, WlanQueryInterface, WlanScan,
    WLAN_BSS_ENTRY, WLAN_BSS_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};

use super::super::{WifiBss, WifiCurrent, WifiSnapshot};

const ERROR_ACCESS_DENIED: u32 = 5;

/// WlanScan 触发后等待缓存刷新的时间（T33：新增扫描需给驱动/系统留出时间）。
const SCAN_SETTLE_DELAY: Duration = Duration::from_millis(2_500);
/// 首轮合并后 BSS 条目少于此值时重试一次扫描（最多新增约 5s）。
const MIN_SCAN_ENTRIES: usize = 3;
/// 扫描列表上限（报告侧仍按 BR-16 裁剪到 50 条）。
const MAX_SCAN_ENTRIES: usize = 64;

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

/// 合并多接口扫描结果（T33 纯函数）：
///
/// - 按 BSSID 去重（大小写不敏感，保留先出现的条目）；
/// - 当前连接 AP 不在列表时补入（与列表同形）；
/// - 按 RSSI 降序排序；
/// - 最多保留 MAX_SCAN_ENTRIES 条。
pub fn merge_scan_results(
    mut entries: Vec<WifiBss>,
    current: Option<&WifiCurrent>,
) -> Vec<WifiBss> {
    let mut seen: HashSet<String> = HashSet::new();
    entries.retain(|entry| seen.insert(entry.bssid.to_ascii_uppercase()));
    if let Some(current) = current {
        let bssid = current.bssid.trim();
        if !bssid.is_empty()
            && !entries
                .iter()
                .any(|entry| entry.bssid.eq_ignore_ascii_case(bssid))
        {
            entries.push(WifiBss {
                ssid: current.ssid.clone(),
                bssid: bssid.to_string(),
                rssi_dbm: current.rssi_dbm,
                frequency_mhz: current.frequency_mhz,
                band: if current.frequency_mhz == 0 {
                    String::new()
                } else {
                    frequency_to_band(current.frequency_mhz)
                },
                channel: current.channel,
                width_mhz: current.width_mhz,
                standard: current.standard.clone(),
                security: current.security.clone(),
                hidden: current.ssid.is_empty(),
                link_speed_kbps: current.link_speed_kbps,
            });
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.rssi_dbm));
    entries.truncate(MAX_SCAN_ENTRIES);
    entries
}

/// 触发所有接口的扫描；返回（是否有权限拒绝, 是否全部接口均被拒）。
unsafe fn trigger_scans(handle: &WlanHandle, guids: &[windows::core::GUID]) -> (bool, bool) {
    let mut denied = false;
    let mut denied_count = 0usize;
    for guid in guids {
        let result = unsafe { WlanScan(handle.0, guid, None, None, None) };
        if result == ERROR_ACCESS_DENIED {
            denied = true;
            denied_count += 1;
        }
    }
    (denied, denied_count == guids.len() && !guids.is_empty())
}

/// 查询所有接口的 BSS 缓存（同时尽力读取当前连接 AP；ACCESS_DENIED 保留 denied 降级）。
unsafe fn query_bss_lists(
    handle: &WlanHandle,
    guids: &[windows::core::GUID],
    current: &mut Option<WifiCurrent>,
) -> (Vec<WifiBss>, bool) {
    let mut denied = false;
    let mut entries: Vec<WifiBss> = Vec::new();
    for guid in guids {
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
            denied = true;
            if current.is_none() {
                *current = unsafe { current_from(handle, guid, &[]) };
            }
            continue;
        }
        if bss_result != 0 || bss_list.is_null() {
            continue;
        }
        let wifi_entries: Vec<WifiBss> = unsafe { bss_entries(bss_list) }
            .iter()
            .map(bss_to_wifi)
            .collect();
        if current.is_none() {
            *current = unsafe { current_from(handle, guid, &wifi_entries) };
        }
        entries.extend(wifi_entries);
        unsafe { WlanFreeMemory(bss_list as *const c_void) };
    }
    (entries, denied)
}

/// 采集 WiFi（主动扫描 + 当前 AP）。
///
/// T33：先对所有接口 WlanScan 触发新扫描，等待 ~2.5s 再读 BSS 缓存；
/// 若合并条目 <3 且未被拒权限，再重试一次（新增耗时 ≤ ~5s）。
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
    let (mut denied, all_denied) = unsafe { trigger_scans(&handle, &guids) };
    // 定位权限被拒时扫描不会产生新数据：跳过等待，保持 A06 的快速降级路径。
    if !all_denied {
        std::thread::sleep(SCAN_SETTLE_DELAY);
    }
    let (mut entries, query_denied) = unsafe { query_bss_lists(&handle, &guids, &mut current) };
    denied |= query_denied;

    if entries.len() < MIN_SCAN_ENTRIES && !denied {
        // 缓存可能仍只有当前 AP：再触发一轮扫描并等待后重查。
        let (retry_denied, retry_all_denied) = unsafe { trigger_scans(&handle, &guids) };
        denied |= retry_denied;
        if !retry_all_denied {
            std::thread::sleep(SCAN_SETTLE_DELAY);
        }
        let (mut retried, retry_query_denied) =
            unsafe { query_bss_lists(&handle, &guids, &mut current) };
        denied |= retry_query_denied;
        entries.append(&mut retried);
    }

    let scan = merge_scan_results(entries, current.as_ref());
    WifiSnapshot {
        scan_status: if denied { "denied" } else { "ok" }.to_string(),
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

    fn test_bss(bssid: &str, rssi: i32) -> WifiBss {
        WifiBss {
            ssid: "sdu_net".to_string(),
            bssid: bssid.to_string(),
            rssi_dbm: rssi,
            frequency_mhz: 5745,
            band: "5G".to_string(),
            channel: 149,
            width_mhz: 80,
            standard: "11ax".to_string(),
            security: "WPA2-Enterprise".to_string(),
            hidden: false,
            link_speed_kbps: None,
        }
    }

    fn test_current(bssid: &str, rssi: i32) -> WifiCurrent {
        WifiCurrent {
            ssid: "sdu_net".to_string(),
            bssid: bssid.to_string(),
            rssi_dbm: rssi,
            frequency_mhz: 5745,
            channel: 149,
            width_mhz: 80,
            standard: "11ax".to_string(),
            security: "WPA2-Enterprise".to_string(),
            link_speed_kbps: Some(866_700),
        }
    }

    #[test]
    fn merge_scan_dedupes_bssid_case_insensitively() {
        // T33：多接口合并时同一 BSSID 只保留一条（大小写不敏感）。
        let entries = vec![
            test_bss("AA:BB:CC:DD:EE:01", -50),
            test_bss("aa:bb:cc:dd:ee:01", -60),
            test_bss("AA:BB:CC:DD:EE:02", -70),
        ];
        let merged = merge_scan_results(entries, None);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].bssid, "AA:BB:CC:DD:EE:01");
        assert_eq!(merged[0].rssi_dbm, -50, "保留先出现的条目");
        assert_eq!(merged[1].bssid, "AA:BB:CC:DD:EE:02");
    }

    #[test]
    fn merge_scan_adds_current_ap_when_missing() {
        // T33：缓存里只有周边 AP 时，当前连接 AP 必须补进列表。
        let entries = vec![test_bss("AA:BB:CC:DD:EE:01", -70)];
        let current = test_current("11:22:33:44:55:66", -40);
        let merged = merge_scan_results(entries, Some(&current));
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].bssid, "11:22:33:44:55:66", "按 RSSI 降序应在最前");
        assert_eq!(merged[0].ssid, "sdu_net");
        assert_eq!(merged[0].rssi_dbm, -40);
        assert_eq!(merged[0].band, "5G");
    }

    #[test]
    fn merge_scan_does_not_duplicate_current_ap() {
        let entries = vec![test_bss("11:22:33:44:55:66", -40)];
        let current = test_current("11:22:33:44:55:66", -40);
        let merged = merge_scan_results(entries, Some(&current));
        assert_eq!(merged.len(), 1);
    }

    #[test]
    fn merge_scan_sorts_by_rssi_descending() {
        let entries = vec![
            test_bss("AA:BB:CC:DD:EE:01", -80),
            test_bss("AA:BB:CC:DD:EE:02", -45),
            test_bss("AA:BB:CC:DD:EE:03", -60),
        ];
        let merged = merge_scan_results(entries, None);
        let rssi: Vec<i32> = merged.iter().map(|entry| entry.rssi_dbm).collect();
        assert_eq!(rssi, vec![-45, -60, -80]);
    }

    #[test]
    fn merge_scan_empty_is_safe() {
        assert!(merge_scan_results(Vec::new(), None).is_empty());
        let current = test_current("11:22:33:44:55:66", -40);
        assert_eq!(merge_scan_results(Vec::new(), Some(&current)).len(), 1);
    }

    #[test]
    fn merge_scan_caps_entries_at_64() {
        let entries: Vec<WifiBss> = (0..100)
            .map(|index| {
                test_bss(
                    &format!("AA:BB:CC:DD:{:02X}:{:02X}", index / 256, index % 256),
                    -index,
                )
            })
            .collect();
        let merged = merge_scan_results(entries, None);
        assert_eq!(merged.len(), MAX_SCAN_ENTRIES);
    }

    #[test]
    #[ignore = "真机 WiFi 扫描证据（T33 手工执行）"]
    fn collects_real_wifi_scan() {
        let started = std::time::Instant::now();
        let snapshot = wifi_snapshot();
        let elapsed_ms = started.elapsed().as_millis();
        println!(
            "{}",
            serde_json::json!({
                "scan_status": snapshot.scan_status,
                "scan_len": snapshot.scan.len(),
                "elapsed_ms": elapsed_ms,
                "current": snapshot.current.as_ref().map(|current| current.bssid.clone()),
                "ssids": snapshot.scan.iter().map(|entry| entry.ssid.clone()).collect::<Vec<_>>(),
            })
        );
        // 环境无 AP 时允许 <2（记录状态即可）；ok 状态至少 2 个 BSS，防止缓存单条回归。
        assert!(
            snapshot.scan_status != "ok" || snapshot.scan.len() >= 2,
            "WiFi 扫描结果为 ok 但只有 {} 个 BSS（T33 回归）",
            snapshot.scan.len()
        );
    }
}
