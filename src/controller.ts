import {
  CLIPBOARD_INVALID,
  importSuccess,
  VERSION_PROMPT,
  describeIpcError,
  stageMessage,
} from "./copy";
import { normalizeIpcError } from "./ipc";
import type { AppInfo, CurrentConfig, IpcClient, Unlisten } from "./ipc";
import type { Store, UiError } from "./state";

/** 前端控制器：串起 IPC 调用、状态更新与页面流转（视图只负责渲染）。 */
export interface AppController {
  readonly store: Store;
  /** 启动：读取 app_info / config_current 并订阅事件。 */
  start(): Promise<void>;
  /** 解析用户粘贴的配置文本并进入导入确认页（不保存）。 */
  importFromText(text: string): Promise<void>;
  /** 读取剪贴板并解析（浏览器/无权限时给出提示）。 */
  importFromClipboard(): Promise<void>;
  /** 用户在确认页点「导入」：保存配置（覆盖旧配置）。 */
  confirmImport(): Promise<void>;
  /** 用户在确认页点「取消」：不改动原配置。 */
  cancelImport(): void;
  /** 清除当前配置，进入独立模式。 */
  clearConfig(): Promise<void>;
  /** 开始检测（预检 + 最小采集），订阅 collect_progress。 */
  startDetection(): Promise<void>;
  /** M1 取消占位：采集暂不支持中途取消。 */
  cancelCollect(): void;
  /** 已配置模式：组装并上传报告。 */
  uploadReport(): Promise<void>;
  /** 独立模式：导出报告 JSON。 */
  exportStandalone(): Promise<void>;
  /** 上传/导出失败后的重试入口（按当前配置模式分派）。 */
  retryReport(): Promise<void>;
  /** 版本检查（失败静默降级）。 */
  checkVersion(): Promise<void>;
  /** 日志开关（M1 占位，M2 生效）。 */
  toggleLogs(enabled: boolean): void;
  /** 打开设置/关于页。 */
  openSettings(): void;
  /** 从设置/关于页返回。 */
  closeSettings(): void;
  /** 解绑事件订阅（测试清理用）。 */
  dispose(): void;
}

/** 把 IPC 错误转换为界面错误（text 已映射为用户文案）。 */
function toUiError(error: unknown): UiError {
  const normalized = normalizeIpcError(error);
  return {
    code: normalized.code,
    message: normalized.message,
    text: describeIpcError(normalized),
  };
}

/** 平台是否不受支持：优先读取 platform_status，旧后端按 platform 推断。 */
function isUnsupportedPlatform(
  appInfo: { platform: string; platform_status?: unknown } | null,
): boolean {
  if (appInfo === null) {
    return false;
  }
  const status = appInfo.platform_status;
  if (typeof status === "object" && status !== null && "kind" in status) {
    return (status as { kind?: unknown }).kind === "unsupported";
  }
  return appInfo.platform === "macos";
}

/** 比较语义化版本：a > b 返回正数，a < b 返回负数。 */
export function compareVersions(a: string, b: string): number {
  const left = a.split(".").map((part) => Number.parseInt(part, 10) || 0);
  const right = b.split(".").map((part) => Number.parseInt(part, 10) || 0);
  const length = Math.max(left.length, right.length);
  for (let index = 0; index < length; index += 1) {
    const leftPart = left[index] ?? 0;
    const rightPart = right[index] ?? 0;
    if (leftPart !== rightPart) {
      return leftPart - rightPart;
    }
  }
  return 0;
}

