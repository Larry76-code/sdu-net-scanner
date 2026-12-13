import {
  CLOCK_ABNORMAL,
  CLOCK_FIXED,
  DNS_UNAVAILABLE,
  DNS_UNAVAILABLE_DETAIL,
  FIX_GUIDE_ONLY,
  FIX_MANUAL_STEPS,
  FIX_RESTORED,
  FIX_SKIPPED,
  PROXY_UNREACHABLE,
  PROXY_UNREACHABLE_DETAIL,
  clockAbnormalDetail,
  fixIncomplete,
  formatSkew,
} from "../copy";
import type { FixApplyResult, FixApplyStatus, FixDetectItem, FixKey } from "../ipc";
import type { PendingFix } from "../state";
import {
  actions,
  actionButton,
  badge,
  createCard,
  el,
  muted,
  pageHeading,
  selectField,
  textField,
} from "../views/dom";

/** 修复页属性（§3.6 / §2A.2 / §2A.3）。 */
export interface FixStepProps {
  /** fix_detect 检测结果；null 表示检测中或检测失败。 */
  readonly fixes: readonly FixDetectItem[] | null;
  readonly busy: boolean;
  /** 待用户确认的修复动作（执行前确认，BR-20）。 */
  readonly pending: PendingFix | null;
  readonly results: Readonly<Partial<Record<FixKey, FixApplyResult>>>;
  readonly guides: Readonly<Partial<Record<FixKey, boolean>>>;
  readonly onRequest: (key: FixKey, optionId: string, label: string, value?: string) => void;
  readonly onConfirm: () => void;
  readonly onCancelPending: () => void;
  readonly onSkip: (key: FixKey) => void;
  readonly onGuide: (key: FixKey) => void;
  readonly onRetryDetect: () => void;
  readonly onBack: () => void;
  readonly onFinish: () => void;
  readonly onOpenSettings: () => void;
}

/** 单项异常文案。 */
interface FixIssueCopy {
  readonly title: string;
  readonly detail: string;
}

/** 修复项中文标题（卡片标题）。 */
const FIX_TITLES: Readonly<Record<FixKey, string>> = {
  clock: "系统时钟",
  proxy: "代理服务器",
  dns: "DNS 配置",
};

/** 修复结果徽标色调。 */
function resultTone(status: FixApplyStatus): "ok" | "warn" | "bad" | "info" {
  switch (status) {
    case "fixed":
    case "changed":
    case "disabled":
      return "ok";
    case "failed":
    case "denied":
      return "bad";
    case "skipped":
      return "info";
    default:
      return "info";
  }
}

/** 修复结果中文标签。 */
function resultLabel(status: FixApplyStatus): string {
  switch (status) {
    case "fixed":
      return "已修复";
    case "changed":
      return "已修改";
    case "disabled":
      return "已禁用";
    case "failed":
      return "修复失败";
    case "denied":
      return "授权被拒";
    case "skipped":
      return "已跳过";
    default:
      return status;
  }
}

/** 修复结果文案（§6：修复成功/失败文案逐字；失败/被拒附手动步骤）。 */
export function fixResultText(result: FixApplyResult): string {
  let text: string;
  switch (result.result) {
    case "fixed":
      text =
        result.key === "clock"
          ? CLOCK_FIXED
          : result.detail.length > 0
            ? "修复已完成：" + result.detail + "。"
            : "修复已完成。";
      break;
    case "changed":
      text = result.detail.length > 0 ? "配置已修改：" + result.detail + "。" : "配置已修改完成。";
      break;
    case "disabled":
      text = result.detail.length > 0 ? "已禁用：" + result.detail + "。" : "已禁用代理。";
      break;
    case "failed":
      text = fixIncomplete(result.detail.length > 0 ? result.detail : "执行失败", result.key);
      break;
    case "denied":
      text = fixIncomplete("已取消授权，未做任何更改", result.key);
      break;
    case "skipped":
      text = FIX_SKIPPED;
      break;
    default:
      text = FIX_SKIPPED;
  }
  return result.restored ? text + " " + FIX_RESTORED : text;
}

