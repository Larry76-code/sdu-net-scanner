# sdu-net-scanner 架构设计（Step 0 设计 + Step 1 精调）

| 项目 | 内容 |
|---|---|
| 阶段 | Step 0：技术栈与技术架构设计（已完成）；Step 1：架构精调 + 服务端/Windows/Android 工程实现（进行中） |
| 文档版本 | v1.2（2026-12-13：Step 1 架构精调；**D35 macOS 整体移出 Step 1**；新增 D36–D43） |
| 上一版本 | v1.1（2026-12-13：通用安装包 + 签名配置导入；取消按工单打包） |
| 仓库 | `F:\SDU-Ticket-System\sdu-net-scanner`：Step 0 基线 `main @ 6dccef8`（tag `step1-base`）；Step 1 集成分支 `feat/net-tool-scanner`（worktree `F:\sdu-ticket-system\.wt\scanner\integration`）；任务分支 `feat/net-tool-scanner/<task-id>`；**不 push** |
| 服务端仓库 | `F:\SDU-Ticket-System\sdu-ticket-system`：Step 1 集成分支 `feat/net-tool-service`，基于最新 `origin/main @ c201ee7`（已含全部安全修复提交）；任务分支 `feat/net-tool-service/<task-id>`；`main` 只读、**不 push** |
| 关联文档 | service_logic.md（业务逻辑与业务逻辑图）、docs/step1/architecture-delta.md（精调项与原因） |
| 本阶段产出 | Step 0：`architecture.md`、`service_logic.md`、接口契约与数据模型草案；Step 1：服务端 + Windows + Android 实现、测试与验收（见 §16、docs/step1/） |
| 状态 | 需求经 6 轮问答澄清（D01–D34）+ Step 1 新增 D35–D43；关键技术在 Windows 开发机实测（§13.5）；**macOS deferred to Step 2** |

---

## 0. 摘要（TL;DR）

- **Step 1 范围（D35，2026-12-13 变更）**：只实现 **服务端（sdu-ticket-system）+ Windows 客户端 + Android 客户端**；**macOS 整个端 deferred to Step 2**——本阶段不实现、不构建、不验收 macOS，仅保留 `platform` trait / 目录边界 / 能力矩阵，Step 2 在 macOS VM 就绪后直接插入实现。Step 1 完成定义、平台基线与 deferred 保留点见 §16。
- **产品形态**：面向报修学生的桌面/移动端**向导式**工具（只保留学生向导，不做值班员高级面板），中文界面、离线可用、无 CDN 依赖；**未导入工单配置也可独立诊断**（不能自动上报，导出 JSON 后网页登录手动填写工单号上传）。
- **技术栈**：**Tauri 2.x（Rust 后端 + WebView 前端，一套 UI 跑 Windows / macOS / Android）**。前端 TypeScript + 原生 HTML/CSS（复用工单系统设计语言），后端 Rust 负责全部采集、探测与修复。
- **关键约束**：**不调用任何系统命令**（tracert 自研；ping、网卡、WiFi、系统信息、DNS、代理全部走平台 API）。Windows 逐跳探测已用 `IcmpSendEcho2 + IP_OPTION_INFORMATION.Ttl` 实测（无提权，与系统 tracert 一致）。
- **下发（v1.1 变更）**：**通用安装包一次构建、公开下载页分发**（不再按工单打包注入）；工单页提供「复制配置链接 / 复制离线配置」，工具通过**自定义协议 `sdunetscanner://`（优先）或剪贴板**导入**服务端签名**的配置；配置含工单 ID + HMAC 上传令牌 + 上报服务端地址 + 参数快照。**服务端不做任何二进制签名/重打包**。
- **配置真实性**：配置使用 **Ed25519 签名**（服务端私钥签名、客户端内置公钥验签，`kid` 支持轮换）；无需代码签名证书。
- **上传**：导入配置后，采集完成切移动数据/热点，工具校验互联网与上报服务器可达，带令牌自动绑定工单；报告复用现有 `DiagnosticReport`（`source=probe`、短码 `DIAG-XXXXXX`、上限 2MB、绑定后随工单永久）。无配置/上传失败时导出 JSON，登录网页「上传离线报告」手动选择/填写工单号绑定。
- **版本检查与日志**：走**内置公开默认服务地址**（版本检查响应可下发新的默认地址并持久化），与配置中的上报地址解耦；日志不含 PII、可关闭。
- **快速修复**：时钟（>120s）、代理不可达、DNS 不可用；桌面端提权修复（UAC/sudo + 用户确认 + 回滚），Android 只检测与引导；**ARP 攻击检查按用户决定取消**。
- **代码签名**：无 Windows 证书、无 Apple Developer ID，接受 SmartScreen/Gatekeeper 拦截并提供放行说明；Android 用固定自签名 keystore 在**构建时签名一次**（服务端不签名）。
- **Step 0 不改代码**：服务端接口与数据模型以契约/草案形式写在本文档；**Step 1 起进入实现**（D35，见 §16）。
## 1. 背景与目标

### 1.1 要解决的问题

现有纯网页「网络快检 / 深度诊断」（`/help/diag`）受浏览器沙箱限制，无法完成：

1. **离线获取诊断信息**：浏览器必须先能打开工单系统页面才能跑诊断，而故障现场经常连不上互联网；
2. **信息收集不详细**：浏览器拿不到网卡型号/驱动/配置、扫不到周边 WiFi/BSSID、拿不到真实系统信息，也不能做真正的 ICMP 探测与逐跳链路；
3. **无法执行本地修复**：改 DNS、时间、代理都需要系统权限，浏览器做不到。

### 1.2 目标（需求 → 能力映射）

| 需求 | 本工具实现方式 |
|---|---|
| 1.1 网卡信息（型号、驱动、配置） | 平台 API：适配器列表、驱动名/版本/日期、IP/掩码/网关/DNS/MTU/速率/双工/MAC/状态 |
| 1.2 扫描所有 WiFi 热点（名称、BSSID、强度、频率、信道、带宽、标准） | Windows WLAN API + IE 解析；macOS CoreWLAN；Android WifiManager（权限见 §3.5） |
| 1.3 当前连接 AP 的 MAC | 当前 BSSID + RSSI + 协商速率 + OUI 厂商；服务端按 BSSID 指纹库映射楼栋 |
| 1.4 当前设备位置 | 系统定位 + 服务端 BSSID 指纹库 + CellInfo 原始上报 + IP 归属 + 手动选择兜底；不做基站三角定位 |
| 1.5 系统信息快照 | 硬件型号、CPU/内存/磁盘/GPU/电池、OS 版本/Build、驱动版本、时区/时间、虚拟化、屏幕、语言；不采集序列号/用户名/软件/进程 |
| 1.6 延迟/抖动/丢包/RTT + 可视化 Tracert 与逐跳稳定性 | 自研探测引擎（不调用系统命令）：TTL 逐跳，30 跳 × 每跳 5 次，IPv4+IPv6 双栈 |
| 1.7 网速测试（test.sdu.edu.cn） | 直接调用 LibreSpeed 后端（`/backend/garbage.php`、`/backend/empty.php`、`/backend/getIP.php`），约 5s 下行 + 5s 上行；失败提示【网络不可达，测速无法进行】 |
| 2.1 采集前确认设备是否有能力接入互联网 | 互联网预检：默认网关 → 校内 DNS 10.2.12.153 → 校内站点 → 公网；区分故障域；预检失败仍继续采集 |
| 2.2 采集前要求连接 sdu_net 或插网线；异常时处理 | 校园网接入判定；AP 离线（找不到 sdu_net / 网线已拔出）→ **立即中止、只给排查指引、不采集** |
| 2.3 采集后切移动数据/热点，确认能连到工单服务器后上传 | 上传前校验互联网 + 工单服务器可达，带令牌自动上传绑定；失败兜底见 §8.7 |
| 3.1 系统时钟同步检查与修复 | 与服务器时间/NTP 比对，偏差 >120s 提示【时钟不正确】，修复时同步（Android 引导） |
| 3.2 代理连通性检测与修复 | 检测系统代理/WinHTTP/PAC/环境变量；不可达提示【代理不可达】，用户选择禁用或设置新代理（先验证可达，否则拒绝） |
| 3.3 IPv4 下 ARP 攻击检测与恢复 | **按用户决定取消**（原因见 §7.7） |
| 3.4 DNS 信息、可用性检查与修复（考虑 DoH） | 读取系统 DNS、逐个探测、DoH/DoT 识别提示；不可用提示【DNS 不可用】，用户选择预设/自定义 DNS（先验证可达再改） |
| 4 Windows/macOS/Android 跨平台；执行文件带工单 ID | Tauri 2 单代码库三端；**通用安装包 + 签名配置导入**（自定义协议/剪贴板），配置内含工单 ID + HMAC 令牌，无需用户输入 |

### 1.3 非目标

| 不做的项 | 原因 |
|---|---|
| 值班员高级面板 | 用户第 3 轮明确：只保留学生向导 |
| ARP 攻击检测/恢复 | 用户第 4 轮明确取消 |
| iOS / Windows ARM64 | 第 1 轮平台基线未包含 |
| 自动下载安装更新 | 第 4 轮：只做版本提示，不自动下载安装 |
| 采集硬件序列号、用户名、已安装软件、进程列表 | 第 2 轮隐私边界 |
| 基站三点定位 | 第 3 轮：无法提供基站坐标库/LBS API key，改为上报 CellInfo 原始数据 |
| 系统命令调用（`tracert`/`ping`/`netsh`/`route` 等） | 用户追加要求：tracert 自研；本架构统一为「探测全部走平台 API/自研实现」 |
| 按工单打包注入 / 每工单 APK 重签 / 每工单缓存包 | 第 5 轮方案变更：改为通用包 + 签名配置导入；服务端不签名、不重打包 |
| 代码签名证书（Windows Authenticode / Apple Developer ID） | 用户第 1 轮：都没有，接受系统拦截并附放行说明 |
| 移除网页快检 | 现有网页快检保留，与工具互补 |
### 1.4 术语

| 术语 | 含义 |
|---|---|
| 辅助工具 / 通用包 | 本项目的跨平台客户端；所有工单共用同一安装包（v1.1 起不再按工单生成） |
| 配置（signed config） | 服务端签名的 JSON：工单 ID/工单号、HMAC 上传令牌、上报服务端地址、网络/目标/DNS/采集参数快照、签名与 `kid` |
| 导入码 | 工单页生成的一次性短码（10-30 分钟有效、单次使用）；工具联网到服务端换取签名配置 |
| 离线配置 | 工单页直接下发的「签名自包含配置」，工具离线校验签名后导入 |
| 独立模式 | 未导入任何配置时工具仍可采集/诊断，但不能自动上报，只能导出 JSON 后网页上传 |
| HMAC 令牌 | 服务端签发的上传凭证（在签名配置内），绑定工单、有有效期与次数上限 |
| 预检 | 采集前的连通性判定（网关→校内 DNS→校内站点→公网） |
| AP 离线 | 找不到 sdu_net 且有线未连接/网线拔出（详见 service_logic.md BR-03） |
| 报告 | 工具生成的结构化 JSON，上传后成为 `DiagnosticReport(source=probe)` |
| 默认服务地址 | 客户端内置的公开服务根地址，仅用于版本检查与日志上报；可由版本检查响应更新并持久化 |
## 2. 已确认的决策记录（6 轮问答）

> 原始问答保存在工作区 `.step0_questions*.json`（已 gitignore），下表为纳入本设计的结论（第 1-4 轮为基础需求，第 5-6 轮为下发方式变更）。

