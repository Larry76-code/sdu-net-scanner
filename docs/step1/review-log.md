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
| 3 | §9.5 令牌 `tid` 来源、`report_hash`、错误码矩阵缺口 | 一般 | ✅ 已修（二轮发现 §9.10 汇总表与 B11/A14 残留，于 `§3` 修复提交再次统一：>2MB→413、重复→200、令牌过期→400 invalid_token、工单关闭→409） | architecture §9.5/§9.10、service_logic B11、test-plan A14 |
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

| 项 | 内容 |
|---|---|
| 快照 | `b8d343e`（10 项必须修处理后） |
| 结论 | **9/10 通过；3 项局部残留必须修**：① §9.10 错误码汇总表仍含 400 too_large / 409 duplicate_report；② §11.2 "不做：不依赖域名白名单" 与 §8.4 srv 白名单冲突；③ B11（401/403）/A14（409/403）口径未同步 |
| 处理 | 主 agent 已修（本次提交）：§9.10 两行、§11.2 限定语、B11、A14；另处理一般项 G-3（§8.2 Android 变体）、G-4（service_logic 图）、G-5（T27 计入 M0/累计/顺序/状态表）、G-6（写范围矩阵拆分）、G-7（0014 已确认）、G-8（API-08 GET 无需豁免）、G-9（§13.5 两平台）、G-10（D39 摘要指向 §9.5） |
| 复核结论 | 按评审方"三项修完即可放行"的条件，已逐项按证据修正并以 grep 自查；**阶段 1 放行** |
| 遗留建议（接受） | G-11 已随本提交修正；其余建议级条目并入 M5 文档定稿 |

### 3.1 二轮逐项核对（主 agent 自查，依据 rev-arch-2 证据）

| # | 二轮结论 | 本轮处理 |
|---|---|---|
| 1,2,4,5,6,7,8,9,10 | ✅ 通过 | 无需改动 |
| 3 | ❌→✅ | §9.10、B11、A14 已统一 |
| 11 | ⚠️→✅ | G-5/G-6 已修（T27 计入 M0/累计/顺序/状态表；写范围矩阵按模块拆分） |
| 12 | ❌→✅ | §11.2 白名单口径冲突已加限定语；G-3/G-4/G-7/G-9/G-10 已修 |

## 3.2 T02 主 review 记录（impl-core）

| 项 | 结论 |
|---|---|
| 交付 | commit `41ada7f`（95 文件：Tauri2 脚手架 + 平台 trait + macOS Unsupported 占位 + 模块边界 + 图标/脚本） |
| 门禁（主 agent 复跑） | `cargo fmt --check` ✅ / `cargo check` ✅ / `cargo clippy -D warnings` ✅ / `cargo nextest` 5 passed ✅ / `npm run build` ✅ / `npm run test` 2 passed ✅ / `npx tsc --noEmit` ✅ |
| 合规检查 | 无 `std::process::Command`/系统命令；无 CDN/UI 框架；macOS 仅 `Unsupported{deferred_to_step2}`；无密钥；capabilities 最小集 |
| 兼容性记录 | Node 26 无阻塞（Vite 8.4.2/Vitest 5.1.2/Tauri CLI 2.13 实测通过）；TypeScript 6.0.3（typescript-eslint peer <6.1）；reqwest rustls 用 aws-lc-rs（需 CMake，本机已有）；rustup 安装同版本 1.100.1（非升降级） |
| 结论 | **放行**，已 `--no-ff` 合并（3513dc2）；遗留：`bundle.targets=all`/`webviewInstallMode=downloadBootstrapper` 留 T19 调整 |

## 3.3 T27/T05 主 review 记录（impl-server）

| 项 | 结论 |
|---|---|
| 交付 | `e2eea46`（T27 蓝图/卡片/导航/样式/CSRFError/测试密钥）+ `352ba9d`（T05 0014 迁移 + 7 模型 + NET_TOOL_* 配置） |
| 代码 review | 迁移 head=0013→0014 正确；模型与 §10.2 字段逐项对齐（uploads 唯一约束、releases 四元组唯一、settings 用 Text）；CSRF 仅 06/07/09 豁免且仅对 `/api/net-tool/*` 返 JSON；卡片 0 SQL（不破详情页 42 条预算）；蓝图按 public/config/upload 拆分 |
| **严重问题** | `tests/_isolated_env.py` **硬编码 Ed25519 私钥与 HMAC key**（违反硬规则 4）→ 已要求 impl-server 改为"env → 外部 test-keys.json → 进程内随机"，并清理未合并分支历史；**修复完成前不得合并** |
| 一般问题 | ① `NET_TOOL_TOKEN_KEY` 注释"64-hex"与契约 base64 不一致 → 已要求两种都接受；② uploads 缺 `(token_jti, created_at)`/`(ticket_id, created_at)` 复合索引（§10.2 要求）→ T08 实施限次查询时补 |
| 验证 | `pytest test_schema/test_smoke` 13 passed；`test_diag -m "not e2e"` 6 passed；ruff 通过；mypy 通过（impl-server 报告，主 agent 复跑中） |
| 结论 | **有条件放行**（待硬编码密钥修复 commit 后合并） |

## 3.4 T14 主 review 记录（impl-ui）

