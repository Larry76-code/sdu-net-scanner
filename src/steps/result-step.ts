import {
  ACCESS_FIELD_LABEL,
  ADAPTER_TYPE_LABEL,
  CANCELLED_KEEP,
  DEVICE_TYPE_LABEL,
  DOH_HINT,
  LOCATION_SOURCE_LABEL,
  NOT_CAMPUS,
  NO_WIFI_ADAPTER,
  PERMISSION_DENIED,
  SPEED_UNAVAILABLE,
  STANDALONE_UPLOAD_HINT,
  SYSTEM_COLLECT_FAILED,
  accessLabel,
  formatDateTime,
  formatKbps,
  formatLocationFix,
  formatManualLocation,
  formatRssi,
  formatSkew,
  formatUptime,
  precheckCopy,
} from "../copy";
import type {
  CollectAdapter,
  CollectFull,
  CollectSummary,
  CurrentConfig,
  DnsInfo,
  LocationInfo,
  LocationManual,
  NetworkInfo,
  PerfInfo,
  PrecheckResult,
  SpeedResult,
  SystemInfo,
  TraceFamily,
  TracerouteResult,
  WifiInfo,
  WifiScanEntry,
} from "../ipc";
import {
  actions,
  actionButton,
  badge,
  createCard,
  dataTable,
  el,
  field,
  fieldNode,
  muted,
  pageHeading,
  selectField,
  tableWrap,
  tabButton,
  textField,
} from "../views/dom";
import type { SelectOption } from "../views/dom";
import { renderChannelChart } from "../views/channel-chart";

/** 结果页属性（M2 全量采集的分区视图）。 */
export interface ResultStepProps {
  readonly collect: CollectFull;
  readonly config: CurrentConfig | null;
  readonly busy: boolean;
  /** 链路地址族切换（IPv4 / IPv6）。 */
  readonly traceFamily: TraceFamily;
  /** 已保存的手动兜底定位。 */
  readonly manualLocation: LocationManual | null;
  readonly onTraceFamily: (family: TraceFamily) => void;
  readonly onManualLocationSave: (manual: LocationManual) => void;
  readonly onOpenFix: () => void;
  readonly onUpload: () => void;
  readonly onExport: () => void;
  readonly onRestart: () => void;
  readonly onOpenSettings: () => void;
}

/** M1 最小采集降级结果页属性（collect_full 失败时，BR-05）。 */
export interface MinimalResultStepProps {
  readonly collect: CollectSummary;
  readonly config: CurrentConfig | null;
  readonly busy: boolean;
  readonly onUpload: () => void;
  readonly onExport: () => void;
  readonly onRestart: () => void;
  readonly onOpenSettings: () => void;
}

/**
 * 校区目录（手动定位兜底用）。
 *
 * 注：M2 IPC 尚未下发 campuses 目录（配置载荷里有 campuses，CurrentConfig 未暴露）；
 * 先用内置校区表占位，T20 集成时可改为配置目录。校区代码与工单系统一致。
 */
const CAMPUS_OPTIONS: readonly SelectOption[] = [
  { value: "ZX", label: "中心校区" },
  { value: "BQ", label: "趵突泉校区" },
  { value: "QF", label: "千佛山校区" },
  { value: "RJ", label: "软件园校区" },
  { value: "HL", label: "洪家楼校区" },
  { value: "XL", label: "兴隆山校区" },
];

const PRECHECK_LABELS: Readonly<Record<string, string>> = {
  gateway: "默认网关",
  campus_dns: "校内 DNS",
  campus_site: "校内站点",
  internet: "公网",
  // A06 复测：AP 离线提前返回时后端写入 key=wifi 的可解释步骤。
  wifi: "WiFi 信号",
};

/** 频率（MHz）→ 频段标记（2.4G / 5G / 6G）。 */
function bandFromFrequency(frequencyMhz: number): string {
  if (frequencyMhz < 3000) {
    return "2.4G";
  }
  if (frequencyMhz < 5925) {
    return "5G";
  }
  return "6G";
}

