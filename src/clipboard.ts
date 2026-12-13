import {
  readText as pluginReadText,
  writeText as pluginWriteText,
} from "@tauri-apps/plugin-clipboard-manager";
import { isTauri } from "./ipc";

/**
 * 系统剪贴板端口（T19 剪贴板插件化）。
 *
 * - 统一走 `@tauri-apps/plugin-clipboard-manager`（原生插件，而非 `navigator.clipboard`），
 *   非 Tauri 环境（Vitest/jsdom/浏览器预览）直接抛错，由调用方降级为“手动粘贴/复制”提示；
 * - 通过接口注入便于测试（controller/createController 依赖项）。
 */
export interface ClipboardPort {
  /** 读取剪贴板纯文本。 */
  readText(): Promise<string>;
  /** 写入剪贴板纯文本。 */
  writeText(text: string): Promise<void>;
}

/** 默认实现：Tauri 剪贴板插件。 */
export const systemClipboard: ClipboardPort = {
  async readText(): Promise<string> {
    if (!isTauri()) {
      throw new Error("clipboard unavailable（非 Tauri 运行环境）");
    }
    return pluginReadText();
  },
  async writeText(text: string): Promise<void> {
    if (!isTauri()) {
      throw new Error("clipboard unavailable（非 Tauri 运行环境）");
    }
    await pluginWriteText(text);
  },
};
