//! `tauri-plugin-android-sensors`：Android 平台采集桥（Rust <-> Kotlin）。
//!
//! Rust 侧通过 Tauri 2 移动插件机制（`PluginApi::register_android_plugin` +
//! `PluginHandle::run_mobile_plugin`）同步调用 Kotlin 采集命令；Kotlin 侧实现
//! WifiManager / LocationManager / TelephonyManager / ConnectivityManager 采集、
//! 运行时权限申请与系统设置跳转（Intent API，不调用任何系统命令）。
//!
//! 非 Android 宿主（Windows/macOS/Linux 构建、`cargo test`）上插件不注册原生实现，
//! `call` 一律返回 [`BridgeError::Unavailable`]，不影响其它平台。

use serde::de::DeserializeOwned;

/// 插件标识。
pub const PLUGIN_NAME: &str = "android-sensors";

/// Android 侧 Kotlin 插件包名（与 android/build.gradle.kts 的 namespace 一致）。
#[cfg(target_os = "android")]
pub const ANDROID_PLUGIN_IDENTIFIER: &str = "cn.edu.sdu.netscanner.sensors";

/// Android 侧 Kotlin 插件类名。
#[cfg(target_os = "android")]
pub const ANDROID_PLUGIN_CLASS: &str = "AndroidSensorsPlugin";

/// 采集桥错误。
#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    /// 非 Android 宿主或插件尚未初始化。
    #[error("Android 采集桥不可用（非 Android 宿主或插件未初始化）")]
    Unavailable,
    /// Kotlin 命令调用失败。
    #[error("Android 采集桥调用失败: {0}")]
    Invoke(String),
    /// Kotlin 返回值无法解析为期望的结构。
    #[error("Android 采集桥返回数据无法解析: {0}")]
    Decode(String),
}

#[cfg(target_os = "android")]
static HANDLE: std::sync::OnceLock<tauri::plugin::PluginHandle<tauri::Wry>> =
    std::sync::OnceLock::new();

/// 初始化插件（Android 上注册 Kotlin 采集插件；其它宿主为空实现）。
pub fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    #[cfg(target_os = "android")]
    {
        tauri::plugin::Builder::new(PLUGIN_NAME)
            .setup(|_app, api| {
                let handle =
                    api.register_android_plugin(ANDROID_PLUGIN_IDENTIFIER, ANDROID_PLUGIN_CLASS)?;
                // 插件只初始化一次；重复注册时保留首个句柄。
                let _ = HANDLE.set(handle);
                Ok(())
            })
            .build()
    }
    #[cfg(not(target_os = "android"))]
    {
        tauri::plugin::Builder::new(PLUGIN_NAME).build()
    }
}

/// 采集桥是否已就绪（Android 插件注册成功）。
pub fn is_available() -> bool {
    #[cfg(target_os = "android")]
    {
        HANDLE.get().is_some()
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

/// 调用 Kotlin 采集命令并把返回值反序列化为 `T`。
///
/// 注意：`run_mobile_plugin` 会阻塞当前线程直到 Kotlin 侧 resolve/reject，
/// **不得在 Android 主线程调用**（调用点均在 tokio 工作线程/阻塞任务中）。
pub fn call<T: DeserializeOwned>(
    method: &str,
    payload: serde_json::Value,
) -> Result<T, BridgeError> {
    #[cfg(target_os = "android")]
    {
        let handle = HANDLE.get().ok_or(BridgeError::Unavailable)?;
        let value: serde_json::Value = handle
            .run_mobile_plugin(method, payload)
            .map_err(|err| BridgeError::Invoke(err.to_string()))?;
        serde_json::from_value(value).map_err(|err| BridgeError::Decode(err.to_string()))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (method, payload);
        Err(BridgeError::Unavailable)
    }
}
