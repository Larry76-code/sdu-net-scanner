# sdu-net-scanner

山东大学校园网络诊断工具：学生在故障现场运行，工具自动采集网络与系统信息、探测链路质量、定位常见配置问题，并生成可上报给网管值班员的诊断报告。

Windows 桌面端已可直接使用；Android 端提供同一套诊断能力的移动版本；macOS 端尚在计划中。

## 功能一览

- **一键现场诊断**：勾选隐私同意后开始检测，自动完成预检（默认网关 / 校园 DNS / 校园站点 / 公网）、网卡与驱动、路由、WiFi 扫描与当前 AP、系统信息、定位、延迟与丢包、逐跳链路（Tracert）、网页测速等采集。
- **链路与信号可视化**：逐跳链路表（每跳地址 / RTT / 丢包 / 抖动），WiFi 列表，以及**信道分布图**（每个 AP 一条钟形曲线：横轴信道、纵轴信号强度，按 2.4G / 5G / 6G 分段，可切换频段，当前 AP 高亮）。
- **常见问题快速修复**：检测时钟偏差、系统代理可达性、DNS 可用性；在用户确认并授权后自动修复（失败自动回滚），也可只看手动步骤自行处理。
- **诊断报告与上报**：生成结构化诊断报告（JSON，含采集数据与探测结果，自动裁剪至上限），可上传绑定到工单，也可导出后网页手动上传；上传失败时保留报告并支持稍后续传。
- **工单配置导入**：通过工单页复制的配置链接（自定义 URL 协议 / 深链）、导入码或离线配置文本导入；配置经过数字签名校验，导入前二次确认；无配置时进入独立模式，仍可诊断与导出。
- **只读采集、隐私优先**：不读取账号密码；采集前展示隐私说明并要求确认；系统级修复仅在用户明确授权（系统 UAC）后执行；探测与采集不调用任何系统命令（Tracert 等全部自研）。
- **跨平台**：Windows 10/11（完整功能）与 Android（同一诊断流程，权限被拒时降级并明确标注）。

## 自行构建

### 环境要求

| 依赖            | 版本 / 说明                                                                         |
| --------------- | ----------------------------------------------------------------------------------- |
| Windows         | Windows 10 / 11（Windows 端需要 WebView2 运行时，系统一般已自带）                   |
| Rust            | 由仓库内 `rust-toolchain.toml` 固定（`1.100.1`，含 rustfmt / clippy；请勿随意升级） |
| Node.js         | 26.x（`package-lock.json` 已锁定依赖）                                              |
| Tauri CLI       | 2.13.x（`npm install` 会安装 `@tauri-apps/cli`）                                    |
| Android（可选） | JDK 21、Android SDK（API 37）、NDK 29                                               |

### 本地开发与测试

```bash
npm ci                 # 安装前端依赖
npm run dev            # 启动开发模式（Tauri + Vite）
npm run build          # 类型检查 + 前端构建
npm run test           # 前端单元/组件测试（Vitest）
npm run lint           # ESLint
npm run format:check   # Prettier 检查

cd src-tauri
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo nextest run --workspace   # 或 cargo test --workspace
```

需要真实网络环境验证的用例标记为 `#[ignore]`，可在本机按需运行：

```bash
cargo test collects_real_full_windows -- --ignored --nocapture   # 真实全量采集
cargo test real_icmp_ping_and_trace -- --ignored --nocapture     # 真实 Ping / Tracert
```

### 打包

```powershell
# Windows 便携包（生成 zip 与 SHA-256 到指定输出目录）
pwsh scripts/package-win.ps1 -Variant win11
```

Android 构建需要本机安装 Android SDK/NDK 与 JDK，按 `scripts/` 下的构建脚本执行；具体参数见脚本头部注释。

## 目录结构

```text
sdu-net-scanner/
├── docs/
│   ├── architecture.md      # 架构设计：模块边界、平台抽象、数据契约、安全与决策记录
│   └── service_logic.md     # 业务逻辑：诊断流程、判定规则、修复策略、报告与验收口径
├── src/                     # 前端：原生 TypeScript + DOM，M3 风格设计令牌
├── src-tauri/               # Rust 后端与 Tauri 配置
│   ├── src/                 # 配置/报告/上传/探测/采集/修复/平台适配/IPC
│   └── plugins/             # 移动端（Android）原生插件
├── contract/vectors/        # 跨语言契约测试向量（canonical JSON / 配置信封 / 令牌格式）
├── scripts/                 # 构建、端到端测试与验收辅助脚本
├── evidence/                # 测试与验收证据（环境、构建产物信息、端到端记录）
├── qa/                      # 需求问答与设计过程记录
└── README.md
```