| 项 | 结论 |
|---|---|
| 交付 | `43f5b40`（17 文件：ipc.ts 契约封装 9 命令 + 2 事件、copy.ts 逐字对齐 §6、controller 状态流、6 个页面、Vitest 16 用例） |
| 门禁（主 agent 复跑） | `npm run build` ✅ / `npm test` 16 passed ✅ / `tsc --noEmit` ✅ / `eslint` ✅ / `prettier --check` ✅（contract/ 4 个生成文件问题已由 `.prettierignore` 修复，`b5027e6`） |
| review 要点 | 错误码不直出、导入"先预览后确认"、上传失败兜底路径、独立模式导出引导、进度事件、平台不支持提示均符合契约与 service_logic §6 |
| 契约偏差（已处理） | ①app_info 需 platform_status；②config_current 独立模式返回 null；③新增 config_ticket_closed；④成功响应加 ticket_url — 均已更新 `docs/step1/ipc-contract.md`（`b5027e6`）并通知 impl-core |
| 结论 | **放行**，已 `--no-ff` 合并（`3ec69da`）；集成分支合并后门禁复跑：build/test16/tsc/eslint/**prettier 全绿** |

## 3.5 T06/T07/T08 主 review 记录（impl-server，M1 服务端）

| 项 | 结论 |
|---|---|
| 交付 | `fc564ca`（T06 签名/canonical/config 组装）、`ffdec15`（T07 导入码/HMAC 令牌/API-04/05/06）、`2e3f4d8`（T08 上传/analyzer/绑定/D42 分派）；合并 `270b152` |
| 安全 review | ✅ canonical JSON 精确实现 D38（sort_keys/separators/ensure_ascii=False + 递归禁 float + ±2^63）；✅ Ed25519 私钥仅从 config 读取、缺失 503；✅ 令牌 `v1.<b64url_nopad>.<hmac>`、`compare_digest`、exp ±60s、kid 校验；✅ 2MB 流式读取 + Content-Length 预检 + 413；✅ 幂等 `(token_jti, report_hash)` 唯一 + IntegrityError 回退；✅ 报告禁 float；✅ 无密钥入库/日志 |
| 契约偏差（**接受**） | ① `net_tool_uploads` 只落 ok/duplicate，不落 rejected（避免唯一约束阻挡修复后重试；拒绝计数由 ratelimit + audit 体现）→ 记入 architecture §10.2 说明；② API-06 终态工单 409 时回滚、导入码不消费（更安全）；③ 令牌 kid 与签名共用 `NET_TOOL_SIGNING_KID`（Step 1 单密钥，轮换预留） |
| 待补（M5 文档） | architecture §10.2 增补 "uploads 不落 rejected 行" 的说明；§10.3 示例里 `866.7` 等小数改为整数（与 D38 一致） |
| 门禁（agent 报） | net_tool+smoke/schema/diag 58 passed；广回归 84 passed/1 skipped；ruff/mypy(203 files) 通过；历史密钥扫描 0 命中 |

## 3.6 T18 主 review 记录（impl-ui-2，M2 UI）

| 项 | 结论 |
|---|---|
| 交付 | `5c044ac`（18 文件 +3596/−186：结果页 9 分区、快速修复页、9-stage 进度+取消、知情同意、设置、手动定位；新增 48 个 Vitest） |
| 门禁（主 agent 复跑） | `npm ci/build` ✅ / `npm test` **48 passed** ✅ / `tsc` ✅ / `eslint` ✅ / `prettier` ✅ |
| review 要点 | 全部按 §2A 契约实现；WiFi 排序/高亮/降级文案、traceroute `*` 行、perf 统计、测速 unreachable、修复 6 状态+restored 回滚提示、9 stage + cancel、隐私同意前不采集——均有测试覆盖 |
| 遗留（T20 对齐，已通知 impl-core） | ①skip 选项需 Rust 支持 `option_id="skip"`；②校区目录建议用配置 campuses；③collect_full 首事件必须 precheck；④命令参数需 `rename_all="snake_case"`（阻塞项） |
| 结论 | **放行**，已合并 `ef0ec23` |

## 3.7 T15 主 review 记录（M1 端到端冒烟）

| 项 | 结论 |
|---|---|
| 编排 | scripts/m1/run-m1-smoke.ps1（5 步：bootstrap→本地服务端→客户端 Rust E2E→服务端校验→结论） |
| 结果 | **通过**：DIAG-S6RX8U 上传成功并绑定工单；verify.json 显示 probe 报告 1 条、uploads status=ok；证据见 evidence/step1/m1/ |
| 发现 | **D44 / G16**：architecture §6.1 预检无「全部正常」态；实现 classification=A + status=internet_ok，analyzer 因此判 bad（M1 最小分区也放大了该问题）→ T16 增加 classification=ok/status 权威判定，文档增补第 4 态 |
| 后续 | M2 全量报告（wifi/perf/traceroute/speed/fixes 非空）后重跑 A01 并复核 analyzer verdict |

## 3.8 rev-client 评审（M1 客户端 + T18，快照 ba44490）

| 项 | 结论 |
|---|---|
| 结论 | **有条件放行**：M1 客户端（T11/T12/T13+T15）与 T18 UI 可放行；**M2 暂不放行**（T16/T17/T19 未补齐） |
| 通过项 | 零系统命令/无 CDN/无框架/macOS 仅 Unsupported；canonical 与 D38 逐字节一致；信封校验/篡改/过期/未知 kid 拒绝；深链 srv https+白名单；预览不落盘、确认才保存；上传令牌/重试/兜底导出；报告禁 float+2MB 裁剪；§6 文案逐字对齐；隐私同意前不采集；48 Vitest + 95 Rust 测试有效 |

### 3.8.1 严重问题与处置

| # | 问题 | 处置 |
|---|---|---|
| S1 | **上传 2xx 任意响应即判成功**（200 HTML/`{}` 也会显示“报告编号 undefined”且不兜底） | ✅ 已派 impl-core：2xx 必须是 JSON 且 code 非空（校验 ok/ticket_no），否则失败+兜底导出；补单测 |
| S2 | **D44 第 4 态 ok 未落地**（全通仍 classification=A+internet_ok，analyzer 判 bad） | ✅ 已派 impl-core（T16 落地 ok 态）+ 服务端 analyzer 兼容（已通知 impl-server）+ 前端类型/文案（impl-ui-3） |
| S3 | M2 五命令（collect_full/cancel/fix_detect/fix_apply/location_manual_set）Rust 未注册 | ✅ 属 T16/T17 范围（impl-core M2 进行中）；M2 验收前不得标“全量可用” |

### 3.8.2 一般问题处置

| 组 | 问题 | 处置 |
|---|---|---|
| Rust | 重试幂等（重建报告导致新 hash）、store 非原子写/加载不重验、DNS 未校验响应源、version_check 字段省略、时区本地化名、日志开关无效、upload.max_bytes 未用、D40 构建期未强制 | ✅ 已全部派 impl-core（本轮修） |
| 前端 | config_ticket_closed 文案缺失、B15 协议未注册文案、剪贴板用 navigator 而非插件、页脚隐私表述矛盾、platform_status 可选、default_base_url 类型、成功页缺 ticket_url | ✅ 已派 impl-ui-3（T19-FE）；剪贴板插件化与 opener 留 T19 主 agent |
| 行为 | BR-10 上传前 readyz 校验、BR-02/03 AP 离线判定、预检 10s 预算、单项失败不降级、BR-06 异常标签/摘要、结果页复制摘要 | ✅ AP 离线/预算/降级并入 T16；readyz/摘要留 T17/T19 |
| 文档 | §10.3 示例含浮点（与 D38 冲突）、字段名 x64/link_speed_mbps、结果页/上传等验收口径 | ✅ §10.3 已改整数（0706277）；其余 M5 文档定稿统一 |
| 建议级 | store ACL/ReplaceFile、DNS 源端口、时区 IANA、单实例 argv 脱敏、raw code 过宽、导出文件名、CSP 生产化、unsupported 禁用开始 | ⏳ 接受，M5 前处理；逐条记入 tasks.md §12 待办 |

## 3.9 rev-server 评审（服务端 M1，快照 270b152）

| 项 | 结论 |
|---|---|
| 结论 | **有条件放行**：迁移/签名/HMAC/导入码原子消费/2MB 分流/幂等/鉴权与 CSRF 豁免整体扎实；必须修 2 项 + 一般 8 项 |
| 通过项（实测） | 0014 与模型一致 + downgrade/upgrade 数据保留；canonical 与向量语义一致；信封/长度/kid 正确；payload 无 PII；密钥不入库/日志；令牌 compare_digest + exp±60s；导入码 50bit/单次原子消费（并发实测）/终态不消耗；API-07 2MB 精确边界/无 CL 流式 413/幂等/限次/无 SSRF；CSRF 豁免恰好 06/07/09 |

### 3.9.1 严重问题与处置

| # | 问题 | 处置 |
|---|---|---|
| S1 | 5 个 net_tool 测试文件无 pytestmark → PR CI 全 deselect（39 用例不跑） | ✅ 已派 impl-server 加 marker 并用 CI 选择命令验证 |
| S2 | API-06 未鉴权无请求体上限（8MB 可解析，100MB 全局上限） | ✅ 已派：解析前 Content-Length 校验 + API-06 上限 4KB + 413 |

### 3.9.2 一般问题处置

| 问题 | 处置 |
|---|---|
| 仅缺 TOKEN_KEY 时 500（应 503） | ✅ 派修（signing_unavailable 同时查两 key / except TokenUnavailable） |
| base_url 用 Host 头回退且不强制 https | ✅ 派修（必须显式配置 + https，缺失 503；Host 注入测试） |
| analyzer 对 bad/offline 仍输出“链路通畅” | ✅ 派修（probe 规则 + 测试） |
| 深嵌套 JSON → RecursionError 500 | ✅ 派修（深度/长度限制 + 400） |
| 导入码 TTL 上限 60→30 | ✅ 派修 |
| API-04/05 限流键合并 | ✅ 派修（分键） |
| 详情页对全部 probe 报告重复 analyze（CPU 无界） | ✅ 派修（持久化 analysis 或只分析最近 3 条） |
| 补并发/413/CSRF/D44 等关键测试 | ✅ 已列入 fix 批次 |
| uploads 只落 ok 行、单 key、error 长度、缺复合索引 | ⏳ 接受为文档化偏差（M5 前可选补齐） |

## 3.10 T19-FE 主 review 记录（impl-ui-3）

| 项 | 结论 |
|---|---|
| 交付 | 5f6b86b（16 文件 +576/−35；8 项 rev-client 前端修复；新增 27 测试用例，48→75） |
| 门禁（主 agent 复跑） | build ✅ / npm test **75 passed** ✅ / tsc ✅ / eslint ✅ / prettier ✅ |
| 要点 | 上传成功 code 校验兜底（不再 undefined）；config_ticket_closed 文案；B15 逐字文案；D44 ok 态类型+文案+徽标；platform_status 必填；页脚隐私一致；工单链接可复制（无 opener 依赖） |
| 遗留 Rust 配合 | D44 ok 态在 Rust classify（T16 已派）；Rust 成功响应 code 非空；version_check default_base_url 显式 null（已派 impl-core） |
| 结论 | **放行**，已合并 de9ac85 |

## 3.11 T16 主 review 记录（impl-core）

| 项 | 结论 |
|---|---|
| 交付 | b237a6a（合并 208f512）：Windows 平台全量（网卡+驱动/路由/系统/GPU/屏幕/语言/IANA 时区/代理三源/DoH/WiFi IE 解析/当前 AP/WinRT 定位）+ collect_full/cancel_collect + BR-02 access 字段 + D44 classification=ok + 报告全分区映射 + rev-client Rust 修复（上传严格成功判定/store ReplaceFileW 原子替换+启动重验签/DNS 源校验/version null/日志开关/build.rs D40） |
| 门禁（主 agent 复跑） | build ✅ / 75 Vitest ✅ / tsc ✅ / eslint ✅ / fmt ✅ / clippy ✅ / nextest **116 passed, 2 skipped**（ignored 真机测试） |
| 真机证据 | 7 适配器、3 默认路由、WiFi 扫描 43 BSS + 当前 AP 可读、GPU RTX 5070 Ti、屏幕、WinRT 定位成功、DNS 查询、D44 precheck=ok、access=not_campus（本机不在校园网） |
| 偏差（接受） | network 增 access 字段（BR-02/03 暴露）；报告 adapter prefix 暂 0、IPv6 暂空；WiFi 带宽/标准为 IE 近似；DoH 尽力而为；T17 分区占位（perf/traceroute 空、speed=skipped） |
| 结论 | 放行（T17 完成后重跑 M2 端到端并复核报告全分区） |

## 3.12 服务端 M4 主 review 记录（T09/T10/D44/rev-server 修复）

| 项 | 结论 |
|---|---|
| 交付 | 合并 0b04ca9：T09 4707a7f（公开下载页/API-02/03/08/09/11/12）、T10 8f0a998（API-10 网页兜底 + probe 展示 + 原始 JSON）、e6196d0（D44 analyzer 拆分 net_tool_precheck）、4598b25（rev-server 10 项修复） |
| 安全修复复核（主 review 读码） | API-06 解析前 Content-Length 校验 + 上限 4KB（net_tool_common:18/35）；resolve_base_url 删除 Host 回退、强制 https/测试 profile loopback、缺失 503（net_tool_config:97-108）；signing_unavailable 同时检查 Ed25519+HMAC key+base_url |
| rev-server 10 项 | 全部落地：8 个测试文件加 integration 标记（CI 收集 82 个 net_tool 用例，修复前 0）；API-06 限长；TokenUnavailable→503；base_url；analyzer 文案；深度/类型限制；TTL 30min；限流分键；详情页只分析最近 3 条；补并发/413/CSRF 测试 |
| 门禁（agent 报 + 主 agent 复跑中） | ruff/mypy(212 files) 通过；全量 non-e2e 562 passed/5 skipped；e2e 2 passed；CI 标记收集 82 |
| 偏差（接受） | uploads 只落 ok/duplicate；单 key；error 长度 256；详情页最近 3 条；未加复合索引 |
| 结论 | 放行（主 agent 全量门禁复跑通过后合并已生效） |

## 3.13 T17 主 review 记录（impl-core-2）

| 项 | 结论 |
|---|---|
| 交付 | 1524667（合并 2b44774）：probe/latency.rs（ICMP 10 次 + TCP fallback）、probe/traceroute.rs（自研 TTL 1..30×5、双栈、静默跳 *）、probe/speed.rs（LibreSpeed）、fix/{clock,proxy,dns}.rs + fix/helper.rs（提权助手白名单 op）、collect/full.rs 集成真实 perf/tracert/speed、IPC 16 命令（fix_detect/fix_apply/location_manual_set） |
| 门禁（主 agent 复跑） | build ✅ / 75 Vitest ✅ / tsc ✅ / eslint ✅ / fmt ✅ / clippy ✅ / nextest **186 passed, 3 skipped** |
| 真机证据 | collect_full 真机通过（50.66s，包含 WiFi 扫描/perf/tracert/speed）；`223.5.5.5` **14 跳到达**，静默跳正确记空 addrs/loss=100%/sent=5；网关 ping jitter 2ms |
| 安全 review | 零系统命令（ICMP/DNS/HTTP 全 API/socket）；提权助手仅 3 个白名单 op + 严格参数校验 + 结果文件固定前缀 create_new；UAC 取消→denied；修复先验证后应用、保存原值、失败回滚 restored=true |
| 偏差（接受） | DNS preset 4 个（D19 超集）；助手额外 `--result-file` 通道（ShellExecuteExW 无法取 stdout）；测速站仅 API 级可配置（配置 schema 冻结）；未实现 TCP 逐跳 fallback；时钟用 HTTPS Date 头（NTP 未实现）；v6 未真机验证（本机无 IPv6） |
| 结论 | 放行（M2 端到端与 A08–A10 人工验收待做） |

## 3.14 M2 真机证据（T16/T17 合并后复跑，2026-12-13 03:33）

| 项 | 结果 |
|---|---|
| 门禁（集成分支） | 75 Vitest ✅ / tsc ✅ / eslint ✅ / prettier ✅ / fmt ✅ / clippy ✅ / nextest **186 passed, 3 skipped** |
| collect_full 真机（50.66s） | access=not_campus；7 适配器；**WiFi 扫描 40 BSS + 当前 AP 428**；precheck=ok（D44）；perf 2 目标（网关 0% loss；campus_dns_0 ICMP 屏蔽→TCP fallback 100% loss，方法标注 tcp）；traceroute：网关 1 跳到达、campus_dns_0 8 跳未达；speed=skipped（该真机测试为控时禁用） |
| ping/trace 真机 | 网关 1 跳、0% loss；`223.5.5.5` **14 跳到达**；静默跳正确记空 addrs + loss 100% + sent=5；jitter/median/p90 均正确 |
| 证据文件 | evidence/step1/m2/real-collect-full.json、real-ping-trace.json |
| 结论 | M2 采集/探测链路真机可用；剩余 M2 端到端（上传真实全量报告）待 m2_e2e + 本地服务端编排 |

## 3.15 M2 端到端首跑（03:36）与跨仓缺陷（已派修）

| 项 | 结果 |
|---|---|
| 采集 | **成功**：collect_full 9 阶段完成，access=not_campus、precheck=ok、wifi 30 BSS、perf 1、tracert 首跳 192.168.100.1、speed=unreachable（本机不在校园网，test.sdu.edu.cn 不可达，属预期环境） |
| 报告 | 11320 B，canonical 无 float，report_hash 记录 |
| 上传 | **失败 400 invalid_payload** |
| 根因（主 agent 定位） | 服务端 `parse_report` 顶层白名单（architecture §10.3）不含 `cancelled`，而客户端 `build_from_full` 把 CollectFull.cancelled 放进了报告顶层 → 契约漂移 |
| 处置 | ✅ 已派 impl-core-2：报告顶层去掉 cancelled + 新增“顶层键 ⊆ 服务端白名单”回归测试 |
| 服务端 analyzer 预检（绕过白名单直接分析 dump） | verdict=**warn**；issues: proxy_enabled(info)/packet_loss(warn)/traceroute_incomplete(warn)（后两者因本机不在校园网、campus_dns 不可达，属预期）；**D44 ok 正常判定生效**（summary 无 DNS 误报） |
| 诊断工具 | scripts/m2/{run-m2-smoke.ps1,diagnose_report.py,diagnose_report2.py,analyze_dump.py} |

## 3.16 M2 端到端通过（03:42）

| 项 | 结果 |
|---|---|
| 采集 | collect_full 9 阶段（57.43s）：access=not_campus、precheck=**ok**（D44）、**WiFi 28 BSS**、perf 1、tracert 首跳 192.168.100.1、speed=unreachable（本机不在校园网，预期） |
| 报告 | 11170 B，canonical 无 float，顶层键 ⊆ 服务端白名单（修复后） |
| 上传 | ✅ **DIAG-B9U4CV**，ticket ZX-TEST-0001 |
| 服务端校验 | probe_report_count=1；verdict=**warn**（proxy_enabled/info、packet_loss/warn、traceroute_incomplete/warn——后两者因本机不在校园网，属预期）；uploads status=ok；platform=windows；tool_version=0.1.0；schema_version=1 |
| 跨仓缺陷闭环 | 首跑 400 invalid_payload（报告顶层 cancelled 漂移）→ 客户端修复 11a1aa3（移除 cancelled + 顶层白名单回归测试 + perf 保留失败目标）→ 重跑通过 |
| 新增待办 | 服务端 analyzer 仍读旧 `speed.down_mbps/up_mbps`，需改读 `down_kbps/up_kbps`（已派 impl-server-2） |
| 证据 | evidence/step1/m2/e2e/{m2-smoke.log,m2-e2e.log,verify.json,config-envelope.json,state.json} |

## 3.17 服务端 M5 主 review 记录（impl-server-2）

| 项 | 结论 |
|---|---|
| 交付 | 合并 fcb8652：1abf20d（运维文档 NET_TOOL_* 全套）、c3ad040（Hypothesis 25 例 + toxiproxy 混沌 5 例 + 驱动加固）、ddae624（T23 契约向量 11 例 + 签发→验签→上传闭环）、af5840f（analyzer 速度字段 kbps 对齐） |
| 门禁（agent 报 + 主 agent 复跑中） | ruff ✅ / mypy 114 files ✅ / 新增 41 passed / 全量 **610 passed, 1 skipped** / CI marker 690 collected / **覆盖率 92%**（net_tool 新增模块）/ bandit 0 medium-high / pip-audit 0 漏洞 |
| 证据 | evidence/step1/server-acceptance.md（179 行：API-01~12 与 A12/A14/A15/A21/A26/A28 → 测试映射、10 条未覆盖项、复跑命令）+ server-coverage.txt |
| 未覆盖（接受） | 浏览器 e2e A12/A28 归 T25；403 在 HTTP 层不可构造（tid 来自令牌）；API-02 429 为 HTML；多 worker/HTTPS/Nginx 本机未验；少量覆盖缺口（upload 竞态/admin 分支/signing 异常） |
| 主 agent 复跑（集成分支 fcb8652） | ruff ✅ / mypy 114 files ✅ / CI marker 收集 **235**（integration+functional 且非 e2e）/ 新增 M5 文件 **39 passed** / **混沌 5 passed**（设 TOXIPROXY_BIN 后真实执行）/ 全量 non-e2e **604 passed, 7 skipped, 79 deselected**（skip：toxiproxy×2 未设 env、前端 node_modules×1 等） |
| 结论 | **放行**（主 agent 复跑门禁通过） |

## 3.18 T20 Windows 冒烟（打包/协议注册/深链单实例，2026-12-13 04:00）

| 项 | 结果 |
|---|---|
| 打包（含 T19 注册代码） | win11 zip **4,202,227 B**，SHA-256 fb32d9c6f12304d02a88163933df1b04e52c6d4a08b00785bcbb7ff50138b267；exe 11,299,328 B |
| D40 构建期 | build.rs 强制 release 注入；Step 1 无正式域名 → 打包脚本显式设置 NET_TOOL_ALLOW_NO_BASE_URL=1 并写入 build-meta（正式发布必须注入 https 域名） |
| HKCU 协议注册 | ✅ key 存在；shell\open\command = `"<exe>" "%1"`；URL Protocol 空值（正确语义） |
| 深链唤起/单实例 | ✅ Start-Process sdunetscanner://import?... 后进程数 1→1（转发到主实例），主窗口标题正常 |
| 未自动化 | 导入确认 UI 视觉、剪贴板导入、协议被拦截降级 → A22/A23/A31 标 PARTIAL（需人工/后续 tauri-driver） |
| 证据 | evidence/step1/build/{README.md,build-meta.json,sdu-net-scanner-*.zip(本地)}、evidence/step1/m2/windows-smoke/windows-smoke.txt |

## 3.19 验收自动取证（A12/A21/A28，2026-12-13 04:06）

| 用例 | 结果 | 证据 |
|---|---|---|
| **A21 公开下载页** | ✅ `/net-tool` 匿名可访问，标题“网络诊断工具（下载）”，展示变体/未发布提示 | evidence/step1/acceptance/A21-download-page.png |
| **A28 网页兜底上传** | ✅ 会话登录后 `/net-tool/upload` 正常渲染上传表单（`has_upload_form=true`） | A28-web-upload.png |
| **A12 工单 probe 展示** | ✅ `/tickets/1` 展示“网络诊断结果 DIAG-6D4ETJ · 发现异常”，含延迟/丢包/速率/出口/校内连通 + 5 条研判 + 「网络诊断工具」卡片（复制配置链接/离线配置/下载/上传离线报告）；同时验证“详情页只渲染最近 3 条” | A12-ticket-probe.png |
| M2 E2E 同步复跑 | ✅ DIAG-6D4ETJ（第 3 次成功上传，verdict=warn，本机不在校园网） | m2-e2e.log / verify.json |
| 取证方式 | Playwright(msedge) + 伪造 Flask 会话 cookie（测试 profile；state.json 的 SECRET_KEY + 数据库 user_id），不依赖 dev-login/CSRF | scripts/m5/{capture_acceptance.py,run-acceptance-screens.ps1} |
| 新发现（服务端 analyzer，小） | `speed.status=unreachable` 时仍输出“下行速率偏低 ↓0.0/10.0 Mbps” | ✅ **已修并复验**（服务端 b98409e）：status!=ok 时跳过速率判定 + `speed_unreachable` info；重跑 A12 截图确认「参考速率：未测出」「测速不可达」，不再误报 |
| 取证编排缺陷 | 首轮截图命中遗留服务端进程（端口 5099 被旧进程占用 → 旧库累积 3 份报告、旧 analyzer 代码） | ✅ 已修：编排脚本启动前清理端口占用（dbf045b），重跑后单份报告且新逻辑生效 |

## 3.20 M3 Android 主 review 记录（impl-android，T21/T22）

| 项 | 结论 |
|---|---|
| 交付 | c981cad（T21）+ 89165d4（T22），合并 5ee0524；本地 Tauri 2 移动插件 `android-sensors`（Kotlin：WifiCollector/LocationCollector/TelephonyCollector/ConnectivityCollector/SystemCollector/PermissionGate）+ Rust Android 平台（ICMP datagram→UDP+IP_RECVERR→unavailable，全 libc）+ 深链/剪贴板/引导修复 |
| 门禁（agent 报） | tsc/eslint/vitest 75/fmt/clippy（含 workspace）/nextest **202 passed, 3 skipped** 全绿 |
| 构建 | x86_64 debug APK 396,043,413 B（SHA-256 004DF371…）；**aarch64 release APK 11,690,395 B**（SHA-256 3AC4CD50…，unsigned）；`adb install` Success；logcat 无 FATAL/panic |
| 运行验收 | **A20 PASS**（AVD Android 17 / x86_64）：10 张截图（首屏/权限/隐私同意/深链导入/采集/结果/**上传成功 DIAG-4QA4KX**/深链唤起/剪贴板导入）；服务端 verify：upload id=6、platform=android、bytes=3479 |
| E2E | 深链 PASS（含离线 cfg 深链）；**A32 剪贴板自动读取+确认 PASS**；上传 E2E PASS（adb reverse + DIAG-4QA4KX）；失败兜底 PASS（服务未起→落盘→恢复后重试成功）；修复引导 PASS（guide→skipped+打开设置） |
| 未验证 | WiFi/BSSID/CellInfo 真实值（AVD 模拟 AP/NR）→ **UNVERIFIED**（真机补验）；IPv6 tracert（AVD 无全局 v6）；release APK unsigned（发布流程） |
| 重要修复 D1 | `ipc.rs collect_full` 原为扁平结构、与前端 §2A 嵌套契约不一致（Windows 结果页也会崩）；已投影为 §2A 形状并加回归测试，Windows 同步修正，前端零改动 |
| 其他修复 | Android 无 rustls-platform-verifier 组件→改 webpki-roots 防 TLS panic；Android `dirs::data_dir()` None→按应用私有目录探测，落盘实测成功 |
| 结论 | **放行**（A20 PASS；真机 WiFi/CellInfo 标 UNVERIFIED） |

