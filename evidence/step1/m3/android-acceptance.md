# M3 Android 平台实现与 AVD 验收（T21 / T22）

> 工作树：`F:\SDU-Ticket-System\.wt\scanner\m3`（分支 feat/net-tool-scanner-m3，基于集成分支）
> 执行：impl-android；设备：AVD `Medium_Phone_API_37.0`（Android 17 / API 37 / x86_64 / WHPX）
> 构建链路沿用 M3 预验证：SDK 37 / NDK 29.0.13846066 / Gradle wrapper 9.9.2 / JBR 25（evidence/step1/android-poc.md）

## 1. 结论摘要

| # | 验收项 | 结论 | 证据 |
|---|---|---|---|
| T22-1 | x86_64 debug 构建（AVD 验收） | **PASS** | `apk-sha256.txt`、`build.log` |
| T22-1 | aarch64 release 构建（发布候选） | **PASS（unsigned，见偏差 D5）** | `apk-sha256.txt` |
| T22-2 | 安装/启动/截图/logcat 无 panic-FATAL | **PASS** | `avd-01/02/03*.png`、`logcat.txt` |
| T22-3 | 深链唤起（规范 URL） | **PASS** | `avd-09-deeplink-wake.png`、logcat `source="deep_link"` |
| T22-4 | 上传 E2E（adb reverse + 导入 → 采集 → 上传） | **PASS** | 短码 **DIAG-4QA4KX**、`e2e/verify.json`、`android-report.json` |
| T22-5 | 真实 WiFi/BSSID/CellInfo 数值 | **UNVERIFIED（AVD 模拟值，A20 口径）** | `android-collect-full.json` |
| T22-6 | 证据文件齐全 | **PASS** | 本目录 |
| A20 | Android 虚拟机（启动/权限/定位/剪贴板/深链/上传） | **PASS（WiFi/BSSID/CellInfo 真实值 UNVERIFIED）** | 本目录全部截图/日志 |
| A32 | Android 自动读剪贴板 + 确认 | **PASS** | `avd-10-clipboard-import.png` |

- 权限：首次启动弹出系统定位/周边设备权限框，用户允许后 `ACCESS_FINE_LOCATION`、`NEARBY_WIFI_DEVICES` 均 granted（截图 02/03）。
- 定位：系统定位可用（AVD mock GPS 37.421998,-122.084000，accuracy 50dm）。
- CellInfo：AVD 模拟 NR 小区原始字段已上报（mcc 310 / mnc 260 / nci 100500 / tac 8514 / pci 555；值为 AVD 模拟，真实网络 UNVERIFIED）。
- 测速：`speed.status=unreachable`（AVD 无 LibreSpeed 站点），按 B6 降级，不阻塞上传。
- 探测：网关 Tracert `method=icmp`、1 跳到达；campus DNS ICMP 不可达目标回退 TCP（`method=tcp`，loss=100%），符合降级契约。
- 修复：Android `fix_detect` 全部 `needs_privilege=false`；`fix_apply(option_id=guide)` → `result=skipped` 并用 Intent 打开 WiFi 设置页（未修改系统设置）。

## 2. 构建产物（T22-1）

| 变体 | 路径 | 大小 | SHA-256 |
|---|---|---|---|
| x86_64 debug（AVD） | `src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk` | 396,043,413 B | `004DF3710E7701787A18103C8550C7BFC2D3CB564F9135F5E67589E5356CD136` |
| aarch64 release（发布候选） | `src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk` | 11,690,395 B | `3AC4CD500277D1A2B2B24C19F4118120C9FAB984C10D69B1C44CEBE36CCF17DF` |

- debug APK 内含 `lib/x86_64/libsdu_net_scanner_lib.so`；release APK 内含 `lib/arm64-v8a/libsdu_net_scanner_lib.so`（aarch64 发布候选）。
- release 构建使用 `NET_TOOL_ALLOW_NO_BASE_URL=1`（D40：Step 1 未提供正式默认域名，发布时注入 `NET_TOOL_DEFAULT_BASE_URL`）。
- 合并后 AndroidManifest（release）：见 `android-manifest-merged.xml`，含 7 项权限 + `sdunetscanner` 深链 intent-filter。

## 3. T21 实现清单

### 3.1 权限与 Manifest
- Kotlin 插件 `android/src/main/AndroidManifest.xml`：INTERNET / ACCESS_NETWORK_STATE / ACCESS_WIFI_STATE / CHANGE_WIFI_STATE / ACCESS_FINE_LOCATION / ACCESS_COARSE_LOCATION / NEARBY_WIFI_DEVICES；wifi/location 硬件 uses-feature required=false。
- 运行时权限：启动后 ~900ms 由 Rust 调 `requestRuntimePermissions` → 系统权限框；拒绝则采集降级为 `wifi.scan_status=denied`（定位同理返回 reason=denied）。
- Android 17 的 `cmd clipboard` 无实现，A32 通过 WebView Clipboard API（真实系统剪贴板）写入后重启应用验证。

