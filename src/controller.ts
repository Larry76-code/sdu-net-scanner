import {
  CANCELLED_KEEP,
  CANCEL_FAILED,
  CANCELLING,
  CLIPBOARD_INVALID,
  COLLECT_DEGRADED,
  CONSENT_REQUIRED,
  FIX_SKIPPED,
  MANUAL_LOCATION_FAILED,
  MANUAL_LOCATION_SAVED,
  importSuccess,
  VERSION_PROMPT,
  describeIpcError,
  stageMessage,
} from "./copy";
import { isUsableUploadSuccess, normalizeIpcError } from "./ipc";
import type {
  AppInfo,
  CollectFull,
  CurrentConfig,
  FixApplyResult,
  FixKey,
  IpcClient,
  LocationManual,
  TraceFamily,
  Unlisten,
  UploadResult,
} from "./ipc";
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
  /** 首屏知情同意（§6/§11.4：未同意不得开始采集）。 */
  setPrivacyConsent(consented: boolean): void;
  /** 开始检测（M2：precheck + collect_full，失败降级为 collect_minimal，BR-05）。 */
  startDetection(): Promise<void>;
  /** 取消采集（cancel_collect）：已完成的阶段保留（B9）。 */
  cancelCollect(): Promise<void>;
  /** 结果页切换 IPv4/IPv6 链路视图。 */
  setTraceFamily(family: TraceFamily): void;
  /** 进入快速修复页并执行 fix_detect（§2A.2）。 */
  openFix(): Promise<void>;
  /** 请求执行某项修复（只进入执行前确认，不直接执行）。 */
  requestFix(key: FixKey, optionId: string, label: string, value?: string): void;
  /** 取消待确认的修复动作（不执行 fix_apply）。 */
  cancelFix(): void;
  /** 确认并执行待处理的修复（fix_apply，§2A.3）。 */
  confirmFix(): Promise<void>;
  /** 跳过某项修复（记录 skipped，不修改系统）。 */
  skipFix(key: FixKey): Promise<void>;
  /** Android 仅引导：展开系统设置手动步骤（不调用提权修复）。 */
  guideFix(key: FixKey): void;
  /** 从修复页返回结果页。 */
  backFromFix(): void;
  /** 完成/跳过修复后继续上报：已配置→上传；独立模式→导出。 */
  finishFix(): Promise<void>;
  /** 保存手动兜底定位（location_manual_set，§2A.4）。 */
  saveManualLocation(manual: LocationManual): Promise<void>;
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

/**
 * 归一化上传结果：Rust 偶发返回 `ok=true` 但缺 `code`（报告短码）时按失败处理，
 * 避免界面展示 undefined；若响应里带了兜底保存路径则保留，供 BR-12 文案使用。
 */
export function normalizeUploadResult(result: UploadResult): UploadResult {
  if (result.ok === false || isUsableUploadSuccess(result)) {
    return result;
  }
  const savedPath = (result as { saved_path?: unknown }).saved_path;
  return {
    ok: false,
    saved_path: typeof savedPath === "string" ? savedPath : "",
    error: {
      code: "upload_failed",
      message: "上传响应缺少报告编号（code），已按失败处理",
    },
  };
}

