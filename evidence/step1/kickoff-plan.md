# Step 1 开工计划（kickoff，主 agent 维护）

> 生成：2026-12-13；状态：**等待用户确认后进入阶段 1**；详细任务队列见 docs/step1/tasks.md（阶段 2 产出）。

## 0. 范围（D35）
Step 1 = 服务端 sdu-ticket-system + Windows 客户端 + Android 客户端；**macOS 整体 deferred to Step 2**（不实现/不构建/不验收，保留跨平台抽象）。
完成定义：服务端 + Windows + Android 实现并验收通过；report.md 明示 macOS 未完成；tasks.md 含 Deferred to Step 2 (macOS) 小节。

## 1. 已核实的环境与仓库事实（2026-12-13 02:15–03:00 实测）
- env-check 已写入 `evidence/step1/env-check.txt`（全绿）。
- scanner 仓库：`F:\SDU-Ticket-System\sdu-net-scanner`，main = `6dccef8`（Step 0 基线），工作树干净，无 remote。
- server 仓库：`F:\SDU-Ticket-System\sdu-ticket-system`，origin 可达，`git fetch origin` 成功。
  - `origin/main` = `c201ee7`；本地 `fix/security_bug_fix` = `65b4291` 是 origin/main 的祖先（**fix 分支 0 个提交不在 origin/main；origin/main 多 2 个提交**）→ 基于 `origin/main` 建分支不会丢失任何安全修复。
  - 工作树干净（`git status --porcelain` 空）；分支当前为 fix/security_bug_fix。
  - 迁移目录：`ticket/migrations/`（含 alembic.ini/env.py/script.py.mako），**实际 versions 目录与编号需实现前核对**（见 D37）。
  - 现有服务：`ticket/services/diag_analyzer.py`(19.6KB)、`diag_report.py`、`diag_insights.py`、`ratelimit.py`、`audit.py`；blueprints 含 diag.py/main.py/staff.py 等；tests/ 45+ 文件；`.test-tools` 含 toxiproxy 2.12.0。
  - `.env` 存在（gitignored，仅 DEV_LOGIN/PORT/TRUSTED_PROXIES/COOKIE_SECURE/BIND）——**不提交、不读取密钥**。
- Android：WHPX 可用，AVD `Medium_Phone_API_37.0` 在列。

## 2. 分支/worktree 规划
| 仓库 | 基线 | 集成分支 | 任务分支 | worktree |
|---|---|---|---|---|
| scanner | main `6dccef8`（tag `step1-base`） | `feat/net-tool-scanner` | `feat/net-tool-scanner/<task-id>` | `F:\sdu-ticket-system\.wt\scanner\<task-id>` |
| server | origin/main `c201ee7` | `feat/net-tool-service` | `feat/net-tool-service/<task-id>` | `F:\sdu-ticket-system\.wt\server\<task-id>` |

## 3. 子 agent 规划
### 实现（写权限，独立 worktree，按任务卡）
- `impl-server`：服务端迁移/签名/HMAC/导入码/上传/分析器/网页/管理/测试。
- `impl-core`：scanner Rust 核心（config-store/import/signature/default-server/report/upload/probe 引擎/平台抽象 + Windows 采集与修复实现）。
- `impl-ui`：前端 TypeScript UI（导入/向导/结果/修复/上传/设置）+ tauri-driver E2E + Windows 打包/深链/剪贴板。
- `impl-android`：Android Kotlin 插件（WiFi/定位/CellInfo/权限/设置跳转）+ deep-link/clipboard + AVD 构建运行验收。
- 共享文件（Cargo.toml / tauri.conf.json / package.json / src/lib.rs / mod.rs / capabilities / Gradle / 迁移入口 / 路由注册）**由主 agent 独占**，或串行集成任务执行。

### 评审（只读，不写文件）
- `rev-arch`：架构与契约一致性（D01–D43、API 契约、报告 schema）。
- `rev-server`：后端与安全（签名/HMAC/越权/CSRF/限流/SSRF/审计/迁移）。
- `rev-client`：客户端与平台 + 测试与发布（不调命令、平台 API、打包、11 类测试覆盖）。

