# T20 · Windows tauri-driver UI E2E 验收证据

- **运行时间**：2026-12-13 05:00:27 → 05:02:21（113.9s），本机 LARRY76-LAPTOP（Windows 11，WebView2 159.0.4402.55）
- **被测产物**：`src-tauri	argetdebugsdu-net-scanner.exe`（sha256 `3F5E81CAC15E6F3E487D83D27FF4D5C671400D2F9BBA808D70B6FDD3ED116147`，debug build）
- **驱动**：tauri-driver 2.2.0（WebDriver port 4444 / native 4445）+ msedgedriver 159.0.4402.55
  （`F:	oolswebdrivermsedgedriver.exe`，与 WebView2 主版本一致，预检 PRE-04 PASS）
- **WebDriver session**：`831befe339bedc15f7fc4de16c4acf2e`（首次尝试创建成功；结束 DELETE /session = 200，App 进程退出）
- **数据隔离**：`NET_TOOL_DATA_DIR=evidence/step1/e2e/client-data`
- **复跑**：`pwsh -NoProfile -File scriptse2eun-ui-e2e.ps1`（详见 `tests/e2e/README.md`）

## 断言总览

| 项 | 值 |
|---|---|
| 断言总数 | **64** |
| PASS | 59 |
| FAIL（必测） | **0**（脚本退出码 0） |
| FAIL（非必测，产品缺陷证据） | 5：`A27-11`、`A27-12`、`A23-01`、`A23-02`、`A23-03` |

逐条 PASS/FAIL 见 `ui-e2e.log`；机器可读结论见 `ui-e2e-results.json`（`verdicts` 字段）。

## 验收项结论

| 验收项 | 结论 | 说明 |
|---|---|---|
| **A22** 配置链接（深链）导入 | **PASS** | HKCU 协议注册 → ShellExecute 唤起 → 单实例转发 → `POST /api/net-tool/import` → 验签 → 导入确认页 → 确认导入 → 工单模式，全链路真实 App 实测 |
| **A27** 独立模式 | **PARTIAL** | 无配置 → 勾选同意 → 全量采集（~58s）→ 结果页 → 导出 JSON 全部通过；但**导出报告为空壳**（827B，adapters=0、wifi=null、precheck=not_collected）→ 新发现产品缺陷 |
| **A23** 剪贴板导入 | **PARTIAL** | 真实点击「从剪贴板导入」后 **25s 无任何 UI 反馈**；根因：WebView2 `clipboard-read` 权限 `prompt` 无人处理、`readText()` 挂起；手动粘贴「解析配置」拒绝非法内容正常（A23-04 PASS） |
| **A31** 协议注册失败降级 | **PARTIAL** | 首屏/设置页的降级文案（「无法直接打开工具，请复制配置后在工具内点『从剪贴板导入』」）逐条断言 PASS；真实 HKCU 写失败分支未模拟（人工验证项） |

## A22 关键实测数据

- HKCU 注册命令：`"F:SDU-Ticket-System.wtscanner	20src-tauri	argetdebugsdu-net-scanner.exe" "%1"`
- 触发深链：`sdunetscanner://import?code=TESTCODE&srv=aHR0cDovLzEyNy4wLjAuMTo1MDk5`
- 假兑换服务收到请求（`redeem-requests.log`）：
  `{"method":"POST","url":"/api/net-tool/import","body":"{"code":"TESTCODE","platform":"windows","tool_version":"0.1.0"}"}`
- 确认页（`05-deeplink.png`）：工单 ZX-20260308-0001（中心校区 ZX）、上报域名 net-tool.test.invalid、导入方式=配置链接（需联网兑换，一次性）、有效期 2026/12/20
- 确认后 chip=工单 ZX-20260308-0001，提示「配置已导入」（`05b-deeplink-imported.png`）
- 说明：兑换服务为本地替身（`scripts/e2e/fake-redeem-server.mjs`，返回 `contract/vectors/config-envelope.test.json` 的测试信封，kid=test-2026-12，内置测试公钥可验签）；真实服务端 API-06 未接入本 E2E。

## 新发现的产品缺陷（非测试环境问题）

### 1) A23 剪贴板导入：真实点击后无任何反馈（P0 体验级）

