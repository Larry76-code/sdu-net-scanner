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
}

const STAGE_ORDER: readonly CollectStage[] = ["precheck", "adapters", "system", "done"];

/** 渲染「采集进度」页（订阅 collect_progress 事件驱动）。 */
export function renderCollectStep(props: CollectStepProps): HTMLElement {
  const { progress } = props;
  const pct = progress?.pct ?? 0;
  const stage = progress?.stage ?? "precheck";
  const message = stageMessage(stage, progress?.message);
  const currentIndex = STAGE_ORDER.indexOf(stage);

  const stageList = el("ol", { className: "stage-list" });
  STAGE_ORDER.forEach((item, index) => {
    let state = "pending";
    if (index < currentIndex) {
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
      el("li", { className: `stage-item stage-${state}`, dataset: { stage: item } }, [
        marker,
        label,
      ]),
    );
  });

  const progressCard = createCard(
    "采集进度",
    progressBar(pct),
    el("p", { className: "progress-text" }, [
      el("strong", { text: `${stageLabel(stage)} · ${Math.round(pct)}%` }),
      el("span", { className: "muted-inline", text: `  ${message}` }),
    ]),
    stageList,
  );

  const cancelCard = createCard(
    "取消采集",
    muted("采集预计不超过 90 秒；取消功能将在 M2 提供。"),
    actions(
      actionButton("取消采集（M2 提供）", "cancel-collect", undefined, {
        variant: "text",
        disabled: true,
        title: "取消功能将在 M2 提供",
      }),
    ),
  );

  return el("div", { className: "screen" }, [
    pageHeading("信息采集", "正在预检并采集最小信息，请稍候。"),
    progressCard,
    cancelCard,
  ]);
}
