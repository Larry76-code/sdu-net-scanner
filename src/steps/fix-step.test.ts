import { afterEach, describe, expect, it, vi } from "vitest";
import { FIX_DETECT } from "../fixtures/m2";
import type { FixApplyResult, FixDetectItem } from "../ipc";
import { fixResultText, renderFixStep } from "./fix-step";
import type { FixStepProps } from "./fix-step";

function makeResult(overrides: Partial<FixApplyResult>): FixApplyResult {
  return {
    key: "clock",
    result: "fixed",
    detail: "",
    original: {},
    restored: false,
    ...overrides,
  };
}

function render(overrides: Partial<FixStepProps> = {}): HTMLElement {
  const element = renderFixStep({
    fixes: FIX_DETECT,
    busy: false,
    pending: null,
    results: {},
    guides: {},
    onRequest: vi.fn(),
    onConfirm: vi.fn(),
    onCancelPending: vi.fn(),
    onSkip: vi.fn(),
    onGuide: vi.fn(),
    onRetryDetect: vi.fn(),
    onBack: vi.fn(),
    onFinish: vi.fn(),
    onOpenSettings: vi.fn(),
    ...overrides,
  });
  document.body.append(element);
  return element;
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("修复结果文案（§6 / §2A.3）", () => {
  it("fixed（时钟）使用 §6 逐字文案", () => {
    expect(fixResultText(makeResult({ key: "clock", result: "fixed" }))).toBe("已同步系统时间。");
  });

  it("changed / disabled 使用配置已修改文案", () => {
    expect(
      fixResultText(makeResult({ key: "dns", result: "changed", detail: "DNS 已切换" })),
    ).toContain("配置已修改：DNS 已切换");
    expect(fixResultText(makeResult({ key: "proxy", result: "disabled", detail: "" }))).toBe(
      "已禁用代理。",
    );
  });

  it("failed 且 restored=true → 修复未完成 + 已回滚提示", () => {
    const text = fixResultText(
      makeResult({ key: "proxy", result: "failed", detail: "新代理不可达", restored: true }),
    );
    expect(text).toContain("修复未完成：新代理不可达");
    expect(text).toContain("可手动：");
    expect(text).toContain("已自动回滚为原配置。");
  });

  it("denied → 取消授权文案（B8）", () => {
    const text = fixResultText(makeResult({ key: "dns", result: "denied", restored: true }));
    expect(text).toContain("修复未完成：已取消授权");
    expect(text).toContain("已自动回滚为原配置。");
  });

  it("skipped → 已跳过该项修复。", () => {
    expect(fixResultText(makeResult({ key: "clock", result: "skipped" }))).toBe("已跳过该项修复。");
  });
});

describe("修复页渲染", () => {
  it("三张卡片展示【时钟不正确】/【代理不可达】/【DNS 不可用】", () => {
    const root = render();
    const text = root.textContent ?? "";
    expect(text).toContain("【时钟不正确】");
    expect(text).toContain("【代理不可达】");
    expect(text).toContain("【DNS 不可用】");
    expect(text).toContain("设备时间与服务器相差 300 秒");
  });

  it("执行前确认框展示选项与参数，并提示回滚", () => {
    const root = render({
      pending: { key: "proxy", optionId: "set", label: "设置新代理", value: "10.0.0.1:8080" },
    });
    const confirm = root.querySelector('[data-partition="fix-confirm"]');
    expect(confirm).not.toBeNull();
    const text = confirm?.textContent ?? "";
    expect(text).toContain("确认执行修复");
    expect(text).toContain("设置新代理");
    expect(text).toContain("10.0.0.1:8080");
    expect(text).toContain("自动回滚原配置");
  });

  it("Android guide-only：只提供引导按钮与手动步骤", () => {
    const guideItems: readonly FixDetectItem[] = [
      {
        key: "clock",
        abnormal: true,
        detected: { skew_sec: 200 },
        needs_privilege: false,
        options: [{ id: "guide", label: "去设置中修改" }],
      },
    ];
    const root = render({ fixes: guideItems, guides: { clock: true } });
    const text = root.textContent ?? "";
    expect(text).toContain("当前平台仅支持检测与引导");
    expect(text).toContain("去设置中修改");
    expect(text).toContain("请手动修改：");
  });

  it("检测中/检测失败时提供重新检测入口", () => {
    const root = render({ fixes: null, busy: false });
    expect(root.textContent).toContain("重新检测");
  });
});