| 编号 | 决策项 | 结论 |
|---|---|---|
| D01 | 本阶段交付范围 | 两份文档 + **服务端接口契约与数据模型草案**；**Step 0 不改任何代码**（Step 1 起实施，见 D35/§16） |
| D02 | 仓库 | 在 `sdu-net-scanner` 初始化独立 git 仓库、功能分支开发。**已被 Step 1 分支策略取代**：scanner `feat/net-tool-scanner`（tag `step1-base`）、server `feat/net-tool-service`（基于 origin/main `c201ee7`），均不 push |
| D03 | 技术栈 | **Tauri 2**（Rust 后端 + Web 前端） |
| D04 | 界面形态 | **只保留学生向导**，不做值班员高级面板 |
| D05 | 提权与快速修复 | 允许提权自动修复：每项修复前弹 UAC/sudo + 用户确认，失败可回滚；Android 无 root 只检测/引导 |
| D06 | 代码签名 | 无 Windows 证书、无 Apple Developer ID；接受 SmartScreen/Gatekeeper 拦截并附手动放行说明 |
| D07 | 工单 ID 注入（已被 D26 取代） | 原方案：签名一次 + 每工单注入配置（exe 尾段/App Resources/APK assets + 重签）。**第 5 轮改为通用包 + 配置导入** |
| D08 | 平台基线 | Windows 10 1809+/11（x64）；Android 8.0（API 26）起。**已被 D36/D35 修订**：Android targetSdk **37**；**macOS 整体移出 Step 1**（deferred to Step 2，D35） |
| D09 | 定位来源 | 系统定位 + BSSID 指纹库（服务端逐步建立）+ CellInfo 原始上报 + IP 归属 + 手动兜底；不做基站三角定位 |
| D10 | 隐私边界 | 采集周边所有 SSID/BSSID、网卡 MAC；不采集硬件序列号；系统信息只到型号/OS/驱动级别，不采集用户名、已安装软件、进程列表 |
| D11 | 主流程 | 预检 →（已在）sdu_net/网线 → 采集 → 切移动网络 → 上传；AP 离线分支：立即中止、只给排查指引、不采集 |
| D12 | 校园网判定 | 以**服务端下发的 SSID 名单 + 校内 IP 段/网关段**为准（后台可维护） |
| D13 | 上传与报告模型 | 复用现有 `DiagnosticReport` 与值班员面板；报告上限提高到 **2MB**（**已被 D37 精化：仅 probe 路径 2MB，网页快检保持 64KB**）；未绑定 24h 清理、绑定后随工单永久 |
| D14 | 上传鉴权 | 签名配置内 HMAC 令牌，上传校验后自动绑定工单 |
| D15 | 上传兜底 | 上传失败/无第二网络：工具保存 JSON；另提供网页入口（登录后上传报告文件）绑定工单 |
| D16 | 探测目标与参数 | 服务端下发可配置目标 + 用户可选/自定义；**30 跳、每跳 5 次探测、IPv4+IPv6 双栈** |
| D17 | 测速 | 直接调用 test.sdu.edu.cn 的 LibreSpeed 后端，按官网同协议（约 5s 下行 + 5s 上行），结果需接近官网数值 |
| D18 | 快速修复细节 | 时钟 >120s→【时钟不正确】+同步；代理不可达→【代理不可达】+禁用/设置新代理（验证可达否则拒绝）；DNS 不可用→【DNS 不可用】+预设/自定义（验证可达否则拒绝）；ARP 检查取消 |
| D19 | DNS 预设 | 10.2.12.153、223.5.5.5、119.29.29.29、114.114.114.114；DoH 只检测并提示，不自动改浏览器设置 |
| D20 | 测试与验收 | 提供 Android 虚拟机 + Windows 实体机；VM 验 UI/逻辑/网络探测，WiFi 在 Windows 实体机验证。**已被 D35/D41 修订**：macOS 验收 deferred 到 Step 2；Win10 实机本次不可用（仅构建+Win11 冒烟） |
| D21 | 更新与日志 | 只做版本提示，不自动下载安装；崩溃/使用日志可关闭 |
| D22 | 下发入口 | **公开下载页** + 工单页「复制配置链接/离线配置」入口 + 建单成功后向提交人推荐下载（v1.1：下载与配置分离） |
| D23 | WebView2 | 通用包分两个 Windows 变体：Win11 用系统 WebView2、Win10 用内置固定版 WebView2；下载页/工单页按客户端版本选择 |
| D24 | 值班员查看 | 摘要 + 关键异常 + 完整分区（网卡/WiFi/路由与 DNS/延迟与丢包/Tracert 逐跳稳定性/测速/修复项）+ 原始 JSON 下载 |
| D25 | 探测实现约束（追加） | **tracert 不使用系统命令，完全自研**；进一步统一为所有探测均不调用系统命令 |
| **D26** | **下发方式（第 5 轮）** | **取消按工单打包注入**；改为**通用安装包 + 配置导入**；所有工单共用同一安装包、构建一次；服务端不签名、不重打包、不做每工单缓存 |
| **D27** | **配置传递（第 5 轮）** | **两者结合**：优先「一次性导入码 → 工具联网换取签名配置」；无网时用「签名自包含配置」（工单页提前复制/二维码）离线导入 |
| **D28** | **配置真实性（第 5 轮）** | 仅做**配置签名校验**：服务端 Ed25519 私钥签名、客户端内置公钥验签（配置内含自签名与 `kid`）；不依赖代码签名证书；协议/剪贴板导入时用户确认 |
| **D29** | **公开下载 + 独立模式（第 5 轮）** | 提供**公开下载页**；**未导入配置也可使用**（诊断/修复/导出 JSON），但不能自动上报，需导出后在网页登录手动选择/填写工单号上传 |
| **D30** | **多工单配置（第 5 轮）** | **单一当前配置**：每次导入覆盖；界面显示当前工单号，可「清除配置」 |
| **D31** | **协议注册（第 5 轮）** | 自定义协议 `sdunetscanner://`：Windows 首次运行写 HKCU（免管理员；exe 移动后重新运行修复）；macOS Info.plist URL Types；Android intent-filter |
| **D32** | **Android 剪贴板（第 5 轮）** | 打开工具后**自动读取剪贴板并弹确认框**，用户点「导入」才生效 |
| **D33** | **版本/日志地址（第 6 轮）** | 版本检查与日志上报走**内置公开默认地址**（可由版本检查响应更新并持久化）；**配置中的服务端地址只用于报告上报**，不参与更新/日志 |
| **D34** | **移除事项（第 5 轮）** | 移除每工单 APK 重签、exe 尾段注入、macOS Resources 注入、每工单下载缓存；服务端不再需要 JDK/apksigner；Android APK 在构建时签名一次 |
| **D35** | **Step 1 范围（2026-12-13）** | **macOS 整个端移出 Step 1**：Step 1 = 服务端 + Windows + Android；macOS 不实现/不构建/不验收，deferred to Step 2（Mac VM 预计 1 周内就绪，但不阻塞 Step 1）；Step 1 报告中不得把 macOS 标记为完成 |
| **D36** | **Android 平台基线（Step 1 精调）** | compileSdk/targetSdk **37**（Tauri 2.13 模板与已装 SDK 一致）；minSdk 26；构建 ABI = **arm64-v8a（发布）+ x86_64（AVD 验收）**，armv7 不做 |
| **D37** | **迁移与报告上限分流（Step 1 精调）** | 迁移脚本编号以仓库实际 Alembic 链为准（`0014_net_tool` 仅为草案名，被占用则顺延）；**2MB 上限只对 probe 路径（API-07/API-10）生效**，网页快检 web-report 保持 64KB |
| **D38** | **配置规范化（Step 1 精调）** | canonical JSON = `json.dumps(payload, sort_keys=True, separators=(",",":"), ensure_ascii=False)` 的 UTF-8 字节；嵌套对象同样排序；**payload 禁止浮点数**（只用整数），避免 Python/Rust 序列化差异；Python 签发 ↔ Rust 验签用固定测试向量验证 |
| **D39** | **HMAC 令牌格式（Step 1 精调）** | `v1.<base64url_nopad(payload_json)>.<hex hmac_sha256>`；payload=`{"tid","jti","kid","exp"}`；服务端校验签名/工单匹配/时效，并借助 `net_tool_uploads` 按 jti 与工单计数限次。**精确格式与错误码见 §9.5** |
| **D40** | **默认服务地址注入（Step 1 精调）** | 内置默认地址由构建期 env `NET_TOOL_DEFAULT_BASE_URL` 注入；正式域名未提供，Step 1 用可配置占位；仅测试/调试 profile 允许 `http://127.0.0.1:<port>`，发布包强制 https |
| **D41** | **Win10 变体验证边界（Step 1 精调）** | 两个 Windows 变体都构建；Win11 实机冒烟两者；**本机无 Win10 环境 → Win10 真机/VM 验证标"未验证"并写后续计划**，不伪造 |
| **D42** | **probe 报告分析器（Step 1 精调）** | 新增 `net_tool_analyzer`，复用 `ticket/services/diag_analyzer.py` 的判定规则与 issue 结构，使值班员面板对 probe 报告与网页快检报告展示一致 |
| **D43** | **API-12 范围（Step 1 精调）** | 只做**只读**报告列表/筛选（系统管理员 + 本校区工作人员），不做编辑；其余管理动作归 API-11 |
| **D44** | **预检第 4 态（M1 冒烟发现，G16）** | 预检分类为 **`ok` / `A` / `B` / `C`**：`ok`=网关/校内 DNS/校内站点/公网全部可达（正常）；A=网关+校内任一可达但公网不可达；B=网关可达但校内 DNS 与站点均不可达；C=网关不可达/AP 离线（中止采集）。服务端 analyzer、值班员展示、客户端 UI 一律以 `classification` 判正常/异常（`ok` 不判异常）。 |
| **D45** | **未上传报告续传（T27/A18 实现）** | pending-report 持久化（应用数据目录 `pending-report.json`，含 bytes/hash/工单/时间）+ 启动事件 + `pending_report_get/retry/discard` 三命令；续传必须复用同一 bytes/hash（幂等）；上传成功/丢弃清除，失败保留。放弃“静默丢弃”方案（B10 要求提示用户）。 |
| **D49** | **结果页 WiFi 信道分布图（T34 首版散点；T35 改钟形曲线；T36/T37 边缘处理，用户要求对齐 ref.jpg）** | 结果页「WiFi 与当前 AP」卡片内纯 SVG 信道图：横轴信道（2.4G 1–14 / 5G 36–177 / 6G 1–233 分段、段间省略号与分隔线、稀疏刻度），纵轴 RSSI（-100 基线，-90…-40 网格）；**每个 AP 一条高斯钟形曲线**（中心=信道、峰顶=RSSI、宽度按带宽 σ 映射：20MHz≈1.5、40≈2.5、80≈4、160≈7、320≈12 信道，半透明填充+同色描边），峰顶标注 SSID，当前 AP 加粗/外圈/「当前」并最后绘制（同 SSID 同色稳定哈希）；**边缘处的有效 σ 由带宽与绘图区边界共同决定：σ_eff = min(σ_带宽, 可用半宽/3)**（曲线外沿恰好不越界，最边缘时压成尖峰，不压坐标轴）；顶部频段切换 `全部/2.4G/5G/6G`；`<title>` tooltip；无数据/权限被拒显示占位文案；纯前端、不改 IPC/Rust/依赖。 |
| **D48** | **WiFi 周边 AP 主动扫描（T33，用户实机发现列表只有 1 个）** | 采集 WiFi 前对每个 WLAN 接口调用 `WlanScan` 触发扫描并等待 ~2.5s（条目 <3 且未被拒权限时重试一轮），再读 `WlanGetNetworkBssList`；跨接口结果按 BSSID 去重、补 current AP、RSSI 降序、上限 64（报告侧 50）；定位被拒（ACCESS_DENIED）时跳过等待立即降级 `scan_status=denied`。实测同机 1 → 35 个 BSS。 |
| **D47** | **报告补充接入方式与系统采集失败标记（T30，人工验收 A03/A05/A06）** | `network.access` 写入报告/IPC（结论摘要显示「接入方式」，`not_campus` 附 B2 提示但不阻断采集）；`system.collect_error` 标记系统信息采集失败（UI 显示失败提示，不渲染 0 值）；`link_speed_kbps` 0/异常值一律省略；`os.name` 按 build≥22000 归一为 Windows 11；`system.cpu.cores_physical` 用 `GetLogicalProcessorInformationEx` 真实填充。 |
| **D46** | **A31 注册失败仿真（T29）** | 仅 `#[cfg(debug_assertions)]` 下识别 `NET_TOOL_SIMULATE_PROTOCOL_FAILURE=1` 强制注册失败，用于自动化验证“注册失败不阻塞启动 + 降级到剪贴板导入”；release 构建不编译该分支，产品行为不变；真实安全软件拦截仍需人工复核。 |
## 3. 平台与兼容性

### 3.1 支持矩阵

| 平台 | 最低版本 | 架构 | 分发格式 | 签名状态 | WebView |
|---|---|---|---|---|---|
| Windows | Windows 10 1809 / Windows 11 | x64 | **通用**免安装 zip（exe + 可选 WebView2 固定版；公开下载页按 Win10/Win11 分变体） | 未签名（接受 SmartScreen） | Win11：系统 WebView2；Win10：内置固定版 WebView2 |
| macOS | ~~macOS 12 Monterey~~ | — | **deferred to Step 2（D35）**：Step 1 不实现/不构建/不验收；仅保留实现边界 | — | WKWebView（Step 2） |
| Android | Android 8.0（API 26），**compileSdk/targetSdk 37**（D36） | **arm64-v8a（发布）+ x86_64（AVD 验收）**；armv7 不做（D36） | **通用** APK（构建时固定 keystore 签名一次；服务端不签名） | 自签名（侧载） | Android System WebView |

> Windows/Android 为**通用包**，不含任何工单信息；工单配置通过**自定义协议/剪贴板**导入（§8）。公开下载页：`/net-tool`（无需登录）；配置获取需登录工单页。**macOS 为 deferred（D35）**，Step 1 下载页只登记 Windows/Android 变体，macOS 变体在 Step 2 构建后登记。

### 3.2 采集能力矩阵

> **macOS 列 = Step 2 长期设计（D35）**：Step 1 只实现 Windows/Android 两列；下表 macOS 行不参与本阶段实现与验收。

| 能力 | Windows | macOS | Android |
|---|---|---|---|
| 网卡列表/驱动/配置 | IP Helper API（`GetAdaptersAddresses`）+ 注册表取驱动版本 | `getifaddrs` + SystemConfiguration + IOKit | `NetworkInterface` + `ConnectivityManager`/`LinkProperties` |
| WiFi 扫描（SSID/BSSID/RSSI/频率/信道/带宽/标准） | WLAN API（`WlanGetAvailableNetworkList`/`WlanGetNetworkBssList`）+ 解析 BSS 的 IE（HT/VHT/HE/EHT）得到带宽/标准 | CoreWLAN `scanForNetworks`（`CWInterface`），需 WiFi info entitlement + 定位权限 | `WifiManager.getScanResults()`（需定位权限；API 30+ 可拿标准/带宽） |
| 当前 AP BSSID | WLAN API `WlanQueryInterface`（wlanConnectionAttributes） | `CWInterface.currentBSSID`（需 entitlement/定位） | `WifiInfo.getBSSID()`（需定位权限） |
| 系统定位 | Windows.Devices.Geolocation（需系统定位开启与用户同意） | CoreLocation（需 Info.plist + 用户同意） | LocationManager（GPS/网络；需定位权限） |
| CellInfo 原始数据 | 不适用 | 不适用 | `TelephonyManager.getAllCellInfo()`（需定位权限，部分 ROM 限制） |
| ICMP 延迟（无提权） | `IcmpSendEcho2`（已实测） | `SOCK_DGRAM/IPPROTO_ICMP`（macOS 10.15+ 允许非特权 ICMP datagram） | 优先 ICMP datagram ping socket；受限时 UDP/TCP 兜底 |
| Tracert（无提权、自研） | `IcmpSendEcho2 + IP_OPTION_INFORMATION.Ttl`（已实测，见 §13.5）；IPv6 用 `Icmp6SendEcho2` | `SOCK_DGRAM/IPPROTO_ICMP` + `IP_TTL`（IPv6：`IPV6_UNICAST_HOPS`） | ICMP datagram ping socket + `IP_TTL`；不可用时 UDP + `IP_RECVERR`（libc，非 root） |
| 自定义协议注册 | 首次运行写 HKCUSoftwareClasses（Tauri deep-link 插件；免管理员） | Info.plist CFBundleURLTypes（LaunchServices 首次启动生效） | AndroidManifest intent-filter（scheme） |
| 剪贴板读取 | 系统剪贴板 API（Tauri clipboard 插件） | 同左 | 前台 App 可读（Android 10+；Tauri clipboard 插件标记敏感） |
| 提权修复 | UAC（`runas` 拉起自研助手） | Authorization Services（或 `osascript` 仅作提权入口）拉起自研助手 | **无法提权**（无 root），只做检测与系统设置引导 |
| 测速 | 自研 HTTP 客户端调用 LibreSpeed 后端 | 同左 | 同左 |

> 实现原则：所有能力优先用平台 API/自研 Rust 实现；不解析系统命令输出、不依赖系统命令存在。

### 3.3 Windows 细节

- **WebView2**：通用包分两个变体——Win11 用系统 WebView2；Win10 用包内固定版 WebView2（约 +120MB）。公开下载页/工单页按客户端版本（UA-CH `platformVersion`）选择；无法判断时默认 Win10 变体。
- **WiFi 扫描权限**：第三方进程调用 WLAN API 时，若系统「定位服务」关闭/未授权，Windows 可能隐藏 SSID/BSSID。工具引导用户开启定位；仍拿不到则降级为「无 SSID 的扫描列表 + 当前连接信息」并标注。
- **Tracert 自研**：`IcmpSendEcho2`（iphlpapi）传 `IP_OPTION_INFORMATION.Ttl`，读 `ICMP_ECHO_REPLY.Status`（11013 = TTL 过期）与 `Address` 得逐跳地址；普通用户即可。本机实测 TTL=1/2/3 → 202.194.3.158 / 202.194.0.81 / 58.194.164.130，与系统 `tracert` 一致（§13.5）。
- **协议注册**：Tauri `tauri-plugin-deep-link` + `tauri-plugin-single-instance`；首次运行写 `HKCUSoftwareClassessdunetscanner`（免管理员；便携版可移动，移动后重新运行即修复）。注册失败/用户拒绝时降级为剪贴板导入。
- **剪贴板**：`tauri-plugin-clipboard-manager` 读取工单页复制的链接/配置文本；启动时检测到配置内容则弹确认框。
- **提权**：修复时用 `ShellExecuteEx(runas)` 拉起同一 exe 的隐藏「助手模式」，助手执行修改并回报；失败回滚。

### 3.4 macOS 细节

> **Step 1 状态：deferred to Step 2（D35）**。本节保留长期架构设计；Step 1 **不实现、不构建、不验收** macOS。**§3.2/§3.7/§6.x/§7.x 中所有 macOS 行同属长期设计**，Step 1 一律不实现。客户端 `platform` trait 保留 `macos` 分支（Step 1 返回 `Unsupported { reason: "deferred_to_step2" }`），目录/能力矩阵/entitlements 设计预留，Step 2 按 §16.4 接管。

- **签名与 Gatekeeper**：无 Apple Developer ID，采用 ad-hoc 签名（`codesign --force --sign - --entitlements`）携带 entitlements；未公证，用户首次打开需右键→打开，或按说明执行 `xattr -dr com.apple.quarantine`。
- **entitlements**：`com.apple.developer.networking.wifi-info`、`com.apple.security.personal-information.location`、`com.apple.security.network.client`；Info.plist 增加 `NSLocationWhenInUseUsageDescription` 等说明。
- **WiFi 扫描**：CoreWLAN `scanForNetworks(withSSID:)`，需 WiFi info entitlement + 定位权限（macOS 14+ 更严格）。
- **Tracert 自研**：macOS 10.15+ 允许非特权 `SOCK_DGRAM/IPPROTO_ICMP`（ICMPv6 同理），通过 `setsockopt(IP_TTL)` 逐跳探测、读取 ICMP Time Exceeded；若个别版本受限，用 Authorization Services 拉起自研助手（仍不调系统命令）。
- **协议注册**：Info.plist 声明 `CFBundleURLTypes`（scheme `sdunetscanner`）；LaunchServices 在 App 首次启动后注册；未启动过/被 Gatekeeper 拦住时协议唤起失败 → 降级剪贴板。
- **剪贴板**：同 Windows（tauri clipboard 插件）。
- **提权修复**：通过 Authorization Services（或 `osascript` 仅作提权入口）拉起自研助手；不执行系统诊断命令。

