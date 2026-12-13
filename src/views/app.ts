import { compareVersions, createController } from "../controller";
import type { AppController, ControllerDependencies } from "../controller";
import type { IpcClient } from "../ipc";
import { FOOTER_PRIVACY, PLATFORM_UNSUPPORTED } from "../copy";
import { createInitialState, createStore } from "../state";
import type { AppState } from "../state";
import { SCREENS } from "../steps";
import type { ScreenId } from "../steps";
import { renderCollectStep } from "../steps/collect-step";
import { renderDetectStep } from "../steps/detect-step";
import { renderFixStep } from "../steps/fix-step";
import { renderImportStep } from "../steps/import-step";
import { renderMinimalResultStep, renderResultStep } from "../steps/result-step";
import { renderSettingsStep } from "../steps/settings-step";
import { renderUploadStep } from "../steps/upload-step";
import { banner, createCard, el, muted } from "./dom";

/**
 * 应用外壳视图：页头 + 全局提示条 + 当前页面 + 页脚。
 * 视图仅负责渲染；所有 IPC/状态流转在 controller 中。
 */
export function createAppView(
  root: HTMLElement,
  client: IpcClient,
  dependencies: ControllerDependencies = {},
): AppController {
  const store = createStore(createInitialState());
  const controller = createController(client, store, dependencies);

  /** 用户已输入但尚未提交的配置文本（busy 重渲染时保留）。 */
  let draftImportText = "";

  const main = el("main", { className: "app-main" });
  const banners = el("div", { className: "banners" });
  const chip = el("span", { className: "config-chip" });
  const settingsButton = el("button", {
    className: "btn btn-text header-settings",
    attrs: { type: "button", "data-action": "open-settings" },
  });
  settingsButton.textContent = "设置";
  settingsButton.addEventListener("click", () => {
    if (settingsButton.dataset["action"] === "close-settings") {
      controller.closeSettings();
    } else {
      controller.openSettings();
    }
  });

  const shell = el("div", { className: "app-shell" }, [
    el("header", { className: "app-header" }, [
      el("div", { className: "app-header-main" }, [
        el("h1", { className: "app-title", text: "SDU 网络诊断工具" }),
        el("p", { className: "app-subtitle", text: "校园网络问题诊断与上报" }),
      ]),
      el("div", { className: "app-header-actions" }, [chip, settingsButton]),
    ]),
    banners,
    main,
    el("footer", { className: "app-footer", text: FOOTER_PRIVACY }),
  ]);
  root.replaceChildren(shell);

  const render = (state: AppState): void => {
    // 保留用户正在输入的配置文本，避免状态更新导致输入丢失。
    const previousTextarea = main.querySelector<HTMLTextAreaElement>(
      'textarea[data-field="import-text"]',
    );
    if (previousTextarea !== null) {
      draftImportText = previousTextarea.value;
    }

    if (state.config === null) {
      chip.textContent = "独立模式";
      chip.dataset["mode"] = "standalone";
    } else {
      chip.textContent = "工单 " + state.config.ticket_no;
      chip.dataset["mode"] = "configured";
    }
    const inSettings = state.screen === "settings";
    settingsButton.textContent = inSettings ? "返回" : "设置";
    settingsButton.dataset["action"] = inSettings ? "close-settings" : "open-settings";

    renderBanners(banners, state);
    main.replaceChildren(renderScreen(state, controller, draftImportText));
    document.title = screenTitle(state.screen) + " · SDU 网络诊断工具";
  };

  const unsubscribe = store.subscribe(render);
  render(store.getState());

  // 让 controller.dispose 同时解绑视图订阅。
  const dispose = controller.dispose;
  controller.dispose = (): void => {
    unsubscribe();
    dispose();
  };

  return controller;
}

/** 全局提示条：平台不支持 / 错误 / 一次性提示。 */
function renderBanners(container: HTMLElement, state: AppState): void {
  const items: HTMLElement[] = [];
  if (state.unsupportedPlatform && state.screen !== "settings") {
    items.push(banner("warn", PLATFORM_UNSUPPORTED));
  }
  if (state.error !== null) {
    items.push(banner("error", state.error.text));
  } else if (state.notice !== null) {
    items.push(banner("success", state.notice));
  }
  container.replaceChildren(...items);
}

/** 页面标题（SCREENS 元数据）。 */
function screenTitle(screen: ScreenId): string {
  return SCREENS.find((item) => item.id === screen)?.title ?? "SDU 网络诊断工具";
}

