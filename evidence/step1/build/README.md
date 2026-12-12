# Windows 构建产物证据（T19 部分）

| 项 | 值 |
|---|---|
| win11 变体 zip | sdu-net-scanner-v0.1.0-win11-x64.zip |
| zip 字节 | 3967098 |
| zip SHA-256 | 65b35d157b505a8b19c9957292d083a3987b16a3b1c438cae3bb11fb2e6422cb |
| exe 字节 | 10682368 |
| exe 启动冒烟 | 进程启动 8s 后存活=True；MainWindowTitle=SDU 网络诊断工具 |

## win10 变体（D41）
- **未构建**：固定版 WebView2 运行时需从 Microsoft 固定版下载页交互获取；官方 fwlink(2126014) 实际返回 HTML 页面，无法在脚本内可靠取得 cab。
- 打包脚本已支持 -WebView2RuntimeDir <dir>：构建机/运维放置固定版运行时目录后可一键产出 win10 变体（脚本会写 webview2/ 目录 + 启动-Win10.cmd）。
- 本机无 Win10 环境（D41），即使产出也无法实机验证；Step 1 如实标注 UNVERIFIED，后续在 Step 3/运维补齐。

## 复跑
pwsh scripts/package-win.ps1 -Variant win11
pwsh scripts/package-win.ps1 -Variant win10 -WebView2RuntimeDir <fixed-runtime-dir>

