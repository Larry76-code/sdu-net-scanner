# sdu-net-scanner

山东大学网管会工单系统（SDU-Ticket-System）的跨平台网络诊断辅助工具：学生在故障现场运行，自动采集网络/系统信息、探测链路并生成诊断报告，可绑定工单上报给值班员。

## 平台支持

| 平台                   | 状态                          | 说明                                                                                                                                                                                         |
| ---------------------- | ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Windows 10/11**      | ✅ 已支持（Step 1）           | 真实采集（网卡/驱动/路由/WiFi IE/定位/系统/代理/DNS）、自研 ICMP Ping + Tracert（双栈、TTL×5）、LibreSpeed 测速、时钟/代理/DNS 检测与提权修复、报告上传/导出兜底、协议注册与深链导入、单实例 |
| **Android（API 37+）** | ✅ 已支持（Step 1，AVD 验收） | Tauri 移动插件（Kotlin WiFi/定位/CellInfo/连通性/权限）+ libc 探测降级、深链导入、剪贴板导入、guide-only 修复；真机 WiFi/BSSID/CellInfo 待真机补验                                           |
| **macOS**              | ⏳ **待添加支持（Step 2）**   | Step 1 明确不实现/不构建/不验收（决策 D35）；平台 trait 当前返回 `Unsupported{deferred_to_step2}`；后续计划见 `docs/step1/tasks.md` §9（MS0–MS6，约 116h）                                   |

> 说明：macOS 在 Step 1 的完成清单中**未标记完成**，属 Step 2 待添加支持。

## 当前状态

- **Step 0 已完成**：架构设计与业务逻辑（v1.2，含 D35–D51 决策；`docs/architecture.md`、`docs/service_logic.md`）。
- **Step 1 已完成**：服务端 + Windows 客户端 + Android 客户端实现、测试与验收（自动 + 人工实机）。
  - 验收矩阵：**PASS 30 / PARTIAL 1（A04 预检 A 态，环境不可构造，用户确认接受）/ GAP 0 / DEFERRED 1（A19 macOS）**，见 `evidence/step1/acceptance-matrix.md`。
  - 测试：Rust `250 passed / 5 skipped`；Vitest `143 passed`；服务端 `612 passed` + 浏览器 e2e 2 + 混沌 5，`net_tool` 覆盖率 92%。
  - 真实端到端：Windows 上传短码 `DIAG-YMPTYB` 等；Android AVD 上传 `DIAG-4QA4KX`；真实 App UI E2E（tauri-driver）**65 断言 0 失败**。

## 快速开始

```powershell
# 依赖：Rust 1.100.1 / Node 26.13.1 / Tauri CLI 2.13（Windows 另需 WebView2 运行时）
npm ci
npm run build
npm run test          # Vitest
npx tsc --noEmit; npx eslint .; npx prettier --check .
cd src-tauri
cargo fmt --all --check; cargo clippy --all-targets -- -D warnings; cargo nextest run --workspace
cargo test collects_real_full_windows -- --ignored --nocapture   # 真机采集
cargo test real_icmp_ping_and_trace -- --ignored --nocapture     # 真机探测
```

- 打包：`pwsh scripts/package-win.ps1 -Variant win11`（产物 zip 与 SHA-256 写入 `evidence/step1/build/`）。
- Android：`pwsh scripts/m3/build-android.ps1`（x86_64 debug / aarch64 release）。
- 真实 App UI E2E：`pwsh scripts/e2e/run-ui-e2e.ps1 -AppExe <debug exe 绝对路径>`（需 tauri-driver + msedgedriver）。
- 端到端（本地服务端 + 真实采集 + 上传）：`pwsh scripts/m2/run-m2-smoke.ps1 ...`；验收截图：`pwsh scripts/m5/run-acceptance-screens.ps1 ...`。

## 目录结构

```text
sdu-net-scanner/
├── docs/
│   ├── architecture.md            # 架构设计 v1.2（含 D35–D51）
│   ├── service_logic.md           # 业务逻辑 v1.2
│   └── step1/                     # Step 1 交付文档
│       ├── architecture-delta.md  # 精调记录 G1–G26
│       ├── tasks.md               # 任务队列/工时/Deferred macOS
│       ├── test-plan.md           # 11 类测试矩阵（macOS 用例 deferred）
│       ├── review-log.md          # 评审记录（rev-arch/rev-client/rev-server + 主 review）
│       ├── report.md              # Step 1 最终报告
│       ├── contract.md            # canonical JSON / 签名信封 / HMAC 令牌 / report_hash
│       └── ipc-contract.md        # IPC 契约（命令/事件/错误码）
├── src/                           # 前端（原生 TS + DOM，M3 设计令牌）
├── src-tauri/                     # Rust 后端 + Tauri 配置 + Android 移动插件
│   ├── src/                       # config/report/upload/probe/collect/fix/platform/workflow/ipc
│   └── plugins/android-sensors/   # Kotlin WiFi/定位/CellInfo/连通性/权限插件
├── contract/vectors/              # 跨语言契约测试向量（canonical/信封/令牌）
├── scripts/                       # m1/m2/m3/m5/e2e/acceptance 编排脚本
├── evidence/step1/                # Step 1 全套证据（m1/m2/m3/e2e/acceptance/build/…）
├── qa/step0/                      # Step 0 问答记录
└── README.md
```

## 关键设计结论

- 技术栈：Tauri 2（Rust + 原生 TS/DOM 前端），一套 UI 覆盖 Windows / Android（macOS 待添加）。
- 采集与探测全部走平台 API / 自研实现，**不调用系统命令**；Tracert 自研（ICMP/UDP + TTL/HopLimit）。
- 下发：通用安装包 + **Ed25519 签名配置导入**（自定义协议优先、剪贴板/离线文本兜底）；服务端不做二进制签名/重打包。
- 无配置时进入**独立模式**：可诊断/导出，网页登录后手动上传；未上传报告支持续传（pending-report）。
- 报告复用工单系统 `DiagnosticReport(source=probe)`，上限 2MB，自动绑定工单；服务端 analyzer 生成研判。
- WiFi 采集主动触发 `WlanScan` 并按 BSSID 合并（避免缓存陈旧导致周边 AP 只有 1 个）；结果页提供**信道分布钟形曲线图**。

## 下一步

1. **Step 2（macOS）**：Mac VM 就绪后按 `docs/step1/tasks.md` §9（MS0–MS6）实现 CoreWLAN/SystemConfiguration/IOKit 采集、探测、提权修复、构建签名与 A19 验收；**Step 1 不含 macOS**。
2. 待添加支持项（非阻塞）：真机 Android WiFi/BSSID/CellInfo 补验、Win10 真机验证（需官方 Fixed Version WebView2 运行时）、cargo-fuzz 持续运行。
3. 部署：服务端正式域名/生产密钥由 Step 3 注入（默认地址与签名公钥为测试值占位）。
