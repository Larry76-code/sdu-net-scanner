// 发布构建下隐藏控制台窗口（Tauri 官方模板约定）。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    sdu_net_scanner_lib::run();
}