/** 根据状态选择页面渲染函数。 */
function renderScreen(
  state: AppState,
  controller: AppController,
  draftImportText: string,
): HTMLElement {
  switch (state.screen) {
    case "import": {
      if (state.importPreview !== null) {
        return renderImportStep({
          preview: state.importPreview,
          busy: state.busy,
          onConfirm: () => {
            void controller.confirmImport();
          },
          onCancel: () => {
            controller.cancelImport();
          },
        });
      }
      return renderDetectScreen(state, controller, draftImportText);
    }
    case "collect":
      return renderCollectStep({
        progress: state.progress,
        cancelling: state.cancelling,
        onCancel: () => {
          void controller.cancelCollect();
        },
      });
    case "result": {
      if (state.collect !== null) {
        return renderResultStep({
          collect: state.collect,
          config: state.config,
          busy: state.busy,
          traceFamily: state.traceFamily,
          manualLocation: state.manualLocation,
          onTraceFamily: (family) => {
            controller.setTraceFamily(family);
          },
          onManualLocationSave: (manual) => {
            void controller.saveManualLocation(manual);
          },
          onOpenFix: () => {
            void controller.openFix();
          },
          onUpload: () => {
            void controller.uploadReport();
          },
          onExport: () => {
            void controller.exportStandalone();
          },
          onRestart: () => {
            void controller.startDetection();
          },
          onOpenSettings: () => {
            controller.openSettings();
          },
        });
      }
      if (state.minimalCollect !== null) {
        return renderMinimalResultStep({
          collect: state.minimalCollect,
          config: state.config,
          busy: state.busy,
          onUpload: () => {
            void controller.uploadReport();
          },
          onExport: () => {
            void controller.exportStandalone();
          },
          onRestart: () => {
            void controller.startDetection();
          },
          onOpenSettings: () => {
            controller.openSettings();
          },
        });
      }
      return renderCollectStep({
        progress: state.progress,
        cancelling: state.cancelling,
        onCancel: () => {
          void controller.cancelCollect();
        },
      });
    }
    case "fix":
      return renderFixStep({
        fixes: state.fixes,
        busy: state.busy,
        pending: state.fixPending,
        results: state.fixResults,
        guides: state.fixGuides,
        onRequest: (key, optionId, label, value) => {
          controller.requestFix(key, optionId, label, value);
        },
        onConfirm: () => {
          void controller.confirmFix();
        },
        onCancelPending: () => {
          controller.cancelFix();
        },
        onSkip: (key) => {
          void controller.skipFix(key);
        },
        onGuide: (key) => {
          controller.guideFix(key);
        },
        onRetryDetect: () => {
          void controller.openFix();
        },
        onBack: () => {
          controller.backFromFix();
        },
        onFinish: () => {
          void controller.finishFix();
        },
        onOpenSettings: () => {
          controller.openSettings();
        },
      });
    case "upload":
      return renderUploadStep({
        config: state.config,
        upload: state.upload,
        exported: state.exported,
        busy: state.busy,
        onRetry: () => {
          void controller.retryReport();
        },
        onExport: () => {
          void controller.exportStandalone();
        },
        onBack: () => {
          // A18：启动后直接续传时没有本次采集结果，返回首屏而不是空白的采集页。
          const hasCollect = state.collect !== null || state.minimalCollect !== null;
          controller.store.setState({ screen: hasCollect ? "result" : "detect" });
        },
        onOpenSettings: () => {
          controller.openSettings();
        },
        onCopyText: (text) => controller.copyText(text),
        onOpenTicket: (url) => {
          void controller.openTicket(url);
        },
        onRevealPath: (path) => controller.revealItemInDir(path),
      });
    case "settings":
      return renderSettingsStep({
        config: state.config,
        appInfo: state.appInfo,
        version: state.version,
        versionOutdated:
          state.version !== null &&
          state.appInfo !== null &&
          compareVersions(state.version.latest, state.appInfo.version) > 0,
        logsEnabled: state.logsEnabled,
        busy: state.busy,
        unsupportedPlatform: state.unsupportedPlatform,
        onClear: () => {
          void controller.clearConfig();
        },
        onCheckVersion: () => {
          void controller.checkVersion();
        },
        onToggleLogs: (enabled) => {
          controller.toggleLogs(enabled);
        },
        onImport: () => {
          controller.store.setState({ screen: "detect" });
        },
        onClose: () => {
          controller.closeSettings();
        },
      });
    case "detect":
    default:
      return renderDetectScreen(state, controller, draftImportText);
  }
}

/** 连接检查页（M2 首屏：知情同意 + 开始检测）。 */
function renderDetectScreen(
  state: AppState,
  controller: AppController,
  draftImportText: string,
): HTMLElement {
  return renderDetectStep({
    config: state.config,
    initialImportText: draftImportText,
    privacyConsented: state.privacyConsented,
    busy: state.busy,
    onConsentChange: (consented) => {
      controller.setPrivacyConsent(consented);
    },
    onImportText: (text) => {
      void controller.importFromText(text);
    },
    onImportClipboard: () => {
      void controller.importFromClipboard();
    },
    onStart: () => {
      void controller.startDetection();
    },
    onOpenSettings: () => {
      controller.openSettings();
    },
    pendingReport: state.pendingReport,
    onPendingContinue: () => {
      void controller.continuePendingReport();
    },
    onPendingRestart: () => {
      void controller.restartAfterPending();
    },
    onPendingDiscard: () => {
      void controller.discardPendingReport();
    },
  });
}

/** 非 Tauri 环境（浏览器预览）占位页。 */
export function renderBrowserPreviewNotice(root: HTMLElement): void {
  const shell = el("div", { className: "app-shell" }, [
    el("header", { className: "app-header" }, [
      el("h1", { className: "app-title", text: "SDU 网络诊断工具" }),
      el("p", { className: "app-subtitle", text: "校园网络问题诊断与上报" }),
    ]),
    el("main", { className: "app-main" }, [
      createCard(
        "运行环境",
        muted(
          "当前不在 Tauri 运行环境（浏览器预览模式），IPC 暂不可用。请使用 npm run tauri dev 启动桌面端。",
        ),
      ),
    ]),
    el("footer", { className: "app-footer", text: FOOTER_PRIVACY }),
  ]);
  root.replaceChildren(shell);
}
