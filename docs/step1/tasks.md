# Step 1 任务队列与分段工程时间排队（tasks.md）

| 项目 | 内容 |
|---|---|
| 阶段 | Step 1：服务端 + Windows 客户端 + Android 客户端 工程实现（**macOS deferred to Step 2**，D35） |
| 版本 | v1.0（2026-12-13，阶段 2 产出；随执行持续更新） |
| 唯一事实来源 | **本文件**：任务状态、实际人时、commit、证据路径、评审结论均在此更新；任务卡以本文件为准 |
| 基线 | scanner `main @ 6dccef8`（tag `step1-base`）；server `origin/main @ c201ee7` |
| 集成分支 | `feat/net-tool-scanner` / `feat/net-tool-service`（均不 push） |
| 计量方式 | **人时（小时）**，不排日历日期；并给出依赖、并行组、关键路径与累计人时 |
| 工期约束 | 总工期 ≤1 个月（4 周 ≈ 160 人时/关键路径） |
| 关联 | docs/step1/architecture-delta.md（D35–D43）、docs/step1/test-plan.md（11 类矩阵） |

## 0. 范围与完成定义（D35）

- **Step 1 范围**：服务端 `sdu-ticket-system` + Windows 客户端 + Android 客户端。
- **移出范围**：macOS 整个端 → 见 §9 "Deferred to Step 2 (macOS)"；不实现/不构建/不验收，不标记完成。
- **完成定义**：服务端 + Windows + Android 实现并验收通过（A01–A18、A20–A32；API-01~12；11 类测试；安全/隐私/可用性）；`docs/step1/report.md` 明示 macOS 未完成；证据齐全且可复跑。
- **硬约束**：纯本地、不 push、无云端/远程 CI；main 只读；不调用系统命令；不提交密钥；不伪造测试结果；版本冻结（见 architecture §16.3）。

## 0.1 用户授权与预设决策（2026-12-13，规则 1 的显式授权依据）

用户对"无人值守执行"的授权（原话要点，已记录）：

| 断点 | 授权处理 |
|---|---|
| **Node 26 ↔ Vite/Tauri 兼容性** | **必须用尽手段反复提醒用户（含播放音频提醒）**；若 **1 小时内无用户确认动作 → 停止当前轮**。不得自行升级/降级 Node/Vite/Tauri。 |
| AVD 启动失败 | 预设：AVD → MuMu → 用户 VM/真机 → 仍失败则 A20 标 **PARTIAL** 并继续，如实记录。 |
| 关键路径预计 >160h | 预设：**不裁剪范围**，继续执行并在下一次汇报中报告；用户回来决策。 |
| 迁移编号冲突 | 预设：按仓库实际 Alembic 链顺延并记录（**T01 已确认 0014 可用**，无需顺延）。 |
| 验收人工环节（UAC 提权 A08–A10、切热点/断网 A01/A11、深链点击 A22、真实 WiFi/BSSID A05/A06、Win10 真机） | **全部留到用户在场时执行，排在最后**；无人值守期间标 **PARTIAL / UNVERIFIED**，不伪造。 |
| 决策 D36/D40/D41 | **用户全部同意**（D36 API37+arm64/x86_64；D40 构建期注入；D41 Win10 仅构建+Win11 冒烟）。 |
| 正式域名 | **暂未确定**：按 D40 用可配置占位；测试先跑 localhost（仅 debug/test profile 允许 http loopback）。 |

## 1. 执行顺序总览（关键路径与并行组）

```text
P0 并行: T01(server 勘察)  T02(scanner 脚手架)  T03(测试密钥)      [T04 依赖 T03]
P0.5 串行: T27(server 共享骨架，必须 T05 前)
P1 并行: T05→T06→T07(server 签发/导入码)   T11→T12(client 配置/报告/上传)   T13(client 最小采集)   T14(UI 最小)
         └────────────── T08(server 上传+分析器) ──────────────┘
P1 汇合: T15 = M1 最小端到端闭环（导入→采集→上传→工单展示）+ 冒烟
P2 并行: T16(Win 采集/平台)  T17(探测引擎+修复)  T18(UI 全量)  T09(server 其余 API/页面)
P2 汇合: T19(深链/剪贴板/单实例/打包) → T20(Win 冒烟 + tauri-driver E2E)
P3 并行: T21(Android 插件)  T22(Android 构建/AVD 运行)  T23(契约测试)  T24(测试矩阵补齐)
P4 并行: T25(A01–A32 验收)  T26(文档/report/review-log/清理/最终门禁)
```

**关键路径（估算）**：T02(6) → T11(12) → T13(12) → T16(40) → T19(16) → T20(14) → T25(30) → T26(20) = **150 人时** ≤ 160（4 周）。
**次关键路径**：T01(3) → T05(10) → T06(8) → T07(14) → T08(16) → T09(30) → T23(12) → T25(30) → T26(20) = 143 人时。
**累计人时 ≈ 452**（含 T27 4h）；按 4 路并行（impl-server / impl-core / impl-ui / impl-android）+ 主 agent 集成，关键路径 150h。
> **风险与纪律**：关键路径仅剩 10h 余量。每个里程碑结束（M1/M2/M3）复核实际人时；若关键路径估算突破 160h，**立即按提问规则报告用户并请决策**，不私自裁剪范围。

## 2. 里程碑

| 里程碑 | 内容 | 预计人时 | 关键路径 | 门禁 |
|---|---|---|---|---|
| M0 准备 | 勘察/脚手架/密钥/契约向量 + T27 服务端共享骨架 | 18 | 12h | 脚手架可 `cargo check`/`npm run build`；密钥不入库；T27 pytest 不回归 |
| M1 最小闭环 | 配置签发→导入验签→最小采集→上传→工单详情可见 | 100 | 59h | 端到端冒烟 + 契约测试 + 主 review + rev 放行 |
| M2 Windows 全量 | 采集/探测/修复/UI/深链/剪贴板/打包 | 142 | 40h | fmt/clippy/tsc/eslint + 单测 + 组件 + 冒烟 + rev-client |
| M3 Android | Kotlin 插件/权限/降级/深链/剪贴板/AVD 验收 | 56 | 56h | Gradle 构建 + AVD 运行证据 + 截图 |
| M4 服务端补齐 | API-01/02/03/08/09/10/11/12 + 网页 | 44 | 30h | pytest + 安全专项 + rev-server |
| M5 测试与验收 | 11 类矩阵 + A01–A32 + 文档 + 清理 | 92 | 50h | 全矩阵 + 最终门禁 + 报告 |

