# Step 1 最终报告（report.md）

| 项目 | 内容 |
|---|---|
| 阶段 | Step 1：服务端 + Windows 客户端 + Android 客户端（**macOS 整体移出，deferred to Step 2，D35**） |
| 版本 | v1.0（2026-12-13 定稿） |
| 基线 | scanner `main @ 6dccef8`（tag `step1-base`）；server `origin/main @ c201ee7` |
| 集成分支 | scanner `feat/net-tool-scanner`；server `feat/net-tool-service`（**均未 push**） |
| 工期 | 关键路径估算 150h（4 路并行）；实际按里程碑 M0–M5 完成 |
| 证据根 | `evidence/step1/`（env-check、m1/m2/m3、acceptance、build、server-acceptance、server-coverage、最终门禁） |

## 1. 结论摘要

**Step 1 完成定义（D35）**：服务端 + Windows + Android 实现并通过自动化验收；macOS 明确未完成并移出到 Step 2。

| 端 | 状态 | 说明 |
|---|---|---|
| **服务端（sdu-ticket-system）** | ✅ 完成 | API-01~12 全部实现；`0014_net_tool` 迁移 + 7 表；Ed25519 配置签名（D38）；HMAC 令牌（D39）；导入码；上传+幂等+2MB（D37）；`net_tool_analyzer`（D42/D44）；网页下载页/工单卡片/兜底上传/管理页/只读报告列表（D43）；运维文档 |
| **Windows 客户端** | ✅ 完成 | 配置导入/验签/深链/剪贴板；真实采集（网卡/驱动/路由/WiFi IE/定位/系统/代理/DNS）；自研 ICMP ping+Tracert（双栈、TTL×5）；LibreSpeed 测速；时钟/代理/DNS 检测与提权修复（UAC+回滚）；报告/上传/兜底；协议注册/单实例；打包（win11） |
| **Android 客户端** | ✅ 完成（AVD 验收） | Tauri 2 移动插件（Kotlin WiFi/定位/CellInfo/连通性/权限）+ libc 探测降级 + 深链 + 剪贴板自动读取 + guide-only 修复；x86_64 debug + aarch64 release APK；AVD 全流程上传成功 `DIAG-4QA4KX` |
| **macOS 客户端** | 🚫 **未完成（deferred to Step 2）** | 按 D35 本阶段不实现/不构建/不验收；平台 trait 仅保留 `Unsupported{deferred_to_step2}`；后续计划见 tasks.md §9（MS0–MS6，约 116h）与本文 §7 |

## 2. 交付物清单（仓库内）

- 文档：`docs/architecture.md` v1.2、`docs/service_logic.md` v1.2、`docs/step1/{architecture-delta,tasks,test-plan,review-log,report}.md`、`docs/step1/ipc-contract.md`、`docs/step1/contract.md`。
- 客户端代码：`src/`（TS UI）、`src-tauri/src/**`（Rust：config/report/upload/probe/collect/fix/platform/workflow/ipc）、`src-tauri/plugins/android-sensors/**`（Kotlin 插件）、`scripts/{m1,m2,m3,m5}/*` 编排脚本、`contract/vectors/*`（跨语言契约向量）。
- 服务端代码：`ticket/{migrations,models,services,blueprints,templates,static}` 中 net_tool 相关实现与测试，`docs/部署与运维.md` 运维章节。
- 证据：`evidence/step1/`（见 §3）。

## 3. 证据索引（evidence/step1/）