### 3.2 数据采集（Kotlin，`src-tauri/plugins/android-sensors/android/.../sensors/`）
- `WifiCollector`：WifiManager.getScanResults（SSID/BSSID/RSSI/frequency/capabilities/centerFreq/channelWidth/wifiStandard→11a..11be）、当前 AP（WifiInfo：SSID/BSSID/RSSI/linkSpeed/frequency）。
- `LocationCollector`：LocationManager GPS/网络，getCurrentLocation（API 30+，首到即返回，6s 超时回退 lastKnown），坐标整数化 lat_e6/lng_e6/accuracy_dm。
- `TelephonyCollector`：TelephonyManager.getAllCellInfo（NR/LTE/GSM/WCDMA 原始字段 MCC/MNC/TAC/NCI/PCI/ARFCN/RSRP 等；INT_MAX 哨兵值省略）。
- `ConnectivityCollector`：ConnectivityManager/LinkProperties（网卡/IPv4/IPv6/网关/DNS/MTU/路由/ProxyInfo/Private DNS）；MAC 受 Android 限制拿不到（见偏差 D4）。
- `SystemCollector`：Build.*、ActivityManager、StatFs、BatteryManager、DisplayMetrics；物理核数读 `/sys/devices/system/cpu/*/topology`（只读文件，AVD 得 6 核）。

### 3.3 桥接方式（优先方案已打通，无降级）
- **本地 Tauri 2 移动插件** `src-tauri/plugins/android-sensors`（workspace 成员）：
  - Rust `build.rs` 通过 `tauri_plugin::Builder.android_path("android")` 注册 Gradle 子项目，`tauri.settings.gradle` 自动注入（构建日志可见 `:tauri-plugin-android-sensors`）；
  - Rust 侧 `PluginApi::register_android_plugin` 注册 Kotlin 类 `cn.edu.sdu.netscanner.sensors.AndroidSensorsPlugin`，经 `PluginHandle::run_mobile_plugin` 同步调用命令（connectivity/wifiSnapshot/locationFix/cellInfo/systemSnapshot/requestRuntimePermissions/openSettings）；
  - 未使用”前端 JS 转发 → ingest_android_snapshot“兜底方案。

### 3.4 探测引擎 Android 降级（libc，无系统命令）
- `src-tauri/src/platform/android/ping.rs`：优先 ICMP datagram ping socket（`SOCK_DGRAM/IPPROTO_ICMP`，先读 `/proc/sys/net/ipv4/ping_group_range` 判定 gid + 回环自测）→ 不可用则 UDP + `IP_TTL` + `IP_RECVERR` 读错误队列（`MSG_ERRQUEUE`）→ 均不可用则 `method=unavailable`。
- DNS 客户端（probe/dns.rs）与 LibreSpeed 测速（reqwest）跨平台直接复用；Android 无 rustls-platform-verifier 原生组件，HTTP 客户端使用 webpki-roots 内置根证书（`src-tauri/src/http.rs`），避免 TLS 首次校验 panic。
- 实测：AVD `ping_group_range=0 2147483647` → ICMP 可用；Tracert 1 跳到达 10.0.0.1，`method=icmp`。

### 3.5 修复（无提权）
- `fix_detect`：`can_elevate()=false` → `needs_privilege=false`、`options=[{"id":"guide",...}]`（异常项时）。
- `fix_apply(option_id=guide)`：`result=skipped`，经 Intent API 打开对应系统设置页（clock→日期时间；proxy/dns→WiFi 设置），不尝试修改系统设置。证据：`android-fix-detect.json`、`android-fix-apply-guide.json`、logcat `已跳转系统设置页（引导修复）`。

### 3.6 深链
- `tauri.conf.json` 增加 `plugins.deep-link.mobile=[{scheme:["sdunetscanner"]}]`；tauri-plugin-deep-link 的 build.rs 在 Android 构建期把 intent-filter 注入生成的 AndroidManifest（单一来源，见 `android-manifest-merged.xml`）。
- 实测：`adb shell am start -a android.intent.action.VIEW -d "sdunetscanner://import?code=TEST&srv=aHR0cDovLzEyNy4wLjAuMTo1MDk5"` → 应用置前（MainActivity）+ 走统一导入预览路径（logcat `source="deep_link"`）；离线签名配置 `cfg=...` 深链可完成导入确认（`avd-05-deeplink-import.png`）。