/** 为卡片打上分区标记（测试与样式定位用）。 */
function partition(card: HTMLElement, name: string): HTMLElement {
  card.dataset["partition"] = name;
  return card;
}

/** 预检分类徽标色调（D44：ok=正常，绿色；A/B 警告；C 异常）。 */
function classificationTone(classification: string): "ok" | "warn" | "bad" | "info" {
  switch (classification) {
    case "ok":
      return "ok";
    case "A":
      return "warn";
    case "B":
      return "warn";
    case "C":
      return "bad";
    default:
      return "info";
  }
}

/** 预检结果列表（M1/M2 共用）。 */
function precheckList(precheck: PrecheckResult): HTMLElement {
  const list = el("ul", { className: "precheck-list" });
  if (precheck.steps.length === 0) {
    list.append(el("li", { className: "muted", text: "未返回预检明细。" }));
    return list;
  }
  for (const step of precheck.steps) {
    const label = PRECHECK_LABELS[step.key] ?? step.key;
    const detail =
      step.ok === true
        ? typeof step.rtt_ms === "number"
          ? String(step.rtt_ms) + " ms"
          : "可达"
        : "不可达" + (step.error ? "（" + step.error + "）" : "");
    list.append(
      el("li", { className: "precheck-item " + (step.ok ? "precheck-ok" : "precheck-fail") }, [
        el("span", { className: "precheck-marker", text: step.ok ? "✓" : "✗" }),
        el("span", { className: "precheck-label", text: label }),
        el("span", { className: "precheck-detail", text: detail }),
      ]),
    );
  }
  return list;
}

/** 结论摘要卡片（预检分类 + 接入方式 + 学生说明 + 取消/降级提示）。 */
function renderSummaryCard(collect: CollectFull): HTMLElement {
  const classification = collect.precheck.classification;
  const access = collect.network.access;
  const card = createCard(
    "结论摘要",
    el("p", { className: "summary-line" }, [
      badge("预检分类 " + classification, classificationTone(classification)),
      el("span", { className: "summary-text", text: precheckCopy(classification) }),
    ]),
    // A03：报告与 UI 均展示接入方式（枚举以 classify_access 实际返回值为准）。
    field(ACCESS_FIELD_LABEL, accessLabel(access)),
    precheckList(collect.precheck),
  );
  // B2：非校园网只提示切换，不阻断采集（保持既有行为）。
  if (access === "not_campus") {
    card.append(muted(NOT_CAMPUS));
  }
  if (collect.cancelled) {
    card.append(muted(CANCELLED_KEEP));
  }
  return partition(card, "summary");
}

/** 当前 AP 卡片。 */
function renderCurrentAp(wifi: WifiInfo): HTMLElement {
  const block = el("div", { className: "ap-current", dataset: { partition: "current-ap" } });
  if (wifi.current === null) {
    block.append(muted("未获取到当前连接的 AP 信息。"));
    return block;
  }
  const current = wifi.current;
  block.append(
    el("h3", { className: "ap-title", text: "当前连接 AP：" + current.ssid }),
    field("SSID", current.ssid),
    field("BSSID", current.bssid),
    field("信号强度", formatRssi(current.rssi_dbm)),
    field(
      "频段",
      bandFromFrequency(current.frequency_mhz) + " / " + String(current.frequency_mhz) + " MHz",
    ),
    field("信道", current.channel),
    field("信道带宽", String(current.width_mhz) + " MHz"),
    field("WiFi 标准", current.standard),
    field("安全", current.security),
    field("协商速率", formatKbps(current.link_speed_kbps)),
  );
  return block;
}

