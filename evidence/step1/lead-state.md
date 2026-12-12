# 主 agent 状态快照（lead-state.md，崩溃恢复用）

> 更新：2026-12-13 03:2x（无人值守运行中）；事实以 docs/step1/tasks.md 为准。

## 阶段
- 阶段 0/1/2：**完成**（含 rev-arch 二轮放行、T03/T04 契约向量、IPC 契约）。
- 阶段 3（M1）：进行中。

## 集成分支 scanner 关键 commit（feat/net-tool-scanner）
6dccef8(基线/tag) → b9db9cf(v1.2+delta) → 87465f2/74821db(tasks/test-plan) → b8d343e/3626254/67d69a6(评审修正) → 4f782d7/799abde(review-log/report) → f015c9b(T03/T04) → 3513dc2(merge T02) → e5fc598(IPC 契约) → 640fabd/680f0ba/983a927(状态与契约更新)

## 服务端（feat/net-tool-service-m1，worktree .wt\server\m1）
- e2eea46 T27 共享骨架（蓝图/卡片/导航/CSRFError/测试密钥）
- 352ba9d T05 0014 迁移 + 7 模型 + NET_TOOL_* 配置
- **主 review：有条件放行** —— 待 impl-server 修复 tests/_isolated_env.py 硬编码测试密钥（硬规则 4）后合并。
- 门禁（主 agent 复跑）：test_schema+test_smoke 13 passed；test_diag -m not-e2e 6 passed；ruff/mypy 通过。

## 运行中 / 进行中
| agent | 任务 | worktree |
|---|---|---|
| impl-server | 修复硬编码密钥 + T06 签名/D38 → T07 导入码/令牌/API-04/05/06 → T08 上传/analyzer | .wt\server\m1 |
| impl-core | T11 config（store/import/验签/深链白名单）→ T12 report/upload → T13 最小采集+预检 | .wt\scanner\m1c |
| impl-ui | T14 最小 UI（按 ipc-contract，mock invoke + Vitest） | .wt\scanner\m1ui |
| lead | Android PoC（tauri android init + x86_64 debug build）——首次失败原因：CI=1 非法（需 CI=true），已重跑 | .wt\scanner\android-poc |

## 待办（下一轮）
1. 收 agent 结果 → 主 review → --no-ff 合并 → 重跑门禁 → review-log。
2. Android PoC 结果：成功→记录 Gradle/NDK 实测版本入 §16.3；失败→按 tasks.md §0.1 预设处理或报告用户。
3. T15 M1 端到端冒烟（本地 server + 离线配置导入 + 最小采集 + 上传 + 工单详情）。
4. 之后 M2/M4/M3/M5。

## 密钥
- 外部测试密钥：F:\sdu-ticket-system\.test-secrets\test-keys.json（不入库）；仓库内仅公钥/指纹。
- 服务端测试密钥注入优先级：env → 外部 test-keys.json → 进程内随机（禁止硬编码）。