/** 检测值摘要（学生可读）。 */
function detectedSummary(item: FixDetectItem): string {
  switch (item.key) {
    case "clock":
      return "与服务器时间偏差：" + formatSkew(item.detected.skew_sec ?? 0);
    case "proxy": {
      const enabled = item.detected.enabled === true;
      const reachable = item.detected.reachable === true;
      if (!enabled) {
        return "未启用系统代理。";
      }
      return "已启用代理，代理" + (reachable ? "可达。" : "不可达。");
    }
    case "dns": {
      const servers = item.detected.servers ?? [];
      const ok = item.detected.ok === true;
      return (
        "系统 DNS：" +
        (servers.length > 0 ? servers.join("、") : "—") +
        "；" +
        (ok ? "可用。" : "全部不可用。")
      );
    }
    default:
      return "";
  }
}

/** 异常说明文案（§6 逐字）。 */
function issueCopy(item: FixDetectItem): FixIssueCopy | null {
  if (!item.abnormal) {
    return null;
  }
  switch (item.key) {
    case "clock":
      return { title: CLOCK_ABNORMAL, detail: clockAbnormalDetail(item.detected.skew_sec ?? 0) };
    case "proxy":
      return { title: PROXY_UNREACHABLE, detail: PROXY_UNREACHABLE_DETAIL };
    case "dns":
      return { title: DNS_UNAVAILABLE, detail: DNS_UNAVAILABLE_DETAIL };
    default:
      return null;
  }
}

/** 选项动作名（稳定、可测试）。 */
function optionAction(key: FixKey, optionId: string): string {
  return "fix-" + key + "-" + optionId;
}

/** 渲染单个修复选项。 */
function renderOption(
  item: FixDetectItem,
  option: { id: string; label: string; requires_value?: string; values?: readonly string[] },
  props: FixStepProps,
): HTMLElement {
  if (option.id === "guide") {
    return el("div", { className: "fix-option" }, [
      actionButton("去设置中修改", "fix-guide-" + item.key, () => props.onGuide(item.key), {
        variant: "secondary",
      }),
    ]);
  }
  if (option.values !== undefined && option.values.length > 0) {
    const select = selectField(
      "fix-" + item.key + "-" + option.id,
      option.values.map((value) => ({ value, label: value })),
      option.values[0] ?? "",
    );
    return el("div", { className: "fix-option" }, [
      el("span", { className: "fix-option-label", text: option.label }),
      select,
      actionButton(
        "选择此方式",
        optionAction(item.key, option.id),
        () => {
          props.onRequest(item.key, option.id, option.label, select.value);
        },
        { variant: "secondary", disabled: props.busy },
      ),
    ]);
  }
  if (option.requires_value !== undefined) {
    const input = textField(
      "fix-" + item.key + "-" + option.id,
      "",
      option.requires_value,
      props.busy,
    );
    return el("div", { className: "fix-option" }, [
      el("span", { className: "fix-option-label", text: option.label }),
      input,
      actionButton(
        "选择此方式",
        optionAction(item.key, option.id),
        () => {
          props.onRequest(item.key, option.id, option.label, input.value.trim());
        },
        { variant: "secondary", disabled: props.busy },
      ),
    ]);
  }
  return el("div", { className: "fix-option" }, [
    el("span", { className: "fix-option-label", text: option.label }),
    actionButton(
      "选择此方式",
      optionAction(item.key, option.id),
      () => props.onRequest(item.key, option.id, option.label),
      { variant: "secondary", disabled: props.busy },
    ),
  ]);
}

