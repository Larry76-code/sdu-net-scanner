import {
  RETURN_TO_TICKET,
  STANDALONE_UPLOAD_HINT,
  TICKET_CLOSED,
  TICKET_LINK_HINT,
  TOKEN_EXPIRED,
  UPLOAD_FAILED_NO_PATH,
  WEB_FALLBACK_GUIDE,
  formatBytes,
  standaloneExport,
  uploadFailed,
  uploadSuccess,
  verdictLabel,
} from "../copy";
import type { CurrentConfig, ExportResult, UploadFailure, UploadResult } from "../ipc";
import {
  actions,
  actionButton,
  createCard,
  el,
  field,
  fieldNode,
  muted,
  pageHeading,
} from "../views/dom";

/** 上传/导出结果页属性。 */
export interface UploadStepProps {
  readonly config: CurrentConfig | null;
  readonly upload: UploadResult | null;
  readonly exported: ExportResult | null;
  readonly busy: boolean;
  readonly onRetry: () => void;
  readonly onExport: () => void;
  readonly onBack: () => void;
  readonly onOpenSettings: () => void;
}

/** 上传失败主文案：B11（令牌过期）/B12（工单已结束）优先，其余走 BR-12 兜底文案。 */
function failureCopy(failure: UploadFailure): string {
  switch (failure.error.code) {
    case "upload_token_expired":
      return TOKEN_EXPIRED;
    case "upload_ticket_closed":
      return TICKET_CLOSED;
    default:
      return failure.saved_path.length > 0
        ? uploadFailed(failure.saved_path)
        : UPLOAD_FAILED_NO_PATH;
  }
}

/**
 * 复制工单链接到剪贴板（不依赖 opener/浏览器打开能力）。
 * 无剪贴板权限时提示用户手动选中输入框文本复制。
 */
async function copyTicketUrl(text: string, button: HTMLButtonElement): Promise<void> {
  try {
    const clipboard = globalThis.navigator?.clipboard;
    if (clipboard === undefined || typeof clipboard.writeText !== "function") {
      throw new Error("clipboard unavailable");
    }
    await clipboard.writeText(text);
    button.textContent = "已复制";
  } catch {
    button.textContent = "请手动选中复制";
  }
}

/** 有 ticket_url 时展示只读链接输入框 + 复制按钮（内容可选中/复制）。 */
function renderTicketLink(ticketUrl: string): HTMLElement {
  const linkInput = el("input", {
    className: "input ticket-link-input",
    attrs: { type: "text", readonly: "", "aria-label": "工单链接" },
  });
  linkInput.value = ticketUrl;
  const copyButton = actionButton("复制链接", "copy-ticket-url", undefined, { variant: "text" });
  copyButton.addEventListener("click", () => {
    void copyTicketUrl(ticketUrl, copyButton);
  });
  return el("div", { className: "ticket-link", dataset: { ticketUrl } }, [
    fieldNode("返回工单", el("span", { className: "ticket-link-row" }, [linkInput, copyButton])),
    muted(TICKET_LINK_HINT),
  ]);
}

/** 渲染上传成功卡片。 */
function renderSuccessCard(
  upload: Extract<UploadResult, { ok: true }>,
  props: UploadStepProps,
): HTMLElement {
  const hash =
    upload.report_hash.length > 12 ? `${upload.report_hash.slice(0, 12)}…` : upload.report_hash;
  const card = createCard(
    "上传成功",
    el("p", { className: "result-line", text: uploadSuccess(upload.code, upload.ticket_no) }),
    field("报告短码", upload.code),
    field("工单号", upload.ticket_no),
    field("结论级别", verdictLabel(upload.verdict_level)),
    field("问题数量", upload.issue_count),
    field("报告大小", formatBytes(upload.report_bytes)),
    field("报告指纹", hash),
  );
  if (upload.summary.length > 0) {
    card.append(el("p", { className: "summary-text", text: upload.summary }));
  }
  const ticketUrl = upload.ticket_url?.trim() ?? "";
  card.append(
    ticketUrl.length > 0 ? renderTicketLink(ticketUrl) : muted(RETURN_TO_TICKET),
    actions(
      actionButton("返回结果", "back-result", props.onBack, { variant: "primary" }),
      actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
    ),
  );
  return card;
}

/** 渲染上传失败（兜底）卡片。 */
function renderFailureCard(failure: UploadFailure, props: UploadStepProps): HTMLElement {
  const hasSavedPath = failure.saved_path.length > 0;
  const card = createCard(
    hasSavedPath ? "上传失败（已保存报告）" : "上传失败",
    el("p", {
      className: "result-line",
      text: failureCopy(failure),
    }),
  );
  if (hasSavedPath) {
    card.append(field("已保存路径", failure.saved_path));
  }
  card.append(
    muted(WEB_FALLBACK_GUIDE),
    actions(
      actionButton("重试上传", "retry-report", props.onRetry, {
        variant: "primary",
        disabled: props.busy,
      }),
      actionButton("导出 JSON", "export-report", props.onExport, { variant: "secondary" }),
      actionButton("返回结果", "back-result", props.onBack, { variant: "text" }),
    ),
  );
  return card;
}

/** 渲染独立模式导出卡片。 */
function renderStandaloneCard(exported: ExportResult, props: UploadStepProps): HTMLElement {
  return createCard(
    "独立模式：手动上传",
    el("p", { className: "result-line", text: standaloneExport(exported.path) }),
    field("导出路径", exported.path),
    field("报告大小", formatBytes(exported.bytes)),
    muted(WEB_FALLBACK_GUIDE),
    actions(
      actionButton("返回结果", "back-result", props.onBack, { variant: "primary" }),
      actionButton("重新导出", "export-report", props.onExport, {
        variant: "secondary",
        disabled: props.busy,
      }),
      actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
    ),
  );
}

/** 渲染「上传结果」页：成功 / 失败兜底 / 独立模式导出三种形态。 */
export function renderUploadStep(props: UploadStepProps): HTMLElement {
  const screen = el("div", { className: "screen" }, [
    pageHeading("上传结果", "报告上传到工单后，值班员即可在工单详情中查看。"),
  ]);

  if (props.busy) {
    screen.append(
      createCard(
        "处理中",
        muted(props.config === null ? "正在导出报告，请稍候…" : "正在组装报告并上传，请稍候…"),
      ),
    );
    return screen;
  }

  if (props.config === null) {
    if (props.exported !== null) {
      screen.append(renderStandaloneCard(props.exported, props));
    } else {
      screen.append(
        createCard(
          "独立模式：需要导出报告",
          muted(STANDALONE_UPLOAD_HINT),
          actions(
            actionButton("导出 JSON", "export-report", props.onExport, {
              variant: "primary",
            }),
            actionButton("返回结果", "back-result", props.onBack, { variant: "text" }),
          ),
        ),
      );
    }
    return screen;
  }

  if (props.upload !== null) {
    screen.append(
      props.upload.ok
        ? renderSuccessCard(props.upload, props)
        : renderFailureCard(props.upload, props),
    );
    return screen;
  }

  screen.append(
    createCard(
      "上传未完成",
      muted("请重试上传，或先导出报告后登录网页手动上传。"),
      actions(
        actionButton("重试上传", "retry-report", props.onRetry, { variant: "primary" }),
        actionButton("导出 JSON", "export-report", props.onExport, { variant: "secondary" }),
        actionButton("返回结果", "back-result", props.onBack, { variant: "text" }),
      ),
    ),
  );
  return screen;
}
