// 发布构建下隐藏控制台窗口（Tauri 官方模板约定）。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // 提权助手隐藏模式（architecture §7.6）：不加载 UI、不联网，执行白名单 op 后退出。
    // 必须在 Tauri 初始化之前判断，助手进程不创建任何窗口或运行时。
    if sdu_net_scanner_lib::fix::helper::run_if_helper(std::env::args().skip(1)) {
        return;
    }
    sdu_net_scanner_lib::run();
}