/** 创建控制器。 */
export function createController(ipc: IpcClient, store: Store): AppController {
  const unlisteners: Unlisten[] = [];
  let disposed = false;

  const subscribeEvents = async (): Promise<void> => {
    try {
      const stopProgress = await ipc.onCollectProgress((progress) => {
        if (disposed) {
          return;
        }
        store.setState({ progress });
      });
      unlisteners.push(stopProgress);
      const stopImport = await ipc.onImportPending((pending) => {
        if (disposed) {
          return;
        }
        store.setState({
          importPreview: pending.preview,
          importId: pending.import_id,
          screen: "import",
          error: null,
          busy: false,
          notice: null,
        });
      });
      unlisteners.push(stopImport);
    } catch {
      // 非 Tauri 环境/旧后端可能没有事件能力：订阅失败不阻断主流程。
    }
  };

  const start = async (): Promise<void> => {
    let appInfo: AppInfo | null = null;
    let config: CurrentConfig | null = null;
    let error: UiError | null = null;
    let ipcAvailable = true;

    try {
      appInfo = await ipc.appInfo();
    } catch (cause) {
      ipcAvailable = false;
      error = toUiError(cause);
    }
    try {
      config = await ipc.configCurrent();
    } catch (cause) {
      ipcAvailable = false;
      if (error === null) {
        error = toUiError(cause);
      }
    }

    store.setState({
      ready: true,
      appInfo,
      config,
      ipcAvailable,
      unsupportedPlatform: isUnsupportedPlatform(appInfo),
      error,
      screen: "detect",
    });
    await subscribeEvents();
  };

  const importFromText = async (text: string): Promise<void> => {
    const trimmed = text.trim();
    if (trimmed.length === 0) {
      store.setState({
        error: { code: "clipboard_invalid", message: "empty import text", text: CLIPBOARD_INVALID },
        notice: null,
      });
      return;
    }
    store.setState({ busy: true, error: null, notice: null });
    try {
      const preview = await ipc.configImportPreview(trimmed);
      store.setState({
        busy: false,
        importPreview: preview,
        importId: preview.import_id,
        screen: "import",
      });
    } catch (cause) {
      // 导入失败：保持当前页面与原配置不动，仅展示对应文案。
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  const importFromClipboard = async (): Promise<void> => {
    try {
      const clipboard = globalThis.navigator?.clipboard;
      if (clipboard === undefined || typeof clipboard.readText !== "function") {
        throw new Error("clipboard unavailable");
      }
      const text = await clipboard.readText();
      await importFromText(text);
    } catch {
      store.setState({ notice: "无法读取剪贴板，请在下方手动粘贴配置文本。" });
    }
  };

  const confirmImport = async (): Promise<void> => {
    const importId = store.getState().importId;
    if (importId === null) {
      return;
    }
    if (store.getState().busy) {
      return;
    }
    store.setState({ busy: true, error: null, notice: null });
    try {
      const config = await ipc.configImportConfirm(importId);
      store.setState({
        busy: false,
        config,
        importPreview: null,
        importId: null,
        screen: "detect",
        notice: importSuccess(config.ticket_no),
        upload: null,
        exported: null,
        collect: null,
        progress: null,
      });
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  const cancelImport = (): void => {
    store.setState({
      importPreview: null,
      importId: null,
      screen: "detect",
      error: null,
      notice: "已取消导入，原配置未改变。",
    });
  };

  const clearConfig = async (): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    store.setState({ busy: true, error: null, notice: null });
    try {
      await ipc.configClear();
      store.setState({
        busy: false,
        config: null,
        screen: "detect",
        collect: null,
        progress: null,
        upload: null,
        exported: null,
        notice: "已清除配置，当前为独立模式。",
      });
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  const startDetection = async (): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    store.setState({
      screen: "collect",
      busy: true,
      error: null,
      notice: null,
      collect: null,
      upload: null,
      exported: null,
      progress: { run_id: "", stage: "precheck", pct: 0, message: stageMessage("precheck") },
    });
    try {
      const collect = await ipc.collectMinimal();
      store.setState({
        busy: false,
        collect,
        screen: "result",
        progress: {
          run_id: collect.run_id,
          stage: "done",
          pct: 100,
          message: stageMessage("done"),
        },
      });
    } catch (cause) {
      store.setState({ busy: false, screen: "detect", error: toUiError(cause) });
    }
  };

  const cancelCollect = (): void => {
    store.setState({ notice: "取消功能将在 M2 提供；当前请等待采集完成。" });
  };

  const uploadReport = async (): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    if (store.getState().config === null) {
      await exportStandalone();
      return;
    }
    store.setState({
      busy: true,
      error: null,
      notice: null,
      screen: "upload",
      upload: null,
      exported: null,
    });
    try {
      const upload = await ipc.reportBuildAndUpload();
      store.setState({ busy: false, upload });
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  const exportStandalone = async (): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    store.setState({
      busy: true,
      error: null,
      notice: null,
      screen: "upload",
      upload: null,
      exported: null,
    });
    try {
      const exported = await ipc.reportExport();
      store.setState({ busy: false, exported });
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  const retryReport = async (): Promise<void> => {
    if (store.getState().config === null) {
      await exportStandalone();
      return;
    }
    await uploadReport();
  };

  const checkVersion = async (): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    store.setState({ busy: true, error: null });
    try {
      const version = await ipc.versionCheck();
      const current = store.getState().appInfo?.version;
      let notice: string;
      if (version === null) {
        notice = "版本检查暂时不可用，不影响使用。";
      } else if (current !== undefined && compareVersions(version.latest, current) > 0) {
        notice = VERSION_PROMPT;
      } else {
        notice = "当前已是最新版本。";
      }
      store.setState({ busy: false, version, notice });
    } catch {
      store.setState({ busy: false, notice: "版本检查暂时不可用，不影响使用。" });
    }
  };

  const toggleLogs = (enabled: boolean): void => {
    store.setState({
      logsEnabled: enabled,
      notice: enabled ? "日志上报已开启（M2 起生效）。" : "日志上报已关闭（M2 起生效）。",
    });
  };

  const openSettings = (): void => {
    store.setState((state) => ({ returnScreen: state.screen, screen: "settings" }));
  };

  const closeSettings = (): void => {
    store.setState((state) => ({ screen: state.returnScreen }));
  };

  const dispose = (): void => {
    disposed = true;
    for (const stop of unlisteners.splice(0)) {
      stop();
    }
  };

  return {
    store,
    start,
    importFromText,
    importFromClipboard,
    confirmImport,
    cancelImport,
    clearConfig,
    startDetection,
    cancelCollect,
    uploadReport,
    exportStandalone,
    retryReport,
    checkVersion,
    toggleLogs,
    openSettings,
    closeSettings,
    dispose,
  };
}
