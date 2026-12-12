# 服务端验收证据映射（server-acceptance）

| 项目 | 内容 |
|---|---|
| 任务 | M5 服务端侧：T24（11 类测试补齐）、T23 服务端契约测试、运维文档、API/验收证据映射 |
| 执行 | impl-server-2（子智能体） |
| 时间 | 2026-12-13（Asia/Shanghai） |
| 服务端 worktree | F:/SDU-Ticket-System/.wt/server/m5（分支 feat/net-tool-service-m5，基于集成 HEAD 0b04ca9） |
| 本轮 commit | 1abf20d（运维文档）、c3ad040（T24 属性+混沌测试与加固）、ddae624（T23 契约测试）、af5840f（M2 速度字段口径修复） |
| 环境 | Python 3.13.12（F:/SDU-Ticket-System/sdu-ticket-system/.venv）、pytest 9.2.0、hypothesis 6.170.34、toxiproxy-server 2.12.0 |
| 测试注入 | PYTHONPATH=F:/SDU-Ticket-System/step0/compat；TEMP/TMP/TMPDIR=<worktree>/.test-artifacts/tmp；NET_TOOL_TEST_KEYS_FILE=F:/sdu-ticket-system/.test-secrets/test-keys.json；TOXIPROXY_BIN=F:/SDU-Ticket-System/sdu-ticket-system/.test-tools/bin/toxiproxy-server.exe |

> 本文件是跨仓证据（唯一允许写入的 scanner 仓库文件），服务端仓库内**未**提交本文件。
> 密钥只以公钥指纹形式出现：kid test-2026-12、public_key_sha256 6a635281a9b20898ca12ab9c1d6eb6e11c6669b88aa243d24fd862e3753483c5（与 evidence/step1/keys-fingerprint.txt 一致）。

## 1. 门禁结果（真实输出，命令见 §8）

| 门禁 | 命令 | 结果 |
|---|---|---|
| Ruff | `python -m ruff check ticket tests` | **All checks passed!**（exit 0） |
| mypy | `python -m mypy ticket` | **Success: no issues found in 114 source files**（exit 0） |
| 新增测试 | `pytest tests/test_net_tool_properties.py tests/test_net_tool_chaos.py tests/test_net_tool_contract_vectors.py -q -p no:cacheprovider` | **41 passed in 25.96s**（25 属性 + 5 混沌 + 11 契约） |
| net_tool 全量 | 11 个 test_net_tool_*.py | **126 passed in 67.63s** |
| 全量回归 | `pytest -m "not e2e" -q -p no:cacheprovider` | **610 passed, 1 skipped, 79 deselected in 309.31s**（exit 0） |
| 用例收集（CI marker） | `pytest --collect-only -q` / `-m "not e2e"` / `-m "e2e"` | **690 collected**；not e2e **611/690（79 deselected）**；e2e **79/690** |
| 覆盖率（仅 net_tool 新增模块） | coverage run + report，见 §6 与 .test-artifacts/coverage-net-tool.txt | **TOTAL 1658 stmts / 130 miss / 92%**（≥85% 达标） |
| bandit | `python -m bandit -ll -r ticket -f txt` | **No issues identified**（medium/high 0；low 2 条为已知无关，见 §7.6） |
| pip-audit | `PYTHONUTF8=1 python -m pip_audit -r requirements.txt --progress-spinner off` | **No known vulnerabilities found**（exit 0） |

跳过项：全量回归中 1 skip = tests/test_frontend_assets.py:38「没有安装前端依赖」（本 worktree 未安装 frontend/node_modules，与 net_tool 无关）。

## 2. 11 类测试服务端侧状态（test-plan.md §3）

