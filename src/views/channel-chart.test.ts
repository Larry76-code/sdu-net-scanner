import { afterEach, describe, expect, it } from "vitest";
import type { WifiBand, WifiCurrentAp, WifiInfo, WifiScanEntry } from "../ipc";
import {
  CHANNEL_CHART_EMPTY,
  LABEL_TEXT_MARGIN,
  PLOT_HEIGHT,
  PLOT_LEFT,
  PLOT_TOP,
  PLOT_WIDTH,
  bandwidthSigmaChannels,
  buildChannelChartData,
  colorForSsid,
  renderChannelChart,
} from "./channel-chart";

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
  width_mhz: number,
): WifiScanEntry {
  return {
    ssid,
    bssid,
    rssi_dbm,
    frequency_mhz,
    band,
    channel,
    width_mhz,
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

/** 2.4G 4 个 + 5G 3 个（含 20/160MHz 对比、当前 AP 在列表内）。 */
const MIXED_SCAN: readonly WifiScanEntry[] = [
  scanEntry("campus-1", "AA:BB:CC:DD:EE:11", "2.4G", 2412, 1, -80, 20),
  scanEntry("campus-6a", "AA:BB:CC:DD:EE:12", "2.4G", 2437, 6, -60, 20),
  scanEntry("campus-6b", "AA:BB:CC:DD:EE:13", "2.4G", 2437, 6, -66, 20),
  scanEntry("campus-11", "AA:BB:CC:DD:EE:14", "2.4G", 2462, 11, -72, 20),
  scanEntry("campus-160", "AA:BB:CC:DD:EE:15", "5G", 5180, 36, -50, 160),
  scanEntry("campus-20", "AA:BB:CC:DD:EE:16", "5G", 5220, 44, -70, 20),
  scanEntry("sdu_net", CURRENT.bssid, "5G", 5745, 149, -55, 80),
];

/** T37：最左（2.4G ch1）/ 最右（5G ch177）与同带宽中间 AP，用于断言边缘压缩。 */
const EDGE_SCAN: readonly WifiScanEntry[] = [
  scanEntry("edge-left", "AA:BB:CC:DD:EE:31", "2.4G", 2412, 1, -70, 20),
  scanEntry("middle-24", "AA:BB:CC:DD:EE:32", "2.4G", 2437, 6, -60, 20),
  scanEntry("middle-5g", "AA:BB:CC:DD:EE:33", "5G", 5180, 36, -65, 20),
  scanEntry("edge-right", "AA:BB:CC:DD:EE:34", "5G", 5825, 177, -70, 20),
];

function wifiWith(
  scan: readonly WifiScanEntry[],
  current: WifiCurrentAp | null = CURRENT,
  scan_status: WifiInfo["scan_status"] = "ok",
): WifiInfo {
  return { scan_status, current, scan };
}

function renderChart(wifi: WifiInfo): HTMLElement {
  const root = renderChannelChart(wifi);
  document.body.append(root);
  return root;
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("信道图数据：buildChannelChartData（T35 钟形曲线）", () => {
  it("2.4G/5G 混合 7 个 AP → 7 个峰点、两个频段分段", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN));
    expect(data.points).toHaveLength(7);
    expect(data.bands.map((band) => band.band)).toEqual(["2.4G", "5G"]);
    // 每个点落在所属频段分段内。
    for (const point of data.points) {
      const segment = data.bands.find((band) => band.band === point.band)!;
      expect(point.x).toBeGreaterThanOrEqual(segment.left - 0.01);
      expect(point.x).toBeLessThanOrEqual(segment.left + segment.width + 0.01);
    }
  });

  it("峰顶 y 与 RSSI 单调：-50 的峰比 -80 高（y 更小）", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN));
    const strong = data.points.find((point) => point.rssi_dbm === -50)!;
    const weak = data.points.find((point) => point.rssi_dbm === -80)!;
    expect(strong.y).toBeLessThan(weak.y);
    // 更弱 -> y 更大。
    const middle = data.points.find((point) => point.rssi_dbm === -60)!;
    expect(weak.y).toBeGreaterThan(middle.y);
    expect(middle.y).toBeGreaterThan(strong.y);
  });

  it("峰顶 x 与信道对应：channel 36 位于 5G 段 36 刻度", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN));
    const point = data.points.find((entry) => entry.channel === 36)!;
    const segment = data.bands.find((band) => band.band === "5G")!;
    expect(point.x).toBeCloseTo(segment.left, 2);
  });

  it("带宽越宽曲线越宽：5G 段内 160MHz 跨度 > 20MHz", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN));
    // 必须同频段比较（不同频段的 px/信道比例不同）。
    const wide = data.points.find((point) => point.band === "5G" && point.width_mhz === 160)!;
    const narrow = data.points.find((point) => point.band === "5G" && point.width_mhz === 20)!;
    expect(wide.span_px).toBeGreaterThan(narrow.span_px);
    // σ 映射：20MHz≈1.5、160MHz≈7 信道。
    expect(bandwidthSigmaChannels(20)).toBe(1.5);
    expect(bandwidthSigmaChannels(160)).toBe(7);
    expect(bandwidthSigmaChannels(999)).toBe(2.0);
  });

  it("current AP 不在 scan 列表时补入并仅标记一条", () => {
    const withoutCurrent = MIXED_SCAN.filter((entry) => entry.bssid !== CURRENT.bssid);
    const data = buildChannelChartData(wifiWith(withoutCurrent));
    expect(data.points).toHaveLength(withoutCurrent.length + 1);
    const currents = data.points.filter((point) => point.isCurrent);
    expect(currents).toHaveLength(1);
    expect(currents[0]!.bssid).toBe(CURRENT.bssid);
  });

  it("6G 数据存在时出现第三个分段", () => {
    const scan = [
      ...MIXED_SCAN,
      scanEntry("campus-6g", "AA:BB:CC:DD:EE:17", "6G", 6135, 37, -70, 80),
    ];
    const data = buildChannelChartData(wifiWith(scan));
    expect(data.bands.map((band) => band.band)).toEqual(["2.4G", "5G", "6G"]);
  });

  it("band 过滤只返回指定频段的点", () => {
    const data = buildChannelChartData(wifiWith(MIXED_SCAN), { band: "5G" });
    expect(data.points).toHaveLength(3);
    expect(data.bands.map((band) => band.band)).toEqual(["5G"]);
    expect(data.points.every((point) => point.band === "5G")).toBe(true);
  });

  it("同 SSID 颜色稳定，空数据不 panic", () => {
    expect(colorForSsid("sdu_net")).toBe(colorForSsid("sdu_net"));
    expect(colorForSsid("sdu_net")).toMatch(/^hsl\(/);
    const empty = buildChannelChartData(wifiWith([], null));
    expect(empty.points).toHaveLength(0);
    expect(empty.bands).toHaveLength(0);
  });

  it("T37：边缘 AP 的 σ 被压缩到 0（跨度≈0），中间 AP 仍由带宽决定", () => {
    const data = buildChannelChartData(wifiWith(EDGE_SCAN, null));
    const edgeLeft = data.points.find((point) => point.ssid === "edge-left")!;
    const edgeRight = data.points.find((point) => point.ssid === "edge-right")!;
    const middle24 = data.points.find((point) => point.ssid === "middle-24")!;
    const middle5g = data.points.find((point) => point.ssid === "middle-5g")!;

    // 峰值恰好位于绘图区左右边界 → available_half_span = 0 → σ_eff = 0。
    expect(edgeLeft.x).toBeCloseTo(PLOT_LEFT, 5);
    expect(edgeRight.x).toBeCloseTo(PLOT_LEFT + PLOT_WIDTH, 5);
    expect(edgeLeft.span_px).toBeCloseTo(0, 5);
    expect(edgeRight.span_px).toBeCloseTo(0, 5);
    expect(edgeLeft.span_px).toBeLessThan(middle24.span_px);
    expect(edgeRight.span_px).toBeLessThan(middle5g.span_px);

    // 中间 AP 未被压缩：span = 6 * σ_bandwidth(20MHz) * px/信道。
    for (const [point, band, name] of [
      [middle24, data.bands.find((entry) => entry.band === "2.4G")!, "middle-24"] as const,
      [middle5g, data.bands.find((entry) => entry.band === "5G")!, "middle-5g"] as const,
    ]) {
      const pxPerChannel = band.width / (band.channelMax - band.channelMin);
      expect(point.span_px, name).toBeCloseTo(6 * bandwidthSigmaChannels(20) * pxPerChannel, 3);
    }
  });
});

