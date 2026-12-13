import {
  openUrl as pluginOpenUrl,
  revealItemInDir as pluginRevealItemInDir,
} from "@tauri-apps/plugin-opener";
import { isTauri } from "./ipc";

/**
 * 工单链接打开（T19 opener 插件化）。
 *
 * 安全规则（rev-client 一般项 / service_logic §6）：
 * - 只允许 `https:`（或主机在配置白名单域内）；
 * - debug/本地回环允许 `http://127.0.0.1`、`http://localhost`（与上报地址规则一致）；
 * - 相对路径（如 `/tickets/123`）按当前配置的 `server_host` 补全为 https 绝对地址；
 * - 校验失败一律不打开（UI 降级为“复制链接手动打开”）。
 */

/** 回环主机集合。 */
const LOOPBACK_HOSTS: ReadonlySet<string> = new Set(["localhost", "127.0.0.1", "::1", "[::1]"]);

/** 是否回环主机（含 127.0.0.0/8）。 */
export function isLoopbackHost(host: string): boolean {
  const value = host.trim().toLowerCase();
  return LOOPBACK_HOSTS.has(value) || /^127\./.test(value);
}

/** 归一化主机（去掉协议/路径/端口，保留 IPv6 方括号）。 */
export function normalizeHost(raw: string): string {
  let value = raw.trim().toLowerCase();
  value = value.replace(/^[a-z][a-z0-9+.-]*:\/\//, "");
  const slash = value.indexOf("/");
  if (slash >= 0) {
    value = value.slice(0, slash);
  }
  if (value.startsWith("[")) {
    const end = value.indexOf("]");
    return end >= 0 ? value.slice(0, end + 1) : value;
  }
  const colon = value.indexOf(":");
  return colon >= 0 ? value.slice(0, colon) : value;
}

/** 工单链接是否可安全打开（https / 回环 http / 配置白名单域）。 */
export function isSafeTicketUrl(rawUrl: string, allowedHosts: readonly string[] = []): boolean {
  const trimmed = rawUrl.trim();
  if (trimmed.length === 0) {
    return false;
  }
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return false;
  }
  const host = normalizeHost(url.hostname);
  if (host.length === 0) {
    return false;
  }
  if (url.protocol === "https:") {
    return true;
  }
  if (url.protocol === "http:") {
    if (isLoopbackHost(host)) {
      return true;
    }
    return allowedHosts.some((entry) => normalizeHost(entry) === host);
  }
  return false;
}

/**
 * 把服务端返回的 `ticket_url` 解析为可打开的安全绝对地址；不合法返回 null。
 *
 * 服务端可能返回相对路径（`/tickets/123`）或绝对 URL；相对路径用当前配置的
 * `server_host` 以 https 补全（配置来自服务端签发，可视为白名单域）。
 */
export function resolveTicketUrl(rawTicketUrl: string, serverHost: string): string | null {
  const trimmed = rawTicketUrl.trim();
  if (trimmed.length === 0) {
    return null;
  }
  const host = normalizeHost(serverHost);
  const allowed = host.length > 0 ? [host] : [];
  const candidates: string[] = [];
  if (trimmed.startsWith("//")) {
    candidates.push(`https:${trimmed}`);
  } else if (trimmed.startsWith("/")) {
    if (host.length > 0) {
      candidates.push(`https://${host}${trimmed}`);
    }
  } else {
    candidates.push(trimmed);
  }
  for (const candidate of candidates) {
    if (isSafeTicketUrl(candidate, allowed)) {
      return candidate;
    }
  }
  return null;
}

/** 打开 URL 端口（测试可注入替身）。 */
export interface OpenerPort {
  /** 用系统默认浏览器打开 URL。 */
  open(url: string): Promise<void>;
  /** 在系统文件管理器中打开所在文件夹并选中该文件（独立模式导出卡片用）。 */
  revealItemInDir(path: string): Promise<void>;
}

/** 默认实现：tauri-plugin-opener。 */
export const systemOpener: OpenerPort = {
  async open(url: string): Promise<void> {
    if (!isTauri()) {
      throw new Error("opener unavailable（非 Tauri 运行环境）");
    }
    await pluginOpenUrl(url);
  },
  async revealItemInDir(path: string): Promise<void> {
    if (!isTauri()) {
      throw new Error("opener unavailable（非 Tauri 运行环境）");
    }
    await pluginRevealItemInDir(path);
  },
};
