import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: vi.fn(),
}));
vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({
  readText: vi.fn(),
  writeText: vi.fn(),
}));

import { isTauri } from "@tauri-apps/api/core";
import {
  readText as pluginReadText,
  writeText as pluginWriteText,
} from "@tauri-apps/plugin-clipboard-manager";
import { systemClipboard } from "./clipboard";

const isTauriMock = vi.mocked(isTauri);
const readTextMock = vi.mocked(pluginReadText);
const writeTextMock = vi.mocked(pluginWriteText);

beforeEach(() => {
  isTauriMock.mockReset();
  readTextMock.mockReset();
  writeTextMock.mockReset();
});

describe("T19：剪贴板插件化（tauri-plugin-clipboard-manager）", () => {
  it("Tauri 环境：读写都走插件而不是 navigator.clipboard", async () => {
    isTauriMock.mockReturnValue(true);
    readTextMock.mockResolvedValue("sdunetscanner://import?code=abc");
    writeTextMock.mockResolvedValue();

    await expect(systemClipboard.readText()).resolves.toBe("sdunetscanner://import?code=abc");
    await systemClipboard.writeText("https://net-tool.test.invalid/tickets/1");

    expect(readTextMock).toHaveBeenCalledTimes(1);
    expect(writeTextMock).toHaveBeenCalledWith("https://net-tool.test.invalid/tickets/1");
  });

  it("非 Tauri 环境（浏览器预览/单测）：抛错交由调用方降级", async () => {
    isTauriMock.mockReturnValue(false);
    await expect(systemClipboard.readText()).rejects.toThrow(/clipboard unavailable/);
    await expect(systemClipboard.writeText("x")).rejects.toThrow(/clipboard unavailable/);
    expect(readTextMock).not.toHaveBeenCalled();
    expect(writeTextMock).not.toHaveBeenCalled();
  });

  it("插件调用失败时错误透传（调用方提示手动粘贴/复制）", async () => {
    isTauriMock.mockReturnValue(true);
    readTextMock.mockRejectedValue(new Error("clipboard permission denied"));
    await expect(systemClipboard.readText()).rejects.toThrow(/permission denied/);
  });
});
