# Step 1 评审记录（review-log.md）

| 项目 | 内容 |
|---|---|
| 阶段 | Step 1（服务端 + Windows + Android；macOS deferred to Step 2，D35） |
| 版本 | v1.0（2026-12-13 起，随分段评审持续追加） |
| 评审机制 | **主 review 不可外包**：每笔合入由主 agent 逐项 review（正确性/契约/安全/测试/可维护性）；评审子 agent（rev-arch / rev-server / rev-client）**只读**，结论作为输入不替代主 review |
| 记录规则 | 每条问题：级别（严重/一般/建议）、位置、证据、处理（已修/接受/延后+理由）、复核人 |

## 1. 阶段 1 架构与契约评审（rev-arch）

| 项 | 内容 |
|---|---|
| 评审对象 | `docs/architecture.md` v1.2、`docs/service_logic.md` v1.2、`docs/step1/architecture-delta.md`、`docs/step1/tasks.md`、`docs/step1/test-plan.md` |
| 快照 | scanner worktree HEAD `74821db`（评审期间）；server worktree `c201ee7 [feat/net-tool-service]` |
| 评审方式 | 只读：read/grep + `git show step1-base:...` 对照 + 只读 PowerShell 实测（迁移链/64KB 上限/CSRF/SDK 等） |
| 评审结论 | **有条件放行**（10 项必须修 + 若干一般/建议） |
| 处理 | 主 agent 于 `b8d343e` 全部处理"必须修"；二轮复核见 §3 |

### 1.1 必须修项与处理结果

| # | 问题 | 级别 | 处理 | 位置证据 |
|---|---|---|---|---|
| 1 | A21/BR-26/§8.1/§3.7 仍要求 macOS 包，与 D35 冲突 | 严重 | ✅ 已修：A21 改 Win11/Win10/Android；BR-26、§8.1 图、§3.2/§3.7/§6/§7 加 deferred 声明；§9.2 macos 返回 404 | service_logic A21/BR-26；architecture §8.1/§9.2 |
| 2 | §2 D01/D02/D08/D13/D20 未随 D35/D36/D37 更新；§11.2 未落 D38 | 一般 | ✅ 已修：D01 标 Step 0 口径、D02 标被取代、D08 标 D35/D36、D13 标 D37、D20 标 D35/D41；§11.2 落 D38 精确规则 | architecture §2/§11.2 |
| 3 | §9.5 令牌 `tid` 来源、`report_hash`、错误码矩阵缺口 | 一般 | ✅ 已修：tid 只来自 payload；`report_hash=sha256(canonical JSON)`；错误码统一（413 vs 400、重复 200、403 触发） | architecture §9.5 |
| 4 | API-11/12 契约不足、API-12 仍"可选" | 一般 | ✅ 已修：API-12 去可选 + 路径/筛选/权限/越权 404；API-11 GET/POST 契约 | architecture §9.1/§9.8 |
| 5 | §13.2 Win10/Android 行与 D41/D36 冲突；Gradle/JDK 基线矛盾 | 一般 | ✅ 已修：Win10 标未验证；Android AVD API37；§12.1 改 JBR25 + wrapper | architecture §12.1/§13.1/§13.2 |
| 6 | test-plan 缺逐条 macOS deferred；A17 系统 tracert 口径 | 一般 | ✅ 已修：新增 D-M01~M11 deferred 表 + "产品运行时不调用系统命令"口径 | test-plan §4.1 |
| 7 | 4 处"本阶段不改代码/只做契约设计"过期表述 | 一般 | ✅ 已修：全部改为 Step 0 口径 | architecture §0/D01/§9/§13.4 |
| 8 | `net_tool_uploads` 无类型/索引/唯一约束；API-12 校区数据源未定义 | 一般 | ✅ 已修：补类型/索引/唯一 `(token_jti, report_hash)`/限次口径；API-12 走 `tickets.campus_id` join | architecture §10.2/§9.8 |
| 9 | 深链 `srv` 任意域名可被诱导泄露导入码；威胁模型缺此威胁 | 一般 | ✅ 已修：域名白名单 + 强制 https + 发送前确认；§11.1 新增 2 行威胁 | architecture §8.4/§11.1 |
| 10 | API-06/07/09 CSRF 全局拦截未说明 | 一般 | ✅ 已修：契约明确逐视图 `csrf.exempt`；T01 也确认该坑 | architecture §9.4/§9.5 |

