# 主 agent 状态快照（lead-state.md，崩溃恢复用）

> 更新：2026-12-13 02:5x（无人值守运行中）；完整事实以 `docs/step1/tasks.md` 为准。

## 当前阶段
- 阶段 0/1/2：**完成**（env-check、v1.2 文档 + delta、rev-arch 二轮放行、tasks/test-plan/review-log/report 骨架、contract 向量 T03/T04、IPC 契约）。
- 阶段 3（M1）：进行中。

## 集成分支（scanner `feat/net-tool-scanner`）关键 commit
| commit | 内容 |
|---|---|
| 6dccef8 | Step 0 基线（tag step1-base） |
| b9db9cf | architecture/service_logic v1.2 + D35–D43 + delta |
| 87465f2 / 74821db | tasks.md / test-plan.md |
| b8d343e / 3626254 / 67d69a6 | rev-arch 10 项必须修 + 二轮 3 项残留 |
| 4f782d7 / 799abde | review-log / report 骨架 |
| f015c9b | T03+T04 测试密钥 + 契约向量 + contract.md |
| 680f0ba | tasks 状态 |
| 3513dc2 | merge T02 脚手架（主 review 通过） |
| e5fc598 | T02 review 记录 + IPC 契约 |

## worktree / 分支
| 路径 | 分支 | 用途 |
|---|---|---|
| .wt\scanner\integration | feat/net-tool-scanner | 集成 + 主 agent 文档 |
| .wt\scanner\m1c | feat/net-tool-scanner-m1c | impl-core：T11/T12/T13 |
| .wt\scanner\m1ui | feat/net-tool-scanner-m1ui | impl-ui：T14 |
| .wt\scanner\T02 | feat/net-tool-scanner-t02 | 已合并（可清理） |
| .wt\server\m1 | feat/net-tool-service-m1 | impl-server：T27/T05（T06–T08 后续） |
| .wt\scanner\T02 / .wt\server\integration | — | — |

## 运行中
- impl-server：T27 服务端共享骨架 → T05 迁移+模型（0014_net_tool，head 0013）
- impl-core：T11 config（验签/store/深链白名单）→ T12 report/upload → T13 最小采集+预检
- impl-ui：T14 最小 UI（按 ipc-contract）
- 集成门禁 job `pwsh-738f0ed3494c4ecc`：npm build/test + clippy 已 0（nextest 编译中）

## 下一步（主 agent）
1. 收集 3 个 agent 结果 → 主 review + 合并（--no-ff）→ 重跑门禁。
2. T15 M1 端到端冒烟：本地起 server（临时库 + 测试密钥）→ 导入离线配置 → 最小采集 → 上传 → 工单详情显示 probe 报告。
3. M1 后：rev-arch 契约复核 + rev-client 客户端评审。
4. 之后 M2（Windows 全量）/ M4（服务端补齐）/ M3（Android）/ M5。

## 密钥/敏感
- 测试密钥：`F:\sdu-ticket-system\.test-secrets\test-keys.json`（仓库外，不提交）；仓库内只有公钥/指纹 `evidence/step1/keys-fingerprint.txt`。
- 契约向量：`contract/vectors/`（canonical-json 无密钥；envelope 仅公钥+签名；token 样例不含 HMAC key）。
