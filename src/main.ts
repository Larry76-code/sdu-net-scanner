import "./styles/main.css";
import { ipc, isTauri } from "./ipc";
import { createAppView, renderBrowserPreviewNotice } from "./views/app";

function getRoot(): HTMLElement {
  const root = document.querySelector<HTMLElement>("#app");
  if (root === null) {
    throw new Error("未找到应用挂载点 #app");
  }
  return root;
}

function bootstrap(): void {
  const root = getRoot();
  if (!isTauri()) {
    // 浏览器预览（非 Tauri 环境）下 invoke 不可用，展示降级页。
    renderBrowserPreviewNotice(root);
    return;
  }
  const controller = createAppView(root, ipc);
  void controller.start().catch((error: unknown) => {
    console.error("应用启动失败", error);
  });
}

try {
  bootstrap();
} catch (error) {
  console.error("应用启动失败", error);
}
