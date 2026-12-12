# 跨语言契约实现说明（contract.md）

> **T04 产出**：服务端（Python）与客户端（Rust）必须**逐字节**一致的契约定义。配套向量在 `contract/vectors/`，生成脚本 `scripts/gen-test-keys.ps1`。测试密钥在仓库外 `F:\sdu-ticket-system\.test-secrets\test-keys.json`（**不提交**）。

## 1. Canonical JSON（D38）

```python
canonical_bytes = json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
```

Rust 等价实现要求：
- 对象键按 **Unicode 码点升序**排序（与 Python `sort_keys` 一致；不要按 UTF-8 字节排序，两者在非 ASCII 键上不同）；
- 无任何空白（`,` 与 `:` 后无空格）；
- 非 ASCII 字符**原样输出 UTF-8**（不转义为 `\uXXXX`）；
- 字符串转义仅按 JSON 必需：`"`、`\\`、`\b`、`\f`、`\n`、`\r`、`\t`，以及 `U+0000–U+001F` 用 `\u00XX`（Python 行为：`json.dumps` 对控制字符输出 `\u000c` 等小写 hex）；
- **payload 内禁止浮点数**（D38）；整数范围 ±2^63；
- **不做 Unicode 归一化**；数组顺序保持。

验收：`contract/vectors/canonical-json.json` 的每个 `name` 用例，Rust 端产出的 canonical 字符串与 sha256 必须完全匹配（T11/T23 门禁；不匹配即阻断合并）。

## 2. 配置信封（Ed25519）

```json
{"envelope_version":1,"alg":"Ed25519","kid":"test-2026-12","payload":{...},"sig":"<base64url_nopad(Ed25519(canonical(payload)))>"}
```

- 客户端内置 `kid → public_key`；未知 kid/alg → 拒绝导入（保留原配置）。
- payload 字段见 architecture.md v1.2 §8.3（ticket/server/token/network/targets/dns_presets/campuses/collect/upload/features）；**全部整数用整数**（无 float），时间用 UTC ISO8601（`...Z`）。
- 测试向量：`contract/vectors/config-envelope.test.json`（含 `public_key_b64` 与 `sig`，可直接用于 Rust 验签单测）。
- 长度边界：payload ≤ 32KB；`sig` 解码后 64 字节。

### 2.1 测试密钥注入（环境变量，服务端/客户端一致）

| 变量 | 值 | 说明 |
|---|---|---|
| `NET_TOOL_CONFIG_SIGNING_KEY` | base64(32B Ed25519 seed) | 仅服务端签名用；缺失 → API-04/05/06 返回 `503 signing_unavailable` |
| `NET_TOOL_TOKEN_KEY` | base64(≥32B) **或** 64-hex | HMAC 上传令牌密钥；可轮换（`kid` 映射）；服务端两种编码都接受（先试 hex，失败再 base64） |
| `NET_TOOL_DEFAULT_BASE_URL` | https URL | 构建期注入（D40）；测试可用 `http://127.0.0.1:<port>` |

> 测试密钥只在本机 `.test-secrets`；测试代码通过环境变量或该文件读取，**不得把 key 写入仓库**。
> 测试代码的注入优先级（服务端 `tests/_isolated_env.py` / 客户端测试共用）：① 已存在的环境变量 → ② `F:\sdu-ticket-system\.test-secrets\test-keys.json`（存在时）→ ③ 进程内随机生成临时密钥（不落盘）。**禁止硬编码任何私钥/HMAC key。**

## 3. HMAC 上传令牌（D39）

```text
payload_json = {"tid":<int>, "jti":"<uuid>", "kid":"<key id>", "exp":"<UTC ISO8601>"}
b64u_payload = base64url_nopad(canonical(payload_json))
mac          = hex(hmac_sha256(token_key, "v1." + b64u_payload + ":" + str(tid)))
token        = "v1." + b64u_payload + "." + mac
Header: Authorization: Bearer <token>
```

- 服务端：校验格式 → `kid` 映射 key（`hmac.compare_digest` 常量时间比较）→ 解析 payload（按收到的 b64u 解码，不重排）→ `tid` 对应工单存在/未终态 → `exp` 未过期（允许 ±60s）→ `net_tool_uploads` 中 `(token_jti, report_hash)` 不存在（幂等）且未超限。
- `tid` **只来自令牌**（API-07 路径无 ticket_id）。
- 样例：`contract/vectors/token-format.test.json`（验证需外部 HMAC key；T23 运行时生成临时 key 注入两端）。

## 4. 报告 hash（幂等键）

```text
report_hash = sha256(canonical(report_json)).hexdigest()
```

- canonical 规则同 D38；报告允许整数/字符串/布尔/数组/对象，**禁止 float**（客户端在生成报告时就保证；服务端收到后按同规则重算）。
- 幂等：同 `(token_jti, report_hash)` → 返回 200 + 已有短码，不新建报告、不返回 409。

## 5. 错误码（与 architecture §9.5/§9.10 一致）

| HTTP | code | 触发 |
|---|---|---|
| 400 | `invalid_code` / `expired` / `used` | 导入码无效/过期/已用 |
| 400 | `invalid_token` | 令牌格式/HMAC/kid/过期 |
| 400 | `invalid_payload` / `unsupported_schema` | 请求结构/报告 schema 不合法 |
| 403 | `token_ticket_mismatch` | 令牌 tid 与记录不一致/伪造 |
| 404 | `ticket_not_found` / `not_found` | 工单/资源不存在（含无权查看，防预言机） |
| 409 | `ticket_closed` | 工单已终态（**重复上传不返回此码**） |
| 413 | `too_large` | probe 报告 >2MB（web 快检仍 64KB） |
| 429 | `rate_limited` | 限流 |
| 503 | `package_missing` / `signing_unavailable` | 产物缺失/签名密钥未配置 |

## 6. 与任务的关系

| 任务 | 使用本契约 |
|---|---|
| T06 服务端签名 | §1/§2（签发）、§2.1 密钥 |
| T07 导入码/令牌 | §3、§5 |
| T08 上传/幂等 | §3、§4、§5 |
| T11 客户端验签/导入 | §1/§2、§5（导入侧错误） |
| T12 客户端上传 | §3、§4、§5（重试/兜底判定） |
| T23 契约测试 | 全部 + `contract/vectors/` |