### 3.5 Android 细节

- **构建**：Tauri 2 移动端（Rust 经 JNI 运行）+ Kotlin 平台插件（WiFi/定位/CellInfo/权限/设置跳转）。
- **权限**：`INTERNET`、`ACCESS_NETWORK_STATE`、`ACCESS_WIFI_STATE`、`CHANGE_WIFI_STATE`、`ACCESS_FINE_LOCATION`、`ACCESS_COARSE_LOCATION`、API 33+ 的 `NEARBY_WIFI_DEVICES`（拿 BSSID 时仍需定位权限）。
- **限制**：WiFi 扫描必须开启定位服务且授权；系统节流（工具只做一次前台扫描）；部分厂商 ROM 额外限制；CellInfo 可能被脱敏或为空；**无法提权修改系统设置**（时钟/代理/DNS 修复以跳转设置/复制配置/指引完成，报告记录"已引导"）。
- **Tracert 自研**：优先 ICMP datagram ping socket + `IP_TTL`；若内核 `ping_group_range` 不允许，则 UDP + `IP_TTL` + `IP_RECVERR` 接收 TTL 超时 ICMP（libc，非 root）；IPv6 用 `IPV6_UNICAST_HOPS` + `IPV6_RECVERR`。绝不 fork `traceroute`/`ping`。
- **协议注册**：AndroidManifest 声明 intent-filter（scheme `sdunetscanner`）；部分浏览器/ROM 打开自定义 scheme 会弹选择器；失败降级剪贴板。
- **剪贴板**：打开工具后自动读取剪贴板并弹确认框（Android 10+ 仅前台可读；Tauri clipboard 插件将内容标记为敏感，避免预览泄露）；用户点「导入」才生效。
- **侧载**：用户需允许安装未知来源应用；通用 APK 构建时用固定 keystore 签名一次，后续版本用同一 key 覆盖升级。

### 3.6 降级策略

| 场景 | 降级行为 | 报告标注 |
|---|---|---|
| Windows 定位关闭 | IP 归属/手动/历史 BSSID 指纹；提示开启定位 | `location.source="fallback"` |
| WiFi 扫描被拒/无无线网卡 | 跳过扫描，仅采当前连接（若有）；台式机标注 | `wifi.scan_status="denied|no_hardware"` |
| traceroute 某平台不可用 | 自研 TCP/UDP 逐跳估计（不调系统命令）或跳过并标注 | `trace.method="tcp_fallback"` |
| ICMP 被屏蔽 | 改用 TCP/UDP 探测目标端口并标注 | `ping.method="tcp"` |
| 测速站不可达 | 显示【网络不可达，测速无法进行】，继续其余流程 | `speed.status="unreachable"` |
| 定位权限被拒 | 手动选择 + IP 归属 | `location.source="manual"` |
| 提权被拒/失败 | 保持原设置，记录原因并引导手动操作 | `fixes[].result="denied|failed"` |
| 协议注册失败/未注册 | 降级为剪贴板导入（启动检测剪贴板并提示） | 导入方式记录为 `clipboard` |
| 配置签名校验失败 | 拒绝导入，提示「配置无效或已被篡改」，不覆盖现有配置 | 无 |

### 3.7 配置导入能力与安全

> **macOS 行 = Step 2 长期设计（D35）**：Step 1 只实现 Windows/Android 的协议唤起与剪贴板导入。

| 平台 | 协议唤起 | 剪贴板导入 | 注意 |
|---|---|---|---|
| Windows | 首次运行注册 HKCU；点击 `sdunetscanner://import?...` 唤起（单实例） | 支持 | 未注册时点击链接无反应 → 提示用剪贴板 |
| macOS | Info.plist 声明；App 至少启动过一次 | 支持 | 未公证首次需右键打开 |
| Android | manifest intent-filter；部分 ROM 弹选择器 | 支持（打开后自动读+确认） | 后台/锁屏时不能读剪贴板 |

- **所有平台共同规则**：链接/剪贴板支持两种形态——① 一次性导入码链接（联网换取配置）；② 签名自包含配置（JSON，离线可导入）。
- **验签**：客户端内置 Ed25519 公钥（按 `kid` 选择，支持轮换）；对配置 payload 的规范化 JSON 验签；验签失败/过期/结构不符 → 拒绝导入。
- **用户确认**：工具弹窗显示「工单号/校区/上报服务器域名」，用户确认后才保存并覆盖当前配置（单一当前配置，D30）。
- **降级**：未导入/清除配置时进入独立模式（§8.5），功能可用但无自动上报。

## 4. 技术选型

### 4.1 结论

**Tauri 2.x**：Rust 实现系统采集与网络探测，前端 TypeScript + 原生 HTML/CSS。

理由：
1. 一套 UI 代码覆盖 Windows/macOS/Android（Tauri 2 官方支持移动端）；
2. 系统级能力在 Rust 层完成，**不依赖任何系统命令**；
3. 体积相对 Electron 小（Windows 约 20-40MB，macOS 约 15-30MB，Android APK 约 20-30MB）；
4. 团队已有 Web 前端能力（现有工单系统为原生 ES 模块 + M3 风格），可复用设计语言；
5. 无额外运行时（Win10 缺失 WebView2 时由内置固定版解决）。

### 4.2 备选方案对比

| 方案 | 一套 UI 三端 | 系统 API 实现 | 体积 | 结论 |
|---|---|---|---|---|
| **Tauri 2（Rust + WebView）** | ✅ | Rust + 平台 API（最直接） | 小 | **采用** |
| Capacitor + Electron | ✅（Android Capacitor + 桌面 Electron） | 桌面 Node/原生插件；Android Kotlin 插件 | 大（100MB+） | 否（体积/两套壳） |
| Flutter | ✅ | Kotlin/Swift/C++/C# 平台通道 | 中 | 否（用户最终选 Tauri） |
| Kotlin Multiplatform + Compose | ✅ | JVM+JNA / Android 原生 | 大 | 否 |
| .NET MAUI | ✅ | P/Invoke/绑定；macOS 需 Mac Catalyst | 中 | 否 |
| 三套原生 UI | ❌（三套 UI） | 最原生 | 小 | 否（维护成本） |

### 4.3 技术栈清单

| 层 | 选型 | 说明 |
|---|---|---|
| 应用框架 | Tauri 2.x（`tauri`、`tauri-build`） | Windows/macOS/Android |
| 后端语言 | Rust（stable，edition 2021） | 采集、探测、配置、上传、修复 |
| 异步运行时 | `tokio` | 并发探测、HTTP |
| HTTP 客户端 | `reqwest`（rustls） | LibreSpeed、上传、版本检查、时间校准 |
| 序列化 | `serde`/`serde_json` | 配置、报告 |
| 系统信息 | `sysinfo` + 平台 API | 硬件/OS 信息 |
| Windows API | `windows` crate（iphlpapi/wlanapi/winreg/shell/security） | 无系统命令 |
| macOS API | `objc2` + CoreWLAN/CoreLocation/SystemConfiguration 绑定（必要时少量 Swift 桥接） | 无系统命令 |
| Android API | 自研 Kotlin Tauri 插件（WifiManager/LocationManager/TelephonyManager/ConnectivityManager）+ Rust JNI | 无系统命令 |
| 套接字/探测 | `socket2`/`libc`（ICMP datagram、TTL、IP_RECVERR） | 自研 ping/tracert |
| 加密/令牌 | `sha2`/`hmac` | 令牌/配置完整性校验 |
| 前端 | TypeScript + Vite + 原生 HTML/CSS（M3 风格变量；无 CDN、无运行时框架） | 一套 UI |
| 深链/单实例 | `tauri-plugin-deep-link`、`tauri-plugin-single-instance` | 协议唤起/单实例转发 |
| 剪贴板 | `tauri-plugin-clipboard-manager` | 配置导入（Android 标记敏感） |
| 配置签名 | `ed25519-dalek` + `sha2` + `serde_json`（规范化） | 配置验签（公钥内置） |
| 测试 | Rust 单元测试 + Vitest（前端）+ 平台手工/脚本验收 | §13 |
| 构建 | `tauri build`（Win/macOS）、`tauri android build`（Android） | §12 |

> 旧的 Rust 探针 v0.2（git 历史 `tools/probe/`，后被纯网页方案替换）仅作协议/探测思路参考，不直接复用：它没有 macOS、无 WiFi 扫描/BSSID、无 Tauri、无工单注入与快速修复。

---

## 5. 总体架构

### 5.1 分层架构

```mermaid
flowchart TB
  subgraph UI["表现层（WebView：TypeScript + HTML/CSS）"]
    W0["导入页：协议唤起/剪贴板导入/配置预览与确认"]
    W1["向导页：连接检查/预检/采集进度"]
    W2["结果页：WiFi/链路/测速可视化"]
    W3["修复页：时钟/代理/DNS 交互"]
    W4["上传页：切换网络/上传/兜底导出/独立模式导出"]
    W5["设置/关于：当前工单、清除配置、版本提示、隐私开关"]
  end
  subgraph ORCH["编排层（Rust：workflow）"]
    O1["状态机/步骤编排"]
    O2["配置存储/导入/签名校验（Ed25519）/默认服务地址"]
    O3["报告组装/裁剪/校验（≤2MB）"]
    O4["上传客户端（HMAC + 重试）/独立模式导出"]
    O5["平台能力探测/兼容性"]
  end
  subgraph PROBE["探测与采集引擎（Rust core）"]
    P1["网络适配器/路由/DNS/代理"]
    P2["WiFi 扫描与当前 AP"]
    P3["定位（系统定位/CellInfo/BSSID 指纹/手动）"]
    P4["系统信息快照"]
    P5["预检（网关/校内DNS/校内站点/公网）"]
    P6["延迟/抖动/丢包/RTT 引擎（自研 ICMP/TCP）"]
    P7["Tracert 自研引擎（逐跳/逐跳稳定性/双栈）"]
    P8["测速引擎（LibreSpeed 协议）"]
  end
  subgraph ADAPT["平台适配层"]
    A1["Windows：windows-rs + iphlpapi/wlanapi/winreg/HKCU 协议注册"]
    A2["macOS：objc2 + CoreWLAN/CoreLocation/SystemConfiguration + Info.plist URL Types"]
    A3["Android：Kotlin 插件 + JNI + intent-filter"]
  end
  subgraph FIX["修复层"]
    F1["时钟修复"]
    F2["代理修复"]
    F3["DNS 修复"]
    F4["提权助手进程（Win UAC / macOS Authorization）"]
  end
  subgraph SERVER["工单系统（sdu-ticket-system，后续阶段实现）"]
    S1["公开下载页 + 通用安装包"]
    S2["工单页：导入码 / 离线签名配置"]
    S3["导入接口：一次性码 → 签名配置"]
    S4["上传接口：HMAC 令牌 + 自动绑定工单"]
    S5["网页兜底上传（登录 + 手动填写工单号）"]
    S6["版本检查 + 默认服务地址 + 日志"]
    S7["管理后台：SSID/IP 段/目标/DNS 预设/版本"]
    S8["报告解析/值班员展示"]
  end
  UI --> ORCH --> PROBE --> ADAPT
  ORCH --> FIX --> ADAPT
  ORCH -->|HTTPS 上传/版本/日志| SERVER
  W0 -.->|协议/剪贴板| ORCH
```

### 5.2 模块职责

| 模块 | 职责 |
|---|---|
| `workflow` | 向导状态机、步骤顺序、取消/重试、进度事件 |
| `config-store` | 读取/保存本地当前配置（单一配置）、清除配置、展示工单号/校区 |
| `config-import` | 协议深链解析、剪贴板检测、导入码换取配置、离线配置解析 |
| `config-signature` | Ed25519 验签（内置公钥 + `kid` 轮换）、规范化 JSON、时效/结构校验 |
| `default-server` | 内置公开默认服务地址；版本检查响应可更新并持久化（仅用于版本/日志） |
| `precheck` | 网关/校内 DNS/校内站点/公网探测与三态分类 |
| `collect.*` | 网卡、WiFi、定位、系统信息 |
| `trace` | 自研 Tracert（逐跳、双栈、稳定性） |
| `latency` | 延迟/抖动/丢包/RTT |
| `speed` | LibreSpeed 上下行测速 |
| `fix` | 时钟/代理/DNS 检测、提权修复、验证、回滚 |
| `report` | 报告 schema、裁剪到 2MB、生成摘要（含可选手填工单号） |
| `upload` | 互联网/服务器连通性校验、HMAC 上传、重试、兜底 |
| `standalone` | 无配置模式：诊断/修复可用、导出 JSON、引导网页上报 |
| `version` | 版本检查（仅提示，走默认服务地址） |
| `log` | 崩溃/使用日志（可关闭、无个人信息，走默认服务地址） |
| `privileged_helper` | 提权后的最小修改动作 |

### 5.3 仓库目录结构（规划）

```text
sdu-net-scanner/
├── architecture.md                 # 本文档（Step 0 交付）
├── service_logic.md                # 业务逻辑与业务逻辑图（Step 0 交付）
├── .gitignore
├── package.json                    # 前端构建（Vite + TypeScript）
├── vite.config.ts
├── index.html
├── src/                            # 前端（TypeScript，无 CDN）
│   ├── main.ts
│   ├── steps/                     # 导入/连接/预检/采集/结果/修复/上传/完成
│   ├── views/                     # WiFi 列表、链路图、测速、修复交互、独立模式导出
│   ├── styles/                    # M3 风格变量/CSS
│   └── ipc.ts                     # Tauri invoke 封装
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/
│   ├── entitlements.plist          # macOS WiFi/定位/网络 entitlements
│   └── src/
│       ├── main.rs
│       ├── workflow/
│       ├── config/                # store / import / signature / default_server
│       ├── report/
│       ├── upload/
│       ├── probe/                 # latency/traceroute/speed/dns 自研探测
│       ├── collect/               # 网卡/WiFi/定位/系统信息
│       ├── fix/                   # 时钟/代理/DNS
│       └── platform/              # windows/macos/android 适配
├── android/                        # Tauri Android 工程（Gradle + Kotlin 插件）
└── docs/                           # 构建/发布/验收说明（后续步骤）
```

### 5.4 关键设计原则

1. **离线优先**：采集/探测/修复在无互联网时可完成；只有导入码换取（一次性）以及上传、版本检查、日志上报需要联网且可降级；离线配置可完全离线导入。
2. **只读采集、最小修改**：采集阶段不改系统设置；修复只在用户逐项确认后执行并记录回滚信息。
3. **不调用系统命令**：所有探测/采集/设置通过平台 API 或自研实现；提权只用于执行自研助手的系统修改动作。
4. **通用包 + 签名配置导入**：一个安装包服务所有工单；工单相关数据全部在服务端签名的配置里，客户端验签后使用；服务端不做二进制签名/重打包。
5. **配置可缺省**：未导入配置进入独立模式（可诊断、可导出，不能自动上报），降低使用门槛并避免「必须先有配置」的阻塞。
6. **单模式（学生向导）**：不暴露高级参数面板；服务端配置决定探测目标/SSID 名单/DNS 预设；用户只能选择/自定义目标（D16）。
7. **报告 schema 版本化**：`schema_version` 单调递增；服务端按版本解析。
8. **可回滚**：修复前保存原值，失败/取消时恢复。

### 5.5 运行时模型

- 单进程 Tauri 应用（Rust 主进程 + WebView UI），无后台常驻/无系统服务。
- 本地配置（单一当前配置）存放在应用数据目录：
  - Windows：`%APPDATA%\SDU\NetScanner\config.json`（用户级，无需管理员）
  - macOS：`~/Library/Application Support/SDU/NetScanner/config.json`
  - Android：应用内部存储目录
- 配置来源：① 协议深链（单实例转发到主窗口）；② 剪贴板文本（链接或签名配置 JSON）；③ 手动「从剪贴板导入」按钮。导入后立即验签、展示工单号/服务器域名并请求用户确认。
- 未导入/已清除配置 → 独立模式（§8.5）。
- 提权时拉起**同一二进制**的隐藏子命令（`--privileged-helper`），参数/stdin 传指令、stdout 返回结果；不加载 UI、不联网。
- Android 无提权助手，相关能力退化为引导。
## 6. 采集子系统

