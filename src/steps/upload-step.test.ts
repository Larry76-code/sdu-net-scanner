import { afterEach, describe, expect, it, vi } from "vitest";
import {
  RETURN_TO_TICKET,
  REVEAL_FOLDER_LABEL,
  TICKET_LINK_HINT,
  TICKET_OPEN_BLOCKED,
  UPLOAD_FAILED_NO_PATH,
  revealFailed,
} from "../copy";
import type { CurrentConfig, ExportResult, UploadFailure, UploadSuccess } from "../ipc";
import { renderUploadStep } from "./upload-step";
import type { UploadStepProps } from "./upload-step";

const CONFIG: CurrentConfig = {
  ticket_no: "ZX-20260308-0001",
  campus_code: "ZX",
  campus_name: "中心校区",
  server_host: "net-tool.test.invalid",
  expires_at: "2026-12-20T00:00:00Z",
  kid: "test-2026-12",
  mode: "configured",
};

const SUCCESS: UploadSuccess = {
  ok: true,
  code: "DIAG-ABC123",
  ticket_no: CONFIG.ticket_no,
  verdict_level: "warn",
  summary: "已连上校园网但无法访问外网",
  issue_count: 4,
  report_bytes: 12345,
  report_hash: "0123456789abcdef0123456789abcdef",
  ticket_url: "/tickets/123",
};

const FAILURE: UploadFailure = {
  ok: false,
  saved_path: "",
  error: { code: "upload_failed", message: "missing code" },
};

function render(overrides: Partial<UploadStepProps> = {}): HTMLElement {
  const element = renderUploadStep({
    config: CONFIG,
    upload: null,
    exported: null,
    busy: false,
    onRetry: vi.fn(),
    onExport: vi.fn(),
    onBack: vi.fn(),
    onOpenSettings: vi.fn(),
    onCopyText: vi.fn(async () => true),
    onOpenTicket: vi.fn(),
    onRevealPath: vi.fn(async () => true),
    ...overrides,
  });
  document.body.append(element);
  return element;
}

