# contract/ —— 客户端 ↔ 服务端跨语言契约向量

> 本目录放 **Step 1 配置签名 / 令牌 / 报告 hash 的跨语言（Python ↔ Rust）契约向量**，供 T06（服务端签名）、T11（客户端验签）、T23（契约测试）共用。

## 文件

| 文件 | 内容 | 是否含密钥 |
|---|---|---|
| `vectors/canonical-json.json` | D38 canonical JSON 用例：payload → canonical UTF-8 + sha256 | 否 |
| `vectors/config-envelope.test.json` | 一个合法签名信封（含 `public_key_b64` 与 `sig`） | 否（只有公钥/签名） |
| `vectors/token-format.test.json` | HMAC 令牌格式样例（payload/b64url/token） | 否（HMAC key 不提交） |
| `test-keys.json`（**不在仓库**） | 测试私钥 seed + HMAC key，位于 `F:\sdu-ticket-system\.test-secrets\` | — |

## 生成/再生成

```powershell
pwsh scripts/gen-test-keys.ps1            # 首次：生成密钥 + 向量
pwsh scripts/gen-test-keys.ps1 -Force     # 重新生成密钥（旧向量签名随之失效，需一并提交）
```

## 使用约定

1. **canonical 规则（D38）**：`json.dumps(payload, sort_keys=True, separators=(",",":"), ensure_ascii=False)` 的 UTF-8 字节；嵌套对象同样排序；**payload 禁止 float**。
2. 客户端（Rust）实现必须对 `vectors/canonical-json.json` 的**每个用例逐字节**产出相同 canonical 字符串，并匹配 sha256；不匹配即阻断合并。
3. 验签：用 `config-envelope.test.json` 的 `public_key_b64` 验签，payload 必须按其 canonical 字节重算。
4. 令牌：`v1.<base64url_nopad(payload_json)>.<hex hmac_sha256(key, "v1."+b64u+":"+tid)>`；跨语言测试由 `scripts/run-contract-tests.ps1`（T23）在运行时生成临时密钥并注入两端，**不提交 HMAC key**。
5. 证据：`evidence/step1/keys-fingerprint.txt` 只记录公钥与指纹。

## 安全红线

- 禁止把 `test-keys.json`、私钥 seed、HMAC key、生产 kid 私钥提交到任何仓库。
- 本目录的测试密钥**仅用于本机测试**；生产密钥由运维在 Step 3 注入（`NET_TOOL_CONFIG_SIGNING_KEY`/`NET_TOOL_TOKEN_KEY`）。