> **macOS 相关实现细节均为 Step 2 长期设计（D35）**；Step 1 仅实现 Windows/Android。

### 6.1 预检（采集前）

目的：判定「设备→网关→校内服务→公网」各层可达性，区分故障域，并尽早发现 AP 离线（AP 离线直接中止，不采集）。

| 顺序 | 探测 | 方法 | 判定 |
|---|---|---|---|
| 1 | 默认网关 | ARP/NDP + 自研 ICMP 或 TCP 网关 80/443 | 不可达 → `ap_line_offline` |
| 2 | 校内 DNS 10.2.12.153 | 自研 DNS 客户端 UDP/TCP 53 查询 `www.sdu.edu.cn` | 不可达 → `campus_dns_down` |
| 3 | 校内站点 | HTTPS 请求 `https://www.sdu.edu.cn/`、`https://test.sdu.edu.cn/` | 不可达 → `campus_service_down` |
| 4 | 公网 | HTTPS 请求 `https://www.baidu.com/`（参考） | 可达 → `internet_ok` |

三态分类：

| 分类 | 判定 | 业务含义 |
|---|---|---|
| A. AP/线路正常但无互联网 | 网关可达 + 校内 DNS/站点任一可达 + 公网不可达 | 故障可能在出口/认证（深澜）/上游，不是终端配置 |
| B. 终端配置问题 | 网关可达 + 校内 DNS 与校内站点均不可达 | 终端 DNS/代理/防火墙/时钟等配置问题 |
| C. AP/线路离线 | 网关不可达或无默认路由；或入口判定为 AP 离线 | 网络接入层故障（入口判定为 AP 离线时中止采集） |
| **ok. 全部正常** | 网关 + 校内 DNS + 校内站点 + 公网**全部可达** | 接入与出口正常（**D44**）；报告 `precheck.classification="ok"`，analyzer 不判异常；M1 曾用 `A+status=internet_ok` 表达，已纠正 |

> 预检失败（除 AP 离线）**仍继续采集**（D11 + 第 3 轮答复）；结果写入报告 `precheck` 分区。

### 6.2 网卡信息

字段：适配器名称/描述/类型（以太/WiFi/虚拟/VPN）、MAC、驱动名/版本/日期/厂商、状态、链路速率/双工、IPv4/IPv6 地址、前缀、网关、DNS、MTU、DHCP 服务器/租期、路由表（默认路由）、虚拟网卡标注（TAP/VPN/Hyper-V/WSL）。

- Windows：`GetAdaptersAddresses` + SetupAPI（驱动版本/日期/厂商）+ `GetIpForwardTable2`（路由）。
- macOS：`getifaddrs` + SystemConfiguration + IOKit。
- Android：`NetworkInterface` + `ConnectivityManager`/`LinkProperties`。

### 6.3 WiFi 扫描与当前 AP

每个 BSS 字段：SSID、BSSID、RSSI(dBm)/信号百分比、噪声、频率(MHz)、频段(2.4/5/6GHz)、信道、信道带宽(20/40/80/160/320)、WiFi 标准(11a/b/g/n/ac/ax/be)、加密/认证、PHY 类型、Beacon 间隔、是否当前连接。

| 平台 | 实现 | 备注 |
|---|---|---|
| Windows | `WlanGetAvailableNetworkList`/`WlanGetNetworkBssList`；解析 BSS 的 `ulIeOffset/ulIeSize` 的 HT/VHT/HE/EHT IE 计算带宽与标准 | 需定位权限才能拿 SSID/BSSID；拿不到降级并标注 |
| macOS | CoreWLAN `scanForNetworks`；`CWChannel` 给信道/频段/带宽，PHY mode 映射标准 | 需 WiFi info entitlement + 定位权限 |
| Android | `WifiManager.getScanResults()`；`ScanResult` 提供 SSID/BSSID/frequency/level/capabilities/centerFreq/channelWidth/wifiStandard(API30+) | 需定位权限 + 定位服务开启；系统节流；低版本字段缺失 |

当前连接 AP：BSSID、SSID、RSSI、协商速率、频率/信道/带宽/标准、关联时长（若可得）、OUI 厂商（本地 OUI 表）。

无无线网卡：跳过扫描并标注 `no_wireless_hardware`，界面显示「当前设备无无线网卡（台式机/已禁用），已跳过 WiFi 扫描」。

### 6.4 定位

| 来源 | 采集内容 | 使用条件 | 备注 |
|---|---|---|---|
| 系统定位 | 经纬度、精度、来源（GPS/网络/WiFi）、时间戳 | Windows Location API / macOS CoreLocation / Android LocationManager | 需用户授权；失败降级 |
| BSSID 指纹 | 当前/周边 BSSID → 服务端 `ap_fingerprints` 映射校区/楼栋/坐标 | 服务端有映射时 | 首期为空，随报告积累；值班员可后台标注 |
| CellInfo 原始数据 | 运营商、MCC/MNC、LAC/TAC、CID、PCI、频点、RSRP 等 | Android + 定位权限 | **不做三角定位**，仅上报 |
| IP 归属 | 本机 IP（校园 IP 段→校区） | 采集时读取；服务端映射 | 精度低 |
| 手动兜底 | 用户选择校区/楼栋/房间（配置内置目录） | 以上都失败/精度不足 | 始终可用 |

优先级：系统定位 > BSSID 指纹（服务端回填）> 手动选择 > IP 归属。报告中保留全部来源与置信度，不做单一合并覆盖。

### 6.5 系统信息快照

| 类别 | 字段 | 边界 |
|---|---|---|
| 设备 | 厂商、型号、设备类型（笔记本/台式/手机） | 不含序列号 |
| CPU | 型号、架构、物理/逻辑核数、主频 | — |
| 内存 | 总量、可用（采集时） | — |
| 磁盘 | 总量/可用（系统盘） | — |
| GPU | 型号/驱动版本 | — |
| 电池 | 存在、电量、充电状态 | — |
| OS | 名称、版本、Build、内核版本、架构、是否虚拟机、安装时间（若可得） | — |
| 驱动 | 网卡/无线网卡驱动名、版本、日期 | — |
| 时间/区域 | 时区、本地时间、UTC 偏移、系统启动时长 | — |
| 显示/语言 | 分辨率、缩放、语言 | — |

不采集：硬件序列号、用户名/登录名、已安装软件列表、运行进程列表、浏览器数据、账号密码。

### 6.6 延迟/抖动/丢包/RTT

- 目标：默认目标集（网关、校内 DNS 10.2.12.153、test.sdu.edu.cn、www.sdu.edu.cn、pass.sdu.edu.cn、公网对照 223.5.5.5/114.114.114.114/百度）+ 服务端配置目标 + 用户自定义 IP/域名（D16）。
- 样本：每目标 10 次（可配置），间隔 200ms，超时 1000ms。
- 统计：min/median/p90/max、平均、抖动（相邻 RTT 差的平均）、丢包率、连续丢包、设备时钟与服务器偏差（skew）。
- 实现：自研 ICMP（Windows `IcmpSendEcho2`；macOS ICMP datagram；Android ICMP datagram 或 UDP/TCP 兜底），**不调用 `ping` 命令**。

### 6.7 Tracert（自研链路探测引擎）★

**硬性约束（追加需求）**：不使用系统 `tracert`/`traceroute`，完全自研。

算法：对每个目标，TTL/HopLimit 从 1 递增到最大 30：

1. 发送带 TTL 的探测包（ICMP Echo，或平台受限时的 UDP/TCP）；
2. 等待 ICMP Time Exceeded（TTL 过期）或目标响应；
3. 记录该跳地址、RTT；同一跳重复 5 次（D16），统计 loss/jitter/min/median/max；
4. 某跳多次无响应记 `*` 并继续（与标准 tracert 一致）；
5. 到达目标（Echo Reply 或目标端口不可达/成功）停止；否则到 30 跳停止；
6. 目标是域名：先自研 DNS 解析（报告解析结果与所用 DNS）；
7. IPv4 与 IPv6 分别执行（若本机有对应地址族出口与目标 AAAA）。

| 平台 | IPv4 | IPv6 | 说明 |
|---|---|---|---|
| Windows | `IcmpSendEcho2` + `IP_OPTION_INFORMATION.Ttl`；读 `ICMP_ECHO_REPLY.Status==11013` 取路由器地址 | `Icmp6SendEcho2` + Ttl（HopLimit） | 普通权限即可；**已在本机实测** |
| macOS | `SOCK_DGRAM/IPPROTO_ICMP` + `IP_TTL`；接收 ICMP Time Exceeded | `SOCK_DGRAM/IPPROTO_ICMPV6` + `IPV6_UNICAST_HOPS` | macOS 10.15+ 允许非特权 ICMP datagram；若受限用授权拉起自研助手（仍不调系统命令） |
| Android | ICMP datagram ping socket + `IP_TTL`；不可用时 UDP + `IP_TTL` + `IP_RECVERR`（libc） | `IPV6_UNICAST_HOPS` + `IPV6_RECVERR` | 非 root；内核需支持 ping_group_range/IP_RECVERR |

逐跳稳定性指标：每跳 `sent/received/loss%`、`min/median/max/jitter`、`last_hop_reached`、路径是否中途变化（同一 TTL 多次不同地址 → `path_variation`）。

可视化：前端链路图（竖向节点列表 + 每跳 RTT 条形 + loss/jitter 着色 + 是否到达目标），并对比第 1 跳是否与默认网关一致（判断是否经过异常网关）。

失败/降级：某平台无法收 ICMP 错误 → 自研 TCP-connect 逐跳估计（增加探测端口，按连接错误/RTT 推断），报告标注 `trace.method="tcp_fallback"` 与准确性说明；任何情况都不调用系统命令。

性能预算：目标数默认 ≤3（网关+校内+公网），30 跳 × 5 探测 × 1000ms 上限；按目标并行、跳内串行，整体上限 60s，可取消。

### 6.8 测速

- 站点：`https://test.sdu.edu.cn/`（LibreSpeed）。
- 端点：`/backend/getIP.php`（出口信息）、`/backend/garbage.php?ckSize=N`（下载）、`/backend/empty.php`（上传 POST）。
- 参数：约 5 秒下行 + 5 秒上行（与官网一致，D17）；记录 MB/s、Mbps、Ping、Jitter、传输过程丢包。
- 失败：网络不可达/HTTP 非 2xx/超时 → 界面显示 **【网络不可达，测速无法进行】**，报告 `speed.status="unreachable"`，不阻断其余流程。
- 报告同时给出 test.sdu.edu.cn 与工单服务器两组测速，便于值班员判断本机/线路/站端问题。

### 6.9 采集编排与时间预算

| 阶段 | 内容 | 预算 |
|---|---|---|
| 网络/预检 | 网关、DNS、校内站点、公网 | ≤10s |
| 网卡/系统信息 | 本地 API | ≤2s |
| WiFi 扫描 | 一次前台扫描 + 当前连接 | ≤5s（Android 节流时提示） |
| 定位 | 系统定位最多等 8s，失败降级 | ≤8s |
| 延迟/抖动 | 每目标 10 次 | 与 tracert 并行，≤20s |
| Tracert | 每目标最多 30 跳 ×5 | ≤60s（并行目标） |
| 测速 | 5s + 5s | ≤15s |
| **合计** | 默认目标集 | **≤90s**（可取消；报告记录实际耗时与各步状态） |

进度：每个阶段向 UI 推送 `progress` 事件（阶段、百分比、文案）；用户可取消（保留已完成分区，报告标记 `cancelled`）。

---

## 7. 快速修复子系统

> **macOS 相关实现细节均为 Step 2 长期设计（D35）**；Step 1 仅实现 Windows（提权修复）与 Android（检测/引导）。

### 7.1 通用流程

```mermaid
flowchart LR
  D[检测] --> R{是否异常}
  R -- 否 --> N[记录正常]
  R -- 是 --> P[提示问题 + 说明影响]
  P --> C{用户选择修复方式}
  C -- 取消 --> K[记录未修复/原因]
  C -- 修复 --> A{需要提权?}
  A -- 是 --> E[弹 UAC/sudo 授权 -> 自研助手执行]
  A -- 否 --> X[直接执行]
  E --> V[验证修复结果]
  X --> V
  V -- 成功 --> OK[记录已修复 + 原值]
  V -- 失败 --> RB[回滚原值 -> 记录失败]
```

- 修复前保存原值；失败/取消时恢复（Windows 注册表代理值/接口 DNS；macOS 系统配置；时间不回滚——记录即可）。
- 每项修复动作最小化，不修改用户其他配置。
- 所有动作写入报告 `fixes` 分区（检测值、选择、执行结果、错误）。

### 7.2 系统时钟

- 检测：服务器 HTTP `Date` 头或自研 NTP 客户端与本地时间比较；|偏差| > 120s → 异常。
- 提示：【时钟不正确】（附偏差秒数与影响：HTTPS 证书/CAS 认证失败）。
- 修复：Windows/macOS 自研助手调用系统 API（提权）；Android 引导到「设置→日期和时间→自动设置」。
- 验证：修复后重新比较；仍 >120s 则记录失败并提示手动处理。

### 7.3 代理服务器

- 检测范围：
  - Windows：WinINET 代理（注册表 `ProxyEnable/ProxyServer/AutoConfigURL`）、WinHTTP 代理、环境变量 `HTTP(S)_PROXY/ALL_PROXY`；对配置代理做 TCP 连接 + HTTP `CONNECT` 探测；
  - macOS：SystemConfiguration 系统代理（HTTP/HTTPS/SOCKS/PAC/自动发现）；
  - Android：`LinkProperties.getHttpProxy()`/`ProxyInfo` + 环境变量。
- 判定：代理地址/端口不可达或 CONNECT 失败 → 【代理不可达】。
- 修复：让用户选择【禁用代理】或【设置新的代理服务器地址】（提示：除非你知道自己在做什么，否则建议【禁用代理】）；新地址先验证 TCP 可达 + CONNECT 成功，不可达拒绝设置；应用修改（提权，保存原值）；再次验证；支持「恢复原代理」。
- Android：只能检测 + 跳转设置/复制配置引导。

### 7.4 DNS（含 DoH）

- 检测：读取系统 DNS；对每个 DNS 自研 UDP 53（TCP 53 兜底）查询 `www.sdu.edu.cn` 与公网域名；识别 DoH/DoT（Windows 加密 DNS 设置、macOS 描述文件、Android Private DNS、浏览器 DoH 仅提示——无法可靠读取浏览器配置）；全部不可用 → 【DNS 不可用】；部分可用 → 提示可用列表。
- 修复：选择预设或自定义；预设 = 10.2.12.153、223.5.5.5、119.29.29.29、114.114.114.114（D19）；验证所选 DNS 可达（UDP/TCP 53 查询成功），不可达拒绝设置；应用修改（提权，保存原值）。
- DoH：检测到仅提示「你正在使用加密 DNS，可能导致校园网内域名解析异常/诊断不完整」，不自动改浏览器设置。
- Android：只能检测 + 引导（跳转 Private DNS 设置、复制地址）。

### 7.5 平台能力矩阵

| 修复项 | Windows | macOS | Android |
|---|---|---|---|
| 时钟检测 | ✅ | ✅ | ✅ |
| 时钟自动修复 | ✅（提权） | ✅（提权） | ❌（引导） |
| 代理检测 | ✅（WinINET/WinHTTP/PAC/env） | ✅（SystemConfiguration） | ✅（LinkProperties/ProxyInfo） |
| 代理自动修复 | ✅（提权） | ✅（提权） | ❌（引导） |
| DNS 检测 | ✅ | ✅ | ✅ |
| DNS 自动修复 | ✅（提权） | ✅（提权） | ❌（引导） |
| ARP 攻击检查 | 已取消 | 已取消 | 已取消 |

> Step 1 只实现 **Windows + Android** 两列；macOS 列 deferred to Step 2（D35），相关修复能力在 Step 2 实现与验收。

### 7.6 提权助手设计

