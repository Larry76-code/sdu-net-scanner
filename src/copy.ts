import { normalizeIpcError } from "./ipc";
import type { PrecheckClassification, VerdictLevel } from "./ipc";

/**
 * 用户可见文案（严格对齐 docs/service_logic.md §6「用户可见文案（关键）」）。
 *
 * 纪律：关键文案逐字使用；动态部分（工单号/路径/域名）用函数拼装。
 * 前端不得把 IPC 错误码直接展示给用户，统一经 `describeIpcError` 映射。
 */

/** 首屏隐私说明。 */
export const PRIVACY_NOTICE =
  "本工具用于校园网故障现场诊断：会采集网卡、WiFi、位置与系统信息，并上传到你导入的工单。不会读取账号密码。";

/** 首屏-无配置（独立模式说明）。 */
export const NO_CONFIG_NOTICE =
  "当前未导入工单配置：可正常检测与导出报告，但不会自动上报。如需自动上报，请到工单页复制配置后导入。";

/** 剪贴板内容无法识别。 */
export const CLIPBOARD_INVALID = "剪贴板内容不是有效的配置链接/配置。";

/** 导入确认（BR-21）。 */
export function importConfirm(ticketNo: string, campusName: string, serverHost: string): string {
  return `已收到工单 ${ticketNo}（${campusName}）的配置，上报服务器：${serverHost}。是否导入？`;
}

/** 导入成功。 */
export function importSuccess(ticketNo: string): string {
  return `配置已导入，当前工单：${ticketNo}。`;
}

/** 导入码过期/已用（B17）。 */
export const IMPORT_CODE_EXPIRED = "配置链接已过期或已使用，请回到工单页重新复制。";

/** 验签失败（B18）。 */
export const SIGNATURE_INVALID = "配置无效或已被篡改，已拒绝导入（原配置未改变）。";

/** 配置过期（B5/§3.9）。 */
export const CONFIG_EXPIRED = "配置已过期，请回到工单页重新复制；也可直接检测后导出报告。";

/** 上报服务器不安全（ipc-contract §2.3：必须是白名单内 https 域名）。 */
export const SERVER_UNSAFE = "配置中的上报服务器地址不安全或不在白名单内，已拒绝导入。";

/** 导入时网络错误。 */
export const CONFIG_NETWORK_ERROR = "网络错误：无法连接工单服务器，请检查网络后重试。";

/** 工单已结束（无法导入/上传，§6 关键文案）。 */
export const TICKET_CLOSED = "该工单已结束，无法签发配置/上传报告。";

/** 连接引导。 */
export const CONNECT_GUIDE = "请连接校园 WiFi（sdu_net）或插入网线后再开始检测。";

/** B1 AP 离线。 */
export const AP_OFFLINE =
  "未检测到校园网信号（sdu_net），且网线未连接。请确认：①WiFi 已打开；②AP 是否通电（其他设备能否搜到 sdu_net）；③网线是否插紧；④靠近 AP 后重试。仍不行请联系值班员。";

/** B2 非校园网。 */
export const NOT_CAMPUS = "当前连接的不是校园网，请切换到 sdu_net 或插入网线。";

/** B3 无无线网卡。 */
export const NO_WIFI_ADAPTER = "未检测到无线网卡，已跳过 WiFi 扫描";

/** B4 权限被拒。 */
export const PERMISSION_DENIED =
  "未授权定位/WiFi 扫描权限，相关项未采集。可在系统设置中允许后重新检测。";

/** 测速失败（B6）。 */
export const SPEED_UNAVAILABLE = "【网络不可达，测速无法进行】";

/** 预检 A/B/C 学生说明。 */
export const PRECHECK_COPY: Readonly<Record<PrecheckClassification, string>> = {
  A: "已连上校园网，但无法访问外网：问题可能在出口或认证，不是你的设备配置问题。",
  B: "能连上 AP，但校内服务无法解析/访问：可能是 DNS、代理或时钟设置问题。",
  C: "网络接入层可能有问题：请检查 AP/网线/接口。",
};

/** 采集阶段文案（collect_progress.message 缺失时的兜底）。 */
export const STAGE_TEXT: Readonly<Record<string, string>> = {
  precheck: "正在预检网关、校内 DNS、校内站点与公网…",
  adapters: "正在读取网卡信息…",
  system: "正在读取系统信息…",
  done: "采集完成",
};

/** 上传成功（BR-11）。 */
export function uploadSuccess(code: string, ticketNo: string): string {
  return `上传成功！报告编号 ${code}，已自动关联到工单 ${ticketNo}。值班员已可查看。`;
}

