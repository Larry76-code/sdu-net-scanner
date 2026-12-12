# T01 服务端仓库勘察与实现映射（server-recon）

| 项目 | 内容 |
|---|---|
| 任务 | T01：服务端仓库勘察与实现映射（只读代码，不改服务端文件） |
| 执行 | impl-server（子智能体） |
| 时间 | 2026-12-13（Asia/Shanghai） |
| 服务端 worktree | F:/sdu-ticket-system/.wt/server/integration（git worktree，分支 feat/net-tool-service，HEAD c201ee7） |
| 基线 | server origin/main @ c201ee7（与 architecture-delta §4 一致） |
| 主仓库（未做任何 git 操作，仅只读列目录） | F:/SDU-Ticket-System/sdu-ticket-system |
| 参考文档 | scanner repo docs/architecture.md v1.2 §8.3/§9/§10/§16、docs/step1/architecture-delta.md、docs/step1/tasks.md |
| 交付物 | 本文件（唯一写入文件） |

> 纪律声明：本轮未修改服务端任何文件、未 git add/commit、未切换分支、未 push、未安装/升级工具；
> 仅执行了两条只读验证命令（Alembic head 查询、pytest tests/test_schema.py），执行后 git status --porcelain 为空。
> 主仓库只做了目录列表读取，未执行任何 git 命令。

---

## 0. 结论摘要（TL;DR）

1. **迁移链 head = 0013，`0014_net_tool` 可用**：`ticket/migrations/versions/` 现有 0001–0013 共 13 个迁移，线性链无分支，Alembic 查询结果 heads=[0013]；主仓库同样只到 0013（只读目录确认）。新迁移文件命名为 `0014_net_tool.py`，`revision = "0014"`，`down_revision = "0013"`。
2. **迁移执行入口是应用启动自动升级**：`create_app()` 在 app context 内调用 `ticket.schema.upgrade()`（ticket/__init__.py:53-59），内部 `flask_migrate.upgrade(directory=MIGRATIONS_DIR)`（ticket/schema.py:46-54），成功后 `PRAGMA journal_mode=WAL`；手动入口为 `FLASK_APP=wsgi flask db upgrade`。
3. **测试建库走两条不同路径**：普通用例 `db.drop_all(); db.create_all()`（tests/support.py:39-61，不跑 Alembic）；`tests/test_schema.py` 空库跑 `upgrade()` 并 `compare_metadata` 比对模型（tests/test_schema.py:37-45）。因此新增表必须**同时**改模型与迁移，否则 test_migrations_match_models 必挂。
4. **CSRF 是全局开启且仓库内零豁免**：`csrf.init_app(app)`（ticket/__init__.py:42），没有任何 `csrf.exempt` 先例；API-06/07/08/09 由桌面/安卓客户端携带 Bearer 令牌调用，必须逐视图 `csrf.exempt`，否则 400（且默认返回 HTML 而非 JSON 错误码）。
5. **路由多前缀无需拆蓝图**：仓库已有「无 url_prefix 蓝图 + 绝对路径」先例（main.py 的 `/api/pulse`、`/sw.js`，ticket/blueprints/main.py:51,262-306），新 net_tool 蓝图可在同一蓝图内定义 `/net-tool`、`/api/net-tool`、`/tickets/<id>/net-tool`、`/admin/net-tool` 四族路径。
6. **D42 分析器必须新增，且要「兼容现有模板的 sections 结构」**：现有 `ticket_diag_views()` 对所有报告无条件调用 `analyze_web_payload()`（diag_report.py:159-184），而 `_detail_diag_*.html` 深度依赖 sections.network/perf/targets/client/overview/logs（_detail_diag_dialog.html:38-146）；probe 报告若直接入库，值班员面板会解析错。net_tool_analyzer 应输出与 web 兼容的 sections 键（或 T10 按 source 分支模板），并复用 `build_staff_insights()`（diag_insights.py:190-199）。
7. **2MB/64KB 分流位置**：现有 web-report 上限 64KB 在 diag 蓝图内实现（diag.py:30-59,127-129，加蓝图级 1MB 兜底 diag.py:68-74）；probe 路径需新写 2MB 流式读取（不得复用 diag 蓝图实现），且全局 413 处理器返回 HTML（web.py:125-127），API 需自行返回 JSON 413。
8. **限流统一走 `ratelimit.allow()`**：它是进程内滑动窗口（ratelimit.py:30-48），conftest 的 autouse fixture 只重置 `ticket.services.ratelimit.reset()`（tests/conftest.py:89-95）；若像旧 diag_report 那样自建 defaultdict，测试间会互相污染。
9. **测试环境 Windows 特有硬约束**：`ticket/schema.py:13` 顶层 `import fcntl`，Windows venv 无该模块（已实测 ModuleNotFoundError），必须设 `PYTHONPATH=F:/SDU-Ticket-System/step0/compat` 才能创建 app 跑 pytest；worktree 下 `scripts/test_chain.py` 的 WORKSPACE 推导为 .wt/server（找不到 step0/compat），依赖继承的外部 PYTHONPATH。
10. **模板/前端有 4 道自动门禁**：代码行数上限（py 400 / 模板 300 / js、css 300，test_code_limits.py:10-18）、用到的 md-* 组件必须已打包（test_frontend_assets.py:18-25、frontend/mwc-entry.js）、模板图标必须在裁剪字体里（test_icons.py:28-35，需跑 scripts/subset_icons.py）、工单详情查询预算 42 条且不得随数据增长（test_query_budget.py:39-67）。

---

## 1. 仓库与工作区事实

- 服务端仓库结构：`ticket/`（应用包）、`tests/`、`scripts/`、`frontend/`（M3 组件打包入口）、`docs/`、`wsgi.py`、`gunicorn.conf.py`、`requirements*.txt`。`ticket/` 下核心目录：`blueprints/`、`models/`、`services/`、`migrations/`、`templates/`、`static/`、`seed/`；根级模块：`config.py`、`extensions.py`、`schema.py`、`security.py`、`permissions.py`、`navigation.py`、`web.py`、`release.py`、`settings.py`。
- 服务端代码中目前**没有任何** net_tool/net-tool 相关实现（全仓 grep `net_tool|net-tool` 仅命中 models/help.py:140 的 `source` 默认值 "probe"）。
- `instance/`（数据库、附件、审计日志、备份、密钥）整体被 gitignore（.gitignore:8）；通用安装包建议放 `instance/net-tool/releases/` 也不会入库。
- 运行环境（evidence/step1/env-check.txt:90-93）：server venv Python 3.13.12、pytest 9.2.0；venv 实际落点在主仓库 `F:/SDU-Ticket-System/sdu-ticket-system/.venv`（worktree 内没有 .venv，实测该 venv 可直接在 worktree 执行）。
- 依赖（requirements.txt:202-206, 459-464, 463+）：alembic 1.20.1；cryptography 51.0.1（pywebpush 的传递依赖）已在 venv 中，Ed25519 不需要新增依赖（实测可 import）。

---

## 2. Alembic 迁移链（回答 D37）

### 2.1 目录与链

- 迁移目录：`ticket/migrations/versions/`；Alembic 配置 `ticket/migrations/alembic.ini`（file_template=`%(rev)s_%(slug)s`，并注明「生成后把文件名改成序号_英文说明.py、revision 改成序号」，alembic.ini:1-4）；`env.py` 用 `render_as_batch=True, compare_type=True`（migrations/env.py:11-16）。
- 现有迁移（链线性）：

| revision | 文件 | 内容 |
|---|---|---|
| 0001 | 0001_baseline.py | 基线全表（幂等建表/索引） |
| 0002 | 0002_user_permissions.py | users.permissions |
| 0003 | 0003_staff_campuses_and_settings.py | user_campuses、值班联系方式 |
| 0004 | 0004_responsible_campuses.py | 补负责校区数据 |
| 0005 | 0005_tickets_status_campus_index.py | tickets 状态+校区索引 |
| 0006 | 0006_ticket_log_events.py | ticket_logs 队列/受理校区 |
| 0007 | 0007_network_incidents.py | incidents/公告关联/进展通知 |
| 0008 | 0008_incident_lifecycle.py | incidents 生命周期列 |
| 0009 | 0009_building_directory.py | buildings/building_names |
| 0010 | 0010_incident_guide_nodes.py | incident_guide_nodes |
| 0011 | 0011_diagnostic_reports.py | diagnostic_reports |
| 0012 | 0012_diagnostic_report_campus.py | diagnostic_reports.campus_id |
| 0013 | 0013_announcement_image_owner.py | announcement_images 归属列（当前 head） |

