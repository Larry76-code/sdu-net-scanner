//! SDU 网络诊断工具 Rust 核心（Tauri 2 应用入口）。
//!
//! Step 1 M1：配置导入/验签（T11）、报告/上传（T12）、最小采集/预检（T13）。

pub mod canonical;
pub mod collect;
pub mod config;
pub mod encoding;
pub mod fix;
pub mod http;
// A11/A18：集成测试直接调用命令核心实现（AppState / build_and_upload_report）。
pub mod ipc;
pub mod log;
pub mod platform;
pub mod probe;
pub mod report;
pub mod timeutil;
pub mod upload;
pub mod version;
pub mod workflow;

/// 构建并运行 Tauri 应用。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    crate::log::init_tracing();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        platform = platform::current().name(),
        "SDU 网络诊断工具启动"
    );

    let builder = tauri::Builder::default();

    // T21：Android 平台采集桥（Tauri 2 移动插件；Kotlin 采集 + 运行时权限）。
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_android_sensors::init());

    // 单实例插件仅在桌面端注册（移动端由系统任务栈管理）；该插件不暴露 IPC 权限面。
    // 第二个实例的 argv 可能包含配置链接（含导入码），只提取深链并转发，不记录原文。
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
        workflow::deep_link::forward_second_instance(app, &argv);
    }));

    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        // T19：系统浏览器打开工单链接（仅 https / 配置白名单域，URL 校验在 UI 层）。
        .plugin(tauri_plugin_opener::init())
        .manage(ipc::AppState::new())
        .setup(|app| {
            // T19：首次运行注册自定义 URL 协议（HKCU，免管理员；失败只记日志并降级）。
            workflow::deep_link::ensure_protocol_registered();
            ipc::setup_deep_link(app.handle());
            // A18/B10：启动检测未上传报告并 emit pending_report_found（前端首屏提示续传）。
            ipc::setup_pending_report(app.handle());
            // T21：Android 启动后申请运行时权限（定位/周边 WiFi）并自动读取剪贴板导入配置
            // （D32/BR-28；拒绝时平台层降级并标注 scan_status=denied）。
            #[cfg(target_os = "android")]
            ipc::setup_android(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ipc::app_info,
            ipc::config_current,
            ipc::config_import_preview,
            ipc::config_import_confirm,
            ipc::config_clear,
            ipc::collect_minimal,
            ipc::collect_full,
            ipc::cancel_collect,
            ipc::fix_detect,
            ipc::fix_apply,
            ipc::location_manual_set,
            ipc::set_logging_enabled,
            ipc::logging_enabled,
            ipc::report_build_and_upload,
            ipc::report_export,
            ipc::pending_report_get,
            ipc::pending_report_retry,
            ipc::pending_report_discard,
            ipc::version_check,
        ])
        .run(tauri::generate_context!())
        .expect("Tauri 应用启动失败");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_available_from_tokio_runtime() {
        let name = tokio_test::block_on(async { platform::current().name() });
        assert_eq!(name, platform::current().name());
    }
}
