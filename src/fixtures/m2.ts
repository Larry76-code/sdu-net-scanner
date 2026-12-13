import type { CollectFull, CollectSummary, FixApplyResult, FixDetectItem } from "../ipc";

/**
 * M2 UI 组件/集成测试的共享 fixture（与 ipc-contract §2A 字段严格一致）。
 * 仅测试使用，不参与 main.ts 的运行时打包。
 */

/** 全量采集 fixture：WiFi 含乱序 AP、Tracert 含超时跳（*）、perf 两目标、测速正常。 */
export const COLLECT_FULL: CollectFull = {
  run_id: "run-2",
  started_at: "2026-12-13T02:00:00Z",
  finished_at: "2026-12-13T02:01:10Z",
  cancelled: false,
  precheck: {
    classification: "A",
    steps: [
      { key: "gateway", ok: true, rtt_ms: 3, error: null },
      { key: "campus_dns", ok: true, rtt_ms: 12, error: null },
      { key: "campus_site", ok: true, rtt_ms: 40, error: null },
      { key: "internet", ok: false, rtt_ms: null, error: "timeout" },
    ],
  },
  network: {
    access: "not_campus",
    adapters: [
      {
        name: "WLAN",
        type: "wifi",
        mac: "AA:BB:CC:DD:EE:FF",
        driver: { name: "Intel(R) Wi-Fi 7", version: "23.10.0", date: "2026-01-01" },
        status: "up",
        link_speed_kbps: 866700,
        ipv4: ["10.1.2.3"],
        gateway: "10.1.2.1",
        dns: ["10.2.12.153"],
        mtu: 1500,
        is_virtual: false,
      },
      {
        name: "TAP-Windows Adapter V9",
        type: "virtual",
        mac: "11:22:33:44:55:66",
        driver: null,
        status: "down",
        link_speed_kbps: 100000,
        ipv4: [],
        gateway: null,
        dns: [],
        mtu: 1500,
        is_virtual: true,
      },
    ],
    routes: [{ dst: "0.0.0.0/0", gateway: "10.1.2.1", iface: "WLAN", metric: 0 }],
    proxy: {
      enabled: true,
      type: "http",
      host: "127.0.0.1",
      port: 7890,
      pac: "",
      sources: ["wininet"],
      reachable: false,
    },
    dns: {
      servers: ["10.2.12.153", "114.114.114.114"],
      queries: [
        { server: "10.2.12.153", ok: true, rtt_ms: 9 },
        { server: "114.114.114.114", ok: false, rtt_ms: 0 },
      ],
      doh: { detected: true, evidence: ["Windows 加密 DNS 已启用"] },
    },
  },
  wifi: {
    scan_status: "ok",
    current: {
      ssid: "sdu_net",
      bssid: "AA:BB:CC:DD:EE:FF",
      rssi_dbm: -55,
      frequency_mhz: 5745,
      channel: 149,
      width_mhz: 80,
      standard: "11ax",
      security: "WPA2-Enterprise",
      link_speed_kbps: 866700,
    },
    scan: [
      {
        ssid: "other_24g",
        bssid: "BB:BB:BB:BB:BB:01",
        rssi_dbm: -70,
        frequency_mhz: 2437,
        band: "2.4G",
        channel: 6,
        width_mhz: 20,
        standard: "11n",
        security: "WPA2-Personal",
        hidden: false,
      },
      {
        ssid: "sdu_net",
        bssid: "AA:BB:CC:DD:EE:FF",
        rssi_dbm: -55,
        frequency_mhz: 5745,
        band: "5G",
        channel: 149,
        width_mhz: 80,
        standard: "11ax",
        security: "WPA2-Enterprise",
        hidden: false,
      },
      {
        ssid: "sdu_net",
        bssid: "CC:CC:CC:CC:CC:01",
        rssi_dbm: -62,
        frequency_mhz: 5180,
        band: "5G",
        channel: 36,
        width_mhz: 80,
        standard: "11ax",
        security: "WPA2-Enterprise",
        hidden: false,
      },
    ],
  },
  location: {
    primary: {
      source: "system",
      lat_e6: 36670000,
      lng_e6: 117050000,
      accuracy_dm: 300,
      timestamp: "2026-12-13T02:00:20Z",
    },
    all_sources: [
      {
        source: "wifi",
        lat_e6: 36670100,
        lng_e6: 117050100,
        accuracy_dm: 800,
        timestamp: "2026-12-13T02:00:21Z",
      },
    ],
    manual: null,
    ap_fingerprint: null,
  },
  system: {
    collect_error: null,
    device: { manufacturer: "LENOVO", model: "ThinkPad X1", type: "laptop" },
    cpu: { model: "Intel Core Ultra 7", arch: "x86_64", cores_physical: 8, cores_logical: 16 },
    memory_total_mb: 16384,
    disk_total_gb: 512,
    disk_free_gb: 200,
    gpu: "Intel Arc",
    battery: { present: true, percent: 80, charging: true },
    os: { name: "Windows 11", version: "10.0.26300", build: "26300", vm: false },
    time: {
      timezone: "Asia/Shanghai",
      local: "2026-12-13T10:00:00+08:00",
      utc_offset_min: 480,
      skew_sec: 2,
      uptime_seconds: 12345,
    },
    display: { screen: "1920x1080", language: "zh-CN" },
  },
  perf: {
    targets: [
      {
        key: "gateway",
        host: "10.1.2.1",
        method: "icmp",
        sent: 10,
        received: 10,
        loss_pct: 0,
        min_ms: 2,
        median_ms: 3,
        p90_ms: 5,
        max_ms: 8,
        jitter_ms: 1,
      },
      {
        key: "campus_dns",
        host: "10.2.12.153",
        method: "tcp",
        sent: 10,
        received: 9,
        loss_pct: 10,
        min_ms: 8,
        median_ms: 12,
        p90_ms: 20,
        max_ms: 40,
        jitter_ms: 4,
      },
    ],
  },
  traceroute: [
    {
      key: "gateway",
      target: "10.1.2.1",
      family: "v4",
      method: "icmp",
      reached: true,
      hops: [
        {
          ttl: 1,
          addrs: ["10.1.2.1"],
          sent: 5,
          recv: 5,
          loss_pct: 0,
          min_ms: 2,
          median_ms: 3,
          max_ms: 5,
          jitter_ms: 1,
        },
        {
          ttl: 2,
          addrs: [],
          sent: 5,
          recv: 0,
          loss_pct: 100,
          min_ms: 0,
          median_ms: 0,
          max_ms: 0,
          jitter_ms: 0,
        },
        {
          ttl: 3,
          addrs: ["202.194.1.1"],
          sent: 5,
          recv: 4,
          loss_pct: 20,
          min_ms: 8,
          median_ms: 10,
          max_ms: 30,
          jitter_ms: 6,
        },
      ],
    },
    {
      key: "campus",
      target: "test.sdu.edu.cn",
      family: "v6",
      method: "icmp",
      reached: false,
      hops: [
        {
          ttl: 1,
          addrs: ["fe80::1"],
          sent: 5,
          recv: 5,
          loss_pct: 0,
          min_ms: 1,
          median_ms: 2,
          max_ms: 3,
          jitter_ms: 1,
        },
      ],
    },
  ],
  speed: {
    status: "ok",
    down_kbps: 92300,
    up_kbps: 8100,
    ping_ms: 8,
    jitter_ms: 2,
    server: "test.sdu.edu.cn",
    elapsed_ms: 10500,
  },
};

