import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

import { normalizeUploadResult } from "./controller";
import type { UploadFailure, UploadResult, UploadSuccess } from "./ipc";

const SUCCESS: UploadSuccess = {
  ok: true,
  code: "DIAG-ABC123",
  ticket_no: "ZX-20260308-0001",
  verdict_level: "warn",
  summary: "校园网出口异常",
  issue_count: 4,
  report_bytes: 12345,
  report_hash: "0123456789abcdef0123456789abcdef",
};

const FAILURE: UploadFailure = {
  ok: false,
  saved_path: "C:\\Users\\student\\report.json",
  error: { code: "upload_failed", message: "network unreachable" },
};

describe("normalizeUploadResult（配合 Rust 上传成功校验）", () => {
  it("可用成功响应与失败响应均原样返回", () => {
    expect(normalizeUploadResult(SUCCESS)).toBe(SUCCESS);
    expect(normalizeUploadResult(FAILURE)).toBe(FAILURE);
  });

  it("{ok:true} 缺 code → 归一化为失败兜底（saved_path 为空）", () => {
    const malformed = { ok: true } as unknown as UploadResult;
    const normalized = normalizeUploadResult(malformed);
    expect(normalized.ok).toBe(false);
    expect(normalized).toMatchObject({ saved_path: "" });
    if (normalized.ok === false) {
      expect(normalized.error.code).toBe("upload_failed");
      expect(normalized.saved_path).toBe("");
    }
  });

  it("code 为空串/空白 → 同样按失败兜底，不展示 undefined", () => {
    const blank = { ok: true, code: "   " } as unknown as UploadResult;
    const normalized = normalizeUploadResult(blank);
    expect(normalized.ok).toBe(false);
    expect(JSON.stringify(normalized)).not.toContain("undefined");
  });

  it("ok:true 且带 saved_path 时保留兜底路径（BR-12 文案可展示）", () => {
    const malformed = {
      ok: true,
      saved_path: "C:\\Users\\student\\fallback.json",
    } as unknown as UploadResult;
    expect(normalizeUploadResult(malformed)).toMatchObject({
      ok: false,
      saved_path: "C:\\Users\\student\\fallback.json",
    });
  });
});