- 实证（只读命令，均已执行）：
  - `ScriptDirectory(MIGRATIONS_DIR)`：`heads=[0013]`、`head=0013`、共 13 个 revision。
  - `pytest tests/test_schema.py -q`：`4 passed`（含 migrations_match_models / legacy / 0007 / 0004 四个用例）。
  - 主仓库 `sdu-ticket-system/ticket/migrations/versions/` 只读目录列表同样到 0013（未在其上做任何 git 操作）。

### 2.2 编号结论（D37）

**`0014_net_tool` 可用，本次迁移固定为 0014，不要顺延到 0015+。**

- 文件名：`ticket/migrations/versions/0014_net_tool.py`
- 头部：`revision = "0014"`、`down_revision = "0013"`、`branch_labels = None`、`depends_on = None`
- 若实施期间有其它分支先合入新迁移，按仓库实际链重新排序（D37 原意）；但在当前基线 c201ee7 上没有占用。

### 2.3 迁移执行方式（生产/开发/测试）

- **生产/开发启动**：`create_app()` → `ticket.schema.upgrade()`（ticket/__init__.py:53-59）→ 文件锁 `instance/.schema-upgrade.lock`（fcntl，schema.py:33-43）→ `_upgrade()`（schema.py:46-54）→ `flask_migrate.upgrade(directory=MIGRATIONS_DIR)`。随后 `PRAGMA journal_mode=WAL`（schema.py:53，SQLite 读写并发）。
- **手动**：`FLASK_APP=wsgi flask db upgrade`；生成迁移 `FLASK_APP=wsgi flask db migrate -m "说明"`，生成后必须人工改为序号命名（docs/开发指南.md:122-135、schema.py:3-5）。
- **旧库兼容路径**：无 alembic_version 的旧库先 `_legacy_patch()`（schema.py:57-109）再跑基线；本次迁移只需产出现代迁移即可，不要往 `_legacy_patch` 里加逻辑（schema.py:60 明确「以后不再增加内容」）。
- **部署探针**：`/readyz` 会比对数据库当前 head 与 ScriptDirectory heads（ticket/release.py:18-36），新迁移合入后部署探针自然要求库升级到 0014。
- **测试**：普通用例不跑迁移，`reset_db()` 用 `db.drop_all(); db.create_all(); seed_base_data()`（tests/support.py:39-61）；只有 `tests/test_schema.py` 会在空库上跑真实迁移并 `compare_metadata`（tests/test_schema.py:19-45）。

### 2.4 本次迁移内容（按 architecture §10.1/§10.2）

- `diagnostic_reports` 加两列（均 NULL，历史数据保持 NULL）：`tool_version VARCHAR(32)`、`schema_version SMALLINT`（architecture.md:879-892）。
- 新建 7 张表：`net_tool_import_codes`、`net_tool_config_issues`、`net_tool_uploads`、`net_tool_releases`、`net_tool_downloads`、`net_tool_logs`、`net_tool_settings`（architecture.md:894-936；任务书表格与本清单一致）。
- 注意 architecture §9.8 提到的 `net_tool_networks`/`net_tool_targets`/`net_tool_dns_presets` 与 §10.2 的 `net_tool_settings`(key/value JSON) 存在表述不一致；Step 1 任务只要求 7 张表，**建议全部配置项按 §10.2 落 `net_tool_settings`（key/value JSON）**，不要额外建表（需 lead 确认）。
- `ap_fingerprints` 在 §10.2 出现但不在本任务清单内，Step 1 不建（建议在报告/任务卡里显式标注 out-of-scope）。
- 迁移写法约定（从 0012/0013 反推）：
  - 加列/建索引用 `with op.batch_alter_table("表") as batch:` + `batch.add_column(...)` + `batch.create_index(...)`（0012:9-15、0013:10-18）；
  - 新加外键必须显式命名 `name="fk_<表>_<列>"`（0012:11-12、0013:11-14、0006:12-19），否则 SQLite batch 重命名后与模型元数据对不上，test_migrations_match_models 会报差异；
  - 索引名必须与模型 `db.Index("ix_...")` 完全一致（模型侧写法见 ticket/models/ticket.py:27-34、system.py:15-19）。

---

## 3. 模型层

### 3.1 基类、时间戳、命名、索引约定

- 基类：`ModelBase`（运行时 = `ticket.extensions.db.Model`；类型检查时用 flask_sqlalchemy Model 子类，models/base.py:1-18）。
- 时间：统一 `china_now()` 返回**北京时间的 naive datetime**（models/base.py:21-23）；不要引入 aware datetime，否则与列中 naive 值比较会 TypeError。令牌/配置里的 ISO8601（arch §8.3 `+08:00`）在服务层转换，不与 DB 列直接混用。
- 主键：整数自增 `db.Column(db.Integer, primary_key=True)`；每表 `__tablename__`；关系用 `cast(Any, db.relationship(...))`（mypy strict 要求，见 models/help.py:22,42-43）。
- 索引：在表内 `db.Column(..., index=True)` 或 `__table_args__ = (db.Index("ix_...", ...),)`；复合索引命名 `ix_<表>_<列组合>`。
- 外键：`db.ForeignKey("表.id", name="fk_...")` 只在 SQLite batch 场景需要显式 name；新表在 create_table 时 FK 可直接写。
- 新模型文件建议 `ticket/models/net_tool.py`（或 net_tool_*.py），并**必须**在 `ticket/models/__init__.py` 导出并加入 `__all__`（models/__init__.py:1-62）；`ticket/models/__init__.py` 是 T05 独占写范围。

### 3.2 `DiagnosticReport`（ticket/models/help.py:134-153）

| 字段 | 定义 | 说明/证据 |
|---|---|---|
| id | Integer PK | help.py:138 |
| code | String(16), unique, index, not null | help.py:139；短码形如 DIAG-XXXXXX |
| source | String(24), not null, default "probe" | help.py:140；现有代码写入 "web"（diag_report.py:67），测试也造过 "probe"（test_security_tickets_diag.py:208）。**无枚举约束**，probe 路径直接写 "probe" 即可 |
| ticket_id | FK tickets.id, nullable, index | help.py:141；API-07 上传时直接绑定，绑定后不随 24h 清理（cleanup 只删 ticket_id IS NULL，diag_report.py:50-55） |
| user_id | FK users.id, nullable | help.py:142 |
| campus_id | FK campuses.id（显式 fk 名）, nullable, index | help.py:144-145；未绑定报告按创建时校区鉴权 |
| verdict_level | String(8), default "ok" | help.py:146 |
| summary | String(300), default "" | help.py:147 |
| issues_json | Text, default "[]" | help.py:148 |
| payload_json | Text, default "{}" | help.py:149；**模型层无大小校验** |
| created_at | DateTime, default china_now, index | help.py:150 |
| expires_at | DateTime, not null, index | help.py:151 |
| ticket 关系 | relationship + backref "diag_reports" | help.py:153 |

- **上限校验位置**：不在模型/迁移，而在 HTTP 蓝图层——web-report 上限 `WEB_REPORT_MAX_BYTES = 64*1024`、蓝图级 POST 兜底 `DIAG_POST_MAX_BYTES = 1MB`（ticket/blueprints/diag.py:30-32,68-74），流式读取 `_read_body(limit)`（diag.py:41-59）。DB 列是 Text，能存 2MB，但没有长度约束。
- **短码生成**：`_CODE_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"`（32 字符，去掉 I/O/0/1，约 30 bit），`generate_code()` 生成 `DIAG-` + 6 位并查重（diag_report.py:17,40-47）；碰撞兜底 `secrets.token_hex(4)`。**注意：导入码（API-04）要求 ≥50 bit（arch §9.3），不能复用这个 6 位短码生成器**，需另写 10 位 base32（示例 K7F3Q2M9XZ）并只存 sha256。
- 报告视图/鉴权可复用：`can_read_report()`（diag_report.py:116-133，已绑定走 workflow.can_view、未绑定 owner/校区/super admin）、`report_brief()`（136-149）、`attach_to_ticket()`（152-157）、`cleanup_expired()`（50-55）、`normalize_code()`（82-86）。
- **已知缺陷/改造点**：`ticket_diag_views()` 对所有 source 都调用 `analyze_web_payload()`（diag_report.py:159-184），probe payload schema 不同会被误解析；T08/T10 必须按 source 分流（详见 §5.4 与风险 R5）。

