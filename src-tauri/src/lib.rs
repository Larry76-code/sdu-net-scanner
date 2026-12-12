//! SDU 网络诊断工具 Rust 核心（Tauri 2 应用入口）。
//!
//! Step 1 M1：配置导入/验签（T11）、报告/上传（T12）、最小采集/预检（T13）。

pub mod canonical;
pub mod collect;
pub mod config;
pub mod encoding;
pub mod fix;
mod ipc;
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

    // 单实例插件仅在桌面端注册（移动端由系统任务栈管理）；该插件不暴露 IPC 权限面。
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|_app, argv, cwd| {
        tracing::info!(?argv, ?cwd, "检测到第二个实例，参数已转发到主实例");
    }));

    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(ipc::AppState::new())
        .setup(|app| {
            ipc::setup_deep_link(app.handle());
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