| # | 类别 | 服务端证据 | 状态 |
|---|---|---|---|
| 1 | 单元 | tests/test_net_tool_signing.py、test_net_tool_tokens.py、test_net_tool_analyzer.py（规则）、properties（canonical/令牌/导入码/URL）、contract_vectors（向量） | ✅ |
| 2 | 组件 | test_net_tool_config_api.py、test_net_tool_upload.py、test_net_tool_public.py、test_net_tool_admin.py、test_net_tool_web_upload.py（Flask test_client + DB） | ✅ |
| 3 | 集成 | contract_vectors（API-05 签发→fixture 公钥验签→API-07 上传→入库；API-04→API-06 闭环）、test_net_tool_* 跨层用例 | ✅ |
| 4 | 功能 | 网页兜底上传（test_net_tool_web_upload.py）、下载页/版本/日志、管理页保存 | ✅ 服务端侧；浏览器截图属 T25 |
| 5 | 冒烟 | test_smoke.py 等既有套件在全量回归中通过（含 /net-tool 下载页、/api/net-tool/version 路由注册） | ✅ |
| 6 | 回归 | `pytest -m "not e2e"`：610 passed / 1 skipped（前端依赖缺失，非代码问题） | ✅ |
| 7 | 静态 | ruff / mypy / bandit -ll / pip-audit 全部通过（§1） | ✅ |
| 8 | Lint | ruff check（E/W/F/I/B/UP/SIM/C90）无告警 | ✅ |
| 9 | 模糊/属性 | tests/test_net_tool_properties.py（Hypothesis 25 例：导入码熵/令牌篡改/canonical/报告 schema/URL） | ✅ |
| 10 | 混沌 | tests/test_net_tool_chaos.py（toxiproxy 上传超时/连接重置 + 慢客户端 + DB 写失败注入） | ✅ |
| 11 | 验收 | §4/§5 的 API/Axx 映射；A12/A28 的浏览器 e2e 未在本门禁执行（见 §7.1） | ⚠️ 服务端侧通过，浏览器证据属 T25 |

## 3. API-01~12 测试映射（pytest 选择表达式可直接复跑）

