import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  EVENT_COLLECT_PROGRESS,
  EVENT_IMPORT_FAILED,
  EVENT_IMPORT_PENDING,
  EVENT_PENDING_REPORT_FOUND,
  IpcError,
  createIpc,
  isUsableUploadSuccess,
  normalizeIpcError,
} from "./ipc";
import type { CollectProgress, ImportPreview, UploadResult } from "./ipc";

/** 非泛型替身，便于断言命令名与参数（真实 invoke 是泛型函数）。 */
const invokeMock = vi.mocked(
  invoke as unknown as (command: string, args?: Record<string, unknown>) => Promise<unknown>,
);
const isTauriMock = vi.mocked(isTauri);
const listenMock = vi.mocked(
  listen as unknown as (
    eventName: string,
    handler: (event: { payload: unknown }) => void,
  ) => Promise<() => void>,
);

const PREVIEW: ImportPreview = {
  import_id: "imp-1",
  kind: "import_code_link",
  ticket_no: "ZX-20260308-0001",
  campus_code: "ZX",
  campus_name: "中心校区",
  server_host: "net-tool.test.invalid",
  expires_at: "2026-12-20T00:00:00Z",
  kid: "test-2026-12",
  requires_network: true,
  warnings: [],
};

beforeEach(() => {
  invokeMock.mockReset();
  listenMock.mockReset();
  isTauriMock.mockReset();
  isTauriMock.mockReturnValue(true);
  invokeMock.mockResolvedValue(null);
});