/** 上传失败兜底（BR-12）。 */
export function uploadFailed(savedPath: string): string {
  return `上传失败，报告已保存到：${savedPath}。你可以登录工单系统，在工单页选择「上传离线报告」；或把文件发给值班员。`;
}

/** 独立模式导出（BR-25）。 */
export function standaloneExport(path: string): string {
  return `未导入工单配置，无法自动上报。已导出报告：${path}；请登录工单系统 →「上传离线报告」→ 选择或填写工单号上传。`;
}

/** 完成页「返回工单」链接文案（M1 无打开浏览器 IPC，先展示文案）。 */
export const RETURN_TO_TICKET =
  "返回工单：请登录工单系统 →「我的工单」→ 打开对应工单查看诊断报告。";

/** 用户取消采集（B9）。 */
export const CANCELLED_KEEP = "已取消采集，已保留已完成部分；可继续上传/导出。";

/** 网页兜底入口说明（§3.7）。 */
export const WEB_FALLBACK_GUIDE =
  "网页兜底入口：登录工单系统 → 打开自己的工单 → 「上传离线报告」→ 选择 JSON 文件；如仍无法上传，可把文件发给值班员。";

/** 切网引导。 */
export const SWITCH_NETWORK = "采集完成。请切换到手机流量或手机热点，然后点「检测网络」继续上传。";

/** 版本提示（B14）。 */
export const VERSION_PROMPT = "发现新版本，建议从下载页重新下载；当前版本仍可继续使用。";

/** 报告凭证过期（B11）。 */
export const TOKEN_EXPIRED = "报告凭证已过期，请重新复制配置。";

/** 独立模式下的手动上报提示（结果页按钮说明）。 */
export const STANDALONE_UPLOAD_HINT =
  "未导入工单配置，本次结果需手动上传：导出 JSON 后登录工单系统 →「上传离线报告」。";

/** 平台不支持（D35；ipc-contract §2.1：前端只显示"本平台暂不支持"）。 */
export const PLATFORM_UNSUPPORTED = "本平台暂不支持。";

/** 默认错误文案。 */
export const DEFAULT_ERROR_TEXT = "操作失败，请重试；若持续失败请联系值班员。";

const ERROR_TEXT: Readonly<Record<string, string>> = {
  config_invalid: SIGNATURE_INVALID,
  config_tampered: SIGNATURE_INVALID,
  config_expired: CONFIG_EXPIRED,
  config_code_expired: IMPORT_CODE_EXPIRED,
  config_code_used: IMPORT_CODE_EXPIRED,
  config_network: CONFIG_NETWORK_ERROR,
  config_server_unsafe: SERVER_UNSAFE,
  clipboard_invalid: CLIPBOARD_INVALID,
  collect_failed: "采集失败，请重试；若持续失败请联系值班员。",
  upload_failed: "上传失败，请重试；也可以导出报告后登录网页上传。",
  upload_token_expired: TOKEN_EXPIRED,
  upload_ticket_closed: TICKET_CLOSED,
  export_failed: "导出报告失败，请检查磁盘空间或权限后重试。",
  internal: "操作失败：应用内部错误，请重试。",
};

/** 把任意 IPC 错误映射为 service_logic §6 文案。 */
export function describeIpcError(error: unknown): string {
  const normalized = normalizeIpcError(error);
  return ERROR_TEXT[normalized.code] ?? DEFAULT_ERROR_TEXT;
}

/** 预检分类对应的学生说明；未知分类返回空串。 */
export function precheckCopy(classification: PrecheckClassification | null | undefined): string {
  if (classification === null || classification === undefined) {
    return "";
  }
  return PRECHECK_COPY[classification];
}

/** 报告严重级别的中文标签。 */
export function verdictLabel(verdict: VerdictLevel): string {
  switch (verdict) {
    case "ok":
      return "正常";
    case "warn":
      return "需要注意";
    case "bad":
      return "异常";
  }
}

/** 采集阶段中文名。 */
export function stageLabel(stage: string): string {
  switch (stage) {
    case "precheck":
      return "预检";
    case "adapters":
      return "网卡采集";
    case "system":
      return "系统信息";
    case "done":
      return "完成";
    default:
      return stage;
  }
}

/** 采集阶段进度文案：优先使用后端 message，缺失时用内建文案。 */
export function stageMessage(stage: string, message?: string): string {
  if (message !== undefined && message.length > 0) {
    return message;
  }
  return STAGE_TEXT[stage] ?? "正在采集…";
}

/** ISO8601 UTC → 本地可读时间；无效值原样返回。 */
export function formatDateTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  return date.toLocaleString("zh-CN", { hour12: false });
}

/** 字节数 → 可读大小。 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) {
    return "—";
  }
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}