### 3.3 users / tickets 关键字段与关系

- `User`（models/user.py:26-158）：`username`(unique, CAS 学号)、`name`、`role`（user/operator/campus_admin/super_admin，user.py:8-16）、`campus_id`（本人所在校区）、`responsible_campuses`（多对多 user_campuses，user.py:19-23,54）、`permissions`（逗号分隔，user.py:50）、`active`、`created_at`；判定属性 `is_staff`（82-84）、`is_admin`（87-89）、`is_super_admin`（110-113）、`can(perm)`（91-98）、`campus_ids`（116-120）、`scope_campus_ids`（123-125）、`can_access_campus(id)`（146-148）、`campus_filter(column)`（142-144）。**判权一律用这些方法，不比较角色字符串**（user.py:7 注释）。
- `Ticket`（models/ticket.py:25-69）：`ticket_no` unique、`title`、`campus_id`、`category_id`、`building_id`、`location`、`area`、`description`、`status`（new/in_progress/pending_confirm/resolved/cancelled/closed，ticket.py:8-22）、`creator_id`、`assignee_id`、时间列；关系 creator/assignee/logs/attachments。
- 终态集合：`workflow.FINAL_STATUSES = (resolved, cancelled, closed)`、`OPEN_STATUSES`（workflow.py:62-63）；API-04/05/07 判断「工单已结束」用 `FINAL_STATUSES`，不要自己拼字符串。
- `Attachment`/`TicketLog`（models/ticket.py:72-115）与本任务关系：报告不入附件表；如需在时间线提示可写 TicketLog（可选，需 lead 决定是否加「上传诊断报告」操作类型，workflow.ACTION_LABELS 在 workflow.py:46-60）。

### 3.4 新增表建模要点（写进 T05 的验收）

- `net_tool_import_codes`：`code_hash CHAR(64) unique index`（只存 sha256，不存明文）、`ticket_id` FK index、`created_by` FK users、`jti VARCHAR(64) unique`、`expires_at` index、`used_at`/`used_ip` 可空、`created_at`（arch §10.2:896-908）。
- `net_tool_config_issues`：ticket_id FK index、config_id VARCHAR(64) index、kid VARCHAR(16)、mode（code|offline）、created_by 可空、expires_at、ip、created_at（arch:910-922）。
- `net_tool_uploads`：ticket_id、report_id、token_jti、report_hash、platform、tool_version、ip、bytes、status（ok/rejected/duplicate）、error、created_at（arch:924）；**建议对 (token_jti, report_hash) 加唯一约束或以唯一索引兜住幂等并发**（D39 限次/幂等靠该表计数）。
- `net_tool_releases`：version/platform/arch/variant/filename/sha256/size_bytes/min_supported/notes/active/created_at（arch:926）。
- `net_tool_downloads`：version/platform/variant/ip/bytes/sha256/created_at（arch:928；不关联工单）。
- `net_tool_logs`：ticket_id 可空、platform/tool_version/kind/stage/code/message(≤2048)/ip/created_at（arch:930）。
- `net_tool_settings`：key/value（value 存 JSON 文本），**不要复用 `settings` 表**：Setting.value 是 String(256)（models/system.py:123-128），装不下 JSON 配置。
- 密钥不入库：`NET_TOOL_CONFIG_SIGNING_KEY`（Ed25519 私钥）、`NET_TOOL_TOKEN_KEY`（HMAC）只走环境变量/受保护文件（arch:936）。

---

## 4. 蓝图、路由注册与请求处理

### 4.1 `create_app()` 装配顺序（ticket/__init__.py:19-61）

```
19  config.from_object(Config)          # 配置在类定义时已读取环境变量
20  Flask(..., instance_path=abs(INSTANCE_DIR))
32-36 ProxyFix(TRUSTED_PROXIES)
38  makedirs(UPLOAD_DIR)
40  db.init_app(app)
41  Migrate(app, db, directory=MIGRATIONS_DIR)
42  csrf.init_app(app)
43-45 web.init_compress / init_response_headers / init_static_versions
47  _register_blueprints(app)          # 在这里注册新蓝图
48  init_readiness(app)                # /readyz
49-51 web.init_template_helpers / init_request_hooks / init_error_handlers
53-59 app_context: schema.upgrade() + sqlite 连接事件
```

- 蓝图注册点：`_register_blueprints()`（ticket/__init__.py:64-80）逐个 `app.register_blueprint(...)`；**文件由主 agent 独占**（tasks.md:54 共享文件清单里只列了 `ticket/__init__.py`）。
- 请求钩子（web.py:86-105）：`_load_user` 每请求把用户挂到 `g.user`（security.py:15-33）；`_require_complete_profile` 对「资料不全的已登录用户」重定向到完善资料页，`PROFILE_EXEMPT` 白名单（web.py:92-97）**不包含任何新端点**——公开/token API 匿名调用不受影响，但已登录且资料不全的用户调 API 会收到 302 HTML 而不是 JSON（风险 R7）。
- 模板全局：`timedelta`、`icon_font_url`、`nav_unread`、`rating_enabled`、`get_setting`、`section_nav`、`backoffice_link`、`STAFF_SECTION`（web.py:69-83、navigation.py:95-98）。

### 4.2 蓝图路径策略（不冲突结论）

- 仓库已有「蓝图不设 url_prefix、路由写绝对路径」的先例：`main.bp = Blueprint("main", __name__)`，路由 `/`、`/tools`、`/api/pulse`、`/sw.js`（ticket/blueprints/main.py:51,54,62,262,300）。
- 因此单个 `net_tool` 蓝图可同时挂：`/net-tool`（API-01）、`/net-tool/download/<platform>/<variant>`（API-02）、`/tickets/<int:ticket_id>/net-tool...`（API-03/04/05）、`/api/net-tool/...`（API-06/07/08/09）、`/net-tool/upload`（API-10）、`/admin/net-tool...`（API-11/12）。只需保证 endpoint 名唯一。
- 若走 `/tickets/<id>/net-tool` 绝对路径路由，可直接 `from ticket.services.ticket_queries import get_ticket`（ticket_queries.py:29）+ `from ticket.services.workflow import can_view`（workflow.py:73-75）替代 `tickets.check_view`（tickets/__init__.py:11-16），避免改共享文件；`check_view` 本身在 tickets 蓝图包内，T07 写范围未包含。
- **建议拆成多个蓝图/模块降低串行瓶颈**（see §10）：`net_tool_public.py`（01/02/08/09）、`net_tool_ticket.py`（03/04/05）、`net_tool_api.py`（06/07，免 CSRF）、`net_tool_admin.py`（11/12）、`net_tool_upload.py`（10）。tasks.md 现行「蓝图文件串行」会让 T07→T08→T09→T10 全程排队。

### 4.3 CSRF（关键）

- 全局启用：`csrf = CSRFProtect()`（ticket/extensions.py:7-8）+ `csrf.init_app(app)`（__init__.py:42）；全仓无 `csrf.exempt`、无 `WTF_CSRF_*` 配置、无 CSRFError 处理器。
- 模板侧：`base.html:6` 只在 `g.user` 时输出 `<meta name="csrf-token">`，`base.html:57` 的退出表单、`macros.html:3-5` 的 `ui.csrf()` 都是隐藏 input；JS 统一 `X-CSRFToken` 头（static/js/lib.js:3,30-37）。
- 测试侧：`client` fixture 把 `WTF_CSRF_ENABLED` 置 False（tests/conftest.py:119-123），所以 component/integration 测试**不会**覆盖 CSRF；只有浏览器 e2e 走真实 token。
- 结论：API-06/07/08/09（客户端/工具调用）必须 `csrf.exempt(view)`（装饰在视图函数上，可混在同一蓝图内，不需要整蓝图豁免）；API-03/04/05/10/11 保留 CSRF。默认 CSRF 失败是 Flask-WTF 的 HTML 400，若要保持 JSON 错误码需注册 CSRFError 处理器（web.py 由主 agent 改）。