/** 周边 AP 表格（按 RSSI 降序，当前连接高亮，2.4/5/6G 标记）。 */
function renderScanTable(wifi: WifiInfo): HTMLElement {
  if (wifi.scan.length === 0) {
    return muted("未扫描到周边 AP。");
  }
  const currentBssid = wifi.current?.bssid.toLowerCase() ?? "";
  const sorted = [...wifi.scan].sort((left, right) => right.rssi_dbm - left.rssi_dbm);
  const rows = sorted.map((entry: WifiScanEntry) => {
    const isCurrent = entry.bssid.toLowerCase() === currentBssid && currentBssid.length > 0;
    return {
      isCurrent,
      cells: [
        isCurrent ? "★" : "",
        entry.hidden ? entry.ssid + "（隐藏）" : entry.ssid,
        entry.bssid,
        formatRssi(entry.rssi_dbm),
        badge(entry.band, "info"),
        String(entry.channel),
        String(entry.width_mhz) + " MHz",
        entry.standard,
        entry.security,
      ],
    };
  });
  const table = dataTable(
    ["当前", "SSID", "BSSID", "信号", "频段", "信道", "带宽", "标准", "安全"],
    rows.map((row) => row.cells),
    {
      className: "data-table wifi-table",
      rowOptions: rows.map((row) => ({
        className: row.isCurrent ? "wifi-row wifi-current" : "wifi-row",
        dataset: { current: row.isCurrent ? "true" : "false" },
      })),
    },
  );
  return tableWrap(table);
}

/** WiFi 分区卡片（当前 AP + 周边 AP 表 + 信道分布图）。 */
function renderWifiCard(wifi: WifiInfo): HTMLElement {
  const card = createCard("WiFi 与当前 AP");
  if (wifi.scan_status === "denied") {
    card.append(
      badge("权限被拒（B4）", "warn"),
      muted(PERMISSION_DENIED),
      // T34：权限被拒时信道图显示占位说明而不是空白图。
      renderChannelChart(wifi),
    );
    return partition(card, "wifi");
  }
  if (wifi.scan_status === "no_hardware") {
    card.append(
      badge("无无线网卡（B3）", "info"),
      muted(NO_WIFI_ADAPTER),
      renderChannelChart(wifi),
    );
    return partition(card, "wifi");
  }
  card.append(
    renderCurrentAp(wifi),
    muted("周边 AP（按信号强度降序，★ 为当前连接）："),
    renderScanTable(wifi),
    // T34：信道分布图（scan 为空时组件内部显示占位说明）。
    renderChannelChart(wifi),
  );
  return partition(card, "wifi");
}

/** Tracert 逐跳表（* 行表示该跳超时）。 */
function renderTracerouteTable(trace: TracerouteResult): HTMLTableElement {
  const rows = trace.hops.map((hop) => {
    const timeout = hop.addrs.length === 0;
    return {
      timeout,
      cells: [
        String(hop.ttl),
        timeout ? "*（超时）" : hop.addrs.join("、"),
        String(hop.sent),
        String(hop.recv),
        String(hop.loss_pct) + "%",
        String(hop.min_ms) + " ms",
        String(hop.median_ms) + " ms",
        String(hop.max_ms) + " ms",
        String(hop.jitter_ms) + " ms",
      ],
    };
  });
  const table = dataTable(
    ["TTL", "地址", "发送", "接收", "丢包", "最小", "中位", "最大", "抖动"],
    rows.map((row) => row.cells),
    {
      className: "data-table trace-table",
      rowOptions: rows.map((row) => ({
        className: row.timeout ? "hop-row hop-timeout" : "hop-row",
        dataset: { timeout: row.timeout ? "true" : "false" },
      })),
    },
  );
  return table;
}

/** 链路分区卡片（Tracert 逐跳 + IPv4/IPv6 切换）。 */
function renderLinkCard(
  collect: CollectFull,
  traceFamily: TraceFamily,
  onTraceFamily: (family: TraceFamily) => void,
): HTMLElement {
  const tabs = el("div", { className: "tabs", attrs: { role: "tablist" } }, [
    tabButton("IPv4", traceFamily === "v4", "trace-v4", () => onTraceFamily("v4")),
    tabButton("IPv6", traceFamily === "v6", "trace-v6", () => onTraceFamily("v6")),
  ]);
  const card = createCard("链路（Tracert 逐跳）", tabs);
  const traces = collect.traceroute.filter((trace) => trace.family === traceFamily);
  if (traces.length === 0) {
    card.append(muted("该地址族无 Tracert 结果。"));
    return partition(card, "link");
  }
  for (const trace of traces) {
    card.append(
      el("h3", { className: "sub-title" }, [
        el("span", { text: "目标：" + trace.target }),
        badge(trace.reached ? "已到达" : "未到达", trace.reached ? "ok" : "warn"),
        badge(trace.method === "icmp" ? "ICMP" : "UDP", "info"),
      ]),
      tableWrap(renderTracerouteTable(trace)),
    );
  }
  return partition(card, "link");
}