/** 渲染单个修复卡片。 */
function renderFixCard(item: FixDetectItem, props: FixStepProps): HTMLElement {
  const card = createCard(FIX_TITLES[item.key], muted("检测结果：" + detectedSummary(item)));
  card.dataset["partition"] = "fix-" + item.key;

  const issue = issueCopy(item);
  if (issue !== null) {
    card.append(
      el("p", { className: "fix-issue" }, [
        badge(issue.title, "bad"),
        el("span", { className: "fix-issue-detail", text: issue.detail }),
      ]),
    );
  } else {
    card.append(badge("检测正常，无需修复", "ok"));
  }

  const result = props.results[item.key];
  if (result !== undefined) {
    card.append(
      el("div", { className: "fix-result", dataset: { result: result.result } }, [
        el("p", { className: "fix-result-line" }, [
          badge(resultLabel(result.result), resultTone(result.result)),
          el("span", { className: "fix-result-text", text: fixResultText(result) }),
        ]),
      ]),
    );
  }

  if (issue !== null) {
    if (item.options.length === 0) {
      card.append(muted("该平台暂不支持自动修复选项，请手动处理。"));
    } else {
      const optionList = el("div", { className: "fix-options" });
      for (const option of item.options) {
        optionList.append(renderOption(item, option, props));
      }
      card.append(optionList);
    }
    if (item.needs_privilege) {
      card.append(muted("该项修复需要管理员授权（会弹出 UAC 确认）；取消授权不会修改任何配置。"));
    } else {
      card.append(muted(FIX_GUIDE_ONLY));
    }
    if (props.guides[item.key] === true) {
      card.append(
        el("p", { className: "fix-guide", dataset: { guide: item.key } }, [
          "请手动修改：" + (FIX_MANUAL_STEPS[item.key] ?? "在系统设置中修改") + "。",
        ]),
      );
    }
    card.append(
      actions(
        actionButton("跳过此项", "fix-skip-" + item.key, () => props.onSkip(item.key), {
          variant: "text",
          disabled: props.busy,
        }),
      ),
    );
  }
  return card;
}

/** 执行前确认框（BR-20：修复逐项确认）。 */
function renderConfirmCard(pending: PendingFix, props: FixStepProps): HTMLElement {
  const valueText =
    pending.value !== undefined && pending.value.length > 0 ? "（" + pending.value + "）" : "";
  const card = createCard(
    "确认执行修复",
    el("p", {
      className: "fix-confirm-text",
      text:
        "即将对「" +
        FIX_TITLES[pending.key] +
        "」执行「" +
        pending.label +
        "」" +
        valueText +
        "。执行前会验证可达性，失败或取消授权会自动回滚原配置。",
    }),
    actions(
      actionButton("确认执行", "confirm-fix", props.onConfirm, {
        variant: "primary",
        disabled: props.busy,
      }),
      actionButton("取消", "cancel-fix", props.onCancelPending, { variant: "text" }),
    ),
  );
  card.dataset["partition"] = "fix-confirm";
  return card;
}

/** 渲染「快速修复」页（时钟/代理/DNS 三卡片 + 检测/确认/结果）。 */
export function renderFixStep(props: FixStepProps): HTMLElement {
  const screen = el("div", { className: "screen fix-screen" }, [
    pageHeading("快速修复", "逐项检测时钟 / 代理 / DNS；每项修复需确认，失败自动回滚。"),
  ]);

  if (props.fixes === null) {
    const card = createCard(
      "正在检测",
      muted(props.busy ? "正在检测系统时钟、代理与 DNS 配置…" : "修复项检测未完成；请重试。"),
      actions(
        actionButton("重新检测", "retry-fix-detect", props.onRetryDetect, {
          variant: "primary",
          disabled: props.busy,
        }),
        actionButton("返回结果", "back-result", props.onBack, { variant: "text" }),
      ),
    );
    screen.append(card);
    return screen;
  }

  const abnormalCount = props.fixes.filter((item) => item.abnormal).length;
  screen.append(
    createCard(
      abnormalCount > 0
        ? "发现 " + String(abnormalCount) + " 项可修复问题"
        : "未发现需要修复的问题",
      muted(
        abnormalCount > 0
          ? "建议优先处理异常项；不确定的项可以跳过，不会影响报告上传。"
          : "时钟/代理/DNS 检测均正常；可直接继续上报。",
      ),
    ),
  );

  for (const item of props.fixes) {
    screen.append(renderFixCard(item, props));
  }

  if (props.pending !== null) {
    screen.append(renderConfirmCard(props.pending, props));
  }

  screen.append(
    createCard(
      "完成修复",
      muted("修复动作会写入报告；可随时返回结果页或直接继续上报。"),
      actions(
        actionButton("完成并去上报", "finish-fix", props.onFinish, {
          variant: "primary",
          disabled: props.busy,
        }),
        actionButton("返回结果", "back-result", props.onBack, { variant: "secondary" }),
        actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
      ),
    ),
  );
  return screen;
}