### 1.2 建议级问题（接受/延后）

| 问题 | 处理 |
|---|---|
| D38 补整数范围/转义边界/向量清单 | 接受，在 T04 契约向量中覆盖（i64、控制字符、非 BMP、空容器） |
| D42 展示端按 source 分派 | 接受，已写入 §9.5/D42 与 T08/T10 写范围（T01 报告佐证） |
| 报告 2MB 按字节、platform 枚举、tool_version 双来源 | 接受，T08 实现时在契约注释固化；test-plan 增用例 |
| 新表清理机制、releases 唯一约束、ap_fingerprints 归属 | 接受：releases 唯一约束并入 T05；清理任务并入 T09；ap_fingerprints 在 Step 1 仅保留表结构、写入路径由 API-07 可选入库（T08 决策记录） |
| 隐私清单补服务端 IP/工具版本审计数据与保留期 | 接受，M5 文档定稿时补 §11.3 |
| 日志 ticket_no 口径冲突 | 接受：统一为日志不记录工单号明文，服务端仅存 ticket_id 外键（T09 实施） |
| 管理端日志 XSS、config.json 明文令牌、filename 路径穿越 | 接受：T09/T10 实现时加转义/白名单校验；明文令牌风险写入 report 风险表 |
| 本机无 gradle 全局命令 | 已修：以 Tauri wrapper 为准并在首构建记录版本 |
| kickoff 人时与 tasks 不一致 | 已修：tasks 为唯一事实来源（446h/关键路径 150h） |

## 2. T01 服务端勘察评审（主 review）

| 项 | 内容 |
|---|---|
| 交付 | `evidence/step1/server-recon.md`（538 行，含文件:行号证据） |
| 主 review 结论 | **通过**：迁移链/CSRF/测试建库/分析器/64KB/测试门禁均给出可执行结论；建议的任务拆分调整已并入 tasks.md §10（新增 T27 共享骨架，T05–T10/T23 调整） |
| 关键结论 | 迁移 head=0013 → `0014_net_tool` 可用（D37 落定）；CSRF 全局生效需逐视图豁免；API-07/10 必须独立蓝图避开 1MB 限制；net_tool_analyzer 必须产出同键 sections |
| 遗留决策项（6 项） | 主 agent 决策：① networks/targets/dns_presets 用独立表（§10.2 原设计），settings 存参数/版本/默认地址；② ap_fingerprints Step 1 建表但不写（Step 2 BSSID 指纹库上线）；③ Ed25519 私钥编码用 base64 64B seed、kid 字符串；④ API-12 落在 `/admin/net-tool/reports` 页面，权限 `staff_required`+校区过滤（不做新权限点）；⑤ 公开页 `/net-tool` 对未完善资料用户不豁免（沿用现行登录/资料门槛）；⑥ 不写工单时间线（Step 1 不做，避免污染时间线语义） |

## 3. 二轮复核（rev-arch-2）

（本轮进行中；通过后在此记录逐项核对表与结论）

## 4. 后续评审计划

| 分段 | 评审人 | 范围 | 门禁 |
|---|---|---|---|
| M1 | rev-arch（契约）+ 主 | 契约测试、最小闭环冒烟、T27/T05–T08/T11–T15 | 有条件放行→必须修清零 |
| M2 | rev-client | Windows 采集/探测/修复/UI/打包 | 单测+组件+冒烟+主 review |
| M3 | rev-client | Android 插件/构建/AVD 证据 | 同上 |
| M4 | rev-server | 服务端 API/安全/迁移/分析器 | pytest 全量+安全专项 |
| M5 | 全部 | 11 类矩阵 + A01–A32 + 文档 | 最终放行 |

## 5. 决策记录（评审过程中新增）

| 编号 | 决策 | 理由 |
|---|---|---|
| — | API-12 权限用 `staff_required` + `tickets.campus_id` 过滤，不新增权限点 | 与现有值班员视图一致，减少权限面 |
| — | ap_fingerprints 仅建表不写（Step 2 启用） | 无 BSSID 指纹库数据源，避免空写入 |
| — | 日志不记录工单号明文，仅存 ticket_id | 隐私清单一致性 |
| — | 报告展示端按 `source` 分派分析器（probe→net_tool_analyzer） | 避免 web 分析器误解析 probe 报告 |
