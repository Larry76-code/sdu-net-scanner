# Step 1 最终报告（report.md）

> **状态：进行中（本文件随 M1–M5 推进持续更新，最终版在 M5 定稿）。**
> **macOS：未完成 / 已移出 Step 1（deferred to Step 2，D35）。本报告中 macOS 一律不计入完成项。**

| 项目 | 内容 |
|---|---|
| 阶段 | Step 1：服务端 + Windows 客户端 + Android 客户端（macOS deferred） |
| 版本 | v0.1（2026-12-13 骨架，M5 定稿） |
| 范围定义 | D35：Step 1 = 服务端 sdu-ticket-system + Windows + Android |
| 完成定义 | 服务端 + Windows + Android 实现并验收通过（A01–A18、A20–A32；API-01~12；11 类测试；安全/隐私/可用性） |
| 基线 | scanner `main @ 6dccef8`（tag `step1-base`）；server `origin/main @ c201ee7`；集成分支 `feat/net-tool-scanner`/`feat/net-tool-service`（不 push） |
| 交付物 | 本文档、architecture-delta.md、tasks.md、test-plan.md、review-log.md、evidence/step1/** |

## 1. 结论摘要（M5 定稿）

| 端 | 状态 | 说明 |
|---|---|---|
| 服务端（API-01~12、迁移、分析器、网页） | ⏳ 进行中 | M1/M4 |
| Windows 客户端（采集/探测/修复/UI/打包） | ⏳ 进行中 | M1/M2 |
| Android 客户端（插件/权限/深链/剪贴板/AVD） | ⏳ 进行中 | M3 |
| **macOS 客户端** | 🚫 **未完成（deferred to Step 2，D35）** | 本阶段不实现/不构建/不验收；计划见 tasks.md §9 |
| 11 类测试 | ⏳ 进行中 | 见 test-plan.md |
| 验收 A01–A32 | ⏳ 进行中 | A19 deferred；人工项排最后（用户在场时） |

## 2. 架构精调（阶段 1）

- 文档 v1.2：D35（macOS 移出）+ D36–D43；详见 `architecture-delta.md`（G1–G15）。
- rev-arch 评审：有条件放行 → 10 项必须修已处理（commit `b8d343e`），二轮复核见 review-log §3。

## 3. 实现与证据

（M1–M5 填充：每任务的 commit、门禁输出、证据路径）

## 4. 测试结果

（11 类矩阵结果、覆盖率、静态分析、模糊/混沌、产物 SHA-256）

## 5. 验收结果（A01–A32）

（逐条结论；A19 = deferred；人工项在用户在场轮次执行）

## 6. 未完成 / 未验证 / 受限项

| 项 | 状态 | 原因 | 后续 |
|---|---|---|---|
| macOS 全部 | **未完成** | D35 移出 Step 1；Mac VM 待就绪 | Step 2（tasks.md §9：MS0–MS6，约 116h） |
| Win10 真机/VM | 待定 | 本机无 Win10 环境 | D41：仅构建+Win11 冒烟；真机后续 |
| Android 真实 WiFi/BSSID/CellInfo | 待定 | AVD 无真实无线/基带 | A20 标 UNVERIFIED；真机补验 |
| 人工验收项（A08–A10/A01/A11/A22/A05/A06） | 待用户在场 | 需 UAC/GUI/切网 | 排在最后，用户在场时执行 |

## 7. 复跑命令

（M5 定稿：`scripts/verify-all.ps1` + 两仓测试命令）

## 8. 风险与后续（Step 2 macOS 计划）

- 风险：见 test-plan.md §7 与 tasks.md §7。
- **Step 2（macOS）计划**：tasks.md §9 的 MS0–MS6（VM 就绪 → 平台采集/探测/修复/分发/验收/登记），验收条件 A19 + 平台能力矩阵 + 构建产物 SHA-256 + VM 主流程证据。**Step 1 未完成 macOS，不得在任何清单中标为完成。**
