import { afterEach, describe, expect, it } from "vitest";
import type { WifiBand, WifiCurrentAp, WifiInfo, WifiScanEntry } from "../ipc";
import { CHANNEL_CHART_EMPTY, buildChannelChartData, renderChannelChart } from "./channel-chart";

/** 从根节点取元素；找不到直接抛错。 */
function must<T extends Element>(root: ParentNode, selector: string): T {
  const found = root.querySelector<T>(selector);
  if (found === null) {
    throw new Error("未找到元素：" + selector);
  }
  return found;
}

function scanEntry(
  ssid: string,
  bssid: string,
  band: WifiBand,
  frequency_mhz: number,
  channel: number,
  rssi_dbm: number,
): WifiScanEntry {
  return {
    ssid,
    bssid,
    rssi_dbm,
    frequency_mhz,
    band,
    channel,
    width_mhz: 80,
    standard: band === "2.4G" ? "11n" : "11ax",
    security: "WPA2-Enterprise",
    hidden: false,
  };
}

const CURRENT: WifiCurrentAp = {
  ssid: "sdu_net",
  bssid: "AA:BB:CC:DD:EE:01",
  rssi_dbm: -55,
  frequency_mhz: 5745,
  channel: 149,
  width_mhz: 80,
  standard: "11ax",
  security: "WPA2-Enterprise",
  link_speed_kbps: 866700,
};

/** 2.4G + 5G 混合 6 个 AP（含同信道两条、当前 AP 在列表中）。 */
const MIXED_SCAN: readonly WifiScanEntry[] = [
  scanEntry("campus-1", "AA:BB:CC:DD:EE:11", "2.4G", 2412, 1, -80),
  scanEntry("campus-6a", "AA:BB:CC:DD:EE:12", "2.4G", 2437, 6, -60),
  scanEntry("campus-6b", "AA:BB:CC:DD:EE:13", "2.4G", 2437, 6, -66),
  scanEntry("campus-11", "AA:BB:CC:DD:EE:14", "2.4G", 2462, 11, -72),
  scanEntry("campus-36", "AA:BB:CC:DD:EE:15", "5G", 5180, 36, -50),
  scanEntry("sdu_net", CURRENT.bssid, "5G", 5745, 149, -55),
];

function wifiWith(
  scan: readonly WifiScanEntry[],
  current: WifiCurrentAp | null = CURRENT,
  scan_status: WifiInfo["scan_status"] = "ok",
): WifiInfo {
  return { scan_status, current, scan };
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("信道图数据：buildChannelChartData（T34）", () => {
  it("2.4G/5G 混合 6 个 AP → 6 个点、两个频段分段", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN));
    expect(data.points).toHaveLength(6);
    expect(data.bands.map((band) => band.band)).toEqual(["2.4G", "5G"]);
    // 2.4G 点落在 2.4G 分段内，5G 点落在 5G 分段内。
    const band24 = data.bands[0]!;
    const band5 = data.bands[1]!;
    for (const point of data.points) {
      const segment = point.band === "2.4G" ? band24 : band5;
      expect(point.x).toBeGreaterThanOrEqual(segment.left - 3);
      expect(point.x).toBeLessThanOrEqual(segment.left + segment.width + 3);
    }
  });

  it("RSSI 越强 y 越小（-50 比 -80 更靠上）", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN));
    const strong = data.points.find((point) => point.rssi_dbm === -50);
    const weak = data.points.find((point) => point.rssi_dbm === -80);
    expect(strong).toBeDefined();
    expect(weak).toBeDefined();
    expect(strong!.y).toBeLessThan(weak!.y);
  });

  it("同信道多个 AP 做 ±3px 水平错位（x 不完全相同）", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN));
    const sameChannel = data.points.filter((point) => point.channel === 6);
    expect(sameChannel).toHaveLength(2);
    expect(sameChannel[0]!.x).not.toBe(sameChannel[1]!.x);
    expect(Math.abs(sameChannel[0]!.x - sameChannel[1]!.x)).toBeLessThanOrEqual(6);
  });

  it("current AP 不在 scan 列表时补入并标记 isCurrent（仅一处）", () => {
    const withoutCurrent = MIXED_SCAN.filter((entry) => entry.bssid !== CURRENT.bssid);
    const data = buildChannelChartData(wifiWith(withoutCurrent));
    expect(data.points).toHaveLength(withoutCurrent.length + 1);
    const currents = data.points.filter((point) => point.isCurrent);
    expect(currents).toHaveLength(1);
    expect(currents[0]!.bssid).toBe(CURRENT.bssid);
    expect(currents[0]!.channel).toBe(CURRENT.channel);
  });

  it("current 已在 scan 列表时 high light 仍只标记一个（大小写不敏感）", () => {
    const lower = MIXED_SCAN.map((entry) =>
      entry.bssid === CURRENT.bssid ? { ...entry, bssid: entry.bssid.toLowerCase() } : entry,
    );
    const data = buildChannelChartData(wifiWith(lower));
    expect(data.points.filter((point) => point.isCurrent)).toHaveLength(1);
  });

  it("6G 数据存在时出现第三个分段", () => {
    const scan = [...MIXED_SCAN, scanEntry("campus-6g", "AA:BB:CC:DD:EE:16", "6G", 6135, 37, -70)];
    const data = buildChannelChartData(wifiWith(scan));
    expect(data.bands.map((band) => band.band)).toEqual(["2.4G", "5G", "6G"]);
  });

  it("空 scan 且无 current → 空数据，不 panic", () => {
    const data = buildChannelChartData(wifiWith([], null));
    expect(data.points).toHaveLength(0);
    expect(data.bands).toHaveLength(0);
  });
});

