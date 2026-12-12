//! macOS 平台占位（D35：Step 1 整体 deferred to Step 2）。
//!
//! 按 architecture §16.4 保留平台分支，但 **不包含任何 macOS 实现**：
//! 状态固定为 `Unsupported { reason: "deferred_to_step2" }`，
//! 由 Step 2 的 MS1–MS5 接管。

/// macOS 平台占位实现（不会在 Step 1 提供能力）。
pub(crate) struct MacOsPlatform;

impl super::Platform for MacOsPlatform {
    fn name(&self) -> &'static str {
        "macos"
    }

    fn status(&self) -> super::PlatformStatus {
        super::PlatformStatus::Unsupported {
            reason: "deferred_to_step2",
        }
    }
}
