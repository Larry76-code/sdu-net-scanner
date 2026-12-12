import {
  RETURN_TO_TICKET,
  STANDALONE_UPLOAD_HINT,
  TICKET_CLOSED,
  TOKEN_EXPIRED,
  WEB_FALLBACK_GUIDE,
  formatBytes,
  standaloneExport,
  uploadFailed,
  uploadSuccess,
  verdictLabel,
} from "../copy";
import type { CurrentConfig, ExportResult, UploadFailure, UploadResult } from "../ipc";
import { actions, actionButton, createCard, el, field, muted, pageHeading } from "../views/dom";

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
      return uploadFailed(failure.saved_path);
  }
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
  card.append(
    muted(RETURN_TO_TICKET),
    actions(
      actionButton("返回结果", "back-result", props.onBack, { variant: "primary" }),
      actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
    ),
  );
  return card;
}

/** 渲染上传失败（兜底）卡片。 */
function renderFailureCard(failure: UploadFailure, props: UploadStepProps): HTMLElement {
  const card = createCard(
    "上传失败（已保存报告）",
    el("p", {
      className: "result-line",
      text: failureCopy(failure),
    }),
  );
  if (failure.saved_path.length > 0) {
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