## 3.21 T20 tauri-driver UI E2E 主 review 记录（impl-e2e）

| 项 | 结论 |
|---|---|
| 交付 | ed25251/bf11376（合并 8f5b27f）：`scripts/e2e/run-ui-e2e.ps1`（847 行）+ `fake-redeem-server.mjs` + `diagnose-clipboard.ps1` + `tests/e2e/README.md` + evidence/step1/e2e/（**64 断言、11 截图、ui-e2e-results.json**） |
| 环境 | tauri-driver 2.2.0 + **msedgedriver 159.0.4402.55** + WebView2 159.0.4402.55 版本一致；session 首试成功（4 次运行均成功，驱动无 stderr） |
| **A22 深链导入** | ✅ **PASS（真实全链路）**：HKCU 注册 → Shell 唤起 → 单实例转发 → `POST /api/net-tool/import`（本地替身返回契约测试信封）→ 验签 → 导入确认页 → 确认导入 → 工单模式；截图 05/05b |
| **A27 独立模式** | ⚠️ 采集/结果页/导出落盘 PASS；**发现产品缺陷**：导出报告空壳（827B，adapters=0/wifi=null/precheck=not_collected）→ 根因 `ipc.rs report_export` 未用 full_snapshot；**已派修** |
| **A23 剪贴板** | ⚠️ 该分支（T20 基于 T27 前代码）实测 25s 无反馈（navigator.clipboard 在 WebView2 挂起）；**T27 已改为 Tauri clipboard 插件**，待修复后复跑确认 |
| **A31 协议失败降级** | PARTIAL：首屏/设置页降级文案断言 PASS；真实 HKCU 写失败未模拟（风险高，留人工） |
| 门禁 | 64 断言中 59 PASS / 5 FAIL（均为上述产品缺陷证据）/ **必测失败 0**，脚本退出码 0；clean |
| 结论 | **放行（发现项已登记并派修）**；修复后在集成分支重建 debug exe 复跑本脚本，按结果更新 A23/A27 |

