import { describe, expect, it } from "vitest";
import {
  DEFAULT_ERROR_TEXT,
  FOOTER_PRIVACY,
  PRECHECK_COPY,
  PROTOCOL_NOT_REGISTERED,
  TICKET_CLOSED,
  UPLOAD_FAILED_NO_PATH,
  describeIpcError,
  precheckCopy,
} from "./copy";
import { IpcError } from "./ipc";

/**
 * T19-FE 文案修复批次：错误码映射、D44 预检第 4 态、B15 协议未注册文案。
 * 文案以 docs/service_logic.md §6 为准（关键文案逐字）。
 */
describe("copy：错误码 → §6 文案映射", () => {
  it("config_ticket_closed 映射为「该工单已结束」（§6 / B12）", () => {
    expect(TICKET_CLOSED).toBe("该工单已结束，无法签发配置/上传报告。");
    expect(describeIpcError(new IpcError("config_ticket_closed", "ticket closed"))).toBe(
      TICKET_CLOSED,
    );
    expect(describeIpcError({ code: "config_ticket_closed", message: "closed" })).toBe(
      TICKET_CLOSED,
    );
  });

  it("未登记的错误码回落到默认文案，不把 raw code 展示给用户", () => {
    expect(describeIpcError(new IpcError("unknown_code", "x"))).toBe(DEFAULT_ERROR_TEXT);
  });
});

describe("copy：预检 ok（D44 第 4 态）", () => {
  it("ok 使用正常文案，不再提示无法访问外网", () => {
    expect(PRECHECK_COPY.ok).toBe("网络连接正常：网关、校内 DNS、校内站点与公网均可达。");
    expect(precheckCopy("ok")).toBe(PRECHECK_COPY.ok);
    expect(precheckCopy("ok")).not.toContain("无法访问外网");
  });

  it("A/B/C 原有文案保持不变", () => {
    expect(precheckCopy("A")).toBe(PRECHECK_COPY.A);
    expect(precheckCopy("B")).toBe(PRECHECK_COPY.B);
    expect(precheckCopy("C")).toBe(PRECHECK_COPY.C);
    expect(precheckCopy(null)).toBe("");
  });
});

describe("copy：B15 协议未注册与上传兜底", () => {
  it("协议未注册文案逐字对齐 service_logic §6", () => {
    expect(PROTOCOL_NOT_REGISTERED).toBe(
      "无法直接打开工具，请复制配置后在工具内点『从剪贴板导入』。",
    );
  });

  it("无保存路径的上传失败文案明确说明且不含 undefined", () => {
    expect(UPLOAD_FAILED_NO_PATH).toContain("上传失败");
    expect(UPLOAD_FAILED_NO_PATH).toContain("上传离线报告");
    expect(UPLOAD_FAILED_NO_PATH).not.toContain("undefined");
  });

  it("页脚隐私文案与首屏「上传到你导入的工单」一致", () => {
    expect(FOOTER_PRIVACY).toContain("仅上传到你导入的工单");
    expect(FOOTER_PRIVACY).not.toContain("不上传隐私数据");
  });
});