### 3.7 剪贴板（D32 / BR-28 / A32）
- 启动后 Rust 用 tauri-plugin-clipboard-manager 读取剪贴板：仅当内容可识别为配置链接/配置/导入码时走 `config_import_preview → emit import_pending`，前端弹导入确认页；用户确认才保存（不自动导入、不记录原文）。
- 实测：写入合法 `cfg` 深链后 force-stop 再启动 → 自动弹导入确认（`avd-10-clipboard-import.png`）。

### 3.8 报告
- `platform="android"`、`arch="x86_64"`（aarch64 构建为 aarch64）；报告分区与 §10.3 契约一致，CellInfo 写入 `location.all_sources=[{"source":"cell","cells":[...]}]`。
- 服务端入库证据：`e2e/verify.json`（upload id=6, report_id=6, platform=android, bytes=3479）+ `android-report.json`。

## 4. AVD 验收执行记录（真实命令与关键输出）

环境：AVD 启动 `emulator.exe -avd Medium_Phone_API_37.0` → `adb wait-for-device`；WiFi 连接模拟 AP `cmd wifi connect-network AndroidWifi open`（wlan0 10.0.2.16）。
宿主机服务：`scripts/m1/m1_server_bootstrap.py --base-url http://127.0.0.1:5099`（工单 ZX-TEST-0001）→ `scripts/m1/m1_server_run.py --port 5099`；设备侧 `adb reverse tcp:5099 tcp:5099`。

1. **安装/启动/权限**：`adb install -r ...app-universal-debug.apk` → Success；`pm clear` → `am start -n cn.edu.sdu.netscanner/.MainActivity`；系统权限框（avd-02）→ 点 “While using the app” → 周边设备 “Allow” → 两项 granted（avd-03）。
2. **深链导入**：`am start -a android.intent.action.VIEW -d "sdunetscanner://import?cfg=<b64url(envelope)>"` → 导入确认页（avd-05）→ 确认导入（当前配置 ZX-TEST-0001）。
3. **采集**：CDP（`scripts/m3/cdp.mjs`，WebView DevTools，仅测试脚本）点击隐私同意 + “开始检测” → 进度 2%→100%（avd-06）→ 结果页（avd-07，见下方数据）。
4. **上传**：点击“上传报告”→ 上传成功 **DIAG-4QA4KX**（avd-08）；服务端 `m1_server_verify.py` 校验通过（platform=android）。
5. **失败兜底**：首次上传时宿主服务未起 → 上传失败并保存 JSON 到 Android 私有目录
   `/data/user/0/cn.edu.sdu.netscanner/files/SDU/NetScanner/exports/sdu-net-scanner-ZX-TEST-0001-20261213-041746.json`（3541 B）；服务恢复后“重试上传”成功（BR-12 + Android 数据目录修复）。
6. **剪贴板**：WebView Clipboard API 写入 `cfg` 链接 → force-stop → 重启 → 自动弹导入确认（avd-10）。
7. **深链唤起（规范 URL）**：`am start ... "sdunetscanner://import?code=TEST&srv=aHR0cDovLzEyNy4wLjAuMTo1MDk5"` → topResumedActivity=cn.edu.sdu.netscanner/.MainActivity（avd-09），logcat `导入预览失败（未落盘） source="deep_link" code=config_server_unsafe`（测试码无效，属预期路径）。
8. **logcat**：`adb logcat -d > logcat.txt`（953,903 B）；扫描 `FATAL EXCEPTION|panicked at|RustStdoutStderr: thread` → **none**。
9. **fix 引导**：CDP `invoke('fix_detect')` → 全项 `needs_privilege=false`；`invoke('fix_apply',{key:'dns',option_id:'guide'})` → `result=skipped`，topResumedActivity=`com.android.settings/.Settings$WifiSettingsActivity`。

## 5. 采集数据样例（android-collect-full.json / android-report.json）

