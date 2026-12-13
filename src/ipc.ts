import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/**
 * IPC 契约封装（严格对齐 docs/step1/ipc-contract.md）。
 *
 * - 命令名/参数/返回字段一律 snake_case，与 Rust 端 serde 默认序列化一致；
 * - Tauri 环境缺失（Vitest/jsdom/浏览器预览）时通过可注入的 `invoke`/`subscribe`
 *   边界降级：默认实现先检查 `isTauri()`，不在 Tauri 中时抛 `IpcError("internal")`；
 * - 命令错误统一归一化为 `IpcError`（code + message），供 UI 映射 service_logic §6 文案。
 */

/** 采集进度事件名（ipc-contract §3）。 */
export const EVENT_COLLECT_PROGRESS = "collect_progress";
/** 深链/剪贴板收到配置时的事件名（ipc-contract §3）。 */
export const EVENT_IMPORT_PENDING = "import_pending";
/** 深链/剪贴板导入失败事件名（payload 只含错误码，不携带 URL/导入码；§3）。 */
export const EVENT_IMPORT_FAILED = "import_failed";
/** 启动时发现未上报报告事件名（A18/B10 续传提示；payload {bytes,ticket_no,created_at}）。 */
export const EVENT_PENDING_REPORT_FOUND = "pending_report_found";

/** 平台支持状态；macOS 构建返回 unsupported（D35，前端只显示"本平台暂不支持"）。 */
export type PlatformStatus =
  { readonly kind: "supported" } | { readonly kind: "unsupported"; readonly reason: string };

/** `app_info` 命令返回结构（与 Rust 端 `AppInfo` 保持一致）。 */
export interface AppInfo {
  readonly name: string;
  readonly version: string;
  readonly platform: string;
  /** 平台支持状态（ipc-contract §2.1 必填；macOS 构建返回 unsupported，D35）。 */
  readonly platform_status: PlatformStatus;
}

/** 配置模式：已导入工单配置 / 独立模式。 */
export type ConfigMode = "standalone" | "configured";

/** `config_current` 返回的当前配置（无配置时为 null）。 */
export interface CurrentConfig {
  readonly ticket_no: string;
  readonly campus_code: string;
  readonly campus_name: string;
  readonly server_host: string;
  readonly expires_at: string;
  readonly kid: string;
  readonly mode: ConfigMode;
}

/** 导入来源：导入码深链 / 离线签名配置 / 裸导入码。 */
export type ImportKind = "import_code_link" | "offline_envelope" | "raw_code";

/** `config_import_preview` 返回的导入预览（不落盘）。 */
export interface ImportPreview {
  readonly import_id: string;
  readonly kind: ImportKind;
  readonly ticket_no: string;
  readonly campus_code: string;
  readonly campus_name: string;
  readonly server_host: string;
  readonly expires_at: string;
  readonly kid: string;
  readonly requires_network: boolean;
  readonly warnings: readonly string[];
}

/**
 * 预检分类（architecture §6.1 / D44）：ok=四层全部可达（正常），
 * A/B/C 为异常分支；服务端 analyzer 与 UI 均以该字段判定正常/异常。
 */
export type PrecheckClassification = "ok" | "A" | "B" | "C";

/** 预检单层结果。 */
export interface PrecheckStep {
  readonly key: string;
  readonly ok: boolean;
  readonly rtt_ms?: number | null;
  readonly error?: string | null;
}

/** 预检结果（网卡 + 系统信息一起由 collect_minimal 返回）。 */
export interface PrecheckResult {
  readonly classification: PrecheckClassification;
  readonly steps: readonly PrecheckStep[];
}

/** 网卡信息（M1 最小采集）。 */
export interface CollectAdapter {
  readonly name: string;
  readonly type: string;
  readonly mac?: string;
  readonly ipv4: readonly string[];
  readonly gateway?: string | null;
  readonly dns: readonly string[];
}

/** 系统信息摘要（M1 最小采集）。 */
export interface CollectSystem {
  readonly os_name: string;
  readonly os_version: string;
  readonly arch: string;
}

