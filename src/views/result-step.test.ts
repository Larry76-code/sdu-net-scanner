import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ACCESS_FIELD_LABEL,
  NOT_CAMPUS,
  NO_WIFI_ADAPTER,
  PERMISSION_DENIED,
  PRECHECK_COPY,
  SPEED_UNAVAILABLE,
  SYSTEM_COLLECT_FAILED,
  accessLabel,
} from "../copy";
import type { CollectFull, LocationManual } from "../ipc";
import {
  COLLECT_FULL,
  COLLECT_FULL_NO_WIFI,
  COLLECT_FULL_SPEED_UNREACHABLE,
  COLLECT_FULL_WIFI_DENIED,
} from "../fixtures/m2";
import { renderResultStep } from "../steps/result-step";
import type { ResultStepProps } from "../steps/result-step";
import { CHANNEL_CHART_EMPTY } from "./channel-chart";

/** 从根节点取元素；找不到直接抛错（测试失败更直观）。 */
function must<T extends Element>(root: ParentNode, selector: string): T {
  const found = root.querySelector<T>(selector);
  if (found === null) {
    throw new Error("未找到元素：" + selector);
  }
  return found;
}

function render(overrides: Partial<ResultStepProps> = {}): HTMLElement {
  const element = renderResultStep({
    collect: COLLECT_FULL,
    config: null,
    busy: false,
    traceFamily: "v4",
    manualLocation: null,
    onTraceFamily: vi.fn(),
    onManualLocationSave: vi.fn(),
    onOpenFix: vi.fn(),
    onUpload: vi.fn(),
    onExport: vi.fn(),
    onRestart: vi.fn(),
    onOpenSettings: vi.fn(),
    ...overrides,
  });
  document.body.append(element);
  return element;
}

afterEach(() => {
  document.body.replaceChildren();
});

/** D44 第 4 态：预检四层全部可达（正常）。 */
const COLLECT_FULL_OK: CollectFull = {
  ...COLLECT_FULL,
  precheck: {
    classification: "ok",
    steps: [
      { key: "gateway", ok: true, rtt_ms: 3, error: null },
      { key: "campus_dns", ok: true, rtt_ms: 12, error: null },
      { key: "campus_site", ok: true, rtt_ms: 40, error: null },
      { key: "internet", ok: true, rtt_ms: 60, error: null },
    ],
  },
};

describe("结果页：预检第 4 态 ok（D44）", () => {
  it("classification=ok → 正常文案 + 绿色徽标，不再提示无法访问外网", () => {
    const root = render({ collect: COLLECT_FULL_OK });
    const summary = must(root, '[data-partition="summary"]');
    expect(summary.textContent).toContain(PRECHECK_COPY.ok);
    expect(summary.textContent).not.toContain("无法访问外网");
    const classificationBadge = summary.querySelector(".badge");
    expect(classificationBadge?.className).toContain("badge-ok");
    expect(classificationBadge?.textContent).toContain("预检分类 ok");
  });

  it("A 分类仍显示原有异常文案（不回退）", () => {
    const root = render({ collect: COLLECT_FULL });
    expect(must(root, '[data-partition="summary"]').textContent).toContain(PRECHECK_COPY.A);
  });
});

