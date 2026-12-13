import { afterEach, describe, expect, it, vi } from "vitest";
import {
  CANCELLED_KEEP,
  COLLECT_DEGRADED,
  CONFIG_EXPIRED,
  CONFIG_NETWORK_ERROR,
  CONSENT_REQUIRED,
  FOOTER_PRIVACY,
  PENDING_REPORT_DISCARDED,
  PENDING_REPORT_PROMPT,
  PENDING_REPORT_RESTART_NEED_CONSENT,
  PLATFORM_UNSUPPORTED,
  PROTOCOL_NOT_REGISTERED,
  SIGNATURE_INVALID,
  SPEED_UNAVAILABLE,
  TICKET_CLOSED,
  TICKET_LINK_HINT,
  TICKET_OPEN_BLOCKED,
  TICKET_OPEN_FAILED,
  REVEAL_FOLDER_LABEL,
  UPLOAD_FAILED_NO_PATH,
  importConfirm,
  revealFailed,
  standaloneExport,
} from "../copy";
import type { ControllerDependencies } from "../controller";
import type { ClipboardPort } from "../clipboard";
import {
  COLLECT_FULL,
  COLLECT_FULL_SPEED_UNREACHABLE,
  FIX_APPLY_CLOCK_FIXED,
  FIX_APPLY_PROXY_FAILED,
  FIX_DETECT,
  FIX_DETECT_GUIDE,
  MINIMAL_COLLECT,
} from "../fixtures/m2";
import { IpcError } from "../ipc";
import type { OpenerPort } from "../opener";
import type {
  AppInfo,
  CollectFull,
  CollectProgress,
  CurrentConfig,
  ExportResult,
  FixApplyResult,
  ImportFailedPayload,
  ImportPendingPayload,
  ImportPreview,
  IpcClient,
  LocationManual,
  PendingReportFoundPayload,
  PendingReportInfo,
  UploadFailure,
  UploadResult,
  UploadSuccess,
  VersionCheck,
} from "../ipc";
import { createAppView } from "./app";

const APP_INFO: AppInfo = {
  name: "sdu-net-scanner",
  version: "0.1.0",
  platform: "windows",
  platform_status: { kind: "supported" },
};

const CONFIG: CurrentConfig = {
  ticket_no: "ZX-20260308-0001",
  campus_code: "ZX",
  campus_name: "中心校区",
  server_host: "net-tool.test.invalid",
  expires_at: "2026-12-20T00:00:00Z",
  kid: "test-2026-12",
  mode: "configured",
};

const PREVIEW: ImportPreview = {
  import_id: "imp-1",
  kind: "offline_envelope",
  ticket_no: CONFIG.ticket_no,
  campus_code: CONFIG.campus_code,
  campus_name: CONFIG.campus_name,
  server_host: CONFIG.server_host,
  expires_at: CONFIG.expires_at,
  kid: CONFIG.kid,
  requires_network: false,
  warnings: [],
};

const EXPORT: ExportResult = {
  path: "C:\\Users\\student\\AppData\\Local\\sdu-net-scanner\\report-standalone.json",
  bytes: 2048,
};

const VERSION: VersionCheck = {
  latest: "0.1.0",
  min_supported: "0.1.0",
  download_page: "/net-tool",
  default_base_url: null,
};

const UPLOAD_FAILURE: UploadFailure = {
  ok: false,
  saved_path:
    "C:\\Users\\student\\AppData\\Local\\sdu-net-scanner\\sdu-net-scanner-ZX-20260308-0001.json",
  error: { code: "upload_failed", message: "network unreachable" },
};

const UPLOAD_SUCCESS: UploadSuccess = {
  ok: true,
  code: "DIAG-ABC123",
  ticket_no: CONFIG.ticket_no,
  verdict_level: "warn",
  summary: "已连上校园网但无法访问外网",
  issue_count: 4,
  report_bytes: 12345,
  report_hash: "0123456789abcdef0123456789abcdef",
};

/** A18：最近一次未上传报告。 */
const PENDING_INFO: PendingReportInfo = {
  bytes: 12345,
  hash: "0123456789abcdef0123456789abcdef",
  ticket_no: CONFIG.ticket_no,
  created_at: "2026-12-13T04:00:00+08:00",
  path: "C:\\Users\\student\\AppData\\Local\\SDU\\NetScanner\\pending-report.json",
};

/** A18：pending_report_found 事件 payload。 */
const PENDING_FOUND: PendingReportFoundPayload = {
  bytes: PENDING_INFO.bytes,
  ticket_no: PENDING_INFO.ticket_no,
  created_at: PENDING_INFO.created_at,
};

interface FakeIpc {
  client: IpcClient;
  readonly progressHandlers: Array<(progress: CollectProgress) => void>;
  readonly importHandlers: Array<(pending: ImportPendingPayload) => void>;
  readonly importFailedHandlers: Array<(payload: ImportFailedPayload) => void>;
  readonly pendingFoundHandlers: Array<(payload: PendingReportFoundPayload) => void>;
  emitProgress(progress: CollectProgress): void;
  emitImportPending(pending: ImportPendingPayload): void;
  emitImportFailed(payload: ImportFailedPayload): void;
  emitPendingFound(payload: PendingReportFoundPayload): void;
}

