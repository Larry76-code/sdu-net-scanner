import { PROTOCOL_NOT_REGISTERED, formatDateTime, importConfirm } from "../copy";
import type { ImportKind, ImportPreview } from "../ipc";
import { actions, actionButton, createCard, el, field, muted, pageHeading } from "../views/dom";

/** 导入确认页属性（BR-21：必须先确认才保存）。 */
export interface ImportStepProps {
  readonly preview: ImportPreview;
  readonly busy: boolean;
  readonly onConfirm: () => void;
  readonly onCancel: () => void;
}

/** 导入来源中文说明。 */
function importKindLabel(kind: ImportKind): string {
  switch (kind) {
    case "import_code_link":
      return "配置链接（需联网兑换，一次性）";
    case "offline_envelope":
      return "离线签名配置（本机验签，无需联网）";
    case "raw_code":
      return "导入码（需联网兑换，一次性）";
  }
}

/** 渲染「导入确认」页。 */
export function renderImportStep(props: ImportStepProps): HTMLElement {
  const { preview } = props;

  const confirmLine = el("p", {
    className: "import-confirm-text",
    text: importConfirm(preview.ticket_no, preview.campus_name, preview.server_host),
  });

  const card = createCard(
    "导入配置确认",
    confirmLine,
    field("工单号", preview.ticket_no),
    field("校区", `${preview.campus_name}（${preview.campus_code}）`),
    field("上报域名", preview.server_host),
    field("有效期至", formatDateTime(preview.expires_at)),
    field("导入方式", importKindLabel(preview.kind)),
    field("网络需求", preview.requires_network ? "需要联网兑换导入码" : "无需联网（离线验签）"),
    field("签名密钥版本", preview.kid),
  );

  if (preview.warnings.length > 0) {
    const list = el("ul", { className: "copy-list" });
    for (const warning of preview.warnings) {
      list.append(el("li", { text: warning }));
    }
    card.append(muted("导入提示："), list);
  }

  card.append(
    actions(
      actionButton("导入", "confirm-import", props.onConfirm, {
        variant: "primary",
        disabled: props.busy,
      }),
      actionButton("取消", "cancel-import", props.onCancel, { variant: "text" }),
    ),
    muted("导入后将覆盖原有配置；点「取消」不会改变当前配置。"),
    // B15：若工单页的配置链接点击无反应（协议未注册/被拦截），改用剪贴板导入。
    muted(PROTOCOL_NOT_REGISTERED),
  );

  return el("div", { className: "screen" }, [
    pageHeading("导入配置", "确认工单号与上报域名无误后再导入。"),
    card,
  ]);
}