## 3. 任务卡

> 字段：ID / 所属 / 目标 / 依赖 / 并行组 / 预计人时 / 写范围 / 负责人 / 分支·worktree / 验收标准（含测试类型）/ 风险。
> **分支命名说明（git 限制）**：git 不允许 `feat/net-tool-scanner` 与 `feat/net-tool-scanner/<id>` 同时作为 ref 存在（文件/目录冲突），因此任务分支统一为 **`feat/net-tool-scanner-t<ID>`**、服务端为 **`feat/net-tool-service-t<ID>`**；集成分支名不变。
> 写范围之外的文件不得修改；**共享文件**（`Cargo.toml`、`tauri.conf.json`、`package.json`、`src-tauri/src/lib.rs`、各 `mod.rs`、`capabilities/`、Gradle、`ticket/__init__.py`、`ticket/models/__init__.py`、迁移入口、蓝图注册、`vite.config.ts`、`index.html`）由主 agent 或串行集成任务独占。

### M0 准备（12h）

| ID | 所属 | 目标 | 依赖 | 组 | 人时 | 写范围 | 负责人 | 分支/worktree | 验收 / 测试类型 | 风险 |
|---|---|---|---|---|---|---|---|---|---|---|
| T00 | 跨仓 | 环境自检 + 基线 tag/集成分支/worktree + kickoff 计划 | — | P0 | 2 | `evidence/step1/env-check.txt`、两仓 tag/分支 | 主 | — | env-check 全绿（已完成，见 evidence） | 低 |
| T01 | server | 勘察实现映射：迁移链/版本目录、模型/服务/蓝图注册、限流/审计/CSRF/可视化、pytest 基建、`diag_analyzer` 接口；产出 `evidence/step1/server-recon.md` | — | P0 | 3 | `evidence/step1/server-recon.md`（只读代码） | impl-server | `feat/net-tool-service-t01` | 勘察报告 + 迁移编号结论（D37） | 中：迁移链结构未知 |
| T02 | scanner | Tauri 2 脚手架：Cargo workspace、Vite/TS、目录（config/report/upload/probe/collect/fix/platform/workflow）、platform trait（含 macos Unsupported）、capabilities、rustfmt/clippy/tsconfig/eslint、构建脚本占位 | — | P0 | 6 | `src-tauri/Cargo.toml`、`src-tauri/src/lib.rs`、`src-tauri/tauri.conf.json`、`package.json`、`vite.config.ts`、`index.html`、`src/`、`scripts/` | 主 + impl-core | `feat/net-tool-scanner-t02` | `cargo check`、`npm ci && npm run build` 通过（单元/静态） | 中：Node26+Vite/Tauri 兼容性 |
| T03 | 跨仓 | 测试密钥：生成 Ed25519 测试密钥对 + HMAC 测试 key + 注入约定（env/本地文件，不入库）+ `scripts/gen-test-keys.ps1` | — | P0 | 1 | `scripts/gen-test-keys.ps1`、`.env.test.example`、`evidence/step1/keys-fingerprint.txt`（只存指纹） | 主 | 集成分支 | 指纹记录 + 私钥未入库（`git status` 干净） | 低 |
| T04 | 跨仓 | 契约测试向量：配置信封样例、canonical JSON 向量、HMAC 令牌样例（共享 JSON，Python/Rust 共用） | T03 | P0 | 2 | `contract/vectors/*.json`、`docs/step1/contract.md` | impl-server | `feat/net-tool-service-t04` | 双语言解析同一向量（单元） | 低 |

### M1 最小端到端闭环（100h）

| ID | 所属 | 目标 | 依赖 | 组 | 人时 | 写范围 | 负责人 | 分支/worktree | 验收 / 测试类型 | 风险 |
|---|---|---|---|---|---|---|---|---|---|---|
| T05 | server | 迁移 + 模型：`net_tool_import_codes`/`config_issues`/`uploads`/`releases`/`downloads`/`logs`/`settings` + `diagnostic_reports` 加列（编号按 T01 结论，D37） | T01,T03 | P1 | 10 | `ticket/migrations/`、`ticket/models/net_tool*.py`、`ticket/models/__init__.py` | impl-server | `feat/net-tool-service-t05` | 迁移 up/down 通过；`test_schema` 扩展（单元/集成） | 中：迁移链 |
| T06 | server | Ed25519 配置签名服务 + canonical JSON（D38）+ 签发审计 + 公钥指纹接口数据 | T05,T04 | P1 | 8 | `ticket/services/net_tool_signing.py`、`ticket/services/net_tool_config.py` | impl-server | `feat/net-tool-service-t06` | 跨语言向量验签通过（单元/契约） | 中：规范化一致性 |
| T07 | server | 导入码 + HMAC 令牌（D39）+ API-04/05/06（签发/离线配置/兑换；单次原子消费、限流、审计） | T06 | P1 | 14 | `ticket/services/net_tool_tokens.py`、`ticket/blueprints/net_tool.py`、`ticket/templates/tickets/_net_tool_card.html` | impl-server | `feat/net-tool-service-t07` | test_client 覆盖成功/过期/重用/越权/限流（集成/契约） | 中 |
| T08 | server | API-07 上传报告 + `net_tool_analyzer`（D42）+ 绑定工单 + 幂等 + 2MB（D37）+ 审计 | T05,T06 | P1 | 16 | `ticket/services/net_tool_report.py`、`ticket/services/net_tool_analyzer.py`、`ticket/blueprints/net_tool.py` | impl-server | `feat/net-tool-service-t08` | 上传→`DiagnosticReport(source=probe)`→工单详情可见；令牌伪造/过期/越权/超限/重复（集成） | 中 |
| T11 | scanner | `config` 模块：store（单一当前配置）、import（深链/剪贴板识别）、signature（Ed25519 按 kid）、default-server（D40）、clear | T02,T04 | P1 | 12 | `src-tauri/src/config/**` | impl-core | `feat/net-tool-scanner-t11` | 单元 + 组件（mock 平台）：验签失败/过期/kid 未知/篡改均拒绝且不改原配置 | 中 |
| T12 | scanner | `report`（schema/裁剪 2MB/摘要）+ `upload`（HMAC/重试/兜底导出/幂等）+ `version`/`log` | T02,T04 | P1 | 10 | `src-tauri/src/report/**`、`upload/**`、`version/**`、`log/**` | impl-core | `feat/net-tool-scanner-t12` | 单元 + 组件：裁剪后 ≤2MB、失败 3 次重试后导出、令牌头格式正确 | 低 |
| T13 | scanner | 最小采集：网卡（GetAdaptersAddresses）+ 系统信息 + 预检（网关/校内 DNS/站点/公网） | T02 | P1 | 12 | `src-tauri/src/collect/**`、`probe/precheck.rs`、`platform/windows/**.rs` | impl-core | `feat/net-tool-scanner-t13` | 单元 + 组件（mock API）；真机采到网卡/IP/网关（功能） | 中 |
| T14 | scanner | 最小 UI：导入确认框 + 采集进度 + 上传结果 + 错误文案 | T02 | P1 | 10 | `src/steps/**`、`src/ipc.ts`、`src/styles/**` | impl-ui | `feat/net-tool-scanner-t14` | Vitest 组件 + 手工烟测（组件/功能） | 低 |
| T15 | 跨仓 | **M1 集成与冒烟**：本地起 server（临时库/测试密钥）→ client 导入离线配置→最小采集→上传→工单详情显示 probe 报告；记录证据 | T07,T08,T11,T12,T13,T14 | P1 | 8 | `evidence/step1/m1/**`、集成脚本 `scripts/run-m1-smoke.ps1` | 主 | 集成分支 | 端到端冒烟通过 + 证据（日志/截图/短码）；主 review + rev 放行 | 中 |

