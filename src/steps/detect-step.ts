import {
  AP_OFFLINE,
  CONNECT_GUIDE,
  NO_CONFIG_NOTICE,
  NO_WIFI_ADAPTER,
  NOT_CAMPUS,
  PERMISSION_DENIED,
  PRIVACY_NOTICE,
  formatDateTime,
} from "../copy";
import type { CurrentConfig } from "../ipc";
import { actions, actionButton, createCard, el, field, muted, pageHeading } from "../views/dom";

/** 连接检查页属性（首屏：当前配置 / 独立模式 / 导入入口 / 开始检测）。 */
export interface DetectStepProps {
  readonly config: CurrentConfig | null;
  /** 上一次渲染时用户已输入的配置文本（防止 busy 重渲染丢失）。 */
  readonly initialImportText: string;
  readonly busy: boolean;
  readonly onImportText: (text: string) => void;
  readonly onImportClipboard: () => void;
  readonly onStart: () => void;
  readonly onOpenSettings: () => void;
}

/** 渲染「连接检查」页（M1 首屏）。 */
export function renderDetectStep(props: DetectStepProps): HTMLElement {
  const configCard = createCard("当前配置");
  if (props.config === null) {
    configCard.append(muted(NO_CONFIG_NOTICE));
  } else {
    const config = props.config;
    configCard.append(
      field("工单号", config.ticket_no),
      field("校区", `${config.campus_name}（${config.campus_code}）`),
      field("上报域名", config.server_host),
      field("有效期至", formatDateTime(config.expires_at)),
      field("配置模式", config.mode === "configured" ? "已导入工单配置" : "独立模式"),
    );
  }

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
  );

  const guideList = el("ul", { className: "copy-list" });
  for (const text of [AP_OFFLINE, NOT_CAMPUS, NO_WIFI_ADAPTER, PERMISSION_DENIED]) {
    guideList.append(el("li", { text }));
  }
  const guideCard = createCard(
    "接入提示与异常文案",
    el("p", { className: "guide-text", text: CONNECT_GUIDE }),
    guideList,
    muted("以上分支的自动判定将在 M2 接入；M1 先展示 service_logic §6 的完整文案。"),
  );

  const startCard = createCard(
    "开始检测",
    muted(
      "开始后依次执行预检（默认网关 → 校内 DNS → 校内站点 → 公网）与最小采集（网卡、系统信息），全程只读。",
    ),
    actions(
      actionButton(
        props.config === null ? "立即检测（不上报）" : "开始检测",
        "start-detect",
        props.onStart,
        { variant: "primary", disabled: props.busy },
      ),
      actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
    ),
  );

  return el("div", { className: "screen" }, [
    pageHeading("连接检查", "确认当前工单配置与网络接入方式，然后开始检测。"),
    muted(PRIVACY_NOTICE),
    configCard,
    importCard,
    guideCard,
    startCard,
  ]);
}