- 同一二进制隐藏模式 `--privileged-helper --op=<json>`，不加载 UI、不联网；stdout 返回 JSON。
- Windows：`ShellExecuteEx(runas)` 拉起；用户取消 UAC → 记录 `denied`。
- macOS：Authorization Services（或 `osascript` 提权入口）拉起同一二进制助手。
- 助手只接受白名单操作（设置时间、设置 DNS、设置/恢复代理），校验参数后执行；不执行任意命令（不调用 shell）。
- 当前无代码签名：Windows 显示未知发布者 UAC 提示；macOS 显示来源提示，需在引导文案说明。

### 7.7 ARP 攻击检查取消说明

原需求 3.3 要求检查 ARP 攻击并尝试恢复。第 4 轮确认取消：
- Windows/macOS/Android 均无法从 DHCP/静态 IP 配置可靠获得「网关应有 MAC」，无法建立可信基线；
- 仅凭「网关 IP 出现多个 MAC」会误报（网关集群/VRRP/负载均衡）；
- 误报后的自动「恢复」动作（清 ARP/静态绑定）可能破坏正常网络。
报告仍记录 IPv4/IPv6 使用情况与默认网关信息，供值班员人工判断。

---

## 8. 下发、配置导入与工单绑定

### 8.1 总体方案

```mermaid
flowchart LR
  P["公开下载页 /net-tool"] --> D["下载通用安装包<br/>(Win11/Win10/Android；macOS deferred to Step 2)"]
  D --> I["安装/解压并运行"]
  T["工单页（登录）"] --> C1["复制配置链接（一次性导入码）"]
  T --> C2["复制离线配置（Ed25519 签名自包含）"]
  C1 --> B["浏览器/剪贴板 → 工具"]
  C2 --> B
  B --> V{"验签 + 时效 + 结构校验"}
  V -- 失败 --> X["拒绝导入，保留原配置"]
  V -- 成功 --> S["保存为当前配置（单一）"]
  S --> R["采集 → 修复 → 切移动网络 → 上传绑定工单"]
  I -.->|"未导入配置"| ST["独立模式：诊断/修复可用<br/>导出 JSON → 网页登录上传（手动填工单号）"]
```

> 核心变化（v1.1）：**下载与工单解耦**——一个通用包服务所有工单；工单相关信息通过服务端签名配置导入；服务端不签名、不重打包任何二进制。

### 8.2 通用安装包

| 平台 | 变体 | 产物 | 说明 |
|---|---|---|---|
| Windows 11 | `win11` | `sdu-net-scanner-win11-x64.zip` | 系统 WebView2；体积小 |
| Windows 10 | `win10` | `sdu-net-scanner-win10-x64.zip` | 内置固定版 WebView2（约 +120MB） |
| macOS | `universal` | ~~`sdu-net-scanner-macos-universal.zip`~~ | **deferred to Step 2（D35）**：Step 1 不构建、不登记 |
| Android | `arm64` / `x86_64`（D36；不做 universal/armv7） | `sdu-net-scanner-android-arm64.apk`（发布）+ x86_64 调试包（AVD 验收） | 构建时固定 keystore 签名一次；侧载 |

- 分发：**公开下载页 `/net-tool`**（无需登录），按浏览器 UA/UA-CH 推荐变体，同时列出全部变体；页面展示 SHA-256 与版本。
- 包内**不含**任何工单信息/令牌；同一版本可被所有用户反复下载；服务端只做静态文件/对象存储与限流，**不做按工单处理**。
- 构建一次（CI/本机）后登记到 `net_tool_releases`，服务端仅按记录下发。

### 8.3 配置与签名

配置是一个**签名信封**，客户端验签后取 payload 使用：

```json
{
  "envelope_version": 1,
  "alg": "Ed25519",
  "kid": "2026-12",
  "payload": {
    "schema_version": 1,
    "config_id": "CFG-...",
    "iat": "2026-12-13T00:00:00+08:00",
    "exp": "2026-12-20T00:00:00+08:00",
    "ticket": {"id": 123, "no": "ZX-20260308-0001", "campus_code": "ZX", "status": "pending"},
    "server": {"base_url": "https://<正式域名>", "upload_path": "/api/net-tool/report"},
    "token": {"value": "<HMAC token>", "expires_at": "2026-12-20T00:00:00+08:00", "jti": "..."},
    "network": {"ssids": ["sdu_net"], "campus_cidrs": ["10.0.0.0/8", "202.194.0.0/16"],
                "gateway_cidrs": ["10.0.0.0/8", "202.194.0.0/16"], "campus_dns": ["10.2.12.153"]},
    "targets": {"ping": [], "trace": []},
    "dns_presets": [{"label": "校内 DNS", "servers": ["10.2.12.153"]}],
    "campuses": [],
    "collect": {"latency_samples": 10, "traceroute_hops": 30, "traceroute_probes": 5,
                "speed_down_seconds": 5, "speed_up_seconds": 5},
    "upload": {"max_bytes": 2097152},
    "features": {"location": true, "speed": true, "logs": true}
  },
  "sig": "<base64url(Ed25519(payload_canonical_bytes))>"
}
```

- **签名算法**：Ed25519；对 payload 的**规范化 JSON**（键排序、无空白、UTF-8）签名；信封携带 `kid`。
- **规范化精确定义（D38，Step 1）**：`canonical = json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")`；顶层与所有嵌套对象按键的 Unicode 码点序排序；无任何多余空白；非 ASCII 字符原样输出 UTF-8（不转义）；**payload 内禁止浮点数**（金额/比例/毫秒一律整数），避免跨语言浮点序列化差异导致验签失败。签名/验签双方必须共用同一实现说明与固定测试向量。
- **公钥**：客户端构建时内置 `kid → 公钥` 映射（支持保留 2 个历史 key，便于轮换）；服务端私钥只放环境变量/受保护文件（`NET_TOOL_CONFIG_SIGNING_KEY`，0600），不入库、不进日志。
- **有效期**：配置 `exp` 默认 7 天（可配）；导入码 10-30 分钟且单次使用；过期后回到工单页重新复制。
- **内容最小化**：配置只含工单标识/令牌/上报地址/参数；**不含**用户姓名、学号、位置等个人信息。
- **单一当前配置**：导入新配置覆盖旧配置；界面显示当前工单号与上报域名；可「清除配置」。

### 8.4 导入流程（协议优先，剪贴板兜底）

**工单页（登录后）**提供两个动作：
1. **复制配置链接**：`POST /tickets/<id>/net-tool/config-code` 生成一次性导入码，返回：
   - 深链：`sdunetscanner://import?code=<code>&srv=<base64url(https://...)>`
   - 纯文本（剪贴板兜底）：同一链接文本 + 工单号提示
2. **复制离线配置**：`GET /tickets/<id>/net-tool/config` 返回签名信封 JSON 文本（可离线导入）。

**工具侧**：
- 协议唤起：Tauri deep-link + single-instance；Windows 首次运行写 `HKCU\Software\Classes\sdunetscanner`；Android intent-filter（macOS Info.plist 为 Step 2）。启动/前台时收到深链 → 解析（导入码或 `cfg=` 内联信封）→ 若为导入码则联网换取。**`srv` 域名校验（D35 安全加固）**：只接受 https 且域名在内置白名单（内置默认域 + 配置签发域）内；不匹配时**不发送导入码**，提示用户改用剪贴板从工单页重新复制并二次确认。
- 剪贴板：启动时读取剪贴板；若内容可识别为导入链接/导入码/签名信封 → 弹确认框（显示工单号/校区/上报域名）；用户确认后导入。Android 打开后自动读取并弹确认（D32）。
- 手动入口：设置页「从剪贴板导入」/「粘贴配置」。
- 失败处理：验签失败/已过期/结构不支持/工单已结束 → 明确提示并**保留原配置**；导入码换取的网络错误 → 提示检查网络/重试，或改用离线配置。
- 成功后：保存当前配置（单一）、进入向导首屏（工单号可见）。

### 8.5 独立模式（无配置）

- 未导入配置/已清除配置时：**仍可完整使用诊断与修复**（预检、采集、Tracert、测速、时钟/代理/DNS 修复），但：
  - **不能自动上报**（无工单、无令牌）；
  - 结果页/完成页提供「导出 JSON」（文件名可含用户手填的工单号，仅本地元数据）；
  - 提示「登录工单系统 → 工单详情/上传离线报告 → 选择或填写工单号后上传」；
  - 版本检查/日志上报仍可用（走内置默认服务地址，D33）。
- 独立模式的价值：用户可先下载自查、或工单页没来得及复制配置时也不阻塞诊断。

### 8.6 上报与兜底

- 上传前校验：互联网可达 + 配置中 `server.base_url` 可达（/readyz）。
- 上传：`POST server.upload_path`，`Authorization: Bearer <token>`，JSON ≤2MB；服务端校验令牌/工单状态 → 解析/入库（`source="probe"`）→ 绑定工单 → 返回短码。
- 幂等：同 `jti` + 报告 hash 重复上传返回已有短码。
- 失败：重试 3 次（2s/5s/10s）→ 仍失败则保存 JSON + 打开/提示网页兜底上传入口。
- 网页兜底：登录后选择自己的未完结工单（或填写工单号，服务端校验可见性）→ 上传 JSON（≤2MB）→ 复用同一解析/入库逻辑绑定。

### 8.7 版本检查、默认服务地址与日志（D33）

- 客户端内置**公开默认服务地址**（构建常量）；仅用于：
  - `GET /api/net-tool/version` 版本检查；
  - `POST /api/net-tool/log` 日志上报。
- 版本检查响应可包含 `default_base_url`（新的默认服务地址）：客户端校验为 HTTPS 后持久化，下次版本/日志走新地址（用于域名迁移/灾备）；**配置中的 `server` 不参与版本检查与日志**。
- 日志：无配置也可上报（无需令牌或可选令牌）；仅含工具版本/平台/阶段/错误码/摘要（≤2KB），不含 PII；用户可在设置关闭。
- **构建期注入（D40，Step 1）**：内置默认服务地址由构建期环境变量 `NET_TOOL_DEFAULT_BASE_URL` 注入（发布构建必须为 https；未注入时构建脚本报错）。正式域名尚未提供，Step 1 使用可配置占位并在测试中指向本地服务端；仅 `debug/test` profile 允许 `http://127.0.0.1:<port>`，避免测试环境被迫引入 TLS。

### 8.8 与 v1.0 方案的差异（移除清单）

| 移除项 | 原因/替代 |
|---|---|
| 按工单下载打包注入（exe 尾段 / macOS Resources / APK assets） | 通用包 + 配置导入（§8.4） |
| 每工单 APK 重签 | 通用 APK 构建时签名一次；服务端不签名 |
| 服务端 JDK/apksigner 依赖 | 不再需要 |
| 每工单下载缓存/缓存表 | 不需要（静态通用包） |
| 「必须先有配置才能使用」 | 独立模式（§8.5） |
| 配置内嵌服务端地址唯一来源 | 上报用配置地址；版本/日志用内置默认地址（可更新） |
## 9. 服务端接口契约草案（sdu-ticket-system 新增，Step 1 实现）

> Step 0 只做契约设计；**Step 1 起本契约进入实现**（服务端 `feat/net-tool-service`）。v1.1 起**没有按工单下载/重打包**接口；配置签发与通用包下载分离。

### 9.1 接口总览

| 编号 | 方法/路径 | 鉴权 | 用途 | 限流 |
|---|---|---|---|---|
| API-01 | `GET /net-tool` | 公开 | 通用工具下载页（平台/变体选择、SHA-256、版本） | 常规 |
| API-02 | `GET /net-tool/download/<platform>/<variant>` | 公开 | 下载通用安装包（静态文件流） | 60 次/IP/小时 |
| API-03 | `GET /tickets/<int:ticket_id>/net-tool` | 登录 + 工单可见性 | 工单页「网络诊断工具」卡片（下载/复制配置/复制离线配置） | 常规 |
| API-04 | `POST /tickets/<int:ticket_id>/net-tool/config-code` | 登录 + CSRF + 工单可见性 | 生成一次性导入码 + 深链 | 10 次/人/小时，20 次/工单/天 |
| API-05 | `GET /tickets/<int:ticket_id>/net-tool/config` | 登录 + 工单可见性 | 下发**签名自包含配置**（离线导入用） | 10 次/人/小时 |
| API-06 | `POST /api/net-tool/import` | 导入码（Bearer code） | 导入码换取签名配置 | 30 次/IP/小时，单码单次 |
| API-07 | `POST /api/net-tool/report` | HMAC 令牌（配置内） | 上传报告并自动绑定工单 | 5 次/令牌，10 次/工单/天，60 次/IP/小时 |
| API-08 | `GET /api/net-tool/version` | 公开 | 版本检查（可返回新的默认服务地址） | 60 次/IP/小时 |
| API-09 | `POST /api/net-tool/log` | 公开（可选令牌） | 崩溃/使用日志上报（无 PII、可关闭） | 120 次/IP/小时 |
| API-10 | `GET/POST /net-tool/upload` | 登录 + CSRF | 网页兜底上传：离线/独立模式 JSON，绑定工单 | 5 次/人/小时 |
| API-11 | `GET/POST /admin/net-tool` | 系统管理员 | 维护 SSID/IP 段/目标/DNS 预设/参数/版本/默认服务地址 | 常规 |
| API-12 | `GET /admin/net-tool/reports` | 工作人员（按校区）/管理员 | 探针报告只读列表/筛选（D43） | 常规 |

### 9.2 API-02 通用包下载

`GET /net-tool/download/windows/win10`
- `platform` ∈ `windows|android`（Step 1）；`macos` 为 **deferred to Step 2（D35）** 保留枚举，Step 1 请求返回 **404 not_found**（不返回 503，避免暴露路线图）。`variant`：Windows `win11|win10`，Android `arm64|x86_64`（D36）。
- 从 `net_tool_releases` 查当前 active 版本；文件位于 `instance/net-tool/releases/<version>/<platform>/<file>`（或对象存储，返回 302）。
- 响应：zip / apk；头 `X-Net-Tool-Version`/`X-Net-Tool-SHA256`。
- 错误：404（无对应产物）、429（限流）、503（文件缺失）。
- 审计：可选记录匿名下载（平台、IP、时间），不关联工单。

### 9.3 API-03/04/05 工单页配置

**API-03**：返回工单页片段/JSON：
```json
{"ok": true, "ticket_no": "ZX-20260308-0001", "can_issue_config": true,
 "download_page": "/net-tool", "config_code_path": "/tickets/123/net-tool/config-code",
 "offline_config_path": "/tickets/123/net-tool/config"}
```

**API-04**（POST，CSRF）：生成一次性导入码并返回深链：
- 服务端生成高强度导入码（≥50 bit，如 10 位 base32），`code_hash=sha256(code)` 存 `net_tool_import_codes`；TTL 10-30 分钟；单次使用；绑定工单/创建人。
- 响应：
```json
{"ok": true, "code": "K7F3Q2M9XZ", "expires_at": "2026-12-13T00:45:00+08:00",
 "deep_link": "sdunetscanner://import?code=K7F3Q2M9XZ&srv=aHR0cHM6Ly8uLi4",
 "clipboard_text": "【SDU 网络诊断配置】工单 ZX-...；打开工具后从剪贴板导入。sdunetscanner://import?...",
 "ticket_no": "ZX-20260308-0001"}
```

**API-05**（GET）：返回签名自包含配置信封（§8.3），`Content-Type: application/json`，头 `Cache-Control: no-store`；可附带 `Config-Disposition` 或页面复制文本。
- 校验：工单可见性（提交人/本校区工作人员/管理员）；工单状态非终态；令牌/配置有效期生成。
- 错误：403/404（不可见/不存在）、409（工单已结束）、429（限流）。

### 9.4 API-06 导入码换取配置

`POST /api/net-tool/import`
- Body：`{"code":"K7F3Q2M9XZ","platform":"windows","tool_version":"0.1.0"}`
- 处理：校验 code 存在/未使用/未过期 → 标记已用（原子）→ 生成签名配置信封（同一工单，重新生成 token/jti/exp）→ 返回。
- 响应 200：`{"ok": true, "config": {envelope...}}`。
- 错误：`400 invalid_code|expired|used|invalid_payload`、`404 ticket_not_found`、`409 ticket_closed`、`429 rate_limited`。
- 安全：HTTPS；不返回任何用户个人信息；导入码只可用一次；服务端记录 IP/平台/工具版本（审计）。**CSRF：API-06/07/09 为原生客户端免会话调用，必须逐视图 `csrf.exempt`；API-04/10/11/12 为浏览器表单，保留 CSRF；API-08 为 GET，无 CSRF 豁免需要**（T01 报告中"06/07/08/09"的口径以本条为准）。

