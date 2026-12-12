# T20 · Windows tauri-driver UI 端到端自动化

用 **tauri-driver + msedgedriver 驱动真实 Tauri App（WebView2）**，补齐 Step 1 中此前只能人工执行的
UI 视觉验收项：**A22 / A23 / A27 / A31**。不修改 `src/**`、`src-tauri/**`，只写测试基建与证据。

## 1. 覆盖范围

| 验收项                       | 覆盖内容                                                                                                                                                                        | 证据                                                                                                                   |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| **A27** 独立模式             | 首屏「当前未导入工单配置」→ 勾选隐私同意 → 立即检测（不上报）→ 采集进度页（9 阶段/取消入口）→ 结果页 → 导出 JSON → 校验文件落盘 + **报告内容**（adapters/wifi/precheck.status） | `02-standalone.png`、`02b-standalone-result.png`、`02c-standalone-export.png`、`ui-e2e.log`                            |
| **A23** 剪贴板导入           | 「从剪贴板导入」按钮**真实点击**（element click）→ 观测 UI 反馈；WebView2 剪贴板权限/readText 根因探测；JS click 复核降级提示；对照「手动粘贴 + 解析配置」拒绝路径              | `03a-clipboard-no-feedback.png`、`03-clipboard-invalid.png`、`03c-clipboard-manual-paste.png`、`clipboard-diagnosis.*` |
| **A31** 协议失败降级         | 首屏 / 设置页的降级文案（「无法直接打开工具，请复制配置后在工具内点『从剪贴板导入』」）；协议真实注册成功路径（HKCU）                                                           | `01-first-screen.png`、`04-settings.png`                                                                               |
| **A22** 配置链接（深链）导入 | HKCU 协议注册检查 → `Start-Process sdunetscanner://…` 唤起 → 单实例转发 → 兑换服务请求 → 导入确认页（工单/校区/域名，导入前确认）→ 点「导入」→ 已配置模式（chip=工单 …）        | `05-deeplink.png`、`05b-deeplink-imported.png`、`redeem-requests.log`                                                  |

首屏通用视觉项（标题 / 隐私说明 / 页脚 / 同意勾选联动禁用、设置页分组）同样逐条断言（UI-01 … UI-18）。

## 2. 前置环境（已在本机验证）

| 组件             | 版本 / 路径                                          |
| ---------------- | ---------------------------------------------------- |
| tauri-driver     | 2.2.0，`C:\Users\<user>\.cargo\bin\tauri-driver.exe` |
| msedgedriver     | 159.0.4402.55，`F:\tools\webdriver\msedgedriver.exe` |
| WebView2 Runtime | 159.0.4402.55（与 driver 主版本一致，脚本会预检）    |
| App（debug）     | `src-tauri\target\debug\sdu-net-scanner.exe`         |
| Node.js          | >= 20（深链假兑换服务，无第三方依赖）                |
| PowerShell       | 7.x（pwsh）                                          |

构建（debug 产物，D40 允许无默认地址）：

```powershell
cd F:\sdu-ticket-system\.wt\scanner\t20
$env:NET_TOOL_ALLOW_NO_BASE_URL = '1'
npm ci
npm run build
npx tauri build --debug --no-bundle
```

## 3. 运行

```powershell
cd F:\sdu-ticket-system\.wt\scanner\t20
pwsh -NoProfile -File scripts\e2e\run-ui-e2e.ps1
```

可选参数：

| 参数                                          | 说明                                                             |
| --------------------------------------------- | ---------------------------------------------------------------- |
| `-AppExe <path>`                              | 指定被测 exe（默认 debug 构建）                                  |
| `-DriverPort` / `-NativePort` / `-RedeemPort` | WebDriver / msedgedriver / 假兑换服务端口（默认 4444/4445/5099） |
| `-CollectTimeoutSec`                          | 等待采集完成上限（默认 240s，真实采集约 60s）                    |
| `-SkipDeepLink`                               | 跳过 A22（不触发自定义协议）                                     |
| `-KeepDataDir`                                | 保留隔离的数据目录（默认每轮清空）                               |

退出码：`0` = 全部必测断言 PASS；`1` = 有必测断言 FAIL；`2/3/4/5` = 预检 / driver / session / 首屏失败。

运行时序（约 2–3 分钟）：tauri-driver → session → 首屏 → 隐私同意 → 独立模式采集（~60s）→ 导出 →
设置页 → 剪贴板 → 深链（可选）→ quit。App 数据目录隔离到 `evidence/step1/e2e/client-data`
（`NET_TOOL_DATA_DIR`），不会污染真实用户数据。

## 4. 辅助脚本