| 证据 | 内容 |
|---|---|
| `env-check.txt` | 开工前环境自检（全绿；含 WHPX/AVD） |
| `contract.md`→`docs/step1/`、`contract/vectors/*` | 跨语言契约（canonical JSON/信封/令牌向量） |
| `keys-fingerprint.txt` | 测试公钥指纹（kid test-2026-12；私钥在仓库外 `.test-secrets`） |
| `m1/` | M1 跨语言验签实测 + 端到端冒烟（DIAG-S6RX8U） |
| `m2/` | 真机 collect_full/ping/tracert 原始 JSON；M2 端到端（DIAG-B9U4CV/DIAG-YMPTYB）；Windows 打包/协议注册/深链冒烟 |
| `m3/` | Android 构建日志、APK SHA-256、10 张 AVD 截图、logcat、android-acceptance.md、上传 E2E（DIAG-4QA4KX） |
| `acceptance/` | A12 工单 probe 展示、A21 下载页、A28 网页兜底截图、A17 系统 tracert 对照 |
| `acceptance-matrix.md` | **A01–A32 验收矩阵**（PASS 17 / PARTIAL 13 / GAP 1 / DEFERRED 1） |
| `server-acceptance.md`、`server-coverage.txt` | 服务端 API/验收映射、覆盖率 92% |
| `build/` | win11 zip SHA-256、build-meta（D40 构建期注入状态）、打包日志 |
| `final-gates.txt` | 定稿时两仓门禁复跑输出 |

## 4. 测试结果（11 类，macOS 用例 deferred）

| # | 类别 | 结果 | 证据 |
|---|---|---|---|
| 1 | 单元 | ✅ Rust nextest **250 passed/5 skipped**；Vitest **147 passed**；pytest net_tool 63+；覆盖率 net_tool **92%** | 各仓门禁 / server-coverage.txt |
| 2 | 组件 | ✅ Rust mock 平台/探测测试；Flask test_client；Vitest 组件 | 同上 |
| 3 | 集成 | ✅ 跨语言契约实测（服务端签发→Rust 验签）；M1/M2 端到端；API-05→验签→API-07 上传闭环 | evidence/step1/m1、m2、server-acceptance.md |
| 4 | 功能 | ✅ 主流程/分支覆盖组件测试；A20 Android 真机级流程 | evidence/step1/m3 |
| 5 | 冒烟 | ✅ 打包 exe 启动（窗口正常）+ HKCU 协议注册 + 深链单实例；APK 安装启动；`/net-tool` 200 | evidence/step1/{build,m2/windows-smoke,m3} |
| 6 | 回归 | ✅ 服务端全量 **610+ passed**（含既有套件）；决策 D01–D44/BR/ Axx 一致性核对 | review-log、server-acceptance.md |
| 7 | 静态分析 | ✅ rustfmt/clippy -D warnings/cargo-audit（见门禁）；tsc/eslint/prettier；ruff/mypy(114 files)/bandit(0 medium-high)/pip-audit(0) | 门禁日志 |
| 8 | Lint | ✅ cargo fmt、eslint、prettier、ruff format 规则全绿 | 门禁日志 |
| 9 | 模糊/属性 | ✅ **Rust proptest 契约属性 1472 例**（canonical/信封篡改/深链随机输入/报告裁剪/float）+ **Hypothesis 25 例**；cargo-fuzz 长时间运行未执行（后续增强，见 §6） | contract-properties.log、server-acceptance.md |
| 10 | 混沌 | ✅ toxiproxy 5 例（上传延迟/连接重置/慢客户端/DB 写失败回滚/重试幂等）真实执行 | server-acceptance.md；主 agent 复跑 5 passed |
| 11 | 验收 | A01–A18、A20–A32：**PASS 23 / PARTIAL 8 / GAP 0 / DEFERRED 1**；T20 真实 App E2E（63 断言 0 失败）+ A31 debug 仿真 | evidence/step1/acceptance-matrix.md、evidence/step1/e2e/、acceptance/ |

## 5. 验收结果（A01–A32）

见 `evidence/step1/acceptance-matrix.md`。摘要：
- **PASS（17）**：A01 主流程（自动端到端）、A07 测速失败（真机）、A12 网页兜底+probe 展示、A13 配置损坏、A14 令牌/工单、A15 幂等、A16 2MB、A17 Tracert 对照、**A20 Android AVD**、A21 下载页、A24 离线导入、A25 篡改、A26 导入码、A28 网页上传、A29 单配置、A30 默认地址、**A32 Android 剪贴板**。
- **PARTIAL（13）**：A02/A03/A04/A05/A06（实机网络/权限分支）、A08/A09/A10（**真实 UAC 修改需用户在場**）、A11（断网上传）、A22/A23/A31（协议/剪贴板 UI 视觉）、A27（独立模式实机流程）。人工步骤见 matrix §2。
- **GAP（1）**：A18 中途退出重开（B10 续传提示未实现，非主流程阻塞）。
- **DEFERRED（1）**：A19 macOS → Step 2。