### 4.4 错误处理与响应头

- 全局错误页：403/404/413/500 都渲染 `error.html`（web.py:107-127）——**对 API 不友好**；500 会先 `db.session.rollback()`（web.py:119）。
- 安全头/CSP：`web.py:18-27` 的 CSP `connect-src` 是固定白名单（self + 10.1.2.224 + css.sdu.edu.cn:8800 + test/www/pass.sdu.edu.cn + baidu）；若公开页 JS 要探测更多外部主机需改 web.py（主 agent 文件）。
- 静态资源缓存：`init_static_versions()` 用 mtime 生成 `?v=`（web.py:52-66）；带 v 的资源 immutable 一年、`/static/js/` 模块 no-cache（web.py:40-46）。
- 干净 JSON 约定（照抄 diag.py）：统一 `jsonify(ok=False, error="...")` + 指定状态码；读取类响应加 `Cache-Control: no-store`（diag.py:91,176）；越权统一 404 防预言机（diag.py:160-163,174）。

### 4.5 `diag.py` 现有 API 风格（新 API 的模板）

- 蓝图：`bp = Blueprint("diag", __name__, url_prefix="/help/diag")`，全部接口 `@login_required`（模块 docstring 明说受登录与 CSRF 保护，diag.py:1,28）。
- 体积：`_read_body(limit)` 流式读、超限 `_drain_stream()` 丢弃并返回 None（diag.py:35-59）；`@bp.before_request _limit_post_body` 声明 Content-Length > 1MB 直接 `jsonify(ok=False,error="payload_too_large"), 413`（diag.py:68-74）。
- 限流：`_read_rate_limited()` 用 `ratelimit.allow(f"diag:read:u:{g.user.id}", config["DIAG_READ_MAX"], config["DIAG_READ_WINDOW"])`（diag.py:62-65）；保存报告用 diag_report 自己的滑动窗口（diag.py:125, diag_report.py:24-37）。
- 返回：`/help/diag/ping` 返回 `ok/server_ts/network/ip_version/masked_ip/is_campus/protocol` + no-store（diag.py:77-92）；`/web-report` 返回 `ok/code/verdict_level/summary/issues/mode_label/is_campus/is_mobile/create_url`（diag.py:121-152）；`report/<code>` 403/404 规则（diag.py:155-164）；`report/<code>/raw` 仅 staff，支持 `?download=1` Content-Disposition（diag.py:167-179）。
- 新建 net_tool API 建议沿用：`ok` 布尔 + `error` 字符串机读码（arch §9.10 错误码表）、`Cache-Control: no-store`、统一 404。

---

## 5. 可复用服务与签名

### 5.1 `ticket/services/ratelimit.py`（推荐统一使用）

```python
allow(key: str, limit: int, window: float) -> bool   # ratelimit.py:30-48；limit<=0 恒 False；超限返回 False
reset() -> None                                      # ratelimit.py:51-54；测试用
```

- 进程内 LRU 滑动窗口，MAX_KEYS=20000（ratelimit.py:13-16）；注释明确「多 worker 时约为阈值×worker 数，只做防脚本放大」（ratelimit.py:5-7）；gunicorn workers 默认 2（gunicorn.conf.py:10）。
- conftest 有 autouse fixture 每用例 `ratelimit.reset()`（tests/conftest.py:89-95），**新代码务必用它**；旧 diag 自建 `_UPLOAD_HITS`/`_speed_hits` 需测试手工 clear（如 test_diag.py:187,201,222,230）。
- 配置项模式：`Config` 里成对定义 `XXX_WINDOW`/`XXX_MAX`（config.py:118-133 例：DIAG_READ_WINDOW/MAX、PUSH_TEST_*）。net_tool 建议新增：`NT_DOWNLOAD_*`（60/IP/h）、`NT_IMPORT_*`（30/IP/h）、`NT_REPORT_*`（5/token、10/ticket/天、60/IP/h）、`NT_VERSION_*`、`NT_LOG_*`、`NT_WEB_UPLOAD_*`（5/人/h）。每日/每工单配额建议用数据库计数（跨 worker 准确），短窗口用 ratelimit。

### 5.2 `ticket/services/audit.py`

```python
audit(event: str, detail: str = "", target: tuple[str, Any] | None = None) -> None   # audit.py:51-63
event_group(event: str) -> str                                                     # audit.py:44-48
```

- 同时写 `audit.log`（JSON Lines，import 时按 `Config.AUDIT_LOG` 打开，audit.py:22-27）与 `audit_logs` 表；**随调用方 session 一起 commit**，失败回滚不留记录（audit.py:5-6）。
- `target_type` 列 String(16)（models/system.py:172）→ 用短名如 `net_tool`；事件名会按 EVENT_GROUPS 归类（audit.py:30-41），新事件若想进「系统设置」组，名字里带「系统设置」。
- 注意：detail 不得包含令牌、导入码明文、私钥。

### 5.3 `diag_analyzer` / `diag_insights`（D42 复用面）

```python
analyze_web_payload(payload: Any) -> dict   # diag_analyzer.py:329-388
#   返回 {verdict_level: "ok|warn|bad", mode_code, mode_label, summary, issues, sections, insights}
#   sections = {overview, network, targets, perf, client, campus, logs}
build_staff_insights(verdict_level, mode_code, sections, issues) -> dict   # diag_insights.py:190-199
#   返回 {headline_icon, headline, narrative, feature_tags, staff_actions}；依赖 sections.network/perf/client/targets
```

- `_issue()` 结构 `{code, level: ok|info|warn|bad, title, detail, advice}`（diag_analyzer.py:47-48），`verdict_level` 取 bad>warn>ok（diag_analyzer.py:348-349）。
- 可复用的纯逻辑/工具：`_num`/`_int_num`（过滤 NaN/inf，diag_analyzer.py:31-44）、`_format_device_desc`（199-209）、`_build_summary`（212-228）。
- `analyze_campus_tools(data, issues)` 依赖网页侧 campus 数据（diag_campus.py:18），probe 报告没有对应字段，可传空 dict。
- **D42 落地建议**：新建 `ticket/services/net_tool_analyzer.py`，输入 probe schema（arch §10.3），输出与上面**同键的 sections + insights**（network 用 probe 的 adapters/proxy/dns 映射、targets 用 precheck steps、perf 用 perf.targets、client 用 system.device/os），然后调用 `build_staff_insights` 复用标签/文案；这样现有 `_detail_diag_staff.html`/`_detail_diag_dialog.html` 可直接渲染 probe 报告，只需 T10 在 `ticket_diag_views` 里按 `source` 选择分析器。文件行数上限 400，diag_analyzer 已 388 行，必须独立新文件。

### 5.4 `ticket/services/diag_report.py`（短码/鉴权/绑定/视图）

```python
generate_code() -> str                          # 40-47
cleanup_expired() -> None                       # 50-55  (只删未绑定且过期)
create_web_report(payload, user) -> (DiagnosticReport, analysis)   # 58-79 (写 source="web")
normalize_code(raw) -> str                      # 82-86
find_attachable(code, user=None) -> DiagnosticReport | None        # 89-113
can_read_report(report, user) -> bool           # 116-133
report_brief(report) -> dict                    # 136-149
attach_to_ticket(report, ticket, user) -> None  # 152-157
ticket_diag_views(ticket_id) -> list[dict]      # 159-184 (1 条固定 SQL；对所有 source 调 analyze_web_payload)
```

- API-07 上传可直接复用 `generate_code/cleanup_expired`，写 `DiagnosticReport(source="probe", ticket_id=..., tool_version=..., schema_version=..., payload_json=...)`；`expires_at` 仍要填（绑定后不会被 cleanup 删除）。
- 读取侧复用 `can_read_report`（已绑定 → workflow.can_view；未绑定 → owner/校区/super admin），`/help/diag/report/<code>/raw` 已能下 probe 报告；API-12 列表可基于 `DiagnosticReport` + `ticket_id/campus_id` join tickets 过滤。
- **必须改的点**：`ticket_diag_views` 按 source 分流（probe → net_tool_analyzer），否则值班员面板把 probe 当 web 解析（风险 R5）；该函数在 diag_report.py（不在 T08/T10 现行写范围，需修正，see §10）。