## 3.22 T29 主 review 记录（impl-test2）

| 项 | 结论 |
|---|---|
| 交付 | ddfa0f2（合并 38ae2ac）：`contract_properties.rs`（12 条 proptest，**1472 例** + 2 契约断言）、`protocol.rs` debug-only 注册失败仿真钩子、`collect-component-evidence.ps1`、`simulate-protocol-failure.ps1`、component-evidence.txt（509 行 17/17 PASS）、A31 截图+日志 |
| 第 9 类升级 | ✅ proptest 覆盖 canonical 幂等/键序无关、信封任意篡改必失败、深链随机输入不 panic、报告 2MB 裁剪/canonical/float 拒绝；配合 Hypothesis 25 → **第 9 类 DONE**（cargo-fuzz 保留为后续增强） |
| A31 | ✅ **PASS（debug 仿真）**：仿真失败下 app 启动不阻塞、窗口正常、日志 `result=failed`、降级文案可见；真实 HKCU 拦截仍列人工复核 |
| 门禁（主 agent 复跑） | build ✅ / Vitest 108 ✅ / tsc/eslint/prettier ✅ / fmt/clippy ✅ / nextest **232 passed, 4 skipped** |
| 结论 | **放行**；验收计数更新为 PASS 23 / PARTIAL 8 / GAP 0 / DEFERRED 1 |