describe("信道图渲染：renderChannelChart（T34）", () => {
  it("渲染 SVG：点数量、频段标签、图例与当前 AP 高亮", () => {
    const root = renderChannelChart(wifiWith(MIXED_SCAN));
    document.body.append(root);

    // 容器自身即 data-partition 节点（querySelector 只查后代，故从 body 取）。
    const container = must(document.body, '[data-partition="channel-chart"]');
    expect(container).toBe(root);
    const svg = must<SVGSVGElement>(container, "svg.channel-chart-svg");
    expect(svg.getAttribute("viewBox")).toBe("0 0 720 260");

    const points = container.querySelectorAll("circle.channel-point");
    expect(points).toHaveLength(6);

    // 频段分段标注：2.4G / 5G。
    const bandLabels = [...container.querySelectorAll("text.channel-band-label")].map((node) =>
      node.getAttribute("data-band"),
    );
    expect(bandLabels).toEqual(["2.4G", "5G"]);

    // 当前 AP 高亮：外圈 + data-current=true 各仅一个，且 BSSID 匹配。
    const rings = container.querySelectorAll("circle.channel-point-current-ring");
    expect(rings).toHaveLength(1);
    expect(rings[0]!.getAttribute("data-bssid")).toBe(CURRENT.bssid);
    const currentPoints = container.querySelectorAll('circle.channel-point[data-current="true"]');
    expect(currentPoints).toHaveLength(1);
    expect(currentPoints[0]!.getAttribute("data-bssid")).toBe(CURRENT.bssid);
    expect(container.textContent).toContain("当前");

    // 图例：当前 AP / 其他 AP / 频段分界。
    const legend = must(container, ".channel-chart-legend");
    expect(legend.textContent).toContain("当前 AP");
    expect(legend.textContent).toContain("其他 AP");
    expect(legend.textContent).toContain("频段分界");
  });

  it("tooltip（title）包含 SSID / 信道 / RSSI", () => {
    const root = renderChannelChart(wifiWith(MIXED_SCAN));
    const titles = [...root.querySelectorAll("circle.channel-point title")].map(
      (node) => node.textContent ?? "",
    );
    expect(titles).toHaveLength(6);
    const currentTitle = titles.find((text) => text.includes("sdu_net"));
    expect(currentTitle).toBeDefined();
    expect(currentTitle).toContain("信道 149");
    expect(currentTitle).toContain("-55 dBm");
  });

  it("Y 轴网格线覆盖 -90/-80/-70/-60/-50/-40", () => {
    const root = renderChannelChart(wifiWith(MIXED_SCAN));
    const gridRssi = [...root.querySelectorAll("line.channel-grid-line")].map((node) =>
      node.getAttribute("data-rssi"),
    );
    expect(gridRssi).toEqual(["-90", "-80", "-70", "-60", "-50", "-40"]);
  });

  it("空 scan → 占位文案，不渲染 SVG 点", () => {
    const root = renderChannelChart(wifiWith([], null));
    document.body.append(root);
    expect(root.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(root.querySelector("svg")).toBeNull();
    expect(root.querySelectorAll("circle.channel-point")).toHaveLength(0);
  });

  it("权限被拒（denied）→ 占位文案", () => {
    const root = renderChannelChart(wifiWith([], null, "denied"));
    expect(root.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(root.querySelector("svg")).toBeNull();
  });

  it("无无线网卡（no_hardware）→ 占位文案", () => {
    const root = renderChannelChart(wifiWith([], null, "no_hardware"));
    expect(root.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(root.querySelector("svg")).toBeNull();
  });
});