/** 构造可注入的 IPC 替身；事件订阅可手动触发，模拟 Tauri emit。 */
function createFakeIpc(overrides: Partial<IpcClient> = {}): FakeIpc {
  const progressHandlers: Array<(progress: CollectProgress) => void> = [];
  const importHandlers: Array<(pending: ImportPendingPayload) => void> = [];
  const importFailedHandlers: Array<(payload: ImportFailedPayload) => void> = [];
  const pendingFoundHandlers: Array<(payload: PendingReportFoundPayload) => void> = [];

  const client: IpcClient = {
    appInfo: vi.fn(async () => APP_INFO),
    configCurrent: vi.fn(async () => null),
    configImportPreview: vi.fn(async () => PREVIEW),
    configImportConfirm: vi.fn(async () => CONFIG),
    configClear: vi.fn(async () => null),
    collectMinimal: vi.fn(async () => MINIMAL_COLLECT),
    collectFull: vi.fn(async () => COLLECT_FULL),
    cancelCollect: vi.fn(async () => ({ cancelled: true })),
    fixDetect: vi.fn(async () => FIX_DETECT),
    fixApply: vi.fn(async () => FIX_APPLY_CLOCK_FIXED),
    locationManualSet: vi.fn(async () => ({ ok: true })),
    reportBuildAndUpload: vi.fn(async () => ({
      ok: true as const,
      code: "DIAG-ABC123",
      ticket_no: CONFIG.ticket_no,
      verdict_level: "warn" as const,
      summary: "已连上校园网但无法访问外网",
      issue_count: 4,
      report_bytes: 12345,
      report_hash: "0123456789abcdef0123456789abcdef",
    })),
    reportExport: vi.fn(async () => EXPORT),
    versionCheck: vi.fn(async () => VERSION),
    onCollectProgress: vi.fn(
      async (handler: (progress: CollectProgress) => void): Promise<() => void> => {
        progressHandlers.push(handler);
        return () => {
          const index = progressHandlers.indexOf(handler);
          if (index >= 0) {
            progressHandlers.splice(index, 1);
          }
        };
      },
    ),
    onImportPending: vi.fn(
      async (handler: (pending: ImportPendingPayload) => void): Promise<() => void> => {
        importHandlers.push(handler);
        return () => {
          const index = importHandlers.indexOf(handler);
          if (index >= 0) {
            importHandlers.splice(index, 1);
          }
        };
      },
    ),
    onImportFailed: vi.fn(
      async (handler: (payload: ImportFailedPayload) => void): Promise<() => void> => {
        importFailedHandlers.push(handler);
        return () => {
          const index = importFailedHandlers.indexOf(handler);
          if (index >= 0) {
            importFailedHandlers.splice(index, 1);
          }
        };
      },
    ),
    pendingReportGet: vi.fn(async (): Promise<PendingReportInfo | null> => null),
    pendingReportRetry: vi.fn(async (): Promise<UploadResult> => UPLOAD_SUCCESS),
    pendingReportDiscard: vi.fn(async () => ({ ok: true, cleared: true })),
    onPendingReportFound: vi.fn(
      async (handler: (payload: PendingReportFoundPayload) => void): Promise<() => void> => {
        pendingFoundHandlers.push(handler);
        return () => {
          const index = pendingFoundHandlers.indexOf(handler);
          if (index >= 0) {
            pendingFoundHandlers.splice(index, 1);
          }
        };
      },
    ),
    ...overrides,
  };

  return {
    client,
    progressHandlers,
    importHandlers,
    importFailedHandlers,
    pendingFoundHandlers,
    emitProgress(progress) {
      for (const handler of progressHandlers) {
        handler(progress);
      }
    },
    emitImportPending(pending) {
      for (const handler of importHandlers) {
        handler(pending);
      }
    },
    emitImportFailed(payload) {
      for (const handler of importFailedHandlers) {
        handler(payload);
      }
    },
    emitPendingFound(payload) {
      for (const handler of pendingFoundHandlers) {
        handler(payload);
      }
    },
  };
}

/** 构造 opener 替身（T19 工单链接 + 功能请求 4 打开结果文件夹）。 */
function openerWith(
  open: OpenerPort["open"],
  revealItemInDir: OpenerPort["revealItemInDir"] = async () => {},
): OpenerPort {
  return { open, revealItemInDir };
}

function setup(
  fake: FakeIpc,
  dependencies: ControllerDependencies = {},
): { root: HTMLElement; controller: ReturnType<typeof createAppView> } {
  const root = document.createElement("div");
  document.body.append(root);
  const controller = createAppView(root, fake.client, dependencies);
  return { root, controller };
}

/** 启动 + 同意隐私说明 + 完成一次检测（默认全量 fixture）。 */
async function runDetection(
  fake: FakeIpc,
  dependencies: ControllerDependencies = {},
): Promise<{ root: HTMLElement; controller: ReturnType<typeof createAppView> }> {
  const context = setup(fake, dependencies);
  await context.controller.start();
  context.controller.setPrivacyConsent(true);
  await context.controller.startDetection();
  return context;
}