| API | 端点 | 具体用例（文件::函数） | pytest 选择表达式 | 结论 |
|---|---|---|---|---|
| API-01 | `GET /net-tool` | test_net_tool_public.py::test_download_page_is_public_and_lists_releases；::test_download_page_without_releases_still_200 | `pytest tests/test_net_tool_public.py -k download_page` | ✅ |
| API-02 | `GET /net-tool/download/<platform>/<variant>` | ::test_download_streams_active_release_with_headers；::test_download_errors（macOS/未知变体 404、停用 404、文件缺失 503、429） | `pytest tests/test_net_tool_public.py -k download` | ✅ |
| API-03 | `GET /tickets/<id>/net-tool` | ::test_ticket_card_permissions_and_paths；::test_detail_page_card_renders；contract_vectors::test_error_matrix_config_paths（404 not_found） | `pytest tests/test_net_tool_public.py -k ticket_card` | ✅ |
| API-04 | `POST /tickets/<id>/net-tool/config-code` | test_net_tool_config_api.py::test_config_code_and_offline_config；::test_config_rate_limit_429；::test_config_daily_ticket_quota_429；::test_ticket_closed_returns_409；::test_signing_unavailable_503；::test_config_code_requires_csrf_when_enabled；contract_vectors::test_error_matrix_config_rate_limited | `pytest tests/test_net_tool_config_api.py -k "config_code or rate_limit or signing or csrf"` | ✅ |
| API-05 | `GET /tickets/<id>/net-tool/config` | config_api::test_config_code_and_offline_config；::test_visibility_and_login_required；::test_base_url_missing_or_untrusted_rejects_issuance；::test_base_url_uses_configured_https_not_host_header；contract_vectors::test_server_issued_config_verifies_with_fixture_key_then_uploads | `pytest tests/test_net_tool_config_api.py tests/test_net_tool_contract_vectors.py -k "config or base_url"` | ✅ |
| API-06 | `POST /api/net-tool/import` | config_api::test_import_code_redeem_once；::test_import_code_expired；::test_import_rate_limit_429；::test_invalid_payload_400；::test_import_body_limits_before_parsing；::test_json_body_rejects_missing_content_length；contract_vectors::test_import_code_redeem_returns_config_verifiable_by_fixture_key；::test_error_matrix_config_paths | `pytest tests/test_net_tool_config_api.py tests/test_net_tool_contract_vectors.py -k import` | ✅ |
| API-07 | `POST /api/net-tool/report` | test_net_tool_upload.py 11 例（详见 §5）；contract_vectors::test_server_issued_config_verifies_with_fixture_key_then_uploads；::test_error_matrix_upload_path；::test_error_matrix_upload_rate_limited；chaos 3 个上传故障用例 | `pytest tests/test_net_tool_upload.py tests/test_net_tool_contract_vectors.py -k "upload or error_matrix"` | ✅ |
| API-08 | `GET /api/net-tool/version` | test_net_tool_public.py::test_version_endpoint（空库占位、latest/min_supported/notes、仅 https 回传 default_base_url、429） | `pytest tests/test_net_tool_public.py -k version` | ✅ |
| API-09 | `POST /api/net-tool/log` | test_net_tool_public.py::test_log_accepts_whitelisted_payload；::test_log_rejects_pii_and_unknown_fields；::test_log_size_limit_and_rate_limit | `pytest tests/test_net_tool_public.py -k log` | ✅ |
| API-10 | `GET/POST /net-tool/upload` | test_net_tool_web_upload.py::test_upload_page_requires_login_and_lists_tickets；::test_upload_success_binds_ticket；::test_upload_idempotent_same_file；::test_upload_ticket_no_fallback；::test_upload_visibility_and_closed_ticket；::test_upload_size_and_format_errors；::test_upload_rate_limit；::test_upload_requires_csrf；::test_probe_report_display_and_raw_json_download | `pytest tests/test_net_tool_web_upload.py` | ✅（浏览器 e2e 见 §7.1） |
| API-11 | `GET/POST /admin/net-tool` | test_net_tool_admin.py::test_admin_page_requires_super_admin；::test_admin_get_shows_signing_and_releases；::test_admin_requires_csrf；::test_admin_saves_sections_and_audits；::test_admin_rejects_invalid_input | `pytest tests/test_net_tool_admin.py -k admin` | ✅ |
| API-12 | `GET /admin/net-tool/reports` | test_net_tool_admin.py::test_reports_scope_and_filters；::test_reports_visibility | `pytest tests/test_net_tool_admin.py -k reports` | ✅ |

T23 契约测试（新增，服务端侧）：tests/test_net_tool_contract_vectors.py 11 例 ——
canonical 向量逐字节/sha256（::test_canonical_vectors_are_byte_exact）、信封验签与篡改（::test_config_envelope_vector_verifies_with_public_key、::test_config_envelope_vector_tampering_rejected）、令牌格式向量（::test_token_format_vector_is_byte_exact）、签发→fixture 公钥验签→上传→入库闭环（::test_server_issued_config_verifies_with_fixture_key_then_uploads）、导入码兑换闭环（::test_import_code_redeem_returns_config_verifiable_by_fixture_key）、§5 错误码矩阵（::test_error_matrix_upload_path、::test_error_matrix_upload_rate_limited、::test_error_matrix_config_paths、::test_error_matrix_config_rate_limited、::test_contract_403_token_ticket_mismatch_is_service_layer）。
闭环用例要求运行时签名密钥等于 contract 向量里的测试密钥对；本轮 NET_TOOL_TEST_KEYS_FILE 指向 test-keys.json，公钥指纹 6a6352…3483c5 与向量 public_key_b64 一致，故**真实执行**（未 skip）。

## 4. 验收场景服务端侧映射（A12/A14/A15/A21/A26/A28）

