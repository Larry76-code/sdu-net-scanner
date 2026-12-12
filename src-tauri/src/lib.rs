//! SDU 网络诊断工具 Rust 核心（Tauri 2 应用入口）。
//!
//! Step 1 T02 仅提供可编译、可测试的应用骨架、占位 IPC 命令与平台抽象；
//! 配置/采集/探测/修复/上传等能力由后续任务按模块边界填充。

pub mod collect;
pub mod config;
pub mod fix;
pub mod log;
pub mod platform;
pub mod probe;
pub mod report;
pub mod upload;
pub mod version;
pub mod workflow;

use serde::{Deserialize, Serialize};

/// tracing 过滤器环境变量名（缺省为 info 级别）。
pub const LOG_ENV_VAR: &str = "SDU_NET_SCANNER_LOG";

/// `app_info` 命令返回的应用运行信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    /// 应用名（Cargo 包名）。
    pub name: String,
    /// 应用版本（Cargo 包版本）。
    pub version: String,
    /// 当前平台标识（见 platform::current）。
    pub platform: String,
}

/// 占位 IPC 命令：前端启动时读取应用名 / 版本 / 平台。
///
/// 注：Tauri 2 命令函数保持私有（`pub` 会在 crate 根触发
/// `#[macro_export]` 与 `pub use` 同名冲突），测试通过父模块直接调用。
#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        name: env!("CARGO_PKG_NAME").to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: platform::current().name().to_string(),
    }
}

/// 初始化 tracing 日志（级别由 `SDU_NET_SCANNER_LOG` 控制，缺省 info）。
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_env(LOG_ENV_VAR)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// 构建并运行 Tauri 应用。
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
        .invoke_handler(tauri::generate_handler![app_info])
        .run(tauri::generate_context!())
        .expect("Tauri 应用启动失败");
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn app_info_reports_cargo_metadata_and_platform() {
        let info = app_info();
        assert_eq!(info.name, env!("CARGO_PKG_NAME"));
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.platform, platform::current().name());
        assert!(!info.platform.is_empty());
    }

    proptest! {
        #[test]
        fn app_info_json_roundtrip(
            name in "[a-zA-Z0-9 _-]{1,32}",
            version in "[0-9]{1,3}[.][0-9]{1,3}[.][0-9]{1,3}",
        ) {
            let info = AppInfo {
                name,
                version,
                platform: "windows".to_string(),
            };
            let json = serde_json::to_string(&info).expect("序列化 AppInfo 必须成功");
            let decoded: AppInfo =
                serde_json::from_str(&json).expect("反序列化 AppInfo 必须成功");
            prop_assert_eq!(info, decoded);
        }
    }

    #[test]
    fn platform_available_from_tokio_runtime() {
        let name = tokio_test::block_on(async { platform::current().name() });
        assert_eq!(name, platform::current().name());
    }
}