### M2 Windows 全量（142h）

| ID | 所属 | 目标 | 依赖 | 组 | 人时 | 写范围 | 负责人 | 分支/worktree | 验收 / 测试类型 | 风险 |
|---|---|---|---|---|---|---|---|---|---|---|
| T16 | scanner | Windows 平台全量：WLAN API（扫描/BSSID/IE 解析带宽/标准）、驱动版本（SetupAPI/注册表）、定位（WinRT Geolocation）、系统信息、代理（WinINET/WinHTTP/PAC/env）、DNS 读取、时区/时间 | T13 | P2 | 40 | `src-tauri/src/platform/windows/**`、`collect/**` | impl-core | `feat/net-tool-scanner-t16` | 单元 + 真机采集（功能/验收 A05/A06） | 高：WiFi 权限/定位 |
| T17 | scanner | 探测引擎：自研 ICMP ping（IcmpSendEcho2）、Tracert（TTL 逐跳，30×5，双栈）、DNS 客户端、测速（LibreSpeed 协议）、统计（min/median/p90/jitter/loss）；修复：时钟/代理/DNS + 提权助手（`--privileged-helper`，白名单 op，回滚） | T13 | P2 | 32 | `src-tauri/src/probe/**`、`fix/**`、`platform/windows/privileged.rs` | impl-core | `feat/net-tool-scanner-t17` | 单元（mock socket）+ A17 对照系统 tracert（仅测试对照）+ A08/A09/A10（功能/验收） | 高：ICMP 权限/提权 |
| T18 | scanner | UI 全量：导入/连接检查/预检/采集进度/结果（WiFi/链路/测速可视化）/修复交互/上传（切换网络）/完成页/设置（清除配置、版本、日志开关）/独立模式导出 | T14 | P2 | 40 | `src/**`（steps/views/styles/ipc） | impl-ui | `feat/net-tool-scanner-t18` | Vitest + 手工流程（组件/功能）；文案与 service_logic §6 一致 | 中 |
| T19 | scanner | 集成：深链注册（HKCU 首次运行）、单实例转发、剪贴板导入（启动检测+确认）、未上传报告续传、打包脚本（win11 + win10 内置 WebView2 变体，D41）、产物 SHA-256 | T16,T17,T18 | P2 | 16 | `src-tauri/capabilities/**`、`src-tauri/tauri.conf.json`、`src-tauri/src/workflow/**`、`scripts/package-win.ps1` | 主 + impl-ui | `feat/net-tool-scanner-t19` | 打包产物启动 + 协议唤起 + 剪贴板导入（冒烟/A22/A23/A31）；Win10 变体仅 Win11 冒烟 | 中：协议注册/包体 |
| T20 | scanner | Windows 冒烟 + tauri-driver E2E：启动/版本接口/最小上传链路/导入确认/独立模式；驱动 msedgedriver 159 对齐 | T19 | P2 | 14 | `tests/e2e/**`、`evidence/step1/m2/**` | impl-ui | `feat/net-tool-scanner-t20` | 冒烟 + E2E 通过，截图/日志入证据（冒烟/功能） | 中：tauri-driver 稳定性 |

### M3 Android（56h）

| ID | 所属 | 目标 | 依赖 | 组 | 人时 | 写范围 | 负责人 | 分支/worktree | 验收 / 测试类型 | 风险 |
|---|---|---|---|---|---|---|---|---|---|---|
| T21 | scanner | Android Kotlin 插件：WifiManager 扫描/BSSID、LocationManager、TelephonyManager CellInfo、ConnectivityManager/LinkProperties/ProxyInfo、权限申请、设置跳转；Rust JNI 桥；Android 探测（ICMP datagram/UDP+IP_RECVERR） | T02,T17 | P3 | 36 | `android/app/src/main/java/**`、`src-tauri/src/platform/android/**` | impl-android | `feat/net-tool-scanner-t21` | Gradle 构建通过 + 单元（Kotlin 可选）；真机/AVD 权限流（组件/功能） | 高：插件/JNI |
| T22 | scanner | Android 构建与运行验收：`tauri android build`（x86_64 AVD + arm64 release，D36）、intent-filter 深链、剪贴板自动读取+确认（D32）、AVD 启动安装、采集降级、上传到本地 server；证据截图/logcat/APK SHA-256 | T21,T19 | P3 | 20 | `android/**`（Gradle 配置由主 agent 独占）、`evidence/step1/m3/**` | impl-android | `feat/net-tool-scanner-t22` | A20/A32 通过（AVD）；WiFi/BSSID/CellInfo 真实值标"不可验证" | 高：AVD 资源/Rust 交叉编译 |

### M4 服务端补齐（44h）

