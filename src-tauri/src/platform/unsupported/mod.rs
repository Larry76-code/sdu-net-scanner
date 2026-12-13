//! 未覆盖宿主（非 Windows/Android/macOS）的保守占位。
//!
//! 用于本地 `cargo check` 等非目标宿主，保证平台抽象可编译；
//! Step 1 不声明这些宿主可用。

/// 未覆盖宿主占位实现。
pub(crate) struct UnsupportedPlatform;

impl super::Platform for UnsupportedPlatform {
    fn name(&self) -> &'static str {
        "unsupported"
    }

    fn status(&self) -> super::PlatformStatus {
        super::PlatformStatus::Unsupported {
            reason: "unsupported_host",
        }
    }
}
