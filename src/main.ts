import "./styles/main.css";
import { ipc } from "./ipc";
import { createAppView } from "./views/app";

async function bootstrap(): Promise<void> {
  const root = document.querySelector<HTMLElement>("#app");
  if (root === null) {
    throw new Error("未找到应用挂载点 #app");
  }

  const view = createAppView(root);
  try {
    view.showAppInfo(await ipc.appInfo());
  } catch {
    // 浏览器预览（非 Tauri 环境）下 invoke 不可用，降级展示。
    view.showAppInfoUnavailable();
  }
}

void bootstrap().catch((error: unknown) => {
  console.error("应用启动失败", error);
});
