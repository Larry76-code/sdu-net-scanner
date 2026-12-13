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


### 2.10 未上传报告续传（T27 / A18，命令总数 19）

`invoke("pending_report_get")` → `null` 或
```json
{"bytes":1234,"ticket_no":"ZX-...","created_at":"2026-12-13T05:00:00Z"}
```

`invoke("pending_report_retry")` → `UploadResult`（复用 pending 的同一 bytes/hash 上传；成功清除 pending 并返回上传成功结果；失败保留 pending，`ok:false` + `saved_path` 指向 pending 文件）

`invoke("pending_report_discard")` → `null`（清除 pending）

事件：`pending_report_found` payload = `{"bytes","ticket_no","created_at"}`（启动时若存在未上传报告则 emit；UI 展示「继续上传 / 重新采集 / 丢弃」）。

> 触发：采集完成即落盘 pending（退出未上传）、上传前落盘、上传失败/独立模式导出保留、上传成功/丢弃清除。
## 2A. M2（Windows 全量）命令扩展（T16/T17/T18 共用）

> 本节为 M2 的共享边界：impl-core 按此实现 Rust，impl-ui 按此实现 UI（先用 mock 数据 + 组件测试，T20 接真实命令）。字段 snake_case，时间 ISO8601，**禁止 float**（坐标精度/速率如为小数，统一用整数表示：`accuracy_dm`=分米、`rate_kbps`=千比特/秒）。

### 2A.1 collect_full
`invoke("collect_full", { targets?: [{key,host}], timeout_ms?: 90000 })` → `CollectFull`：
```json
{
  "run_id":"run-2", "started_at":"...", "finished_at":"...", "cancelled":false,
  "precheck": {"classification":"A|B|C", "steps":[{"key":"gateway","ok":true,"rtt_ms":3,"error":null}]},
  "network": {
    "access":"campus_wifi|campus_wired|not_campus|ap_offline|no_network",
    "adapters":[{"name":"WLAN","type":"wifi|ethernet|virtual|vpn","mac":"..","driver":{"name":"..","version":"..","date":".."},
                 "status":"up|down","link_speed_kbps":866700,"ipv4":["10.0.0.5"],"gateway":"10.0.0.1","dns":["10.2.12.153"],"mtu":1500,"is_virtual":false}],
    "routes":[{"dst":"0.0.0.0/0","gateway":"10.0.0.1","iface":"WLAN","metric":0}],
    "proxy":{"enabled":true,"type":"http|socks|pac","host":"127.0.0.1","port":7890,"pac":"","sources":["wininet"],"reachable":false},
    "dns":{"servers":["10.2.12.153"],"queries":[{"server":"10.2.12.153","ok":true,"rtt_ms":9}],"doh":{"detected":false,"evidence":[]}}
  },
  "wifi": {"scan_status":"ok|denied|no_hardware","current":{"ssid":"sdu_net","bssid":"..","rssi_dbm":-55,"frequency_mhz":5745,"channel":149,"width_mhz":80,"standard":"11ax","security":"WPA2-Enterprise","link_speed_kbps":866700}|null,
            "scan":[{"ssid":"sdu_net","bssid":"..","rssi_dbm":-55,"frequency_mhz":5745,"band":"2.4G|5G|6G","channel":149,"width_mhz":80,"standard":"11ax","security":"..","hidden":false}]},
  "location": {"primary":{"source":"system|cell|wifi|ip|manual","lat_e6":36670000,"lng_e6":117050000,"accuracy_dm":300,"timestamp":"..."}|null,
               "all_sources":[],"manual":{"campus_code":"ZX","building":"3号楼","room":"301"}|null,"ap_fingerprint":null},
  "system": {"collect_error":null,"device":{"manufacturer":"..","model":"..","type":"laptop|desktop|phone"},"cpu":{"model":"..","arch":"x86_64","cores_physical":8,"cores_logical":16},
             "memory_total_mb":16384,"disk_total_gb":512,"disk_free_gb":200,"gpu":"..","battery":{"present":true,"percent":80,"charging":true},
             "os":{"name":"Windows 11","version":"10.0.22631","build":"..","vm":false},"time":{"timezone":"Asia/Shanghai","local":"...","utc_offset_min":480,"skew_sec":2,"uptime_seconds":12345},
             "display":{"screen":"1920x1080@1","language":"zh-CN"}},
  "perf": {"targets":[{"key":"gateway","host":"10.0.0.1","method":"icmp|tcp","sent":10,"received":9,"loss_pct":10,"min_ms":2,"median_ms":3,"p90_ms":5,"max_ms":8,"jitter_ms":1}]},
  "traceroute": [{"key":"gateway","target":"10.0.0.1","family":"v4|v6","method":"icmp|udp","reached":true,"hops":[{"ttl":1,"addrs":["10.0.0.1"],"sent":5,"recv":5,"loss_pct":0,"min_ms":2,"median_ms":3,"max_ms":5,"jitter_ms":1}]}],
  "speed": {"status":"ok|unreachable|skipped","down_kbps":92300,"up_kbps":8100,"ping_ms":8,"jitter_ms":2,"server":"test.sdu.edu.cn","elapsed_ms":10500}
}
```
- 进度事件 `collect_progress`（同 §3），M2 的 stage ∈ `precheck|adapters|system|wifi|location|perf|traceroute|speed|done`。
- 取消：`invoke("cancel_collect", { run_id })` → `{cancelled:true}`；已完成的阶段保留（B9）。
- 降级语义：WiFi 被拒→`scan_status=denied`；无无线网卡→`no_hardware`；测速失败→`speed.status=unreachable`；ICMP 被屏蔽→`method=tcp`。

