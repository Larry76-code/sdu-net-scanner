import type { WifiBand, WifiCurrentAp, WifiInfo, WifiScanEntry } from "../ipc";
import { el } from "./dom";

/**
 * 结果页 WiFi 信道分布图（T34）。
 *
 * 纯 SVG（无图表依赖）：横轴按 2.4G / 5G / 6G 分段排布信道，纵轴为 RSSI
 * （-100 dBm 底 ~ -30 dBm 顶，越强越高）；当前 AP 高亮并带「当前」标签。
 * 数据转换由纯函数 buildChannelChartData 完成，渲染函数只做 DOM 组装，
 * 便于 jsdom 单测与 E2E 通过 data-* 定位。
 */

/** SVG viewBox 宽（CSS 负责自适应卡片宽度）。 */
export const CHART_WIDTH = 720;
/** SVG viewBox 高。 */
export const CHART_HEIGHT = 260;

const PLOT_LEFT = 46;
const PLOT_RIGHT = 16;
const PLOT_TOP = 20;
const PLOT_BOTTOM = 42;
/** 不同频段之间的视觉分隔（px）。 */
const BAND_GAP = 18;
/** RSSI 绘图范围（dBm）。 */
export const RSSI_MIN = -100;
export const RSSI_MAX = -30;
/** Y 轴网格线（dBm）。 */
export const RSSI_GRID_LINES: readonly number[] = [-90, -80, -70, -60, -50, -40];

const BAND_ORDER: readonly WifiBand[] = ["2.4G", "5G", "6G"];
/** 各频段信道号范围（段内线性排布依据）。 */
const BAND_CHANNEL_RANGE: Readonly<Record<WifiBand, readonly [number, number]>> = {
  "2.4G": [1, 14],
  "5G": [36, 177],
  "6G": [1, 233],
};
/** 同一信道多个 AP 的水平错位（±3px 内交替）。 */
const SAME_CHANNEL_OFFSETS: readonly number[] = [0, 3, -3, 2, -2, 1, -1];

const SVG_NS = "http://www.w3.org/2000/svg";

/** 一个 AP 的绘图点。 */
export interface ChannelChartPoint {
  readonly ssid: string;
  readonly bssid: string;
  readonly channel: number;
  readonly band: WifiBand;
  readonly rssi_dbm: number;
  readonly isCurrent: boolean;
  /** SVG 坐标（viewBox 坐标系）。 */
  readonly x: number;
  readonly y: number;
}

/** 一个频段分段（X 轴区间）。 */
export interface ChannelChartBand {
  readonly band: WifiBand;
  /** 分段左边界（含）。 */
  readonly left: number;
  /** 分段宽度。 */
  readonly width: number;
  readonly channelMin: number;
  readonly channelMax: number;
}

/** 绘图数据（纯函数输出）。 */
export interface ChannelChartData {
  readonly points: readonly ChannelChartPoint[];
  readonly bands: readonly ChannelChartBand[];
  readonly plotLeft: number;
  readonly plotTop: number;
  readonly plotWidth: number;
  readonly plotHeight: number;
}

/** 频率（MHz）→ 频段；未知频率按 2.4G 兜底（仅影响视觉分组）。 */
function frequencyToBand(frequencyMhz: number): WifiBand {
  if (frequencyMhz >= 5925) {
    return "6G";
  }
  if (frequencyMhz >= 2500) {
    return "5G";
  }
  return "2.4G";
}

/** 规范化频段（运行时数据可能是未知字符串，按频率兜底）。 */
function normalizeBand(band: string, frequencyMhz: number): WifiBand {
  if (band === "2.4G" || band === "5G" || band === "6G") {
    return band;
  }
  return frequencyToBand(frequencyMhz);
}