/** `collect_minimal` 返回的最小采集结果。 */
export interface CollectSummary {
  readonly run_id: string;
  readonly started_at: string;
  readonly finished_at: string;
  readonly precheck: PrecheckResult;
  readonly adapters: readonly CollectAdapter[];
  readonly system: CollectSystem;
  readonly cancelled?: boolean;
}

/**
 * 采集阶段（collect_progress.stage，ipc-contract §2A.1/§3）。
 *
 * M1 只有 precheck/adapters/system/done；M2 全量采集扩展为 9 个阶段，
 * 顺序即 UI 进度展示顺序：precheck → adapters → system → wifi → location →
 * perf → traceroute → speed → done。
 */
export type CollectStage =
  | "precheck"
  | "adapters"
  | "system"
  | "wifi"
  | "location"
  | "perf"
  | "traceroute"
  | "speed"
  | "done";

/** `collect_progress` 事件 payload。 */
export interface CollectProgress {
  readonly run_id: string;
  readonly stage: CollectStage;
  readonly pct: number;
  readonly message: string;
}

/** `import_pending` 事件 payload。 */
export interface ImportPendingPayload {
  readonly import_id: string;
  readonly preview: ImportPreview;
}

/** 最近一次未上传报告信息（A18 续传提示；pending_report_get 返回，无报告为 null）。 */
export interface PendingReportInfo {
  readonly bytes: number;
  readonly hash: string;
  readonly ticket_no: string | null;
  readonly created_at: string;
  readonly path: string;
}

/** `pending_report_found` 事件 payload（只含前端提示所需字段）。 */
export interface PendingReportFoundPayload {
  readonly bytes: number;
  readonly ticket_no: string | null;
  readonly created_at: string;
}

/** `import_failed` 事件 payload（只含错误码，不含 URL/导入码等敏感信息）。 */
export interface ImportFailedPayload {
  readonly code: string;
}

/** `pending_report_discard` 返回。 */
export interface PendingReportDiscardResult {
  readonly ok: boolean;
  readonly cleared: boolean;
}

/** 报告严重级别（服务端分析结果）。 */
export type VerdictLevel = "ok" | "warn" | "bad";

/** IPC 错误 payload（AppError 序列化形态，ipc-contract §1）。 */
export interface AppErrorPayload {
  readonly code: string;
  readonly message: string;
}

/** `report_build_and_upload` 成功返回。 */
export interface UploadSuccess {
  readonly ok: true;
  readonly code: string;
  readonly ticket_no: string;
  readonly verdict_level: VerdictLevel;
  readonly summary: string;
  readonly issue_count: number;
  readonly report_bytes: number;
  readonly report_hash: string;
  /** 工单详情页相对路径（服务端可省略；有值时上传结果页展示可复制链接）。 */
  readonly ticket_url?: string;
}

/** `report_build_and_upload` 失败返回：已保存 JSON 兜底（BR-12）。 */
export interface UploadFailure {
  readonly ok: false;
  readonly saved_path: string;
  readonly error: AppErrorPayload;
}

/** `report_build_and_upload` 的联合返回。 */
export type UploadResult = UploadSuccess | UploadFailure;

/** `report_export` 返回（独立模式/上传失败兜底）。 */
export interface ExportResult {
  readonly path: string;
  readonly bytes: number;
}

/** `version_check` 返回；失败时返回 null（静默降级）。 */
export interface VersionCheck {
  readonly latest: string;
  readonly min_supported: string;
  readonly download_page: string;
  /** 服务端可选下发的新默认服务地址；无更新时为 null（ipc-contract §2.9）。 */
  readonly default_base_url: string | null;
}

/** 上传成功响应是否可用：ok=true 且 code 为非空字符串（缺 code 按失败处理）。 */
export function isUsableUploadSuccess(result: UploadResult): result is UploadSuccess {
  return result.ok === true && typeof result.code === "string" && result.code.trim().length > 0;
}

/* ---------------------------------------------------------------------------
 * M2（Windows 全量）命令类型（ipc-contract §2A）
 *
 * 纪律：字段名一律 snake_case；时间 ISO8601；禁止 float——坐标精度用
 * accuracy_dm（分米）、速率用 link_speed_kbps / down_kbps（千比特每秒）等整数表示。
 * ------------------------------------------------------------------------- */