## 3.23 T30 主 review 记录（impl-ui-5，人工验收缺陷修复）

| 项 | 结论 |
|---|---|
| 交付 | b9b42a2（数据层）+ 1d08b3c（UI/按钮），合并 53861e3；19 文件 +965/−60 |
| A03 修复 | 报告/IPC 补 `network.access`（5 枚举），结论摘要显示「接入方式」，`not_campus` 附 B2 提示不阻断；单测断言导出 JSON 含 access |
| A05 修复 | `link_speed_kbps` 溢出值（18446744073709551）→ 0/u64::MAX/异常值过滤为省略；down 网卡不再输出异常速率 |
| A06 修复 | 系统采集失败重试+`system.collect_error`（UI 只显示失败提示，不渲染 0）；OS 名称按 build≥22000 归一 Windows 11；物理核用 GetLogicalProcessorInformationEx 真实填充（本机 20 核/28 线程） |
| 功能 | 独立模式「打开结果所在文件夹」（opener revealItemInDir + capability）；文案/参数/失败/无路径禁用均有 Vitest |
| 主 agent 复核 | 合并后门禁：build ✅ / Vitest **126** ✅ / tsc·eslint·prettier ✅ / fmt·clippy ✅ / nextest **242 passed**；真实采集 `collects_real_full_windows` 复跑：`access=not_campus`、`system_os=Windows 11 Home`、`cpu 20/28`、`system_collect_error=null` |
| UI E2E 复跑 | 63 断言 0 失败（A22/A23/A27 PASS、A31 PARTIAL），debug 包更新 |
| 结论 | **放行**；A03/A05/A06 待用户用新 debug 包复测后改 PASS（A05 需确认降级口径） |