/** 延迟/抖动/丢包目标表。 */
function renderPerfCard(perf: PerfInfo): HTMLElement {
  const card = createCard("延迟与丢包");
  if (perf.targets.length === 0) {
    card.append(muted("未返回延迟探测结果。"));
    return partition(card, "perf");
  }
  const table = dataTable(
    ["目标", "地址", "方式", "发送", "接收", "丢包", "最小", "中位", "P90", "最大", "抖动"],
    perf.targets.map((target) => [
      target.key,
      target.host,
      target.method === "icmp" ? "ICMP" : "TCP（兜底）",
      String(target.sent),
      String(target.received),
      String(target.loss_pct) + "%",
      String(target.min_ms) + " ms",
      String(target.median_ms) + " ms",
      String(target.p90_ms) + " ms",
      String(target.max_ms) + " ms",
      String(target.jitter_ms) + " ms",
    ]),
    { className: "data-table perf-table" },
  );
  card.append(tableWrap(table));
  return partition(card, "perf");
}

/** 测速分区卡片（B6：不可达时展示规定文案）。 */
function renderSpeedCard(speed: SpeedResult): HTMLElement {
  const card = createCard("测速");
  if (speed.status === "unreachable") {
    card.append(badge("测速不可用（B6）", "warn"), muted(SPEED_UNAVAILABLE));
    return partition(card, "speed");
  }
  if (speed.status === "skipped") {
    card.append(muted("测速已跳过（网络或配置不允许）。"));
    return partition(card, "speed");
  }
  card.append(
    field("下行速率", formatKbps(speed.down_kbps)),
    field("上行速率", formatKbps(speed.up_kbps)),
    field("延迟", String(speed.ping_ms) + " ms"),
    field("抖动", String(speed.jitter_ms) + " ms"),
    field("测速站点", speed.server),
    field("耗时", String(speed.elapsed_ms) + " ms"),
    muted("测速结果受无线干扰与后台占用影响，仅供值班员参考。"),
  );
  return partition(card, "speed");
}

/** 网卡分区卡片（类型/驱动/速率/IP/网关/DNS/MTU/虚拟标注）。 */
function renderAdapters(network: NetworkInfo): HTMLElement {
  const card = createCard("网卡");
  if (network.adapters.length === 0) {
    card.append(muted("未采集到网卡信息。"));
    return partition(card, "adapters");
  }
  for (const adapter of network.adapters) {
    const driver = adapter.driver ?? null;
    const driverText =
      driver === null
        ? "—"
        : driver.name +
          " / " +
          driver.version +
          (driver.date.length > 0 ? " / " + driver.date : "");
    const block = el("div", { className: "adapter-block", dataset: { adapter: adapter.name } }, [
      el("h3", { className: "adapter-title" }, [
        el("span", {
          text: adapter.name + "（" + (ADAPTER_TYPE_LABEL[adapter.type] ?? adapter.type) + "）",
        }),
        adapter.is_virtual ? badge("虚拟", "info") : el("span", {}),
        badge(
          adapter.status === "up" ? "已连接" : "未连接",
          adapter.status === "up" ? "ok" : "warn",
        ),
      ]),
      field("驱动", driverText),
      field("链路速率", formatKbps(adapter.link_speed_kbps)),
      field("IPv4", adapter.ipv4.length > 0 ? adapter.ipv4.join("、") : "—"),
      field("默认网关", adapter.gateway ?? "—"),
      field("DNS", adapter.dns.length > 0 ? adapter.dns.join("、") : "—"),
      field("MTU", adapter.mtu),
      field("MAC", adapter.mac.length > 0 ? adapter.mac : "—"),
    ]);
    card.append(block);
  }
  return partition(card, "adapters");
}

