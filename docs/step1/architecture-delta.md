| 2026-12-14 | v1.3（人工验收回填） | 新增 **G22**（A03/A05/A06）：报告缺 `network.access`（采集有值、报告层丢字段）→ 报告/IPC 补 access 与 `system.collect_error`；down 网卡 `link_speed_kbps` 溢出值（18446744073709551）→ 过滤省略；系统信息采集失败无提示且渲染 0 值 → 重试+显式失败提示；OS 名称把 Win11 标成 Windows 10（build 26300）→ 按 build≥22000 归一；物理核恒 0 → GetLogicalProcessorInformationEx；独立模式新增「打开结果所在文件夹」（D47）。 |
| 2026-12-14 | v1.4（A06 复测回填） | 新增 **G23**（A06 关闭定位复测）：`classify_access` 把 `scan_status=denied` 当作“有无线硬件但无当前 AP” → 误判 `ap_offline`（C）并提前 return，导致预检明细为空、系统/链路/延迟/测速全部跳过。修订：`ap_offline` 以 `scan_status==ok` 为前置；`denied/no_hardware` 回落 `not_campus` 且继续采集；AP 离线分支补 `wifi` 预检步骤（UI「WiFi 信号」），不再显示“未返回预检明细”。 |
| 2026-12-14 | v1.5（WiFi 扫描回填） | 新增 **G24**（用户实机发现）：周边 AP 列表只显示 1 个，而系统视角 16 SSID/22 BSSID。根因：`wifi_snapshot_inner` 只读 `WlanGetNetworkBssList` 缓存、从不触发 `WlanScan`，缓存陈旧时只剩当前 AP。修订（D48）：主动扫描 + 等待/重试 + 跨接口 BSSID 去重 + 补 current + RSSI 降序 + 上限 64；定位被拒时立即降级不等待。实测同机 1 → 35。 |
| 2026-12-14 | v1.6（信道图） | 新增 **G25**（用户功能请求）：结果页 WiFi 卡片新增信道分布图（横轴信道/纵轴 RSSI，2.4G/5G/6G 分段，当前 AP 高亮，同信道错位，SVG tooltip；无数据占位），纯前端实现（D49），不改 IPC/Rust。 |
| 2026-12-14 | v1.7（信道图改为钟形曲线） | 新增 **G26**（用户按 ref.jpg 提出修改）：T34 首版为散点图；改为**每个 AP 一条钟形曲线**（中心=信道、峰高=RSSI、宽度按带宽映射、半透明填充+同色描边、峰顶 SSID 标注、当前 AP 高亮且最后绘制），频段切换 全部/2.4G/5G/6G，2.4G/5G 段等宽 + 省略号 + 稀疏刻度（D49 更新版）。 |
| 2026-12-14 | v1.8（信道图边缘处理修正） | 新增 **G27**（用户指正）：T36 先做 clipPath 裁剪（曲线被切断、仍可能压到边缘）；用户要求「宽度由带宽和不能超出边界共同确定、边缘压缩到 0」→ T37 改为**横向压缩**：σ_eff = min(σ_带宽, 可用半宽/3)，曲线外沿恰好不越界、最边缘压成尖峰；T36 的 clipPath 保留为防御，峰顶标签 clamp 保留。 |
# Step 1 架构精调记录（architecture-delta）

| 项目 | 内容 |
|---|---|
| 阶段 | Step 1：架构精调（阶段 1） |
| 版本 | v1.2（2026-12-13），对应 `docs/architecture.md` v1.2 / `docs/service_logic.md` v1.2 |
| 基线 | `docs/architecture.md` v1.1（Step 0 定稿） |
| 输入 | Step 0 架构 v1.1 / 业务逻辑 v1.1 / D01–D34 / Step 1 任务书 / 环境自检（`evidence/step1/env-check.txt`）/ 服务端仓库现状（origin/main `c201ee7`） |
| 结论 | **共 15 项精调（G1–G15）**：1 项范围变更（D35 macOS 移出 Step 1）、8 项新增决策（D36–D43）、6 项一致性修订；无接口不兼容变更，无需产品语义回退 |

## 1. 精调项总表