> 架构细节请阅读 [docs/architecture.md](docs/architecture.md)，诊断流程与判定规则请阅读 [docs/service_logic.md](docs/service_logic.md)。

## 技术栈

| 层            | 技术                                                                                                              |
| ------------- | ----------------------------------------------------------------------------------------------------------------- |
| 桌面/移动外壳 | Tauri 2（Rust）                                                                                                   |
| 前端          | 原生 TypeScript + DOM（无前端框架），CSS 设计令牌（M3 风格）                                                      |
| 平台 API      | Windows Win32 / WinRT（网卡、路由、WLAN、定位、系统信息、注册表、Shell）；Android 通过 Tauri 移动插件调用系统 API |
| 网络探测      | 自研 ICMP / UDP 探测与逐跳链路（不调用系统命令）、LibreSpeed 协议测速                                             |
| 加密与契约    | Ed25519 配置签名校验、HMAC 上传令牌、规范化 JSON（确定性编码）                                                    |
| 测试          | Rust 单元/集成测试（nextest）、proptest 属性测试、Vitest、真实 App 端到端（WebDriver）、跨语言契约向量            |
| 构建与质量    | Cargo（fmt / clippy）、TypeScript、ESLint、Prettier、GitHub Actions                                               |

## 已完成功能

- Windows 客户端：配置导入（深链 / 导入码 / 离线文本）、真实全量采集、自研 Ping/Tracert、测速、时钟/代理/DNS 检测与提权修复、报告生成与上传/导出/续传、单实例与协议注册、打包分发。
- Android 客户端：系统采集插件（WiFi / 定位 / 蜂窝 / 连通性 / 系统信息 / 权限）、移动端探测降级（无 ICMP 权限时走 UDP）、深链与剪贴板导入、仅引导式修复；已在 Android 模拟器完成安装、权限、采集与上传全流程验证。
- 服务端（配套工单系统仓库）：配置签发、上传校验与幂等、诊断报告研判、工单展示、网页手动上传、运维文档等。
- 质量保障：Rust 250+ 测试、前端 150+ 测试、属性测试（proptest / Hypothesis）、真实 App 端到端自动化、静态检查与依赖审计；GitHub Actions 持续集成。

## 待完成功能

- **macOS 客户端支持**：平台抽象已预留，原生采集/探测/修复与打包尚未实现。
- **Android 真机验证**：WiFi / BSSID / 蜂窝小区等真实硬件数据需在真机补充验证（模拟器上为模拟值）。
- **Windows 10 真机验证**：打包流程已支持内置固定版本 WebView2 运行时，但尚未在 Windows 10 实机验证。
- **持续模糊测试**：当前以属性测试覆盖契约边界，长期的 fuzz 回归可进一步加强。
- **服务端上线配置**：正式域名与生产密钥由部署环境注入，仓库内为测试用占位配置。

## 如何参与开发

1. **分支与提交**：从 `main` 切功能分支开发，通过 Pull Request 合并；提交信息使用 `feat/fix/docs/test/refactor` 前缀，说明改了什么与为什么。
2. **工具链冻结**：Rust 版本与前端依赖版本已锁定（`rust-toolchain.toml` / `package-lock.json`），请勿随意升级或降级；确需变更请在 PR 中说明原因与影响。
3. **测试要求**：改动需补充对应测试；提 PR 前本地至少跑通 `npm run test`、`npm run build`、`npm run lint`、`npm run format:check` 与 `cargo fmt/clippy/nextest`（CI 会执行同样的门禁）。
4. **不调用系统命令**：采集、探测与修复必须通过平台 API 或自研实现完成，不得通过 shell 调用系统命令（既为保证可移植性，也为避免引入注入风险）。
5. **密钥与隐私**：不得提交任何私钥、令牌、证书、签名密钥或凭据；采集前必须展示隐私说明并取得用户确认，不读取账号密码。
6. **契约与文档**：涉及配置格式、报告结构、IPC 命令或判定规则的改动，需同步更新 `docs/architecture.md` / `docs/service_logic.md` 与测试向量；跨语言契约以 `contract/vectors/` 为准。
7. **平台降级**：新增平台能力时提供明确降级路径（如权限被拒、无对应硬件），并在 UI 中标注“未采集/不可用”，不得静默失败。

## 许可证

本项目为山东大学网管会内部工具，未开源授权（UNLICENSED）。
