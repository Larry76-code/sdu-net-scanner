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

/// tracing 过滤器环境变量名（缺省为 info 级别）。
pub const LOG_ENV_VAR: &str = "SDU_NET_SCANNER_LOG";

/// 初始化 tracing 日志（级别由 SDU_NET_SCANNER_LOG 控制，缺省 info）。
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_env(LOG_ENV_VAR)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// 构建并运行 Tauri 应用。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();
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