/** 测速不可达变体（B6）。 */
export const COLLECT_FULL_SPEED_UNREACHABLE: CollectFull = {
  ...COLLECT_FULL,
  speed: {
    status: "unreachable",
    down_kbps: 0,
    up_kbps: 0,
    ping_ms: 0,
    jitter_ms: 0,
    server: "test.sdu.edu.cn",
    elapsed_ms: 15000,
  },
};

/** 权限被拒的 WiFi 变体（B4）。 */
export const COLLECT_FULL_WIFI_DENIED: CollectFull = {
  ...COLLECT_FULL,
  wifi: { scan_status: "denied", current: null, scan: [] },
};

/** 无无线网卡变体（B3）。 */
export const COLLECT_FULL_NO_WIFI: CollectFull = {
  ...COLLECT_FULL,
  wifi: { scan_status: "no_hardware", current: null, scan: [] },
};

/** M1 最小采集 fixture（collect_full 失败降级用）。 */
export const MINIMAL_COLLECT: CollectSummary = {
  run_id: "run-1",
  started_at: "2026-12-13T02:00:00Z",
  finished_at: "2026-12-13T02:00:05Z",
  precheck: {
    classification: "B",
    steps: [
      { key: "gateway", ok: true, rtt_ms: 3 },
      { key: "campus_dns", ok: false, error: "timeout" },
    ],
  },
  adapters: [
    {
      name: "WLAN",
      type: "wifi",
      mac: "AA:BB:CC:DD:EE:FF",
      ipv4: ["10.1.2.3"],
      gateway: "10.1.2.1",
      dns: ["10.2.12.153"],
    },
  ],
  system: { os_name: "Windows 11", os_version: "10.0.26300", arch: "x86_64" },
};

/** fix_detect fixture：时钟/代理/DNS 三项均异常（含选项与预设）。 */
export const FIX_DETECT: readonly FixDetectItem[] = [
  {
    key: "clock",
    abnormal: true,
    detected: { skew_sec: 300 },
    needs_privilege: true,
    options: [{ id: "sync", label: "立即同步" }],
  },
  {
    key: "proxy",
    abnormal: true,
    detected: { enabled: true, reachable: false },
    needs_privilege: true,
    options: [
      { id: "disable", label: "禁用代理" },
      { id: "set", label: "设置新代理", requires_value: "host:port" },
    ],
  },
  {
    key: "dns",
    abnormal: true,
    detected: { servers: ["10.9.9.9"], ok: false },
    needs_privilege: true,
    options: [
      { id: "preset", label: "使用预设 DNS", values: ["10.2.12.153", "223.5.5.5"] },
      { id: "custom", label: "自定义", requires_value: "ip" },
    ],
  },
];

/** Android 仅引导 fixture（needs_privilege=false，options 只有 guide）。 */
export const FIX_DETECT_GUIDE: readonly FixDetectItem[] = [
  {
    key: "clock",
    abnormal: true,
    detected: { skew_sec: 200 },
    needs_privilege: false,
    options: [{ id: "guide", label: "去设置中修改" }],
  },
];

/** fix_apply 成功（时钟同步）。 */
export const FIX_APPLY_CLOCK_FIXED: FixApplyResult = {
  key: "clock",
  result: "fixed",
  detail: "系统时间已同步",
  original: { skew_sec: 300 },
  restored: false,
};

/** fix_apply 失败并回滚（代理新地址不可达）。 */
export const FIX_APPLY_PROXY_FAILED: FixApplyResult = {
  key: "proxy",
  result: "failed",
  detail: "新代理不可达，已回滚",
  original: { enabled: true, reachable: false },
  restored: true,
};

/** fix_apply 授权被拒（UAC 取消，B8）。 */
export const FIX_APPLY_DNS_DENIED: FixApplyResult = {
  key: "dns",
  result: "denied",
  detail: "用户取消授权",
  original: { servers: ["10.9.9.9"], ok: false },
  restored: true,
};