> **T30 回填（人工验收 A03/A05/A06）**：`network.access` 为接入方式（结论摘要显示「接入方式」，`not_campus` 附 B2 提示但不阻断）；`link_speed_kbps` 未知/异常（0 或 >10^12，如 down 网卡）在 IPC/report 中**省略**（不输出 18446744073709551 这类溢出值）；`system.collect_error` 为 `string|null`，非 null 时 UI 只显示「系统信息采集失败（可重试）」，不渲染 0 核/0MB/0GB；`system.cpu.cores_physical` 由 `GetLogicalProcessorInformationEx` 真实填充，`os.name` 按 build≥22000 归一为 Windows 11。
> **T32 回填（A06 复测）**：`precheck.steps[].key` 增加 `wifi`（仅 AP 离线时出现的可解释步骤，UI 显示「WiFi 信号」）；`ap_offline` 判定以 `wifi.scan_status == "ok"`（权威扫描）为前置条件，`denied/no_hardware` 一律回落 `not_campus` 且**继续采集全部分区**。
> **T33 回填**：`wifi.scan` 由**主动 `WlanScan`**（每接口触发 + ~2.5s 等待 + <3 条时重试）产生，跨接口按 BSSID 去重并补 current AP，RSSI 降序，上限 64 条（采集内部）／50 条（报告裁剪）；`scan_status=denied` 时跳过等待立即降级。

### 2A.2 fix_detect
`invoke("fix_detect")` →
```json
[{"key":"clock","abnormal":true,"detected":{"skew_sec":300},"needs_privilege":true,"options":[{"id":"sync","label":"立即同步"}]},
 {"key":"proxy","abnormal":true,"detected":{"enabled":true,"reachable":false},"needs_privilege":true,"options":[{"id":"disable","label":"禁用代理"},{"id":"set","label":"设置新代理","requires_value":"host:port"}]},
 {"key":"dns","abnormal":true,"detected":{"servers":[".."],"ok":false},"needs_privilege":true,"options":[{"id":"preset","label":"使用预设 DNS","values":["10.2.12.153","223.5.5.5"]},{"id":"custom","label":"自定义","requires_value":"ip"}]}]
```
- Android 上 `needs_privilege` 能力不可用时返回 `options:[{"id":"guide","label":"去设置中修改"}]`（只检测+引导）。

### 2A.3 fix_apply
`invoke("fix_apply", { key, option_id, value? })` →
```json
{"key":"dns","result":"fixed|changed|disabled|failed|denied|skipped","detail":"...","original":{"servers":[".."]},"restored":false}
```
- 规则：先验证可达（新代理/新 DNS）再应用；失败/取消必须回滚并 `restored=true`；每步写报告 `fixes`。

### 2A.4 location_manual_set
`invoke("location_manual_set", { campus_code, building, room })` → `{ok:true}`（写入当前报告草稿，供定位兜底）。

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
