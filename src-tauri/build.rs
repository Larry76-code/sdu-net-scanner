fn main() {
    // D40：默认服务地址构建期注入；变更时重新运行构建脚本。
    println!("cargo:rerun-if-env-changed=NET_TOOL_DEFAULT_BASE_URL");
    println!("cargo:rerun-if-env-changed=NET_TOOL_ALLOW_NO_BASE_URL");
    let injected = std::env::var("NET_TOOL_DEFAULT_BASE_URL")
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false);
    let allow_missing = std::env::var("NET_TOOL_ALLOW_NO_BASE_URL")
        .map(|value| value.trim() == "1")
        .unwrap_or(false);
    if !injected && !allow_missing && !cfg!(debug_assertions) {
        panic!(
            "release 构建缺少 NET_TOOL_DEFAULT_BASE_URL（D40）；Step 1 未提供正式域名，请在打包脚本显式设置 NET_TOOL_DEFAULT_BASE_URL 或 NET_TOOL_ALLOW_NO_BASE_URL=1 并记录"
        );
    }
    tauri_build::build()
}
