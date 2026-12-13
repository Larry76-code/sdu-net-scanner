import { stageLabel, stageMessage } from "../copy";
import type { CollectProgress, CollectStage } from "../ipc";
import {
  actions,
  actionButton,
  createCard,
  el,
  muted,
  pageHeading,
  progressBar,
} from "../views/dom";

/** 采集进度页属性。 */
export interface CollectStepProps {
  readonly progress: CollectProgress | null;
  /** 是否正在执行取消采集请求（按钮置灰）。 */
  readonly cancelling: boolean;
  readonly onCancel: () => void;
}

/** 采集阶段顺序（与 ipc-contract §2A.1 的 9 个 stage 一致）。 */
export const COLLECT_STAGES: readonly CollectStage[] = [
  "precheck",
  "adapters",
  "system",
  "wifi",
  "location",
  "perf",
  "traceroute",
  "speed",
  "done",
];

/** 渲染「采集进度」页（订阅 collect_progress 事件驱动；可取消，B9）。 */
export function renderCollectStep(props: CollectStepProps): HTMLElement {
  const { progress } = props;
  const pct = progress?.pct ?? 0;
  const stage = progress?.stage ?? "precheck";
  const message = stageMessage(stage, progress?.message);
  const currentIndex = COLLECT_STAGES.indexOf(stage);

  const stageList = el("ol", { className: "stage-list" });
  COLLECT_STAGES.forEach((item, index) => {
    let state = "pending";
    if (index < currentIndex || stage === "done") {
      state = "done";
    } else if (index === currentIndex) {
      state = "active";
    }
    const marker = el("span", {
      className: "stage-marker",
      text: state === "done" ? "✓" : state === "active" ? "…" : "·",
    });
    const label = el("span", { className: "stage-label", text: stageLabel(item) });
    stageList.append(
      el("li", { className: "stage-item stage-" + state, dataset: { stage: item } }, [
        marker,
        label,
      ]),
    );
  });

  const progressCard = createCard(
    "采集进度",
    progressBar(pct),
    el("p", { className: "progress-text" }, [
      el("strong", { text: stageLabel(stage) + " · " + String(Math.round(pct)) + "%" }),
      el("span", { className: "muted-inline", text: "  " + message }),
    ]),
    stageList,
  );

  const cancelCard = createCard(
    "取消采集",
    muted("采集预计不超过 90 秒；取消后已完成的阶段会保留，可继续上传/导出（B9）。"),
    actions(
      actionButton(props.cancelling ? "正在取消…" : "取消采集", "cancel-collect", props.onCancel, {
        variant: "danger",
        disabled: props.cancelling,
        title: "取消采集（已完成的阶段保留）",
      }),
    ),
  );

  return el("div", { className: "screen" }, [
    pageHeading("信息采集", "正在预检并采集网络、WiFi、定位、链路与测速信息，请稍候。"),
    progressCard,
    cancelCard,
  ]);
}