/** 手动控制 resolve 时机的 Promise。 */
function createDeferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve: (value: T) => void = () => {
    // 占位，随后由 Promise 构造器覆盖。
  };
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("M1 最小 UI 交互（T14 回归）", () => {
  it("① 导入确认成功 → 保存配置并提示当前工单", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();
    expect(root.textContent).toContain("当前未导入工单配置");

    await controller.importFromText("sdunetscanner://import?code=abc&srv=net-tool.test.invalid");

    expect(fake.client.configImportPreview).toHaveBeenCalledWith(
      "sdunetscanner://import?code=abc&srv=net-tool.test.invalid",
    );
    expect(controller.store.getState().screen).toBe("import");
    expect(root.textContent).toContain(
      importConfirm(CONFIG.ticket_no, CONFIG.campus_name, CONFIG.server_host),
    );

    await controller.confirmImport();

    expect(fake.client.configImportConfirm).toHaveBeenCalledWith("imp-1");
    expect(controller.store.getState().config).toEqual(CONFIG);
    expect(root.textContent).toContain("配置已导入，当前工单：" + CONFIG.ticket_no + "。");
  });

  it("② 导入失败 → 不覆盖原配置并显示验签失败文案", async () => {
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      configImportPreview: vi.fn(async () => {
        throw new IpcError("config_tampered", "signature mismatch");
      }),
    });
    const { root, controller } = setup(fake);
    await controller.start();
    expect(controller.store.getState().config).toEqual(CONFIG);

    await controller.importFromText("tampered-config-text");

    expect(controller.store.getState().config).toEqual(CONFIG);
    expect(controller.store.getState().screen).toBe("detect");
    expect(fake.client.configImportConfirm).not.toHaveBeenCalled();
    expect(root.textContent).toContain("配置无效或已被篡改，已拒绝导入（原配置未改变）。");
    expect(root.textContent).toContain(CONFIG.ticket_no);
  });

  it("③ 上传失败 → 显示兜底保存路径与网页上传入口", async () => {
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      reportBuildAndUpload: vi.fn(async () => UPLOAD_FAILURE),
    });
    const { root, controller } = await runDetection(fake);

    await controller.uploadReport();

    expect(controller.store.getState().screen).toBe("upload");
    expect(controller.store.getState().upload).toEqual(UPLOAD_FAILURE);
    expect(root.textContent).toContain(UPLOAD_FAILURE.saved_path);
    expect(root.textContent).toContain("已保存路径");
    expect(root.textContent).toContain("上传离线报告");
    expect(root.textContent).toContain("重试上传");
  });

  it("④ 独立模式 → 导出 JSON 并显示网页上传引导", async () => {
    const fake = createFakeIpc({ configCurrent: vi.fn(async () => null) });
    const { root, controller } = await runDetection(fake);
    expect(root.textContent).toContain("导出 JSON");

    await controller.exportStandalone();

    expect(controller.store.getState().exported).toEqual(EXPORT);
    expect(root.textContent).toContain(standaloneExport(EXPORT.path));
    expect(root.textContent).toContain("上传离线报告");
  });

  it("⑤ collect_progress 事件 → 更新进度页阶段与百分比", async () => {
    const deferred = createDeferred<CollectFull>();
    const fake = createFakeIpc({ collectFull: vi.fn(() => deferred.promise) });
    const { root, controller } = setup(fake);
    await controller.start();
    controller.setPrivacyConsent(true);

    const running = controller.startDetection();
    expect(controller.store.getState().screen).toBe("collect");

    fake.emitProgress({
      run_id: "run-2",
      stage: "wifi",
      pct: 42,
      message: "正在扫描周边 WiFi…",
    });

    expect(controller.store.getState().progress?.pct).toBe(42);
    expect(root.textContent).toContain("42%");
    expect(root.textContent).toContain("正在扫描周边 WiFi…");
    expect(root.querySelector('[data-stage="wifi"]')?.className).toContain("stage-active");

    deferred.resolve(COLLECT_FULL);
    await running;

    expect(controller.store.getState().screen).toBe("result");
    expect(controller.store.getState().collect).toEqual(COLLECT_FULL);
  });

  it("⑥ import_pending 事件 → 弹导入确认页", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();

    fake.emitImportPending({ import_id: "imp-1", preview: PREVIEW });

    expect(controller.store.getState().screen).toBe("import");
    expect(controller.store.getState().importPreview).toEqual(PREVIEW);
    expect(root.textContent).toContain(
      importConfirm(PREVIEW.ticket_no, PREVIEW.campus_name, PREVIEW.server_host),
    );
  });

  it("⑦ 结果摘要 → 展示预检分类、WiFi/网卡与系统信息", async () => {
    const fake = createFakeIpc();
    const { root } = await runDetection(fake);

    expect(root.textContent).toContain("预检分类 A");
    expect(root.textContent).toContain(
      "已连上校园网，但无法访问外网：问题可能在出口或认证，不是你的设备配置问题。",
    );
    expect(root.textContent).toContain("WLAN");
    expect(root.textContent).toContain("10.1.2.3");
    expect(root.textContent).toContain("10.2.12.153");
    expect(root.textContent).toContain("Windows 11");
    expect(root.textContent).toContain("10.0.26300");
  });

  it("⑧ 设置页清除配置 → 回到独立模式", async () => {
    const fake = createFakeIpc({ configCurrent: vi.fn(async () => CONFIG) });
    const { root, controller } = setup(fake);
    await controller.start();

    controller.openSettings();
    expect(controller.store.getState().screen).toBe("settings");
    expect(root.textContent).toContain("设置与关于");

    await controller.clearConfig();

    expect(controller.store.getState().config).toBeNull();
    expect(controller.store.getState().screen).toBe("detect");
    expect(root.textContent).toContain("已清除配置，当前为独立模式。");
  });
});

