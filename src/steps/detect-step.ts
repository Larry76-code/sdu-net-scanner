import {
  AP_OFFLINE,
  CONNECT_GUIDE,
  NO_CONFIG_NOTICE,
  NO_WIFI_ADAPTER,
  NOT_CAMPUS,
  PENDING_REPORT_NO_TICKET,
  PENDING_REPORT_PROMPT,
  PERMISSION_DENIED,
  PRIVACY_CONSENT_LABEL,
  PRIVACY_NOTICE,
  PROTOCOL_NOT_REGISTERED,
  formatBytes,
  formatDateTime,
} from "../copy";
import type { CurrentConfig, PendingReportInfo } from "../ipc";
import { actions, actionButton, createCard, el, field, muted, pageHeading } from "../views/dom";

/** 连接检查页属性（首屏：隐私同意 / 当前配置 / 导入入口 / 开始检测）。 */
export interface DetectStepProps {
  readonly config: CurrentConfig | null;
  /** 上一次渲染时用户已输入的配置文本（防止 busy 重渲染丢失）。 */
  readonly initialImportText: string;
  /** 是否已阅读隐私说明并同意开始检测（§6 / §11.4）。 */
  readonly privacyConsented: boolean;
  readonly busy: boolean;
  readonly onConsentChange: (consented: boolean) => void;
  readonly onImportText: (text: string) => void;
  readonly onImportClipboard: () => void;
  readonly onStart: () => void;
  readonly onOpenSettings: () => void;
  /** A18/B10：最近一次未上传报告（null 表示无，不展示续传提示）。 */
  readonly pendingReport: PendingReportInfo | null;
  /** A18：继续上传（复用同一报告）。 */
  readonly onPendingContinue: () => void;
  /** A18：重新采集（保留原报告文件，新报告生成后替换 pending）。 */
  readonly onPendingRestart: () => void;
  /** A18：丢弃未上传报告。 */
  readonly onPendingDiscard: () => void;
}

/** 渲染 A18 未上传报告提示卡片（首屏续传/重采/丢弃三动作）。 */
function renderPendingCard(props: DetectStepProps): HTMLElement {
  const pending = props.pendingReport;
  if (pending === null) {
    return el("div");
  }
  return createCard(
    "发现未上传报告",
    el("p", { className: "guide-text", text: PENDING_REPORT_PROMPT }),
    field("工单号", pending.ticket_no ?? PENDING_REPORT_NO_TICKET),
    field("生成时间", formatDateTime(pending.created_at)),
    field("报告大小", formatBytes(pending.bytes)),
    actions(
      actionButton("继续上传", "pending-continue", props.onPendingContinue, {
        variant: "primary",
        disabled: props.busy,
      }),
      actionButton("重新采集", "pending-restart", props.onPendingRestart, {
        variant: "secondary",
        disabled: props.busy,
      }),
      actionButton("丢弃", "pending-discard", props.onPendingDiscard, {
        variant: "danger",
        disabled: props.busy,
      }),
    ),
  );
}

/** 渲染「连接检查」页（M2 首屏：知情同意 + 开始检测）。 */
export function renderDetectStep(props: DetectStepProps): HTMLElement {
  const configCard = createCard("当前配置");
  if (props.config === null) {
    configCard.append(muted(NO_CONFIG_NOTICE));
  } else {
    const config = props.config;
    configCard.append(
      field("工单号", config.ticket_no),
      field("校区", config.campus_name + "（" + config.campus_code + "）"),
      field("上报域名", config.server_host),
      field("有效期至", formatDateTime(config.expires_at)),
      field("配置模式", config.mode === "configured" ? "已导入工单配置" : "独立模式"),
    );
  }

  const consentCheckbox = el("input", {
    className: "toggle",
    attrs: { type: "checkbox" },
    dataset: { field: "privacy-consent" },
  });
  consentCheckbox.checked = props.privacyConsented;
  consentCheckbox.disabled = props.busy;
  consentCheckbox.addEventListener("change", () => {
    props.onConsentChange(consentCheckbox.checked);
  });
  const consentRow = el("label", { className: "consent-row" }, [
    consentCheckbox,
    el("span", { text: PRIVACY_CONSENT_LABEL }),
  ]);

  const privacyCard = createCard(
    "隐私与采集范围",
    el("p", { className: "guide-text", text: PRIVACY_NOTICE }),
    consentRow,
    muted("位置/WiFi 扫描需系统授权；被拒绝时相关项降级跳过并标注，不影响其余采集。"),
  );

  const textarea = el("textarea", {
    className: "textarea",
    attrs: {
      rows: "3",
      placeholder: "粘贴工单页复制的配置链接 / 导入码 / 离线配置",
    },
    dataset: { field: "import-text" },
  });
  textarea.value = props.initialImportText;

  const importCard = createCard(
    "导入工单配置",
    muted("通过工单页的配置链接、导入码或离线配置文本导入；导入前会显示确认页，不会自动保存。"),
    textarea,
    actions(
      actionButton("解析配置", "import-text", () => props.onImportText(textarea.value), {
        variant: "primary",
        disabled: props.busy,
      }),
      actionButton("从剪贴板导入", "import-clipboard", props.onImportClipboard, {
        variant: "secondary",
        disabled: props.busy,
      }),
    ),
    // B15：协议未注册/被安全软件拦截时点击配置链接无反应，引导改用剪贴板导入。
    muted(PROTOCOL_NOT_REGISTERED),
  );

  const guideList = el("ul", { className: "copy-list" });
  for (const text of [AP_OFFLINE, NOT_CAMPUS, NO_WIFI_ADAPTER, PERMISSION_DENIED]) {
    guideList.append(el("li", { text }));
  }
  const guideCard = createCard(
    "接入提示与异常文案",
    el("p", { className: "guide-text", text: CONNECT_GUIDE }),
    guideList,
    muted("以上分支的自动判定随 M2 采集结果展示；此处展示 service_logic §6 的完整文案。"),
  );

  const startCard = createCard(
    "开始检测",
    muted(
      "开始后依次执行预检（默认网关 → 校内 DNS → 校内站点 → 公网）与全量采集（网卡、WiFi、定位、延迟、Tracert、测速），全程只读。",
    ),
    actions(
      actionButton(
        props.config === null ? "立即检测（不上报）" : "开始检测",
        "start-detect",
        props.onStart,
        { variant: "primary", disabled: props.busy || !props.privacyConsented },
      ),
      actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
    ),
    props.privacyConsented
      ? muted("已同意隐私说明；未导入配置时进入独立模式，只能导出报告。")
      : muted("请先勾选上方知情同意后再开始检测。"),
  );

  return el("div", { className: "screen" }, [
    pageHeading("连接检查", "确认当前工单配置与网络接入方式，然后开始检测。"),
    // A18/B10：启动发现未上传报告时，先给出继续上传/重新采集/丢弃三选一。
    renderPendingCard(props),
    privacyCard,
    configCard,
    importCard,
    guideCard,
    startCard,
  ]);
}