| 场景 | 服务端证据（文件::函数） | pytest 选择表达式 | 结论 |
|---|---|---|---|
| A12 网页兜底上传 | test_net_tool_web_upload.py::test_upload_success_binds_ticket（登录→上传 JSON→绑定工单→详情可见）；::test_upload_idempotent_same_file（重复文件同短码）；::test_probe_report_display_and_raw_json_download；::test_upload_visibility_and_closed_ticket（越权/终态拒绝）；::test_upload_requires_csrf | `pytest tests/test_net_tool_web_upload.py` | 服务端 ✅；浏览器截图/操作属 T25（e2e 用例 tests/test_e2e_net_tool.py::test_web_upload_closes_the_loop 存在但本门禁未执行） |
| A14 令牌过期/工单关闭 | test_net_tool_upload.py::test_upload_token_errors（过期令牌 → 400 invalid_token；kid 轮换后 → 400）；::test_upload_ticket_errors（工单终态 → 409 ticket_closed）；contract_vectors::test_error_matrix_upload_path | `pytest tests/test_net_tool_upload.py -k "token_errors or ticket_errors"` | ✅ |
| A15 重复上传 | test_net_tool_upload.py::test_upload_duplicate_returns_same_code_idempotent（同 jti+hash → 200 同短码、只 1 行）；::test_upload_duplicate_unique_constraint（DB 唯一约束兜底）；contract_vectors 闭环里的第二次上传断言 duplicate=true | `pytest tests/test_net_tool_upload.py -k duplicate` | ✅ |
| A21 公开下载页 | test_net_tool_public.py::test_download_page_is_public_and_lists_releases；::test_download_page_without_releases_still_200；::test_download_streams_active_release_with_headers（X-Net-Tool-Version/SHA256、下载审计） | `pytest tests/test_net_tool_public.py -k download` | ✅ 服务端；页面截图属 T25 |
| A26 导入码过期/重用 | test_net_tool_tokens.py::test_import_code_consume_once_and_errors（二次兑换 → used；非法 → invalid_code）；::test_import_code_expired；::test_import_code_ttl_clamped_to_30_minutes；config_api::test_import_code_expired；contract_vectors::test_import_code_redeem_returns_config_verifiable_by_fixture_key（二次兑换 400 used）、::test_error_matrix_config_paths（expired） | `pytest tests/test_net_tool_tokens.py tests/test_net_tool_config_api.py -k import_code` | ✅ |
| A28 独立模式网页上传 | 与 A12 同一组 API-10 服务端用例（可见性/终态/CSRF/2MB/幂等/越权统一视为不存在）；越权用例 ::test_upload_visibility_and_closed_ticket | `pytest tests/test_net_tool_web_upload.py -k visibility` | 服务端 ✅；客户端独立模式属客户端验收（T25），浏览器 e2e 未在本门禁执行 |

## 5. 契约 §5 错误码矩阵映射

| HTTP | code | 服务端用例（可构造路径） | 状态 |
|---|---|---|---|
| 400 | invalid_code / expired / used | config_api::test_import_code_redeem_once、::test_import_code_expired；tokens::test_import_code_consume_once_and_errors；contract_vectors::test_error_matrix_config_paths、::test_import_code_redeem_returns_config_verifiable_by_fixture_key | ✅ |
| 400 | invalid_token | upload::test_upload_token_errors；contract_vectors::test_error_matrix_upload_path | ✅ |
| 400 | invalid_payload / unsupported_schema | upload::test_upload_size_and_payload_validation、::test_upload_rejects_deep_and_malformed_json；properties（float/深嵌套/超长/未知字段属性）；contract_vectors::test_error_matrix_upload_path；config_api::test_invalid_payload_400 | ✅ |
| 403 | token_ticket_mismatch | 服务层可达：contract_vectors::test_contract_403_token_ticket_mismatch_is_service_layer（verify_upload_token(expected_ticket_id=…) → error_code）；**API-07 HTTP 层不可构造**：tid 只取自令牌，伪造 tid 先 HMAC 失败 → 400 invalid_token（设计使然，见 §7.2） | ⚠️ 服务层 ✅ / HTTP 层不适用 |
| 404 | ticket_not_found / not_found | upload::test_upload_ticket_errors；contract_vectors::test_error_matrix_upload_path（ticket_not_found）、::test_error_matrix_config_paths（not_found，防预言机） | ✅ |
| 409 | ticket_closed | upload::test_upload_ticket_errors；config_api::test_ticket_closed_returns_409；contract_vectors 两个 error_matrix | ✅ |
| 413 | too_large | upload::test_upload_size_and_payload_validation、::test_upload_2mb_exact_boundary_and_over、::test_read_request_body_streamed_oversize_path；properties::test_http_layer_rejects_oversized_probe_report；public::test_log_size_limit_and_rate_limit；contract_vectors::test_error_matrix_upload_path（API-07）、::test_error_matrix_config_paths（API-06 4KB） | ✅ |
| 429 | rate_limited | upload::test_upload_token_and_ticket_quota；config_api::test_config_rate_limit_429、::test_config_daily_ticket_quota_429、::test_import_rate_limit_429；public::test_download_errors、::test_version_endpoint、::test_log_size_limit_and_rate_limit；web_upload::test_upload_rate_limit；contract_vectors 两个 rate_limited 用例 | ✅（API-02 下载 429 为 HTML，见 §7.3） |
| 503 | package_missing / signing_unavailable | public::test_download_errors（package_missing/503）；config_api::test_signing_unavailable_503、::test_token_key_missing_returns_503、::test_base_url_missing_or_untrusted_rejects_issuance；upload::test_upload_token_errors（token key 缺失 503）；contract_vectors 两个 error_matrix 的 503；test_net_tool_signing::test_missing_signing_key_is_unavailable | ✅ |