describe("信道图渲染：钟形曲线 / 频段切换 / tooltip（T35）", () => {
  it("每个 AP 一条 path.channel-curve，峰点圆与频段标签保留", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    const container = must(document.body, '[data-partition="channel-chart"]');
    expect(container).toBe(root);
    const svg = must<SVGSVGElement>(container, "svg.channel-chart-svg");
    expect(svg.getAttribute("viewBox")).toBe("0 0 720 260");

    expect(container.querySelectorAll("path.channel-curve")).toHaveLength(7);
    // E2E 兼容：circle.channel-point 数量 = 可绘制 AP 数；当前仅一个。
    expect(container.querySelectorAll("circle.channel-point")).toHaveLength(7);
    expect(container.querySelectorAll('circle.channel-point[data-current="true"]')).toHaveLength(1);
    expect(container.querySelectorAll("circle.channel-point-current-ring")).toHaveLength(1);

    const bandLabels = [...container.querySelectorAll("text.channel-band-label")].map((node) =>
      node.getAttribute("data-band"),
    );
    expect(bandLabels).toEqual(["2.4G", "5G"]);
    // 段内稀疏刻度：2.4G 奇数信道 + 5G 含 36/48/177。
    const ticks24 = [...container.querySelectorAll('text.channel-tick[data-band="2.4G"]')].map(
      (node) => node.getAttribute("data-channel"),
    );
    expect(ticks24).toEqual(["1", "3", "5", "7", "9", "11", "13"]);
    const tick36 = must(container, 'text.channel-tick[data-band="5G"][data-channel="36"]');
    const peak36 = must(container, 'path.channel-curve[data-channel="36"]');
    expect(parseFloat(tick36.getAttribute("x")!)).toBeCloseTo(
      parseFloat(peak36.getAttribute("data-peak-x")!),
      1,
    );
    // Y 轴网格 + -100 基线。
    const gridRssi = [...container.querySelectorAll("line.channel-grid-line")].map((node) =>
      node.getAttribute("data-rssi"),
    );
    expect(gridRssi).toEqual(["-90", "-80", "-70", "-60", "-50", "-40"]);
    expect(container.querySelector('line.channel-baseline[data-rssi="-100"]')).not.toBeNull();
  });

  it("峰顶 y（data-peak-y）随 RSSI 越强越小", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    const strong = must(root, 'path.channel-curve[data-rssi="-50"]');
    const weak = must(root, 'path.channel-curve[data-rssi="-80"]');
    expect(parseFloat(strong.getAttribute("data-peak-y")!)).toBeLessThan(
      parseFloat(weak.getAttribute("data-peak-y")!),
    );
  });

  it("160MHz 曲线跨度大于 20MHz（data-span-px）", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    const wide = must(root, 'path.channel-curve[data-band="5G"][data-width-mhz="160"]');
    const narrow = must(root, 'path.channel-curve[data-band="5G"][data-width-mhz="20"]');
    expect(parseFloat(wide.getAttribute("data-span-px")!)).toBeGreaterThan(
      parseFloat(narrow.getAttribute("data-span-px")!),
    );
  });

  it("绘制顺序：RSSI 从弱到强，当前 AP 最后（最上层）", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    const paths = [...root.querySelectorAll("path.channel-curve")];
    expect(paths).toHaveLength(7);
    const rssi = paths.map((node) => Number(node.getAttribute("data-rssi")));
    const nonCurrent = rssi.slice(0, a11yCount(rssi));
    expect(nonCurrent).toEqual([...nonCurrent].sort((left, right) => left - right));
    expect(paths[paths.length - 1]!.getAttribute("data-current")).toBe("true");
  });

  it("当前 AP：path.channel-curve-current 存在且仅 1 条", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    const currents = root.querySelectorAll("path.channel-curve-current");
    expect(currents).toHaveLength(1);
    expect(currents[0]!.getAttribute("data-bssid")).toBe(CURRENT.bssid);
    expect(root.textContent).toContain("当前");
  });

  it("频段切换：点 5G 仅剩 5G 曲线，点 all 恢复全部", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    expect(root.querySelectorAll("path.channel-curve")).toHaveLength(7);

    const all5g = must<HTMLButtonElement>(root, '[data-band-toggle="5G"]');
    all5g.click();
    const fiveG = [...root.querySelectorAll("path.channel-curve")];
    expect(fiveG).toHaveLength(3);
    expect(fiveG.every((node) => node.getAttribute("data-band") === "5G")).toBe(true);
    expect(all5g.getAttribute("aria-pressed")).toBe("true");

    const all = must<HTMLButtonElement>(root, '[data-band-toggle="all"]');
    all.click();
    expect(root.querySelectorAll("path.channel-curve")).toHaveLength(7);
    expect(must(root, "text.channel-band-label").getAttribute("data-band")).toBe("2.4G");

    // 无 6G 数据时不显示 6G 切换按钮。
    expect(root.querySelector('[data-band-toggle="6G"]')).toBeNull();
  });

  it("tooltip（title）包含 SSID / 信道 / RSSI / 带宽", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    const titles = [...root.querySelectorAll("path.channel-curve title")].map(
      (node) => node.textContent ?? "",
    );
    expect(titles).toHaveLength(7);
    const currentTitle = titles.find((text) => text.includes("sdu_net"));
    expect(currentTitle).toBeDefined();
    expect(currentTitle).toContain("信道 149");
    expect(currentTitle).toContain("-55 dBm");
    expect(currentTitle).toContain("带宽 80 MHz");
    const wideTitle = titles.find((text) => text.includes("campus-160"));
    expect(wideTitle).toContain("带宽 160 MHz");
  });

  it("空 scan → 占位文案，不渲染曲线；保留 E2E 选择器", () => {
    const root = renderChart(wifiWith([], null));
    expect(root.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(root.querySelector(".channel-chart-empty")).not.toBeNull();
    expect(root.querySelector("svg")).toBeNull();
    expect(root.querySelectorAll("path.channel-curve")).toHaveLength(0);
  });

  it("权限被拒（denied）与无网卡（no_hardware）→ 占位文案", () => {
    const denied = renderChart(wifiWith([], null, "denied"));
    expect(denied.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(denied.querySelector("svg")).toBeNull();
    document.body.replaceChildren();
    const noHardware = renderChart(wifiWith([], null, "no_hardware"));
    expect(noHardware.textContent).toContain(CHANNEL_CHART_EMPTY);
    expect(noHardware.querySelector("svg")).toBeNull();
  });

  it("T36：曲线组被绘图区 clipPath 裁剪（fill + stroke）", () => {
    const root = renderChart(wifiWith(MIXED_SCAN));
    const clipPath = must<SVGClipPathElement>(root, "svg.channel-chart-svg defs clipPath");
    const clipId = clipPath.getAttribute("id") ?? "";
    expect(clipId.length).toBeGreaterThan(0);
    const rect = must<SVGRectElement>(clipPath, "rect");
    expect(Number(rect.getAttribute("x"))).toBe(PLOT_LEFT);
    expect(Number(rect.getAttribute("y"))).toBe(PLOT_TOP);
    expect(Number(rect.getAttribute("width"))).toBe(PLOT_WIDTH);
    expect(Number(rect.getAttribute("height"))).toBe(PLOT_HEIGHT);

    // 曲线组（path.channel-curve 的父 g）引用该 clipPath。
    const group = must(root, "g.channel-curves");
    expect(group.getAttribute("clip-path")).toBe("url(#" + clipId + ")");

    // 边缘信道的曲线尾部本会画到绘图区外（峰 x 贴近边界），由 clipPath 兜底裁剪。
    const leftEdge = must(root, 'path.channel-curve[data-bssid="AA:BB:CC:DD:EE:11"]');
    expect(Number(leftEdge.getAttribute("data-peak-x"))).toBe(PLOT_LEFT);
  });

  it("T36：最左/最右信道峰顶标签 x 被 clamp 在绘图区内", () => {
    const edgeScan = [
      scanEntry("left-ap", "AA:BB:CC:DD:EE:21", "2.4G", 2412, 1, -70, 20),
      scanEntry("right-ap", "AA:BB:CC:DD:EE:22", "5G", 5825, 177, -70, 20),
    ];
    const root = renderChart(wifiWith(edgeScan, null));
    const labels = [...root.querySelectorAll("text.channel-curve-label")];
    expect(labels).toHaveLength(2);
    for (const label of labels) {
      const x = Number(label.getAttribute("x"));
      expect(x).toBeGreaterThanOrEqual(PLOT_LEFT + LABEL_TEXT_MARGIN);
      expect(x).toBeLessThanOrEqual(PLOT_LEFT + PLOT_WIDTH - LABEL_TEXT_MARGIN);
    }
    const left = must(root, 'text.channel-curve-label[data-bssid="AA:BB:CC:DD:EE:21"]');
    expect(Number(left.getAttribute("x"))).toBe(PLOT_LEFT + LABEL_TEXT_MARGIN);
    const right = must(root, 'text.channel-curve-label[data-bssid="AA:BB:CC:DD:EE:22"]');
    expect(Number(right.getAttribute("x"))).toBe(PLOT_LEFT + PLOT_WIDTH - LABEL_TEXT_MARGIN);
  });

  it("T36：同页多个图表 clipPath id 唯一", () => {
    const first = renderChart(wifiWith(MIXED_SCAN));
    const second = renderChart(wifiWith(MIXED_SCAN));
    const firstId = must<SVGClipPathElement>(first, "defs clipPath").getAttribute("id");
    const secondId = must<SVGClipPathElement>(second, "defs clipPath").getAttribute("id");
    expect(firstId).toBeTruthy();
    expect(secondId).toBeTruthy();
    expect(firstId).not.toBe(secondId);
  });

  it("T37：曲线采样点 x 全部在绘图区内，边缘曲线跨度≈0（压缩而非裁剪）", () => {
    const root = renderChart(wifiWith(EDGE_SCAN, null));
    const plotRight = PLOT_LEFT + PLOT_WIDTH;
    const paths = [...root.querySelectorAll("path.channel-curve")];
    expect(paths).toHaveLength(4);
    for (const path of paths) {
      const coords = (path.getAttribute("d") ?? "").match(/-?\d+(?:\.\d+)?/g)?.map(Number) ?? [];
      expect(coords.length).toBeGreaterThan(10);
      const xs = coords.filter((_, index) => index % 2 === 0);
      for (const x of xs) {
        expect(x).toBeGreaterThanOrEqual(PLOT_LEFT - 0.01);
        expect(x).toBeLessThanOrEqual(plotRight + 0.01);
      }
    }
    const span = (bssid: string): number =>
      Number(
        must(root, 'path.channel-curve[data-bssid="' + bssid + '"]').getAttribute("data-span-px"),
      );
    // 峰点在左右边界 → σ_eff=0（压成竖线），同带宽中间 AP 保持正常跨度。
    expect(span("AA:BB:CC:DD:EE:31")).toBeCloseTo(0, 5);
    expect(span("AA:BB:CC:DD:EE:34")).toBeCloseTo(0, 5);
    expect(span("AA:BB:CC:DD:EE:32")).toBeGreaterThan(50);
    expect(span("AA:BB:CC:DD:EE:33")).toBeGreaterThan(0);
  });
});

/** 非当前 AP 数量（最后一个曲线是当前 AP）。 */
function a11yCount(rssi: readonly number[]): number {
  return rssi.length - 1;
}
