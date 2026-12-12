//! Windows 平台适配占位。
//!
//! 具体能力（网卡 / WiFi / 定位 / 代理 / 时区）由 T13、T16、T17
//! 在 `platform/windows` 子模块中实现；T02 仅返回平台名占位。

/// Windows 平台实现（能力探测占位）。
pub(crate) struct WindowsPlatform;

impl super::Platform for WindowsPlatform {
    fn name(&self) -> &'static str {
        "windows"
    }
}
