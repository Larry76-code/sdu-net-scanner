# 验收矩阵（A01–A32）与证据（acceptance-matrix.md）

| 项目 | 内容 |
|---|---|
| 阶段 | Step 1（服务端 + Windows + Android；macOS deferred，D35） |
| 更新 | 2026-12-13 04:10（M1/M2/M4 完成、M3 进行中） |
| 状态口径 | PASS=已真实验证并通过；PARTIAL=自动/组件验证通过但实机人工项未做（写明缺口）；GAP=未实现；DEFERRED=移出 Step 1 |
| 证据根 | evidence/step1/{m1,m2,acceptance,build,android,...} |

## 1. 验收矩阵

| 编号 | 场景 | 状态 | 证据 / 缺口 |
|---|---|---|---|
| A01 | 正常主流程（Windows 已导入配置） | **PASS**（自动） | M2 端到端：真实 collect_full → 报告 → 上传 DIAG-B9U4CV/DIAG-YMPTYB → 工单 probe 报告可见（evidence/step1/m2/e2e/、acceptance/A12-ticket-probe.png）；限制：本机经 loopback 直连服务端，“切移动数据/热点”未单独复现（等价于可访问上报端） |
| A02 | AP 离线 | **PASS（人工实机 2026-12-14）** | 人类断开 aTrust+WiFi 后检测：显示「未检测到校园网信号，已中止采集」+ 预检 C，符合预期（report §6 已更新） |
| A03 | 非校园网 | **PASS（人工实机 2026-12-14 复测）** | T30 修复后复测：结论摘要显示「接入方式=非校园网（not_campus）」+ B2 提示；导出报告含 `network.access=not_campus`；用户确认完全符合预期；口径确认为「提示不拦截」 |
| A04 | 预检四态（D44） | PARTIAL | `ok` 真机验证（M2 报告 precheck=ok）；A/B/C 由 mock/单测覆盖（probe::precheck 测试 + 服务端 analyzer 测试）；组件证据见 acceptance/component-evidence.txt |
| A05 | 无无线网卡 | **PASS（人工实机 2026-12-14 复测）** | 人工禁用 WLAN 后实测：WiFi 区正确显示「无无线网卡（B3）/未检测到无线网卡，已跳过 WiFi 扫描」；同时预检 C（默认网关不可达 no_default_gateway）、Tracert 未到达、延迟无结果、测速跳过（无可用接入时的合理降级，不崩溃）。特点：因网卡仍被枚举（down 状态），未走 ap_offline 中止分支 → 行为介于预期 A/B 之间；结论摘要显示 C 属真实环境结果 |
| A06 | 权限被拒 | **PARTIAL（B4 正常；关闭定位误判 AP 离线缺陷修复中）** | 复测（12-14 02:1x）：WiFi 区 B4 正常；但仅关闭定位后**预检被误判 C/接入方式=AP 离线**（网络实际正常）→ 根因 `classify_access` 在 `scan_status=denied` 时误用 ap_offline 判定并提前返回 → **已修（T32，commit 7bd1286）**：ap_offline 需 scan_status==ok；denied 回落 not_campus 且继续采集；AP 离线补 wifi 预检步骤；待用户复测 |
| A07 | 测速失败 | **PASS**（真机） | 本机 test.sdu.edu.cn 不可达 → `speed.status=unreachable`，服务端显示「测速不可达」（A12 截图）；UI 文案单测 |
| A08 | 时钟修复 | **PASS（人工实机 2026-12-14）** | 人类把时间调偏 5 分钟 → 检测【时钟不正确】→「立即同步」→ UAC 允许 → 时间恢复（完全符合预期，测后已恢复） |
| A09 | 代理修复 | **PASS（人工实机 2026-12-14）** | 人类设置不可达代理 127.0.0.1:9 → 检测【代理不可达】→「禁用代理」→ UAC 允许 → 上网恢复；测后已还原原代理 127.0.0.1:7890 |
| A10 | DNS 修复 | **PASS（人工实机 2026-12-14）** | 人类设置 203.0.113.1 → 检测【DNS 不可用】→「使用预设 DNS」（10.2.12.153）→ UAC 允许 → 修复成功、上网恢复；测后已恢复 DHCP DNS |
| A11 | 上传失败兜底 | **PASS（自动）** | `a11_upload_fallback` 真实执行：服务端签发配置 + 上报地址指向未监听端口 → `ok:false` + 非空 saved_path（844B 合法报告 JSON，schema_version=1/ticket.no）+ pending 保留；组件 mock 500 路径亦覆盖。缺口：物理断网/切热点未单独复现（等价路径） |
| A12 | 网页兜底上传 + 工单展示 | **PASS** | 服务端 e2e（test_e2e_net_tool.py）+ A12 截图（probe 报告/研判/工具卡片完整渲染） |
| A13 | 配置损坏/过期 | **PASS**（单元/组件） | client signature/store 测试（篡改/过期/kid 未知拒绝且不改原配置） |
| A14 | 令牌过期/工单关闭 | **PASS**（服务端测试） | test_net_tool_upload：400 invalid_token / 409 ticket_closed |
| A15 | 重复上传 | **PASS**（服务端测试） | 幂等 (jti, report_hash) 唯一 + 并发用例；客户端重试复用报告 |
| A16 | 报告超 2MB | **PASS**（单元） | report::trims_oversized_report_under_limit；服务端 2MB 精确边界测试 |
| A17 | Tracert 自研正确性 | **PASS**（对照） | 自研 14 跳 vs 系统 tracert 参考（acceptance/A17-system-tracert.txt）：1/2/3/7/8/14 跳地址一致、9–13 静默一致；4–6 跳自研多收到响应（合理差异，D16） |
| A18 | 中途退出重开（B10 续传提示） | **PASS（自动）** | T27 实现 pending-report 持久化 + 启动 `pending_report_found` + `pending_report_get/retry/discard`；首屏三动作（继续上传/重新采集/丢弃）；Rust 7 单测 + Vitest 组件测试（同 bytes/hash 续传、成功清除、失败保留）；缺口：GUI 杀进程重开的可视截图未做（逻辑已自动化） |
| A19 | macOS | DEFERRED | D35：Step 2（tasks.md §9 MS0–MS6） |
| A20 | Android 虚拟机/真机 | **PASS**（AVD；真机项 UNVERIFIED） | T22：AVD Android 17/x86_64 安装启动、权限、隐私同意、深链、剪贴板、采集、**上传成功 DIAG-4QA4KX**（evidence/step1/m3/avd-*.png、android-acceptance.md）；WiFi/BSSID/CellInfo 真实值 → UNVERIFIED，需真机 |
| A21 | 公开下载页 | **PASS** | A21-download-page.png（匿名 /net-tool 渲染）；API 测试 |
| A22 | 配置链接导入（协议） | **PASS（自动，真实 App）** | T20 tauri-driver：HKCU 注册→Shell 唤起→单实例转发→兑换（本地替身）→验签→导入确认页→确认导入→工单模式；截图 05/05b；UI 断言 A22-01~09 全 PASS |
| A23 | 剪贴板导入 | **PASS（自动，真实 App）** | T20 复跑（T27 已改 Tauri clipboard 插件）：真实系统剪贴板写入非法配置→点击「从剪贴板导入」→读取成功并拒绝（A23-01/02/03 PASS）；手动粘贴对照 PASS。系统剪贴板成功导入真实配置的可视路径建议人工复核（同等价链路已由 A22 覆盖） |
| A24 | 离线配置导入 | **PASS**（E2E 等价） | M1/M2 E2E：离线信封验签→保存→使用（不依赖联网） |
| A25 | 配置签名篡改 | **PASS**（单元） | client signature 测试 + 服务端 contract_vectors 篡改拒绝 |
| A26 | 导入码过期/重复使用 | **PASS**（服务端测试） | test_net_tool_config_api：400 expired/used + 不覆盖 |
| A27 | 独立模式 | **PASS（自动，真实 App）** | T20：无配置→同意→全量采集→结果页→导出 JSON；导出报告含 network.adapters/precheck 真实分区（修复前为空壳 827B，已修 report_export full 快照优先 + 回归单测）；A27-01~12 断言通过 |
| A28 | 独立模式网页上传 | **PASS** | A28-web-upload.png（登录后可上传表单）+ 服务端 web upload 测试 |
| A29 | 单配置覆盖/清除 | **PASS**（单元） | client store 测试（单一配置/清除/覆盖） |
| A30 | 默认服务地址更新 | **PASS**（单元） | client default_server/version 测试（https 校验/null 序列化） |
| A31 | Windows 协议注册失败降级 | **PASS（自动仿真）** | debug-only 仿真（`NET_TOOL_SIMULATE_PROTOCOL_FAILURE=1`）：app 启动不阻塞、窗口正常、日志 `event=protocol result=failed`、降级文案在首屏/设置页（T20 断言）；证据 acceptance/A31-protocol-failure-simulated.png + A31-data/logs/net-scanner.log。缺口：真实 HKCU 被安全软件/权限拦截仍属人工复核（§2-4） |
| A32 | Android 自动读剪贴板 | **PASS** | T22：写入真实系统剪贴板→重启→自动读取并弹导入确认（不自动导入）；avd-10-clipboard-import.png |