- 真实点击（WebDriver element click ≈ 鼠标点击，窗口获得焦点）后 25s：无 notice、无 error banner，按钮恢复可用但 UI 无变化（`03a-clipboard-no-feedback.png`）。
- 能力诊断（A23-05）：`isSecureContext=true`、`navigator.clipboard` 存在、`readText` 为 function、`navigator.permissions.query({name:"clipboard-read"})` = **prompt**。
- 根因探测（A23-06）：`navigator.clipboard.readText()` 6s 竞速 = **timeout（挂起）**；在文档失焦时（execute/async 探测）曾观察到 `NotAllowedError: Document is not focused`。
- 结论：WebView2 不弹权限框且未处理 `CoreWebView2PermissionRequested`，`readText()` 的 Promise 永不 settle；前端 `controller.importFromClipboard` 只有 try/catch 没有超时兜底 → 用户看到「点了没反应」。
- 修复建议（前端）：改用 Tauri `clipboard-manager` 插件（capability 已含 `clipboard-manager:allow-read-text`，但未接 `@tauri-apps/plugin-clipboard-manager`）或新增 Rust IPC 命令读取剪贴板；同时给 `readText` 加超时兜底提示。

### 2) A27 独立模式导出报告为空壳（数据级缺陷）

- 「导出 JSON」产物 827B，`network.adapters=[]`、`wifi=null`、`perf.targets=[]`、`precheck.status="not_collected"`；而结果页（A27-07x PASS）已展示采集分区 → 采集本身有数据，导出丢失。
- 代码核对：`src-tauri/src/ipc.rs` 的 `report_export` 只取 `state.collect_snapshot()`（最小采集缓存），未像 `report_build_and_upload` 那样优先使用 `state.full_snapshot()`（全量采集缓存）。
- 影响：独立模式导出的报告用于网页兜底上传时没有任何诊断数据。
- 修复建议（src-tauri）：`report_export` 与 `report_build_and_upload` 统一走 `full_snapshot()` 优先的组装逻辑，修复后复跑本脚本（A27-11/A27-12 应转 PASS）。

## 截图清单（`evidence/step1/e2e/`）

| 文件 | 内容 |
|---|---|
| `01-first-screen.png` | 首屏：标题/隐私与采集范围/知情同意（未勾选）/当前配置（独立模式）/导入工单配置/页脚隐私说明 |
| `02-standalone.png` | 独立模式采集进度：9 阶段进度条、预检 2%、取消采集（B9 文案） |
| `02b-standalone-result.png` | 结果摘要页（完整采集，degraded=false） |
| `02c-standalone-export.png` | 独立模式「手动上传」导出结果：导出路径 + 报告大小 |
| `03a-clipboard-no-feedback.png` | 真实点击「从剪贴板导入」25s 后：UI 无任何反馈（缺陷证据） |
| `03-clipboard-invalid.png` | 同上状态（本次运行 JS click 复核也未得到降级提示，readText 仍挂起） |
| `03c-clipboard-manual-paste.png` | 对照路径：手动粘贴非法配置 →「配置无效…」错误提示 |
| `04-settings.png` | 设置与关于：当前配置（无）、清除配置禁用、导入配置、版本、协议降级提示 |
| `05-deeplink.png` | 深链 → 导入配置确认页（工单/校区/上报域名/导入方式/签名 kid） |
| `05b-deeplink-imported.png` | 确认导入后：chip=工单 ZX-20260308-0001、「配置已导入」提示 |
| `clipboard-diagnosis.png` | A23 独立诊断探针截图（`diagnose-clipboard.ps1`） |

附带日志：`ui-e2e.log`、`ui-e2e-results.json`、`redeem-requests.log`、`driver-out.log`/`driver-err.log`（均 0 字节，无驱动错误）、`clipboard-diagnosis.log`、`deeplink-redeem-envelope.json`。

## 限制与未覆盖

1. A31 真实「HKCU 写失败」分支未模拟（需破坏注册表权限，风险高）；降级文案为静态提示，已断言。
2. A22 的兑换服务是本地替身，未接真实服务端 API-06；协议注册/唤起/单实例/导入全链路均为真实行为。
3. 采集依赖本机真实网络（本次完整采集 ~58s，degraded=false）。
4. 本脚本会清理残留 `tauri-driver`/`msedgedriver`/`sdu-net-scanner` 进程并占用 4444/4445/5099 端口（测试机专用）。
5. A23/A27 的缺陷修复不在本任务写范围（`src/**`、`src-tauri/**` 由其他 agent 负责）；修复后直接复跑本脚本即可回归。
