import { afterEach, describe, expect, it, vi } from "vitest";
import { importConfirm, standaloneExport } from "../copy";
import { IpcError } from "../ipc";
import type {
  AppInfo,
  CollectProgress,
  CollectSummary,
  CurrentConfig,
  ExportResult,
  ImportPendingPayload,
  ImportPreview,
  IpcClient,
  UploadFailure,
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

const COLLECT: CollectSummary = {
  run_id: "run-1",
  started_at: "2026-12-13T02:00:00Z",
  finished_at: "2026-12-13T02:00:05Z",
  precheck: {
    classification: "A",
    steps: [
      { key: "gateway", ok: true, rtt_ms: 3 },
      { key: "campus_dns", ok: true, rtt_ms: 12 },
      { key: "internet", ok: false, error: "timeout" },
    ],
  },
  adapters: [
    {
      name: "WLAN",
      type: "wifi",
      mac: "AA:BB:CC:DD:EE:FF",
      ipv4: ["10.1.2.3"],
      gateway: "10.1.2.1",
      dns: ["10.2.12.153"],
    },
  ],
  system: { os_name: "Windows 11", os_version: "10.0.26300", arch: "x86_64" },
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

interface FakeIpc {
  client: IpcClient;
  readonly progressHandlers: Array<(progress: CollectProgress) => void>;
  readonly importHandlers: Array<(pending: ImportPendingPayload) => void>;
  emitProgress(progress: CollectProgress): void;
  emitImportPending(pending: ImportPendingPayload): void;
}

/** 构造可注入的 IPC 替身；事件订阅可手动触发，模拟 Tauri emit。 */
function createFakeIpc(overrides: Partial<IpcClient> = {}): FakeIpc {
  const progressHandlers: Array<(progress: CollectProgress) => void> = [];
  const importHandlers: Array<(pending: ImportPendingPayload) => void> = [];

  const client: IpcClient = {
    appInfo: vi.fn(async () => APP_INFO),
    configCurrent: vi.fn(async () => null),
    configImportPreview: vi.fn(async () => PREVIEW),
    configImportConfirm: vi.fn(async () => CONFIG),
    configClear: vi.fn(async () => null),
    collectMinimal: vi.fn(async () => COLLECT),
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
    ...overrides,
  };

  return {
    client,
    progressHandlers,
    importHandlers,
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
  };
}

function setup(fake: FakeIpc): { root: HTMLElement; controller: ReturnType<typeof createAppView> } {
  const root = document.createElement("div");
  document.body.append(root);
  const controller = createAppView(root, fake.client);
  return { root, controller };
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

describe("M1 最小 UI 交互", () => {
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
    expect(root.textContent).toContain(`配置已导入，当前工单：${CONFIG.ticket_no}。`);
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
    const { root, controller } = setup(fake);
    await controller.start();
    await controller.startDetection();
    expect(controller.store.getState().screen).toBe("result");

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
    const { root, controller } = setup(fake);
    await controller.start();
    expect(root.textContent).toContain("当前未导入工单配置");

    await controller.startDetection();
    expect(root.textContent).toContain("导出 JSON");

    await controller.exportStandalone();

    expect(controller.store.getState().exported).toEqual(EXPORT);
    expect(root.textContent).toContain(standaloneExport(EXPORT.path));
    expect(root.textContent).toContain("上传离线报告");
  });

  it("⑤ collect_progress 事件 → 更新进度页阶段与百分比", async () => {
    const deferred = createDeferred<CollectSummary>();
    const fake = createFakeIpc({ collectMinimal: vi.fn(() => deferred.promise) });
    const { root, controller } = setup(fake);
    await controller.start();

    const running = controller.startDetection();
    expect(controller.store.getState().screen).toBe("collect");

    fake.emitProgress({
      run_id: "run-1",
      stage: "adapters",
      pct: 42,
      message: "正在读取网卡信息…",
    });

    expect(controller.store.getState().progress?.pct).toBe(42);
    expect(root.textContent).toContain("42%");
    expect(root.textContent).toContain("正在读取网卡信息…");
    expect(root.querySelector('[data-stage="adapters"]')?.className).toContain("stage-active");

    deferred.resolve(COLLECT);
    await running;

    expect(controller.store.getState().screen).toBe("result");
    expect(controller.store.getState().collect).toEqual(COLLECT);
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

  it("⑦ 结果摘要 → 展示预检分类、网卡与系统信息", async () => {
    const fake = createFakeIpc();
    const { root, controller } = setup(fake);
    await controller.start();
    await controller.startDetection();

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
