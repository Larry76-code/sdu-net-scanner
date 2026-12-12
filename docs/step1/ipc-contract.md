# 客户端 IPC 契约（ipc-contract.md）

> **共享边界（主 agent 维护）**：Rust 命令（`invoke`）与前端 TS 类型必须严格按本文档实现。字段一律 **snake_case**（与配置/报告 JSON 一致）；时间 ISO8601 UTC；禁止 float（D38）。
> 适用任务：T11/T12/T13（Rust）、T14/T18（前端）、T15（集成）。

## 1. 错误约定
- 所有命令返回 `Result<T, AppError>`；`AppError` 序列化为 `{"code": "...", "message": "..."}`。
- 错误码（IPC 层）：`config_invalid`、`config_tampered`、`config_expired`、`config_code_expired`、`config_code_used`、**`config_ticket_closed`**（导入时工单已结束）、`config_network`、`config_server_unsafe`、`collect_failed`、`upload_failed`、`upload_token_expired`、`upload_ticket_closed`、`export_failed`、`internal`。
- 前端不得把错误码直接展示给用户，需映射 service_logic §6 文案。

## 2. 命令

### 2.1 app_info
`invoke("app_info")` →
```json
{"name":"sdu-net-scanner","version":"0.1.0","platform":"windows","platform_status":{"kind":"supported"}}
```
- `platform_status` **必填**：`{"kind":"supported"}` 或 `{"kind":"unsupported","reason":"deferred_to_step2"}`（macOS 构建，D35；前端显示"本平台暂不支持"）。T15 前 Rust 必须补该字段。

### 2.2 config_current
`invoke("config_current")` → **独立模式必须返回 `null`**（不是 `{mode:"standalone"}` 对象），或已配置时返回
```json
{"ticket_no":"ZX-20260308-0001","campus_code":"ZX","campus_name":"中心校区","server_host":"net-tool.test.invalid","expires_at":"2026-12-20T00:00:00Z","kid":"test-2026-12","mode":"standalone|configured"}
```

### 2.3 config_import_preview
`invoke("config_import_preview", { text })` → 
```json
{"import_id":"imp-1","kind":"import_code_link|offline_envelope|raw_code","ticket_no":"...","campus_code":"ZX","campus_name":"...","server_host":"...","expires_at":"...","kid":"...","requires_network":true,"warnings":[]}
```
- 内部：解析深链/剪贴板文本 → 若 `kind=import_code*/raw_code` 则联网换取签名配置 → **验签（Ed25519 + kid）** → 返回预览（**不落盘**）。
- `srv` 域名必须在白名单内且 https（§8.4），否则 `config_server_unsafe`。

### 2.4 config_import_confirm
`invoke("config_import_confirm", { import_id })` → `CurrentConfig`（同 2.2）。用户确认后才保存；覆盖旧配置（D30）。

### 2.5 config_clear
`invoke("config_clear")` → `null`（进入独立模式）。

### 2.6 collect_minimal
`invoke("collect_minimal")` → `CollectSummary`（M1 最小采集：网卡 + 系统信息 + 预检；M2 扩展）
```json
{"run_id":"run-1","started_at":"...","finished_at":"...","precheck":{"classification":"A|B|C","steps":[{"key":"gateway","ok":true,"rtt_ms":3}]},
 "adapters":[{"name":"WLAN","type":"wifi","mac":"...","ipv4":["10.x.x.x"],"gateway":"10.x.x.1","dns":["10.2.12.153"]}],
 "system":{"os_name":"Windows 11","os_version":"10.0.26300","arch":"x86_64"},
 "cancelled":false}
```
进度事件：`emit("collect_progress", {"run_id":"run-1","stage":"precheck|adapters|system|done","pct":0-100,"message":"..."})`。

### 2.7 report_build_and_upload
`invoke("report_build_and_upload")` →
```json
{"ok":true,"code":"DIAG-ABC123","ticket_no":"ZX-...","ticket_url":"/tickets/123","verdict_level":"ok|warn|bad","summary":"...","issue_count":4,"report_bytes":12345,"report_hash":"..."}
```
失败：`{ok:false,"saved_path":"C:\\...\\report-....json","error":{"code":"upload_failed","message":"..."}}`（兜底导出，BR-12）。

### 2.8 report_export
`invoke("report_export")` → `{"path":"...json","bytes":12345}`（独立模式/上传失败用）。

### 2.9 version_check
`invoke("version_check")` → `{"latest":"0.2.0","min_supported":"0.1.0","download_page":"/net-tool","default_base_url":null}`；失败返回 `null`（静默降级）。

## 3. 事件
| 事件 | payload | 说明 |
|---|---|---|
| `collect_progress` | `{run_id, stage, pct, message}` | 采集进度 |
| `import_pending` | `{import_id, preview}` | 深链/剪贴板收到配置时（前端弹确认） |

## 4. 前端要求（T14/T18）
- 纯 TS + 原生 DOM（无框架、无 CDN）；M3 风格 token 已在 `src/styles/tokens.css`。
- 页面：导入确认 / 连接检查 / 采集进度 / 结果摘要 / 上传（成功·失败兜底·独立模式）/ 设置。
- 文案严格用 service_logic §6 关键文案；M1 允许精简视觉但**错误文案必须完整**。
- Vitest：对上述命令做 mock（`vi.mock("@tauri-apps/api/core")`），覆盖导入确认、上传失败兜底、独立模式导出三条路径。
