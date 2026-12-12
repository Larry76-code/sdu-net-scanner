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

/** 表格行选项（当前 AP 高亮、* 行等通过 dataset/class 标记，便于测试断言）。 */
export interface TableRowOptions {
  readonly className?: string;
  readonly dataset?: Readonly<Record<string, string>>;
}

/** 表格单元格内容：文本或已构建的元素。 */
export type TableCell = string | number | HTMLElement;

/** 表格选项。 */
export interface TableOptions {
  readonly className?: string;
  readonly caption?: string;
  /** 与 data 行一一对应的行选项（缺省为空）。 */
  readonly rowOptions?: readonly TableRowOptions[];
}

/**
 * 构建原生 table（结果页 WiFi/链路/延迟等分区共用）。
 *
 * 返回带 .table 类的 <table>；外层调用方按需包 .table-wrap 以支持横向滚动。
 */
export function dataTable(
  headers: readonly string[],
  rows: readonly (readonly TableCell[])[],
  options: TableOptions = {},
): HTMLTableElement {
  const thead = el("thead");
  const headRow = el("tr");
  for (const header of headers) {
    headRow.append(el("th", { attrs: { scope: "col" }, text: header }));
  }
  thead.append(headRow);

  const tbody = el("tbody");
  rows.forEach((cells, rowIndex) => {
    const rowOption = options.rowOptions?.[rowIndex];
    const row = el("tr", {
      className: rowOption?.className,
      dataset: rowOption?.dataset,
    });
    for (const cell of cells) {
      const td = el("td");
      if (typeof cell === "string" || typeof cell === "number") {
        td.textContent = String(cell);
      } else {
        td.append(cell);
      }
      row.append(td);
    }
    tbody.append(row);
  });

  const table = el("table", { className: options.className ?? "data-table" }, [thead, tbody]);
  if (options.caption !== undefined) {
    table.prepend(el("caption", { text: options.caption }));
  }
  return table;
}

/** 横向滚动容器（宽表格在窄窗口下不撑破布局）。 */
export function tableWrap(table: HTMLTableElement): HTMLElement {
  return el("div", { className: "table-wrap" }, [table]);
}

/** 分段切换按钮（如 IPv4/IPv6）。 */
export function tabButton(
  label: string,
  active: boolean,
  action: string,
  onClick: () => void,
): HTMLButtonElement {
  const button = el("button", {
    className: active ? "tab tab-active" : "tab",
    text: label,
    attrs: { type: "button", "data-action": action, "aria-pressed": active ? "true" : "false" },
  });
  button.addEventListener("click", () => {
    onClick();
  });
  return button;
}

/** 下拉选项定义。 */
export interface SelectOption {
  readonly value: string;
  readonly label: string;
}

/** 创建带 data-field 的下拉框（用于手动定位等），change 时回调。 */
export function selectField(
  field: string,
  options: readonly SelectOption[],
  selected: string,
  onChange?: (value: string) => void,
): HTMLSelectElement {
  const node = el("select", { className: "select", dataset: { field } });
  for (const option of options) {
    const item = el("option", { text: option.label, attrs: { value: option.value } });
    if (option.value === selected) {
      item.selected = true;
    }
    node.append(item);
  }
  if (onChange !== undefined) {
    node.addEventListener("change", () => {
      onChange(node.value);
    });
  }
  return node;
}

/** 文本输入框（带 data-field；调用方通过选择器读值）。 */
export function textField(
  field: string,
  value: string,
  placeholder: string,
  disabled = false,
): HTMLInputElement {
  const node = el("input", {
    className: "input",
    attrs: { type: "text", placeholder },
    dataset: { field },
  });
  node.value = value;
  node.disabled = disabled;
  return node;
}

/** 字段行 v2：标签 + 任意元素值（表格/徽标等）。 */
export function fieldNode(labelText: string, value: Node): HTMLElement {
  return el("div", { className: "field" }, [
    el("span", { className: "field-label", text: labelText }),
    el("span", { className: "field-value" }, [value]),
  ]);
}