describe("M2 全量 UI 交互（T18）", () => {
  it("⑥ 隐私同意前不采集；同意后才调用 collect_full", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();

    await controller.startDetection();

    expect(fake.client.collectFull).not.toHaveBeenCalled();
    expect(controller.store.getState().screen).toBe("detect");
    expect(root.textContent).toContain(CONSENT_REQUIRED);
    expect(root.querySelector<HTMLButtonElement>('[data-action="start-detect"]')?.disabled).toBe(
      true,
    );

    controller.setPrivacyConsent(true);
    expect(root.querySelector<HTMLButtonElement>('[data-action="start-detect"]')?.disabled).toBe(
      false,
    );

    await controller.startDetection();
    expect(fake.client.collectFull).toHaveBeenCalledTimes(1);
    expect(controller.store.getState().screen).toBe("result");
  });

  it("⑤ 进度按 9 个 stage 推进，取消调用 cancel_collect 且保留已完成部分", async () => {
    const deferred = createDeferred<CollectFull>();
    const fake = createFakeIpc({ collectFull: vi.fn(() => deferred.promise) });
    const { root, controller } = setup(fake);
    await controller.start();
    controller.setPrivacyConsent(true);

    const running = controller.startDetection();

    const stages: CollectProgress["stage"][] = [
      "precheck",
      "adapters",
      "system",
      "wifi",
      "location",
      "perf",
      "traceroute",
      "speed",
    ];
    stages.forEach((stage, index) => {
      fake.emitProgress({
        run_id: "run-2",
        stage,
        pct: index * 10,
        message: "stage-" + stage,
      });
    });

    // 9 个 stage 都在进度页出现
    const stageItems = [...root.querySelectorAll("[data-stage]")].map((item) =>
      item.getAttribute("data-stage"),
    );
    expect(stageItems).toEqual([
      "precheck",
      "adapters",
      "system",
      "wifi",
      "location",
      "perf",
      "traceroute",
      "speed",
      "done",
    ]);
    expect(root.querySelector('[data-stage="speed"]')?.className).toContain("stage-active");
    expect(root.querySelector('[data-stage="traceroute"]')?.className).toContain("stage-done");
    expect(root.querySelector('[data-stage="precheck"]')?.className).toContain("stage-done");

    const cancelButton = root.querySelector<HTMLButtonElement>('[data-action="cancel-collect"]');
    expect(cancelButton).not.toBeNull();
    cancelButton?.click();

    await vi.waitFor(() => {
      expect(fake.client.cancelCollect).toHaveBeenCalledWith("run-2");
    });

    deferred.resolve({ ...COLLECT_FULL, cancelled: true });
    await running;

    expect(controller.store.getState().screen).toBe("result");
    expect(controller.store.getState().collect?.cancelled).toBe(true);
    expect(root.textContent).toContain(CANCELLED_KEEP);
  });

  it("③ 快速修复：detect → 执行前确认 → apply 成功", async () => {
    const fake = createFakeIpc();
    const { root, controller } = await runDetection(fake);

    // 结果页「快速修复」按钮进入修复页并执行 fix_detect
    root.querySelector<HTMLButtonElement>('[data-action="open-fix"]')?.click();
    await vi.waitFor(() => {
      expect(fake.client.fixDetect).toHaveBeenCalledTimes(1);
    });
    await vi.waitFor(() => {
      expect(controller.store.getState().screen).toBe("fix");
      expect(root.textContent).toContain("【时钟不正确】");
    });
    const text = root.textContent ?? "";
    expect(text).toContain("【代理不可达】");
    expect(text).toContain("【DNS 不可用】");
    expect(text).toContain("设备时间与服务器相差 300 秒");

    // 选择修复方式 → 只进入确认，不执行
    root.querySelector<HTMLButtonElement>('[data-action="fix-clock-sync"]')?.click();
    expect(controller.store.getState().fixPending).toMatchObject({
      key: "clock",
      optionId: "sync",
    });
    expect(fake.client.fixApply).not.toHaveBeenCalled();
    expect(root.textContent).toContain("确认执行修复");

    // 取消确认 → 不执行
    root.querySelector<HTMLButtonElement>('[data-action="cancel-fix"]')?.click();
    expect(controller.store.getState().fixPending).toBeNull();
    expect(fake.client.fixApply).not.toHaveBeenCalled();

    // 再次选择并确认 → 执行 fix_apply
    root.querySelector<HTMLButtonElement>('[data-action="fix-clock-sync"]')?.click();
    root.querySelector<HTMLButtonElement>('[data-action="confirm-fix"]')?.click();
    await vi.waitFor(() => {
      expect(fake.client.fixApply).toHaveBeenCalledWith({ key: "clock", optionId: "sync" });
    });
    await vi.waitFor(() => {
      expect(controller.store.getState().fixResults.clock).toEqual(FIX_APPLY_CLOCK_FIXED);
    });
    expect(root.textContent).toContain("已同步系统时间。");
  });

  it("③ 修复失败且 restored=true → 显示修复未完成 + 回滚提示", async () => {
    const fixApply = vi.fn(async (): Promise<FixApplyResult> => {
      return FIX_APPLY_PROXY_FAILED;
    });
    const fake = createFakeIpc({ fixApply });
    const { root, controller } = await runDetection(fake);
    await controller.openFix();

    root.querySelector<HTMLButtonElement>('[data-action="fix-proxy-disable"]')?.click();
    root.querySelector<HTMLButtonElement>('[data-action="confirm-fix"]')?.click();

    await vi.waitFor(() => {
      expect(fixApply).toHaveBeenCalledWith({ key: "proxy", optionId: "disable" });
    });
    await vi.waitFor(() => {
      expect(controller.store.getState().fixResults.proxy).toEqual(FIX_APPLY_PROXY_FAILED);
    });
    const text = root.textContent ?? "";
    expect(text).toContain("修复未完成：新代理不可达，已回滚");
    expect(text).toContain("已自动回滚为原配置");
  });

  it("③ 跳过某项修复 → 记录 skipped，不修改系统配置", async () => {
    const fixApply = vi.fn(async (): Promise<FixApplyResult> => ({
      key: "clock",
      result: "skipped",
      detail: "用户跳过",
      original: { skew_sec: 300 },
      restored: false,
    }));
    const fake = createFakeIpc({ fixApply });
    const { root, controller } = await runDetection(fake);
    await controller.openFix();

    root.querySelector<HTMLButtonElement>('[data-action="fix-skip-clock"]')?.click();

    await vi.waitFor(() => {
      expect(fixApply).toHaveBeenCalledWith({ key: "clock", optionId: "skip" });
    });
    await vi.waitFor(() => {
      expect(controller.store.getState().fixResults.clock?.result).toBe("skipped");
    });
    expect(root.textContent).toContain("已跳过");
  });

  it("③ 自定义输入选项把 value 传给 fix_apply", async () => {
    const fixApply = vi.fn(async (): Promise<FixApplyResult> => {
      return { ...FIX_APPLY_CLOCK_FIXED, key: "dns", result: "fixed", detail: "DNS 已切换" };
    });
    const fake = createFakeIpc({ fixApply });
    const { root, controller } = await runDetection(fake);
    await controller.openFix();

    const input = root.querySelector<HTMLInputElement>('[data-field="fix-dns-custom"]');
    if (input === null) {
      throw new Error("未找到自定义 DNS 输入框");
    }
    input.value = "10.2.12.153";
    root.querySelector<HTMLButtonElement>('[data-action="fix-dns-custom"]')?.click();
    root.querySelector<HTMLButtonElement>('[data-action="confirm-fix"]')?.click();

    await vi.waitFor(() => {
      expect(fixApply).toHaveBeenCalledWith({
        key: "dns",
        optionId: "custom",
        value: "10.2.12.153",
      });
    });
  });

  it("③ Android 引导项只展开手动步骤，不调用 fix_apply", async () => {
    const fake = createFakeIpc({ fixDetect: vi.fn(async () => FIX_DETECT_GUIDE) });
    const { root, controller } = await runDetection(fake);
    await controller.openFix();

    root.querySelector<HTMLButtonElement>('[data-action="fix-guide-clock"]')?.click();

    const guide = root.querySelector('[data-guide="clock"]');
    expect(guide).not.toBeNull();
    expect(guide?.textContent).toContain("请手动修改：");
    expect(fake.client.fixApply).not.toHaveBeenCalled();
  });

  it("④ 手动定位保存调用 location_manual_set 并回显", async () => {
    const fake = createFakeIpc();
    const { root, controller } = await runDetection(fake);

    const campus = root.querySelector<HTMLSelectElement>('[data-field="campus-code"]');
    const building = root.querySelector<HTMLInputElement>('[data-field="building"]');
    const room = root.querySelector<HTMLInputElement>('[data-field="room"]');
    if (campus === null || building === null || room === null) {
      throw new Error("未找到手动定位表单");
    }
    campus.value = "ZX";
    building.value = "3号楼";
    room.value = "301";
    root.querySelector<HTMLButtonElement>('[data-action="save-manual-location"]')?.click();

    const expected: LocationManual = { campus_code: "ZX", building: "3号楼", room: "301" };
    await vi.waitFor(() => {
      expect(fake.client.locationManualSet).toHaveBeenCalledWith(expected);
    });
    await vi.waitFor(() => {
      expect(controller.store.getState().manualLocation).toEqual(expected);
    });
    expect(root.textContent).toContain("已保存手动定位信息。");
    expect(root.textContent).toContain("中心校区 / 3号楼 / 301");
  });

  it("⑦ 测速不可达 → 结果页显示【网络不可达，测速无法进行】", async () => {
    const fake = createFakeIpc({
      collectFull: vi.fn(async () => COLLECT_FULL_SPEED_UNREACHABLE),
    });
    const { root } = await runDetection(fake);
    expect(root.textContent).toContain(SPEED_UNAVAILABLE);
  });

  it("BR-05 collect_full 失败 → 降级为 collect_minimal 且不阻断后续", async () => {
    const fake = createFakeIpc({
      collectFull: vi.fn(async () => {
        throw new IpcError("collect_failed", "wifi scan crashed");
      }),
      collectMinimal: vi.fn(async () => MINIMAL_COLLECT),
    });
    const { root, controller } = await runDetection(fake);

    expect(controller.store.getState().screen).toBe("result");
    expect(controller.store.getState().collect).toBeNull();
    expect(controller.store.getState().minimalCollect).toEqual(MINIMAL_COLLECT);
    expect(controller.store.getState().collectDegraded).toBe(true);
    expect(root.textContent).toContain(COLLECT_DEGRADED);
    expect(root.textContent).toContain("最小采集");
  });
});