## 6. 覆盖率（仅 net_tool 新增模块，coverage 7.18.0）

命令：`coverage erase; coverage run -m pytest <11 个 net_tool 测试文件> -q -p no:cacheprovider; coverage report -m --include='ticket/services/net_tool_*.py,ticket/blueprints/net_tool_*.py,ticket/models/net_tool.py'`
产物：`<worktree>/.test-artifacts/coverage-net-tool.txt`（终端摘要同内容）

| 模块 | Stmts | Miss | Cover |
|---|---|---|---|
| ticket/blueprints/net_tool_admin.py | 63 | 2 | 97% |
| ticket/blueprints/net_tool_common.py | 54 | 2 | 96% |
| ticket/blueprints/net_tool_config.py | 100 | 10 | 90% |
| ticket/blueprints/net_tool_public.py | 104 | 2 | 98% |
| ticket/blueprints/net_tool_upload.py | 182 | 21 | 88% |
| ticket/services/net_tool_admin.py | 227 | 33 | 85% |
| ticket/services/net_tool_analyzer.py | 212 | 14 | 93% |
| ticket/services/net_tool_config.py | 107 | 2 | 98% |
| ticket/services/net_tool_import_codes.py | 61 | 1 | 98% |
| ticket/services/net_tool_precheck.py | 59 | 3 | 95% |
| ticket/services/net_tool_releases.py | 47 | 2 | 96% |
| ticket/services/net_tool_report.py | 138 | 13 | 91% |
| ticket/services/net_tool_signing.py | 120 | 17 | 86% |
| ticket/services/net_tool_tokens.py | 103 | 8 | 92% |
| **TOTAL** | **1658** | **130** | **92%** |
| ticket/models/net_tool.py | — | 0 | 100%（报表「1 file skipped due to complete coverage」） |

结论：**92% ≥ 85% 达标**。主要缺口（如实）：net_tool_upload.py 73–77（视图层 IntegrityError 并发竞态分支，唯一约束本身由 test_upload_duplicate_unique_constraint 直接覆盖）、net_tool_admin.py 表单校验的多条错误分支（85%）、net_tool_signing.py 86%（非法 base64/长度等异常分支）。

## 7. 未覆盖 / 无法在本机验证的项（如实）