/** 当前 AP → 扫描条目形状（current 不在 scan 列表时补入）。 */
function currentAsEntry(current: WifiCurrentAp): WifiScanEntry {
  return {
    ssid: current.ssid,
    bssid: current.bssid,
    rssi_dbm: current.rssi_dbm,
    frequency_mhz: current.frequency_mhz,
    band: frequencyToBand(current.frequency_mhz),
    channel: current.channel,
    width_mhz: current.width_mhz,
    standard: current.standard,
    security: current.security,
    hidden: current.ssid.length === 0,
  };
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

/**
 * 把 wifi 分区转成绘图数据（T34 纯函数）：
 *
 * - 分组：2.4G（1–14）/ 5G（36–177）/ 6G（1–233，仅有数据时出现）；
 * - X：段内按信道号线性排布，段间留 BAND_GAP 分隔；段宽按信道范围占比分配；
 * - Y：RSSI 线性映射，-100 在底部、-30 在顶部；
 * - 同信道多 AP 做 ±3px 交替水平错位；
 * - current AP 不在列表时补入，并按 BSSID（大小写不敏感）标记 isCurrent。
 */
export function buildChannelChartData(wifi: WifiInfo): ChannelChartData {
  const currentBssid = wifi.current?.bssid?.trim().toLowerCase() ?? "";
  const entries: WifiScanEntry[] = [...wifi.scan];
  const hasCurrent = entries.some((entry) => entry.bssid.trim().toLowerCase() === currentBssid);
  if (wifi.current !== null && currentBssid.length > 0 && !hasCurrent) {
    entries.push(currentAsEntry(wifi.current));
  }

  const plotWidth = CHART_WIDTH - PLOT_LEFT - PLOT_RIGHT;
  const plotHeight = CHART_HEIGHT - PLOT_TOP - PLOT_BOTTOM;

  const grouped = new Map<WifiBand, WifiScanEntry[]>();
  for (const band of BAND_ORDER) {
    grouped.set(band, []);
  }
  for (const entry of entries) {
    const band = normalizeBand(entry.band, entry.frequency_mhz);
    grouped.get(band)?.push(entry);
  }
  const presentBands = BAND_ORDER.filter((band) => (grouped.get(band)?.length ?? 0) > 0);

  const segments = presentBands.map((band) => {
    const [channelMin, channelMax] = BAND_CHANNEL_RANGE[band];
    return { band, channelMin, channelMax, span: Math.max(1, channelMax - channelMin) };
  });
  const totalSpan = segments.reduce((sum, segment) => sum + segment.span, 0);
  const available = plotWidth - BAND_GAP * Math.max(0, segments.length - 1);

  const points: ChannelChartPoint[] = [];
  const bands: ChannelChartBand[] = [];
  const channelUseCount = new Map<string, number>();
  let left = PLOT_LEFT;
  for (const segment of segments) {
    const width = (available * segment.span) / totalSpan;
    bands.push({
      band: segment.band,
      left,
      width,
      channelMin: segment.channelMin,
      channelMax: segment.channelMax,
    });
    const channelSpan = segment.channelMax - segment.channelMin;
    for (const entry of grouped.get(segment.band) ?? []) {
      const channel = clamp(
        Number.isFinite(entry.channel) ? entry.channel : segment.channelMin,
        segment.channelMin,
        segment.channelMax,
      );
      const ratio = channelSpan === 0 ? 0 : (channel - segment.channelMin) / channelSpan;
      const baseX = left + ratio * width;
      const key = segment.band + ":" + String(channel);
      const index = channelUseCount.get(key) ?? 0;
      channelUseCount.set(key, index + 1);
      const offset = SAME_CHANNEL_OFFSETS[index % SAME_CHANNEL_OFFSETS.length] ?? 0;
      const rssi = clamp(
        Number.isFinite(entry.rssi_dbm) ? entry.rssi_dbm : RSSI_MIN,
        RSSI_MIN,
        RSSI_MAX,
      );
      const y = PLOT_TOP + plotHeight * (1 - (rssi - RSSI_MIN) / (RSSI_MAX - RSSI_MIN));
      points.push({
        ssid: entry.ssid,
        bssid: entry.bssid,
        channel,
        band: segment.band,
        rssi_dbm: rssi,
        isCurrent: currentBssid.length > 0 && entry.bssid.trim().toLowerCase() === currentBssid,
        x: baseX + offset,
        y,
      });
    }
    left += width + BAND_GAP;
  }

  return { points, bands, plotLeft: PLOT_LEFT, plotTop: PLOT_TOP, plotWidth, plotHeight };
}

function svgElement<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Readonly<Record<string, string | number>> = {},
  children: readonly (Node | string)[] = [],
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [name, value] of Object.entries(attrs)) {
    node.setAttribute(name, String(value));
  }
  node.append(...children);
  return node;
}

function yForRssi(data: ChannelChartData, rssi: number): number {
  const ratio = (clamp(rssi, RSSI_MIN, RSSI_MAX) - RSSI_MIN) / (RSSI_MAX - RSSI_MIN);
  return data.plotTop + data.plotHeight * (1 - ratio);
}

function xForChannel(band: ChannelChartBand, channel: number): number {
  const span = band.channelMax - band.channelMin;
  const ratio = span === 0 ? 0 : (channel - band.channelMin) / span;
  return band.left + ratio * band.width;
}

