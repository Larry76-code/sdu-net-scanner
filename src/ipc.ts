import { invoke } from "@tauri-apps/api/core";

/** `app_info` 命令返回结构（与 Rust 端 `AppInfo` 保持一致）。 */
export interface AppInfo {
  name: string;
  version: string;
  platform: string;
}

/** IPC 调用器抽象：默认使用 Tauri invoke，单元测试可注入替身。 */
export type Invoker = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

const tauriInvoker: Invoker = <T>(command: string, args?: Record<string, unknown>): Promise<T> =>
  invoke<T>(command, args);

/** 创建 IPC 封装；后续任务的命令统一在此登记。 */
export function createIpc(invoker: Invoker = tauriInvoker) {
  return {
    /** 读取应用名/版本/平台（Tauri 后端占位命令）。 */
    appInfo: (): Promise<AppInfo> => invoker<AppInfo>("app_info"),
  };
}

/** 应用全局 IPC 单例。 */
export const ipc = createIpc();