/** 代理与 DNS 状态卡片（含 DoH 只提示）。 */
function renderProxyDnsCard(network: NetworkInfo): HTMLElement {
  const card = createCard("代理与 DNS 状态");
  const proxy = network.proxy;
  if (proxy.enabled) {
    card.append(
      el("p", { className: "sub-title", text: "代理" }),
      field("代理类型", proxy.type),
      field("代理地址", proxy.host.length > 0 ? proxy.host + ":" + String(proxy.port) : "—"),
      field("配置来源", proxy.sources.length > 0 ? proxy.sources.join("、") : "—"),
      fieldNode(
        "可达性",
        badge(proxy.reachable ? "可达" : "不可达", proxy.reachable ? "ok" : "bad"),
      ),
    );
    if (!proxy.reachable) {
      card.append(muted("代理不可达，可能导致无法打开网页/无法上传；可在快速修复中禁用代理。"));
    }
  } else {
    card.append(el("p", { className: "sub-title", text: "代理" }), muted("未启用系统代理。"));
  }
  const dns: DnsInfo = network.dns;
  card.append(
    el("p", { className: "sub-title", text: "DNS" }),
    field("系统 DNS", dns.servers.length > 0 ? dns.servers.join("、") : "—"),
  );
  if (dns.queries.length > 0) {
    const table = dataTable(
      ["DNS 服务器", "可用", "RTT"],
      dns.queries.map((query) => [
        query.server,
        query.ok ? "✓" : "✗",
        String(query.rtt_ms) + " ms",
      ]),
      { className: "data-table dns-table" },
    );
    card.append(tableWrap(table));
  }
  if (dns.doh.detected) {
    card.append(badge("加密 DNS（DoH/DoT）", "warn"), muted(DOH_HINT));
    if (dns.doh.evidence.length > 0) {
      const list = el("ul", { className: "copy-list" });
      for (const evidence of dns.doh.evidence) {
        list.append(el("li", { text: evidence }));
      }
      card.append(list);
    }
  }
  return partition(card, "proxy-dns");
}

/** CPU 描述（A06：物理核未知时只显示线程数，不显示「0 核」）。 */
function cpuDescription(system: SystemInfo): string {
  const physical = system.cpu.cores_physical;
  const logical = system.cpu.cores_logical;
  const cores =
    typeof physical === "number" && physical > 0
      ? String(physical) + " 核 / " + String(logical) + " 线程"
      : String(logical) + " 线程";
  return system.cpu.model + "（" + system.cpu.arch + "，" + cores + "）";
}

/** 系统信息摘要卡片。 */
function renderSystemCard(system: SystemInfo): HTMLElement {
  // A06：系统信息采集失败时只显示失败提示，绝不把默认 0 核/0MB/0GB 当真实值渲染。
  const collectError = system.collect_error ?? "";
  if (collectError.length > 0) {
    const card = createCard(
      "系统信息",
      badge(SYSTEM_COLLECT_FAILED, "warn"),
      muted(SYSTEM_COLLECT_FAILED + "。请点击「重新检测」重试；本次报告会如实标注系统信息未采集。"),
    );
    return partition(card, "system");
  }
  const battery = system.battery.present
    ? String(system.battery.percent) +
      "%" +
      (system.battery.charging ? "（充电中）" : "（使用电池）")
    : "无电池";
  const card = createCard(
    "系统信息",
    field(
      "设备",
      system.device.manufacturer +
        " " +
        system.device.model +
        "（" +
        (DEVICE_TYPE_LABEL[system.device.type] ?? system.device.type) +
        "）",
    ),
    field("CPU", cpuDescription(system)),
    field("内存", String(system.memory_total_mb) + " MB"),
    field(
      "磁盘",
      String(system.disk_total_gb) + " GB / 可用 " + String(system.disk_free_gb) + " GB",
    ),
    field("GPU", system.gpu.length > 0 ? system.gpu : "—"),
    field("电池", battery),
    field(
      "操作系统",
      system.os.name +
        " " +
        system.os.version +
        (system.os.build.length > 0 ? "（" + system.os.build + "）" : ""),
    ),
    field("虚拟机", system.os.vm ? "是" : "否"),
    field("时区", system.time.timezone),
    field("本地时间", formatDateTime(system.time.local)),
    field("时间偏差", formatSkew(system.time.skew_sec)),
    field("开机时长", formatUptime(system.time.uptime_seconds)),
    field("显示", system.display.screen + " / " + system.display.language),
  );
  return partition(card, "system");
}