| 脚本                                 | 用途                                                                                                                                                                                                 |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `scripts/e2e/run-ui-e2e.ps1`         | 主 E2E：创建 session、逐项断言、截图、写日志/JSON、quit                                                                                                                                              |
| `scripts/e2e/fake-redeem-server.mjs` | A22 深链的「导入码兑换」服务替身（`POST /api/net-tool/import` 返回 `contract/vectors/config-envelope.test.json` 的测试信封，kid=test-2026-12，内置测试公钥可验签）；记录请求到 `redeem-requests.log` |
| `scripts/e2e/diagnose-clipboard.ps1` | A23 根因诊断探针：`navigator.clipboard` / `clipboard-read` 权限状态 / `readText()` 挂起探测 / 按钮点击反馈                                                                                           |

## 5. 证据（`evidence/step1/e2e/`）

```
ui-e2e.log                  # 逐条 PASS/FAIL 断言日志（含时间、会话、截图路径）
ui-e2e-results.json         # 机器可读结论：断言列表、验收项 verdict、环境版本、导出报告路径
01-first-screen.png
02-standalone.png           # 独立模式采集进度（9 阶段 + 取消采集）
02b-standalone-result.png
02c-standalone-export.png   # 独立模式导出结果（导出路径/大小）
03a-clipboard-no-feedback.png  # 真实点击后无任何 UI 反馈（A23 缺陷证据）
03-clipboard-invalid.png       # 剪贴板导入反馈（降级提示；若修复后则为「配置无效」）
03c-clipboard-manual-paste.png # 手动粘贴 + 解析配置（对照路径）
04-settings.png
05-deeplink.png             # 深链 → 导入确认页（A22）
05b-deeplink-imported.png   # 确认导入 → 工单模式
driver-out.log / driver-err.log
redeem-requests.log         # 假兑换服务收到的深链兑换请求
deeplink-redeem-envelope.json
clipboard-diagnosis.log / clipboard-diagnosis.png
```

## 6. 已知限制与发现（如实记录，不伪造 PASS）

1. **A23 WebView2 剪贴板（真实 UI 缺陷，本次 E2E 新发现）**：真实点击「从剪贴板导入」后 **25s 内无任何 UI 反馈**
   （既无「配置无效」也无「无法读取剪贴板」）。根因探测：WebView2 中 `navigator.permissions.query({name:"clipboard-read"})`
   → `prompt`，权限请求无人处理；有焦点时 `navigator.clipboard.readText()` 挂起，失焦时抛
   `NotAllowedError: Document is not focused`。仅当用 JS click 复核（文档失焦）时才落到
   「无法读取剪贴板，请在下方手动粘贴配置文本。」降级提示。非法内容拒绝链路本身正常
   （手动粘贴「解析配置」→「配置无效…」，A23-04 PASS）。
   前端当前使用 `navigator.clipboard`，而 Tauri capability 已含 `clipboard-manager:allow-read-text`
   （未接 `@tauri-apps/plugin-clipboard-manager`）→ 建议前端改用插件/新增 IPC 命令并复跑本脚本。
2. **A31 真实注册失败分支未模拟**：降级文案为静态提示（已断言），但「HKCU 写失败」需破坏注册表
   权限，风险高，保留人工验证；本次同时验证了协议真实注册成功路径（HKCU 指向当前 exe）。
3. **A22 兑换服务为本地替身**：真实服务端 API-06 未接入本 E2E；深链链路（协议注册 → Shell 唤起 →
   单实例转发 → `/api/net-tool/import` 请求 → 验签 → 确认 → 导入）全部为真实 App 行为。
4. **采集依赖本机真实网络**：完整采集约 60s；失败会降级为最小采集（脚本记录 `degraded`）。
5. 脚本会清理残留的 `tauri-driver` / `msedgedriver` / `sdu-net-scanner` 进程（测试机专用），
   并默认占用端口 4444/4445/5099。
6. A22 为 PASS；A27 为 PARTIAL（导出报告空壳，见下条）；A23 为 PARTIAL（剪贴板按钮无反馈）；
   A31 为 PARTIAL（静态文案验证）—— 具体以 `ui-e2e-results.json` 的 `verdicts` 字段为准。
7. **A27 导出报告空壳（真实产品缺陷，本次 E2E 新发现）**：独立模式「导出 JSON」得到的报告为
   827B 空壳（`network.adapters=[]`、`wifi=null`、`precheck.status=not_collected`），
   网页兜底上传会因此无有效数据。代码核对：`src-tauri/src/ipc.rs` 的 `report_export` 只用
   `state.collect_snapshot()`（最小采集缓存），未用 `state.full_snapshot()`（全量采集缓存），
   而 `report_build_and_upload` 已使用 `full_snapshot` → 建议修复 `report_export` 后复跑本脚本。