/** 采集目标（collect_full 的 targets 参数，ipc-contract §2A.1）。 */
export interface CollectTarget {
  readonly key: string;
  readonly host: string;
}

/** collect_full 可选参数；timeout_ms 默认 90000。 */
export interface CollectFullOptions {
  readonly targets?: readonly CollectTarget[];
  readonly timeoutMs?: number;
}

/** 网卡类型。 */
export type AdapterType = "wifi" | "ethernet" | "virtual" | "vpn";

/** 网卡状态。 */
export type AdapterStatus = "up" | "down";

/** 网卡驱动信息。 */
export interface AdapterDriver {
  readonly name: string;
  readonly version: string;
  readonly date: string;
}

/** M2 网卡信息（§2A.1 network.adapters）。 */
export interface NetworkAdapter {
  readonly name: string;
  readonly type: AdapterType;
  readonly mac: string;
  readonly driver?: AdapterDriver | null;
  readonly status: AdapterStatus;
  /** 链路协商速率（kbps，整数；禁止 float）。 */
  readonly link_speed_kbps: number;
  readonly ipv4: readonly string[];
  readonly gateway: string | null;
  readonly dns: readonly string[];
  readonly mtu: number;
  readonly is_virtual: boolean;
}

/** 路由表条目。 */
export interface RouteEntry {
  readonly dst: string;
  readonly gateway: string;
  readonly iface: string;
  readonly metric: number;
}

/** 代理类型。 */
export type ProxyType = "http" | "socks" | "pac";

/** 系统代理状态（§2A.1 network.proxy）。 */
export interface ProxyInfo {
  readonly enabled: boolean;
  readonly type: ProxyType;
  readonly host: string;
  readonly port: number;
  readonly pac: string;
  readonly sources: readonly string[];
  readonly reachable: boolean;
}

/** 单个 DNS 服务器的可用性探测。 */
export interface DnsQuery {
  readonly server: string;
  readonly ok: boolean;
  readonly rtt_ms: number;
}

/** DoH/DoT 检测结果（只提示，不自动修改）。 */
export interface DohInfo {
  readonly detected: boolean;
  readonly evidence: readonly string[];
}

/** DNS 状态（§2A.1 network.dns）。 */
export interface DnsInfo {
  readonly servers: readonly string[];
  readonly queries: readonly DnsQuery[];
  readonly doh: DohInfo;
}

/** 接入分类（A03：collect::full::classify_access 的实际返回值，报告同名字段落盘）。 */
export type NetworkAccess =
  "campus_wifi" | "campus_wired" | "not_campus" | "ap_offline" | "no_network";

/** 网络分区（§2A.1 network）。 */
export interface NetworkInfo {
  /** 接入方式（A03）：campus_wifi / campus_wired / not_campus / ap_offline / no_network。 */
  readonly access: NetworkAccess | string;
  readonly adapters: readonly NetworkAdapter[];
  readonly routes: readonly RouteEntry[];
  readonly proxy: ProxyInfo;
  readonly dns: DnsInfo;
}

/** WiFi 扫描状态：ok / 权限被拒（B4）/ 无无线网卡（B3）。 */
export type WifiScanStatus = "ok" | "denied" | "no_hardware";

/** WiFi 频段标记。 */
export type WifiBand = "2.4G" | "5G" | "6G";

/** 当前连接的 AP（§2A.1 wifi.current）。 */
export interface WifiCurrentAp {
  readonly ssid: string;
  readonly bssid: string;
  readonly rssi_dbm: number;
  readonly frequency_mhz: number;
  readonly channel: number;
  readonly width_mhz: number;
  readonly standard: string;
  readonly security: string;
  /** 协商速率（kbps，整数；禁止 float）。 */
  readonly link_speed_kbps: number;
}

/** 周边 AP 扫描条目（§2A.1 wifi.scan[]）。 */
export interface WifiScanEntry {
  readonly ssid: string;
  readonly bssid: string;
  readonly rssi_dbm: number;
  readonly frequency_mhz: number;
  readonly band: WifiBand;
  readonly channel: number;
  readonly width_mhz: number;
  readonly standard: string;
  readonly security: string;
  readonly hidden: boolean;
}

