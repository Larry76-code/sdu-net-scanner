# sdu-net-scanner

山东大学网管会工单系统（SDU-Ticket-System）的跨平台网络诊断辅助工具。

## 当前状态

- **Step 0 已完成**：架构设计与业务逻辑（v1.1，2026-12-13）。
- 本仓库为 Step 0 归档后的干净仓库：`main` 只包含 Step 0 交付物与整理结构，不含历史提交。
- Step 1 起的所有工作应在功能分支进行，`main` 作为稳定基线。

## 目录结构

```text
sdu-net-scanner/
├── docs/
│   ├── architecture.md          # Step 0 架构设计（v1.1：通用包 + 签名配置导入）
│   └── service_logic.md         # Step 0 业务逻辑与业务逻辑图（v1.1）
├── qa/
│   └── step0/                   # Step 0 六轮问答原始记录（决策来源）
├── evidence/
│   └── step0/                   # Step 0 证据（service_logic.pdf 等）
├── .gitignore
└── README.md
```

## 关键结论（摘自 architecture.md）

- 技术栈：Tauri 2（Rust 后端 + Web 前端），一套 UI 覆盖 Windows / macOS / Android。
- 采集与探测全部走平台 API / 自研实现，**不调用系统命令**；tracert 自研。
- 下发：**通用安装包 + Ed25519 签名配置导入**（自定义协议优先、剪贴板兜底）；服务端不做二进制签名/重打包。
- 无配置时进入**独立模式**：可诊断/导出，网页登录后手动填写工单号上传。
- 报告复用工单系统 `DiagnosticReport(source=probe)`，上限 2MB，自动绑定工单。

## 下一步

- Step 1：架构精调 → 任务分段与时间排队 → 实现与主 review/测试（详见 Step 1 对话与 `docs/step1/` 产出）。
