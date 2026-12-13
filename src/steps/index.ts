/** 向导步骤标识（对应 service_logic 中的学生向导流程）。 */
export type StepId =
  "import" | "connect" | "precheck" | "collect" | "result" | "fix" | "upload" | "done";

/** 向导步骤定义；T14/T18 在此扩展具体页面与交互。 */
export interface StepDefinition {
  readonly id: StepId;
  readonly title: string;
  readonly description: string;
}

/** 学生向导的固定步骤顺序（单模式，不暴露高级参数）。 */
export const WIZARD_STEPS: readonly StepDefinition[] = [
  {
    id: "import",
    title: "导入配置",
    description: "通过工单链接、深链或剪贴板导入已签名的诊断配置。",
  },
  { id: "connect", title: "连接检查", description: "确认当前网络接入方式与校园网认证状态。" },
  { id: "precheck", title: "预检", description: "依次检查网关、校内 DNS、校内站点与公网连通性。" },
  { id: "collect", title: "信息采集", description: "只读采集网卡、WiFi、定位与系统信息。" },
  { id: "result", title: "结果确认", description: "查看采集与探测结果，了解问题可能所在。" },
  { id: "fix", title: "快速修复", description: "按提示逐项修复时钟、代理与 DNS 配置。" },
  { id: "upload", title: "上传报告", description: "在可联网网络下上传诊断报告；失败可导出兜底。" },
  { id: "done", title: "完成", description: "查看工单号与后续处理指引。" },
];

/**
 * 页面标识（T14 最小 UI + T18 全量 UI）。
 *
 * 与 §2.2 的 8 步向导不是一一对应：「连接检查 + 预检」合并为 detect，
 * 采集进度（collect）、结果摘要（result）、快速修复（fix）、上传/导出结果（upload）
 * 分开；import 为导入确认页，settings 为设置/关于页。
 */
export type ScreenId = "detect" | "import" | "collect" | "result" | "fix" | "upload" | "settings";

/** 页面标题（用于文档标题与页头提示）。 */
export interface ScreenDefinition {
  readonly id: ScreenId;
  readonly title: string;
}

/** 页面清单（页头标题）。 */
export const SCREENS: readonly ScreenDefinition[] = [
  { id: "detect", title: "连接检查" },
  { id: "import", title: "导入配置" },
  { id: "collect", title: "信息采集" },
  { id: "result", title: "结果摘要" },
  { id: "fix", title: "快速修复" },
  { id: "upload", title: "上传结果" },
  { id: "settings", title: "设置与关于" },
];
