import {
  NO_CONFIG_NOTICE,
  PLATFORM_UNSUPPORTED,
  PROTOCOL_NOT_REGISTERED,
  VERSION_PROMPT,
  formatDateTime,
} from "../copy";
import type { AppInfo, CurrentConfig, VersionCheck } from "../ipc";
import {
  actions,
  actionButton,
  banner,
  createCard,
  el,
  field,
  muted,
  pageHeading,
} from "../views/dom";

/** 设置/关于页属性。 */
export interface SettingsStepProps {
  readonly config: CurrentConfig | null;
  readonly appInfo: AppInfo | null;
  readonly version: VersionCheck | null;
  readonly versionOutdated: boolean;
  readonly logsEnabled: boolean;
  readonly busy: boolean;
  readonly unsupportedPlatform: boolean;
  readonly onClear: () => void;
  readonly onCheckVersion: () => void;
  readonly onToggleLogs: (enabled: boolean) => void;
  readonly onImport: () => void;
  readonly onClose: () => void;
}

/** 渲染「设置与关于」页。 */
export function renderSettingsStep(props: SettingsStepProps): HTMLElement {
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
      field("签名密钥版本", config.kid),
    );
  }
  configCard.append(
    actions(
      actionButton("导入配置", "import-config", props.onImport, {
        variant: "primary",
        disabled: props.busy,
      }),
      actionButton("清除配置", "clear-config", props.onClear, {
        variant: "danger",
        disabled: props.busy || props.config === null,
      }),
    ),
    muted("清除配置后进入独立模式：可继续诊断与导出，但无法自动上报。"),
    // B15：协议未注册时的静态提示（不检测注册状态，注册状态展示留待 T19 主 agent 决定）。
    muted(PROTOCOL_NOT_REGISTERED),
  );

  const checkbox = el("input", { className: "toggle", attrs: { type: "checkbox" } });
  checkbox.checked = props.logsEnabled;
  checkbox.disabled = props.busy;
  checkbox.addEventListener("change", () => props.onToggleLogs(checkbox.checked));
  const toggleRow = el("label", { className: "toggle-row" }, [
    checkbox,
    el("span", { text: "启用匿名日志上报（本地占位：仅保存开关，不含 PII）" }),
  ]);

  const reportsCard = createCard(
    "上报与日志",
    toggleRow,
    muted("日志开关为本地占位：T20 接入日志上报命令后生效；关闭不影响诊断与上报报告。"),
    actions(
      actionButton("检查新版本", "check-version", props.onCheckVersion, {
        variant: "secondary",
        disabled: props.busy,
      }),
    ),
  );
  if (props.version !== null) {
    reportsCard.append(
      field("最新版本", props.version.latest),
      field("最低支持版本", props.version.min_supported),
      field("下载页", props.version.download_page),
    );
    if (props.versionOutdated) {
      reportsCard.append(banner("warn", VERSION_PROMPT));
    } else {
      reportsCard.append(muted("当前已是最新版本。"));
    }
  }
  reportsCard.append(muted("版本检查只提示、不自动更新；有新版本时建议从下载页重新下载。"));

  const aboutCard = createCard("关于");
  if (props.appInfo === null) {
    aboutCard.append(muted("运行信息暂不可用。"));
  } else {
    aboutCard.append(
      field("应用名称", props.appInfo.name),
      field("版本", props.appInfo.version),
      field("平台", props.appInfo.platform),
    );
  }
  if (props.unsupportedPlatform) {
    aboutCard.append(banner("warn", PLATFORM_UNSUPPORTED));
  }
  aboutCard.append(muted("macOS 端推迟到 Step 2（D35）；Windows/Android 版本可正常使用。"));

  return el("div", { className: "screen" }, [
    pageHeading("设置与关于", "管理当前工单配置、版本检查与日志开关。"),
    configCard,
    reportsCard,
    aboutCard,
    actions(actionButton("返回", "close-settings", props.onClose, { variant: "primary" })),
  ]);
}