/** 平台是否不受支持（platform_status 为 ipc-contract §2.1 必填字段）。 */
function isUnsupportedPlatform(appInfo: AppInfo | null): boolean {
  return appInfo?.platform_status.kind === "unsupported";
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
        minimalCollect: null,
        collectDegraded: false,
        fixes: null,
        fixResults: {},
        fixGuides: {},
        manualLocation: null,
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
        minimalCollect: null,
        collectDegraded: false,
        fixes: null,
        fixResults: {},
        fixGuides: {},
        manualLocation: null,
        progress: null,
        upload: null,
        exported: null,
        notice: "已清除配置，当前为独立模式。",
      });
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  /** 本次采集是否已请求取消（用于区分「用户取消导致的失败」与真实失败）。 */
  let cancelRequested = false;

  const setPrivacyConsent = (consented: boolean): void => {
    store.setState({ privacyConsented: consented });
  };

  const startDetection = async (): Promise<void> => {
    const state = store.getState();
    if (state.busy) {
      return;
    }
    if (!state.privacyConsented) {
      // §6 首屏 / §11.4：用户点「开始检测」视为同意；未勾选同意前不得发起采集。
      store.setState({ notice: CONSENT_REQUIRED, error: null });
      return;
    }
    cancelRequested = false;
    store.setState({
      screen: "collect",
      busy: true,
      cancelling: false,
      error: null,
      notice: null,
      collect: null,
      minimalCollect: null,
      collectDegraded: false,
      upload: null,
      exported: null,
      fixes: null,
      fixResults: {},
      fixGuides: {},
      progress: { run_id: "", stage: "precheck", pct: 0, message: stageMessage("precheck") },
    });
    try {
      const collect: CollectFull = await ipc.collectFull();
      store.setState({
        busy: false,
        cancelling: false,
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
      if (cancelRequested) {
        // 用户取消后 collect_full 可能以错误收尾：保留已完成部分不可得，回到首屏提示。
        store.setState({
          busy: false,
          cancelling: false,
          screen: "detect",
          notice: CANCELLED_KEEP,
        });
        return;
      }
      // BR-05：完整采集失败降级为最小采集，不阻断后续上报/导出。
      try {
        const minimal = await ipc.collectMinimal();
        store.setState({
          busy: false,
          cancelling: false,
          collect: null,
          minimalCollect: minimal,
          collectDegraded: true,
          screen: "result",
          notice: COLLECT_DEGRADED,
        });
      } catch {
        store.setState({
          busy: false,
          cancelling: false,
          screen: "detect",
          error: toUiError(cause),
        });
      }
    }
  };

  const cancelCollect = async (): Promise<void> => {
    if (store.getState().cancelling) {
      return;
    }
    cancelRequested = true;
    const runId = store.getState().progress?.run_id ?? "";
    store.setState({ cancelling: true, error: null, notice: CANCELLING });
    try {
      await ipc.cancelCollect(runId);
      store.setState({ cancelling: false, notice: CANCELLED_KEEP });
    } catch (cause) {
      cancelRequested = false;
      store.setState({ cancelling: false, error: toUiError(cause), notice: CANCEL_FAILED });
    }
  };

  const setTraceFamily = (family: TraceFamily): void => {
    store.setState({ traceFamily: family });
  };

  const openFix = async (): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    store.setState({
      screen: "fix",
      busy: true,
      error: null,
      notice: null,
      fixes: null,
      fixPending: null,
      fixResults: {},
      fixGuides: {},
    });
    try {
      const fixes = await ipc.fixDetect();
      store.setState({ busy: false, fixes });
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  const requestFix = (key: FixKey, optionId: string, label: string, value?: string): void => {
    if (store.getState().busy) {
      return;
    }
    store.setState({
      fixPending: value === undefined ? { key, optionId, label } : { key, optionId, label, value },
      error: null,
      notice: null,
    });
  };

  const cancelFix = (): void => {
    store.setState({ fixPending: null });
  };

  const confirmFix = async (): Promise<void> => {
    const pending = store.getState().fixPending;
    if (pending === null || store.getState().busy) {
      return;
    }
    store.setState({ busy: true, error: null, notice: null, fixPending: null });
    try {
      const result = await ipc.fixApply(
        pending.value === undefined
          ? { key: pending.key, optionId: pending.optionId }
          : { key: pending.key, optionId: pending.optionId, value: pending.value },
      );
      store.setState((state) => ({
        busy: false,
        fixResults: { ...state.fixResults, [pending.key]: result },
      }));
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause) });
    }
  };

  const skipFix = async (key: FixKey): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    store.setState({ busy: true, error: null, notice: null });
    try {
      // 契约 fix_apply 结果含 skipped：后端若支持 option_id="skip" 则走同一审计；否则本地记录跳过。
      const result = await ipc.fixApply({ key, optionId: "skip" });
      store.setState((state) => ({
        busy: false,
        fixResults: { ...state.fixResults, [key]: result },
      }));
    } catch {
      const skipped: FixApplyResult = {
        key,
        result: "skipped",
        detail: FIX_SKIPPED,
        original: {},
        restored: false,
      };
      store.setState((state) => ({
        busy: false,
        fixResults: { ...state.fixResults, [key]: skipped },
      }));
    }
  };

  const guideFix = (key: FixKey): void => {
    store.setState((state) => ({
      fixGuides: { ...state.fixGuides, [key]: true },
      notice: null,
    }));
  };

  const backFromFix = (): void => {
    store.setState({ screen: "result", fixPending: null });
  };

  const finishFix = async (): Promise<void> => {
    if (store.getState().config === null) {
      await exportStandalone();
      return;
    }
    await uploadReport();
  };

  const saveManualLocation = async (manual: LocationManual): Promise<void> => {
    if (store.getState().busy) {
      return;
    }
    store.setState({ busy: true, error: null, notice: null });
    try {
      await ipc.locationManualSet(manual);
      store.setState({ busy: false, manualLocation: manual, notice: MANUAL_LOCATION_SAVED });
    } catch (cause) {
      store.setState({ busy: false, error: toUiError(cause), notice: MANUAL_LOCATION_FAILED });
    }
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
      // 配合 Rust 修复：成功响应缺 code（如 {"ok":true}）时按失败兜底，不展示 undefined。
      const upload = normalizeUploadResult(await ipc.reportBuildAndUpload());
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
    setPrivacyConsent,
    startDetection,
    cancelCollect,
    setTraceFamily,
    openFix,
    requestFix,
    cancelFix,
    confirmFix,
    skipFix,
    guideFix,
    backFromFix,
    finishFix,
    saveManualLocation,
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
