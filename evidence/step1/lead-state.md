# 主 agent 状态快照（lead-state.md，崩溃恢复用）

> 更新：2026-12-13 04:1x；事实以 docs/step1/tasks.md 为准。

## 阶段
- 阶段 0/1/2：完成（含 rev-arch 二轮放行、T03/T04 契约向量、IPC 契约）。
- 阶段 3：M1 服务端 **完成并合并**；M1 客户端 T11/T12 已提交、T13 进行中；M2 预验证（Android）通过；M4(T09/T10) 与 T18 并行进行中。

## scanner 集成分支关键 commit（feat/net-tool-scanner）
6dccef8(基线) → b9db9cf(v1.2) → 87465f2/74821db(tasks/test-plan) → b8d343e/3626254/67d69a6(评审) → 4f782d7/799abde(review-log/report) → f015c9b(T03/T04) → 3513dc2(merge T02) → e5fc598(IPC) → 3ec69da(merge T14) → b5027e6(契约补充) → 83e3b5e(M2 IPC §2A) → c92829a/180a3ff(Android PoC) → 04e0d3b(b299a73/…) 状态 → 87f65ae/8aa83e9(M1 跨语言实测 + 冒烟脚本)

## 服务端（feat/net-tool-service，worktree .wt\server\integration）
- M1 合并：270b152（T27 a0749a1 / T05 9b99504 / T06 fc564ca / T07 ffdec15 / T08 2e3f4d8）
- 主 review：通过（安全点：canonical/Ed25519/HMAC/2MB 流式/幂等）；接受偏差 1 项（uploads 不落 rejected 行）
- 运行中：impl-server T09/T10（worktree .wt\server\m4，分支 feat/net-tool-service-m4）

## 客户端（scanner）
- T11 6adb6ad（config store/import/验签/default-server/深链白名单）
- T12 cca9022（report/upload/version/log；2MB 裁剪/失败兜底）
- T13 进行中（collect 网卡/系统信息 + precheck/DNS）
- T14 已合并（3ec69da）；T18 进行中（impl-ui-2，.wt\scanner\m2ui）

## 已验证的关键事实
- **跨语言契约**：服务端签发的离线配置被客户端 Rust 验签通过（evidence/step1/m1/cross-lang-verify.md）。
- **Android**：APK 构建 + AVD(API37/x86_64) 安装/启动/渲染通过；修复 mobile_entry_point + npm.bat shim（evidence/step1/android-poc.md）。
- **M1 服务端冒烟前半段**：临时库迁移 0001→0014、建数据、签发配置成功（scripts/m1/m1_server_bootstrap.py 可用）。

## 下一步
1. impl-core 完成 T13 → 合并 client M1（T11-T13）→ 跑 T15 端到端（起本地 server + 客户端 collect/upload + verify 脚本校验入库）。
2. 服务端 T09/T10 完成后合并 + 跑公开侧/管理侧 e2e。
3. T15/T20 后进入 M2（T16/T17 + T18）与 M5 测试矩阵。

## 密钥
- 仓库外：F:\sdu-ticket-system\.test-secrets\test-keys.json；仓库内仅公钥/指纹。服务端测试注入 env→外部文件→随机。