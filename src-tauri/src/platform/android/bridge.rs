//! Android 采集桥的 Rust 侧封装（T21）。
//!
//! 与 Kotlin 插件（`cn.edu.sdu.netscanner.sensors.AndroidSensorsPlugin`）的命令返回
//! 结构一一对应；字段与平台层结构体同名（snake_case），因此大多可直接反序列化。
//! 所有调用都通过 `tauri-plugin-android-sensors` 的全局 PluginHandle 完成，
//! **不得在 Android 主线程调用**（平台层方法均在 tokio 工作线程/阻塞任务中执行）。

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

use super::super::{
    AdapterSnapshot, DohInfo, LocationFix, ProxyInfo, RouteSnapshot, SystemSnapshot,
};

/// 连通性采集结果（适配器 + 路由 + 代理 + Private DNS）。
#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct ConnectivityPayload {
    /// 网卡列表。
    #[serde(default)]
    pub adapters: Vec<AdapterSnapshot>,
    /// 路由表。
    #[serde(default)]
    pub routes: Vec<RouteSnapshot>,
    /// 代理配置（未启用为 None）。
    #[serde(default)]
    pub proxy: Option<ProxyInfo>,
    /// Private DNS（DoH 提示）。
    #[serde(default)]
    pub private_dns: Option<DohInfo>,
}

/// 定位采集结果（异步命令）。
#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct LocationPayload {
    /// 是否拿到定位。
    #[serde(default)]
    pub available: bool,
    /// 定位值（available 时存在）。
    #[serde(default)]
    pub fix: Option<LocationFix>,
    /// 不可用原因：denied / disabled / timeout / no_hardware。
    #[serde(default)]
    pub reason: Option<String>,
}

/// CellInfo 采集结果（原始字段，未建模为强类型避免 ROM 差异导致解析失败）。
#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct CellPayload {
    /// 小区列表（原始 JSON 字段）。
    #[serde(default)]
    pub cells: Vec<Value>,
}

/// 调用 Kotlin 命令；桥未注册时给出可读错误。
fn call<T: DeserializeOwned>(method: &str, payload: Value) -> Result<T, String> {
    if !tauri_plugin_android_sensors::is_available() {
        return Err("Android 采集插件未注册".to_string());
    }
    tauri_plugin_android_sensors::call::<T>(method, payload).map_err(|err| err.to_string())
}

/// 网卡/路由/代理/private DNS。
pub(super) fn connectivity() -> Result<ConnectivityPayload, String> {
    call("connectivity", Value::Object(Default::default()))
}

/// WiFi 扫描与当前 AP。
pub(super) fn wifi() -> Result<super::super::WifiSnapshot, String> {
    call("wifiSnapshot", Value::Object(Default::default()))
}

/// 系统信息快照。
pub(super) fn system() -> Result<SystemSnapshot, String> {
    call("systemSnapshot", Value::Object(Default::default()))
}

/// 系统定位（一次前台定位，最多 6s；权限/服务不可用时 available=false）。
pub(super) fn location() -> Result<LocationPayload, String> {
    call("locationFix", Value::Object(Default::default()))
}

/// CellInfo 原始数据。
pub(super) fn cell_info() -> Result<CellPayload, String> {
    call("cellInfo", Value::Object(Default::default()))
}

/// 跳转系统设置页（Intent API；修复项「去设置中修改」引导）。
pub(super) fn open_settings(target: &str) -> Result<(), String> {
    let payload = serde_json::json!({ "target": target });
    let _: Value = call("openSettings", payload)?;
    Ok(())
}