/** WiFi 分区（§2A.1 wifi）。 */
export interface WifiInfo {
  readonly scan_status: WifiScanStatus;
  readonly current: WifiCurrentAp | null;
  readonly scan: readonly WifiScanEntry[];
}

/** 定位来源：系统定位 / 基站 / WiFi / IP 归属 / 手动。 */
export type LocationSource = "system" | "cell" | "wifi" | "ip" | "manual";

/** 单次定位结果（§2A.1 location.primary；坐标为 E6 整数，精度为分米）。 */
export interface LocationFix {
  readonly source: LocationSource;
  readonly lat_e6: number;
  readonly lng_e6: number;
  readonly accuracy_dm: number;
  readonly timestamp: string;
}

/** 其他定位来源（同一份报告保留全部来源，不做合并覆盖）。 */
export interface LocationSourceEntry {
  readonly source: LocationSource;
  readonly lat_e6?: number;
  readonly lng_e6?: number;
  readonly accuracy_dm?: number;
  readonly timestamp?: string;
  readonly detail?: string;
}

/** 手动兜底定位（校区/楼栋/房间）。 */
export interface LocationManual {
  readonly campus_code: string;
  readonly building: string;
  readonly room: string;
}

/** 定位分区（§2A.1 location）。 */
export interface LocationInfo {
  readonly primary: LocationFix | null;
  readonly all_sources: readonly LocationSourceEntry[];
  readonly manual: LocationManual | null;
  readonly ap_fingerprint: string | null;
}

/** 设备类型。 */
export type DeviceType = "laptop" | "desktop" | "phone";

/** 设备信息（不含序列号）。 */
export interface SystemDevice {
  readonly manufacturer: string;
  readonly model: string;
  readonly type: DeviceType;
}

/** CPU 信息。 */
export interface SystemCpu {
  readonly model: string;
  readonly arch: string;
  readonly cores_physical: number;
  readonly cores_logical: number;
}

/** 电池信息。 */
export interface SystemBattery {
  readonly present: boolean;
  readonly percent: number;
  readonly charging: boolean;
}

/** 操作系统信息。 */
export interface SystemOs {
  readonly name: string;
  readonly version: string;
  readonly build: string;
  readonly vm: boolean;
}

/** 时间/时区信息；skew_sec 为与服务器时间偏差（秒）。 */
export interface SystemTimeInfo {
  readonly timezone: string;
  readonly local: string;
  readonly utc_offset_min: number;
  readonly skew_sec: number;
  readonly uptime_seconds: number;
}

/** 显示/语言信息。 */
export interface SystemDisplay {
  readonly screen: string;
  readonly language: string;
}

/** M2 系统信息分区（§2A.1 system）。 */
export interface SystemInfo {
  /**
   * 系统信息采集失败原因（A06；成功为 null）。
   * 非空时 UI 只显示「系统信息采集失败（可重试）」，不得把默认 0 值当真实值渲染。
   */
  readonly collect_error: string | null;
  readonly device: SystemDevice;
  readonly cpu: SystemCpu;
  readonly memory_total_mb: number;
  readonly disk_total_gb: number;
  readonly disk_free_gb: number;
  readonly gpu: string;
  readonly battery: SystemBattery;
  readonly os: SystemOs;
  readonly time: SystemTimeInfo;
  readonly display: SystemDisplay;
}

/** 探测方式：ICMP，或以 TCP 兜底（ICMP 被屏蔽时）。 */
export type PerfMethod = "icmp" | "tcp";

/** 延迟/抖动/丢包统计（§2A.1 perf.targets[]）。 */
export interface PerfTarget {
  readonly key: string;
  readonly host: string;
  readonly method: PerfMethod;
  readonly sent: number;
  readonly received: number;
  readonly loss_pct: number;
  readonly min_ms: number;
  readonly median_ms: number;
  readonly p90_ms: number;
  readonly max_ms: number;
  readonly jitter_ms: number;
}

/** 延迟分区（§2A.1 perf）。 */
export interface PerfInfo {
  readonly targets: readonly PerfTarget[];
}

/** Tracert 地址族。 */
export type TraceFamily = "v4" | "v6";

/** Tracert 探测方式。 */
export type TraceMethod = "icmp" | "udp";