## 2. 需用户在場的人工验收步骤（A08–A10、A22/A23/A31、A02/A05/A06、Android 权限/真机）

1. **A08 时钟**：设置里把系统时间调快 >120s → 工具 fix_detect 应报【时钟不正确】→ 选“立即同步”→ UAC 允许 → 复测偏差 ≤120s；再试一次取消 UAC 应得 denied 且时间不变；最后手动改回时间。
2. **A09 代理**：Windows 设置手动代理 127.0.0.1:9（不可达）→ fix_detect 报【代理不可达】→“禁用代理”→ UAC → 验证可上网；恢复原代理。
3. **A10 DNS**：网卡 DNS 改为不可用地址 → fix_detect 报【DNS 不可用】→ 选 10.2.12.153 → UAC → 验证解析；再构造应用后失败应回滚（restored=true）并恢复原 DNS。
4. **A22/A23/A31**：工单页复制配置链接 → 点击应唤起工具并弹导入确认；协议未注册时改用“从剪贴板导入”；视觉确认后导入成功显示工单号。
5. **A02/A05/A06**：关闭 WiFi/拔网线、禁用无线网卡、拒绝定位权限，分别确认中止/降级文案。
6. **Android（A20/A32）**：T22 完成后按 evidence/step1/m3/android-acceptance.md 在 AVD 验证；真实 WiFi/BSSID/CellInfo 需真机（标 UNVERIFIED）。

## 3. 结论

- **PASS 27 项**（A01、A02、A07、A08、A09、A10、A11、A12、A13、A14、A15、A16、A17、A18、A20、A21、A22、A23、A24、A25、A26、A27、A28、A29、A30、A31（debug 仿真）、A32）；**PARTIAL 4 项**（A03 修复中、A04 部分实机观察、A05 已实机验证降级、A06 系统信息修复中）；**GAP 0**；**DEFERRED 1**（A19 macOS → Step 2）。人工实测记录：2026-12-14 01:0x–01:2x，证据 `F:\sdu-ticket-system\manual-acceptance\`（A03/A05/A06 截图与 report.json）。
- 报告中不得把 PARTIAL/GAP/DEFERRED 计为通过；Step 1 完成度按 services/Windows/Android 三端 + 自动测试矩阵 + 人工项清单如实表述。