| ID | 所属 | 目标 | 依赖 | 组 | 人时 | 写范围 | 负责人 | 分支/worktree | 验收 / 测试类型 | 风险 |
|---|---|---|---|---|---|---|---|---|---|---|
| T09 | server | API-01 下载页 + API-02 下载（releases 登记/流式/限流）+ API-03 工单卡片 + API-08 版本 + API-09 日志 + API-11 管理配置（SSID/CIDR/DNS 预设/目标/参数/版本/默认地址）+ API-12 只读列表（D43）+ 模板/样式（M3 设计语言） | T07 | P2 | 30 | `ticket/blueprints/net_tool.py`、`ticket/services/net_tool_admin.py`、`ticket/templates/net_tool/**`、`ticket/templates/tickets/_net_tool_card.html`、`ticket/static/**` | impl-server | `feat/net-tool-service-t09` | test_client + 浏览器 e2e（公开下载/管理/越权）（集成/回归/验收 A21） | 中 |
| T10 | server | API-10 网页兜底上传（登录+CSRF+可见性校验+2MB+幂等）+ 工单详情 probe 报告展示/原始 JSON + 管理页入口 | T08 | P2 | 14 | `ticket/blueprints/net_tool.py`、`ticket/templates/tickets/_detail_diag_*.html`、`ticket/templates/net_tool/upload.html` | impl-server | `feat/net-tool-service-t10` | A12/A28 通过；越权被拒（集成/验收） | 中 |

### M5 测试与验收（92h）

| ID | 所属 | 目标 | 依赖 | 组 | 人时 | 写范围 | 负责人 | 分支/worktree | 验收 / 测试类型 | 风险 |
|---|---|---|---|---|---|---|---|---|---|---|
| T23 | 跨仓 | 契约测试：配置签发↔验签（D38 向量）、导入码兑换、离线配置、令牌上传（D39）、网页兜底、2MB/64KB 分流、错误码 | T08,T11,T12 | P3 | 12 | `tests/test_net_tool_contract.py`、`src-tauri/tests/contract_*.rs` | impl-server + impl-core | 各自任务分支 | 双端同一向量通过（集成/契约） | 中 |
| T24 | 跨仓 | 11 类测试补齐：cargo nextest/llvm-cov、Vitest、pytest、cargo-fuzz/proptest（配置/报告/签名/导入码/URL）、Hypothesis、混沌（toxiproxy/故障开关：网络/DNS/代理/测速/上传/令牌过期/配置损坏/进程被杀/磁盘写失败）、静态（clippy -D warnings/cargo-audit/tsc/eslint/ruff/mypy/bandit/npm audit） | M1–M4 | P3 | 30 | `tests/**`、`src-tauri/fuzz/**`、`scripts/verify-all.ps1` | 全实现 agent + 主 | 各任务分支/集成分支 | 11 类矩阵逐项有命令+日志+状态（见 test-plan.md） | 中 |
| T25 | 跨仓 | 验收 A01–A18、A20–A32（Windows 实机 + Android AVD）：逐条录像/截图/日志；A19 标 deferred | T20,T22,T24 | P4 | 30 | `evidence/step1/acceptance/**`、`docs/step1/report.md` | 主 + 全 agent | 集成分支 | 每条 Axx 有证据与结论；未通过项如实记录 | 高：实机条件 |
| T26 | 跨仓 | 文档与收尾：test-plan 定稿、report.md、review-log.md；worktree 清理、分支清单、git status 干净、两仓 commit 列表、复跑命令 | T25 | P4 | 20 | `docs/step1/**`、`evidence/step1/**` | 主 | 集成分支 | 交付物齐全；两仓 status 干净；复跑命令可执行 | 中 |

## 4. 写范围冲突矩阵（同组并行不得重叠）

| 范围 | 独占任务 | 说明 |
|---|---|---|
| `ticket/migrations/`、`ticket/models/net_tool*.py`、`ticket/models/__init__.py` | T05 | 迁移/模型入口由 T05 独占，后续任务只加服务/蓝图 |
| `ticket/blueprints/net_tool_*.py` | T27 注册骨架 → T07/T08/T09 各写自己的模块文件（`net_tool_config.py`/`net_tool_upload.py`/`net_tool_public.py`） | **已按 T01 建议拆文件解除串行**；三个模块文件互不重叠；蓝图注册集中在 T27 |
| `ticket/__init__.py` | 主（集成时注册蓝图） | 共享文件 |
| `ticket/templates/net_tool/**` | T09 建 → T10 追加 | 模板目录串行 |
| `src-tauri/Cargo.toml`、`lib.rs`、`tauri.conf.json`、`capabilities/`、`package.json`、`vite.config.ts`、`index.html`、各 `mod.rs` | 主 / T02 | 共享文件，任务不得直接改 |
| `src-tauri/src/config/**`、`report/**`、`upload/**`、`version/**`、`log/**` | T11/T12 | impl-core |
| `src-tauri/src/collect/**`、`probe/**`、`fix/**`、`platform/windows/**` | T13/T16/T17 | impl-core |
| `src-tauri/src/platform/android/**`、`android/app/src/main/java/**` | T21 | impl-android |
| `src/**`（steps/views/styles/ipc） | T14/T18 | impl-ui |
| `tests/e2e/**`、`tests/**`（server） | T20/T23/T24（按文件名分配） | 避免同名文件并发 |
| `android/**` Gradle 配置 | 主 | 共享文件 |

## 5. 门禁（每分段）

| 时点 | 门禁 |
|---|---|
| 每任务交付 | `git status --porcelain` 空 + commit hash + 改动文件清单 + 任务验收命令输出 |
| 每合入集成分支 | `--no-ff` 合并 → 主 review（正确性/契约/安全/测试/可维护性）→ 重跑该段门禁 → 记录 review-log |
| M1/M2/M3/M4 结束 | fmt/lint/static + 单测 + 组件 + 冒烟 + 集成 + 回归（对应范围）+ rev-arch/rev-server/rev-client 放行 |
| M5 结束 | 11 类矩阵全绿 + A01–A32（A19 deferred）+ 安全/隐私/可用性 + 交付物齐全 + worktree 清理 |

## 6. 状态跟踪表（唯一事实来源，随执行更新）