### 5.5 `ticket/services/diag.py`（请求元信息，可复用）

```python
request_network_meta(req, client_ip_fn=None) -> dict   # diag.py:104-128
#   network/ip_version/client_ip/masked_ip/remote_addr/is_campus/protocol/scheme/host/via/xff/xff_hops/...
classify_client_ip(raw) -> (network, ip_version, masked_ip)   # 88-101
speed_payload(kb) -> memoryview / speed_rate_limited(key) / UPLOAD_SPEED_MAX_BYTES   # 23-72
```

- API-10 网页兜底上传可用 `request_network_meta(request, client_ip_fn=client_ip)` 把服务端视角写入 probe payload 的 server 段（与 web-report 做法一致，diag.py:139）。
- `client_ip()` 只读 `request.remote_addr`，不信任 XFF（security.py:143-150）；TRUSTED_PROXIES 由 ProxyFix 处理（__init__.py:32-36）。限流键用 `client_ip()`。

### 5.6 `ticket/services/uploads.py`（图片专用，JSON 上传不复用）

- 魔数表 `IMAGE_MAGIC`（JPEG/PNG/GIF/WEBP，uploads.py:24-29）、`sniff_image_ext(head)`（36-42）、`save_image(file, subdir)` 64KB 分块 + `MAX_IMAGE_SIZE`（10MB）+ 写盘 + 失败清理（49-87）、`remove_upload` 事务提交后删（90-109）。
- 报告 JSON 不是图片：**不要**用 save_image；API-10 只接受 JSON 内容并按 `json.loads` 解析（arch §9.7），不信任扩展名。通用安装包是预置静态文件，不需要上传接口。

### 5.7 `ticket/config.py`（配置读取方式）

- 全部配置是 `class Config:` 的类属性 = `os.environ.get(NAME, default)`，**在 import 时求值一次**（config.py:51-136）。新增 `NET_TOOL_*` 必须加在这里（或明确在 service 内直接读 os.environ，但不合项目约定），并且要同步 `.env.example`（.env.example:1-62 的注释风格）与 `tests/_isolated_env.py`。
- 建议新增（命名可按 lead 统一）：`NET_TOOL_CONFIG_SIGNING_KEY`（Ed25519 私钥，base64/PEM 待 T03/T04 定）、`NET_TOOL_SIGNING_KID`（默认 "2026-12"）、`NET_TOOL_TOKEN_KEY`（HMAC 密钥）、`NET_TOOL_CONFIG_TTL_HOURS`（默认 7 天）、`NET_TOOL_IMPORT_CODE_TTL_MINUTES`、`NET_TOOL_RELEASES_DIR`（默认 `INSTANCE_DIR/net-tool/releases`）、`NET_TOOL_DEFAULT_BASE_URL`（服务端版本接口回给客户端的默认地址，正式 https、测试可 loopback）、报告上限 `NET_TOOL_REPORT_MAX_BYTES=2*1024*1024`。
- 现有弱相关项：`SECRET_KEY`（_load_secret_key 持久化到 instance/.secret_key，config.py:30-40）、`UPLOAD_DIR`/`MAX_CONTENT_LENGTH=100MB`/`MAX_IMAGE_SIZE`（76-81）、限流窗口 118-136。
- 密钥缺失时的行为建议：API-05/06/07 返回 `503 signing_unavailable`（arch §9.10），不要 500；测试必须注入测试密钥（见 §7.2）。

### 5.8 `ticket/settings.py`（不要复用）

- `SETTINGS` 只有 3 个键：rating_enabled/read_receipts/guide_before_ticket（settings.py:13-17），`get_setting` 按请求缓存（20-26），`set_setting` 校验枚举（29-35）。net_tool 配置项多且是 JSON，**用新表 net_tool_settings**，不要塞进 settings 表（value 仅 256 字符，models/system.py:127）。

---

## 6. 权限与可见性

- 装饰器（ticket/security.py:38-59）：`require(allowed)` 工厂；`login_required`、`staff_required`（值班员及以上）、`admin_required`（仅系统管理员）、`permission_required(*perms)`（任一权限点）。未登录重定向到 CAS 登录（security.py:43-44），不是 JSON 401 —— token API 不要用这些装饰器。
- 工单可见性：`workflow.can_view(ticket, user)`：提交人本人 或（工作人员且能访问该校区）（workflow.py:73-75）；不能查看统一 404（tickets/__init__.py:11-16 用 abort(404)；diag 报告也统一 404 防预言机）。
- 校区范围：`can_access_campus`（user.py:146-148）、`campus_filter(column)`（142-144）、`scope_campus_ids`（123-125）；系统管理员 None=不限。
- API-04/05 规则：登录 + 工单可见性 + 工单非终态（arch §9.3）；API-04 额外限流 10/人/h、20/工单/天。
- API-10：提交人只能绑定自己的工单；工作人员可绑本校区；系统管理员不限（arch §9.7）——用 `can_view` + 终态判断即可，不必新权限点。
- API-11：`admin_required`（系统管理员）；API-12：工作人员按校区只读（D43），建议 `staff_required` + `campus_filter`，不要用 admin_required；是否新增权限点（如 net_tool）由 lead 决定（新增权限点要改 permissions.py + 后台上线——目前 permission_required 仅 12 个点，permissions.py:17-30）。
- 导航（ticket/navigation.py）：admin 导航项 `admin_nav()`（36-58，按权限点/None 过滤）；值班工作台 `staff_nav()`（71-85）；`section_nav()` 按 endpoint 前缀选择（88-92）。**新增后台页面需要在这里加导航项**，否则页面无入口；该文件不在 T09 现行写范围（见 §10）。

---

## 7. 测试基建

### 7.1 pytest fixtures（tests/conftest.py）

| fixture | 作用 | 证据 |
|---|---|---|
| `app`（session） | `create_app()` + `TESTING=True, DEV_LOGIN=True, READY_TOKEN=test-ready-token`，套 reset 守卫 | conftest.py:81-86 |
| `_reset_rate_limits`（autouse） | 每用例 `ticket.services.ratelimit.reset()` | 89-95 |
| `ids`（autouse） | 每用例 `reset_db()` 重建库并预置 8 个标准账号；返回 {学号: id} | 97-116；support.py:27-36 |
| `client` | Flask test_client，**临时关闭 WTF_CSRF_ENABLED** | 119-123 |
| `live_server`/`base_url` | 后台线程真实 HTTP 服务（127.0.0.1 随机端口） | 126-135；support.py:112-127 |
| `page`（e2e） | Playwright 页面，收集 JS 异常；使用浏览器 fixture 的用例会被自动加 e2e marker | 158-164,74-79 |

- 标准账号（support.py:27-36）：U001/U002（ZX 学生）、U101（QD 学生）、S001/S002（ZX 值班员）、S101（QD 值班员）、A001（ZX 校区管理员）、R001（系统管理员）。
- `login(client, id)` 直接写 session[user_id]（support.py:96-101）；`make_ticket(...)` 直接入库造单（64-78）；`to_legacy_schema()` 用于旧库迁移测试（129-140）。
- 每个用例重建库是 `db.drop_all(); db.create_all()`（support.py:39-61）→ **新模型必须在 models/__init__ 导入才能在测试库中出现**；`db.create_all` 不执行 server_default/迁移里的索引命名等细节，故迁移正确性靠 test_schema。

### 7.2 测试环境隔离与密钥注入（tests/_isolated_env.py）

- 在 import app 之前设置：INSTANCE_DIR/DATABASE_URL/UPLOAD_DIR/AUDIT_LOG/BACKUP_DIR/SECRET_KEY/DEV_LOGIN_TOKEN，并 pop 掉 SMTP/DEV_LOGIN/TRUSTED_PROXIES/VAPID（_isolated_env.py:11-24）。
- **NET_TOOL 测试密钥必须加在这里**（或 conftest.app fixture 里 `app.config.update(...)`，但 Config 是 import 时求值的，推荐前者），否则所有签名/令牌用例 503/500。
- 生产密钥不落库、不进日志（arch §11.2）；证据只存指纹（tasks.md T03）。

