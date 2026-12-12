# Android 构建链路验证（Android PoC 证据）

> 目的：在 M1 并行期提前验证 Tauri 2.13 + Android SDK 37 + NDK 29 + Gradle 9.9.2 的完整构建链路，降低 M3 风险。
> 工作树：`F:\sdu-ticket-system\.wt\scanner\android-poc`（分支 feat/net-tool-scanner-android-poc，基于 T02 脚手架）。

## 1. 结论

- **Android APK 构建链路已打通**：`tauri android init` + `tauri android build --debug --target x86_64` 成功产出 APK（debug universal）。
- 实测基线：**NDK 29.0.13846066**（自动识别）、**Gradle 9.9.2**（wrapper 自动下载）、JAVA_HOME=JBR 25.0.4.1、compileSdk/targetSdk 37、x86_64-linux-android target。
- 产物：`src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`，**139,982,377 bytes**，SHA-256 `5498A6EE617FAF4F26F0F10BC3AB3A6C37AF98BD03CFF97DABB0291918C3ED02`（debug 包偏大，release 会显著减小）。
- Rust 交叉编译成功：`libsdu_net_scanner_lib.so`（x86_64-linux-android）。

## 2. 发现并修复的两个阻塞

| # | 现象 | 根因 | 修复 | 是否需进主线 |
|---|---|---|---|---|
| 1 | Gradle `:app:rustBuildX86_64Debug` 报 `A problem occurred starting process 'command 'npm.bat''` | Tauri android Gradle 插件调用 `npm.bat`，而 Windows Node 安装只有 `npm.cmd`/`npm.ps1`，无 `npm.bat` | 在 PATH 前置 shim 目录，创建 `npm.bat` → `@call "C:\Program Files\nodejs\npm.cmd" %*`（`F:\sdu-ticket-system\.test-tools\shim\npm.bat`） | 否（环境 workaround，写入 M3 构建 runbook；不改全局环境/版本） |
| 2 | `failed to validate library: ... does not include required runtime symbols` | `src-tauri/src/lib.rs` 的 `run()` 缺 `#[cfg_attr(mobile, tauri::mobile_entry_point)]`（Tauri 移动端需要生成 JNI 入口） | 在 PoC 中补上该属性后构建通过 | **是**（必须进主线，M3/T21 前） |

## 3. 复跑命令（PoC）

```powershell
$shim = "F:\sdu-ticket-system\.test-tools\shim"   # 内含 npm.bat shim
$env:PATH = "$shim;$env:PATH"; $env:CI = "true"
cd F:\sdu-ticket-system\.wt\scanner\android-poc
npx tauri android init
npx tauri android build --debug --target x86_64
```

## 4. AVD 运行验证（同一 APK）

| 项 | 结果 |
|---|---|
| 设备 | AVD `Medium_Phone_API_37.0`（WHPX；Android **17** / API 37，abi **x86_64**） |
| 安装 | `adb install -r app-universal-debug.apk` → **Success** |
| 启动 | `monkey -p cn.edu.sdu.netscanner ...` → topResumedActivity = `cn.edu.sdu.netscanner/.MainActivity`，`visible=true` |
| 截图 | `evidence/step1/android/avd-launch.png`（1080x2400，275,167 bytes）——中文向导首屏渲染正常（标题/8 步流程/M3 风格） |
| logcat | 无 panic/FATAL（仅系统 Connectivity 日志）；WebView 与 Tauri 进程正常 |
| 结论 | **Tauri 2.13 Android 运行时链路可用**（构建→安装→启动→渲染）；WiFi/BSSID/CellInfo 真实值仍受 AVD 限制（M3/A20 标 UNVERIFIED） |

## 5. 对 M3（T21/T22）的影响

- T21/T22 直接沿用该链路；**主线必须先补 `mobile_entry_point`**（已在 impl-core 任务说明中要求）。
- AVD 运行验证（安装/启动/截图/logcat）见 `evidence/step1/android/`（随本轮 AVD 验证补充）。
- release 构建（arm64-v8a）在 M3 执行并记录产物 SHA-256；debug universal 仅用于链路验证，不作为交付产物。