## 4. 里程碑与人时估算（阶段 2 细化到任务级）
| 里程碑 | 内容 | 估算人时 |
|---|---|---|
| M0 | 基线/分支/worktree/骨架/签名密钥（测试用） | 6 |
| M1 | **最小端到端闭环**：server 迁移+配置签发/导入码/上传 + client 骨架+配置导入验签+最小采集+上传+冒烟 | 60 |
| M2 | Windows 全量：网卡/WiFi/定位/系统信息/预检/延迟/Tracert(自研)/测速/修复(时钟/代理/DNS+提权助手)/UI 全流程/深链/剪贴板/打包 | 150 |
| M3 | Android：Kotlin 插件/权限/降级/深链/剪贴板/构建/AVD 运行验收 | 80 |
| M4 | 服务端补齐：API-01/02/03/08/09/10/11/12、下载页、工单卡片、网页兜底、管理页 | 70 |
| M5 | 11 类测试矩阵 + A01–A32 验收 + 文档/report/review-log | 100 |
| 合计 | 累计人时 ≈ 466 | 关键路径目标 ≤160h（4 路并行）；超 1 个月立即报告用户 |

## 5. 架构精调：待修订缺口清单（阶段 1 落 v1.2 + architecture-delta.md）
| 编号 | 缺口 | 拟处理 |
|---|---|---|
| G1 | D08 写 target API 35，实际 SDK 37 | 修订为 compile/target 37、minSdk 26；D36 |
| G2 | macOS 散落各处（§3.1/3.4/7.5/12.1/13.2/A19/路线图 §15） | 全部标 deferred to Step 2；平台 trait 保留 `Unsupported(deferred)`；D35 |
| G3 | 文档头写 "main 不承载提交/功能分支 fix"（v1.1 事实） | 更新为 Step 1 基线 tag + 集成分支；服务端基线 origin/main |
| G4 | §15 路线图把 macOS+Android 放 Step 4 | 重排：Step 1 server+Win+Android、Step 2 macOS、Step 3 上线 |
| G5 | 迁移编号 0014_net_tool 需核对真实链 | 实现前核对，按仓库实际编号；D37 |
| G6 | 2MB 上限与 web 报告 64KB 分流未写清 | 契约补充：API-07/10 走 2MB，web-diag 保持 64KB，迁移只加列 |
| G7 | 配置签名规范化规则未精确定义 | 明确 canonical JSON（键排序/无空白 UTF-8/禁止 float）+ Python↔Rust 测试向量；D38 |
| G8 | HMAC 令牌格式未定义 | `v1.<b64url(payload)>.<hex hmac_sha256>`，payload=tid/jti/exp/kid；次数上限由 net_tool_uploads 计数；D39 |
| G9 | 正式默认服务地址未知 | 构建期 `NET_TOOL_DEFAULT_BASE_URL`；dev/test 允许 `http://127.0.0.1`（仅测试 profile），生产必须 https；正式域名待用户提供；D40 |
| G10 | Win10 内置 WebView2 变体（+120MB）无 Win10 实机 | 两变体都构建，Win11 实机冒烟两者；Win10 真机/VM 验证标注未验证并写后续；D41 |
| G11 | probe 报告无分析器 | 新增 `net_tool_analyzer`，复用 diag_analyzer 规则/issue 结构，值班员面板兼容；D42 |
| G12 | API-12 可选 | 只做只读最小列表（管理员/本校区工作人员）；D43 |
| G13 | Android ABI：文档 arm64 主 / armv7 可选；AVD 为 x86_64 | 构建 arm64-v8a（发布）+ x86_64（AVD 验收），armv7 不做；D36 附带 |
| G14 | AVD 无法真实 Wi-Fi/BSSID/CellInfo | A20 标 partial，附截图/logcat；MuMu/真机备选 |

## 6. Android 运行时验证计划
1. AVD `Medium_Phone_API_37.0`（WHPX，已 accel-check 通过）后台启动：`emulator -avd ...` → `adb wait-for-device` → 记录 `ro.build.version.release`。
2. 构建：`cargo tauri android build --target x86_64`（AVD）+ `--target aarch64`（发布）；compileSdk/targetSdk 37、NDK 29.0.13846066、Gradle 9.9.2、JAVA_HOME=JBR 25。
3. 验收：安装启动、权限弹窗（定位/WiFi）、降级采集、深链唤起、剪贴板确认导入、上传到本地服务端；证据 = 截图 + logcat + adb shell dumpsys 输出 + APK SHA-256。
4. 局限如实标注：AVD 无真实 WiFi 扫描/BSSID/CellInfo；MuMu/用户 VM/真机备选；全不可用则标 partial 并按提问规则问用户。

## 7. 测试门禁（11 类，macOS 用例 deferred）
每分段：fmt/lint/static + 单测 + 组件 + 主 review + 评审放行；每集成点：集成/功能/冒烟/回归；最终：11 类矩阵 + A01–A32（A19 deferred）+ API-01–12 + 产物 SHA-256。

## 8. 待用户确认
- 是否按本计划开始执行（详见本轮回复）。