### 9.5 API-07 上传报告

`POST /api/net-tool/report`
- Header：`Authorization: Bearer <HMAC token>`、`Content-Type: application/json`、`X-Net-Tool-Version`。
- Body：报告 JSON（≤2MB；`schema_version` 必须支持）。
- 处理：校验令牌 → 工单存在/未关闭 → 解析/分析（`net_tool_analyzer`）→ 创建 `DiagnosticReport(source="probe", ticket_id=<绑定>, payload_json, verdict_level, summary, issues_json, code)` → 审计 → 返回。
- 响应 200：
```json
{"ok": true, "code": "DIAG-ABC123", "ticket_no": "ZX-20260308-0001", "verdict_level": "warn", "summary": "...", "issue_count": 4, "ticket_url": "/tickets/123"}
```
- 错误码（统一口径，D37/D39）：`400 invalid_token|invalid_payload|unsupported_schema`（结构/解析非法）、`403 token_ticket_mismatch`（tid 与令牌记录不一致）、`404 ticket_not_found`、`409 ticket_closed`（**幂等重复不返回 409**，返回 200 已有短码）、`413 too_large`（**>2MB 一律 413，不再混用 400**）、`429 rate_limited`、`503 signing_unavailable`。
- 幂等：同 `jti` + 报告 `report_hash` 重复上传返回已有 `code`（200）。
- **令牌格式与校验（D39，Step 1 精确化）**：`Authorization: Bearer v1.<base64url_nopad(payload_json)>.<hex(hmac_sha256(key_kid, "v1."+b64url+":"+str(ticket_id)))>`；`payload_json={"tid":<int>,"jti":"<uuid>","kid":"<key id>","exp":"<UTC ISO8601>"}`（序列化后**不再重排**，按收到字节校验）。
  - `tid` **只来自令牌 payload**（API-07 路径无 ticket_id）：服务端校验令牌 HMAC（`hmac.compare_digest`）→ `kid` 映射到密钥（`NET_TOOL_TOKEN_KEY` 支持 `kid→key` 表，key≥32 字节）→ `tid` 对应工单存在且未终态 → 未过期（允许 ±60s 时钟偏移）→ `net_tool_uploads` 中 `(token_jti, report_hash)` 不存在（幂等）且该 jti / 该工单计数未超限。
  - **`report_hash` 定义**：`sha256(报告 canonical JSON 的 UTF-8 字节)`（canonical 规则同 D38，但报告允许整数/字符串/布尔/数组/对象，禁止 float；服务端收到字节后按同一规则重算）。
  - 错误码：令牌格式/HMAC/过期 → `400 invalid_token`；`kid` 未知 → `400 invalid_token`；`tid` 工单不存在或不可见 → `404 ticket_not_found`；工单已终态 → `409 ticket_closed`；令牌与记录不一致（伪造 tid 命中他人工单）→ `403 token_ticket_mismatch`；重复（同 jti+report_hash）→ **200 幂等返回已有短码**（不返回 409）。令牌与密钥不入日志。
- 安全：严格 JSON schema 校验；字符串只存储不执行；不抓取报告内 URL（防 SSRF）。

### 9.6 API-08/09 版本检查与日志

**API-08** `GET /api/net-tool/version?platform=windows&arch=x64&variant=win10&tool_version=0.1.0`
→
```json
{"latest": "0.2.0", "min_supported": "0.1.0", "notes": "...",
 "download_page": "/net-tool", "default_base_url": "https://<正式域名>"}
```
- `default_base_url` 可选：客户端校验为 HTTPS 且非空后持久化，用于后续版本/日志；不返回包体。

**API-09** `POST /api/net-tool/log`（公开，可选令牌）
- Body：`{"kind":"crash|usage","platform":"windows","tool_version":"0.1.0","stage":"...","code":"...","message":"...","ticket_no":"(可空)"}`；message ≤2KB；不含 PII/SSID/MAC/位置。
- 响应 204；限流；审计。
- 独立模式也可上报（无令牌）。

### 9.7 API-10 网页兜底上传

- 页面：登录后选择自己的未完结工单（或填写工单号，服务端校验可见性）→ 上传 JSON（≤2MB）→ 服务端复用 `net_tool_report` 的解析/入库逻辑（`source="probe"`、绑定工单）→ 返回短码。
- CSRF：Flask-WTF；只接受 `.json` 且按 JSON 解析（不信任扩展名）。
- 权限：提交人只能绑定自己的工单；工作人员可绑定本校区工单；系统管理员不限。
- 限流：5 次/人/小时；同文件 hash 幂等。

### 9.8 API-11 管理配置与 API-12 只读报告列表（D43）

- 维护项：SSID 名单、校内 CIDR/网关 CIDR、校内 DNS、ping/trace 目标、DNS 预设、采集参数、测速站地址、版本开关、最小支持版本、默认服务地址（用于版本/日志）。
- 落库：`net_tool_networks`/`net_tool_targets`/`net_tool_dns_presets`/`net_tool_settings`；变更写审计日志。
- 基础产物通过运维脚本/CI 放到 `instance/net-tool/releases/`，由 `net_tool_releases` 表登记。
- 签名私钥不在后台展示/编辑（只读环境变量），后台可查看当前 `kid` 与公钥指纹。
- **API-11 契约**：`GET /admin/net-tool` 返回表单（networks/targets/dns_presets/settings/releases 摘要 + 当前 `kid`/公钥指纹）；`POST /admin/net-tool`（CSRF）按分区提交并校验（CIDR/端口/URL 只允许 https/整数范围），落库 + 审计；仅系统管理员。错误：400 invalid_field、403 forbidden、429。
- **API-12 契约（D43，只读）**：`GET /admin/net-tool/reports?campus=<code>&verdict=<level>&source=probe&page=&per_page=`；返回页面（分页列表：短码/工单号/校区/时间/verdict/摘要/平台/工具版本）；权限：系统管理员看全部，工作人员仅本校区（**按 `tickets.campus_id` join 过滤**，非报告表 `campus_id`——probe 报告该字段可能为 NULL）；越权/不存在统一 404；无编辑动作。

### 9.9 与现有网页快检接口的关系

| 现有接口 | 处理 |
|---|---|
| `POST /help/diag/web-report`（64KB） | 保留不变 |
| `GET /help/diag/report/<code>`/`/raw` | 保留；探针报告复用同一读取/鉴权逻辑（`can_read_report`） |
| 旧探针接口 `/help/diag/upload`、`probe-speed`、`probe-files/*` | 历史遗留，不恢复；新方案用 §9 接口 |
| v1.0 草案的按工单下载接口 | **删除**（不再按工单打包） |

### 9.10 错误码汇总

| HTTP | code | 含义 |
|---|---|---|
| 400 | invalid_code / expired / used | 导入码无效/过期/已使用 |
| 400 | invalid_token / invalid_payload / unsupported_schema | 令牌无效/过期；请求结构或解析不合法（**超 2MB 见 413，不在此行**） |
| 403 | token_ticket_mismatch / forbidden | 令牌与工单不匹配/无权 |
| 404 | ticket_not_found / not_found | 工单或资源不存在（含无权查看，避免预言机） |
| 409 | ticket_closed | 工单已结束（**幂等重复上传不返回 409；同 jti+report_hash 返回 200 已有短码**） |
| 413 | too_large | 超过 2MB |
| 429 | rate_limited | 限流 |
| 503 | package_missing / signing_unavailable | 通用包缺失/签名密钥未配置 |
## 10. 数据模型草案

### 10.1 复用表与变更

`diagnostic_reports`（复用）：

| 字段 | 变更 | 说明 |
|---|---|---|
| `source` | 值新增 `"probe"` | 工具上传的报告 |
| `payload_json` | 上限从 64KB 提高到 **2MB**（仅 probe 路径校验 2MB；web 仍 64KB） | 报告原文 |
| `ticket_id` | 上传时自动写入 | 自动绑定 |
| `code` | 沿用 `DIAG-XXXXXX` | 与网页快检一致 |
| `expires_at` | 绑定后永久（清理只清未绑定且过期的） | — |
| `tool_version`（新增，可空） | `VARCHAR(32)` | 客户端版本 |
| `schema_version`（新增，可空） | `SMALLINT` | 报告 schema 版本 |

> **上限分流（D37）**：2MB 仅对 probe 路径（API-07 直传 / API-10 网页兜底）生效；现有网页快检 `POST /help/diag/web-report` 保持 64KB 不变；客户端裁剪规则不变（BR-16）。
> **迁移编号（D37）**：迁移脚本编号以仓库实际 Alembic 链为准（`0014_net_tool` 经 T01 勘察确认**可用**：migrations head=`0013`，revision 固定 `0014`、down_revision `0013`）。迁移内容：给 `diagnostic_reports` 加 `tool_version`/`schema_version` 两列 + 新增下表中的导入码/审计表；历史数据保持 NULL。**不再有「按工单打包缓存」相关表。**

### 10.2 新增表

**`net_tool_import_codes`**（一次性导入码）：

| 字段 | 类型 | 说明 |
|---|---|---|
| id | PK | |
| code_hash | CHAR(64)，唯一，索引 | sha256(code)，不存明文 |
| ticket_id | FK tickets.id，索引 | 绑定工单 |
| created_by | FK users.id | 生成人（登录用户） |
| jti | VARCHAR(64)，唯一 | 本次导入码 id（审计/幂等） |
| expires_at | DATETIME，索引 | 10-30 分钟 |
| used_at | DATETIME，可空 | 已使用时间 |
| used_ip | VARCHAR(64)，可空 | 兑换 IP |
| created_at | DATETIME | |

**`net_tool_config_issues`**（签名配置签发审计，可选）：

| 字段 | 类型 | 说明 |
|---|---|---|
| id | PK | |
| ticket_id | FK，索引 | |
| config_id | VARCHAR(64)，索引 | 配置 jti |
| kid | VARCHAR(16) | 签名密钥版本 |
| mode | VARCHAR(16) | `code|offline`（导入码换取/离线配置） |
| created_by | FK users.id，可空 | 离线配置的签发人 |
| expires_at | DATETIME | 配置有效期 |
| ip | VARCHAR(64) | |
| created_at | DATETIME | |

**`net_tool_uploads`**（上传审计/限流/幂等）：id(PK)、ticket_id(FK,索引)、report_id(FK,可空)、token_jti(VARCHAR64,索引)、report_hash(CHAR64)、platform(VARCHAR16)、tool_version(VARCHAR32)、ip(VARCHAR64)、bytes(INT)、status(VARCHAR16: ok/rejected/duplicate)、error(VARCHAR128)、created_at(DATETIME,索引)。
- 索引：`(token_jti, created_at)`、`(ticket_id, created_at)`；**唯一约束 `(token_jti, report_hash)`**（幂等落点）。
- 限次口径：`status='ok'` 计入 5 次/令牌、10 次/工单/天；`rejected` 计入 IP 限流但不计入令牌次数；`duplicate` 不计次。

**`net_tool_releases`**（通用产物登记）：id、version、platform、arch、variant、filename、sha256、size_bytes、min_supported、notes、active、created_at。

**`net_tool_downloads`**（通用包下载审计，可选）：id、version、platform、variant、ip、bytes、sha256、created_at；**不关联工单**（公开下载）。

**`net_tool_logs`**：id、ticket_id（可空）、platform、tool_version、kind（crash/usage）、stage、code、message（≤2048）、ip、created_at。

**`ap_fingerprints`**（BSSID 指纹库）：id、bssid（唯一）、ssid、campus_id、building_id、lat/lng/accuracy（可空）、source（report/manual）、seen_count、first_seen_at、last_seen_at、updated_by。

**`net_tool_settings`**：key/value（JSON），采集参数、版本开关、最小支持版本、测速站、**默认服务地址**（版本/日志用）等。

> 签名私钥与 HMAC 密钥不放数据库：`NET_TOOL_CONFIG_SIGNING_KEY`（Ed25519 私钥）、`NET_TOOL_TOKEN_KEY`（HMAC）只通过环境变量/受保护文件注入；公钥随客户端构建内置。

### 10.3 报告 JSON schema（`schema_version=1`，≤2MB，节选）

> **数值约定（D38/契约 §4）**：报告 JSON **禁止浮点数**——速率用 `*_kbps`（整数）、坐标用 `lat_e6/lng_e6`（1e-6 度整数）、精度用 `accuracy_dm`（分米整数）、百分比用整数。下述示例已按此调整。

```json
{
  "schema_version": 1,
  "tool_version": "0.1.0",
  "platform": "windows",
  "arch": "x64",
  "generated_at": "2026-12-10T04:30:00+08:00",
  "ticket": {"no": "ZX-20260308-0001"},
  "precheck": {
    "status": "campus_no_internet",
    "steps": [
      {"key": "gateway", "ok": true, "rtt_ms": 3},
      {"key": "campus_dns", "ok": true, "rtt_ms": 12},
      {"key": "campus_site", "ok": true, "rtt_ms": 40},
      {"key": "internet", "ok": false, "error": "timeout"}
    ],
    "classification": "A"
  },
  "network": {
    "access": "campus_wifi",
    "adapters": [{"name": "WLAN", "type": "wifi", "mac": "24:EB:16:4C:96:9F",
      "driver": {"name": "Intel(R) Wi-Fi 7 BE202", "version": "...", "date": "..."},
      "status": "up", "link_speed_kbps": 866700,
      "ipv4": [{"address": "10.x.x.x", "prefix": 24, "gateway": "10.x.x.1"}],
      "ipv6": [], "dns": ["10.2.12.153"], "mtu": 1500, "is_virtual": false}],
    "routes": [{"dst": "0.0.0.0/0", "gateway": "10.x.x.1", "iface": "WLAN", "metric": 0}],
    "proxy": {"enabled": true, "type": "http", "host": "127.0.0.1", "port": 7890,
              "pac": "", "sources": ["wininet"], "reachable": false},
    "dns": {"servers": ["10.2.12.153"],
            "queries": [{"server": "10.2.12.153", "ok": true, "rtt_ms": 9}],
            "doh": {"detected": false, "evidence": []}}
  },
  "wifi": {
    "scan_status": "ok",
    "current": {"ssid": "sdu_net", "bssid": "AA:BB:CC:DD:EE:FF", "rssi_dbm": -55,
      "frequency_mhz": 5745, "channel": 149, "width_mhz": 80, "standard": "11ax",
      "security": "WPA2-Enterprise", "link_speed_kbps": 866700, "oui_vendor": "..."},
    "scan": [{"ssid": "sdu_net", "bssid": "...", "rssi_dbm": -55, "frequency_mhz": 5745,
      "band": "5G", "channel": 149, "width_mhz": 80, "standard": "11ax",
      "security": "WPA2-Enterprise", "hidden": false}]
  },
  "location": {
    "primary": {"source": "system", "lat_e6": 36670000, "lng_e6": 117050000, "accuracy_dm": 300, "timestamp": "..."},
    "all_sources": [{"source": "cell", "cells": [{"type": "lte", "mcc": 460, "mnc": 0,
      "tac": 1234, "cid": 5678, "pci": 123, "rsrp": -90}]}],
    "manual": {"campus_code": "ZX", "building": "3号楼", "room": "301"},
    "ap_fingerprint": {"bssid": "...", "campus_code": "ZX", "building": "..."}
  },
  "system": {
    "collect_error": null,
    "device": {"manufacturer": "...", "model": "...", "type": "laptop"},
    "cpu": {"model": "...", "arch": "x86_64", "cores_physical": 8, "cores_logical": 16},
    "memory_total_mb": 16384, "disk_total_gb": 512, "disk_free_gb": 200,
    "gpu": "...", "battery": {"present": true, "percent": 80, "charging": true},
    "os": {"name": "Windows 11", "version": "10.0.22631", "build": "...", "vm": false},
    "time": {"timezone": "Asia/Shanghai", "local": "...", "utc_offset_min": 480,
             "skew_sec": 2, "uptime_seconds": 12345},
    "display": {"screen": "1920x1080@1x", "language": "zh-CN"}
  },
  "perf": {
    "targets": [{"key": "gateway", "host": "10.x.x.1", "method": "icmp",
      "sent": 10, "received": 9, "loss_pct": 10,
      "min_ms": 2, "median_ms": 3, "p90_ms": 5, "max_ms": 8, "jitter_ms": 1}],
    "skew_sec": 2
  },
  "traceroute": [
    {"key": "gateway", "target": "10.x.x.1", "family": "v4", "method": "icmp",
     "reached": true, "hops": [
       {"ttl": 1, "addrs": ["10.x.x.1"], "sent": 5, "recv": 5, "loss_pct": 0,
        "min_ms": 2, "median_ms": 3, "max_ms": 5, "jitter_ms": 1}
     ]}
  ],
  "speed": {"status": "ok", "down_kbps": 92300, "up_kbps": 8100, "ping_ms": 8,
            "jitter_ms": 2, "server": "test.sdu.edu.cn", "elapsed_ms": 10500},
  "fixes": [
    {"key": "clock", "detected": {"skew_sec": 300}, "result": "fixed", "detail": "..."},
    {"key": "proxy", "detected": {"reachable": false}, "result": "disabled", "detail": "..."},
    {"key": "dns", "detected": {"servers": ["..."], "ok": false}, "result": "changed", "detail": "..."}
  ],
  "logs": {"steps": [{"t": 0, "stage": "precheck", "msg": "..."}]}
}
```