| # | 类型 | 精调项 | 原因 | 影响 | 决策 | 修改位置 |
|---|---|---|---|---|---|---|
| G1 | 范围变更 | **macOS 整个端移出 Step 1**（deferred to Step 2） | 用户决定：Mac VM 约 1 周内就绪但本阶段不等待；避免无实机验收的"假完成" | Step 1 只交付 服务端 + Windows + Android；A19 与 macOS 用例全部 deferred；平台 trait 保留 `Unsupported(deferred_to_step2)` | **D35** | architecture §0/§3.1/§3.4/§7.5/§8.2/§12.1/§13.2/§15/§16.4；service_logic 头部/§11/附录 B |
| G2 | 平台基线 | Android compile/targetSdk 35 → **37**；ABI **arm64-v8a + x86_64**（armv7 不做） | 已装 SDK 37 / Tauri 2.13 模板 / NDK 29；AVD 为 x86_64，验收必须有 x86_64 构建 | 构建脚本、CI 参数、APK 变体、A20 验收设备 | **D36** | architecture §3.1/§12.1/§16.3 |
| G3 | 契约精化 | 迁移编号以仓库实际 Alembic 链为准；2MB 上限只作用于 probe 路径（API-07/10），web-report 保持 64KB | 仓库 `ticket/migrations/` 实际编号未核对；现有 web 路径限制 64KB，混用会造成回归 | 服务端迁移任务先核对再编号；测试需分别覆盖 2MB 与 64KB | **D37** | architecture §9.5/§9.7/§10.1/§16.2 |
| G4 | 安全契约 | 配置 canonical JSON 精确化：`sort_keys=True, separators=(",",":"), ensure_ascii=False` UTF-8；嵌套排序；**禁止 float** | v1.1 只写"键排序、无空白、UTF-8"，Python↔Rust 实现易不一致；浮点序列化差异会导致验签失败 | 服务端签发与客户端验签共用固定测试向量；payload 数值只用整数 | **D38** | architecture §8.3/§11.2/§16.2 |
| G5 | 安全契约 | HMAC 上传令牌格式定义：`v1.<b64url(payload)>.<hex hmac_sha256>`，payload=`{tid,jti,kid,exp}`；限次由 `net_tool_uploads` 计数 | v1.1 只描述"令牌含 jti/有效期/次数上限"，无线上格式，服务端/客户端无法独立实现 | 服务端鉴权模块 + 客户端上传模块 + 契约测试 | **D39** | architecture §9.5/§11.2/§16.2 |
| G6 | 运维/构建 | 默认服务地址由构建期 `NET_TOOL_DEFAULT_BASE_URL` 注入；仅 debug/test profile 允许 loopback http；发布强制 https | 正式域名尚未提供；硬编码会阻塞测试/上线；D33 要求 https | 构建脚本必须注入；测试用本地服务端；正式域名后续提供 | **D40** | architecture §8.7/§16.3 |
| G7 | 测试边界 | Win10（内置固定版 WebView2）变体：两变体都构建，Win11 实机冒烟两者，Win10 实机验证标"未验证" | 本机无 Win10 环境；+120MB 固定版 WebView2 需要下载与打包验证 | 冒烟矩阵、report 风险与后续计划 | **D41** | architecture §12.1/§13.2/§16.2；test-plan |
| G8 | 服务端 | 新增 `net_tool_analyzer`，复用 `ticket/services/diag_analyzer.py` 判定规则与 issue 结构 | probe 报告 schema 与网页快检报告不同；不新增分析器则值班员面板无法展示/分级 | API-07/API-10/工单详情展示；分析器单元测试 | **D42** | architecture §9.5/§10/§16.2 |
| G9 | 契约范围 | API-12 只做**只读**列表/筛选（管理员 + 本校区工作人员） | v1.1 标"可选"；不明确会造成范围蔓延与越权风险 | 服务端任务收敛；权限测试 | **D43** | architecture §9.8/§16.2 |
| G10 | 一致性 | 文档头/仓库事实更新：main 基线 `6dccef8` + tag `step1-base` + `feat/net-tool-scanner`；服务端 `origin/main c201ee7` → `feat/net-tool-service` | v1.1 仍写"main 不承载提交 / 分支 fix/security_bug_fix / 本阶段不改代码" | 分支纪律、worktree、报告提交清单 | — | architecture 文档头/§16.1；本 delta §4 |
| G11 | 一致性 | §15 路线图重排：Step 1=server+Win+Android；Step 2=macOS；Step 3=上线/运维 | 原 Step 1–5 把 macOS 与 Android 放同一阶段（Step 4），与 D35 冲突 | 里程碑与工期估算 | — | architecture §15 |
| G12 | 一致性 | §3.4/§7.5/§8.2/§12.1/§13.2 的 macOS 行标 deferred；§13.1 测试分层补 Step 1 只跑 Win/Android | 避免"文档写了=已完成"的误读 | 评审与验收口径 | — | architecture 各节 |
| G13 | 一致性 | service_logic：Step 1 业务规则适用面（提权修复仅 Windows 桌面端；Android 走引导）、A19 deferred、验收口径 A01–A18/A20–A32 | 同上 | 验收矩阵、文案/分支测试范围 | — | service_logic 头部/§11/附录 A/B |
| G14 | 实现边界 | 配置签名/HMAC/默认地址的**测试密钥与占位地址**仅用于 Step 1；生产密钥/域名在 Step 3 注入 | 用户尚未提供生产域名与密钥托管方式；不得把测试密钥当生产用 | 构建/发布脚本、报告风险 | （D40 附带） | architecture §12.3/§16.3 |
| G15 | 测试边界 | macOS 用例在 11 类矩阵中逐条标 deferred，不执行、不计入 Step 1 通过率 | D35 的必然结果；避免通过率虚高 | test-plan、report 完成度表述 | （D35 附带） | docs/step1/test-plan.md（阶段 2 产出） |

## 2. 未变更的关键设计（评审时重点确认"没有被精调破坏"）