describe("T19-FE 前端修复批次（rev-client M1/T18 评审）", () => {
  it("页脚隐私文案与首屏一致：只上传到用户导入的工单", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();

    const footer = root.querySelector(".app-footer");
    expect(footer?.textContent).toBe(FOOTER_PRIVACY);
    expect(footer?.textContent).toContain("仅上传到你导入的工单");
    expect(footer?.textContent).not.toContain("不上传隐私数据");
  });

  it("首屏导入入口与设置页展示 B15 协议未注册文案", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();

    // 首屏（含「从剪贴板导入」按钮）提示协议未注册时改用剪贴板导入
    expect(root.textContent).toContain(PROTOCOL_NOT_REGISTERED);
    expect(
      root.querySelector<HTMLButtonElement>('[data-action="import-clipboard"]'),
    ).not.toBeNull();

    // 导入确认页同样保留该静态提示
    await controller.importFromText("sdunetscanner://import?code=abc");
    expect(controller.store.getState().screen).toBe("import");
    expect(root.textContent).toContain(PROTOCOL_NOT_REGISTERED);

    controller.openSettings();
    expect(controller.store.getState().screen).toBe("settings");
    expect(root.textContent).toContain(PROTOCOL_NOT_REGISTERED);
  });

  it("platform_status 必填：unsupported 时显示「本平台暂不支持」", async () => {
    const fake = createFakeIpc({
      appInfo: vi.fn(async (): Promise<AppInfo> => ({
        ...APP_INFO,
        platform: "macos",
        platform_status: { kind: "unsupported", reason: "deferred_to_step2" },
      })),
    });
    const { root, controller } = setup(fake);
    await controller.start();

    expect(controller.store.getState().unsupportedPlatform).toBe(true);
    expect(root.textContent).toContain(PLATFORM_UNSUPPORTED);
  });

  it("version_check.default_base_url=null 时版本检查正常（不展示 null）", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();

    await controller.checkVersion();

    expect(controller.store.getState().version?.default_base_url).toBeNull();
    expect(root.textContent).toContain("当前已是最新版本。");
    expect(root.textContent).not.toContain("null");
  });

  it("导入返回 config_ticket_closed → 展示「该工单已结束」而非错误码", async () => {
    const fake = createFakeIpc({
      configImportPreview: vi.fn(async () => {
        throw new IpcError("config_ticket_closed", "ticket closed");
      }),
    });
    const { root, controller } = setup(fake);
    await controller.start();

    await controller.importFromText("sdunetscanner://import?code=closed");

    expect(controller.store.getState().screen).toBe("detect");
    expect(root.textContent).toContain(TICKET_CLOSED);
    expect(root.textContent).not.toContain("config_ticket_closed");
  });

  it("上传返回 {ok:true} 但缺 code → 按失败兜底，不展示 undefined", async () => {
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      reportBuildAndUpload: vi.fn(async () => ({ ok: true }) as unknown as UploadResult),
    });
    const { root, controller } = await runDetection(fake);

    await controller.uploadReport();

    const upload = controller.store.getState().upload;
    expect(upload?.ok).toBe(false);
    expect(controller.store.getState().screen).toBe("upload");
    expect(root.textContent).toContain(UPLOAD_FAILED_NO_PATH);
    expect(root.textContent).not.toContain("undefined");
    expect(root.textContent).toContain("重试上传");
  });

  it("上传成功且带 ticket_url → 完成页展示可复制的工单链接", async () => {
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      reportBuildAndUpload: vi.fn(async () => ({
        ...UPLOAD_SUCCESS,
        ticket_url: "/tickets/123",
      })),
    });
    const { root, controller } = await runDetection(fake);

    await controller.uploadReport();

    expect(controller.store.getState().upload).toMatchObject({ ok: true, code: "DIAG-ABC123" });
    const link = root.querySelector<HTMLInputElement>('[aria-label="工单链接"]');
    expect(link?.value).toBe("/tickets/123");
    expect(root.textContent).toContain(TICKET_LINK_HINT);
  });
});
describe("A18/B10 未上传报告续传提示（首屏）", () => {
  it("启动 pending_report_get 有报告 → 首屏展示工单/时间/大小与三动作", async () => {
    const fake = createFakeIpc({ pendingReportGet: vi.fn(async () => PENDING_INFO) });
    const { root, controller } = setup(fake);
    await controller.start();

    expect(controller.store.getState().pendingReport).toEqual(PENDING_INFO);
    expect(root.textContent).toContain("发现未上传报告");
    expect(root.textContent).toContain(CONFIG.ticket_no);
    expect(root.textContent).toContain(PENDING_REPORT_PROMPT);
    expect(root.textContent).toContain("12.1 KB");
    expect(root.querySelector('[data-action="pending-continue"]')).not.toBeNull();
    expect(root.querySelector('[data-action="pending-restart"]')).not.toBeNull();
    expect(root.querySelector('[data-action="pending-discard"]')).not.toBeNull();
  });

  it("pending_report_found 事件 → 首屏弹出续传提示（事件晚到也生效）", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();
    expect(controller.store.getState().pendingReport).toBeNull();

    fake.emitPendingFound(PENDING_FOUND);

    expect(controller.store.getState().pendingReport?.bytes).toBe(PENDING_INFO.bytes);
    expect(root.textContent).toContain("发现未上传报告");
  });

  it("继续上传成功 → 清除 pending 提示并进入上传结果页", async () => {
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      pendingReportGet: vi.fn(async () => PENDING_INFO),
    });
    const { root, controller } = setup(fake);
    await controller.start();

    await controller.continuePendingReport();

    expect(fake.client.pendingReportRetry).toHaveBeenCalledTimes(1);
    const state = controller.store.getState();
    expect(state.pendingReport).toBeNull();
    expect(state.upload?.ok).toBe(true);
    expect(state.screen).toBe("upload");
    expect(root.textContent).toContain("DIAG-ABC123");
    expect(root.textContent).not.toContain("发现未上传报告");
  });

  it("继续上传失败 → 保持 pending 并展示兜底（含保存路径）", async () => {
    const fake = createFakeIpc({
      pendingReportGet: vi.fn(async () => PENDING_INFO),
      pendingReportRetry: vi.fn(async () => UPLOAD_FAILURE),
    });
    const { root, controller } = setup(fake);
    await controller.start();

    await controller.continuePendingReport();

    const state = controller.store.getState();
    expect(state.pendingReport).toEqual(PENDING_INFO);
    expect(state.screen).toBe("detect");
    expect(fake.client.pendingReportDiscard).not.toHaveBeenCalled();
    expect(root.textContent).toContain(UPLOAD_FAILURE.saved_path);
    expect(root.textContent).toContain("上传离线报告");
    expect(root.textContent).toContain("发现未上传报告");
  });

  it("重新采集 → 保留原报告文件（不调用 discard），同意后开始新采集", async () => {
    const fake = createFakeIpc({ pendingReportGet: vi.fn(async () => PENDING_INFO) });
    const { root, controller } = setup(fake);
    await controller.start();
    controller.setPrivacyConsent(true);

    root.querySelector<HTMLButtonElement>('[data-action="pending-restart"]')?.click();

    await vi.waitFor(() => {
      expect(fake.client.collectFull).toHaveBeenCalledTimes(1);
    });
    expect(fake.client.pendingReportDiscard).not.toHaveBeenCalled();
    expect(controller.store.getState().pendingReport).toBeNull();
    expect(controller.store.getState().screen).toBe("result");
  });

  it("重新采集但未同意隐私 → 提示先同意，不发起采集", async () => {
    const fake = createFakeIpc({ pendingReportGet: vi.fn(async () => PENDING_INFO) });
    const { root, controller } = setup(fake);
    await controller.start();

    await controller.restartAfterPending();

    expect(fake.client.collectFull).not.toHaveBeenCalled();
    expect(controller.store.getState().pendingReport).toBeNull();
    expect(root.textContent).toContain(PENDING_REPORT_RESTART_NEED_CONSENT);
  });

  it("丢弃 → 调用 pending_report_discard 并清除提示", async () => {
    const fake = createFakeIpc({ pendingReportGet: vi.fn(async () => PENDING_INFO) });
    const { root, controller } = setup(fake);
    await controller.start();

    await controller.discardPendingReport();

    expect(fake.client.pendingReportDiscard).toHaveBeenCalledTimes(1);
    expect(controller.store.getState().pendingReport).toBeNull();
    expect(root.textContent).toContain(PENDING_REPORT_DISCARDED);
    expect(root.textContent).not.toContain("发现未上传报告");
  });

  it("本次上传成功 → 同步清除 pending 提示（Rust 已清 pending 文件）", async () => {
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      pendingReportGet: vi.fn(async () => PENDING_INFO),
    });
    const { root, controller } = await runDetection(fake);
    expect(controller.store.getState().pendingReport).toEqual(PENDING_INFO);

    await controller.uploadReport();

    expect(controller.store.getState().pendingReport).toBeNull();
    expect(root.textContent).not.toContain("发现未上传报告");
  });
});