### 7.3 如何运行（Windows 实测）

- venv：`F:/SDU-Ticket-System/sdu-ticket-system/.venv/Scripts/python.exe`（Python 3.13.12 / pytest 9.2.0，env-check.txt:90-93）。
- **必须先设 fcntl 兼容层**：`PYTHONPATH=F:/SDU-Ticket-System/step0/compat`；实测 Windows 原生 venv `import fcntl` 报 ModuleNotFoundError，而 `ticket/schema.py:13` 顶层 import，不设就直接无法 create_app。兼容层内容见 step0/compat/fcntl.py 与 sitecustomize.py（同时修 configparser 的 locale 编码问题）。
- 仅跑非浏览器：`pytest -m "not e2e"`（conftest.py:7-8 文档、README.md:119）；等价于 test_chain 的 smoke/unit/component/integration/functional 分层（scripts/test_chain.py:167-173）。
- T01 实测命令与结果：
```
PYTHONPATH=F:/SDU-Ticket-System/step0/compat; PYTHONDONTWRITEBYTECODE=1; PYTHONUTF8=1
python -m pytest tests/test_schema.py -q -p no:cacheprovider
....                                                                     [100%]
4 passed in 4.69s
```
  执行后 `git status --porcelain` 为空（未污染 worktree）。
- `scripts/test_chain.py` 的 Windows 兼容处理：`WORKSPACE = ROOT.parent`（test_chain.py:27-28），在 worktree 下 WORKSPACE 是 `.wt/server`，**找不到** `step0/compat`，因此它不会自动注入；但它的 `_env()` 只在 compat 目录存在时才改写 PYTHONPATH（test_chain.py:55-59），所以外部导出 PYTHONPATH 仍会被继承——**在 worktree 里跑 test_chain 前必须手动 export PYTHONPATH**。scripts/acceptance.py:104-108 同理。
- pytest 临时目录：test_chain 会把 TEMP/TMP/TMPDIR 指到 `.test-artifacts/tmp`（test_chain.py:50-54），避免 Windows ACL 问题。

### 7.4 标记与 e2e 自动归类

- markers 定义（pyproject.toml:34-52）：e2e/smoke/unit/component/integration/functional/regression/fuzz/chaos/external/acceptance；`addopts=["-ra","--strict-markers"]`，未知 marker 直接报错。
- 使用浏览器 fixture（page/browser/browser_type）的用例自动加 `e2e`（conftest.py:74-79），所以 `-m "not e2e"` 能可靠排除；文件尾部的 `pytestmark = [pytest.mark.component]` 不会移除该 marker（test_diag.py:364-366 就是混合文件）。
- `filterwarnings = ["error::sqlalchemy.exc.LegacyAPIWarning"]`（pyproject.toml:51-52）→ 新代码不要用 Query.get() 等过时 API。

### 7.5 与本次实现强相关、必须保持绿色的既有测试

| 测试 | 约束 | 证据 |
|---|---|---|
| tests/test_schema.py | 迁移 ↔ 模型零差异；空库 upgrade 后 head 等于 ScriptDirectory head；可重复执行 | 19-45 |
| tests/test_code_limits.py | `ticket/**/*.py`≤400 行、模板≤300、js/css≤300；EXCEPTIONS 只能减 | 10-18 |
| tests/test_frontend_assets.py | 模板/JS 里用到的 `md-*` 必须已在 frontend/mwc-entry.js 打包 | 18-25；mwc-entry.js:3-19 |
| tests/test_icons.py | 模板/JS 里写死的 material-icons 名必须在裁剪字体里 | 28-35 |
| tests/test_query_budget.py | `/tickets/{id}`（staff）≤42 条 SQL 且不随数据增长；首页/工作台等也有预算 | 39-67 |
| tests/test_static_version.py | 页面里 `/static/...` URL 必须带 `?v=`（或内容哈希字体） | 7-15 |
| tests/test_security_tickets_diag.py | 诊断报告归属/越权 404/限流/64KB 413 等安全回归 | 86-109,169-227 |
| tests/test_diag.py | 现有 web-report/short code/raw 行为不变（D37 要求 web 保持 64KB） | 171-235 |

---

## 8. 前端 / 模板

- 基础模板：`base.html`（登录/匿名都可用：匿名显示公告+登录按钮，base.html:20-70；`data-pulse` 只在 g.user 时输出，17 行；`live.js` 是模块，无 data-pulse 时不轮询，static/js/live.js:153,209）。
- 后台板块模板：`templates/_section.html`（extends base，左导航 + section_title/sub/actions/content，_section.html:1-33）；管理页模板写法：`{% extends "_section.html" %}` + `{% import "macros.html" as ui %}` + `{{ ui.csrf() }}`（admin/settings.html:1-8）。
- 工单详情：`tickets/detail.html` 通过 include 组合卡片（detail.html:73,91,94,110），T07 的 `_net_tool_card.html` 需要在这里加 include（detail.html 不在 T07 现行写范围，见 §10）。
- 样式：M3 设计令牌在 `static/css/base.css`（280 行，:root 变量 `--md-sys-color-*`，base.css:8-40）；`_stylesheets.html` 按固定顺序加载 base/components/auth-upload/status/content/help/admin/motion，再按 endpoint 追加页面样式（_stylesheets.html:1-28）——**新页面样式建议新建 `static/css/net-tool.css`（≤300 行）并在 _stylesheets.html 按 endpoint 追加**（该文件不在 T09 现行写范围）。
- M3 组件：只能使用已打包的 18 个（filled/outlined/text/filled-tonal button、outlined-text-field、outlined-select、select-option、icon-button、navigation-bar/tab、list/list-item、divider、dialog、circular-progress、checkbox、filter-chip，mwc-entry.js:3-19）；用其它 `md-*` 会让 test_frontend_assets 失败。
- 图标：新增图标名必须跑 `python scripts/subset_icons.py`（会重写 `ticket/static/fonts/material-icons-<hash>.woff2` 与 `ticket/static/css/material-icons.css`，脚本会删除旧字体文件，subset_icons.py:1-11,79-87）；否则 test_icons 失败、页面显示图标名文字。
- 静态版本：模板里一律用 `url_for("static", filename=...)`（自动加 ?v=）；不要手写 /static 路径（test_static_version.py:7-15 会扫页面）。
- `/net-tool` 公开页挂载建议：
  - **挂在新的 net_tool 蓝图（绝对路径 `/net-tool`）**，而不是 main 蓝图：main.py 已有 358 行、且 main 蓝图是首页/个人信息/通知的职责；新页面独立模板目录 `ticket/templates/net_tool/`（任务书 T09 已如此规划）。
  - 匿名可访问：不需要 `@login_required`；但 base.html 的 CSRF meta 只在 g.user 输出（base.html:6），所以匿名页若要 POST（如 API-10 前置的上传页是登录后，公开页无 POST）需显式 `{{ csrf_token() }}` 隐藏域——公开下载页是纯 GET，无此问题。
  - 若公开页需要 CSS/JS：新增 `ticket/static/css/net-tool.css`、`ticket/static/js/net-tool.js`（≤300 行），在 `_stylesheets.html` 与模板里 url_for 引入。
  - CSP `connect-src` 白名单固定（web.py:24-25）：如果页面 JS 直接 fetch 外部测速/探测目标，需要主 agent 改 web.py；纯同源 fetch 不受影响。

---

## 9. 风险清单（实现 API-01~12 最可能踩的坑）

