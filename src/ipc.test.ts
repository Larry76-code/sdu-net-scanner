import { describe, expect, it } from "vitest";
import type { AppInfo } from "./ipc";
import { createIpc } from "./ipc";

describe("ipc 冒烟测试", () => {
  it("app_info 通过注入的 invoker 调用后端命令并返回应用信息", async () => {
    const calls: string[] = [];
    const fakeInfo: AppInfo = { name: "sdu-net-scanner", version: "0.1.0", platform: "windows" };
    const invoker = <T>(command: string): Promise<T> => {
      calls.push(command);
      return Promise.resolve(fakeInfo as unknown as T);
    };

    const info = await createIpc(invoker).appInfo();

    expect(calls).toEqual(["app_info"]);
    expect(info).toEqual(fakeInfo);
  });

  it("后端错误原样向上抛出，供 UI 降级处理", async () => {
    const invoker = <T>(): Promise<T> => Promise.reject(new Error("ipc unavailable"));

    await expect(createIpc(invoker).appInfo()).rejects.toThrow("ipc unavailable");
  });
});
