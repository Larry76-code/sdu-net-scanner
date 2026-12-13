# Step 1 交付检查清单（FINAL-CHECKLIST）

> 生成：2026-12-13（第三轮补齐后定稿）；本清单是交付验收的入口，所有项均有可复跑命令或证据路径。
> **macOS 未完成**（D35 deferred to Step 2），未出现在任何完成项中。

## 1. 交付物存在性

| # | 交付物 | 状态 | 路径 |
|---|---|---|---|
| 1 | 架构文档 v1.2（含 D35–D46） | ✅ | `docs/architecture.md` |
| 2 | 业务逻辑 v1.2（A19 deferred） | ✅ | `docs/service_logic.md` |
| 3 | 架构精调记录（G1–G21） | ✅ | `docs/step1/architecture-delta.md` |
| 4 | 任务队列/实际工时/提交清单/Deferred macOS | ✅ | `docs/step1/tasks.md` |
| 5 | 测试计划（11 类矩阵 + macOS 逐条 deferred） | ✅ | `docs/step1/test-plan.md` |
| 6 | 评审记录（rev-arch×2/rev-client/rev-server + 主 review） | ✅ | `docs/step1/review-log.md` |
| 7 | 最终报告（三端状态/macOS 未完成声明/复跑命令） | ✅ | `docs/step1/report.md` |
| 8 | 契约文档（canonical/信封/令牌/report_hash/错误码） | ✅ | `docs/step1/contract.md` |
| 9 | IPC 契约（19 命令 + 事件） | ✅ | `docs/step1/ipc-contract.md` |
| 10 | 服务端代码（API-01~12/迁移/analyzer/网页/运维文档） | ✅ | server `feat/net-tool-service` |
| 11 | Windows 客户端代码（采集/探测/修复/UI/打包/协议/深链） | ✅ | `src/` + `src-tauri/**` |
| 12 | Android 客户端代码（移动插件/Kotlin/构建配置） | ✅ | `src-tauri/plugins/android-sensors/**` + `src-tauri/src/platform/android/**` |
| 13 | 证据（env-check/m1/m2/m3/acceptance/e2e/build/server-*/final-*） | ✅ | `evidence/step1/` |
| 14 | 可复跑测试入口（两仓 + E2E + 冒烟 + 验收截图） | ✅ | 见 §4 |

## 2. 完成度声明

| 端 | 状态 | 备注 |
|---|---|---|
| 服务端 | ✅ 完成 | API-01~12、迁移 0014、签名/令牌/导入码/上传/analyzer/D44、网页、测试 |
| Windows 客户端 | ✅ 完成 | 真实采集/自研探测/修复/上传/协议/深链/打包；**A08–A10 真实 UAC 修复待你在場** |
| Android 客户端 | ✅ 完成（AVD） | 构建/安装/启动/权限/深链/剪贴板/上传（DIAG-4QA4KX）；真机 WiFi/CellInfo UNVERIFIED |
| **macOS** | 🚫 **未完成** | 整体移出 Step 1；Step 2 计划见 tasks.md §9 |

## 3. 验收矩阵（A01–A32）

- **PASS 23**（自动验证，含 T20 真实 App E2E / A31 debug 仿真）
- **PARTIAL 8**：A02–A06（实机断网/禁网卡/拒权）、A08–A10（真实 UAC 修复）—— 需你在場，步骤见 `acceptance-matrix.md §2`
- **GAP 0**；**DEFERRED 1**（A19 macOS）
- 详见 `evidence/step1/acceptance-matrix.md`

## 4. 复跑命令（全部已实测）

```powershell
# scanner 全量门禁（约 60s）
cd F:\sdu-ticket-system\.wt\scanner\integration
npm ci; npm run build; npm run test; npx tsc --noEmit; npx eslint .; npx prettier --check .
cd src-tauri; cargo fmt --all --check; cargo clippy --all-targets -- -D warnings; cargo nextest run --workspace
# 真机采集/探测证据
cargo test collects_real_full_windows -- --ignored --nocapture
cargo test real_icmp_ping_and_trace -- --ignored --nocapture
# 端到端（本地服务端 + 真实采集 + 上传）
pwsh scripts/m2/run-m2-smoke.ps1 -ServerRoot F:\sdu-ticket-system\.wt\server\integration -ClientRoot F:\sdu-ticket-system\.wt\scanner\integration -Port 5099
# 验收截图（A12/A21/A28）
pwsh scripts/m5/run-acceptance-screens.ps1 -ServerRoot F:\sdu-ticket-system\.wt\server\integration -ClientRoot F:\sdu-ticket-system\.wt\scanner\integration -Port 5099
# 真实 App UI E2E（A22/A23/A27/A31，约 70s；需 debug exe）
pwsh scripts/e2e/run-ui-e2e.ps1 -AppExe F:\sdu-ticket-system\.wt\scanner\integration\src-tauri\target\debug\sdu-net-scanner.exe
# 组件证据补强 + A31 仿真
pwsh scripts/acceptance/collect-component-evidence.ps1
pwsh scripts/acceptance/simulate-protocol-failure.ps1
# 服务端门禁（约 5-6min）
cd F:\sdu-ticket-system\.wt\server\integration
python -m pytest -m "not e2e" -q; python -m pytest tests/test_net_tool_chaos.py -q; python -m pytest tests/test_e2e_net_tool.py -q
```

## 5. 静态事实

- scanner：`main **已合并 Step 1（1b86b76）**；tag `step1-base` 仍为 Step 0 基线 `6dccef8`；无 remote、**未 push**。
- server：`feat/net-tool-service` 基于 `origin/main c201ee7`，未 push；`main` / `fix/security_bug_fix` 未动。
- 密钥：仓库内无私钥/HMAC key/生产令牌；测试密钥在仓库外 `.test-secrets/`，仓库内仅公钥指纹。
- 提交清单：`evidence/step1/final-commits.txt`；门禁明细：`evidence/step1/final-gates.txt`。

## 6. 未完成/待人工/后续

| 项 | 状态 | 说明 |
|---|---|---|
| macOS 全部（A19） | **未完成** | D35 deferred Step 2；tasks.md §9 |
| A02–A06、A08–A10 | PARTIAL | 需你在場（UAC/断网/禁网卡/拒权），步骤 acceptance-matrix §2 |
| A31 真实拦截 | PARTIAL | debug 仿真已 PASS；真实安全软件拦截人工复核 |
| Win10 真机/变体 | 变体本地验证；真机 UNVERIFIED | 正式产物需官方 Fixed Version WebView2；D41 |
| Android 真机 WiFi/CellInfo | UNVERIFIED | AVD 模拟值；真机补验 |
| cargo-fuzz 长时间运行 | 未执行 | 已以 proptest 1472 例 + Hypothesis 25 例覆盖契约属性（计划允许） |
| 合并 main / push | 待你决定 | 自动化全部完成后由你决定是否合并；本阶段不 push |