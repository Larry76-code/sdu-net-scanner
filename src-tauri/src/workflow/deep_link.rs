//! 深链 / 单实例协议接线（T19；architecture §8.4、BR-27 / BR-25）。
//!
//! - 首次运行写 HKCU 协议注册（平台层实现；免管理员，失败只降级不阻塞启动）；
//! - 单实例回调收到第二次启动的 argv：提取 sdunetscanner:// URL，转发到与
//!   deep-link on_open_url 相同的处理路径（config_import_preview -> 入队 -> emit import_pending）；
//! - 日志只记 scheme+host（脱敏），不记录导入码等 URL 原文；解析失败只记错误码。

use std::path::Path;

use tauri::AppHandle;

/// 自定义 URL 协议（与 tauri.conf.json 的 plugins.deep-link.desktop.schemes 一致）。
pub const SCHEME: &str = "sdunetscanner";

/// 生成协议注册命令（"<exe 绝对路径>" "%1"；注册表写入由平台层完成）。
pub fn registry_command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

/// 参数扫描结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanResult {
    /// 没有深链参数。
    None,
    /// 找到合法深链（保留原始文本，避免 URL 规范化改变导入码）。
    Valid {
        /// 解析后的 URL（日志脱敏用）。
        url: url::Url,
        /// 原始参数文本（交给导入处理）。
        raw: String,
    },
    /// 出现 sdunetscanner:// 前缀但解析失败。
    Invalid,
}

/// 从进程参数中提取深链（忽略可执行路径与其它参数）。
pub fn scan_deep_link_args(args: &[String]) -> ScanResult {
    let mut invalid = false;
    for arg in args {
        let trimmed = arg.trim().trim_matches('"');
        let Some(rest) = trimmed
            .get(..SCHEME.len())
            .filter(|prefix| prefix.eq_ignore_ascii_case(SCHEME))
            .map(|_| &trimmed[SCHEME.len()..])
        else {
            continue;
        };
        if !rest.starts_with("://") {
            continue;
        }
        match url::Url::parse(trimmed) {
            Ok(url) if url.scheme().eq_ignore_ascii_case(SCHEME) => {
                return ScanResult::Valid {
                    url,
                    raw: trimmed.to_string(),
                };
            }
            _ => invalid = true,
        }
    }
    if invalid {
        ScanResult::Invalid
    } else {
        ScanResult::None
    }
}

/// 日志脱敏：只保留 scheme+host，去掉 path/query（避免泄露导入码）。
pub fn mask_url(url: &url::Url) -> String {
    match url.host_str() {
        Some(host) if !host.is_empty() => format!("{}://{}/***", url.scheme(), host),
        _ => format!("{}://***", url.scheme()),
    }
}

/// 首次运行注册 URL 协议；失败/被拦截只记日志并降级（不阻塞启动、不 panic）。
pub fn ensure_protocol_registered() {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            tracing::warn!(
                reason = %err,
                "获取当前 exe 路径失败，跳过 URL 协议注册（降级为剪贴板导入）"
            );
            return;
        }
    };
    let command = registry_command(&exe);
    match crate::platform::current().register_url_protocol(SCHEME, &command) {
        Ok(true) => {
            tracing::info!(scheme = SCHEME, "已写入 HKCU URL 协议注册（首次运行）");
            let _ = crate::log::write_event("info", "protocol", &[("result", "registered")]);
        }
        Ok(false) => tracing::debug!(scheme = SCHEME, "URL 协议已注册且一致，跳过"),
        Err(err) => {
            tracing::warn!(
                scheme = SCHEME,
                reason = %err,
                "URL 协议注册失败，已降级为剪贴板导入"
            );
            let _ = crate::log::write_event("warn", "protocol", &[("result", "failed")]);
        }
    }
}

/// 单实例回调：提取深链并转发到统一导入处理路径（不记录 raw argv）。
pub fn forward_second_instance(app: &AppHandle, argv: &[String]) {
    match scan_deep_link_args(argv) {
        ScanResult::None => {
            tracing::info!(argc = argv.len(), "单实例参数中未找到深链 URL，忽略");
        }
        ScanResult::Invalid => {
            // 只记错误码，不记 URL 原文（可能含导入码）。
            tracing::warn!(
                code = "invalid_deep_link",
                "单实例深链 URL 解析失败，已忽略"
            );
        }
        ScanResult::Valid { url, raw } => {
            tracing::info!(url = %mask_url(&url), "单实例深链转发到导入处理");
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                crate::ipc::handle_deep_link(&handle, raw).await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn scheme_matches_tauri_config() {
        let config = include_str!("../../tauri.conf.json");
        assert!(
            config.contains("\"deep-link\""),
            "tauri.conf.json 缺少 deep-link 插件配置"
        );
        assert!(
            config.contains(&format!("\"{SCHEME}\"")),
            "tauri.conf.json 未声明 {SCHEME} scheme"
        );
    }

    #[test]
    fn builds_quoted_protocol_command() {
        let command = registry_command(Path::new("C:\\Program Files\\SDU\\scanner.exe"));
        assert_eq!(command, "\"C:\\Program Files\\SDU\\scanner.exe\" \"%1\"");
        assert!(command.ends_with("\"%1\""));
    }

    #[test]
    fn scans_deep_link_from_argv_ignoring_other_args() {
        let result = scan_deep_link_args(&args(&[
            "C:\\Apps\\scanner.exe",
            "--some-flag",
            "sdunetscanner://import?code=SECRET&srv=https%3A%2F%2Fnet-tool.test.invalid",
        ]));
        match result {
            ScanResult::Valid { url, raw } => {
                assert_eq!(url.scheme(), SCHEME);
                assert_eq!(url.host_str(), Some("import"));
                assert_eq!(
                    raw,
                    "sdunetscanner://import?code=SECRET&srv=https%3A%2F%2Fnet-tool.test.invalid"
                );
            }
            other => panic!("应识别深链，实际 {other:?}"),
        }
    }

    #[test]
    fn scan_ignores_absent_or_other_schemes() {
        assert_eq!(scan_deep_link_args(&[]), ScanResult::None);
        assert_eq!(
            scan_deep_link_args(&args(&["C:\\app.exe", "--flag", "https://example.com"])),
            ScanResult::None
        );
        assert_eq!(
            scan_deep_link_args(&args(&["sdunetscanner:import?code=x"])),
            ScanResult::None
        );
    }

    #[test]
    fn scan_reports_invalid_url_without_panicking() {
        assert_eq!(
            scan_deep_link_args(&args(&["sdunetscanner://[::1"])),
            ScanResult::Invalid
        );
    }

    #[test]
    fn mask_url_hides_import_code() {
        let url = url::Url::parse(
            "sdunetscanner://import?code=SECRET&srv=https%3A%2F%2Fnet-tool.test.invalid",
        )
        .expect("合法 URL");
        let masked = mask_url(&url);
        assert_eq!(masked, "sdunetscanner://import/***");
        assert!(!masked.contains("SECRET"));
        assert!(!masked.contains("net-tool"));
    }

    #[test]
    fn registry_command_is_absolute_and_quoted() {
        let command = registry_command(Path::new("C:\\a b\\x.exe"));
        assert!(command.contains("C:\\a b\\x.exe"));
        assert!(command.starts_with('"'));
        assert!(command.contains("\"%1\""));
    }
}