/** 单跳统计（addrs 为空表示该跳超时，UI 以 * 行展示）。 */
export interface TraceHop {
  readonly ttl: number;
  readonly addrs: readonly string[];
  readonly sent: number;
  readonly recv: number;
  readonly loss_pct: number;
  readonly min_ms: number;
  readonly median_ms: number;
  readonly max_ms: number;
  readonly jitter_ms: number;
}

/** 单个目标的 Tracert 结果（§2A.1 traceroute[]）。 */
export interface TracerouteResult {
  readonly key: string;
  readonly target: string;
  readonly family: TraceFamily;
  readonly method: TraceMethod;
  readonly reached: boolean;
  readonly hops: readonly TraceHop[];
}

/** 测速状态：ok / 不可达（B6）/ 跳过。 */
export type SpeedStatus = "ok" | "unreachable" | "skipped";

/** 测速分区（§2A.1 speed；速率为 kbps 整数，禁止 float）。 */
export interface SpeedResult {
  readonly status: SpeedStatus;
  readonly down_kbps: number;
  readonly up_kbps: number;
  readonly ping_ms: number;
  readonly jitter_ms: number;
  readonly server: string;
  readonly elapsed_ms: number;
}

/** collect_full 返回的 M2 全量采集结果（§2A.1）。 */
export interface CollectFull {
  readonly run_id: string;
  readonly started_at: string;
  readonly finished_at: string;
  readonly cancelled: boolean;
  readonly precheck: PrecheckResult;
  readonly network: NetworkInfo;
  readonly wifi: WifiInfo;
  readonly location: LocationInfo;
  readonly system: SystemInfo;
  readonly perf: PerfInfo;
  readonly traceroute: readonly TracerouteResult[];
  readonly speed: SpeedResult;
}

/** cancel_collect 返回（§2A.1：已完成的阶段保留，B9）。 */
export interface CancelCollectResult {
  readonly cancelled: boolean;
}

/** 修复项标识（时钟 / 代理 / DNS）。 */
export type FixKey = "clock" | "proxy" | "dns";

/** fix_detect 的 detected 字段（不同 key 的字段不同，按 key 读取）。 */
export interface FixDetected {
  /** clock：与服务器时间偏差（秒）。 */
  readonly skew_sec?: number;
  /** proxy：是否启用了代理。 */
  readonly enabled?: boolean;
  /** proxy：代理是否可达。 */
  readonly reachable?: boolean;
  /** dns：当前系统 DNS 列表。 */
  readonly servers?: readonly string[];
  /** dns：所有系统 DNS 是否可用（全部失败为 false）。 */
  readonly ok?: boolean;
}

/** 修复选项（§2A.2）。 */
export interface FixOption {
  readonly id: string;
  readonly label: string;
  /** 需要用户输入时的提示（如 host:port / ip）。 */
  readonly requires_value?: string;
  /** 预设可选值（如 DNS 预设服务器列表）。 */
  readonly values?: readonly string[];
}

/** fix_detect 返回的单项检测结果（§2A.2）。 */
export interface FixDetectItem {
  readonly key: FixKey;
  readonly abnormal: boolean;
  readonly detected: FixDetected;
  readonly needs_privilege: boolean;
  readonly options: readonly FixOption[];
}

/** fix_apply 结果枚举（§2A.3）。 */
export type FixApplyStatus = "fixed" | "changed" | "disabled" | "failed" | "denied" | "skipped";

/** fix_apply 返回（§2A.3；restored=true 表示失败/取消后已回滚原值）。 */
export interface FixApplyResult {
  readonly key: FixKey;
  readonly result: FixApplyStatus;
  readonly detail: string;
  readonly original: FixDetected;
  readonly restored: boolean;
}

/** fix_apply 入参（§2A.3）。 */
export interface FixApplyRequest {
  readonly key: FixKey;
  readonly optionId: string;
  readonly value?: string;
}

/** location_manual_set 返回（§2A.4）。 */
export interface LocationManualResult {
  readonly ok: boolean;
}

/** 事件解绑函数。 */
export type Unlisten = () => void;