| # | 风险 | 证据 | 缓解 |
|---|---|---|---|
| R1 | 迁移编号/链写错或与模型不同步：test_schema 的 compare_metadata 对类型/索引名/FK 名敏感，SQLite batch 加 FK 不显式命名会报差异 | migrations/env.py:11-16；0012:9-15、0013:10-18；test_schema.py:37-45 | 固定 0014_net_tool.py、revision=0014/down=0013；照 0012/0013 的 batch + 显式 fk 名/索引名；先写迁移+模型后立刻跑 `pytest tests/test_schema.py` 与 `python -m pytest -m "not e2e"` |
| R2 | CSRF 拦掉客户端 API：全局 CSRFProtect 无豁免，默认失败返回 HTML 400 | __init__.py:42；extensions.py:7-8；tests/conftest.py:119-123 | 对 API-06/07/08/09 逐视图 `csrf.exempt(view)`；必要时注册 CSRFError→JSON 处理器（主 agent 改 web.py）；测试用 `WTF_CSRF_ENABLED=False` 的 client 无法覆盖，需补一个开启 CSRF 的用例或 e2e |
| R3 | 2MB/64KB 分流放错位置：全局 MAX_CONTENT_LENGTH=100MB，413 走 HTML；web-report 64KB 不能回退 | config.py:78；diag.py:30-32,68-74；web.py:125-127 | probe 路径在 net_tool 蓝图内自带流式读取 2MB（参考 diag._read_body）+ 声明超限直接 JSON 413；web-report 保持原常量不动；补 2MB 边界/oversize/无 Content-Length 用例 |
| R4 | 限流键/存储选错：进程内 per-worker（gunicorn workers=2），旧 diag 自建桶不会被 autouse fixture 清理 | ratelimit.py:1-16,30-48；gunicorn.conf.py:10；conftest.py:89-95 | 短窗口统一 `ratelimit.allow`（key 含 user/ip/jti/ticket 维度）；每日/每工单配额用 DB 计数；测试里避免依赖具体进程内计数的残留 |
| R5 | probe 报告被 web 分析器解析：`ticket_diag_views` 无条件调 analyze_web_payload，现有模板强依赖 sections 键 | diag_report.py:159-184；_detail_diag_dialog.html:3-8,38-146；_detail_diag_staff.html:3-8 | T08 新增 net_tool_analyzer 并让 ticket_diag_views 按 source 分流；analyzer 输出与 web 同键 sections/insights，复用 build_staff_insights；给 analyzer 写纯函数单测（参考 test_diag.py:128-169） |
| R6 | SQLite 并发/写锁与导入码原子消费：读-改-写会重复兑换；WAL 只在 schema.upgrade 后设置 | schema.py:53；diag_report.py:50-55 的 delete 也走写锁 | 导入码用单条 `UPDATE ... SET used_at=... WHERE code_hash=:h AND used_at IS NULL` 看 rowcount==1；上传幂等用 (jti, report_hash) 唯一约束 + IntegrityError 兜底；事务尽量短、请求末尾一次 commit |
| R7 | 测试环境/密钥注入缺失或路径错：Config 在 import 时读 env；Windows 无 fcntl；worktree 的 test_chain 找不到 step0/compat | config.py:51-136；_isolated_env.py:11-24；schema.py:13；test_chain.py:27-28,55-59 | 测试密钥写进 tests/_isolated_env.py（import app 前）；新配置属性放 config.py；worktree 跑测试前 export PYTHONPATH=F:/SDU-Ticket-System/step0/compat；密钥缺失路径明确 503 signing_unavailable 并测试 |
| R8 | 蓝图/模板/导航接线缺口：T07 只有 blueprints/net_tool.py 与卡片模板，但注册在 __init__.py、详情页 include 在 detail.html、后台入口在 navigation.py、样式在 _stylesheets.html，均不在现有写范围 | tasks.md:54,72-73,101-102；ticket/__init__.py:64-80；navigation.py:36-58；_stylesheets.html:1-28 | 由主 agent 在 T07 前统一做「共享骨架提交」（注册蓝图/加 include/导航/样式入口），或把这些文件显式加入对应任务写范围，并在 tasks.md 冲突矩阵更新 |
| R9 | 前端自动门禁：新模板图标未进裁剪字体、用了未打包 md-* 组件、文件超行数、工单详情多查 SQL | test_icons.py:28-35；test_frontend_assets.py:18-25；test_code_limits.py:10-18；test_query_budget.py:39-67 | 新模板只用 mwc-entry.js 已列组件；新增图标后跑 scripts/subset_icons.py（会改 fonts/material-icons.css，需入库）；新代码拆文件保持 ≤400/≤300 行；工单详情的 net-tool 卡片零查询或固定 1 条，避免 N+1 |
| R10 | 工单详情展示/返回结构与契约不符：探测报告 2MB 全量塞 payload_json 会让详情页 SQL 变重；ticket_diag_views 每次重解析全量 JSON | diag_report.py:159-184；test_query_budget.py:47 | 详情页只读摘要（verdict/summary/issues 已入库列）；raw JSON 走现有 `/help/diag/report/<code>/raw` 下载；ticket_diag_views 对 probe 只解析一次必要字段 |

补充风险（低概率但会卡验收）：

- **令牌 canonical/格式歧义（D38/D39）**：canonical 必须是 `json.dumps(payload, sort_keys=True, separators=(",",":"), ensure_ascii=False).encode("utf-8")` 且禁 float（bool 不是 float，但也要显式拒绝 float）；HMAC 报文按 arch §9.5 为 `"v1."+b64url+":"+ticket_id`，b64url 无 padding；`exp` 用 ISO8601 +08:00 但 DB 是 naive（china_now）——比较时统一转为 naive 或 UTC，避免 aware/naive TypeError。
- **导入码比特数**：arch 要求 ≥50 bit（10 位 base32），现有 DIAG 短码仅约 30 bit，不能复用 generate_code。
- **API-02 下载安全**：filename 只能来自 `net_tool_releases` 表字段，用 `send_from_directory`（禁止拼接用户输入）；建议 `X-Net-Tool-Version`/`X-Net-Tool-SHA256` 头；文件缺失 503 package_missing。
- **`/readyz` 依赖 head 比对**：迁移合入后数据库必须升级到 0014，否则 readyz 503 schema_version_mismatch（release.py:21-35）——部署脚本/deploy 验证会受影响，属预期。

---

## 10. 建议的任务拆分/写范围调整

### 10.1 结论性调整

1. **T05（迁移+模型）**
   - 写范围追加：`ticket/config.py`（新增 NET_TOOL_* 配置属性；否则 T06 无法按项目约定读配置）、`tests/_isolated_env.py`（注入测试密钥/测试默认地址）或由主 agent 统一注入；`.env.example`（新增环境变量说明）。
   - 迁移结论写死：`0014_net_tool.py`、revision=0014、down_revision=0013（依据 §2.2）。
   - 验收追加：`pytest tests/test_schema.py`（4 passed）+ `pytest -m "not e2e"` 中 migrations/query budget 相关项。
   - 建议 T05 同时产出一个 `net_tool_settings` 默认值 seed 函数（幂等，可放 services 或 seed），供 T09 版本/参数使用；不要用 `_run_once_steps`（schema.py:112-132 是历史一次性迁移，不宜再加）。

2. **T06（签名服务）**
   - 依赖从 T05,T04 改为 **T03,T04,T05**（需要 T03 的测试密钥格式与注入约定）。
   - 写范围若不含 `ticket/config.py`，则必须约定从 env 直接读（不推荐）或 T05 已提供 Config 属性。
   - 验收追加固定向量：同一 payload 的 canonical bytes + Ed25519 签名在 Python 与 Rust 侧一致（T04 向量）；密钥缺失返回 503 `signing_unavailable`。

3. **T07（导入码/令牌/API-04/05/06）**
   - 写范围追加：`ticket/__init__.py`（蓝图注册）**或**明确「主 agent 先注册空蓝图」；`ticket/templates/tickets/detail.html`（卡片 include）；如需传数据，`ticket/blueprints/tickets/detail.py`。
   - 建议把 `ticket/blueprints/net_tool.py` 拆成 `net_tool_ticket.py` + `net_tool_api.py` + 共享 `net_tool_common.py`，解除 T07→T08→T09→T10 的单文件串行（tasks.md:118 的蓝图串行是当前关键路径风险）。
   - 验收：导入码 50bit+/sha256 只存 hash/单次原子消费/过期/越权/限流的 test_client 用例（可参考 tests/test_security_tickets_diag.py 的越权矩阵）。

4. **T08（上传+分析器）**
   - 依赖改为 **T05,T06,T07**（需要蓝图骨架与配置/签名工具；否则会重复改 net_tool.py）。
   - 写范围追加：`ticket/services/diag_report.py`（ticket_diag_views 按 source 分流）**或**把 view 构建放到 `net_tool_report.py` 并在 T10 接线；`ticket/models/net_tool.py` 由 T05 独占，T08 不改模型。
   - 验收：2MB（Content-Length 超限/chunked 超限/边界 2MB 整/413 JSON）、HMAC 伪造/过期/jti 超次/工单不一致、幂等重复上传返回同 code、probe→DiagnosticReport→工单详情可见（可加一个 `ticket_diag_views` 单测）。