describe("T19：import_failed 事件 → §6 具体文案", () => {
  it.each([
    ["config_expired", CONFIG_EXPIRED],
    ["config_tampered", SIGNATURE_INVALID],
    ["config_network", CONFIG_NETWORK_ERROR],
    ["config_ticket_closed", TICKET_CLOSED],
  ])("%s → 展示对应文案且不回显错误码", async (code, text) => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();

    fake.emitImportFailed({ code });

    expect(controller.store.getState().error?.code).toBe(code);
    expect(root.textContent).toContain(text);
    expect(root.textContent).not.toContain(code);
  });
});

describe("T19：剪贴板插件化与 opener 打开工单", () => {
  it("从剪贴板导入走注入的 ClipboardPort（不再用 navigator.clipboard）", async () => {
    const readText = vi.fn(async () => "sdunetscanner://import?code=abc");
    const clipboard: ClipboardPort = { readText, writeText: vi.fn(async () => {}) };
    const fake = createFakeIpc();
    const { controller } = setup(fake, { clipboard });
    await controller.start();

    await controller.importFromClipboard();

    expect(readText).toHaveBeenCalledTimes(1);
    expect(fake.client.configImportPreview).toHaveBeenCalledWith("sdunetscanner://import?code=abc");
    expect(controller.store.getState().screen).toBe("import");
  });

  it("剪贴板插件不可用 → 保留手动粘贴提示，不调用 IPC", async () => {
    const clipboard: ClipboardPort = {
      readText: vi.fn(async () => {
        throw new Error("clipboard denied");
      }),
      writeText: vi.fn(async () => {}),
    };
    const fake = createFakeIpc();
    const { root, controller } = setup(fake, { clipboard });
    await controller.start();

    await controller.importFromClipboard();

    expect(root.textContent).toContain("无法读取剪贴板");
    expect(fake.client.configImportPreview).not.toHaveBeenCalled();
  });

  it("copyText 经剪贴板端口写入（成功 true / 失败 false）", async () => {
    const writeText = vi.fn(async () => {});
    const clipboard: ClipboardPort = { readText: vi.fn(async () => ""), writeText };
    const fake = createFakeIpc();
    const { controller } = setup(fake, { clipboard });
    await controller.start();

    await expect(controller.copyText("https://net-tool.test.invalid/tickets/1")).resolves.toBe(
      true,
    );
    expect(writeText).toHaveBeenCalledWith("https://net-tool.test.invalid/tickets/1");

    const failing: ClipboardPort = {
      readText: vi.fn(async () => ""),
      writeText: vi.fn(async () => {
        throw new Error("denied");
      }),
    };
    const second = setup(createFakeIpc(), { clipboard: failing });
    await second.controller.start();
    await expect(second.controller.copyText("x")).resolves.toBe(false);
  });

  it("上传成功页「打开工单」→ opener 打开 https 绝对地址（相对路径按配置域补全）", async () => {
    const open = vi.fn(async () => {});
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      reportBuildAndUpload: vi.fn(async () => ({
        ...UPLOAD_SUCCESS,
        ticket_url: "/tickets/123",
      })),
    });
    const { root, controller } = await runDetection(fake, { opener: openerWith(open) });
    await controller.uploadReport();
    expect(controller.store.getState().screen).toBe("upload");

    root.querySelector<HTMLButtonElement>('[data-action="open-ticket-url"]')?.click();

    await vi.waitFor(() => {
      expect(open).toHaveBeenCalledWith("https://net-tool.test.invalid/tickets/123");
    });
  });

  it("opener 打开失败 → 提示复制链接兜底", async () => {
    const open = vi.fn(async () => {
      throw new Error("no browser");
    });
    const fake = createFakeIpc({
      configCurrent: vi.fn(async () => CONFIG),
      reportBuildAndUpload: vi.fn(async () => ({
        ...UPLOAD_SUCCESS,
        ticket_url: "https://net-tool.test.invalid/tickets/123",
      })),
    });
    const { root, controller } = await runDetection(fake, { opener: openerWith(open) });
    await controller.uploadReport();

    root.querySelector<HTMLButtonElement>('[data-action="open-ticket-url"]')?.click();

    await vi.waitFor(() => {
      expect(controller.store.getState().notice).toBe(TICKET_OPEN_FAILED);
    });
    expect(root.textContent).toContain(TICKET_OPEN_FAILED);
  });

  it("不安全 ticket_url → 阻止打开并提示复制（不调用 opener）", async () => {
    const open = vi.fn(async () => {});
    const fake = createFakeIpc({ configCurrent: vi.fn(async () => CONFIG) });
    const { controller } = await runDetection(fake, { opener: openerWith(open) });

    await controller.openTicket("http://evil.example.com/tickets/1");

    expect(open).not.toHaveBeenCalled();
    expect(controller.store.getState().notice).toBe(TICKET_OPEN_BLOCKED);
  });

  it("独立模式导出成功 → 「打开结果所在文件夹」调用 opener.revealItemInDir(导出路径)", async () => {
    const revealItemInDir = vi.fn(async () => {});
    const fake = createFakeIpc({ configCurrent: vi.fn(async () => null) });
    const { root, controller } = await runDetection(fake, {
      opener: openerWith(
        vi.fn(async () => {}),
        revealItemInDir,
      ),
    });

    await controller.exportStandalone();
    expect(controller.store.getState().exported).toEqual(EXPORT);

    const button = root.querySelector<HTMLButtonElement>('[data-action="reveal-result"]');
    expect(button).not.toBeNull();
    expect(button?.textContent).toBe(REVEAL_FOLDER_LABEL);
    button?.click();

    await vi.waitFor(() => {
      expect(revealItemInDir).toHaveBeenCalledWith(EXPORT.path);
    });
  });

  it("打开结果文件夹失败 → 页面提示「无法打开文件夹，路径：<path>」", async () => {
    const revealItemInDir = vi.fn(async () => {
      throw new Error("no file manager");
    });
    const fake = createFakeIpc({ configCurrent: vi.fn(async () => null) });
    const { root, controller } = await runDetection(fake, {
      opener: openerWith(
        vi.fn(async () => {}),
        revealItemInDir,
      ),
    });
    await controller.exportStandalone();

    root.querySelector<HTMLButtonElement>('[data-action="reveal-result"]')?.click();

    await vi.waitFor(() => {
      expect(root.textContent).toContain(revealFailed(EXPORT.path));
    });
    await expect(controller.revealItemInDir("")).resolves.toBe(false);
  });
});