> 字段命名统一 snake_case；时间为 ISO8601 带时区；IP/MAC 原样上报（隐私约束允许），展示侧脱敏由服务端/前端控制。

### 10.4 数据保留与清理

| 数据 | 保留 |
|---|---|
| 未绑定工单的 `diagnostic_reports` | 24 小时（沿用现有 cleanup_expired） |
| 已绑定工单的报告 | 随工单永久（沿用现状） |
| `net_tool_import_codes` | 过期后 24 小时内清理（单次使用，不得复用） |
| `net_tool_config_issues`/`net_tool_uploads` 审计 | 180 天（可配置） |
| `net_tool_downloads` | 90 天 |
| `net_tool_logs` | 90 天 |
| `ap_fingerprints` | 长期（BSSID 为网络资产信息，不含个人身份） |
| 通用安装包 | 保留最近 N 个版本（回滚用），旧版本按运维策略清理 |

## 11. 安全与隐私

### 11.1 威胁模型（摘要）

| 威胁 | 场景 | 控制 |
|---|---|---|
| 恶意/篡改配置 | 通过链接、剪贴板、协议投递伪造配置，把报告发往攻击者服务器或注入恶意参数 | **Ed25519 验签**（客户端内置公钥，`kid`）；验签失败拒绝导入且不覆盖原配置；导入前用户确认（显示工单号/上报域名） |
| 协议被其他程序劫持 | 其他 App 抢占 `sdunetscanner://` 接收导入码/配置 | 验签保证伪造配置无效；导入码可被劫持者先兑换（一次性，用户可察觉并重新生成）；剪贴板兜底；**不自动导入**，需用户确认 |
| 剪贴板泄露/恶意读取 | 其他进程读取剪贴板中的导入码或离线配置 | 导入码短时效（10-30 分钟）+ 单次使用；离线配置含 Bearer 令牌（提醒用户不要外发）；用户确认前不发起上传 |
| 导入码猜测/重放 | 枚举/复用导入码 | ≥50 bit 随机、TTL、单次原子消费、按 IP/用户限流、审计 |
| 公开下载被滥用/供应链篡改 | 任意人下载、中间人替换包 | 包内无密钥；HTTPS；页面展示 SHA-256；未签名风险提示；Android 固定 keystore 签名（构建时一次）；未来可加签名 |
| 独立模式网页上传越权 | 未登录/越权把报告绑定到他人工单 | 网页上传必须登录 + CSRF + 工单可见性校验（提交人/本校区工作人员/管理员）+ 限流 |
| 报告伪造/骚扰上传 | 用令牌向工单重复灌报告 | HMAC 令牌绑定工单 + 次数上限 + 幂等（同 hash 去重）+ 审计；`source=probe` 明确标注来源 |
| 报告注入/XSS | SSID/位置等字符串含 HTML/脚本 | 服务端只存储不执行；页面全转义（Jinja 自动转义，禁止 safe）；原始 JSON 以 application/json 下载 |
| SSRF | 报告里塞 URL 让服务端抓取 | 服务端不抓取报告内任何 URL；AP 指纹只做字符串入库 |
| 工具被滥用为扫描器 | 用户自定义目标做端口扫描 | 仅允许 ping/trace（ICMP/UDP/TCP 单端口探测），目标/次数受限；不做端口段扫描与并发爆破；界面/文档明确用途 |
| 提权助手滥用 | 助手执行任意命令 | 助手只接受白名单 op 与参数校验，不执行 shell、不联网 |
| 默认服务地址被投毒 | 版本检查响应被篡改指向恶意地址（仅影响版本/日志） | HTTPS 校验证书；只接受 https 且非空；不携带令牌/报告；配置中的上报地址不受影响 |
| 签名私钥泄露 | 私钥被读走导致可伪造配置 | 私钥仅环境变量/受保护文件（0600）、不入库不入日志；独立于其他密钥；**按 kid 轮换与吊销** |
| 恶意深链/剪贴板指向攻击者域 | 工具把一次性导入码发往 `srv=` 指定域名，攻击者换取得含令牌的签名配置 | **域名白名单 + 强制 https**；不匹配不发送 code；发送前二次确认；导入码短时效+单次；审计异常 |
| 管理配置被越权篡改 | 攻击者改 SSID/CIDR/目标/DNS 预设/默认地址，把用户导向恶意目标 | API-11 仅系统管理员 + CSRF + 字段校验 + 变更审计；API-12 只读；威胁模型测试用例 |
| 日志隐私 | 日志含位置/MAC | 日志只含版本/阶段/错误码/摘要（≤2KB），不含 PII/SSID/MAC/位置；可关闭 |

### 11.2 配置签名设计（Ed25519）

- **信封**：`{"envelope_version":1,"alg":"Ed25519","kid":"...","payload":{...},"sig":"base64url"}`（§8.3）。
- **规范化（D38）**：与 §8.3 的精确 D38 定义一致——`json.dumps(payload, sort_keys=True, separators=(",",":"), ensure_ascii=False)` 的 UTF-8 字节；嵌套对象同样排序；**payload 禁止浮点数**（只用整数），避免 Python/Rust 浮点序列化差异；客户端用完全相同规则重算并内置固定测试向量。
- **密钥**：
  - 服务端私钥 `NET_TOOL_CONFIG_SIGNING_KEY`（Ed25519 seed，base64；环境变量或 0600 文件）；
  - 客户端构建时内置 `kid → 公钥` 映射（建议保留 2 个历史 key）；
  - 轮换：服务端新增 `kid` 并双签过渡 → 发布内置新公钥的客户端 → 旧 key 在配置过期后吊销。
- **校验顺序**：信封结构 → `kid` 已知 → `alg` 支持 → 签名 → payload schema → `iat/exp` → 工单字段 → `server.base_url` 为 HTTPS。任一失败 → 拒绝导入、保留原配置、提示原因。
- **不做（配置验签层）**：**配置验签本身**不依赖域名白名单（签名即信任锚）；不校验代码签名证书；服务端不签名任何二进制。**但导入端 `srv` 域名仍强制白名单 + https（§8.4，防导入码外泄），两者不矛盾**：白名单不参与签名校验，只约束导入码投递目标。

### 11.3 隐私清单

| 数据 | 是否采集 | 用途 | 可见范围 |
|---|---|---|---|
| 周边 SSID/BSSID、网卡 MAC | ✅（用户授权后） | 定位问题 AP、BSSID 指纹库 | 报修人本人 + 同校区工作人员 + 系统管理员 |
| 当前 AP BSSID | ✅ | 定位问题 AP | 同上 |
| 位置（经纬度/CellInfo/手动） | ✅ | 确定故障位置 | 同上 |
| 硬件序列号/用户名/软件/进程 | ❌ | — | — |
| 系统型号/OS/驱动版本 | ✅ | 兼容性/驱动问题判断 | 同上 |
| 账号密码 | ❌（永不采集） | — | — |
| 配置内容（工单/令牌/参数） | 仅在工单页签发 | 自动绑定与上报 | 用户本人（本机配置）；服务端审计 |

### 11.4 合规与告知

- 工具首屏显示用途与采集范围说明；用户点击「开始检测」视为同意；
- 配置导入弹窗显示工单号/校区/上报域名，用户确认后才保存；
- 位置/扫描权限按系统弹窗申请，拒绝则降级并继续；
- 报告仅上传到配置中声明的工单系统地址（HTTPS），不上传第三方；
- 日志默认开启但可关闭；不含个人信息；独立模式也可关闭。

## 12. 构建、发布与运维

### 12.1 构建环境矩阵（构建一次，通用包）

| 平台 | 构建机 | 依赖 | 产物 |
|---|---|---|---|
| Windows 11 变体 | Windows 10/11 + Rust + Node + Tauri CLI + VS Build Tools | 系统 WebView2 | `sdu-net-scanner-win11-x64.zip` |
| Windows 10 变体 | 同上 + WebView2 固定版运行时 | 内置固定版 WebView2 | `sdu-net-scanner-win10-x64.zip` |
| macOS | — | — | **deferred to Step 2（D35）**：Step 1 不构建 |
| Android | Windows + Rust + Android NDK 29.0.13846066 + SDK 37 + **Gradle（Tauri 模板 wrapper 锁定，首构建下载并记录版本）** + **JAVA_HOME=JBR 25**（D36/§16.3） | APK 构建时固定 keystore 签名 | `sdu-net-scanner-android-arm64.apk` + x86_64 调试包 |

> 服务端**不参与构建/签名/重打包**；只托管已构建产物与配置签发/上报接口。

### 12.2 版本与产物命名

- 版本：`MAJOR.MINOR.PATCH`；客户端、配置 schema、报告 schema 独立版本；
- 产物名：`sdu-net-scanner-<version>-<platform>-<arch>-<variant>.zip|apk`；
- 服务端登记 `net_tool_releases` 后下载接口才可用。

### 12.3 服务端前置条件（Step 1 运维确认）

1. **Ed25519 配置签名密钥对**：私钥 `NET_TOOL_CONFIG_SIGNING_KEY` 仅服务端环境变量/0600 文件；公钥在客户端构建时内置；**备份私钥**（丢失则需发布新客户端）。
2. **HMAC 上传令牌密钥** `NET_TOOL_TOKEN_KEY`（可轮换，带 `kid`）。
3. **通用产物存储**：`instance/net-tool/releases/<version>/...` 或对象存储；预留最近 N 个版本。
4. **Nginx**：上传接口 `client_max_body_size 3m`；下载支持大文件流式/可选 CDN。
5. **无需** JDK/apksigner/Android build-tools/keystore（均已移到构建机）；服务端不再做 APK 重签。
6. **限流/审计**：公开下载、导入码换取、版本检查、日志上报按 IP 限流；敏感动作写审计。

### 12.4 发布、回滚与密钥轮换

- 发布：构建四类产物 → 登记 `net_tool_releases` → 更新 `latest/min_supported` → 客户端版本检查提示重新下载（不自动更新）。
- 回滚：管理端将 active 切回旧版本 + 调整 `min_supported`；旧包保留。
- 密钥轮换：新增 `kid` → 双签过渡（服务端可同时用旧/新 kid 签发）→ 新客户端内置新公钥 → 旧 kid 在配置过期后停用。
- 域名迁移：更新 `default_base_url`（版本检查响应下发）→ 客户端持久化新默认地址（仅版本/日志）；上报仍走配置内地址，不受影响。

### 12.5 监控

- 下载量/失败率、导入码兑换成功率、报告上传失败率、签名校验失败计数、日志上报量、APK/包版本分布（通过日志与上传的 tool_version 统计）。

## 13. 测试与验收

### 13.1 测试分层

| 层 | 内容 | 环境 |
|---|---|---|
| Rust 单元测试 | 报告 schema/裁剪、统计（min/median/p90/jitter/loss）、**配置规范化与 Ed25519 验签**、导入码/深链/剪贴板文本解析、**默认服务地址更新校验**、traceroute 状态机（mock socket/ICMP）、IE 解析、CIDR/SSID 判定 | 本机 |
| 前端单元/组件 | 向导步骤、导入确认弹窗、独立模式导出、错误文案、链路图渲染 | Vitest + jsdom |
| 契约测试 | 服务端 API 01-12（测试客户端 + 临时库）：配置签发/导入码/签名/上传/网页兜底/管理配置 | sdu-ticket-system 测试套件 |
| 平台验收 | 见 13.2 | Windows 实机 + Android AVD；**macOS deferred to Step 2** |
| 故障注入 | 断网、代理不可达、DNS 不可用、测速超时、上传失败、权限拒绝、**导入码过期/已用/签名被篡改/协议未注册** | 手工/脚本 |

> **Step 1 测试范围（D35）**：只执行 **服务端 + Windows + Android** 用例；macOS 用例（构建/运行/协议/剪贴板/平台能力）统一标 **deferred to Step 2**，逐条列在 `docs/step1/test-plan.md` 与 `docs/step1/tasks.md` 的 deferred 小节，不执行、不计入 Step 1 通过率。

### 13.2 三平台验证矩阵（按用户提供的资源）

| 平台 | 资源 | 能验 | 不能验 | 处理 |
|---|---|---|---|---|
| Windows 11 | 实体机（当前开发机，含 WiFi 网卡） | 全部采集/探测/修复/UI/协议注册/剪贴板/上传 | — | 主要验收平台 |
| Windows 10 | 内置 WebView2 变体（**本机无 Win10 环境**） | 仅构建 + Win11 实机冒烟变体可启动 | Win10 真机/VM 验证 | **未验证**（D41）；记录后续计划，不伪造 |
| macOS 12+ | — | — | — | **deferred to Step 2（D35）**：Step 1 不验证；A19 标记 deferred |
| Android | AVD `Medium_Phone_API_37.0`（x86_64，WHPX） | minSdk 26–target 37 构建；启动/权限/定位(模拟)/剪贴板/深链/上传 | 真实 WiFi 扫描/BSSID/CellInfo；低版本未验证 | A20 通过 + WiFi/CellInfo 标 `UNVERIFIED`；真机后续补 |

### 13.3 性能预算

| 指标 | 目标 |
|---|---|
| 冷启动到首屏 | ≤3s（Win11）/≤5s（Win10 内置 WebView2） |
| 配置导入（剪贴板/离线） | ≤1s（验签）；导入码换取 ≤3s（含网络） |
| 预检 | ≤10s |
| 采集总计（默认目标） | ≤90s（可取消） |
| Tracert 单目标 | ≤20s（30 跳 ×5 次，超时 1s） |
| 测速 | ≤15s |
| 报告大小 | ≤2MB |
| 内存占用 | ≤300MB（桌面） |

### 13.4 验收清单（本阶段）

- [x] `architecture.md` 包含技术栈、模块划分、通用包/配置导入、接口契约草案、数据模型草案、安全/隐私、构建发布、测试验收；
- [x] `service_logic.md` 包含业务流程图、状态机、分步逻辑、分支/异常流程、业务规则与文案表；
- [x] 6 轮问答中用户的全部决策已落入文档（§2 决策记录）；
- [x] tracert 自研方案已给出并附本机技术验证；
- [x] v1.1 明确「通用安装包 + 签名配置导入 + 独立模式 + 服务端不签名」；
- [x] （Step 0 口径）本阶段不改代码；Step 1 起按 §16 实施。
- [x] （v1.2 / Step 1）**D35：macOS 整体 deferred to Step 2**；D36–D43 精调决策已记录（§16）；Step 1 的 11 类测试矩阵与 A01–A32 验收归属见 `docs/step1/test-plan.md`。

