//! Windows 平台内部工具：宽字符串、注册表读取、SOCKADDR 转换。

use std::ffi::c_void;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_ROUTINE_FLAGS, REG_SAM_FLAGS,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

use super::super::PlatformError;

/// UTF-8 -> NUL 结尾 UTF-16。
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// PWSTR -> String（空白/空指针返回空串）。
pub unsafe fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { ptr.to_string().unwrap_or_default() }
}

/// PSTR -> String。
pub unsafe fn pstr_to_string(ptr: windows::core::PSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { ptr.to_string().unwrap_or_default() }
}

/// UTF-16 定长数组 -> String（去掉 NUL 之后内容）。
pub fn u16_array_to_string(data: &[u16]) -> String {
    let end = data
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(data.len());
    String::from_utf16_lossy(&data[..end])
}

/// GUID -> "{...}" 字符串（T17 测试/诊断用）。
#[allow(dead_code)]
pub fn guid_to_string(guid: &windows::core::GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7]
    )
}

/// 字符串 -> GUID（接受带/不带花括号）。
pub fn parse_guid(text: &str) -> Option<windows::core::GUID> {
    let trimmed = text.trim().trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5 {
        return None;
    }
    let data1 = u32::from_str_radix(parts[0], 16).ok()?;
    let data2 = u16::from_str_radix(parts[1], 16).ok()?;
    let data3 = u16::from_str_radix(parts[2], 16).ok()?;
    let tail = format!("{}{}", parts[3], parts[4]);
    if tail.len() != 16 {
        return None;
    }
    let mut bytes = [0u8; 8];
    for (index, chunk) in tail.as_bytes().chunks(2).enumerate() {
        bytes[index] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(windows::core::GUID {
        data1,
        data2,
        data3,
        data4: bytes,
    })
}

fn hkey_root(root: &str) -> HKEY {
    if root.eq_ignore_ascii_case("HKCU") {
        HKEY_CURRENT_USER
    } else {
        HKEY_LOCAL_MACHINE
    }
}

/// 读取注册表字符串（root = HKLM/HKCU）。
pub fn reg_read_string(root: &str, subkey: &str, value: &str) -> Option<String> {
    unsafe {
        let subkey_wide = wide(subkey);
        let value_wide = wide(value);
        let mut size: u32 = 0;
        let status = RegGetValueW(
            hkey_root(root),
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
            hkey_root(root),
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

/// 读取注册表 DWORD。
pub fn reg_read_dword(root: &str, subkey: &str, value: &str) -> Option<u32> {
    unsafe {
        let subkey_wide = wide(subkey);
        let value_wide = wide(value);
        let mut data: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegGetValueW(
            hkey_root(root),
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

/// 打开注册表子键（读取权限）。
pub fn reg_open(root: &str, subkey: &str, access: REG_SAM_FLAGS) -> Option<HKEY> {
    unsafe {
        let subkey_wide = wide(subkey);
        let mut key = HKEY::default();
        let status = RegOpenKeyExW(
            hkey_root(root),
            PCWSTR::from_raw(subkey_wide.as_ptr()),
            None,
            access,
            &mut key,
        );
        if status.0 != 0 {
            None
        } else {
            Some(key)
        }
    }
}

/// 枚举子键名。
pub fn reg_enum_subkeys(root: &str, subkey: &str) -> Vec<String> {
    let Some(key) = reg_open(root, subkey, KEY_READ) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    unsafe {
        for index in 0..512u32 {
            let mut buffer = [0u16; 256];
            let mut length = buffer.len() as u32;
            let status = RegEnumKeyExW(
                key,
                index,
                Some(PWSTR::from_raw(buffer.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            );
            if status.0 != 0 {
                break;
            }
            names.push(String::from_utf16_lossy(&buffer[..length as usize]));
        }
        let _ = RegCloseKey(key);
    }
    names
}

/// 写入注册表 DWORD（用户级）。
pub fn reg_write_dword(root: &str, subkey: &str, value: &str, data: u32) -> bool {
    use windows::Win32::System::Registry::{RegSetValueExW, REG_DWORD};
    unsafe {
        let Some(key) = reg_open(root, subkey, KEY_SET_VALUE) else {
            return false;
        };
        let value_wide = wide(value);
        let bytes = data.to_le_bytes();
        let status = RegSetValueExW(
            key,
            PCWSTR::from_raw(value_wide.as_ptr()),
            None,
            REG_DWORD,
            Some(&bytes),
        );
        let _ = RegCloseKey(key);
        status.0 == 0
    }
}

/// 写入注册表字符串（用户级）。
pub fn reg_write_string(root: &str, subkey: &str, value: &str, text: &str) -> bool {
    use windows::Win32::System::Registry::{RegSetValueExW, REG_SZ};
    unsafe {
        let Some(key) = reg_open(root, subkey, KEY_SET_VALUE) else {
            return false;
        };
        let value_wide = wide(value);
        let text_wide = wide(text);
        let bytes: Vec<u8> = text_wide
            .iter()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        let status = RegSetValueExW(
            key,
            PCWSTR::from_raw(value_wide.as_ptr()),
            None,
            REG_SZ,
            Some(&bytes),
        );
        let _ = RegCloseKey(key);
        status.0 == 0
    }
}

/// 打开或创建注册表子键（写权限；父键不存在时逐级创建，用户级 HKCU 免管理员）。
pub fn reg_create(root: &str, subkey: &str) -> Option<HKEY> {
    use windows::Win32::System::Registry::{RegCreateKeyExW, KEY_WRITE, REG_OPTION_NON_VOLATILE};
    unsafe {
        let subkey_wide = wide(subkey);
        let mut key = HKEY::default();
        let status = RegCreateKeyExW(
            hkey_root(root),
            PCWSTR::from_raw(subkey_wide.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if status.0 != 0 {
            None
        } else {
            Some(key)
        }
    }
}

/// 创建（如不存在）并写入注册表字符串；value 为空字符串表示默认值。
pub fn reg_write_string_created(root: &str, subkey: &str, value: &str, text: &str) -> bool {
    use windows::Win32::System::Registry::{RegSetValueExW, REG_SZ};
    let Some(key) = reg_create(root, subkey) else {
        return false;
    };
    let value_wide = wide(value);
    let text_wide = wide(text);
    let bytes: Vec<u8> = text_wide
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    let status = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(value_wide.as_ptr()),
            None,
            REG_SZ,
            Some(&bytes),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    status.0 == 0
}

/// 删除注册表值（用户级）。
#[allow(dead_code)]
pub fn reg_delete_value(root: &str, subkey: &str, value: &str) -> bool {
    use windows::Win32::System::Registry::RegDeleteValueW;
    unsafe {
        let Some(key) = reg_open(root, subkey, KEY_SET_VALUE) else {
            return false;
        };
        let value_wide = wide(value);
        let status = RegDeleteValueW(key, PCWSTR::from_raw(value_wide.as_ptr()));
        let _ = RegCloseKey(key);
        status.0 != 0
    }
}

/// 注册表读取（默认 HKLM 字符串）便捷函数。
pub fn reg_string_hklm(subkey: &str, value: &str) -> Option<String> {
    reg_read_string("HKLM", subkey, value)
}

/// 注册表读取（默认 HKLM DWORD）便捷函数。
pub fn reg_dword_hklm(subkey: &str, value: &str) -> Option<u32> {
    reg_read_dword("HKLM", subkey, value)
}

/// 注册表读取（HKCU DWORD）。
pub fn reg_dword_hkcu(subkey: &str, value: &str) -> Option<u32> {
    reg_read_dword("HKCU", subkey, value)
}

/// 注册表读取（HKCU 字符串）。
pub fn reg_string_hkcu(subkey: &str, value: &str) -> Option<String> {
    reg_read_string("HKCU", subkey, value)
}

/// 错误 => PlatformError。
pub fn failed(message: impl Into<String>) -> PlatformError {
    PlatformError::Failed(message.into())
}

/// 仅作类型引用，避免未使用告警。
pub fn _assert_flags(_: REG_ROUTINE_FLAGS) {}