/** 定位分区卡片（主来源 + 全部来源 + 手动兜底）。 */
function renderLocationCard(
  location: LocationInfo,
  config: CurrentConfig | null,
  saved: LocationManual | null,
  busy: boolean,
  onSave: (manual: LocationManual) => void,
): HTMLElement {
  const card = createCard("定位");
  if (location.primary === null) {
    card.append(muted("未获取到系统定位；可使用下方手动选择校区/楼栋/房间作为兜底。"));
  } else {
    const primary = location.primary;
    card.append(
      field("主来源", LOCATION_SOURCE_LABEL[primary.source] ?? primary.source),
      field("坐标", formatLocationFix(primary.lat_e6, primary.lng_e6, primary.accuracy_dm)),
      field("采集时间", formatDateTime(primary.timestamp)),
    );
  }
  if (location.all_sources.length > 0) {
    const list = el("ul", { className: "copy-list" });
    for (const source of location.all_sources) {
      const label = LOCATION_SOURCE_LABEL[source.source] ?? source.source;
      const detail =
        typeof source.lat_e6 === "number" && typeof source.lng_e6 === "number"
          ? formatLocationFix(source.lat_e6, source.lng_e6, source.accuracy_dm ?? 0)
          : (source.detail ?? "已采集");
      list.append(el("li", { text: label + "：" + detail }));
    }
    card.append(muted("全部定位来源（保留不合并）："), list);
  }
  if (location.ap_fingerprint !== null) {
    card.append(field("AP 指纹", location.ap_fingerprint));
  }

  const initial = saved ?? location.manual;
  const campusCode = initial?.campus_code ?? config?.campus_code ?? "ZX";
  const campusOptions = CAMPUS_OPTIONS.some((option) => option.value === campusCode)
    ? CAMPUS_OPTIONS
    : [{ value: campusCode, label: campusCode }, ...CAMPUS_OPTIONS];

  const campusSelect = selectField("campus-code", campusOptions, campusCode);
  const buildingInput = textField("building", initial?.building ?? "", "楼栋（如 3号楼）", busy);
  const roomInput = textField("room", initial?.room ?? "", "房间（如 301）", busy);
  const manualForm = el(
    "div",
    { className: "manual-location", dataset: { partition: "manual-location" } },
    [
      muted("手动兜底定位（系统定位失败或精度不足时填写）："),
      el("div", { className: "manual-location-row" }, [campusSelect, buildingInput, roomInput]),
      actions(
        actionButton(
          "保存手动定位",
          "save-manual-location",
          () => {
            onSave({
              campus_code: campusSelect.value,
              building: buildingInput.value.trim(),
              room: roomInput.value.trim(),
            });
          },
          { variant: "secondary", disabled: busy },
        ),
      ),
    ],
  );
  if (initial !== null && initial !== undefined) {
    const campusLabel =
      CAMPUS_OPTIONS.find((option) => option.value === initial.campus_code)?.label ??
      initial.campus_code;
    manualForm.append(
      muted("已保存：" + formatManualLocation(campusLabel, initial.building, initial.room)),
    );
  }
  card.append(manualForm);
  return partition(card, "location");
}

/** 结果页操作卡片。 */
function renderActionsCard(props: ResultStepProps): HTMLElement {
  const primaryAction =
    props.config === null
      ? actionButton("导出 JSON", "export-report", props.onExport, {
          variant: "secondary",
          disabled: props.busy,
        })
      : actionButton("上传报告", "upload-report", props.onUpload, {
          variant: "secondary",
          disabled: props.busy,
        });
  return createCard(
    "下一步",
    muted(
      props.config === null
        ? STANDALONE_UPLOAD_HINT
        : "可先按提示逐项修复时钟/代理/DNS，再切换到手机流量或手机热点上传报告。",
    ),
    actions(
      actionButton("快速修复", "open-fix", props.onOpenFix, {
        variant: "primary",
        disabled: props.busy,
      }),
      primaryAction,
      actionButton("重新检测", "start-detect", props.onRestart, { variant: "secondary" }),
      actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
    ),
  );
}

