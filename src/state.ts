import type {
  AppInfo,
  CollectFull,
  CollectProgress,
  CollectSummary,
  CurrentConfig,
  ExportResult,
  FixApplyResult,
  FixDetectItem,
  FixKey,
  ImportPreview,
  LocationManual,
  PendingReportInfo,
  TraceFamily,
  UploadResult,
  VersionCheck,
} from "./ipc";
import type { ScreenId } from "./steps";

/** 待用户确认的修复动作（执行前确认，§3.6）。 */
export interface PendingFix {
  readonly key: FixKey;
  readonly optionId: string;
  /** 选项文案（确认框展示）。 */
  readonly label: string;
  /** 需要用户输入的参数（新代理 host:port / 自定义 DNS IP）。 */
  readonly value?: string;
}

/** 界面错误：code 来自 IPC 契约，text 已映射为 service_logic §6 用户文案。 */
export interface UiError {
  readonly code: string;
  readonly message: string;
  readonly text: string;
}

/**
 * 简单全局状态（不引入状态库）：
 * 当前配置 / 当前页面 / 采集结果 / 上传结果 / 错误 / 进度 / 版本检查等。
 */
export interface AppState {
  /** 当前页面（M1 最小 UI 的 6 个页面之一）。 */
  readonly screen: ScreenId;
  /** 是否已完成启动加载（app_info + config_current）。 */
  readonly ready: boolean;
  /** 是否有进行中的异步操作（按钮置灰用）。 */
  readonly busy: boolean;
  /** 当前已导入的工单配置；null 表示独立模式。 */
  readonly config: CurrentConfig | null;
  /** 应用运行信息（版本/平台）。 */
  readonly appInfo: AppInfo | null;
  /** IPC 是否可用（浏览器预览/Vitest 下可能不可用）。 */
  readonly ipcAvailable: boolean;
  /** 当前平台是否不受支持（macOS deferred）。 */
  readonly unsupportedPlatform: boolean;
  /** 待确认的导入预览（config_import_preview / import_pending 事件）。 */
  readonly importPreview: ImportPreview | null;
  /** 待确认导入的 import_id（config_import_confirm 入参）。 */
  readonly importId: string | null;
  /** 最近一次采集进度事件。 */
  readonly progress: CollectProgress | null;
  /** 是否已阅读隐私说明并同意开始检测（§6 首屏 / §11.4：同意前不采集）。 */
  readonly privacyConsented: boolean;
  /** 是否正在执行取消采集（cancel_collect 请求中）。 */
  readonly cancelling: boolean;
  /** M2 全量采集结果（collect_full 返回）。 */
  readonly collect: CollectFull | null;
  /** M1 最小采集结果（collect_full 失败时降级，BR-05）。 */
  readonly minimalCollect: CollectSummary | null;
  /** 是否因 collect_full 失败而降级为最小采集。 */
  readonly collectDegraded: boolean;
  /** 结果页链路地址族切换（v4/v6）。 */
  readonly traceFamily: TraceFamily;
  /** 修复检测结果（fix_detect 返回）。 */
  readonly fixes: readonly FixDetectItem[] | null;
  /** 待确认的修复动作（null 表示无确认框）。 */
  readonly fixPending: PendingFix | null;
  /** 各项修复执行结果。 */
  readonly fixResults: Readonly<Partial<Record<FixKey, FixApplyResult>>>;
  /** 已触发引导（Android guide-only）的修复项。 */
  readonly fixGuides: Readonly<Partial<Record<FixKey, boolean>>>;
  /** 已保存的手动定位（location_manual_set）。 */
  readonly manualLocation: LocationManual | null;
  /** 最近一次未上传报告（A18/B10 续传提示；无报告为 null）。 */
  readonly pendingReport: PendingReportInfo | null;
  /** 上传/兜底结果（report_build_and_upload）。 */
  readonly upload: UploadResult | null;
  /** 导出结果（report_export）。 */
  readonly exported: ExportResult | null;
  /** 版本检查结果。 */
  readonly version: VersionCheck | null;
  /** 日志上报开关（M2 生效，M1 为占位）。 */
  readonly logsEnabled: boolean;
  /** 当前错误（已映射文案）。 */
  readonly error: UiError | null;
  /** 一次性提示/成功信息。 */
  readonly notice: string | null;
  /** 从设置页返回时回到的页面。 */
  readonly returnScreen: ScreenId;
}

/** 状态更新器：部分字段或基于旧状态的函数。 */
export type StateUpdater = Partial<AppState> | ((state: AppState) => Partial<AppState>);

/** 极简 store：getState / setState / subscribe。 */
export interface Store {
  getState(): AppState;
  setState(updater: StateUpdater): void;
  subscribe(listener: (state: AppState) => void): () => void;
}

/** 创建初始状态（测试可覆盖部分字段）。 */
export function createInitialState(overrides: Partial<AppState> = {}): AppState {
  return {
    screen: "detect",
    ready: false,
    busy: false,
    config: null,
    appInfo: null,
    ipcAvailable: true,
    unsupportedPlatform: false,
    importPreview: null,
    importId: null,
    progress: null,
    privacyConsented: false,
    cancelling: false,
    collect: null,
    minimalCollect: null,
    collectDegraded: false,
    traceFamily: "v4",
    fixes: null,
    fixPending: null,
    fixResults: {},
    fixGuides: {},
    manualLocation: null,
    pendingReport: null,
    upload: null,
    exported: null,
    version: null,
    logsEnabled: false,
    error: null,
    notice: null,
    returnScreen: "detect",
    ...overrides,
  };
}

/** 创建极简 store。 */
export function createStore(initial: AppState = createInitialState()): Store {
  let state = initial;
  const listeners = new Set<(state: AppState) => void>();

  return {
    getState: () => state,
    setState(updater) {
      const patch = typeof updater === "function" ? updater(state) : updater;
      state = { ...state, ...patch };
      for (const listener of listeners) {
        listener(state);
      }
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}