describe("ipc 契约封装", () => {
  it("按 ipc-contract 调用每个命令（命令名与参数 snake_case）", async () => {
    const client = createIpc();
    const cases: ReadonlyArray<{
      readonly run: () => Promise<unknown>;
      readonly command: string;
      readonly args?: Record<string, unknown>;
    }> = [
      { run: () => client.appInfo(), command: "app_info" },
      { run: () => client.configCurrent(), command: "config_current" },
      {
        run: () => client.configImportPreview("sdunetscanner://import?code=abc"),
        command: "config_import_preview",
        args: { text: "sdunetscanner://import?code=abc" },
      },
      {
        run: () => client.configImportConfirm("imp-1"),
        command: "config_import_confirm",
        args: { import_id: "imp-1" },
      },
      { run: () => client.configClear(), command: "config_clear" },
      { run: () => client.collectMinimal(), command: "collect_minimal" },
      { run: () => client.reportBuildAndUpload(), command: "report_build_and_upload" },
      { run: () => client.reportExport(), command: "report_export" },
      // A18：未上传报告续传（pending_report_get / retry / discard）
      { run: () => client.pendingReportGet(), command: "pending_report_get" },
      { run: () => client.pendingReportRetry(), command: "pending_report_retry" },
      { run: () => client.pendingReportDiscard(), command: "pending_report_discard" },
      { run: () => client.versionCheck(), command: "version_check" },
      // M2 命令（ipc-contract §2A）
      { run: () => client.collectFull(), command: "collect_full", args: {} },
      {
        run: () =>
          client.collectFull({
            targets: [{ key: "gateway", host: "10.0.0.1" }],
            timeoutMs: 30000,
          }),
        command: "collect_full",
        args: { targets: [{ key: "gateway", host: "10.0.0.1" }], timeout_ms: 30000 },
      },
      {
        run: () => client.cancelCollect("run-2"),
        command: "cancel_collect",
        args: { run_id: "run-2" },
      },
      { run: () => client.fixDetect(), command: "fix_detect" },
      {
        run: () => client.fixApply({ key: "dns", optionId: "preset", value: "10.2.12.153" }),
        command: "fix_apply",
        args: { key: "dns", option_id: "preset", value: "10.2.12.153" },
      },
      {
        run: () => client.fixApply({ key: "proxy", optionId: "disable" }),
        command: "fix_apply",
        args: { key: "proxy", option_id: "disable" },
      },
      {
        run: () => client.locationManualSet({ campus_code: "ZX", building: "3号楼", room: "301" }),
        command: "location_manual_set",
        args: { campus_code: "ZX", building: "3号楼", room: "301" },
      },
    ];

    for (const item of cases) {
      invokeMock.mockClear();
      await item.run();
      const calls = invokeMock.mock.calls;
      expect(calls.length).toBe(1);
      const first = calls[0];
      if (first === undefined) {
        throw new Error("缺少 invoke 调用");
      }
      expect(first[0]).toBe(item.command);
      expect(first[1]).toEqual(item.args);
    }
  });

  it("默认实现透传 invoke 的返回值", async () => {
    invokeMock.mockResolvedValue(PREVIEW);
    await expect(createIpc().configImportPreview("x")).resolves.toEqual(PREVIEW);
  });

  it("注入 invoker 时使用替身而不触碰 Tauri", async () => {
    const calls: Array<{ command: string; args?: Record<string, unknown> }> = [];
    const client = createIpc({
      invoke: async <T>(command: string, args?: Record<string, unknown>): Promise<T> => {
        calls.push({ command, args });
        return null as T;
      },
    });

    await client.configImportConfirm("imp-9");
    expect(calls).toEqual([{ command: "config_import_confirm", args: { import_id: "imp-9" } }]);
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("非 Tauri 环境 (jsdom) 抛 IpcError 而非 TypeError", async () => {
    isTauriMock.mockReturnValue(false);
    const client = createIpc();
    await expect(client.appInfo()).rejects.toBeInstanceOf(IpcError);
    await expect(client.appInfo()).rejects.toMatchObject({ code: "internal" });
  });

  it("后端错误对象归一化为 IpcError（code 可用于文案映射）", async () => {
    invokeMock.mockRejectedValue({ code: "config_tampered", message: "签名校验失败" });
    const client = createIpc();

    await expect(client.configImportPreview("bad")).rejects.toMatchObject({
      code: "config_tampered",
      message: "签名校验失败",
    });
  });

  it("normalizeIpcError 兼容字符串 / Error / 空值", () => {
    expect(normalizeIpcError("boom")).toMatchObject({ code: "internal", message: "boom" });
    expect(normalizeIpcError(new Error("oops"))).toMatchObject({
      code: "internal",
      message: "oops",
    });
    expect(normalizeIpcError(null)).toMatchObject({ code: "internal" });
  });

  it("订阅 collect_progress 事件并解包 payload", async () => {
    listenMock.mockResolvedValue(() => {});
    const progress: CollectProgress = {
      run_id: "run-1",
      stage: "adapters",
      pct: 42,
      message: "正在读取网卡信息…",
    };
    const handler = vi.fn();

    await createIpc().onCollectProgress(handler);

    const calls = listenMock.mock.calls;
    expect(calls.length).toBe(1);
    const first = calls[0];
    if (first === undefined) {
      throw new Error("缺少 listen 调用");
    }
    expect(first[0]).toBe(EVENT_COLLECT_PROGRESS);
    first[1]({ payload: progress });
    expect(handler).toHaveBeenCalledWith(progress);
  });

  it("M2 collect_progress 支持 9 个 stage（含 wifi/traceroute/speed）", async () => {
    listenMock.mockResolvedValue(() => {});
    const handler = vi.fn();
    await createIpc().onCollectProgress(handler);
    const first = listenMock.mock.calls[0];
    if (first === undefined) {
      throw new Error("缺少 listen 调用");
    }
    const stages: CollectProgress["stage"][] = [
      "precheck",
      "adapters",
      "system",
      "wifi",
      "location",
      "perf",
      "traceroute",
      "speed",
      "done",
    ];
    stages.forEach((stage, index) => {
      first[1]({ payload: { run_id: "run-2", stage, pct: index * 10, message: stage } });
    });
    expect(handler).toHaveBeenCalledTimes(stages.length);
    expect(handler.mock.calls.at(-1)?.[0]).toMatchObject({ stage: "done", pct: 80 });
  });

  it("上传成功响应必须带非空 code（配合 Rust 修复，缺 code 按失败）", () => {
    const ok = (value: unknown): UploadResult => value as UploadResult;

    expect(isUsableUploadSuccess(ok({ ok: true }))).toBe(false);
    expect(isUsableUploadSuccess(ok({ ok: true, code: "" }))).toBe(false);
    expect(isUsableUploadSuccess(ok({ ok: true, code: "   " }))).toBe(false);
    expect(isUsableUploadSuccess(ok({ ok: true, code: "DIAG-ABC123" }))).toBe(true);
    expect(
      isUsableUploadSuccess(
        ok({ ok: false, saved_path: "C:\\tmp\\r.json", error: { code: "upload_failed" } }),
      ),
    ).toBe(false);
  });

  it("订阅 import_pending 事件并解包 payload", async () => {
    listenMock.mockResolvedValue(() => {});
    const handler = vi.fn();

    await createIpc().onImportPending(handler);

    const calls = listenMock.mock.calls;
    const first = calls[0];
    if (first === undefined) {
      throw new Error("缺少 listen 调用");
    }
    expect(first[0]).toBe(EVENT_IMPORT_PENDING);
    first[1]({ payload: { import_id: "imp-1", preview: PREVIEW } });
    expect(handler).toHaveBeenCalledWith({ import_id: "imp-1", preview: PREVIEW });
  });
});
describe("A18/T19：新增事件订阅", () => {
  it("订阅 pending_report_found 并解包 payload（bytes/ticket_no/created_at）", async () => {
    listenMock.mockResolvedValue(() => {});
    const handler = vi.fn();
    await createIpc().onPendingReportFound(handler);

    const calls = listenMock.mock.calls;
    const first = calls[0];
    if (first === undefined) {
      throw new Error("缺少 listen 调用");
    }
    expect(first[0]).toBe(EVENT_PENDING_REPORT_FOUND);
    first[1]({
      payload: { bytes: 12345, ticket_no: "ZX-20260308-0001", created_at: "2026-12-13T04:00:00Z" },
    });
    expect(handler).toHaveBeenCalledWith({
      bytes: 12345,
      ticket_no: "ZX-20260308-0001",
      created_at: "2026-12-13T04:00:00Z",
    });
  });

  it("订阅 import_failed 并只透传错误码", async () => {
    listenMock.mockResolvedValue(() => {});
    const handler = vi.fn();
    await createIpc().onImportFailed(handler);

    const first = listenMock.mock.calls[0];
    if (first === undefined) {
      throw new Error("缺少 listen 调用");
    }
    expect(first[0]).toBe(EVENT_IMPORT_FAILED);
    first[1]({ payload: { code: "config_expired" } });
    expect(handler).toHaveBeenCalledWith({ code: "config_expired" });
  });
});