## 6. 未完成 / 未验证 / 受限项（如实）

| 项 | 状态 | 原因 | 后续 |
|---|---|---|---|
| macOS 全部 | **未完成** | D35 移出 Step 1；Mac VM 待就绪 | Step 2（tasks.md §9） |
| Win10 变体（内置固定版 WebView2） | 本地验证已构建；**Win10 真机 UNVERIFIED** | 用本机 Evergreen 159 运行时副本打包成功（zip 553,467,793 B，SHA-256 0e65e293…）+ Win11 冒烟启动通过；但非官方 Fixed Version、本机无 Win10 | 正式产物需 Microsoft Fixed Version（构建机/运维）；D41 |
| Windows tauri-driver E2E 套件 | ✅ 已落地（T28） | 64→63 断言、真实 tauri-driver+msedgedriver；A22/A23/A27 PASS、A31 PARTIAL | 脚本 `scripts/e2e/run-ui-e2e.ps1`（约 70s） |
| A08–A10 真实 UAC 修复 | 未执行 | 需用户在場确认 UAC（规则：不擅自改系统设置） | 人工步骤见 matrix §2 |
| A31 真实 HKCU 写失败 | debug 仿真 PASS | 真实安全软件/权限拦截无法自动复现 | 人工复核（可用受限账户/安全软件） |
| A02/A05/A06 实机网络/权限分支 | PARTIAL | 需断网/禁用网卡/拒绝权限的交互环境 | 人工步骤见 matrix §2 |
| A18 续传提示 | GAP | 未实现 B10 | 后续迭代 |
| Android 真实 WiFi/BSSID/CellInfo | UNVERIFIED | AVD 为模拟 AP/基站 | 真机补验（A20 标注） |
| Android release APK 签名 | unsigned | 固定 keystore 属发布流程（D34） | Step 3 发布流程 |
| cargo-fuzz 持续运行 | 未跑 | 时间约束；已用 proptest/Hypothesis 覆盖同类契约 | 后续补 `cargo fuzz run` |
| 多 worker/HTTPS/Nginx 限流 | 未验证 | 本机单进程环境 | 部署前运维验证（文档已写明 ×worker） |

## 7. Step 2（macOS）计划摘要

详见 `docs/step1/tasks.md` §9「Deferred to Step 2 (macOS)」：MS0 Mac VM 就绪 → MS1 平台采集（CoreWLAN/SystemConfiguration/IOKit/getifaddrs）→ MS2 探测（ICMP datagram+TTL）→ MS3 提权修复 → MS4 构建/entitlements/ad-hoc 签名 → MS5 A19 验收 → MS6 产物登记；约 116h；验收条件：A19 全项 + 平台矩阵 + universal 产物 SHA-256 + VM 主流程证据。**Step 1 完成清单不含 macOS。**

## 8. 复跑命令

```powershell
# 客户端（scanner worktree 根）
npm ci; npm run build; npm run test; npx tsc --noEmit; npx eslint .; npx prettier --check .
cd src-tauri; cargo fmt --all --check; cargo clippy --all-targets -- -D warnings; cargo nextest run --workspace
cargo test collects_real_full_windows -- --ignored --nocapture
cargo test real_icmp_ping_and_trace -- --ignored --nocapture
# 端到端（本地服务端 + 真实采集 + 上传）
pwsh scripts/m2/run-m2-smoke.ps1 -ServerRoot <server-worktree> -ClientRoot <scanner-worktree> -Port 5099
# 验收截图（A12/A21/A28）
pwsh scripts/m5/run-acceptance-screens.ps1 -ServerRoot <server-worktree> -ClientRoot <scanner-worktree> -Port 5099
# 服务端（server worktree 根，环境见 server-acceptance.md §8）
python -m pytest -m "not e2e" -q
python -m pytest tests/test_net_tool_chaos.py -q   # 需 TOXIPROXY_BIN
# Android（scanner worktree 根）
pwsh scripts/m3/build-android.ps1   # 或见 evidence/step1/m3/build.log
```