### 13.5 本阶段已验证的技术事实

| 验证项 | 方法 | 结果 |
|---|---|---|
| Windows 非特权 TTL 逐跳探测可行 | C# P/Invoke `IcmpSendEcho2` + `IP_OPTION_INFORMATION.Ttl`，目标 202.194.7.7 | TTL=1 → 202.194.3.158 / TTL=2 → 202.194.0.81 / TTL=3 → 58.194.164.130，`Status=11013(IP_TTL_EXPIRED_TRANSIT)`；TTL=4 到达目标，RTT 36-40ms；与系统 `tracert` 一致；**无需管理员权限** |
| test.sdu.edu.cn 为 LibreSpeed 站点 | 请求 `/backend/getIP.php`/`garbage.php?ckSize=1`/`empty.php` | 均 200；`getIP.php` 返回 JSON；可自研 HTTP 客户端完成上下行测速 |
| 本机 WiFi/网卡信息可采集 | `netsh wlan show interfaces/networks`（仅事实核对，产品不调用命令） | 可获取 SSID/BSSID/信道/频段/Radio type；产品将改用 WLAN API |
| Windows 协议注册可行性 | Tauri deep-link 插件文档/社区实现核对 | 可在首次运行时写 `HKCU\Software\Classes`（免管理员）；单实例插件配合转发 |
| 配置签名方案 | 设计（Ed25519 + 规范化 JSON） | **Step 1 实现（T04/T06/T11/T23）**，用固定测试向量验证 Python 签发 ↔ Rust 验签与 D38 一致性 |

> 以上验证说明技术路线可行；Step 1 正式实现 = **Windows + Android 两平台**代码与测试；**macOS 在 Step 2 实现（D35）**。

## 14. 风险与缓解

| 风险 | 影响 | 缓解 |
|---|---|---|
| 配置签名私钥丢失/泄露 | 无法签发新配置 / 可伪造配置 | 私钥独立保管、0600、离线备份；`kid` 轮换与吊销；泄露时立即换 key 并发布内置新公钥的客户端 |
| 协议被其他程序劫持 | 导入码被截获/打开错误应用 | 验签保证配置不可伪造；一次性导入码短时效；用户确认后才导入；剪贴板兜底；协议注册失败有提示 |
| 剪贴板被其他程序读取 | 导入码/令牌泄露 | 导入码短时效+单次；离线配置含 Bearer 令牌（提示不要外发）；用户确认前不上传；可选择只用导入码 |
| Windows 协议注册失败（HKCU 受限/安全软件） | 点击链接无反应 | 启动时检测注册状态并提示；提供「从剪贴板导入」按钮；注册失败不影响剪贴板路径 |
| macOS 首次启动被 Gatekeeper 拦/未注册协议 | 无法唤起/导入 | 放行说明（右键打开/xattr）；提供剪贴板导入；文档说明 |
| Android 自定义 scheme/ROM 限制 | 链接打不开/弹选择器 | 剪贴板导入兜底；打开后自动读剪贴板+确认 |
| 无配置用户不知道要手动上报 | 报告未进工单 | 独立模式完成页强提示 + 导出文件命名含工单号 + 网页上传入口说明 |
| 公开下载被滥用/带宽 | 流量压力 | 限流、可选 CDN/对象存储；包体优化（Win11 包小；Win10 大包仅 Win10 用户） |
| 默认服务地址被投毒 | 版本/日志被导向恶意地址 | HTTPS 校验、只接受 https；不携带令牌/报告；配置上报地址不受影响 |
| 导入码过期/用户操作慢 | 导入失败 | 提示重新从工单页复制；离线配置可长期（7 天）使用 |
| 配置过期（7 天）后才运行 | 上传被拒 | 提示重新复制配置；独立模式导出兜底 |
| Android WiFi/定位权限与 ROM 限制 | 采集缺失 | 降级标注；真机验收；文档说明 |
| Win10 WebView2 包体积（+120MB） | 下载慢/磁盘 | 仅 Win10 变体；页面标注大小；可选 CDN |
| 未签名客户端被 SmartScreen/Gatekeeper 拦 | 用户不敢运行 | 清晰放行说明（图文）、SHA-256 校验、后续再申请证书 |
| Tauri 2 移动端成熟度 | Android 构建/插件问题 | 先做 Android PoC；插件接口隔离；保留原生兜底 |
| 虚拟机无法验证 WiFi | 验收盲区 | 明确「VM 验逻辑、Windows 实机验 WiFi、真机补验」 |
| 报告 2MB 上限被超 | 上传失败 | 客户端裁剪（WiFi 前 50、tracert 目标前 3、日志 200 条） + 服务端 413 提示 |
| 测速结果与官网不一致 | 值班员误判 | 同协议同参数（5s+5s）；同时记录工单服务器对照；界面注明受无线/后台占用影响 |
| 单配置覆盖导致多工单切换不便 | 用户需重新导入 | 设计接受（D30）；保留「最近配置」提示与一键重新导入；未来可评估多配置 |

## 15. 后续步骤（Step 1+）

| 步骤 | 内容 | 产出 |
|---|---|---|
| Step 1（本阶段） | **服务端 + Windows 客户端 + Android 客户端**（D35）：服务端迁移/Ed25519 签发/HMAC/导入码/上传/分析器/网页（下载页/工单卡片/兜底上传/管理）；客户端 Tauri 骨架 + 配置导入（协议/剪贴板/验签/默认地址/独立模式）+ 自研探测引擎（ping/tracert/测速/DNS/网卡/WiFi/系统信息）+ 快速修复（时钟/代理/DNS + 提权助手）+ 上报/兜底/版本检查/日志 + Windows 与 Android 打包 + 11 类测试与 A01–A32 验收 | 可交付的 服务端 + Windows + Android（见 docs/step1/report.md） |
| Step 2 | **macOS 端**（用户 Mac VM 就绪后）：平台适配（CoreWLAN/CoreLocation/SystemConfiguration）、entitlements、协议注册、ad-hoc 签名与构建、VM/真机验收、A19 | macOS 可交付版本 |
| Step 3 | 上线/运维：正式域名与生产密钥（Ed25519/HMAC）注入、产物登记与灰度、监控、用户/管理员文档、发布与回滚演练 | 生产发布 |

## 16. Step 1 实施范围与精调决策（v1.2 新增）

### 16.1 范围与完成定义（D35）

| 项 | 内容 |
|---|---|
| Step 1 范围 | **服务端 `sdu-ticket-system`**（API-01~12、迁移、`net_tool_analyzer`、公开下载页/工单卡片/网页兜底/管理页）+ **Windows 客户端** + **Android 客户端** |
| 移出范围 | **macOS 整个端**（实现/构建/验收/产物/测试用例）→ **deferred to Step 2** |
| 完成定义 | 服务端 + Windows + Android 实现并验收通过：A01–A18、A20–A32、API-01~12、11 类测试、安全/隐私/可用性；`docs/step1/report.md` **必须明确标注 macOS 未完成/已移出**；`docs/step1/tasks.md` 含 "Deferred to Step 2 (macOS)" 小节（任务/依赖/估算/验收条件）；**不得把 macOS 标记为完成** |
| 交付物 | `docs/step1/{architecture-delta,tasks,test-plan,review-log,report}.md`；`evidence/step1/`（env-check、测试日志、报告、截图、构建元数据、产物 SHA-256） |
| 约束 | 纯本地执行、**不 push**、不使用云端/远程 CI；`main` 只读；**不调用系统命令**；不提交密钥；不伪造测试结果；工期 ≤1 个月（4 周） |

### 16.2 精调决策汇总（D36–D43）

| 编号 | 主题 | 结论 | 影响 |
|---|---|---|---|
| D36 | Android 平台基线 | compile/targetSdk **37**、minSdk 26、ABI **arm64-v8a + x86_64**（AVD 验收），armv7 不做 | §3.1、§12.1、构建脚本、test-plan |
| D37 | 迁移编号 + 2MB 分流 | 迁移编号以仓库实际 Alembic 链为准；**2MB 只对 probe 路径（API-07/10）**，web-report 保持 64KB | §10.1、§9.5、§9.7、服务端迁移与测试 |
| D38 | 配置规范化 | `json.dumps(sort_keys=True, separators=(",",":"), ensure_ascii=False)` UTF-8；嵌套排序；**禁止 float** | §8.3、§11.2、签名/验签测试向量 |
| D39 | HMAC 令牌格式 | `v1.<b64url(payload)>.<hex hmac>`，payload=tid/jti/kid/exp；次数上限由 `net_tool_uploads` 计数 | §9.5、§11.2、服务端鉴权 |
| D40 | 默认服务地址 | 构建期 `NET_TOOL_DEFAULT_BASE_URL` 注入；仅 debug/test profile 允许 loopback http；发布强制 https | §8.7、构建/测试 |
| D41 | Win10 变体边界 | 两变体都构建；Win11 实机冒烟两者；Win10 实机验证如实标"未验证" | §12.1、test-plan、report 风险 |
| D42 | probe 分析器 | 新增 `net_tool_analyzer`，复用 `diag_analyzer` 规则/issue 结构 | §9.5、§10、值班员面板 |
| D43 | API-12 范围 | 只读报告列表/筛选（管理员 + 本校区工作人员） | §9.8、服务端任务 |

### 16.3 Step 1 平台基线（冻结，禁止升级/降级）

| 项 | 值 |
|---|---|
| Windows | Windows 11 x64（主验收）；Win10 变体仅构建 + Win11 冒烟（D41） |
| Android | minSdk 26 / compileSdk=targetSdk **37** / NDK **29.0.13846066** / Gradle **9.9.2** / JAVA_HOME=JBR 25.0.4.1；ABI arm64-v8a + x86_64 |
| Rust / Tauri | rustc/cargo **1.100.1**（x86_64-pc-windows-msvc）、Tauri CLI **2.13.0**、Node **26.13.1** |
| 服务端 | Python **3.13.12** venv、Flask 3、SQLAlchemy、SQLite WAL；pytest **9.2.0**、hypothesis、ruff/mypy/bandit；toxiproxy **2.12.0** |
| 测试密钥 | Ed25519 测试密钥对（私钥仅本地 env/受保护文件、不入库；公钥内置客户端构建）、HMAC 测试密钥；生产密钥在 Step 3 注入 |
| 默认服务地址 | 构建期 `NET_TOOL_DEFAULT_BASE_URL`（D40）；正式域名待提供 |
| WebView2/驱动 | WebView2/Edge 159.0.4402.55、msedgedriver 159.0.4402.55（tauri-driver E2E 用） |

### 16.4 Deferred to Step 2：macOS 保留点

| 保留点 | Step 1 处理 | Step 2 接管 |
|---|---|---|
| 平台 trait / 模块边界 | `platform` trait 保留 `macos` 分支，返回 `Unsupported { reason: "deferred_to_step2" }`；不写 macOS 专用实现 | CoreWLAN/CoreLocation/SystemConfiguration 适配 |
| 构建与产物 | 不产出 macOS 目标；下载页只登记 Windows/Android 变体 | universal 构建 + ad-hoc 签名 + entitlements |
| 接口契约 | 客户端/服务端接口平台无关，无 macOS 专用字段（Android 的 CellInfo 等平台字段可选） | 直接复用 |
| 测试与验收 | A19 及所有 macOS 用例标 **deferred**，不执行、不计入通过率 | 在 macOS VM 执行 A19 + 平台用例 |
| 文档 | 本文档保留 macOS 设计章节并标 deferred；report.md 明示未完成 | Step 2 报告 |

### 16.5 Step 1 测试与验收归属

- 11 类测试矩阵、工具、命令、证据路径、覆盖与状态 → `docs/step1/test-plan.md`（macOS 用例标 deferred）。
- 任务队列、人时估算、依赖/并行组、写范围、验收标准、commit → `docs/step1/tasks.md`（末尾含 "Deferred to Step 2 (macOS)"）。
- 主 review 记录与评审子 agent 结论 → `docs/step1/review-log.md`。
- 最终结论、证据清单、复跑命令、风险、Step 2 计划 → `docs/step1/report.md`。

## 附录 A：问答结论摘要（6 轮）

| 轮次 | 主题 | 关键结论 |
|---|---|---|
| 第 1 轮 | 16 问：范围/仓库/UI/权限/签名/工单注入/平台/定位/隐私/流程/上传/目标/测速/修复/验收/约束 | 见 D01-D16、D18-D20、D22 |
| 第 2 轮 | 12 问：技术栈/工单下发/上传鉴权/流程分支/校园网判定/DNS/ARP/隐私/更新日志/验收/形态/下发入口 | 技术栈待定→第 3 轮定 Tauri；AP 离线中止不采集；去序列号；仅版本提示；只保留学生向导 |
| 第 3 轮 | 4 问 | **Tauri**；无基站定位、上报 CellInfo；预检顺序网关→校内 DNS→校内站点→公网；配置注入改为 App Resources/exe（v1.0） |
| 第 4 轮 | 4 问 | 取消 ARP；Win10 内置 WebView2、Win11 用系统；网页兜底上传；值班员完整分区 + 原始 JSON |
| 追加 | tracert | **不使用系统命令，自研实现**（§6.7） |
| **第 5 轮** | **8 问：配置注入交互/配置形态/真实性/分发/多配置/移除打包/协议注册/Android 剪贴板** | **改为通用包 + 签名配置导入（协议优先、剪贴板兜底）；一次性导入码 + 签名自包含配置双形态；仅配置签名校验；公开下载页；单一当前配置；完全移除按工单打包；Win HKCU 注册；Android 自动读剪贴板+确认** |
| **第 6 轮** | **2 问：独立模式手动上报/无配置版本日志** | **无配置可独立诊断，导出 JSON 后网页登录手动填工单号上传；版本检查与日志走内置公开默认地址（可更新），配置中的服务端地址只用于报告上报** |

## 附录 B：参考实现与现有代码

| 参考 | 位置 | 参考点 |
|---|---|---|
| 旧 Rust 探针 v0.2 | git 历史 `0174fe9`/`01c4e4e` 的 `tools/probe/`（后被 `d161378` 移除） | TCP/DNS/HTTP/测速探测思路、Android 采集字段、构建流水线 |
| 现有网页快检 | `ticket/blueprints/diag.py`、`ticket/services/diag*.py` | 报告短码/绑定/鉴权/展示模式；预检三态分类思路 |
| 现有诊断报告模型 | `ticket/models/help.py`（`DiagnosticReport`） | 复用 |
| 诊断报告展示 | `ticket/templates/tickets/_detail_diag_*.html` | 值班员面板样式与结构 |
| 校园地图/楼栋数据 | `ticket/static/data/campus-maps/*.json`、`ticket/models/building.py` | 手动位置选择/定位映射 |

## 附录 C：变更记录

| 日期 | 版本 | 变更 |
|---|---|---|
| 2026-12-10 | v1.0 | Step 0 初版：完成 4 轮问答澄清、技术选型（Tauri 2）、架构/接口契约/数据模型/安全/测试设计；追加 tracert 自研约束并完成 Windows 技术验证 |
| 2026-12-13 | v1.1 | 下发方案变更：取消按工单打包/注入/APK 重签/每工单缓存，改为**通用安装包 + Ed25519 签名配置导入**（一次性导入码 + 离线自包含配置；协议优先、剪贴板兜底）；新增**公开下载页**与**无配置独立模式**；版本检查/日志走内置默认服务地址；服务端不再签名；新增导入码/配置签发审计数据模型与接口契约。 |
| 2026-12-13 | **v1.2（Step 1 精调）** | 新增 **D35 macOS 整体移出 Step 1（deferred to Step 2）**；新增 D36 Android 平台基线（API 37、arm64+x86_64）、D37 迁移编号与 2MB/64KB 分流、D38 配置规范化精确化（禁 float）、D39 HMAC 令牌格式、D40 默认地址构建期注入、D41 Win10 变体验证边界、D42 probe 报告分析器、D43 API-12 只读范围；§3.1/§3.4/§7.5/§8.2/§12.1/§13.2 标注 macOS deferred；§15 路线图重排为 Step 1=server+Win+Android / Step 2=macOS / Step 3=上线；新增 §16 Step 1 实施范围与精调决策。 |