1. **不调用系统命令**：tracert/ping/WiFi/DNS/代理/系统信息全部平台 API；提权仅执行自研助手。Step 1 在 Windows/Android 上逐条落实（G15 之外无豁免）。
2. **通用包 + Ed25519 签名配置导入**（D26–D28）：Step 1 服务端不签名/不重打包；客户端内置公钥按 `kid` 验签；导入码一次性 + 离线签名配置双形态。
3. **独立模式**（D29）：无配置可诊断/修复/导出，不能自动上报；版本/日志走默认地址。
4. **报告模型**（D13）：复用 `DiagnosticReport(source=probe)`，短码 `DIAG-XXXXXX`，绑定后随工单永久，未绑定 24h 清理。
5. **服务端接口编号 API-01~12** 与路径不变（D37/D39/D43 只精化内部契约与范围，不改路径）。
6. **隐私边界**（D10）：不采集序列号/用户名/软件/进程；位置/扫描需授权；日志无 PII。

## 3. 接口兼容性结论

- **无破坏性变更**：API 路径/方法/错误码体系不变；新增的是令牌格式（D39）、规范化规则（D38，只影响实现细节）、2MB 分流（D37，probe 路径本来就要求 2MB）。
- **客户端/服务端可独立开发**：以 §9 + 本 delta 的 D38/D39 为准；双方用同一组固定测试向量（配置信封、令牌样例）做契约测试。

## 4. 仓库与分支基线（Step 1 实际执行）

| 仓库 | 基线 | 集成分支 | 任务分支 | worktree |
|---|---|---|---|---|
| scanner | `main @ 6dccef8`（tag `step1-base`） | `feat/net-tool-scanner` | `feat/net-tool-scanner/<task-id>` | `F:\sdu-ticket-system\.wt\scanner\<task-id>` |
| server | `origin/main @ c201ee7`（已含全部安全修复；本地 fix/security_bug_fix 为其祖先） | `feat/net-tool-service` | `feat/net-tool-service/<task-id>` | `F:\sdu-ticket-system\.wt\server\<task-id>` |

> 两仓库均不 push；`main` 只读；合并回 main 需用户确认。

## 5. 与 Step 0 决策的冲突检查

| 检查 | 结论 |
|---|---|
| D01（Step 0 不改代码） | Step 1 实施即改代码，属阶段推进，不算冲突；Step 0 文档仍保持历史表述 |
| D02（仓库/分支） | 修订为 tag + 集成分支 + 任务 worktree（G10）；服务端基线由 fix 分支改为 origin/main（安全性不降级：origin/main 已含全部修复） |
| D08（平台基线 macOS/Android） | macOS 移出（D35）；Android API 35→37（D36） |
| D20（测试资源：Mac VM/Android VM/Windows 实机） | macOS 部分 deferred（D35）；Android 用 AVD，Win10 变体受限（D41） |
| D22/D26–D34（下发/签名/协议/独立模式/默认地址） | 全部保留，仅 D38/D39/D40 精化实现契约 |
| D33（版本/日志走默认地址） | 保留；地址注入方式明确为 D40 |

## 6. 评审放行条件（阶段 1 验收）

- [ ] architecture.md / service_logic.md 全文一致，无 v1.1 遗留的"macOS 已完成"表述；
- [ ] 所有 macOS 章节/行/用例均有 deferred 标注，且 §16.4 列出保留点；
- [ ] D35–D43 可追溯（§2 决策表 + §16 + 本 delta + 服务端/客户端任务）；
- [ ] 接口契约（§9）与数据模型（§10）无未定义字段；D38/D39 给出可实现的定义；
- [ ] 评审子 agent（rev-arch）问题清单全部处理或记录接受；
- [ ] 无"本阶段不改代码"等过期表述。

## 7. 变更记录

| 日期 | 版本 | 变更 |
|---|---|---|
| 2026-12-13 | v1.0 | 阶段 1 精调首版：G1–G15、D35–D43、macOS deferred、契约精化与一致性修订 |
| 2026-12-13 | v1.1 | M1 端到端冒烟发现 **G16 / D44**：architecture §6.1 预检只定义 A/B/C（A=校内可达但无公网），未定义「全部正常」；实现用 classification=A + status=internet_ok 表达正常，导致服务端分析器把正常设备判为 bad。修订：§6.1 增补第 4 态 ok（或 status 作为权威判定），analyzer/值班员/UI 统一按 status 判正常；T16 落实。 |
| 2026-12-13 | v1.2（实现后回填） | 新增 **G17–G21**：G17 `collect_full` IPC 投影为 §2A 嵌套形状（原扁平结构会使 Windows 结果页崩溃，已修+回归测试）；G18 未上传报告续传命令 pending_report_get/retry/discard（命令 16→19，契约 §2.10 回填，D45）；G19 剪贴板/opener 改用官方 Tauri 插件并收紧 capabilities；G20 Win10 变体本地验证需官方 Fixed Version 运行时（当前用本机 Evergreen 副本验证打包路径，真机仍 UNVERIFIED）；G21 A31 仅 debug 仿真钩子（D46，产品行为不变）。 |