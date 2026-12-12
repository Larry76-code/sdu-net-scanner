import {
  CANCELLED_KEEP,
  NO_WIFI_ADAPTER,
  STANDALONE_UPLOAD_HINT,
  formatDateTime,
  precheckCopy,
} from "../copy";
import type { CollectAdapter, CollectSummary, CurrentConfig } from "../ipc";
import {
  actions,
  actionButton,
  badge,
  createCard,
  el,
  field,
  muted,
  pageHeading,
} from "../views/dom";

/** 结果摘要页属性。 */
export interface ResultStepProps {
  readonly collect: CollectSummary;
  readonly config: CurrentConfig | null;
  readonly busy: boolean;
  readonly onUpload: () => void;
  readonly onExport: () => void;
  readonly onRestart: () => void;
  readonly onOpenSettings: () => void;
}

const PRECHECK_LABELS: Readonly<Record<string, string>> = {
  gateway: "默认网关",
  campus_dns: "校内 DNS",
  campus_site: "校内站点",
  internet: "公网",
};

/** 预检分类对应的徽标色调。 */
function classificationTone(classification: string): "ok" | "warn" | "bad" {
  switch (classification) {
    case "A":
      return "warn";
    case "B":
      return "warn";
    default:
      return "bad";
  }
}

/** 渲染单张网卡摘要。 */
function adapterBlock(adapter: CollectAdapter): HTMLElement {
  const ipv4 = adapter.ipv4.length > 0 ? adapter.ipv4.join("、") : "—";
  const gateway = adapter.gateway ?? "—";
  const dns = adapter.dns.length > 0 ? adapter.dns.join("、") : "—";
  return el("div", { className: "adapter-block" }, [
    el("h3", { className: "adapter-title", text: `${adapter.name}（${adapter.type}）` }),
    field("IPv4", ipv4),
    field("默认网关", gateway),
    field("DNS", dns),
    field("MAC", adapter.mac ?? "—"),
  ]);
}

/** 渲染「结果摘要」页。 */
export function renderResultStep(props: ResultStepProps): HTMLElement {
  const { collect } = props;
  const classification = collect.precheck.classification;

  const summaryCard = createCard(
    "结论摘要",
    el("p", { className: "summary-line" }, [
      badge(`预检分类 ${classification}`, classificationTone(classification)),
      el("span", { className: "summary-text", text: precheckCopy(classification) }),
    ]),
  );
  if (collect.cancelled === true) {
    summaryCard.append(muted(CANCELLED_KEEP));
  }

  const precheckCard = createCard("预检结果");
  const steps = el("ul", { className: "precheck-list" });
  if (collect.precheck.steps.length === 0) {
    steps.append(el("li", { className: "muted", text: "未返回预检明细。" }));
  }
  for (const step of collect.precheck.steps) {
    const label = PRECHECK_LABELS[step.key] ?? step.key;
    const detail =
      step.ok === true
        ? typeof step.rtt_ms === "number"
          ? `${step.rtt_ms} ms`
          : "可达"
        : `不可达${step.error ? `（${step.error}）` : ""}`;
    steps.append(
      el("li", { className: `precheck-item ${step.ok ? "precheck-ok" : "precheck-fail"}` }, [
        el("span", { className: "precheck-marker", text: step.ok ? "✓" : "✗" }),
        el("span", { className: "precheck-label", text: label }),
        el("span", { className: "precheck-detail", text: detail }),
      ]),
    );
  }
  precheckCard.append(steps);

  const adapterCard = createCard("网卡与地址");
  const adapters = collect.adapters;
  const hasWifi = adapters.some((adapter) => adapter.type === "wifi");
  if (!hasWifi) {
    adapterCard.append(muted(NO_WIFI_ADAPTER));
  }
  if (adapters.length === 0) {
    adapterCard.append(muted("未采集到网卡信息。"));
  } else {
    for (const adapter of adapters) {
      adapterCard.append(adapterBlock(adapter));
    }
  }

  const system = collect.system;
  const systemCard = createCard(
    "系统信息",
    field("操作系统", system.os_name),
    field("系统版本", system.os_version),
    field("架构", system.arch),
    field("采集开始", formatDateTime(collect.started_at)),
    field("采集结束", formatDateTime(collect.finished_at)),
    field("采集编号", collect.run_id),
  );

  const cardActions = actions(
    props.config === null
      ? actionButton("导出 JSON", "export-report", props.onExport, {
          variant: "primary",
          disabled: props.busy,
        })
      : actionButton("上传报告", "upload-report", props.onUpload, {
          variant: "primary",
          disabled: props.busy,
        }),
    actionButton("重新检测", "start-detect", props.onRestart, { variant: "secondary" }),
    actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
  );

  const uploadCard = createCard(
    props.config === null ? "手动上报" : "上报诊断报告",
    muted(
      props.config === null
        ? STANDALONE_UPLOAD_HINT
        : "请先切换到手机流量或手机热点，再上传报告（报告只包含诊断数据，不含账号密码）。",
    ),
    cardActions,
  );

  return el("div", { className: "screen" }, [
    pageHeading("结果摘要", "以下为 M1 最小采集结果；完整诊断项将在 M2/M3 补充。"),
    summaryCard,
    precheckCard,
    adapterCard,
    systemCard,
    uploadCard,
  ]);
}
