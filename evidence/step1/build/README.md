# Windows 构建产物证据（T19 部分）

| 项 | 值 |
|---|---|
| win11 变体 zip | sdu-net-scanner-v0.1.0-win11-x64.zip |
| zip 字节 | 3967098 |
| zip SHA-256 | 65b35d157b505a8b19c9957292d083a3987b16a3b1c438cae3bb11fb2e6422cb |
| exe 字节 | 10682368 |
| exe 启动冒烟 | 进程启动 8s 后存活=True；MainWindowTitle=SDU 网络诊断工具 |

## win10 变体（D41，2026-12-13 本地可行性验证）

- **已构建（本地验证）**：`sdu-net-scanner-v0.1.0-win10-x64.zip`，**553,467,793 B**，SHA-256 `0e65e293f0af2941e4351bfc53f4d9ad9309325599dcc02d3e10ab5882e6c389`。
- 运行时来源：本机 Evergreen WebView2 `159.0.4402.55` 目录副本（**非** Microsoft 官方 Fixed Version 包），通过 `scripts/package-win.ps1 -Variant win10 -WebView2RuntimeDir <dir>` 打包（zip 内含 `webview2/` + `启动-Win10.cmd` 设置 `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`）。
- **Win11 冒烟通过**：启动脚本拉起 app，窗口标题 `SDU 网络诊断工具`，进程存活。
- **限制（如实）**：本机为 Win11，**Win10 真机/VM 仍未验证（UNVERIFIED）**；正式 win10 变体必须使用 Microsoft Fixed Version 运行时（构建机/运维提供），当前副本仅证明 Tauri fixedRuntime 打包路径可用。

## 复跑
pwsh scripts/package-win.ps1 -Variant win11
pwsh scripts/package-win.ps1 -Variant win10 -WebView2RuntimeDir <fixed-runtime-dir>
