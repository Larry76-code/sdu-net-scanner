//! Windows 自定义 URL 协议注册（T19：HKCU，免管理员；architecture §8.4 / BR-27）。
//!
//! 首次运行写入：
//!   HKCU\Software\Classes\sdunetscanner
//!       "URL Protocol" = ""
//!       \shell\open\command（默认值）= "<当前 exe 绝对路径>" "%1"
//!
//! 要求：幂等（已存在且命令一致则跳过）；注册失败/被安全软件拦截只返回错误，
//! 由调用方记日志并降级（不阻塞启动、不 panic）。测试只校验生成的 command 字符串
//! 与注册表路径常量，不触碰真实注册表。

use super::super::PlatformError;
use super::util::{failed, reg_read_string, reg_write_string_created};

/// 协议注册根键（HKCU，免管理员）。
pub const ROOT: &str = "HKCU";
/// 类注册表前缀。
pub const CLASSES_PREFIX: &str = "Software\\Classes";
/// URL Protocol 标记值名。
pub const URL_PROTOCOL_VALUE: &str = "URL Protocol";
/// 打开命令子键后缀。
pub const COMMAND_SUFFIX: &str = "shell\\open\\command";

/// 协议类键（如 software\classes\sdunetscanner）。
pub fn protocol_key(scheme: &str) -> String {
    format!("{CLASSES_PREFIX}\\{scheme}")
}

/// 打开命令键（...\shell\open\command）。
pub fn command_key(scheme: &str) -> String {
    format!("{}\\{COMMAND_SUFFIX}", protocol_key(scheme))
}

/// 是否需要写入（已存在且一致时跳过，幂等）。
pub fn should_write(existing: Option<&str>, expected: &str) -> bool {
    existing != Some(expected)
}

fn valid_scheme(scheme: &str) -> bool {
    let mut chars = scheme.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
}

/// 注册自定义 URL 协议（HKCU，免管理员）；返回 Ok(true)=本次写入、Ok(false)=已存在跳过。
pub fn register_url_protocol(scheme: &str, command: &str) -> Result<bool, PlatformError> {
    if !valid_scheme(scheme) {
        return Err(failed("URL 协议 scheme 非法"));
    }
    if !command.contains("%1") {
        return Err(failed("协议命令缺少 %1 占位符"));
    }
    let command_key = command_key(scheme);
    let existing = reg_read_string(ROOT, &command_key, "");
    if !should_write(existing.as_deref(), command) {
        return Ok(false);
    }
    let class_key = protocol_key(scheme);
    if !reg_write_string_created(ROOT, &class_key, URL_PROTOCOL_VALUE, "") {
        return Err(failed("写入 URL Protocol 失败（可能被安全软件拦截）"));
    }
    if !reg_write_string_created(ROOT, &command_key, "", command) {
        return Err(failed("写入 URL 协议命令失败（可能被安全软件拦截）"));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_path_constants_match_contract() {
        assert_eq!(ROOT, "HKCU");
        assert_eq!(CLASSES_PREFIX, "Software\\Classes");
        assert_eq!(URL_PROTOCOL_VALUE, "URL Protocol");
        assert_eq!(COMMAND_SUFFIX, "shell\\open\\command");
        assert_eq!(
            protocol_key("sdunetscanner"),
            "Software\\Classes\\sdunetscanner"
        );
        assert_eq!(
            command_key("sdunetscanner"),
            "Software\\Classes\\sdunetscanner\\shell\\open\\command"
        );
    }

    #[test]
    fn registration_is_idempotent_by_command_equality() {
        let expected = "\"C:\\Apps\\scanner.exe\" \"%1\"";
        assert!(should_write(None, expected));
        assert!(!should_write(Some(expected), expected));
        assert!(should_write(
            Some("\"C:\\Old\\scanner.exe\" \"%1\""),
            expected
        ));
    }

    #[test]
    fn rejects_invalid_scheme_or_command() {
        assert!(valid_scheme("sdunetscanner"));
        assert!(valid_scheme("sdu-net.scanner+1"));
        assert!(!valid_scheme(""));
        assert!(!valid_scheme("1abc"));
        assert!(!valid_scheme("bad scheme"));
        assert!(!valid_scheme("bad/scheme"));
        // 非法参数必须在写注册表之前拒绝（测试不会触发真实写入/弹窗）。
        assert!(register_url_protocol("bad scheme", "\"C:\\x.exe\" \"%1\"").is_err());
        assert!(register_url_protocol("sdunetscanner", "\"C:\\x.exe\"").is_err());
    }
}
