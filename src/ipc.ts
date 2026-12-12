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

/** 平台支持状态；macOS 构建返回 unsupported（D35，前端只显示"本平台暂不支持"）。 */
export type PlatformStatus =
  { readonly kind: "supported" } | { readonly kind: "unsupported"; readonly reason: string };

/** `app_info` 命令返回结构（与 Rust 端 `AppInfo` 保持一致）。 */
export interface AppInfo {
  readonly name: string;
  readonly version: string;
  readonly platform: string;
  /**
   * 平台支持状态。ipc-contract §2.1 要求返回该字段；T02 骨架尚未加入，
   * 缺失时前端按 `platform === "macos"` 推断为不支持，兼容旧后端。
   */
  readonly platform_status?: PlatformStatus;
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

/** 预检三态分类（service_logic §3.3）。 */
export type PrecheckClassification = "A" | "B" | "C";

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

/** 采集阶段（collect_progress.stage）。 */
export type CollectStage = "precheck" | "adapters" | "system" | "done";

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
  readonly default_base_url: string | null;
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
  /** 订阅采集进度事件（§3）。 */
  onCollectProgress(handler: (progress: CollectProgress) => void): Promise<Unlisten>;
  /** 订阅配置待导入事件（§3）。 */
  onImportPending(handler: (payload: ImportPendingPayload) => void): Promise<Unlisten>;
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
    onCollectProgress: (handler) => subscribe<CollectProgress>(EVENT_COLLECT_PROGRESS, handler),
    onImportPending: (handler) => subscribe<ImportPendingPayload>(EVENT_IMPORT_PENDING, handler),
  };
}

/** 应用全局 IPC 单例。 */
export const ipc: IpcClient = createIpc();

export { isTauri };