- `wifi.scan_status=ok`；current：SSID=AndroidWifi、BSSID=02:15:B2:00:00:01、RSSI=-50dBm、2437MHz/信道6/20MHz、security=Open、link_speed_kbps=2000；scan=1 条（AVD 模拟 AP）。
- `location.primary`：source=system、lat_e6=37421998、lng_e6=-122084000、accuracy_dm=50（AVD mock GPS）。
- `location.all_sources`：`{"source":"cell","cells":[{"type":"nr","mcc":310,"mnc":260,"nci":100500,"tac":8514,"pci":555,"arfcn":9000,"registered":true}]}`。
- `network.adapters`：eth0（other，10.0.2.15/24，gw 10.0.2.2，DNS 10.0.2.3，MTU 1500）、wlan0（wifi，10.0.2.16，MTU 0）。
- `perf.targets`：campus_dns 10.2.12.153，method=tcp（ICMP 不可达回退），received=0/loss=100%。
- `traceroute`：gateway 10.0.0.1，method=icmp，reached=true，1 跳。
- `system`：device=Google sdk_gphone64_x86_64（phone）、cpu.arch=x86_64、cores 6/6、memory 3911MB、disk 9GB/7GB、os=Android 17（CE2A.260420.051.A2）、vm=true、display=1080x2400@420dpi、language=en-US。
- `speed.status=unreachable`；`precheck.classification=C`（测试配置网关 10.0.0.1 在 AVD 不可达；采集未中止，符合 BR-03 仅 ap_offline 中止）。

## 6. 与契约 / architecture §3.5 的偏差与说明

| # | 偏差 | 原因 / 影响 |
|---|---|---|
| D1 | **ipc.rs collect_full 返回改为契约嵌套形状**（system.device/cpu/battery/os/time/display；network.adapters 字符串 mac、数值 link_speed_kbps、非空 proxy） | 原实现直接序列化内部扁平 `CollectFull`，与 §2A.1/前端类型不一致（Windows 真实采集也会在结果页崩溃，属 M2 潜在集成缺口）。T21/T22 需要 AVD UI 验收，故在 `src-tauri/src/ipc.rs` 增加投影函数 `collect_full_contract` 并加回归测试；Windows/UI 契约行为同步修正，无前端 src 改动。 |
| D2 | `tauri.conf.json` 增加 `plugins.deep-link.mobile` | Android intent-filter 由官方插件 build.rs 注入（单一来源）；不改 gen/android（.gitignore）。 |
| D3 | 新增本地 Tauri 移动插件 crate `src-tauri/plugins/android-sensors` + workspace 成员；`src-tauri/Cargo.toml` 增加依赖；Android 增加 `libc`、`webpki-roots` | 均为 T21 允许的 Android 插件/Rust 依赖改动；非 Android 宿主编译为空实现。 |
| D4 | `network.adapters[].mac` 在 Android 为 `""`（未知） | Android 10+ 第三方应用读不到非自有网卡 MAC（sysfs/Ethernet 均被 SELinux 拒绝）；契约字段为字符串，投影用空串表达未知（报告中原样 null 亦被服务端接受）。 |
| D5 | release APK 为 **unsigned**（app-universal-release-unsigned.apk） | D34：固定 keystore 在发布/打包阶段签名；本轮为发布候选构建验证，签名不作为 T22 验收项。 |
| D6 | `system.gpu` 在 Android 报告中被省略 (`None` skip) / IPC 视图中为空串 | Android 公共 API 无 GPU 型号（需 GL 上下文）；UI 显示 “—”。 |
| D7 | wlan0 `mtu=0` | Android 17 `LinkProperties.mtu` 对非默认 WiFi 网络返回 0；如实上报，不伪造。 |
| D8 | IPv6 Tracert 未实现（`ping_v6_ttl` 返回 None） | architecture §3.2 提到 IPv6 HopLimit；AVD 无全局 IPv6，本次仅实现 v4（任务降级要求以 v4 为主）。报告仅在有全局 IPv6 时尝试 v6。 |
| D9 | `traceroute[].method` 在 Android 可能出现 `unavailable` | 任务要求“均不可用 → method=unavailable 并标注”；契约枚举为 icmp/udp，UI 对未知值有 fallback。本 AVD 实际为 `icmp`。 |
| D10 | 采集阶段 `system.time.skew_sec` 在 IPC 视图恒为 0（报告由 fix 子系统另行记录） | 现有 collect 不做时钟偏差测量，保持字段存在以避免 UI 缺字段。 |
| D11 | CellInfo 会写入 `location.all_sources`（契约 §10.3 已有该形状） | T21 要求上报 CellInfo 原始字段；AVD 为模拟小区，真实值标 UNVERIFIED。 |

## 7. UNVERIFIED（A20 口径）

- **真实 WiFi 扫描/BSSID 数值**：AVD 仅有模拟 AP “AndroidWifi”（BSSID 02:15:B2:00:00:01），真实校园 WiFi 强度/邻区/BSSID 需真机补验。
- **真实 CellInfo**：AVD 无线为模拟 NR 小区（mcc 310/mnc 260…），真实运营商 MCC/MNC/TAC/RSRP 需真机补验。
- **真实定位精度**：AVD mock GPS（Mountain View 坐标）不代表校园位置。
- **aarch64 release 运行**：本机无 arm64 Android 设备/模拟器镜像，release 仅完成构建与产物校验（未安装运行）。
- **签名发布链路**：unsigned 构建，固定 keystore 签名由发布流程执行（D34）。
- **IPv6 Tracert**：未实现/未验证。

