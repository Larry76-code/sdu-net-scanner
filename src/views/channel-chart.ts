import type { WifiBand, WifiCurrentAp, WifiInfo, WifiScanEntry } from "../ipc";
import { el } from "./dom";

/**
 * 结果页 WiFi 信道分布图（T35：每个 AP 一条钟形曲线）。
 *
 * 纯 SVG（无图表依赖）：横轴按 2.4G / 5G / 6G 分段、段内按信道线性排布并做
 * 稀疏刻度；纵轴为 RSSI（-100 dBm 底 ~ -30 dBm 顶）。每个 AP 画一条高斯钟形
 * 曲线（峰顶 = 该 AP RSSI，宽度由带宽映射），半透明填充 + 描边，峰顶标注 SSID；
 * 顶部工具条可按频段切换（默认全部）。数据转换由纯函数 buildChannelChartData
 * 完成，便于 jsdom 单测与 E2E 通过 data-* 定位。
 */

/** SVG viewBox 宽（CSS 负责自适应卡片宽度）。 */
export const CHART_WIDTH = 720;
/** SVG viewBox 高。 */
export const CHART_HEIGHT = 260;

/** 绘图区边界（曲线裁剪边界 / 标签 clamp 依据；测试可断言）。 */
export const PLOT_LEFT = 46;
const PLOT_RIGHT = 16;
export const PLOT_TOP = 20;
const PLOT_BOTTOM = 42;
/** 绘图区宽高（由 viewBox 与边距推导）。 */
export const PLOT_WIDTH = CHART_WIDTH - PLOT_LEFT - PLOT_RIGHT;
export const PLOT_HEIGHT = CHART_HEIGHT - PLOT_TOP - PLOT_BOTTOM;
/** 峰顶标签 x 方向安全边距：避免压住 Y 轴刻度或超出右边界。 */
export const LABEL_TEXT_MARGIN = 24;
/** 不同频段之间的视觉分隔（px）。 */
const BAND_GAP = 18;
/** RSSI 绘图范围（dBm）。 */
export const RSSI_MIN = -100;
export const RSSI_MAX = -30;
/** Y 轴网格线（dBm，-100 为底基线）。 */
export const RSSI_GRID_LINES: readonly number[] = [-90, -80, -70, -60, -50, -40];
/** 钟形曲线采样点数量（多段折线近似高斯）。 */
export const CURVE_SAMPLES = 41;
/** 曲线横向取 ±3σ（两端收敛到基线）。 */
export const CURVE_SIGMA_SPAN = 3;

const BAND_ORDER: readonly WifiBand[] = ["2.4G", "5G", "6G"];
/** 各频段信道号范围（段内线性排布依据）。 */
const BAND_CHANNEL_RANGE: Readonly<Record<WifiBand, readonly [number, number]>> = {
  "2.4G": [1, 14],
  "5G": [36, 177],
  "6G": [1, 233],
};
/** 段内稀疏信道刻度（参考 ref.jpg：2.4G 奇数信道；5G/6G 均匀取点）。 */
const BAND_TICKS: Readonly<Record<WifiBand, readonly number[]>> = {
  "2.4G": [1, 3, 5, 7, 9, 11, 13],
  "5G": [36, 48, 64, 100, 116, 132, 149, 161, 177],
  "6G": [1, 33, 65, 97, 129, 161, 193, 225],
};
/** 带宽（MHz）→ 高斯标准差（信道数）：20≈1.5 / 40≈2.5 / 80≈4 / 160≈7 / 320≈12。 */
const BANDWIDTH_SIGMA_CHANNELS: Readonly<Record<number, number>> = {
  20: 1.5,
  40: 2.5,
  80: 4,
  160: 7,
  320: 12,
};
/** 未知带宽的兜底标准差（信道数）。 */
const UNKNOWN_BANDWIDTH_SIGMA = 2.0;

const SVG_NS = "http://www.w3.org/2000/svg";

/** 同页可能渲染多个图表：clipPath id 用实例计数器保证唯一（T36）。 */
let chartClipSequence = 0;

/** 频段过滤：all 表示全部频段。 */
export type ChannelChartBandFilter = "all" | WifiBand;

/** buildChannelChartData 选项。 */
export interface ChannelChartBuildOptions {
  /** 只绘制某频段（默认 all）。 */
  readonly band?: ChannelChartBandFilter;
}