1. **A12/A28 浏览器 e2e 未在本门禁执行**：`pytest -m "not e2e"` 按任务口径排除 79 个 e2e 用例；对应 e2e 用例 tests/test_e2e_net_tool.py::test_public_download_page_anonymous、::test_web_upload_closes_the_loop 已存在，A12/A28 的浏览器截图/交互证据由 T25 验收批次产出。服务端行为已由 API-10 集成用例覆盖（§4）。
2. **403 token_ticket_mismatch 在 API-07 HTTP 层不可构造**：契约要求 403 是「令牌 tid 与记录不一致」，但上传路径的 tid 只来自令牌（无路径参数），伪造 tid 会先 HMAC 失败 → 400 invalid_token。服务层 verify_upload_token(expected_ticket_id=…) 有对应 error_code 与测试；如需 HTTP 403 需新增带路径参数的接口（当前设计不需要）。
3. **API-02 下载限流 429 返回 HTML**（Flask abort 429），不是 JSON：下载端点是浏览器/公开下载场景，契约 §5 的 JSON 错误码面向客户端 API；test_net_tool_public.py::test_download_errors 断言 429 状态码。记录为已知口径差异，不影响客户端接口。
4. **多 worker 限流未做真实 gunicorn 多进程验证**：短窗口限流是进程内状态（config 注释与 docs/部署与运维.md §4 已写明 N worker 时阈值 ≈ N × 配置值）；测试在单进程内验证 429，每日配额走数据库计数（跨 worker 准确）未在真实多 worker 下压测。
5. **真实 HTTPS / 反向代理未验证**：`_valid_base_url` 对 https 接受、对 loopback http 仅在 TESTING/debug 接受（test_net_tool_properties.py::test_valid_base_url_fixed_cases 等）；真实域名 + Nginx + TRUSTED_PROXIES 部署验证属上线验收（无正式域名，D40）。
6. **bandit 低危 2 条为已知无关**（-ll 已按 medium+ 门禁通过）：B105 ticket/services/net_tool_tokens.py:25 的 `TOKEN_PREFIX = "v1"`（协议版本前缀，非密码）；B101 ticket/services/workflow.py:338 的 `assert`（既有代码的服务端不变量，生产非 -O 运行）。
7. **pip-audit 在 Windows 需 UTF-8 模式**：默认 GBK 解码 requirements.txt 失败（UnicodeDecodeError），加 `PYTHONUTF8=1` 后通过；审计范围是 requirements.txt 锁定的运行依赖，未审计 dev 工具链。
8. **混沌覆盖范围**：toxiproxy 用例覆盖上传链路超时/连接重置、慢客户端、DB 写失败（flush/commit）；DNS 失败、代理不可达、测速超时、进程被杀等属客户端侧故障注入（客户端 11 类矩阵负责），服务端仅覆盖「不 500、可重试、无脏数据」。
9. **测试密钥依赖**：contract 闭环用例在服务端签名密钥 ≠ 向量密钥对时会 `pytest.skip`（不伪造通过）；本机门禁通过 NET_TOOL_TEST_KEYS_FILE 命中 test-keys.json（指纹 6a6352…3483c5 与向量一致），故未 skip。
10. **服务端仓库外证据**：本文件写在 scanner 集成分支证据目录；服务端 worktree 的 `git status --porcelain` 为空，门禁日志在 `<worktree>/.test-artifacts/logs/`（gitignored，不随仓库提交）。

## 8. 复跑命令（Windows PowerShell，worktree 根目录）