describe("结果页：WiFi 分区", () => {
  it("① 周边 AP 按 RSSI 降序渲染、当前 AP 高亮并标记频段", () => {
    const root = render();
    const table = must<HTMLTableElement>(root, "table.wifi-table");
    const rows = [...table.querySelectorAll("tbody tr")];
    expect(rows.length).toBe(3);

    // 按 RSSI 降序：-55（当前）→ -62 → -70
    expect(rows[0]?.getAttribute("data-current")).toBe("true");
    expect(rows[0]?.className).toContain("wifi-current");
    expect(rows[1]?.getAttribute("data-current")).toBe("false");
    expect(rows[2]?.getAttribute("data-current")).toBe("false");

    const currentRowText = rows[0]?.textContent ?? "";
    expect(currentRowText).toContain("sdu_net");
    expect(currentRowText).toContain("AA:BB:CC:DD:EE:FF");
    expect(currentRowText).toContain("-55 dBm");

    const bodyText = table.textContent ?? "";
    expect(bodyText).toContain("2.4G");
    expect(bodyText).toContain("5G");
    expect(bodyText).toContain("11n");
  });

  it("① 当前 AP 卡片展示 SSID/BSSID/信道/带宽/安全/协商速率", () => {
    const root = render();
    const currentAp = must(root, '[data-partition="current-ap"]');
    const text = currentAp.textContent ?? "";
    expect(text).toContain("sdu_net");
    expect(text).toContain("AA:BB:CC:DD:EE:FF");
    expect(text).toContain("149");
    expect(text).toContain("80 MHz");
    expect(text).toContain("WPA2-Enterprise");
    expect(text).toContain("866.7 Mbps");
  });

  it("① scan_status=denied 显示权限被拒文案（B4），不渲表格", () => {
    const root = render({ collect: COLLECT_FULL_WIFI_DENIED });
    const wifi = must(root, '[data-partition="wifi"]');
    expect(wifi.textContent).toContain(PERMISSION_DENIED);
    expect(root.querySelector("table.wifi-table")).toBeNull();
  });

  it("① scan_status=no_hardware 显示无无线网卡文案（B3）", () => {
    const root = render({ collect: COLLECT_FULL_NO_WIFI });
    expect(must(root, '[data-partition="wifi"]').textContent).toContain(NO_WIFI_ADAPTER);
  });
});