/** IPC 调用器抽象：默认使用 Tauri invoke，单元测试可注入替身。 */
export type Invoker = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/** 事件订阅器抽象：默认使用 Tauri listen，单元测试可注入替身。 */
export type Subscriber = <T>(eventName: string, handler: (payload: T) => void) => Promise<Unlisten>;

/** IPC 统一错误：code 与 ipc-contract §1 错误码一致，message 仅用于日志/排查。 */
export class IpcError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "IpcError";
    this.code = code;
  }
}

/** 判断任意异常是否为 IpcError。 */
export function isIpcError(value: unknown): value is IpcError {
  return value instanceof IpcError;
}

/** 把 Tauri 命令的拒绝值（对象/字符串/Error）归一化为 IpcError。 */
export function normalizeIpcError(error: unknown): IpcError {
  if (isIpcError(error)) {
    return error;
  }
  if (typeof error === "string") {
    return new IpcError("internal", error);
  }
  if (error instanceof Error) {
    return new IpcError("internal", error.message);
  }
  if (typeof error === "object" && error !== null) {
    const record = error as Record<string, unknown>;
    const code = typeof record["code"] === "string" ? record["code"] : "internal";
    const rawMessage = record["message"] ?? record["error"];
    const message = typeof rawMessage === "string" ? rawMessage : "IPC 调用失败";
    return new IpcError(code, message);
  }
  return new IpcError("internal", "IPC 调用失败");
}

const tauriInvoker: Invoker = async <T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> => {
  if (!isTauri()) {
    throw new IpcError("internal", "当前不在 Tauri 运行环境（浏览器预览模式）");
  }
  return invoke<T>(command, args);
};

const tauriSubscriber: Subscriber = async <T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<Unlisten> => {
  if (!isTauri()) {
    return () => {
      // 非 Tauri 环境没有事件源，返回空解绑函数。
    };
  }
  return listen<T>(eventName, (event) => {
    handler(event.payload);
  });
};

/** createIpc 的可注入依赖（测试/非 Tauri 环境使用）。 */
export interface IpcDependencies {
  readonly invoke?: Invoker;
  readonly subscribe?: Subscriber;
}

/** 前端 IPC 客户端：命令与事件全部在此登记（ipc-contract §2/§3）。 */
export interface IpcClient {
  /** 读取应用名/版本/平台（§2.1）。 */
  appInfo(): Promise<AppInfo>;
  /** 读取当前配置，无配置返回 null（§2.2）。 */
  configCurrent(): Promise<CurrentConfig | null>;
  /** 解析深链/剪贴板文本并返回导入预览（§2.3，不落盘）。 */
  configImportPreview(text: string): Promise<ImportPreview>;
  /** 用户确认后保存配置并返回当前配置（§2.4）。 */
  configImportConfirm(importId: string): Promise<CurrentConfig>;
  /** 清除配置，进入独立模式（§2.5）。 */
  configClear(): Promise<null>;
  /** 最小采集：网卡 + 系统信息 + 预检（§2.6）。 */
  collectMinimal(): Promise<CollectSummary>;
  /** 组装报告并上传；失败时返回已保存的兜底路径（§2.7）。 */
  reportBuildAndUpload(): Promise<UploadResult>;
  /** 导出报告 JSON（§2.8）。 */
  reportExport(): Promise<ExportResult>;
  /** 版本检查；失败返回 null（§2.9）。 */
  versionCheck(): Promise<VersionCheck | null>;
  /** 全量采集（§2A.1）；进度由 onCollectProgress 事件驱动。 */
  collectFull(options?: CollectFullOptions): Promise<CollectFull>;
  /** 取消采集；已完成的阶段保留（§2A.1，B9）。 */
  cancelCollect(runId: string): Promise<CancelCollectResult>;
  /** 检测时钟/代理/DNS（§2A.2）。 */
  fixDetect(): Promise<readonly FixDetectItem[]>;
  /** 应用单项修复；失败/取消会回滚并返回 restored=true（§2A.3）。 */
  fixApply(request: FixApplyRequest): Promise<FixApplyResult>;
  /** 手动兜底定位（§2A.4）。 */
  locationManualSet(manual: LocationManual): Promise<LocationManualResult>;
  /** 订阅采集进度事件（§3）。 */
  onCollectProgress(handler: (progress: CollectProgress) => void): Promise<Unlisten>;
  /** 订阅配置待导入事件（§3）。 */
  onImportPending(handler: (payload: ImportPendingPayload) => void): Promise<Unlisten>;
  /** 订阅导入失败事件（§3；只含错误码，前端映射 §6 文案）。 */
  onImportFailed(handler: (payload: ImportFailedPayload) => void): Promise<Unlisten>;
  /** 读取最近一次未上传报告（A18；无报告返回 null）。 */
  pendingReportGet(): Promise<PendingReportInfo | null>;
  /** 复用同一报告 bytes/hash 重试上传；成功清除 pending（A18）。 */
  pendingReportRetry(): Promise<UploadResult>;
  /** 丢弃未上传报告（A18）。 */
  pendingReportDiscard(): Promise<PendingReportDiscardResult>;
  /** 订阅启动发现未上传报告事件（A18/B10）。 */
  onPendingReportFound(handler: (payload: PendingReportFoundPayload) => void): Promise<Unlisten>;
}