/** 渲染「结果摘要」页（M2 全量采集分区）。 */
export function renderResultStep(props: ResultStepProps): HTMLElement {
  const { collect } = props;
  return el("div", { className: "screen result-screen" }, [
    pageHeading(
      "结果摘要",
      "以下为本次现场诊断的只读采集结果；分区可对照下方链路与 WiFi 信息定位问题。",
    ),
    renderSummaryCard(collect),
    renderWifiCard(collect.wifi),
    renderLinkCard(collect, props.traceFamily, props.onTraceFamily),
    renderPerfCard(collect.perf),
    renderSpeedCard(collect.speed),
    renderAdapters(collect.network),
    renderProxyDnsCard(collect.network),
    renderSystemCard(collect.system),
    renderLocationCard(
      collect.location,
      props.config,
      props.manualLocation,
      props.busy,
      props.onManualLocationSave,
    ),
    renderActionsCard(props),
  ]);
}

/** 渲染 M1 最小采集降级结果页（collect_full 失败时兜底，BR-05）。 */
export function renderMinimalResultStep(props: MinimalResultStepProps): HTMLElement {
  const { collect } = props;
  const classification = collect.precheck.classification;
  const summaryCard = createCard(
    "结论摘要（最小采集）",
    el("p", { className: "summary-line" }, [
      badge("预检分类 " + classification, classificationTone(classification)),
      el("span", { className: "summary-text", text: precheckCopy(classification) }),
    ]),
    precheckList(collect.precheck),
  );
  if (collect.cancelled === true) {
    summaryCard.append(muted(CANCELLED_KEEP));
  }

  const adapterCard = createCard("网卡与地址");
  const adapters = collect.adapters;
  if (!adapters.some((adapter) => adapter.type === "wifi")) {
    adapterCard.append(muted(NO_WIFI_ADAPTER));
  }
  if (adapters.length === 0) {
    adapterCard.append(muted("未采集到网卡信息。"));
  } else {
    for (const adapter of adapters) {
      adapterCard.append(renderMinimalAdapter(adapter));
    }
  }

  const system = collect.system;
  const systemCard = createCard(
    "系统信息",
    field("操作系统", system.os_name),
    field("系统版本", system.os_version),
    field("架构", system.arch),
    field("采集开始", formatDateTime(collect.started_at)),
    field("采集结束", formatDateTime(collect.finished_at)),
    field("采集编号", collect.run_id),
  );

  return el("div", { className: "screen result-screen" }, [
    pageHeading("结果摘要", "完整采集未完成，以下为最小采集结果；可继续上报或重试完整检测。"),
    summaryCard,
    adapterCard,
    systemCard,
    createCard(
      "下一步",
      actions(
        props.config === null
          ? actionButton("导出 JSON", "export-report", props.onExport, {
              variant: "primary",
              disabled: props.busy,
            })
          : actionButton("上传报告", "upload-report", props.onUpload, {
              variant: "primary",
              disabled: props.busy,
            }),
        actionButton("重新检测", "start-detect", props.onRestart, { variant: "secondary" }),
        actionButton("设置与关于", "open-settings", props.onOpenSettings, { variant: "text" }),
      ),
    ),
  ]);
}

/** M1 网卡摘要块。 */
function renderMinimalAdapter(adapter: CollectAdapter): HTMLElement {
  return el("div", { className: "adapter-block" }, [
    el("h3", { className: "adapter-title", text: adapter.name + "（" + adapter.type + "）" }),
    field("IPv4", adapter.ipv4.length > 0 ? adapter.ipv4.join("、") : "—"),
    field("默认网关", adapter.gateway ?? "—"),
    field("DNS", adapter.dns.length > 0 ? adapter.dns.join("、") : "—"),
    field("MAC", adapter.mac ?? "—"),
  ]);
}