afterEach(() => {
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

describe("上传结果页：ticket_url（T19-FE 修复 8）", () => {
  it("成功且带 ticket_url → 展示只读工单链接 + 复制按钮", () => {
    const root = render({ upload: SUCCESS });
    const link = root.querySelector<HTMLInputElement>('[aria-label="工单链接"]');
    expect(link).not.toBeNull();
    expect(link?.value).toBe("/tickets/123");
    expect(link?.readOnly).toBe(true);
    expect(root.querySelector('[data-action="copy-ticket-url"]')).not.toBeNull();
    expect(root.textContent).toContain(TICKET_LINK_HINT);
    // 有链接时不再显示旧的纯文案指引
    expect(root.textContent).not.toContain(RETURN_TO_TICKET);
  });

  it("成功但无 ticket_url → 保持现有「返回工单」文案，不渲染链接", () => {
    const withoutUrl: UploadSuccess = { ...SUCCESS, ticket_url: undefined };
    const root = render({ upload: withoutUrl });
    expect(root.querySelector('[aria-label="工单链接"]')).toBeNull();
    expect(root.textContent).toContain(RETURN_TO_TICKET);
  });

  it("复制按钮经剪贴板端口写入并回显「已复制」", async () => {
    const onCopyText = vi.fn(async () => true);
    const root = render({ upload: SUCCESS, onCopyText });

    const button = root.querySelector<HTMLButtonElement>('[data-action="copy-ticket-url"]');
    button?.click();

    await vi.waitFor(() => {
      expect(onCopyText).toHaveBeenCalledWith("/tickets/123");
    });
    expect(button?.textContent).toBe("已复制");
  });

  it("剪贴板不可用时提示手动选中复制（不抛异常）", async () => {
    const onCopyText = vi.fn(async () => false);
    const root = render({ upload: SUCCESS, onCopyText });
    const button = root.querySelector<HTMLButtonElement>('[data-action="copy-ticket-url"]');
    button?.click();
    await vi.waitFor(() => {
      expect(button?.textContent).toBe("请手动选中复制");
    });
  });

  it("T19：有 ticket_url 时展示「打开工单」按钮，点击交给 opener", () => {
    const onOpenTicket = vi.fn();
    const root = render({ upload: SUCCESS, onOpenTicket });
    const button = root.querySelector<HTMLButtonElement>('[data-action="open-ticket-url"]');
    expect(button).not.toBeNull();
    expect(button?.textContent).toBe("打开工单");
    button?.click();
    expect(onOpenTicket).toHaveBeenCalledWith("/tickets/123");
    // 相对路径由页面解析为 https 绝对地址（配置 server_host 为白名单域）
    expect(root.textContent).toContain(TICKET_LINK_HINT);
  });

  it("T19：无 ticket_url 时不展示打开/复制按钮", () => {
    const withoutUrl: UploadSuccess = { ...SUCCESS, ticket_url: undefined };
    const root = render({ upload: withoutUrl });
    expect(root.querySelector('[data-action="open-ticket-url"]')).toBeNull();
    expect(root.querySelector('[data-action="copy-ticket-url"]')).toBeNull();
  });

  it("T19：ticket_url 非 https/非白名单域 → 不展示打开按钮并提示复制", () => {
    const insecure: UploadSuccess = { ...SUCCESS, ticket_url: "http://evil.example.com/tickets/1" };
    const root = render({ upload: insecure });
    expect(root.querySelector('[data-action="open-ticket-url"]')).toBeNull();
    expect(root.querySelector('[data-action="copy-ticket-url"]')).not.toBeNull();
    expect(root.textContent).toContain(TICKET_OPEN_BLOCKED);
  });
});

const STANDALONE_EXPORT: ExportResult = {
  path: "C:\\Users\\student\\AppData\\Local\\sdu-net-scanner\\report-standalone.json",
  bytes: 2048,
};

describe("上传结果页：独立模式「打开结果所在文件夹」（功能请求 4）", () => {
  it("导出成功后展示按钮，点击调用 onRevealPath(导出路径)", async () => {
    const onRevealPath = vi.fn(async () => true);
    const root = render({ config: null, exported: STANDALONE_EXPORT, onRevealPath });

    const button = root.querySelector<HTMLButtonElement>('[data-action="reveal-result"]');
    expect(button).not.toBeNull();
    expect(button?.textContent).toBe(REVEAL_FOLDER_LABEL);
    expect(button?.disabled).toBe(false);

    button?.click();

    await vi.waitFor(() => {
      expect(onRevealPath).toHaveBeenCalledWith(STANDALONE_EXPORT.path);
    });
    expect(root.querySelector('[data-role="reveal-error"]')?.hasAttribute("hidden")).toBe(true);
  });

  it("打开失败 → 提示「无法打开文件夹，路径：<path>」", async () => {
    const onRevealPath = vi.fn(async () => false);
    const root = render({ config: null, exported: STANDALONE_EXPORT, onRevealPath });

    root.querySelector<HTMLButtonElement>('[data-action="reveal-result"]')?.click();

    await vi.waitFor(() => {
      const hint = root.querySelector('[data-role="reveal-error"]');
      expect(hint?.hasAttribute("hidden")).toBe(false);
      expect(hint?.textContent).toBe(revealFailed(STANDALONE_EXPORT.path));
    });
  });

  it("无 saved_path → 按钮仍展示但禁用，不调用 onRevealPath", () => {
    const onRevealPath = vi.fn(async () => true);
    const root = render({
      config: null,
      exported: { path: "   ", bytes: 0 },
      onRevealPath,
    });
    const button = root.querySelector<HTMLButtonElement>('[data-action="reveal-result"]');
    expect(button?.textContent).toBe(REVEAL_FOLDER_LABEL);
    expect(button?.disabled).toBe(true);
    button?.click();
    expect(onRevealPath).not.toHaveBeenCalled();
  });

  it("配置模式下不出现「打开结果所在文件夹」按钮（仅独立模式）", () => {
    const root = render({ upload: SUCCESS });
    expect(root.querySelector('[data-action="reveal-result"]')).toBeNull();
  });
});

describe("上传结果页：失败兜底文案（T19-FE 修复 1）", () => {
  it("无 saved_path 时使用兜底说明，不出现 undefined/「已保存路径」", () => {
    const root = render({ upload: FAILURE });
    expect(root.textContent).toContain(UPLOAD_FAILED_NO_PATH);
    expect(root.textContent).not.toContain("undefined");
    expect(root.textContent).not.toContain("已保存路径");
    expect(root.textContent).toContain("重试上传");
    expect(root.textContent).toContain("上传离线报告");
  });

  it("有 saved_path 时仍展示「已保存报告」与路径", () => {
    const withPath: UploadFailure = {
      ...FAILURE,
      saved_path: "C:\\Users\\student\\report.json",
    };
    const root = render({ upload: withPath });
    expect(root.textContent).toContain("上传失败（已保存报告）");
    expect(root.textContent).toContain("已保存路径");
    expect(root.textContent).toContain(withPath.saved_path);
  });
});