| ID | 状态 | 负责人 | 实际人时 | commit | 证据路径 | 评审结论 |
|---|---|---|---|---|---|---|
| T00 | ✅ 已完成 | 主 | 2 | b9db9cf（含 env-check/kickoff） | evidence/step1/env-check.txt | — |
| T01 | ✅ 已完成 | impl-server | 3 | （证据文件由主 agent 随文档提交） | evidence/step1/server-recon.md（538 行） | 结论已并入 §10 |
| T02 | ✅ 已完成 | impl-core | 6 | 41ada7f（merge 3513dc2） | fmt/check/clippy/nextest(5)/npm build/test/tsc 全绿 | 主 review 通过 |
| T03 | ✅ 已完成 | 主 | 1 | f015c9b | evidence/step1/keys-fingerprint.txt（仅公钥/指纹；私钥在仓库外 .test-secrets） | — |
| T04 | ✅ 已完成 | 主 | 2 | f015c9b | contract/vectors/*（canonical-json/config-envelope/token-format）+ docs/step1/contract.md | 主 review 通过 |
| T27 | ⏳ 待开始 | 主（本轮由 impl-server 执行） | — | — | — | — |
| T27 | ✅ 已完成 | 主/impl-server | — | a0749a1（merge 270b152，历史已清密钥） | 蓝图/卡片/导航/CSRFError/测试密钥注入（env→外部文件→随机） | 主 review 通过 |
| T05 | ✅ 已完成 | impl-server | 10 | 9b99504（merge 270b152） | 0014 迁移 + 7 模型；test_schema 4 passed；git log -S 无硬编码密钥 | 主 review 通过 |
| T06 | ✅ 已完成 | impl-server | 8 | fc564ca（merge 270b152） | 签名/canonical JSON/契约向量 10 用例逐字节匹配 | 主 review 通过 |
| T07 | ✅ 已完成 | impl-server | 14 | ffdec15 | 导入码/HMAC 令牌/API-04/05/06；限流/原子消费/503 | 主 review 通过 |
| T08 | ✅ 已完成 | impl-server | 16 | 2e3f4d8 | 上传/analyzer/绑定/幂等/2MB 413/D42 按 source 分派；58 net-tool tests | 主 review 通过（1 项偏差接受） |
| T09 | ✅ 已完成 | impl-server | 30 | 4707a7f（merge 0b04ca9） | 下载页/下载/版本/日志/管理配置/报告列表 | 主 review 通过 |
| T10 | ✅ 已完成 | impl-server | 14 | 8f0a998 | 网页兜底上传/probe 展示/原始 JSON | 主 review 通过 |
| T10 | ✅ 已完成（待复核合并） | impl-server | 14 | 8f0a998 | 网页兜底上传/probe 展示/原始 JSON | 待合并门禁 + rev-server 修复 |
| T19-FE | ✅ 已完成 | impl-ui-3 | 10 | 5f6b86b（merge de9ac85） | 75 Vitest 全绿；8 项前端修复 | 主 review 通过 |
| T19（Rust 部分） | 🟡 待 T16/T17 后 | 主 + impl-ui | — | — | 深链注册/单实例转发/日志开关 IPC/opener/版本 null | — |
| T14 | ✅ 已完成 | impl-ui | 10 | 43f5b40（merge 3ec69da） | build/test 16 passed/tsc/eslint/prettier 全绿 | 主 review 通过 |
| T11 | ✅ 已完成（待合并） | impl-core | 12 | 6adb6ad | config store/import/验签/深链白名单；跨语言实测通过 | 主 review 通过 |
| T12 | ✅ 已完成（待合并） | impl-core | 10 | cca9022 | report/upload/version/log；2MB 裁剪/失败兜底导出 | 待合并门禁 |
| T13 | ✅ 已完成（待合并） | impl-core | 12 | ba1d6e2 | 网卡/系统信息/自研 DNS/HTTPS/TCP 预检 | 待合并门禁 |
| **T15** | ✅ 已完成 | 主 | 8 | 2ac4ab4 + 72cb790/161b2e8 | evidence/step1/m1/（m1-smoke.log/verify.json/m1-e2e.log）；DIAG-S6RX8U 绑定工单 | 主 review 通过（发现 D44） |
| T18 | ✅ 已完成 | impl-ui-2 | 40 | 5c044ac（merge ef0ec23） | 48 Vitest passed/build/tsc/eslint/prettier 全绿；WiFi/链路/测速/修复/9 stage/知情同意 | 主 review 通过 |
| T10 | ✅ 已完成（待复核合并） | impl-server | 14 | 8f0a998 | 网页兜底上传/probe 展示/原始 JSON | 待合并门禁 + rev-server 修复 |
| T16 | ✅ 已完成 | impl-core | 40 | b237a6a（merge 208f512） | 116 Rust tests；真机 7 网卡/43 BSS/定位/precheck=ok | 主 review 通过 |
| T17 | ✅ 已完成 | impl-core-2 | 32 | 1524667（merge 2b44774） | 186 Rust tests；真机 14 跳 tracert + collect_full 50.6s | 主 review 通过 |
| T19-Rust | ✅ 已完成 | impl-core-2 | 8 | 49e047e（merge 95cb2f4） | HKCU 协议注册/单实例转发/import_failed/198 tests | 主 review 通过 |
| T15/M2-E2E | ✅ 已完成 | 主 + 全 agent | 8 | f162a09 | DIAG-B9U4CV；verdict=warn；probe 入库 | 主 review 通过 |
| T21 | ✅ 已完成 | impl-android | 36 | c981cad（merge 5ee0524） | 移动插件/Kotlin 采集/libc 探测/深链/剪贴板 | 主 review 通过 |
| T22 | ✅ 已完成 | impl-android | 20 | 89165d4 | x86_64+arm64 APK；AVD 10 截图；上传 E2E **DIAG-4QA4KX** | 主 review 通过 |
| T23 | ✅ 已完成 | impl-server-2 | 12 | ddae624（merge fcb8652） | 契约向量 11 例 + 签发→验签→上传闭环 | 主 review 通过 |
| T24（服务端侧） | ✅ 已完成 | impl-server-2 | 30 | c3ad040 | Hypothesis 25 + 混沌 5 + 覆盖率 92% + bandit/pip-audit | 主 review 通过 |
| T20/T21/T22/T24（客户端侧）/T25/T26 | ⏳ 见任务卡 | 见任务卡 | — | — | — | — | — |

> 阶段 1 文档已提交：`b9db9cf`（v1.2 + delta + D35–D43）；评审修正 `b8d343e`/`3626254`/`67d69a6`。
> 阶段 1 门禁：rev-arch 有条件放行 → 10 项必须修 + 二轮 3 项残留全部处理 → **放行**（review-log §3）。
> T03/T04 已提前完成（f015c9b），T06/T11/T23 可直接使用 `contract/vectors/` 与 `docs/step1/contract.md`。

## 7. 风险与超期处理

| 风险 | 触发 | 处理 |
|---|---|---|
| 关键路径 >160h | 任一里程碑复核超估算 20% | **立即报告用户**（提问规则），请决策缩减范围/延期，不私自裁剪 |
| Node 26 ↔ Vite/Tauri 不兼容 | T02 | 停下按提问规则问用户，不擅自升级/降级 |
| Android AVD 不可用 | T22 | MuMu → 用户 VM/真机 → 仍不可用则 A20 标 partial 并报告 |
| Win10 变体无法实机验证 | T19/T20 | 按 D41 如实标注未验证 + 后续计划 |
| 提权/UAC 测试影响本机 | T17 | 仅测试用最小改动 + 立即回滚；记录原值 |
| 签名/规范化跨语言不一致 | T06/T11/T23 | 固定向量先行（T04），不一致即阻断合并 |
| 真实 WiFi/定位环境缺失 | T16/T22 | 降级路径 + 如实标注；不伪造 |
| 密钥泄露 | 全程 | 私钥仅本地 env/受保护文件；证据只存指纹；发现泄露立即停并报告 |

## 9. Deferred to Step 2 (macOS)

> **本小节任务 Step 1 不执行、不计入 Step 1 工期与通过率；不得标记完成。** 依赖：用户 macOS 虚拟机就绪（预计 1 周内，不阻塞 Step 1）。

| ID | 目标 | 依赖 | 估算 | 写范围 | 验收条件 |
|---|---|---|---|---|---|
| MS0 | macOS VM 就绪（用户提供，Xcode CLI/Rust/Node 安装） | 用户 | — | — | VM 可 SSH/共享目录，`xcodebuild -version` 可用 |
| MS1 | macOS 平台采集：getifaddrs/SystemConfiguration/IOKit（网卡/驱动/DNS/代理）、CoreWLAN（扫描/BSSID/当前 AP）、CoreLocation（定位）、系统信息 | MS0 | 60h | `src-tauri/src/platform/macos/**` | 采集矩阵 §3.2 的 macOS 列全部可用；降级路径（定位/WiFi 拒绝）可复现 |
| MS2 | macOS 探测：ICMP datagram + `IP_TTL`/`IPV6_UNICAST_HOPS`（非特权）；无权限时授权拉起自研助手；ping/tracert/DNS/测速 | MS1 | 12h | `src-tauri/src/platform/macos/**`、`probe/**` | 自研 tracert 与系统 tracert 对照一致（仅测试对照，不调用命令） |
| MS3 | macOS 修复：时钟/代理/DNS 提权修复（Authorization Services + 自研助手 + 回滚） | MS2 | 10h | `src-tauri/src/fix/**`、`platform/macos/privileged.rs` | A08/A09/A10 在 macOS 通过；取消授权可回滚 |
| MS4 | macOS 分发：entitlements（WiFi info/location/network client）、Info.plist URL Types、ad-hoc 签名、universal（x86_64+arm64）构建 | MS1 | 12h | `src-tauri/entitlements.plist`、`tauri.conf.json`（macOS 段）、`scripts/package-macos.sh` | universal 包在 Intel/Apple Silicon VM 启动；协议注册 + 剪贴板导入 |
| MS5 | macOS 验收：A19（启动/UI/网络探测/协议/剪贴板/系统信息；VM 无无线→WiFi 标不可用）+ 平台能力矩阵逐项 | MS4 | 16h | `evidence/step2/**` | A19 全部子项有证据；WiFi/BSSID 真机补验计划写明 |
| MS6 | macOS 产物登记与下载页变体 + 文档（放行说明：右键打开/xattr） | MS4 | 6h | `net_tool_releases` 登记、`/net-tool` 页面 | 下载页出现 macOS 变体且 SHA-256 正确；用户放行说明发布 |

**Step 2 验收条件（整体）**：MS1–MS6 完成 + A19 通过 + 代码审查（含"不调用系统命令"复核）+ macOS 构建产物 SHA-256 + 在 macOS VM 的完整主流程（导入→采集→上传→工单详情可见）证据。**Step 1 报告中 macOS 一律表述为"未完成 / deferred"，不得出现在完成清单中。**

## 9.1 M3 预验证（Android PoC，2026-12-13 提前完成）

| 项 | 结果 |
|---|---|
| 构建链路 | `tauri android init` + `tauri android build --debug --target x86_64` **成功**；NDK 29.0.13846066、Gradle 9.9.2（wrapper 下载）、SDK 37、JBR 25 |
| 产物 | `app-universal-debug.apk`（139,982,377 B，SHA-256 `5498A6EE...ED02`）；debug 仅链路验证，不作为交付 |
| 运行时 | AVD `Medium_Phone_API_37.0`（Android 17 / x86_64）安装成功、`MainActivity` 可见、中文首屏截图 `evidence/step1/android/avd-launch.png`、logcat 无 panic |
| 阻塞与修复 | ①Gradle 调 `npm.bat` 不存在 → PATH 前置 shim（`F:\sdu-ticket-system\.test-tools\shim\npm.bat`，环境 workaround 不改版本）；②APK 校验缺 runtime symbols → `lib.rs` run() 补 `#[cfg_attr(mobile, tauri::mobile_entry_point)]`（**M3 主线必须同步**，已通知 impl-core） |
| 证据 | `evidence/step1/android-poc.md`、`evidence/step1/android/{apk-sha256.txt,avd-launch.png}` |
| 结论 | **M3 技术风险大幅下降**；T21/T22 直接沿用该链路，T22 再补 arm64 release + 完整 A20 验收 |

## 9.2 M1 端到端冒烟结果（2026-12-13 03:01）

| 步骤 | 结果 |
|---|---|
| 服务端准备 | 临时库迁移 0013→0014；建工单 ZX-TEST-0001；签发离线配置（kid=test-2026-12） |
| 本地服务端 | 127.0.0.1:5099，/readyz=200 |
| 客户端 E2E | 验签通过 → 保存配置 → 真实采集（7 适配器，Windows 10 Home 10.0.26300）→ 报告 3639 B（hash af4ea22d…）→ 上传成功 **DIAG-S6RX8U** |
| 服务端校验 | probe_report_count=1；DiagnosticReport(source=probe) 绑定工单 1；net_tool_uploads.status=ok；platform=windows；tool_version=0.1.0；schema_version=1 |
| 证据 | evidence/step1/m1/{m1-smoke.log,m1-e2e.log,verify.json,config-envelope.json,state.json} |

> **发现 G16/D44**：预检缺「全部正常」态（见 architecture-delta v1.1 与 T16 验收要求）；M1 报告为最小分区（wifi/perf/traceroute/speed 为空）导致 analyzer 判 bad，M2 全量报告后复核。

## 10. T01 勘察结论与队列修订（2026-12-13）

> T01 报告：`evidence/step1/server-recon.md`（538 行，含 `文件:行号` 证据）。以下为对本队列的**有效修订**，与任务卡冲突时以本节为准。

### 10.1 已确认事实（D37 落定）

| 项 | 结论 |
|---|---|
| 迁移链 | `ticket/migrations/versions/` 共 13 个（0001–0013），线性；head=`0013`（主仓库同）；**`0014_net_tool` 可用，固定 0014**，`down_revision="0013"` |
| 迁移执行 | `create_app()` → `ticket.schema.upgrade()`（线程锁）→ `flask_migrate.upgrade()` → WAL；`/readyz` 比对 head |
| 测试建库 | 普通用例 `db.drop_all(); db.create_all()`（不跑迁移）；仅 `test_schema.py` 空库跑真实迁移 + `compare_metadata` → **模型与迁移必须同步改，FK/索引名显式一致（参考 0012/0013 batch 写法）** |
| CSRF | 全局 `csrf.init_app(app)` 零豁免；**API-06/07/09 必须逐视图 `csrf.exempt`**（否则 400 HTML，且测试 client 默认关 CSRF 覆盖不到） |
| 路由 | main 蓝图已有绝对路径先例；**建议蓝图按模块拆文件**，解除 T07→T10 单文件串行 |
| 分析器 | 现有 `ticket_diag_views()` 对所有 source 无条件用 web 分析器，值班员模板强依赖 `sections.network/perf/targets/client/...` → `net_tool_analyzer` 必须产出**同键 sections** 并复用 `build_staff_insights`，展示端按 `source` 分派（D42） |
| 2MB/64KB | 现有 64KB 在 diag 蓝图（`_read_body` + `DIAG_POST_MAX_BYTES=1MB` before_request）；**API-07/10 必须放独立 net_tool 蓝图**，另写流式 2MB 读取 + JSON 413 |
| 测试硬门禁（Windows） | venv 无 `fcntl` → 必须 `PYTHONPATH=F:/SDU-Ticket-System/step0/compat`（worktree 下 test_chain 找不到该目录，需外部导出）；新代码须过 `test_schema/test_code_limits(400/300)/test_icons(subset_icons.py)/test_frontend_assets(md-*)/test_query_budget(详情页≤42 条)` |

### 10.2 新增/调整任务

| ID | 变化 | 内容 |
|---|---|---|
| **T27（新增）** | 主 agent，P0.5，4h，依赖 T01 | **服务端共享骨架提交**：蓝图注册（`ticket/__init__.py`）、`detail.html` 卡片 include、`navigation.py`、`_stylesheets.html`+静态入口、`ticket/web.py` 的 PROFILE_EXEMPT 与 CSRFError 处理、`tests/_isolated_env.py` 测试密钥注入钩子、`.env.example` NET_TOOL_* 占位。**必须 T05 之前完成**，是当前最大接线风险 |
| T05 | 写范围 + 验收 | 补 `ticket/config.py`（NET_TOOL_*）、`tests/_isolated_env.py`、`.env.example`；验收加 `pytest tests/test_schema.py` |
| T06 | 依赖 | 改为 **T03,T04,T05**；签名密钥缺失返回 `503 signing_unavailable` |
| T07 | 写范围 | 补 `ticket/__init__.py`（注册）、`ticket/templates/tickets/detail.html`（卡片 include）、`tickets/detail.py`（必要时）；蓝图拆为 `net_tool_config.py`/`net_tool_upload.py`/`net_tool_public.py` 以便 T07/T08/T09 并行 |
| T08 | 依赖 + 写范围 | 依赖 **T05,T06,T07**；补 `ticket/services/diag_report.py`（`ticket_diag_views` 按 source 分流）；2MB 流式读取；`(token_jti, report_hash)` 唯一约束幂等 |
| T09 | 写范围 | 补 `navigation.py`、`_stylesheets.html`、`net-tool.css`/`net-tool*.js`、material-icons subset 产物；API-12 用 `staff_required`+校区过滤（非 `admin_required`） |
| T10 | 写范围 | 补 `diag_report.py`/`detail.py`/`detail.html`/`_detail_diag_*.html` 的 probe 分支；不得破坏详情页查询预算（≤42 条） |
| T23 | 依赖 | 补 **T07、T10**；T04 向量文件落 `contract/`，服务端测试读取路径固化 |

> T27 与 T02 同属"共享骨架"，均由主 agent 主导、串行执行；完成并合入集成分支后才允许 M1 任务大规模并行。

## 13. 最终状态与提交清单（2026-12-13 定稿）

### 13.1 任务完成情况

| 里程碑 | 任务 | 状态 | 实际人时（估） |
|---|---|---|---|
| M0 | T00/T01/T02/T03/T04/T27 | ✅ | 16 |
| M1 | T05–T08（服务端）、T11–T15（客户端） | ✅ | 100 |
| M2 | T16/T17/T18/T19-Rust | ✅ | 128 |
| M3 | T21/T22 | ✅ | 56 |
| M4 | T09/T10 | ✅ | 44 |
| M5 | T23/T24（服务端侧 + 客户端侧单元/组件）、T25（自动部分）、T26（文档） | ✅（人工项 PARTIAL） | 78 |
| **合计** | — | — | **≈422 人时**（关键路径 ≤160h，4 路并行） |

### 13.2 scanner 仓库（分支 `feat/net-tool-scanner`，未 push）关键 commit

| commit | 说明 |
|---|---|
| 6dccef8 | Step 0 基线（tag step1-base） |
| b9db9cf | architecture/service_logic v1.2 + D35–D43 + architecture-delta |
| 87465f2 / 74821db | tasks.md / test-plan.md |
| b8d343e / 3626254 / 67d69a6 | rev-arch 10 项必须修 + 二轮残留 |
| 4f782d7 / 799abde | review-log / report 骨架 |
| f015c9b | T03/T04 测试密钥 + 契约向量 + contract.md |
| 3513dc2 / 3ec69da / e5fc598 | T02 脚手架 / T14 最小 UI / IPC 契约 |
| 83e3b5e / 208f512 / 2b44774 | M2 IPC 契约 / T16 全量采集 / T17 探测+修复 |
| f162a09 / 5ee0524 | 报告契约修复（cancelled）/ M3 Android |
| 8121bad…a95f656 | 验收取证（A12/A21/A28/A17）、Windows 冒烟、acceptance-matrix、report 定稿 |

### 13.3 server 仓库（分支 `feat/net-tool-service`，基于 origin/main c201ee7，未 push）关键 commit

| commit | 说明 |
|---|---|
| a0749a1 / 9b99504 | T27 共享骨架 / T05 0014 迁移+模型 |
| fc564ca / ffdec15 / 2e3f4d8 | T06 签名 / T07 导入码令牌 / T08 上传+analyzer |
| 4707a7f / 8f0a998 | T09 公开侧+管理 / T10 网页兜底+展示 |
| e6196d0 / 4598b25 | D44 analyzer / rev-server 10 项修复 |
| 1abf20d / c3ad040 / ddae624 / af5840f | 运维文档 / 属性+混沌测试 / T23 契约测试 / 速度字段对齐 |
| b98409e | 测速不可达误判修复（A12 发现） |

### 13.4 清理

- 任务 worktree 已全部合并并移除；任务分支删除。**2026-12-14 已将 scanner `feat/net-tool-scanner` 合并到 sdu-net-scanner `main`（合并提交 1b86b76），server `feat/net-tool-service` 合并到 sdu-ticket-system `main`（合并提交 7e3cb40）**；两仓均未 push。
- 两仓库 `git status --porcelain` 为空；scanner 无 remote；server 未 push。

### 13.5 Deferred 提醒

- **macOS 全部任务（MS0–MS6）未执行**，不计入 Step 1 完成度；详见 §9 与 report.md §7。
## 14. 第二轮补齐（2026-12-13 04:50 起，目标：关闭可自主完成的缺口）

| ID | 目标 | 依赖 | 人时 | 写范围 | 负责人 | 验收 |
|---|---|---|---|---|---|---|
| T27 | A18 未上传报告续传提示（B10）+ A11 上传失败兜底自动化 + T19 前端遗留（剪贴板插件化/opener/import_failed 文案） | 集成分支 | 14 | `src/**`、`src-tauri/src/{ipc,lib,workflow,report,upload,config,log}`、package.json、Cargo.toml、capabilities、tauri.conf | impl-ui-4（worktree `.wt/scanner/a18`） | Rust/Vitest 新测试 + 门禁全绿；A18/A11 可自动化证据；T19 遗留关闭 |
| T27 | ✅ 已完成 | 集成分支 | 14 | （同上） | impl-ui-4 | commit 59d9e52 → merge 69d71b1；108 Vitest / 216 Rust tests；A11/A18 真实验证；T19 前端收口 |
| T28 | ✅ 已完成 | 集成分支 | 10 | （同上） | impl-e2e | commit ed25251/bf11376 → merge 8f5b27f；A22 PASS、A27/A23 缺陷发现并派修、A31 PARTIAL；64 断言/11 截图 |

> 两任务 worktree 已创建；完成后主 agent review + 合并 + 重跑门禁 + 更新 acceptance-matrix/report。
## 15. 第三轮补齐（2026-12-13 05:15 起）

| ID | 目标 | 人时 | 写范围 | 负责人 | 验收 |
|---|---|---|---|---|---|
| T29 | ✅ 已完成（ddfa0f2 → merge 38ae2ac） | 8 | （同上） | impl-test2 | **proptest 1472 例**（13 tests 4.9s）+ workspace **232 passed**；component-evidence.txt 17/17 PASS；**A31 debug 仿真 PASS**（截图+日志） |
## 16. 第四轮（人工验收反馈）

| ID | 目标 | 状态 | 负责人 | 证据 |
|---|---|---|---|---|
| T30 | 修复 A03 报告缺 access / A05 link_speed 溢出 / A06 系统信息空+OS 误标+物理核 0 + 独立模式「打开结果所在文件夹」 | ✅ 完成 | impl-ui-5（worktree `.wt/scanner/t30`，merge 53861e3） | 门禁 242 tests / 126 Vitest；真实采集复跑数据；E2E 63 断言 0 失败 |
| T32 | 修复 A06 复测缺陷：关闭定位误判 AP 离线（ap_offline 需 scan_status=ok；denied 继续采集；AP 离线补 wifi 预检步骤） | ✅ 完成 | impl-ui-5（7bd1286 → merge 85fdb91） | 244 tests；新增 denied 回归测试 |
| T33 | 修复周边 AP 列表过少：主动 WlanScan + 等待/重试 + 去重合并 + current 补齐 | ✅ 完成 | impl-ui-5（432fada → merge 66627ea） | 真机 scan_len 1→35；250 tests / 127 Vitest |
| T34 | 结果页 WiFi 信道分布图（横轴信道/纵轴 RSSI，2.4G/5G/6G 分段，当前 AP 高亮，无新依赖） | ✅ 完成 | impl-ui-5（7377b8b → merge 0d86bac） | 143 Vitest；E2E 截图含图 |
## 17. 第五轮（用户决定与 T35 修改）

| ID | 内容 | 状态 |
|---|---|---|
| 决定 | A04 记 PARTIAL（用户 2026-12-14 确认接受：A 态需真实校园网出口故障，环境不可构造；ok/B/C 已实机观察） | ✅ 已记录 matrix/report |
| 决定 | macOS 归入 Step 2「待添加支持」，README.md 平台支持表已标注；Step 1 不处理、不标记完成 | ✅ README 已更新 |
| 决定 | T34 修改完成后**全部 push**（scanner 已添加 origin：git@github.com:Larry76-code/sdu-net-scanner.git；server origin 现有） | ⏳ 待 T35 完成后执行 |
| T35 | 信道图改为「每个 AP 一条钟形曲线」（中心=信道、峰高=RSSI、宽度≈带宽，带 2.4G/5G/6G 切换与稀疏信道刻度），参考 ref.jpg | 🔄 impl-ui-5 进行中 |