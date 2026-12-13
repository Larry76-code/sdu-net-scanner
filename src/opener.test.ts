import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: vi.fn(),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({
  openUrl: vi.fn(),
  revealItemInDir: vi.fn(),
}));

import { isTauri } from "@tauri-apps/api/core";
import {
  openUrl as pluginOpenUrl,
  revealItemInDir as pluginRevealItemInDir,
} from "@tauri-apps/plugin-opener";
import {
  isLoopbackHost,
  isSafeTicketUrl,
  normalizeHost,
  resolveTicketUrl,
  systemOpener,
} from "./opener";

const isTauriMock = vi.mocked(isTauri);
const openUrlMock = vi.mocked(pluginOpenUrl);
const revealItemInDirMock = vi.mocked(pluginRevealItemInDir);

beforeEach(() => {
  isTauriMock.mockReset();
  openUrlMock.mockReset();
  revealItemInDirMock.mockReset();
});

describe("T19：工单链接安全校验（https / 白名单域 / loopback）", () => {
  it("https 一律允许；http 仅 loopback；其它协议拒绝", () => {
    expect(isSafeTicketUrl("https://net-tool.sdu.edu.cn/tickets/1")).toBe(true);
    expect(isSafeTicketUrl("http://127.0.0.1:1420/tickets/1")).toBe(true);
    expect(isSafeTicketUrl("http://localhost/tickets/1")).toBe(true);
    expect(isSafeTicketUrl("http://evil.example.com/tickets/1")).toBe(false);
    expect(isSafeTicketUrl("ftp://net-tool.sdu.edu.cn/x")).toBe(false);
    expect(isSafeTicketUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeTicketUrl("")).toBe(false);
    expect(isSafeTicketUrl("not a url")).toBe(false);
  });

  it("配置白名单域（server_host，含端口）允许 http 绝对地址", () => {
    const allowed = ["net-tool.test.invalid"];
    expect(isSafeTicketUrl("http://net-tool.test.invalid/tickets/1", allowed)).toBe(true);
    expect(isSafeTicketUrl("http://other.invalid/tickets/1", allowed)).toBe(false);
  });

  it("主机归一化：去协议/路径/端口，保留 IPv6 方括号", () => {
    expect(normalizeHost("https://Net-Tool.Test.Invalid/tickets")).toBe("net-tool.test.invalid");
    expect(normalizeHost("127.0.0.1:1420")).toBe("127.0.0.1");
    expect(normalizeHost("http://[::1]:1420/x")).toBe("[::1]");
    expect(isLoopbackHost("127.8.8.8")).toBe(true);
    expect(isLoopbackHost("10.0.0.1")).toBe(false);
  });

  it("相对路径按配置 server_host 补全为 https 绝对地址", () => {
    expect(resolveTicketUrl("/tickets/123", "net-tool.test.invalid")).toBe(
      "https://net-tool.test.invalid/tickets/123",
    );
    expect(resolveTicketUrl("/tickets/123", "net-tool.test.invalid:50443")).toBe(
      "https://net-tool.test.invalid/tickets/123",
    );
    expect(resolveTicketUrl("/tickets/123", "")).toBeNull();
    expect(resolveTicketUrl("", "net-tool.test.invalid")).toBeNull();
  });

  it("绝对地址：https 通过；http 非白名单域返回 null", () => {
    expect(resolveTicketUrl("https://net-tool.sdu.edu.cn/t/1", "net-tool.test.invalid")).toBe(
      "https://net-tool.sdu.edu.cn/t/1",
    );
    expect(resolveTicketUrl("http://evil.example.com/t/1", "net-tool.test.invalid")).toBeNull();
  });
});

describe("T19：opener 插件封装", () => {
  it("Tauri 环境调用 tauri-plugin-opener.openUrl", async () => {
    isTauriMock.mockReturnValue(true);
    openUrlMock.mockResolvedValue();
    await systemOpener.open("https://net-tool.test.invalid/tickets/1");
    expect(openUrlMock).toHaveBeenCalledWith("https://net-tool.test.invalid/tickets/1");
  });

  it("非 Tauri 环境抛错（UI 降级为复制链接）", async () => {
    isTauriMock.mockReturnValue(false);
    await expect(systemOpener.open("https://x")).rejects.toThrow(/opener unavailable/);
    expect(openUrlMock).not.toHaveBeenCalled();
  });

  it("revealItemInDir 调用插件并透传导出路径（打开结果所在文件夹）", async () => {
    isTauriMock.mockReturnValue(true);
    revealItemInDirMock.mockResolvedValue();
    const path = "C:\\Users\\student\\AppData\\Local\\sdu-net-scanner\\report-standalone.json";
    await systemOpener.revealItemInDir(path);
    expect(revealItemInDirMock).toHaveBeenCalledWith(path);
  });

  it("revealItemInDir 在非 Tauri 环境抛错（UI 提示具体路径）", async () => {
    isTauriMock.mockReturnValue(false);
    await expect(systemOpener.revealItemInDir("C:\\tmp\\report.json")).rejects.toThrow(
      /opener unavailable/,
    );
    expect(revealItemInDirMock).not.toHaveBeenCalled();
  });
});