/** 创建 IPC 封装；默认使用 Tauri invoke/listen。 */
export function createIpc(dependencies: IpcDependencies = {}): IpcClient {
  const call = dependencies.invoke ?? tauriInvoker;
  const subscribe = dependencies.subscribe ?? tauriSubscriber;

  const run = async <T>(command: string, args?: Record<string, unknown>): Promise<T> => {
    try {
      return await call<T>(command, args);
    } catch (error) {
      throw normalizeIpcError(error);
    }
  };

  return {
    appInfo: () => run<AppInfo>("app_info"),
    configCurrent: () => run<CurrentConfig | null>("config_current"),
    configImportPreview: (text) => run<ImportPreview>("config_import_preview", { text }),
    configImportConfirm: (importId) =>
      run<CurrentConfig>("config_import_confirm", { import_id: importId }),
    configClear: () => run<null>("config_clear"),
    collectMinimal: () => run<CollectSummary>("collect_minimal"),
    reportBuildAndUpload: () => run<UploadResult>("report_build_and_upload"),
    reportExport: () => run<ExportResult>("report_export"),
    versionCheck: () => run<VersionCheck | null>("version_check"),
    collectFull: (options) => {
      // 契约参数为可选（targets / timeout_ms）；未传时下发空对象，避免 undefined 序列化问题。
      const args: Record<string, unknown> = {};
      if (options?.targets !== undefined) {
        args["targets"] = options.targets.map((target) => ({
          key: target.key,
          host: target.host,
        }));
      }
      if (options?.timeoutMs !== undefined) {
        args["timeout_ms"] = options.timeoutMs;
      }
      return run<CollectFull>("collect_full", args);
    },
    cancelCollect: (runId) => run<CancelCollectResult>("cancel_collect", { run_id: runId }),
    fixDetect: () => run<readonly FixDetectItem[]>("fix_detect"),
    fixApply: (request) => {
      const args: Record<string, unknown> = {
        key: request.key,
        option_id: request.optionId,
      };
      if (request.value !== undefined) {
        args["value"] = request.value;
      }
      return run<FixApplyResult>("fix_apply", args);
    },
    locationManualSet: (manual) =>
      run<LocationManualResult>("location_manual_set", {
        campus_code: manual.campus_code,
        building: manual.building,
        room: manual.room,
      }),
    onCollectProgress: (handler) => subscribe<CollectProgress>(EVENT_COLLECT_PROGRESS, handler),
    onImportPending: (handler) => subscribe<ImportPendingPayload>(EVENT_IMPORT_PENDING, handler),
    onImportFailed: (handler) => subscribe<ImportFailedPayload>(EVENT_IMPORT_FAILED, handler),
    pendingReportGet: () => run<PendingReportInfo | null>("pending_report_get"),
    pendingReportRetry: () => run<UploadResult>("pending_report_retry"),
    pendingReportDiscard: () => run<PendingReportDiscardResult>("pending_report_discard"),
    onPendingReportFound: (handler) =>
      subscribe<PendingReportFoundPayload>(EVENT_PENDING_REPORT_FOUND, handler),
  };
}

/** 应用全局 IPC 单例。 */
export const ipc: IpcClient = createIpc();

export { isTauri };