## 3.25 T33 主 review 记录（impl-ui-5，WiFi 扫描过少）

| 项 | 结论 |
|---|---|
| 交付 | 432fada（合并 66627ea）：`platform/windows/wifi.rs` +255/−33 |
| 根因 | 只读 `WlanGetNetworkBssList` 缓存、从不 `WlanScan` → 缓存陈旧时只剩当前 AP（同机历史 1/19/22 条不稳定） |
| 修复 | 每接口 `WlanScan` + 2.5s 等待 + <3 条且未被拒时重试一轮；跨接口 BSSID 去重、补 current、RSSI 降序、上限 64（报告 50）；定位被拒立即降级不等待 |
| 真机验证 | ignored `collects_real_wifi_scan`：**scan_len=35**（耗时 2541ms）；单测 6 条（去重大小写/补 current/排序/空安全/64 上限） |
| 门禁（agent + 主 agent 复跑） | nextest **250 passed/5 skipped**；Vitest 127；build/tsc/eslint/prettier/fmt/clippy 全绿 |
| 结论 | **放行**；A06 复测同时验证（关闭定位仍 B4 + 其余分区完整） |

## 3.26 T34 主 review 记录（impl-ui-5，WiFi 信道图）

| 项 | 结论 |
|---|---|
| 交付 | 7377b8b（合并 0d86bac）：新增 `src/views/channel-chart.ts`（442 行）+ 测试 208 行，result-step/main.css 挂载，5 文件 +771/−3 |
| 实现 | 纯 SVG 无新依赖；2.4G/5G/6G 分段、RSSI -100~-30 映射、-90…-40 网格、当前 AP 外圈高亮、同信道 ±3px 错位、`<title>` tooltip、占位文案；viewBox 720×260 自适应 |
| 测试 | 新增 16 项 Vitest（数据/分段/Y 轴/错位/current/6G/占位/tooltip/图例）；全量 **143 passed**（10 files） |
| Rust | 无改动；fmt/clippy/nextest 复跑 250 passed |
| 证据 | E2E 结果页截图（02b/02c）含信道图（真实扫描 35 BSS） |
| 结论 | **放行**；用户确认视觉效果后合并 main |