```powershell
$cwd = 'F:/SDU-Ticket-System/.wt/server/m5'
$py  = 'F:/SDU-Ticket-System/sdu-ticket-system/.venv/Scripts/python.exe'
$env:PYTHONPATH='F:/SDU-Ticket-System/step0/compat'
$env:TEMP="$cwd/.test-artifacts/tmp"; $env:TMP=$env:TEMP; $env:TMPDIR=$env:TEMP
$env:NET_TOOL_TEST_KEYS_FILE='F:/sdu-ticket-system/.test-secrets/test-keys.json'
$env:TOXIPROXY_BIN='F:/SDU-Ticket-System/sdu-ticket-system/.test-tools/bin/toxiproxy-server.exe'
New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null

# 静态
& $py -m ruff check ticket tests
& $py -m mypy ticket
& $py -m bandit -ll -r ticket -f txt
$env:PYTHONUTF8='1'; & $py -m pip_audit -r requirements.txt --progress-spinner off

# 新增测试（T23/T24）
& $py -m pytest tests/test_net_tool_properties.py tests/test_net_tool_chaos.py tests/test_net_tool_contract_vectors.py -q -p no:cacheprovider

# 全量回归 + 收集数
& $py -m pytest -m "not e2e" -q -p no:cacheprovider
& $py -m pytest --collect-only -q -p no:cacheprovider | Select-Object -Last 2
& $py -m pytest --collect-only -q -m "not e2e" -p no:cacheprovider | Select-Object -Last 2

# 覆盖率（仅 net_tool 新增模块）
$tests = 'tests/test_net_tool_signing.py tests/test_net_tool_tokens.py tests/test_net_tool_upload.py tests/test_net_tool_config_api.py tests/test_net_tool_public.py tests/test_net_tool_admin.py tests/test_net_tool_analyzer.py tests/test_net_tool_web_upload.py tests/test_net_tool_properties.py tests/test_net_tool_chaos.py tests/test_net_tool_contract_vectors.py'
& $py -m coverage erase
& $py -m coverage run -m pytest $tests.Split(' ') -q -p no:cacheprovider
& $py -m coverage report -m --include='ticket/services/net_tool_*.py,ticket/blueprints/net_tool_*.py,ticket/models/net_tool.py' | Tee-Object -FilePath "$cwd/.test-artifacts/coverage-net-tool.txt"
```

## 9. M2 字段口径漂移修复记录（lead 2026-12-13 发现）

**问题**：客户端按 D38/architecture §10.3 输出**整数** `speed.down_kbps` / `up_kbps` / `ping_ms` / `jitter_ms`（commit 0706277 示例已改整数），服务端 analyzer 只读旧 float 字段 `down_mbps` / `up_mbps` → 「下行慢 / 上行不对称」规则永不触发（M2 真实报告：down_kbps 存在、down_mbps 缺失）。

**修复（commit af5840f）**：
- ticket/services/net_tool_analyzer.py 新增 `_speed_mbps(speed, direction)`：优先 `*_kbps / 1000`（新契约整数），缺失时回退旧 `*_mbps`；`_check_perf`（slow_download / asymmetric_upload）与 `_perf_section`（展示/摘要/insights 入参）统一走该函数，diag_insights 消费的 sections 仍是 Mbps 口径，无需改动；
- tests/net_tool_payloads.py::probe_payload 的速度段改为契约口径 `{"down_kbps": 92000, "up_kbps": 40000, "ping_ms": 8, "jitter_ms": 2}`；
- 新增测试（tests/test_net_tool_analyzer.py）：`test_speed_kbps_contract_fields_trigger_rules`（down_kbps=500/up_kbps=100 → 必产 slow_download + asymmetric_upload，sections down_mbps=0.5/up_mbps=0.1）、`test_speed_kbps_normal_values_do_not_trigger_speed_rules`（92000/40000 不误报）、`test_legacy_mbps_speed_fields_still_supported`（旧报告回退可用；两者同时存在时以 kbps 为准）；既有的 wifi/代理/时钟规则用例同步改用 kbps。
- 数据面兼容：历史已入库 probe 报告若只有旧 Mbps 字段仍可展示与研判（回退分支）。

## 10. 密钥与证据文件

- 运行期密钥（Ed25519 seed / HMAC key）只在仓库外 `F:/sdu-ticket-system/.test-secrets/test-keys.json`；仓库内只出现公钥/签名/哈希/格式向量（tests/fixtures/net_tool/）。
- 运维文档（本轮 commit 1abf20d）：docs/部署与运维.md 新增 §网络诊断工具（密钥生成/权限 0600/kid 与指纹查看/轮换与吊销、NET_TOOL_TOKEN_KEY、https base_url 与 503 口径、产物目录与登记、限流口径、审计与保留期）；README 与 .env.example 同步。
- 本文件路径：F:/SDU-Ticket-System/.wt/scanner/integration/evidence/step1/server-acceptance.md
