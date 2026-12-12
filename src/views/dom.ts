/**
 * 极简原生 DOM 构建助手（无框架、无第三方依赖）。
 * 所有页面/步骤只通过这里的函数创建元素，便于测试用 textContent 断言。
 */

/** 元素创建选项。 */
export interface ElementOptions {
  readonly className?: string;
  readonly text?: string;
  readonly attrs?: Readonly<Record<string, string>>;
  readonly dataset?: Readonly<Record<string, string>>;
  readonly onClick?: (event: MouseEvent) => void;
}

/** 创建元素并挂载子节点（字符串会变成文本节点）。 */
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  options: ElementOptions = {},
  children: readonly (Node | string)[] = [],
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (options.className !== undefined) {
    node.className = options.className;
  }
  if (options.text !== undefined) {
    node.textContent = options.text;
  }
  for (const [name, value] of Object.entries(options.attrs ?? {})) {
    node.setAttribute(name, value);
  }
  for (const [name, value] of Object.entries(options.dataset ?? {})) {
    node.dataset[name] = value;
  }
  if (options.onClick !== undefined) {
    node.addEventListener("click", (event) => {
      options.onClick?.(event as MouseEvent);
    });
  }
  node.append(...children);
  return node;
}

/** 按钮外观。 */
export type ButtonVariant = "primary" | "secondary" | "danger" | "text";

/** 按钮选项。 */
export interface ButtonOptions {
  readonly variant?: ButtonVariant;
  readonly disabled?: boolean;
  readonly title?: string;
}

/** 创建带 data-action 的动作按钮（测试通过选择器定位）。 */
export function actionButton(
  label: string,
  action: string,
  onClick?: () => void,
  options: ButtonOptions = {},
): HTMLButtonElement {
  const button = el("button", {
    className: `btn btn-${options.variant ?? "secondary"}`,
    text: label,
    attrs: { type: "button", "data-action": action },
  });
  button.dataset["action"] = action;
  if (options.disabled === true) {
    button.disabled = true;
  }
  if (options.title !== undefined) {
    button.title = options.title;
  }
  if (onClick !== undefined) {
    button.addEventListener("click", () => {
      onClick();
    });
  }
  return button;
}

/** 卡片区块（统一 M3 设计语言）。 */
export function createCard(
  titleText: string,
  ...children: readonly (Node | string)[]
): HTMLElement {
  return el("section", { className: "card" }, [
    el("h2", { className: "card-title", text: titleText }),
    ...children,
  ]);
}

/** 次要说明文本。 */
export function muted(text: string): HTMLParagraphElement {
  return el("p", { className: "muted", text });
}

/** 字段行（label + value）。 */
export function field(labelText: string, value: string | number): HTMLElement {
  return el("div", { className: "field" }, [
    el("span", { className: "field-label", text: labelText }),
    el("span", { className: "field-value", text: String(value) }),
  ]);
}

/** 状态徽标。 */
export type BadgeTone = "ok" | "warn" | "bad" | "info";

/** 创建徽标。 */
export function badge(text: string, tone: BadgeTone): HTMLSpanElement {
  return el("span", { className: `badge badge-${tone}`, text });
}

/** 页面级标题（每个页面一个，便于屏幕阅读器与测试定位）。 */
export function pageHeading(titleText: string, description?: string): HTMLElement {
  const heading = el("div", { className: "page-heading" }, [
    el("h2", { className: "page-title", text: titleText }),
  ]);
  if (description !== undefined) {
    heading.append(muted(description));
  }
  return heading;
}

/** 按钮行容器。 */
export function actions(...buttons: readonly HTMLElement[]): HTMLElement {
  return el("div", { className: "actions" }, buttons);
}

/** 提示条（错误/成功/警告）。 */
export function banner(
  kind: "error" | "success" | "warn" | "info",
  text: string,
): HTMLParagraphElement {
  return el("p", {
    className: `banner banner-${kind}`,
    text,
    attrs: { role: kind === "error" ? "alert" : "status" },
  });
}

/** 进度条（原生 <progress>）。 */
export function progressBar(pct: number): HTMLProgressElement {
  const clamped = Math.max(0, Math.min(100, Math.round(pct)));
  return el("progress", {
    className: "progress",
    attrs: { max: "100", value: String(clamped) },
  });
}

/** 复制路径/摘要类只读文本行。 */
export function codeLine(text: string): HTMLParagraphElement {
  return el("p", { className: "code-line", text });
}
