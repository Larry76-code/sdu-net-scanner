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

/** 页脚隐私说明（与首屏一致：只上传到用户自己导入的工单）。 */
export const FOOTER_PRIVACY = "仅上传到你导入的工单 · 不读取账号密码";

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

/** 协议未注册/被安全软件拦截（B15；service_logic §6 逐字）。 */
export const PROTOCOL_NOT_REGISTERED = "无法直接打开工具，请复制配置后在工具内点『从剪贴板导入』。";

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

/** 预检 ok/A/B/C 学生说明（D44 第 4 态 ok 为正常）。 */
export const PRECHECK_COPY: Readonly<Record<PrecheckClassification, string>> = {
  ok: "网络连接正常：网关、校内 DNS、校内站点与公网均可达。",
  A: "已连上校园网，但无法访问外网：问题可能在出口或认证，不是你的设备配置问题。",
  B: "能连上 AP，但校内服务无法解析/访问：可能是 DNS、代理或时钟设置问题。",
  C: "网络接入层可能有问题：请检查 AP/网线/接口。",
};

/** 采集阶段文案（collect_progress.message 缺失时的兜底）。 */
export const STAGE_TEXT: Readonly<Record<string, string>> = {
  precheck: "正在预检网关、校内 DNS、校内站点与公网…",
  adapters: "正在读取网卡信息…",
  system: "正在读取系统信息…",
  wifi: "正在扫描周边 WiFi…",
  location: "正在获取定位信息…",
  perf: "正在测量延迟、抖动与丢包…",
  traceroute: "正在探测链路（Tracert）…",
  speed: "正在测速…",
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

/** 上传响应异常（ok=true 但缺报告编号）且无兜底保存路径时的说明。 */
export const UPLOAD_FAILED_NO_PATH =
  "上传失败：未获取到报告编号，也未拿到本地兜底路径。请重试上传，或导出报告后登录工单系统选择「上传离线报告」。";

/** 独立模式导出（BR-25）。 */
export function standaloneExport(path: string): string {
  return `未导入工单配置，无法自动上报。已导出报告：${path}；请登录工单系统 →「上传离线报告」→ 选择或填写工单号上传。`;
}

/** 完成页「返回工单」链接文案（M1 无打开浏览器 IPC，先展示文案）。 */
export const RETURN_TO_TICKET =
  "返回工单：请登录工单系统 →「我的工单」→ 打开对应工单查看诊断报告。";

/** 有 ticket_url 时的工单链接操作提示（T19：opener 打开 + 复制兜底）。 */
export const TICKET_LINK_HINT =
  "点击「打开工单」在系统浏览器中打开（需先在工单系统登录）；打不开时可复制链接手动打开。";

/** 工单链接不安全（非 https / 不在白名单域）：阻止打开（T19）。 */
export const TICKET_OPEN_BLOCKED =
  "工单链接不是 https 或不在白名单域，已阻止打开；请复制链接手动打开。";

/** 打开工单失败（系统浏览器不可用等）：降级为复制链接（T19）。 */
export const TICKET_OPEN_FAILED = "打开浏览器失败，请复制链接手动打开。";

/** 发现未上传报告（A18/B10）：首屏提示与三个动作说明。 */
export const PENDING_REPORT_PROMPT =
  "发现上次未上传的报告。继续上传会复用同一份报告（报告编号不变）；重新采集会开始新的检测（原报告文件保留，新报告生成后会替换它）；丢弃会删除本机保存的报告。";

/** 未上传报告的工单号缺失时展示（独立模式导出）。 */
export const PENDING_REPORT_NO_TICKET = "未知（独立模式导出）";

/** 丢弃未上传报告成功（A18）。 */
export const PENDING_REPORT_DISCARDED = "已丢弃未上传报告。";

/** 重新采集前需先同意隐私说明（A18）。 */
export const PENDING_REPORT_RESTART_NEED_CONSENT = "请先勾选知情同意，再开始重新采集。";

/** 继续上传失败（保留 pending）时的兜底文案（复用 BR-12）。 */
export function pendingReportContinueFailed(savedPath: string): string {
  return savedPath.length > 0 ? uploadFailed(savedPath) : UPLOAD_FAILED_NO_PATH;
}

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
  config_ticket_closed: TICKET_CLOSED,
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
    case "wifi":
      return "WiFi 扫描";
    case "location":
      return "定位";
    case "perf":
      return "延迟/丢包";
    case "traceroute":
      return "链路探测";
    case "speed":
      return "测速";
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

/* ---------------------------------------------------------------------------
 * M2（Windows 全量）文案（service_logic §6 逐字）
 * ------------------------------------------------------------------------- */

/** 时钟异常标题（§6 逐字）。 */
export const CLOCK_ABNORMAL = "【时钟不正确】";

/** 时钟偏差说明（§6：设备时间与服务器相差 N 秒，可能导致认证/证书失败。）。 */
export function clockAbnormalDetail(skewSec: number): string {
  const value = Math.round(Math.abs(skewSec));
  return "设备时间与服务器相差 " + String(value) + " 秒，可能导致认证/证书失败。";
}

/** 代理不可达标题（§6 逐字）。 */
export const PROXY_UNREACHABLE = "【代理不可达】";

/** 代理提示（§6 逐字）。 */
export const PROXY_UNREACHABLE_DETAIL =
  "代理服务器不可达。建议选择【禁用代理】；除非你知道自己在做什么，否则不要手动填写新代理。";

/** DNS 不可用标题（§6 逐字）。 */
export const DNS_UNAVAILABLE = "【DNS 不可用】";

/** DNS 提示（§6 逐字）。 */
export const DNS_UNAVAILABLE_DETAIL =
  "当前 DNS 全部不可用，请选择预设或自定义 DNS（会先验证可达）。";

/** DoH/DoT 提示（§6 逐字；只提示，不自动改浏览器设置）。 */
export const DOH_HINT =
  "检测到你正在使用加密 DNS（DoH/DoT）。校园网内可能导致解析异常，如诊断不完整可临时关闭后再试。";

/** 修复成功（时钟同步，§6 逐字）。 */
export const CLOCK_FIXED = "已同步系统时间。";

/** 修复项手动步骤（§3.6；修复失败/被拒时展示）。 */
export const FIX_MANUAL_STEPS: Readonly<Record<string, string>> = {
  clock: "设置 → 日期和时间 → 打开「自动设置时间」后重新检测",
  proxy: "设置 → 网络和 Internet → 代理 → 关闭手动代理或修改代理服务器",
  dns: "设置 → 网络和 Internet → WLAN/以太网 → 硬件属性 → DNS 服务器分配 → 设为自动或使用预设 DNS",
};

/** 修复失败/未完成文案（§6：修复未完成：<原因>。可手动：<步骤>。）。 */
export function fixIncomplete(reason: string, key: string): string {
  const steps = FIX_MANUAL_STEPS[key] ?? "在系统设置中检查相关配置后重试";
  return "修复未完成：" + reason + "。可手动：" + steps + "。";
}

/** 已跳过某项修复。 */
export const FIX_SKIPPED = "已跳过该项修复。";

/** 修复失败后已回滚（§2A.3 restored=true）。 */
export const FIX_RESTORED = "已自动回滚为原配置。";

/** Android 仅引导（无提权能力，§2A.2）。 */
export const FIX_GUIDE_ONLY = "当前平台仅支持检测与引导，请在系统设置中手动修改。";

/** 手动定位保存成功。 */
export const MANUAL_LOCATION_SAVED = "已保存手动定位信息。";

/** 手动定位保存失败。 */
export const MANUAL_LOCATION_FAILED = "保存手动定位失败，请重试。";

/** 隐私知情同意提示（§6 首屏 + §11.4）。 */
export const PRIVACY_CONSENT_LABEL =
  "我已阅读隐私说明，同意开始检测（全程只读采集，不含账号密码）。";

/** 未同意隐私说明时的提示。 */
export const CONSENT_REQUIRED = "请先阅读隐私说明并勾选同意后再开始检测。";

/** M2 采集失败降级为最小采集的提示（BR-05：单项失败降级不阻断）。 */
export const COLLECT_DEGRADED =
  "完整采集未完成，已展示最小采集结果；可重试完整检测，或继续上报现有结果。";

/** 取消采集进行中的提示。 */
export const CANCELLING = "正在取消采集，已完成的阶段会保留…";

/** 取消采集请求失败（后端可能已结束）。 */
export const CANCEL_FAILED = "取消失败，采集可能仍在进行；可等待完成后再操作。";

/** 网卡类型中文名。 */
export const ADAPTER_TYPE_LABEL: Readonly<Record<string, string>> = {
  wifi: "无线",
  ethernet: "以太网",
  virtual: "虚拟",
  vpn: "VPN",
};

/** 定位来源中文名。 */
export const LOCATION_SOURCE_LABEL: Readonly<Record<string, string>> = {
  system: "系统定位",
  cell: "基站定位",
  wifi: "WiFi 定位",
  ip: "IP 归属",
  manual: "手动选择",
};

/** 系统设备类型中文名。 */
export const DEVICE_TYPE_LABEL: Readonly<Record<string, string>> = {
  laptop: "笔记本",
  desktop: "台式机",
  phone: "手机",
};

/** 接入方式字段名（A03：结果页「结论摘要」展示）。 */
export const ACCESS_FIELD_LABEL = "接入方式";

/**
 * 接入方式中文标签（A03）。
 *
 * 取值以 Rust `collect::full::classify_access` 实际返回值为准：
 * campus_wifi / campus_wired / not_campus / ap_offline / no_network；
 * 未知值原样显示，避免丢失诊断信息。
 */
export function accessLabel(access: string): string {
  switch (access) {
    case "campus_wifi":
      return "校园 WiFi";
    case "campus_wired":
      return "校园有线";
    case "not_campus":
      return "非校园网（not_campus）";
    case "ap_offline":
      return "AP 离线";
    case "no_network":
      return "无可用网络";
    default:
      return access;
  }
}

/** 系统信息采集失败提示（A06；不渲染 0 核/0MB/0GB）。 */
export const SYSTEM_COLLECT_FAILED = "系统信息采集失败（可重试）";

/** 打开结果所在文件夹按钮文案（独立模式导出卡片）。 */
export const REVEAL_FOLDER_LABEL = "打开结果所在文件夹";

/** 打开结果所在文件夹失败提示（功能请求 4）。 */
export function revealFailed(path: string): string {
  return "无法打开文件夹，路径：" + path;
}

/** kbps 整数速率 → 可读文本（显示层换算，契约数据始终为整数 kbps）。 */
export function formatKbps(kbps: number): string {
  if (!Number.isFinite(kbps) || kbps < 0) {
    return "—";
  }
  if (kbps >= 1000) {
    return (kbps / 1000).toFixed(1) + " Mbps";
  }
  return String(kbps) + " kbps";
}

/** 与服务器时间偏差（秒）→ 可读文本。 */
export function formatSkew(seconds: number): string {
  if (!Number.isFinite(seconds)) {
    return "—";
  }
  const value = Math.round(seconds);
  return (value > 0 ? "+" : "") + String(value) + " 秒";
}

/** RSSI（dBm）→ 可读文本。 */
export function formatRssi(dbm: number): string {
  if (!Number.isFinite(dbm)) {
    return "—";
  }
  return String(Math.round(dbm)) + " dBm";
}

/** 时长（秒）→ 可读文本。 */
export function formatUptime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) {
    return "—";
  }
  const total = Math.floor(seconds);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  if (days > 0) {
    return String(days) + " 天 " + String(hours) + " 小时";
  }
  if (hours > 0) {
    return String(hours) + " 小时 " + String(minutes) + " 分";
  }
  return String(minutes) + " 分";
}

/** E6 坐标 + 分米精度 → 可读定位描述。 */
export function formatLocationFix(latE6: number, lngE6: number, accuracyDm: number): string {
  if (!Number.isFinite(latE6) || !Number.isFinite(lngE6)) {
    return "—";
  }
  const lat = (latE6 / 1000000).toFixed(6);
  const lng = (lngE6 / 1000000).toFixed(6);
  const accuracy = Number.isFinite(accuracyDm)
    ? "精度约 " + String(Math.round(accuracyDm / 10)) + " 米"
    : "精度未知";
  return lat + ", " + lng + "（" + accuracy + "）";
}

/** 手动定位 → 可读文本。 */
export function formatManualLocation(campusName: string, building: string, room: string): string {
  const parts = [campusName, building, room].filter((part) => part.length > 0);
  return parts.length > 0 ? parts.join(" / ") : "未填写";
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
