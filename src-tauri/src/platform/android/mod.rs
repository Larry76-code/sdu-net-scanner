//! Android 平台适配占位。
//!
//! 具体能力（WifiManager / LocationManager / TelephonyManager / ConnectivityManager
//! 的 Kotlin 插件与 JNI 桥）由 T21 在 `platform/android` 子模块中实现；
//! T02 仅返回平台名占位。

/// Android 平台实现（能力探测占位）。
pub(crate) struct AndroidPlatform;

impl super::Platform for AndroidPlatform {
    fn name(&self) -> &'static str {
        "android"
    }
}