## 3.27 T35 主 review 记录（impl-ui-5，信道图改钟形曲线）

| 项 | 结论 |
|---|---|
| 交付 | 098df79（fast-forward 到 main，基于 4b11259）：`src/views/channel-chart.ts` 重写（+597/−218 总改动），测试重写为 **147 Vitest**（+20） |
| 形态 | 每 AP 一条高斯钟形曲线（41 采样）：中心=信道、峰高=RSSI、σ 按带宽（20/40/80/160/320MHz）、半透明填充+同色描边、峰顶 SSID、当前 AP 加粗/外圈/「当前」且最后绘制；同 SSID 稳定 hsl 配色 |
| 坐标轴 | 频段分段等宽 + 省略号/分隔线；稀疏刻度 2.4G(1 3 5 7 9 11 13)、5G(36 48 64 100 116 132 149 161 177)、6G(1 33 …225)；Y 轴 -100 基线 + -90…-40 网格 |
| 交互 | 顶部 全部/2.4G/5G/6G 频段切换（`[data-band-toggle]`、aria-pressed）；tooltip 含 SSID/BSSID/信道/频段/RSSI/带宽 |
| 兼容 | 保留 E2E 既有选择器（`circle.channel-point`/current/ring/band-label/空态），E2E 65 断言复跑通过 |
| 证据 | `evidence/step1/e2e/02d-channel-chart.png`（真实 35 BSS 钟形曲线截图） |
| 结论 | **放行**；随后按用户指示 push 两仓 |

