//! 插件构建脚本：向 Tauri 注册 Android 工程路径（Gradle 子项目自动纳入 app 依赖）。
//!
//! 深链 intent-filter 不在本插件注入：tauri.conf.json 的 plugins.deep-link.mobile
//! 由 tauri-plugin-deep-link 的 build.rs 以 AUTO-GENERATED 块写入生成的
//! AndroidManifest.xml（单一来源，避免重复 intent-filter）。

fn main() {
    tauri_plugin::Builder::new(&[])
        .android_path("android")
        .build();
}