/** 一个 AP 的绘图数据（峰顶坐标 + 带宽/颜色 + 曲线跨度）。 */
export interface ChannelChartPoint {
  readonly ssid: string;
  readonly bssid: string;
  readonly channel: number;
  readonly band: WifiBand;
  readonly rssi_dbm: number;
  /** 带宽（MHz）；未知为 0。 */
  readonly width_mhz: number;
  readonly isCurrent: boolean;
  /** 峰顶 x（viewBox 坐标）。 */
  readonly x: number;
  /** 峰顶 y（viewBox 坐标，越强越小）。 */
  readonly y: number;
  /** 高斯标准差（px）。 */
  readonly sigma_px: number;
  /** 曲线水平跨度 6σ（px），用于断言「带宽越宽曲线越宽」。 */
  readonly span_px: number;
  /** 稳定颜色（按 SSID 生成）。 */
  readonly color: string;
}

/** 频段分段（X 轴区间 + 稀疏刻度）。 */
export interface ChannelChartBand {
  readonly band: WifiBand;
  /** 分段左边界（含）。 */
  readonly left: number;
  /** 分段宽度。 */
  readonly width: number;
  readonly channelMin: number;
  readonly channelMax: number;
  /** 段内稀疏信道刻度。 */
  readonly ticks: readonly number[];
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
 * 稳定颜色：按 SSID 生成固定色相（同 SSID 同色，跨渲染不变）。
 *
 * 返回 hsl() 字符串，直接用于 SVG fill/stroke 属性。
 */
export function colorForSsid(ssid: string): string {
  let hash = 0;
  for (const character of ssid) {
    hash = (hash * 31 + (character.codePointAt(0) ?? 0)) % 360;
  }
  return "hsl(" + String(Math.abs(hash) % 360) + " 72% 60%)";
}

/** 带宽（MHz）→ 高斯标准差（信道数）。 */
export function bandwidthSigmaChannels(widthMhz: number): number {
  return BANDWIDTH_SIGMA_CHANNELS[widthMhz] ?? UNKNOWN_BANDWIDTH_SIGMA;
}

function widthMhzOf(entry: WifiScanEntry): number {
  return Number.isFinite(entry.width_mhz) && entry.width_mhz > 0 ? entry.width_mhz : 0;
}

/**
 * 把 wifi 分区转成绘图数据（T35 纯函数）：
 *
 * - 分组：2.4G（1–14）/ 5G（36–177）/ 6G（1–233，仅有数据时出现）；
 * - X：段内按信道号线性排布，段间留 BAND_GAP 分隔；各段等宽便于阅读；
 * - Y：RSSI 线性映射，-100 在底部、-30 在顶部；
 * - 曲线宽度：高斯标准差按带宽映射（20/40/80/160/320MHz → 1.5/2.5/4/7/12 信道）；
 * - current AP 不在列表时补入，并按 BSSID（大小写不敏感）标记 isCurrent。
 */
export function buildChannelChartData(
  wifi: WifiInfo,
  options: ChannelChartBuildOptions = {},
): ChannelChartData {
  const filter = options.band ?? "all";
  const currentBssid = wifi.current?.bssid?.trim().toLowerCase() ?? "";
  const entries: WifiScanEntry[] = [...wifi.scan];
  const hasCurrent = entries.some((entry) => entry.bssid.trim().toLowerCase() === currentBssid);
  if (wifi.current !== null && currentBssid.length > 0 && !hasCurrent) {
    entries.push(currentAsEntry(wifi.current));
  }

  const plotWidth = PLOT_WIDTH;
  const plotHeight = PLOT_HEIGHT;

  const grouped = new Map<WifiBand, WifiScanEntry[]>();
  for (const band of BAND_ORDER) {
    grouped.set(band, []);
  }
  for (const entry of entries) {
    const band = normalizeBand(entry.band, entry.frequency_mhz);
    if (filter !== "all" && band !== filter) {
      continue;
    }
    grouped.get(band)?.push(entry);
  }
  const presentBands = BAND_ORDER.filter(
    (band) => (grouped.get(band)?.length ?? 0) > 0 && (filter === "all" || band === filter),
  );

  const segments = presentBands.map((band) => {
    const [channelMin, channelMax] = BAND_CHANNEL_RANGE[band];
    return { band, channelMin, channelMax };
  });
  const available = plotWidth - BAND_GAP * Math.max(0, segments.length - 1);
  const segmentWidth = segments.length > 0 ? available / segments.length : 0;

  const points: ChannelChartPoint[] = [];
  const bands: ChannelChartBand[] = [];
  segments.forEach((segment, index) => {
    const left = PLOT_LEFT + index * (segmentWidth + BAND_GAP);
    bands.push({
      band: segment.band,
      left,
      width: segmentWidth,
      channelMin: segment.channelMin,
      channelMax: segment.channelMax,
      ticks: BAND_TICKS[segment.band],
    });
    const channelSpan = segment.channelMax - segment.channelMin;
    const pxPerChannel = channelSpan > 0 ? segmentWidth / channelSpan : 0;
    for (const entry of grouped.get(segment.band) ?? []) {
      const channel = clamp(
        Number.isFinite(entry.channel) ? entry.channel : segment.channelMin,
        segment.channelMin,
        segment.channelMax,
      );
      const ratio = channelSpan === 0 ? 0 : (channel - segment.channelMin) / channelSpan;
      const x = left + ratio * segmentWidth;
      const rssi = clamp(
        Number.isFinite(entry.rssi_dbm) ? entry.rssi_dbm : RSSI_MIN,
        RSSI_MIN,
        RSSI_MAX,
      );
      const y = PLOT_TOP + plotHeight * (1 - (rssi - RSSI_MIN) / (RSSI_MAX - RSSI_MIN));
      const widthMhz = widthMhzOf(entry);
      const sigmaChannels = bandwidthSigmaChannels(widthMhz);
      const sigmaPxByBandwidth = Math.max(1, sigmaChannels * pxPerChannel);
      // T37：有效 σ 由「带宽」与「不超出绘图区边界」共同决定（曲线按 ±3σ 画到基线）：
      // sigma_eff = min(sigma_bandwidth, available_half_span / 3)。靠边的 AP 被横向压缩，
      // 峰顶点恰在边界时 σ→0（压成接近竖线的尖峰），中间 AP 保持带宽宽度。
      const availableHalfSpan = Math.max(0, Math.min(x - PLOT_LEFT, PLOT_LEFT + plotWidth - x));
      const sigmaPx = Math.min(sigmaPxByBandwidth, availableHalfSpan / CURVE_SIGMA_SPAN);
      points.push({
        ssid: entry.ssid,
        bssid: entry.bssid,
        channel,
        band: segment.band,
        rssi_dbm: rssi,
        width_mhz: widthMhz,
        isCurrent: currentBssid.length > 0 && entry.bssid.trim().toLowerCase() === currentBssid,
        x,
        y,
        sigma_px: sigmaPx,
        span_px: sigmaPx * CURVE_SIGMA_SPAN * 2,
        color: colorForSsid(entry.ssid),
      });
    }
  });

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

function round(value: number): string {
  return String(Math.round(value * 100) / 100);
}

function yForRssi(data: ChannelChartData, rssi: number): number {
  const ratio = (clamp(rssi, RSSI_MIN, RSSI_MAX) - RSSI_MIN) / (RSSI_MAX - RSSI_MIN);
  return data.plotTop + data.plotHeight * (1 - ratio);
}

/** 信道 → X（段内线性；供测试/调试断言）。 */
function xForChannel(band: ChannelChartBand, channel: number): number {
  const span = band.channelMax - band.channelMin;
  const ratio = span === 0 ? 0 : (channel - band.channelMin) / span;
  return band.left + ratio * band.width;
}

/** 高斯钟形曲线路径（多段折线，峰顶 = AP RSSI，两端收敛到 -100 基线）。 */
export function gaussianCurvePath(point: ChannelChartPoint, plotHeight: number): string {
  const baseline = PLOT_TOP + plotHeight;
  const parts: string[] = [
    "M",
    round(point.x - CURVE_SIGMA_SPAN * point.sigma_px),
    round(baseline),
  ];
  for (let index = 0; index < CURVE_SAMPLES; index += 1) {
    const t = -CURVE_SIGMA_SPAN + (2 * CURVE_SIGMA_SPAN * index) / (CURVE_SAMPLES - 1);
    const x = point.x + t * point.sigma_px;
    const amplitude = (baseline - point.y) * Math.exp(-0.5 * t * t);
    parts.push("L", round(x), round(baseline - amplitude));
  }
  parts.push("L", round(point.x + CURVE_SIGMA_SPAN * point.sigma_px), round(baseline));
  return parts.join(" ");
}

/** 曲线绘制顺序：RSSI 弱的先画（强信号在顶层），当前 AP 最后画（最上层）。 */
function orderedPoints(points: readonly ChannelChartPoint[]): ChannelChartPoint[] {
  return [...points].sort((left, right) => {
    if (left.isCurrent !== right.isCurrent) {
      return left.isCurrent ? 1 : -1;
    }
    return left.rssi_dbm - right.rssi_dbm;
  });
}

/** tooltip 文本：SSID（BSSID）｜信道 N（band）｜RSSI dBm｜带宽。 */
export function curveTooltip(point: ChannelChartPoint): string {
  const bandwidth = point.width_mhz > 0 ? String(point.width_mhz) + " MHz" : "未知";
  return (
    point.ssid +
    "（" +
    point.bssid +
    "）｜信道 " +
    String(point.channel) +
    "（" +
    point.band +
    "）｜" +
    String(point.rssi_dbm) +
    " dBm｜带宽 " +
    bandwidth
  );
}

/** SVG 主体（网格 / 分段 / 钟形曲线 / 峰顶标签 / 当前 AP 高亮）。 */
function renderChartSvg(data: ChannelChartData): SVGSVGElement {
  const svg = svgElement("svg", {
    class: "channel-chart-svg",
    viewBox: "0 0 " + String(CHART_WIDTH) + " " + String(CHART_HEIGHT),
    role: "img",
    "aria-label": "WiFi 信道分布图",
    preserveAspectRatio: "xMidYMid meet",
  });

  // T36：曲线（fill + stroke）裁剪在绘图区内，避免边缘信道的钟形尾部压住坐标轴/刻度。
  chartClipSequence += 1;
  const clipId = "channel-chart-clip-" + String(chartClipSequence);
  svg.append(
    svgElement("defs", {}, [
      svgElement("clipPath", { id: clipId }, [
        svgElement("rect", {
          x: PLOT_LEFT,
          y: PLOT_TOP,
          width: PLOT_WIDTH,
          height: PLOT_HEIGHT,
        }),
      ]),
    ]),
  );

  // Y 轴：-90 ~ -40 dBm 网格线 + 标签；-100 为底基线。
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
  const baselineY = data.plotTop + data.plotHeight;
  grid.append(
    svgElement("line", {
      class: "channel-baseline",
      "data-rssi": String(RSSI_MIN),
      x1: data.plotLeft,
      y1: baselineY,
      x2: data.plotLeft + data.plotWidth,
      y2: baselineY,
    }),
    svgElement(
      "text",
      {
        class: "channel-axis-label",
        x: data.plotLeft - 8,
        y: baselineY + 4,
        "text-anchor": "end",
      },
      [String(RSSI_MIN)],
    ),
  );
  svg.append(grid);

  // X 轴：频段分段 + 稀疏刻度 + 段间分隔线/省略号。
  const bandGroup = svgElement("g", { class: "channel-bands" });
  const tickY = data.plotTop + data.plotHeight + 16;
  data.bands.forEach((band, index) => {
    if (index > 0) {
      bandGroup.append(
        svgElement("line", {
          class: "channel-band-divider",
          "data-after-band": data.bands[index - 1]?.band ?? "",
          x1: band.left - BAND_GAP / 2,
          y1: data.plotTop,
          x2: band.left - BAND_GAP / 2,
          y2: baselineY,
        }),
        svgElement(
          "text",
          {
            class: "channel-band-ellipsis",
            "data-after-band": data.bands[index - 1]?.band ?? "",
            x: band.left - BAND_GAP / 2,
            y: tickY,
            "text-anchor": "middle",
          },
          ["…"],
        ),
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
    );
    for (const tick of band.ticks) {
      if (tick < band.channelMin || tick > band.channelMax) {
        continue;
      }
      bandGroup.append(
        svgElement(
          "text",
          {
            class: "channel-tick",
            "data-band": band.band,
            "data-channel": String(tick),
            x: xForChannel(band, tick),
            y: tickY,
            "text-anchor": "middle",
          },
          [String(tick)],
        ),
      );
    }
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

  // 钟形曲线（弱→强、当前最后）+ 峰顶 SSID 标签 + 当前高亮。
  const curveGroup = svgElement("g", {
    class: "channel-curves",
    "clip-path": "url(#" + clipId + ")",
  });
  const labels: SVGElement[] = [];
  for (const point of orderedPoints(data.points)) {
    // T36：峰顶标签 x clamp 到绘图区安全范围（不压 Y 轴刻度/不超出右边界）。
    const labelX = clamp(
      point.x,
      PLOT_LEFT + LABEL_TEXT_MARGIN,
      PLOT_LEFT + PLOT_WIDTH - LABEL_TEXT_MARGIN,
    );
    const path = svgElement(
      "path",
      {
        class: point.isCurrent
          ? "channel-curve channel-point channel-curve-current"
          : "channel-curve channel-point",
        "data-bssid": point.bssid,
        "data-band": point.band,
        "data-channel": String(point.channel),
        "data-rssi": String(point.rssi_dbm),
        "data-width-mhz": String(point.width_mhz),
        "data-current": point.isCurrent ? "true" : "false",
        "data-peak-x": round(point.x),
        "data-peak-y": round(point.y),
        "data-span-px": round(point.span_px),
        d: gaussianCurvePath(point, data.plotHeight),
        fill: point.color,
        "fill-opacity": point.isCurrent ? "0.32" : "0.2",
        stroke: point.color,
        "stroke-width": point.isCurrent ? "2.5" : "1.5",
        "stroke-linejoin": "round",
      },
      [svgElement("title", {}, [curveTooltip(point)])],
    );
    curveGroup.append(path);

    if (point.isCurrent) {
      curveGroup.append(
        svgElement("circle", {
          class: "channel-point-current-ring",
          "data-bssid": point.bssid,
          cx: round(point.x),
          cy: round(point.y),
          r: 7,
          fill: "none",
          stroke: point.color,
          "stroke-width": 2,
        }),
      );
    }
    // 峰顶标记点：保留 circle.channel-point 选择器（E2E 兼容）。
    curveGroup.append(
      svgElement(
        "circle",
        {
          class: point.isCurrent ? "channel-point channel-point-active" : "channel-point",
          "data-bssid": point.bssid,
          "data-band": point.band,
          "data-channel": String(point.channel),
          "data-rssi": String(point.rssi_dbm),
          "data-current": point.isCurrent ? "true" : "false",
          cx: round(point.x),
          cy: round(point.y),
          r: point.isCurrent ? 4 : 3,
          fill: point.color,
        },
        [svgElement("title", {}, [curveTooltip(point)])],
      ),
    );

    labels.push(
      svgElement(
        "text",
        {
          class: "channel-curve-label",
          "data-bssid": point.bssid,
          "data-current": point.isCurrent ? "true" : "false",
          x: round(labelX),
          y: round(point.y - 8),
          "text-anchor": "middle",
          fill: point.color,
        },
        [point.ssid.length > 0 ? point.ssid : "（隐藏）"],
      ),
    );
    if (point.isCurrent) {
      labels.push(
        svgElement(
          "text",
          {
            class: "channel-current-label",
            "data-bssid": point.bssid,
            x: round(labelX),
            y: round(point.y - 22),
            "text-anchor": "middle",
          },
          ["当前"],
        ),
      );
    }
  }
  svg.append(curveGroup);
  for (const label of labels) {
    svg.append(label);
  }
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
 * - 否则渲染顶部频段工具条 + SVG + 图例；容器带 data-partition="channel-chart"。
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
  const allData = buildChannelChartData(wifi);
  if (allData.points.length === 0 || allData.bands.length === 0) {
    container.append(
      el("p", { className: "muted channel-chart-empty", text: CHANNEL_CHART_EMPTY }),
    );
    return container;
  }
  const availableBands = allData.bands.map((band) => band.band);

  const canvas = el("div", { className: "channel-chart-canvas" });
  const buttons: HTMLButtonElement[] = [];
  const setActive = (value: ChannelChartBandFilter): void => {
    for (const button of buttons) {
      const active = button.dataset["bandToggle"] === value;
      button.setAttribute("aria-pressed", active ? "true" : "false");
      button.classList.toggle("channel-chart-toggle-active", active);
    }
    canvas.replaceChildren(renderChartSvg(buildChannelChartData(wifi, { band: value })));
  };
  const makeToggle = (value: ChannelChartBandFilter, label: string): HTMLButtonElement => {
    const button = el("button", {
      className: "channel-chart-toggle",
      text: label,
      attrs: {
        type: "button",
        "data-band-toggle": value,
        "aria-pressed": "false",
      },
    });
    button.addEventListener("click", () => {
      setActive(value);
    });
    buttons.push(button);
    return button;
  };

  const toolbar = el("div", { className: "channel-chart-toolbar" }, [
    el("span", { className: "channel-chart-title", text: "信道" }),
    el(
      "div",
      { className: "channel-chart-bands", attrs: { role: "group", "aria-label": "频段切换" } },
      [makeToggle("all", "全部"), ...availableBands.map((band) => makeToggle(band, band))],
    ),
  ]);
  container.append(toolbar, canvas, renderLegend());
  setActive("all");
  return container;
}

/** 供测试/调试使用：给定频率的频段、信道 X 坐标与带宽 σ 映射。 */
export { frequencyToBand, xForChannel };
