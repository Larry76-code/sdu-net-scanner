//! 平台抽象层：唯一按 `target_os` 分派平台实现的边界。
//!
//! Step 1 仅提供能力探测骨架：Windows / Android 返回平台名占位，
//! macOS 按 D35 返回 `Unsupported { reason: "deferred_to_step2" }`，
//! 其它宿主（如本地非 Tauri 目标）返回保守占位。

use serde::Serialize;

/// 平台支持状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformStatus {
    /// 平台实现可用（Step 1 中具体能力随后续任务填充）。
    Supported,
    /// 平台在 Step 1 不实现，给出可审计的原因。
    Unsupported { reason: &'static str },
}

/// 平台能力抽象；后续任务在各平台模块中补充具体方法。
pub trait Platform: Send + Sync {
    /// 平台标识（与 `std::env::consts::OS` 风格一致）。
    fn name(&self) -> &'static str;

    /// 当前构建下该平台的支持状态。
    fn status(&self) -> PlatformStatus {
        PlatformStatus::Supported
    }
}

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "windows", target_os = "android", target_os = "macos")))]
mod unsupported;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
static CURRENT: windows::WindowsPlatform = windows::WindowsPlatform;
#[cfg(target_os = "android")]
static CURRENT: android::AndroidPlatform = android::AndroidPlatform;
#[cfg(target_os = "macos")]
static CURRENT: macos::MacOsPlatform = macos::MacOsPlatform;
#[cfg(not(any(target_os = "windows", target_os = "android", target_os = "macos")))]
static CURRENT: unsupported::UnsupportedPlatform = unsupported::UnsupportedPlatform;

/// 返回当前平台的静态实现。
pub fn current() -> &'static dyn Platform {
    &CURRENT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_platform_has_known_name() {
        let known = ["windows", "android", "macos", "unsupported"];
        assert!(known.contains(&current().name()));
    }

    #[test]
    fn macos_is_deferred_to_step2() {
        // 仅在 macOS 构建上校验 D35 占位；其它宿主不执行。
        #[cfg(target_os = "macos")]
        assert_eq!(
            current().status(),
            PlatformStatus::Unsupported {
                reason: "deferred_to_step2"
            }
        );
    }
}