## 9. 仓库与提交

- scanner：`main` 已合并 Step 1（合并提交 **`d793cb5`**，含 T30–T34 人工验收修复与信道图；tag `step1-base` 仍指向 Step 0 基线 `6dccef8`）；本地仓库无 remote、**未 push**；任务分支/worktree 已清理，仅保留 main 检出。
- server：`main` 已合并 Step 1（合并提交 **`7e3cb40`**，由 `origin/main c201ee7` 快进后 merge `feat/net-tool-service`；本地 ahead origin/main 19，**未 push**）；`fix/security_bug_fix` 未改动。
- 完整 commit 列表见 §10。

## 10. 风险与说明

- 本报告所有 PASS 均有真实命令/日志/截图；PARTIAL/GAP/UNVERIFIED 均已写明原因，**未伪造任何测试结果**。
- 测试密钥在仓库外（`.test-secrets/`），仓库内仅公钥/指纹；无生产凭据入库。
- 正式域名/生产密钥未提供：默认地址与签名公钥以测试值占位，Step 3 上线前必须注入（D40/运维文档）。
- macOS 在 Step 1 的任何完成清单中均未标记完成。

## 12. Push 记录（2026-12-14 03:35）

- scanner：origin = `git@github.com:Larry76-code/sdu-net-scanner.git`（远端为 **SHA-256** 仓库）；本地仓库由 SHA-1 通过 fast-export/fast-import 转换为 SHA-256（**151 个提交 + tag `step1-base` 全部保留**，旧 SHA-1 `.git` 备份于 `.wt/scanner-git-sha1-backup`）后 push 成功：
  - `refs/heads/main` = `a01fac5dc740071221af6dbf301858c7f3ea80e1e5d129ea0e876edcf66e2c5e`
  - `refs/tags/step1-base`（annotated tag；peel 至 Step 0 基线）
- server：origin = `git@github.com:Larry76-code/sdu-ticket-system.git`；`main` 由 `c201ee7` 快进后合并 Step 1 并 push 成功：`refs/heads/main` = `7e3cb409f3cb4054d2d9e3a2dbd95f23d67274ca`。
- **未使用强制推送**；两仓 `git status` 干净；scanner 本地仓库对象格式与远端一致（SHA-256）。

## 11. 最终门禁复跑（定稿）

| 仓库 | 结果 |
|---|---|
| scanner | build ✅ / Vitest **147 passed** ✅ / tsc ✅ / eslint ✅ / prettier ✅ / fmt ✅ / clippy ✅ / nextest **250 passed, 5 skipped** ✅ / cargo-audit exit 0（4 条 unmaintained 警告，无漏洞） |
| server | ruff ✅ / mypy（115 files）✅ / 混沌 **5 passed** ✅ / 全量非 e2e **611 passed, 1 skipped, 79 deselected** ✅ / 浏览器 e2e **2 passed** ✅ |

> 门禁明细见 `evidence/step1/final-gates.txt`；完整提交清单见 `evidence/step1/final-commits.txt`（scanner 104 commits、server 18 commits 于集成分支，均未 push）。
> 另：T20 UI E2E（tauri-driver 真实 App）**63 断言 0 失败**：A22/A23/A27=PASS、A31=PARTIAL（证据 evidence/step1/e2e/）。
> 本轮门禁曾暴露 `net_tool_analyzer.py` 406 行 > 400 限制，已拆出 `net_tool_sections.py` 修复（analyzer 349 行）。

> 合并状态（2026-12-14 03:0x）：scanner `main@d793cb5`、server `main@7e3cb40` 均为**本地合并**，两仓均**未 push**；server `main` 合并后全量复跑 **612 passed**（非 e2e）+ e2e 2 + 混沌 5；scanner `main` 合并后复跑构建/单测/静态检查（见 final-gates）。所有任务 worktree/分支已清理。