## 3.28 T36/T37 主 review 记录（impl-ui-5，信道图边缘处理）

| 项 | 结论 |
|---|---|
| T36 | b622fc5：clipPath 边界裁剪 + 峰顶/当前标签 clamp（±24px）；测试补 clipPath 结构/标签 clamp/多图 id 唯一 |
| T37 | cdf0bdb（用户指正 T36 理解错误）：改为**横向压缩**——`σ_eff = min(σ_带宽, available_half_span/3)`，曲线 ±3σ 外沿恰好不越界，最边缘 σ_eff=0（压成尖峰），中间 AP 仍按带宽展开；clipPath 保留为防御 |
| 测试 | Vitest **152 passed**（新增数据级 + DOM 级裁剪/压缩断言）；Rust 250 passed（无改动回归确认） |
| 证据 | `evidence/step1/e2e/02d-channel-chart.png`（真实 35 BSS：最左 ch1 与 5G 段左端 ch36 曲线收敛为贴近边界的尖峰，中间 AP 保持带宽宽度，Y 轴刻度区干净） |
| 结论 | **放行并 push** |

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
## 5. 最终评审结论（2026-12-13）

| 分段 | 评审 | 结论 |
|---|---|---|
| 阶段 1 架构/契约 | rev-arch（两轮）+ 主 review | ✅ 放行（10 项必须修 + 二轮 3 项残留全部处理） |
| 服务端 M1/M4/M5 | rev-server + 主 review | ✅ 放行（2 严重 + 8 一般修复；M5 文档/测试/覆盖率 92% 复核通过） |
| 客户端 M1/T18/T19 | rev-client + 主 review | ✅ 放行（2 严重 + 12 一般处置；上传假成功/D44 已修并复验） |
| M2 端到端 | 主 review | ✅ 通过（DIAG-B9U4CV/YMPTYB；契约漂移已闭环） |
| M3 Android | 主 review | ✅ 通过（A20 AVD 全流程 DIAG-4QA4KX；真机 WiFi/CellInfo UNVERIFIED） |
| M5 收尾 | 主 review | ✅ 文档定稿；自动验收 PASS 17 / PARTIAL 13 / GAP 1 / DEFERRED 1 |

### 5.1 遗留问题（已知、非阻塞，已记录）

| # | 问题 | 级别 | 处置 |
|---|---|---|---|
| 1 | A18 未上传报告续传提示（B10） | GAP | 记录为后续迭代；不影响主流程/上传 |
| 2 | A08–A10 真实 UAC 修复、A02/A05/A06 实机网络/权限分支、A22/A23/A27/A31 UI 视觉 | PARTIAL | 人工步骤写入 acceptance-matrix §2，待用户在場 |
| 3 | Win10 变体未构建（固定版 WebView2 无法脚本获取） | UNVERIFIED | 打包脚本支持 `-WebView2RuntimeDir`；D41 |
| 4 | Windows tauri-driver E2E 套件未落地 | PARTIAL | 已用打包启动+协议注册+深链+Vitest 组合覆盖 |
| 5 | cargo-fuzz 持续运行未执行 | PARTIAL | 已用 proptest/Hypothesis 覆盖契约类；后续补 |
| 6 | Android 真机 WiFi/BSSID/CellInfo | UNVERIFIED | A20 标注；真机补验 |
| 7 | 服务端多 worker/HTTPS/Nginx 限流 | UNVERIFIED | 部署前运维验证（文档写明口径） |
| 8 | 建议级整改（store ACL、raw code 熵、导出文件名、CSP 生产化等） | 建议 | 记入 tasks.md/评审记录，M5 后迭代 |

### 5.2 不实声明检查

- 所有 PASS 均附真实命令/日志/截图/短码；PARTIAL/GAP/UNVERIFIED/DEFERRED 均写明原因，**未把未执行项标为通过**。
- **macOS 在 Step 1 全部完成清单中均为“未完成/deferred”，未标记完成。**