## 8. 复跑方式（T22 复现）

```powershell
# 1) 构建（debug x86_64 + release aarch64，写 evidence/step1/m3/{build.log,apk-sha256.txt}）
powershell -ExecutionPolicy Bypass -File scripts/m3/build-android.ps1

# 2) 服务端（宿主机）+ adb reverse
#    bootstrap 见 evidence/step1/m3/e2e/config-envelope.json；server 常驻：
python scripts/m1/m1_server_run.py --server-root <server-worktree> --state evidence/step1/m3/e2e/state.json --port 5099
adb reverse tcp:5099 tcp:5099

# 3) 安装 / 启动 / 权限（截图）
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
adb shell pm clear cn.edu.sdu.netscanner
adb shell am start -n cn.edu.sdu.netscanner/.MainActivity
# 4) 深链（离线签名配置）：
#    node -e "const d=JSON.parse(require('fs').readFileSync('evidence/step1/m3/e2e/config-envelope.json','utf8'));console.log('sdunetscanner://import?cfg='+Buffer.from(JSON.stringify(d.envelope)).toString('base64url'))"
#    adb shell am start -a android.intent.action.VIEW -d "<上一步输出>"
# 5) UI 自动化（WebView DevTools，仅验收脚本）：
adb forward tcp:9223 localabstract:webview_devtools_remote_<app-pid>
node scripts/m3/cdp.mjs --port 9223 "document.body.innerText.slice(0,300)"
# 6) 服务端校验与报告导出：
python scripts/m1/m1_server_verify.py --server-root <server-worktree> --state evidence/step1/m3/e2e/state.json
python scripts/m3/dump-report.py --server-root <server-worktree> --state evidence/step1/m3/e2e/state.json --platform android --out evidence/step1/m3/android-report.json
```

## 9. 证据文件清单

| 文件 | 说明 |
|---|---|
| `build.log` | 构建脚本完整输出（debug x86_64 + release aarch64） |
| `apk-sha256.txt` | 两个 APK 的路径/大小/SHA-256 |
| `android-manifest-merged.xml` | release 合并后 AndroidManifest（权限 + 深链 intent-filter） |
| `avd-01-first-launch.png` | 首屏（启动 splash 首帧） |
| `avd-02-permission.png` | 运行时定位权限弹窗 |
| `avd-03-permission-granted.png` | 权限授予后（定位 + 周边设备 granted） |
| `avd-04-privacy-consent.png` | 隐私与采集范围（知情同意）页 |
| `avd-05-deeplink-import.png` | 深链导入确认页（ZX-TEST-0001） |
| `avd-06-collecting.png` | 采集进度页（9 阶段） |
| `avd-07-result.png` | 结果摘要页（WiFi/链路/网卡/系统/定位） |
| `avd-08-upload-success.png` | 上传成功（DIAG-4QA4KX） |
| `avd-09-deeplink-wake.png` | 规范深链 URL 唤起应用 |
| `avd-10-clipboard-import.png` | 启动自动读剪贴板 → 导入确认（A32） |
| `logcat.txt` | 完整 logcat（无 panic/FATAL） |
| `android-collect-full.json` | Android collect_full 原始返回（契约形状） |
| `android-report.json` | 服务端入库的 Android 报告 JSON |
| `android-fix-detect.json` / `android-fix-apply-guide.json` | 修复检测（needs_privilege=false）/ 引导结果（skipped） |
| `e2e/` | 宿主服务端签发配置、state、server 日志、verify.json |

## 10. 对 M5 / 后续验收的影响

1. A20（Android AVD）可按本记录判 **PASS**；其中“真实 WiFi/BSSID/CellInfo 数值”按 A20 口径标 **UNVERIFIED**，需真机补验（本机无真机/arm64 设备）。
2. A32（自动读剪贴板 + 确认）**PASS**（avd-10）。
3. M5 需注意 `ipc.rs collect_full` 已改为契约嵌套形状（D1）：Windows UI 结果页可正常渲染，建议 M5 回归 T20（tauri-driver）时以新形状校验；服务端报告形状不变。
4. Android 报告字段：`gpu` 省略、`mac` 可能为 null/空串、`mtu` 可能为 0、`fixes[].result=skipped (guide)`；服务端 analyzer 已按宽松 schema 接受（本次 DIAG-4QA4KX 入库成功）。