/** SVG 主体（网格 / 分段 / 点 / tooltip / 当前 AP 高亮）。 */
function renderChartSvg(data: ChannelChartData): SVGSVGElement {
  const svg = svgElement("svg", {
    class: "channel-chart-svg",
    viewBox: "0 0 " + String(CHART_WIDTH) + " " + String(CHART_HEIGHT),
    role: "img",
    "aria-label": "WiFi 信道分布图",
    preserveAspectRatio: "xMidYMid meet",
  });

  // Y 轴：-90 ~ -40 dBm 网格线 + 标签。
  const grid = svgElement("g", { class: "channel-grid" });
  for (const rssi of RSSI_GRID_LINES) {
    const y = yForRssi(data, rssi);
    grid.append(
      svgElement("line", {
        class: "channel-grid-line",
        "data-rssi": String(rssi),
        x1: data.plotLeft,
        y1: y,
        x2: data.plotLeft + data.plotWidth,
        y2: y,
      }),
      svgElement(
        "text",
        {
          class: "channel-axis-label",
          x: data.plotLeft - 8,
          y: y + 4,
          "text-anchor": "end",
        },
        [String(rssi)],
      ),
    );
  }
  svg.append(grid);

  // X 轴：频段分段 + 分隔线 + 频段名 + 首尾信道刻度。
  const bandGroup = svgElement("g", { class: "channel-bands" });
  data.bands.forEach((band, index) => {
    if (index > 0) {
      bandGroup.append(
        svgElement("line", {
          class: "channel-band-divider",
          "data-after-band": data.bands[index - 1]?.band ?? "",
          x1: band.left - BAND_GAP / 2,
          y1: data.plotTop,
          x2: band.left - BAND_GAP / 2,
          y2: data.plotTop + data.plotHeight,
        }),
      );
    }
    bandGroup.append(
      svgElement(
        "text",
        {
          class: "channel-band-label",
          "data-band": band.band,
          x: band.left + band.width / 2,
          y: data.plotTop - 6,
          "text-anchor": "middle",
        },
        [band.band],
      ),
      svgElement(
        "text",
        {
          class: "channel-tick",
          x: band.left,
          y: data.plotTop + data.plotHeight + 16,
          "text-anchor": "start",
        },
        [String(band.channelMin)],
      ),
      svgElement(
        "text",
        {
          class: "channel-tick",
          x: band.left + band.width,
          y: data.plotTop + data.plotHeight + 16,
          "text-anchor": "end",
        },
        [String(band.channelMax)],
      ),
    );
  });
  svg.append(
    svgElement(
      "text",
      {
        class: "channel-tick-title",
        x: data.plotLeft,
        y: CHART_HEIGHT - 8,
        "text-anchor": "start",
      },
      ["信道"],
    ),
  );
  svg.append(bandGroup);

  // 点 + tooltip（title 即悬停提示）+ 当前 AP 高亮/标签。
  const pointGroup = svgElement("g", { class: "channel-points" });
  for (const point of data.points) {
    if (point.isCurrent) {
      pointGroup.append(
        svgElement("circle", {
          class: "channel-point-current-ring",
          "data-bssid": point.bssid,
          cx: point.x,
          cy: point.y,
          r: 9,
        }),
      );
    }
    const dot = svgElement(
      "circle",
      {
        class: point.isCurrent ? "channel-point channel-point-active" : "channel-point",
        "data-bssid": point.bssid,
        "data-band": point.band,
        "data-channel": String(point.channel),
        "data-current": point.isCurrent ? "true" : "false",
        "data-rssi": String(point.rssi_dbm),
        cx: point.x,
        cy: point.y,
        r: 5,
      },
      [
        svgElement("title", {}, [
          point.ssid +
            "（" +
            point.bssid +
            "）｜信道 " +
            String(point.channel) +
            "（" +
            point.band +
            "）｜" +
            String(point.rssi_dbm) +
            " dBm",
        ]),
      ],
    );
    pointGroup.append(dot);
    if (point.isCurrent) {
      pointGroup.append(
        svgElement(
          "text",
          {
            class: "channel-current-label",
            x: point.x,
            y: point.y - 14,
            "text-anchor": "middle",
          },
          ["当前"],
        ),
      );
      if (point.ssid.length > 0) {
        pointGroup.append(
          svgElement(
            "text",
            {
              class: "channel-ssid-label",
              x: point.x,
              y: point.y - 27,
              "text-anchor": "middle",
            },
            [point.ssid],
          ),
        );
      }
    }
  }
  svg.append(pointGroup);
  return svg;
}

/** 图例（当前 AP / 其他 AP / 频段分界）。 */
function renderLegend(): HTMLElement {
  return el("div", { className: "channel-chart-legend" }, [
    el("span", { className: "channel-legend-item channel-legend-current", text: "● 当前 AP" }),
    el("span", { className: "channel-legend-item channel-legend-other", text: "● 其他 AP" }),
    el("span", { className: "channel-legend-item channel-legend-divider", text: "┆ 频段分界" }),
  ]);
}

/** 无扫描数据/权限被拒时的占位说明。 */
export const CHANNEL_CHART_EMPTY = "无可用扫描数据（权限被拒或未扫描到 AP）";

/**
 * 渲染信道分布图（返回可挂到 WiFi 卡片的容器）。
 *
 * - scan_status 非 ok 或没有任何可绘制点：显示占位说明（不渲染空白 SVG）；
 * - 否则渲染 SVG + 图例；容器带 data-partition="channel-chart" 便于 E2E 定位。
 */
export function renderChannelChart(wifi: WifiInfo): HTMLElement {
  const container = el("div", {
    className: "channel-chart",
    dataset: { partition: "channel-chart" },
  });
  if (wifi.scan_status !== "ok") {
    container.append(
      el("p", { className: "muted channel-chart-empty", text: CHANNEL_CHART_EMPTY }),
    );
    return container;
  }
  const data = buildChannelChartData(wifi);
  if (data.points.length === 0) {
    container.append(
      el("p", { className: "muted channel-chart-empty", text: CHANNEL_CHART_EMPTY }),
    );
    return container;
  }
  container.append(renderChartSvg(data), renderLegend());
  return container;
}

/** 供测试/调试使用：给定频率的频段与信道 X 坐标。 */
export { frequencyToBand, xForChannel };
