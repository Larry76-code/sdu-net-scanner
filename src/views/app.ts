import type { AppInfo } from "../ipc";
import { WIZARD_STEPS } from "../steps";

/** 应用外壳视图（无 UI 框架，纯 DOM 构建）。 */
export interface AppView {
  /** 展示 IPC 返回的应用信息。 */
  showAppInfo(info: AppInfo): void;
  /** IPC 不可用（浏览器预览）时降级展示。 */
  showAppInfoUnavailable(): void;
}

/** 在 root 上构建应用外壳并返回视图控制器。 */
export function createAppView(root: HTMLElement): AppView {
  root.replaceChildren();

  const shell = document.createElement("div");
  shell.className = "app-shell";

  const header = document.createElement("header");
  header.className = "app-header";
  const title = document.createElement("h1");
  title.className = "app-title";
  title.textContent = "SDU 网络诊断工具";
  const subtitle = document.createElement("p");
  subtitle.className = "app-subtitle";
  subtitle.textContent = "校园网络问题诊断与上报 · Step 1 脚手架";
  header.append(title, subtitle);

  const main = document.createElement("main");
  main.className = "app-main";

  const stepsCard = createCard("诊断流程", "按顺序完成，可在任意步骤取消。");
  const stepList = document.createElement("ol");
  stepList.className = "step-list";
  WIZARD_STEPS.forEach((step, index) => {
    const item = document.createElement("li");
    item.className = "step-item";

    const badge = document.createElement("span");
    badge.className = "step-index";
    badge.textContent = String(index + 1);

    const body = document.createElement("div");
    const stepTitle = document.createElement("h3");
    stepTitle.className = "step-title";
    stepTitle.textContent = step.title;
    const stepDesc = document.createElement("p");
    stepDesc.className = "muted";
    stepDesc.textContent = step.description;
    body.append(stepTitle, stepDesc);

    item.append(badge, body);
    stepList.append(item);
  });
  stepsCard.append(stepList);

  const infoCard = createCard("运行信息", "Tauri 后端占位命令 app_info 返回的信息。");
  const status = document.createElement("p");
  status.className = "app-status";
  status.textContent = "正在读取运行信息…";
  infoCard.append(status);

  main.append(stepsCard, infoCard);

  const footer = document.createElement("footer");
  footer.className = "app-footer";
  footer.textContent = "本地诊断 · 不上传隐私数据";

  shell.append(header, main, footer);
  root.append(shell);

  return {
    showAppInfo(info) {
      status.dataset.state = "ready";
      status.textContent =
        "运行信息：" + info.name + " " + info.version + " · 平台 " + info.platform;
    },
    showAppInfoUnavailable() {
      status.dataset.state = "unavailable";
      status.textContent = "当前不在 Tauri 运行环境（浏览器预览模式），IPC 暂不可用。";
    },
  };
}

/** 创建默认样式的卡片区块。 */
function createCard(titleText: string, description: string): HTMLElement {
  const card = document.createElement("section");
  card.className = "card";
  const heading = document.createElement("h2");
  heading.className = "card-title";
  heading.textContent = titleText;
  const desc = document.createElement("p");
  desc.className = "muted";
  desc.textContent = description;
  card.append(heading, desc);
  return card;
}