describe("结果页：WiFi 信道分布图（T35 钟形曲线）", () => {
  it("周边 AP 存在时在 WiFi 卡片渲染钟形曲线 + 频段切换 + 图例", () => {
    const root = render();
    const chart = must(root, '[data-partition="channel-chart"]');
    expect(chart.querySelector("svg.channel-chart-svg")).not.toBeNull();
    // T35：每个 AP 一条钟形曲线；峰点圆保留以兼容既有 E2E 选择器。
    expect(chart.querySelectorAll("path.channel-curve").length).toBe(3);
    expect(chart.querySelectorAll("path.channel-curve-current")).toHaveLength(1);
    expect(chart.querySelectorAll("circle.channel-point").length).toBe(3);
    expect(chart.querySelectorAll("circle.channel-point-current-ring")).toHaveLength(1);
    expect(chart.querySelector('[data-band-toggle="all"]')).not.toBeNull();
    expect(chart.querySelector('[data-band-toggle="5G"]')).not.toBeNull();
    expect(chart.textContent).toContain("当前 AP");
    expect(chart.textContent).toContain("其他 AP");
    expect(chart.textContent).toContain("频段分界");
  });

  it("权限被拒（B4）→ WiFi 卡片显示信道图占位说明", () => {
    const root = render({ collect: COLLECT_FULL_WIFI_DENIED });
    const chart = must(root, '[data-partition="channel-chart"]');
    expect(chart.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(chart.querySelector("svg")).toBeNull();
  });

  it("无无线网卡（B3）→ WiFi 卡片显示信道图占位说明", () => {
    const root = render({ collect: COLLECT_FULL_NO_WIFI });
    const chart = must(root, '[data-partition="channel-chart"]');
    expect(chart.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(chart.querySelector("svg")).toBeNull();
  });
});

describe("结果页：链路与延迟分区", () => {
  it("② traceroute 逐跳渲染（含 * 超时行）且可切换 IPv4/IPv6", () => {
    const onTraceFamily = vi.fn();
    const root = render({ onTraceFamily });
    const link = must(root, '[data-partition="link"]');
    const rows = [...link.querySelectorAll("table.trace-table tbody tr")];
    expect(rows.length).toBe(3);
    expect(rows[0]?.textContent).toContain("10.1.2.1");
    // 第 2 跳无响应 → * 行样式
    expect(rows[1]?.getAttribute("data-timeout")).toBe("true");
    expect(rows[1]?.className).toContain("hop-timeout");
    expect(rows[1]?.textContent).toContain("*（超时）");

    // 表头包含契约要求的指标列
    const headers = [...link.querySelectorAll("table.trace-table thead th")].map(
      (th) => th.textContent ?? "",
    );
    expect(headers).toEqual([
      "TTL",
      "地址",
      "发送",
      "接收",
      "丢包",
      "最小",
      "中位",
      "最大",
      "抖动",
    ]);

    must<HTMLButtonElement>(link, '[data-action="trace-v6"]').click();
    expect(onTraceFamily).toHaveBeenCalledWith("v6");
  });

  it("② IPv6 视图只展示 v6 目标", () => {
    const root = render({ traceFamily: "v6" });
    const link = must(root, '[data-partition="link"]');
    expect(link.textContent).toContain("test.sdu.edu.cn");
    expect(link.textContent).not.toContain("10.1.2.1");
  });

  it("② perf 目标表展示 loss/min/median/p90/max/jitter", () => {
    const root = render();
    const perf = must(root, '[data-partition="perf"]');
    const headers = [...perf.querySelectorAll("table.perf-table thead th")].map(
      (th) => th.textContent ?? "",
    );
    expect(headers).toEqual([
      "目标",
      "地址",
      "方式",
      "发送",
      "接收",
      "丢包",
      "最小",
      "中位",
      "P90",
      "最大",
      "抖动",
    ]);
    const text = perf.textContent ?? "";
    expect(text).toContain("gateway");
    expect(text).toContain("0%");
    expect(text).toContain("10%");
    expect(text).toContain("TCP（兜底）");
  });

  it("② 网卡分区标注虚拟网卡并展示驱动/MTU", () => {
    const root = render();
    const adapters = must(root, '[data-partition="adapters"]');
    const text = adapters.textContent ?? "";
    expect(text).toContain("Intel(R) Wi-Fi 7");
    expect(text).toContain("866.7 Mbps");
    expect(text).toContain("1500");
    expect(text).toContain("虚拟");
    expect(text).toContain("TAP-Windows Adapter V9");
  });
});

describe("结果页：接入方式（A03）", () => {
  it("not_campus → 结论摘要展示「接入方式 + 非校园网」并给出 B2 文案", () => {
    const root = render();
    const summary = must(root, '[data-partition="summary"]');
    expect(summary.textContent).toContain(ACCESS_FIELD_LABEL);
    expect(summary.textContent).toContain(accessLabel("not_campus"));
    expect(summary.textContent).toContain(NOT_CAMPUS);
  });

  it("campus_wifi → 显示「校园 WiFi」，不展示 B2 提示", () => {
    const campus: CollectFull = {
      ...COLLECT_FULL,
      network: { ...COLLECT_FULL.network, access: "campus_wifi" },
    };
    const root = render({ collect: campus });
    const summary = must(root, '[data-partition="summary"]');
    expect(summary.textContent).toContain(ACCESS_FIELD_LABEL);
    expect(summary.textContent).toContain("校园 WiFi");
    expect(summary.textContent).not.toContain(NOT_CAMPUS);
  });

  it.each([
    ["campus_wired", "校园有线"],
    ["ap_offline", "AP 离线"],
    ["no_network", "无可用网络"],
    ["not_campus", "非校园网（not_campus）"],
  ])("%s → 中文接入方式「%s」", (access, label) => {
    const collect: CollectFull = {
      ...COLLECT_FULL,
      network: { ...COLLECT_FULL.network, access },
    };
    const root = render({ collect });
    expect(must(root, '[data-partition="summary"]').textContent).toContain(label);
  });

  it("未知 access 原样显示（不丢失诊断信息）", () => {
    const collect: CollectFull = {
      ...COLLECT_FULL,
      network: { ...COLLECT_FULL.network, access: "vendor_specific" },
    };
    const root = render({ collect });
    expect(must(root, '[data-partition="summary"]').textContent).toContain("vendor_specific");
  });

  it("AP 离线预检步骤（key=wifi）展示「WiFi 信号」与错误摘要，不显示「未返回预检明细」", () => {
    // A06 复测：ap_offline 分支提前返回时必须仍有可解释的预检步骤。
    const collect: CollectFull = {
      ...COLLECT_FULL,
      network: { ...COLLECT_FULL.network, access: "ap_offline" },
      precheck: {
        classification: "C",
        steps: [
          {
            key: "wifi",
            ok: false,
            rtt_ms: null,
            error: "未检测到校园网信号（AP 离线）",
          },
        ],
      },
    };
    const root = render({ collect });
    const summary = must(root, '[data-partition="summary"]');
    expect(summary.textContent).toContain("WiFi 信号");
    expect(summary.textContent).toContain("未检测到校园网信号（AP 离线）");
    expect(summary.textContent).not.toContain("未返回预检明细");
  });
});

describe("结果页：系统信息（A06）", () => {
  const FAILED_SYSTEM = {
    ...COLLECT_FULL.system,
    collect_error: "系统信息采集失败: 平台调用失败",
    memory_total_mb: 0,
    disk_total_gb: 0,
    disk_free_gb: 0,
    cpu: { ...COLLECT_FULL.system.cpu, cores_physical: 0, cores_logical: 0 },
  } as const;

  it("collect_error → 显示「系统信息采集失败（可重试）」，不渲染 0 核/0MB/0GB", () => {
    const collect: CollectFull = { ...COLLECT_FULL, system: FAILED_SYSTEM };
    const root = render({ collect });
    const systemCard = must(root, '[data-partition="system"]');
    expect(systemCard.textContent).toContain(SYSTEM_COLLECT_FAILED);
    expect(systemCard.textContent).not.toContain("0 核");
    expect(systemCard.textContent).not.toContain("0 线程");
    expect(systemCard.textContent).not.toContain("0 MB");
    expect(systemCard.textContent).not.toContain("0 GB");
  });

  it("物理核未知（0）→ 只显示线程数，不显示「0 核」", () => {
    const collect: CollectFull = {
      ...COLLECT_FULL,
      system: {
        ...COLLECT_FULL.system,
        cpu: { ...COLLECT_FULL.system.cpu, cores_physical: 0 },
      },
    };
    const root = render({ collect });
    const text = must(root, '[data-partition="system"]').textContent ?? "";
    expect(text).toContain("16 线程");
    expect(text).not.toContain("0 核");
    expect(text).not.toContain("8 核");
  });

  it("物理核已知 → 显示「N 核 / M 线程」", () => {
    const root = render();
    const text = must(root, '[data-partition="system"]').textContent ?? "";
    expect(text).toContain("8 核 / 16 线程");
  });
});

describe("结果页：测速与定位", () => {
  it("⑦ 测速 unreachable 显示规定文案", () => {
    const root = render({ collect: COLLECT_FULL_SPEED_UNREACHABLE });
    const speed = must(root, '[data-partition="speed"]');
    expect(speed.textContent).toContain(SPEED_UNAVAILABLE);
  });

  it("④ 手动定位表单填写后回调保存", () => {
    const onManualLocationSave = vi.fn();
    const root = render({ onManualLocationSave });
    const form = must(root, '[data-partition="manual-location"]');
    const campus = must<HTMLSelectElement>(form, '[data-field="campus-code"]');
    const building = must<HTMLInputElement>(form, '[data-field="building"]');
    const room = must<HTMLInputElement>(form, '[data-field="room"]');
    campus.value = "ZX";
    building.value = "3号楼";
    room.value = "301";

    must<HTMLButtonElement>(form, '[data-action="save-manual-location"]').click();

    const expected: LocationManual = { campus_code: "ZX", building: "3号楼", room: "301" };
    expect(onManualLocationSave).toHaveBeenCalledWith(expected);
  });

  it("④ 已保存的手动定位回显", () => {
    const root = render({
      manualLocation: { campus_code: "ZX", building: "3号楼", room: "301" },
    });
    const form = must(root, '[data-partition="manual-location"]');
    expect(form.textContent).toContain("中心校区 / 3号楼 / 301");
  });

  it("显示 DoH 提示（只提示不自动修改）", () => {
    const root = render();
    expect(must(root, '[data-partition="proxy-dns"]').textContent).toContain("加密 DNS");
  });
});