5. **T09（API-01/02/03/08/09/11/12+页面）**
   - 写范围追加：`ticket/navigation.py`（后台/值班导航入口）、`ticket/templates/_stylesheets.html`（新 CSS 引入）、`ticket/static/css/net-tool.css`、`ticket/static/js/net-tool*.js`、`ticket/static/fonts/material-icons-*.woff2` + `ticket/static/css/material-icons.css`（subset_icons 产物）、`.env.example`（若 T05 未加）。
   - API-12 的落点要明确：`/admin/net-tool/reports` 走 `staff_required`+校区过滤（D43），导航加在 staff_nav 还是 admin_nav 需 lead 定；模板建议 extends `_section.html`。
   - 验收：公开下载页匿名 200 / 下载 404/429/503 / 版本接口匿名 / 管理页仅系统管理员 / API-12 校区越权 404 / 浏览器 e2e（公开页 + 管理页 + 移动端无横向滚动）。

6. **T10（API-10 网页兜底）**
   - 写范围追加：`ticket/services/diag_report.py` 或 `ticket/services/net_tool_report.py`（若 T08 未接视图）、`ticket/blueprints/tickets/detail.py`、`ticket/templates/tickets/detail.html`（若 T07 未改）、`ticket/templates/tickets/_detail_diag_*.html`（probe 分支）。
   - 验收：登录+CSRF、可见性、2MB、幂等、A12/A28；不能破坏 test_query_budget `/tickets/{id}` 42 条上限。

7. **T23（契约测试）**
   - 依赖补 T07（导入码/离线配置契约）与 T10（网页兜底）；写范围明确 `tests/test_net_tool_contract.py` 在 server 仓，向量文件在 scanner 仓 `contract/`，需主 agent 约定读取路径（建议环境变量或相对 workspace 路径）。

8. **T04（契约向量，impl-server 名下）**
   - 建议明确产物仓库（scanner `contract/vectors/`）、生成方式（Python cryptography 固定 seed）、并同时产出 server 侧 `tests/test_net_tool_contract.py` 的最小验签用例，避免 T06/T23 重复造向量。

### 10.2 需要补进 tasks.md「共享文件清单」的文件

`ticket/__init__.py`（已有）、`ticket/models/__init__.py`（已有）、**新增**：`ticket/config.py`、`ticket/web.py`（PROFILE_EXEMPT/CSP/413/CSRFError）、`ticket/navigation.py`、`ticket/templates/_stylesheets.html`、`ticket/templates/tickets/detail.html`、`ticket/blueprints/tickets/detail.py`、`tests/_isolated_env.py`、`.env.example`、`docs/部署与运维.md`（环境变量说明）。建议主 agent 在 T05 开工前做一次「共享骨架」提交（只改注册/接线，不含业务），后续任务各自只改自己的文件。

### 10.3 并行组建议（不改变里程碑）

- `P1` 可拆：T05（模型/迁移/config） ∥ T06（纯签名服务，依赖 T03/T04 与 Config 接口）→ T07（导入码/令牌/工单卡片）与 T08（上传/分析器/API-07）在蓝图模块拆分后可并行，最后 T07/T08 合并到同一蓝图注册（主 agent 一次改 __init__.py）。
- T09 内部按模块并行：公开页/下载、版本/日志、管理配置、API-12 列表可由同一 agent 串行但按文件隔离；模板与 CSS 最后统一过 frontend 门禁。

---

## 11. 待 lead 决策/未决问题

1. `net_tool_networks/targets/dns_presets`（arch §9.8）与 §10.2 的 `net_tool_settings` 不一致：按任务书 7 张表（settings 承载 JSON 配置）执行，还是补建三张表？建议前者。
2. `ap_fingerprints` 是否 Step 1 范围？（§10.2 出现，任务书未列）建议 out-of-scope 并在 report 注明。
3. HMAC 测试密钥与 Ed25519 私钥的 env 变量名/编码（base64 raw 还是 PEM）需 T03/T04 冻结；建议 `NET_TOOL_CONFIG_SIGNING_KEY` 用 base64(Ed25519 raw 32B) + `NET_TOOL_SIGNING_KID`，便于跨语言向量。
4. API-12 的页面归属（admin 板块 vs 值班工作台）与是否新增权限点 `net_tool`。
5. 公开页 `/net-tool` 是否允许已登录但资料未完善用户访问（需加入 PROFILE_EXEMPT，否则 302）。
6. 报告上传后是否在工单时间线写 TicketLog/通知（当前任务书未要求；建议先不加，避免 workflow ACTION_LABELS 与通知范围扩散）。

---

## 附录 A：可复用签名速查

```python
# 限流（ticket/services/ratelimit.py）
allow(key: str, limit: int, window: float) -> bool
reset() -> None

# 审计（ticket/services/audit.py）
audit(event: str, detail: str = "", target: tuple[str, Any] | None = None) -> None

# 诊断报告（ticket/services/diag_report.py）
generate_code() -> str
cleanup_expired() -> None
create_web_report(payload: Any, user: Any) -> tuple[DiagnosticReport, dict[str, Any]]
normalize_code(raw: Any) -> str
find_attachable(code: Any, user: Any = None) -> DiagnosticReport | None
can_read_report(report: DiagnosticReport, user: Any) -> bool
report_brief(report: DiagnosticReport) -> dict[str, Any]
attach_to_ticket(report, ticket, user) -> None
ticket_diag_views(ticket_id: int) -> list[dict[str, Any]]

# 分析器（ticket/services/diag_analyzer.py / diag_insights.py）
analyze_web_payload(payload: Any) -> dict[str, Any]
build_staff_insights(verdict_level: str, mode_code: str, sections: dict[str, Any], issues: list[Any] | None) -> dict[str, Any]

# 请求元信息（ticket/services/diag.py）
request_network_meta(req: Any, client_ip_fn: Callable[[], str] | None = None) -> dict[str, Any]
classify_client_ip(raw_ip: str | None) -> tuple[str, str, str]
is_campus_network(label: str | None) -> bool
sanitize_diag_summary(raw: Any) -> str

# 安全（ticket/security.py）
login_required / staff_required / admin_required / permission_required(*perms)
client_ip() -> str
require(allowed: Callable[[Any], bool] | None = None) -> Callable[[F], F]

# 工单可见性（ticket/services/workflow.py）
can_view(ticket: Ticket, user: User) -> bool          # 提交人 / 本校区工作人员 / 系统管理员
can_handle(ticket: Ticket, user: User) -> bool
FINAL_STATUSES / OPEN_STATUSES

# 工单查询（ticket/services/ticket_queries.py）
get_ticket(ticket_id: int, eager: bool = False) -> Ticket | None

# 配置（ticket/config.py，import 时读取 env）
Config.NET_TOOL_*（新增，T05）
```

## 附录 B：本次勘察执行的命令与结果（只读）

```
# 1) 迁移链 head（worktree，只读）
$env:PYTHONPATH=F:/SDU-Ticket-System/step0/compat; $env:PYTHONDONTWRITEBYTECODE=1
python -c "from alembic.script import ScriptDirectory; from ticket.extensions import MIGRATIONS_DIR; s=ScriptDirectory(MIGRATIONS_DIR); print('heads', s.get_heads(), 'head', s.get_current_head(), 'count', len(list(s.walk_revisions())))"
heads= ['0013'] head= 0013 count= 13

# 2) 迁移与模型一致性测试（只读；不写 worktree）
python -m pytest tests/test_schema.py -q -p no:cacheprovider
4 passed in 4.69s

# 3) 收尾检查
git status --porcelain        # 无输出（worktree 干净）
git rev-parse --short HEAD    # c201ee7
git branch --show-current     # feat/net-tool-service
```

> 备注：Windows 原生 venv 无 fcntl（ModuleNotFoundError: No module named fcntl），以上命令均依赖 step0/compat 兼容层；这是 worktree 中所有服务端任务跑测试的前置条件。
