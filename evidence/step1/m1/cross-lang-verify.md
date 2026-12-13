# M1 跨语言契约实测（cross-lang-verify）

> 验证：**服务端真实签发的离线配置**（Python Ed25519 + D38 canonical JSON）能否被**客户端 Rust 代码**（T11）验签通过。
> 这比单纯契约向量更接近真实：走通了 issue_config → payload → canonical → Ed25519 → 信封 → Rust 解析 → canonical 重算 → 验签 → 字段解析。

## 步骤

1. 服务端（`.wt\server\integration`，M1 已合并 `270b152`）临时库跑迁移 0001→0014，建标准账号 + 工单 `ZX-TEST-0001`，用 `net_tool_config.issue_config(..., base_url=http://127.0.0.1:5099)` 签发离线配置：
   - 脚本：`scripts/m1/m1_server_bootstrap.py`
   - 产物：`evidence/step1/m1/config-envelope.json`（kid=`test-2026-12`，exp=+7d）、`evidence/step1/m1/state.json`
2. 客户端：在 T11 commit `6adb6ad` 的独立 worktree 中加入一次性测试 `tests/cross_lang_check.rs`，调用 `sdu_net_scanner_lib::config::signature::verify_envelope`。

## 实测结果

```text
running 1 test
cross-language OK: ticket=ZX-TEST-0001 kid=test-2026-12 base_url=http://127.0.0.1:5099
test verify_server_issued_envelope ... ok
test result: ok. 1 passed; 0 failed
```

## 结论

- **D38 canonical JSON 在 Python/Rust 两侧一致**（服务端签名、客户端重算并验签成功）。
- **kid 公钥表工作正常**（内置 `test-2026-12` 公钥与 `evidence/step1/keys-fingerprint.txt` 一致）。
- **loopback http 上报地址在测试/调试 profile 可用**（D40 预期）；生产仍强制 https。
- 临时 worktree 已清理；该一次性测试不进入主线（主线以 `contract/vectors/` + 各端单测覆盖）。

## 复跑

```powershell
# 1) 服务端签发（在 server worktree 根目录，带 PYTHONPATH/TEMP 设置）
python <scanner>/scripts/m1/m1_server_bootstrap.py --server-root <server-worktree> --base-url http://127.0.0.1:5099 --out <scanner>/evidence/step1/m1
# 2) 客户端验签（在 client worktree src-tauri）
$env:M1_CONFIG="<scanner>/evidence/step1/m1/config-envelope.json"; cargo test --test cross_lang_check -- --nocapture
```
