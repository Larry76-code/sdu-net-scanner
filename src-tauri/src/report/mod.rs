//! 诊断报告组装（architecture §10.3 schema_version=1）。
//!
//! M1 最小分区：schema_version / tool_version / platform / arch / generated_at /
//! ticket / precheck / network / system / perf(空) / logs(空)；其余分区 T16/T17 填充。
//! 报告 canonical JSON 禁止 float（D38），>2MB 按 BR-16 优先级裁剪。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::canonical;
use crate::collect::CollectSnapshot;
use crate::ipc::{codes, AppError};
use crate::platform::{AdapterSnapshot, SystemSnapshot};
use crate::probe::precheck::PrecheckResult;
use crate::timeutil;

/// 报告 schema 版本。
pub const SCHEMA_VERSION: u32 = 1;
/// 报告字节上限 2MB（D37 probe 路径）。
pub const MAX_REPORT_BYTES: usize = 2 * 1024 * 1024;
/// 工具版本。
pub const TOOL_VERSION: &str = env!("CARGO_PKG_VERSION");
/// 报告顶层键白名单（architecture §10.3 / 服务端 net_tool_report.ALLOWED_TOP_LEVEL）。
///
/// 客户端生成的报告顶层键必须 ⊆ 该集合：服务端 API-07 对集合外键直接返回 400
/// invalid_payload（跨仓契约；回归测试见 report::tests::top_level_keys_within_server_whitelist）。
/// 注意：**不含 cancelled**——采集取消状态写入 logs 步骤，避免顶层键漂移导致上传被拒。
pub const ALLOWED_TOP_LEVEL_KEYS: [&str; 16] = [
    "schema_version",
    "tool_version",
    "platform",
    "arch",
    "generated_at",
    "ticket",
    "precheck",
    "network",
    "wifi",
    "location",
    "system",
    "perf",
    "traceroute",
    "speed",
    "fixes",
    "logs",
];

/// 报告组装输入。
#[derive(Debug, Clone, Copy)]
pub struct ReportInput<'a> {
    /// 当前工单号（独立模式为 None）。
    pub ticket_no: Option<&'a str>,
    /// 最近一次采集快照。
    pub snapshot: Option<&'a CollectSnapshot>,
}

/// 已组装并裁剪的报告（上传/导出共用）。
#[derive(Debug, Clone)]
pub struct BuiltReport {
    /// canonical JSON 字节（禁止 float）。
    pub bytes: Vec<u8>,
    /// sha256(canonical bytes)。
    pub hash: String,
    /// 一句话摘要。
    pub summary: String,
    /// 严重级别：ok / warn / bad。
    pub verdict_level: String,
    /// 异常数（预检失败步骤数）。
    pub issue_count: u64,
    /// 工单号（独立模式 None）。
    pub ticket_no: Option<String>,
}

/// 报告根结构（§10.3，M1 最小分区）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// schema 版本（1）。
    pub schema_version: u32,
    /// 工具版本。
    pub tool_version: String,
    /// 平台。
    pub platform: String,
    /// CPU 架构。
    pub arch: String,
    /// 生成时间（RFC3339）。
    pub generated_at: String,
    /// 工单（独立模式为 null）。
    pub ticket: Option<TicketRef>,
    /// 预检分区。
    pub precheck: PrecheckSection,
    /// 网络分区。
    pub network: NetworkSection,
    /// WiFi 分区（M2 填充，M1 为 null）。
    pub wifi: Option<WifiSection>,
    /// 定位分区（M2 填充，M1 为 null）。
    pub location: Option<Value>,
    /// 系统分区。
    pub system: SystemSection,
    /// 性能分区（T17 填充）。
    pub perf: PerfSection,
    /// Tracert 分区（T17 填充）。
    pub traceroute: Vec<Value>,
    /// 测速分区（T17 填充）。
    pub speed: Option<Value>,
    /// 修复记录（T17 填充）。
    pub fixes: Vec<Value>,
    /// 本地日志分区（取消状态以 stage=collect/msg=cancelled 记录，见 architecture §10.3：
    /// 报告顶层不含 cancelled 键，服务端 API-07 顶层白名单以此为准）。
    pub logs: LogsSection,
}

/// 工单引用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketRef {
    /// 工单号。
    pub no: String,
}

/// 预检分区。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrecheckSection {
    /// 状态。
    pub status: String,
    /// 分类 A/B/C。
    pub classification: String,
    /// 步骤。
    pub steps: Vec<PrecheckStepReport>,
}

/// 预检步骤（报告形态）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrecheckStepReport {
    /// 步骤 key。
    pub key: String,
    /// 是否可达。
    pub ok: bool,
    /// RTT 毫秒。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u64>,
    /// 错误摘要。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 网络分区。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSection {
    /// 接入分类：campus_wifi / campus_wired / not_campus / ap_offline / no_network
    /// （A03：导出报告必须携带，与 collect::full::classify_access 返回值一致）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    /// 网卡列表。
    pub adapters: Vec<ReportAdapter>,
    /// 路由表（T16 填充）。
    pub routes: Vec<Value>,
    /// 代理（T16 填充）。
    pub proxy: Option<Value>,
    /// DNS 分区。
    pub dns: DnsSection,
}

/// 报告网卡。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportAdapter {
    /// 名称。
    pub name: String,
    /// 类型。
    #[serde(rename = "type")]
    pub adapter_type: String,
    /// MAC。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    /// 驱动信息（T16 填充）。
    pub driver: Option<Value>,
    /// 状态。
    pub status: String,
    /// 链路速率（Mbps）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_speed_kbps: Option<u64>,
    /// IPv4 配置。
    pub ipv4: Vec<ReportIpv4>,
    /// IPv6 地址。
    pub ipv6: Vec<String>,
    /// DNS。
    pub dns: Vec<String>,
    /// MTU。
    pub mtu: u32,
    /// 是否虚拟网卡。
    pub is_virtual: bool,
}

/// IPv4 配置（报告形态）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportIpv4 {
    /// 地址。
    pub address: String,
    /// 前缀长度。
    pub prefix: u8,
    /// 网关。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway: Option<String>,
}

/// DNS 分区。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsSection {
    /// 系统/校内 DNS 服务器。
    pub servers: Vec<String>,
    /// 查询结果。
    pub queries: Vec<DnsQueryReport>,
}

/// DNS 查询结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsQueryReport {
    /// 服务器。
    pub server: String,
    /// 是否成功。
    pub ok: bool,
    /// RTT 毫秒。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u64>,
}

/// WiFi 分区（M1 为 null，T16 填充）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiSection {
    /// 扫描状态：ok / denied / no_hardware。
    pub scan_status: String,
    /// 当前 AP（T16 填充）。
    pub current: Option<Value>,
    /// 扫描列表（T16 填充）。
    pub scan: Vec<Value>,
}

/// 系统分区。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemSection {
    /// 系统信息采集失败原因（A06；成功时为 None，UI 据此不渲染 0 值）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collect_error: Option<String>,
    /// 设备信息。
    pub device: DeviceSection,
    /// CPU 信息。
    pub cpu: CpuSection,
    /// 内存总量（MB）。
    pub memory_total_mb: u64,
    /// 系统盘总量（GB）。
    pub disk_total_gb: u64,
    /// 系统盘可用（GB）。
    pub disk_free_gb: u64,
    /// 显卡（T16 填充）。
    pub gpu: Option<String>,
    /// 显示信息。
    pub display: DisplaySection,
    /// 电池信息。
    pub battery: BatterySection,
    /// OS 信息。
    pub os: OsSection,
    /// 时间信息。
    pub time: TimeSection,
}

/// 设备信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSection {
    /// 厂商。
    pub manufacturer: String,
    /// 型号。
    pub model: String,
    /// 设备类型：laptop / desktop / phone。
    pub device_type: String,
}

/// 显示信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplaySection {
    /// 屏幕（如 1920x1080@1）。
    pub screen: String,
    /// 系统语言。
    pub language: String,
}

/// CPU 信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuSection {
    /// 型号。
    pub model: String,
    /// 架构。
    pub arch: String,
    /// 物理核（未知时省略）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cores_physical: Option<u32>,
    /// 逻辑核。
    pub cores_logical: u32,
}

/// 电池信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatterySection {
    /// 是否存在电池。
    pub present: bool,
    /// 电量百分比。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    /// 是否充电。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charging: Option<bool>,
}

/// OS 信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsSection {
    /// 名称。
    pub name: String,
    /// 版本。
    pub version: String,
    /// Build。
    pub build: String,
    /// 是否虚拟机。
    pub vm: bool,
}

/// 时间信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSection {
    /// 时区。
    pub timezone: String,
    /// 本地时间。
    pub local: String,
    /// UTC 偏移（分钟）。
    pub utc_offset_min: i32,
    /// 时钟偏差（T17 填充）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skew_sec: Option<i64>,
    /// 开机时长（秒）。
    pub uptime_seconds: u64,
}

/// 性能分区（T17 填充）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfSection {
    /// 目标统计。
    pub targets: Vec<Value>,
    /// 时钟偏差。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skew_sec: Option<i64>,
}

/// 日志分区。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogsSection {
    /// 步骤日志。
    pub steps: Vec<LogStep>,
}

/// 日志步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogStep {
    /// 相对毫秒。
    pub t: u64,
    /// 阶段。
    pub stage: String,
    /// 摘要（无 PII）。
    pub msg: String,
}

impl Report {
    /// 空报告骨架（无采集数据时使用）。
    pub fn minimal(ticket_no: Option<&str>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            tool_version: TOOL_VERSION.to_string(),
            platform: crate::platform::current().name().to_string(),
            arch: std::env::consts::ARCH.to_string(),
            generated_at: timeutil::now_rfc3339(),
            ticket: ticket_no.map(|no| TicketRef { no: no.to_string() }),
            precheck: PrecheckSection {
                status: "not_collected".to_string(),
                classification: "A".to_string(),
                steps: Vec::new(),
            },
            network: NetworkSection {
                access: None,
                adapters: Vec::new(),
                routes: Vec::new(),
                proxy: None,
                dns: DnsSection {
                    servers: Vec::new(),
                    queries: Vec::new(),
                },
            },
            wifi: None,
            location: None,
            system: SystemSection {
                collect_error: None,
                device: DeviceSection {
                    manufacturer: String::new(),
                    model: String::new(),
                    device_type: "desktop".to_string(),
                },
                cpu: CpuSection {
                    model: String::new(),
                    arch: std::env::consts::ARCH.to_string(),
                    cores_physical: None,
                    cores_logical: 1,
                },
                memory_total_mb: 0,
                disk_total_gb: 0,
                disk_free_gb: 0,
                gpu: None,
                display: DisplaySection {
                    screen: String::new(),
                    language: String::new(),
                },
                battery: BatterySection {
                    present: false,
                    percent: None,
                    charging: None,
                },
                os: OsSection {
                    name: std::env::consts::OS.to_string(),
                    version: String::new(),
                    build: String::new(),
                    vm: false,
                },
                time: TimeSection {
                    timezone: "UTC".to_string(),
                    local: timeutil::now_rfc3339(),
                    utc_offset_min: 0,
                    skew_sec: None,
                    uptime_seconds: 0,
                },
            },
            perf: PerfSection {
                targets: Vec::new(),
                skew_sec: None,
            },
            traceroute: Vec::new(),
            speed: None,
            fixes: Vec::new(),
            logs: LogsSection { steps: Vec::new() },
        }
    }
}

/// 记录采集取消（architecture §10.3 顶层无 cancelled；用 logs 步骤承载该信息）。
fn record_cancelled(report: &mut Report) {
    report.logs.steps.push(LogStep {
        t: 0,
        stage: "collect".to_string(),
        msg: "cancelled".to_string(),
    });
}

/// 组装报告（不裁剪）。
pub fn build_report(input: ReportInput<'_>) -> Report {
    let mut report = Report::minimal(input.ticket_no);
    let Some(snapshot) = input.snapshot else {
        return report;
    };
    if snapshot.cancelled {
        record_cancelled(&mut report);
    }
    if let Some(precheck) = &snapshot.precheck {
        report.precheck = precheck_section(precheck);
    }
    report.network = network_section(snapshot);
    if let Some(system) = &snapshot.system {
        report.system = system_section(system, None);
    }
    report
}

fn precheck_section(precheck: &PrecheckResult) -> PrecheckSection {
    PrecheckSection {
        status: precheck.status.clone(),
        classification: precheck.classification.clone(),
        steps: precheck
            .steps
            .iter()
            .map(|step| PrecheckStepReport {
                key: step.key.clone(),
                ok: step.ok,
                rtt_ms: step.rtt_ms,
                error: step.error.clone(),
            })
            .collect(),
    }
}

fn network_section(snapshot: &CollectSnapshot) -> NetworkSection {
    let adapters = snapshot
        .adapters
        .iter()
        .map(adapter_report)
        .collect::<Vec<_>>();
    let dns_ok = snapshot
        .precheck
        .as_ref()
        .and_then(|precheck| precheck.steps.iter().find(|step| step.key == "campus_dns"))
        .map(|step| (step.ok, step.rtt_ms));
    let queries = snapshot
        .campus_dns
        .iter()
        .map(|server| DnsQueryReport {
            server: server.clone(),
            ok: dns_ok.map(|value| value.0).unwrap_or(false),
            rtt_ms: dns_ok.and_then(|value| value.1),
        })
        .collect();
    NetworkSection {
        // 最小采集快照没有接入分类（collect_full 才有），保持缺省。
        access: None,
        adapters,
        routes: Vec::new(),
        proxy: None,
        dns: DnsSection {
            servers: snapshot.campus_dns.clone(),
            queries,
        },
    }
}

fn adapter_report(adapter: &AdapterSnapshot) -> ReportAdapter {
    ReportAdapter {
        name: adapter.name.clone(),
        adapter_type: adapter.adapter_type.clone(),
        mac: adapter.mac.clone(),
        driver: None,
        status: adapter.status.clone(),
        // A05：下状态/未知网卡的 TransmitLinkSpeed 可能是 0 或 u64::MAX 派生值，
        // 写报告前统一做合理性过滤（异常值不输出）。
        link_speed_kbps: crate::platform::sanitize_link_speed_kbps(adapter.link_speed_kbps),
        ipv4: adapter
            .ipv4
            .iter()
            .map(|config| ReportIpv4 {
                address: config.address.clone(),
                prefix: config.prefix,
                gateway: config.gateway.clone(),
            })
            .collect(),
        ipv6: adapter.ipv6.clone(),
        dns: adapter.dns.clone(),
        mtu: adapter.mtu,
        is_virtual: adapter.is_virtual,
    }
}

fn system_section(system: &SystemSnapshot, collect_error: Option<String>) -> SystemSection {
    SystemSection {
        collect_error,
        device: DeviceSection {
            manufacturer: system.device_manufacturer.clone(),
            model: system.device_model.clone(),
            device_type: system.device_type.clone(),
        },
        cpu: CpuSection {
            model: system.cpu_model.clone(),
            arch: system.arch.clone(),
            cores_physical: system.cpu_cores_physical,
            cores_logical: system.cpu_cores_logical,
        },
        memory_total_mb: system.memory_total_mb,
        disk_total_gb: system.disk_total_gb,
        disk_free_gb: system.disk_free_gb,
        gpu: system.gpu.clone(),
        display: DisplaySection {
            screen: system.display_screen.clone(),
            language: system.language.clone(),
        },
        battery: BatterySection {
            present: system.battery_present,
            percent: system.battery_percent,
            charging: system.battery_charging,
        },
        os: OsSection {
            name: system.os_name.clone(),
            version: system.os_version.clone(),
            build: system.os_build.clone(),
            vm: system.is_vm,
        },
        time: TimeSection {
            timezone: system.timezone.clone(),
            local: system.local_time.clone(),
            utc_offset_min: system.utc_offset_min,
            skew_sec: None,
            uptime_seconds: system.uptime_seconds,
        },
    }
}

/// 摘要与严重级别（客户端先行判定；服务端 analyzer 会再分析，以其为准）。
pub fn summarize(report: &Report) -> (String, String, u64) {
    let failed = report.precheck.steps.iter().filter(|step| !step.ok).count() as u64;
    if report.precheck.status == "not_collected" {
        return (
            "warn".to_string(),
            "未完成预检，报告仅包含基础信息。".to_string(),
            0,
        );
    }
    match report.precheck.classification.as_str() {
        "C" => (
            "bad".to_string(),
            "网络接入层可能有问题：请检查 AP/网线/接口。".to_string(),
            failed,
        ),
        "B" => (
            "warn".to_string(),
            "能连上 AP，但校内服务无法解析/访问：可能是 DNS、代理或时钟设置问题。".to_string(),
            failed,
        ),
        _ => {
            if report.precheck.status == "internet_ok" {
                ("ok".to_string(), "网络各层探测正常。".to_string(), 0)
            } else {
                (
                    "warn".to_string(),
                    "已连上校园网，但无法访问外网：问题可能在出口或认证，不是你的设备配置问题。"
                        .to_string(),
                    failed.max(1),
                )
            }
        }
    }
}

/// 把报告转成 canonical JSON Value。
pub fn report_value(report: &Report) -> Result<Value, AppError> {
    serde_json::to_value(report).map_err(|err| AppError::internal(format!("序列化报告失败: {err}")))
}

/// 组装报告并裁剪到上限（2MB），返回上传/导出所需数据。
pub fn build_trimmed(input: ReportInput<'_>) -> Result<BuiltReport, AppError> {
    let report = build_report(input);
    finalize(report, MAX_REPORT_BYTES)
}

/// 对已组装报告做摘要计算、canonical 编码与裁剪。
pub fn finalize(mut report: Report, max_bytes: usize) -> Result<BuiltReport, AppError> {
    let (verdict_level, summary, issue_count) = summarize(&report);
    let ticket_no = report.ticket.as_ref().map(|ticket| ticket.no.clone());
    let bytes = trim_and_encode(&mut report, max_bytes)?;
    let hash = canonical::sha256_hex(&bytes);
    Ok(BuiltReport {
        bytes,
        hash,
        summary,
        verdict_level,
        issue_count,
        ticket_no,
    })
}

fn trim_and_encode(report: &mut Report, max_bytes: usize) -> Result<Vec<u8>, AppError> {
    loop {
        let value = report_value(report)?;
        let bytes = canonical::canonical_bytes(&value)
            .map_err(|err| AppError::new(codes::EXPORT_FAILED, format!("报告无法编码: {err}")))?;
        if bytes.len() <= max_bytes {
            return Ok(bytes);
        }
        if !apply_one_trim(report) {
            return Err(AppError::new(
                codes::EXPORT_FAILED,
                "报告裁剪后仍超过 2MB 上限",
            ));
        }
    }
}

/// 按优先级执行一次裁剪；返回是否发生了变化（BR-16）。
fn apply_one_trim(report: &mut Report) -> bool {
    if report.logs.steps.len() > 200 {
        report.logs.steps.truncate(200);
        return true;
    }
    if let Some(wifi) = report.wifi.as_mut() {
        if wifi.scan.len() > 50 {
            wifi.scan.truncate(50);
            return true;
        }
    }
    if report.traceroute.len() > 3 {
        report.traceroute.truncate(3);
        return true;
    }
    if !report.logs.steps.is_empty() {
        report.logs.steps.clear();
        return true;
    }
    if !report.perf.targets.is_empty() {
        report.perf.targets.clear();
        return true;
    }
    if let Some(wifi) = report.wifi.as_mut() {
        if !wifi.scan.is_empty() {
            wifi.scan.clear();
            return true;
        }
    }
    if !report.traceroute.is_empty() {
        report.traceroute.clear();
        return true;
    }
    if report.network.adapters.len() > 4 {
        report.network.adapters.truncate(4);
        return true;
    }
    if report.network.adapters.len() > 1 {
        report.network.adapters.truncate(1);
        return true;
    }
    false
}

/// 用全量采集结果填充报告所有分区（T16/T17）。
pub fn build_from_full(
    ticket_no: Option<&str>,
    full: &crate::collect::full::CollectFull,
) -> Report {
    let mut report = Report::minimal(ticket_no);
    if full.cancelled {
        record_cancelled(&mut report);
    }
    report.precheck = precheck_section(&full.precheck);
    report.network = NetworkSection {
        // A03：接入分类必须随导出报告落盘（此前 NetworkSection 无该字段，报告缺失）。
        access: Some(full.network.access.clone()),
        adapters: full
            .network
            .adapters
            .iter()
            .map(|adapter| ReportAdapter {
                name: adapter.name.clone(),
                adapter_type: adapter.adapter_type.clone(),
                mac: adapter.mac.clone(),
                driver: adapter
                    .driver
                    .as_ref()
                    .and_then(|driver| serde_json::to_value(driver).ok()),
                status: adapter.status.clone(),
                // A05：异常链路速率（0 / u64::MAX 派生）不写报告。
                link_speed_kbps: crate::platform::sanitize_link_speed_kbps(adapter.link_speed_kbps),
                ipv4: adapter
                    .ipv4
                    .iter()
                    .map(|address| ReportIpv4 {
                        address: address.clone(),
                        prefix: 0,
                        gateway: adapter.gateway.clone(),
                    })
                    .collect(),
                ipv6: Vec::new(),
                dns: adapter.dns.clone(),
                mtu: adapter.mtu,
                is_virtual: adapter.is_virtual,
            })
            .collect(),
        routes: full
            .network
            .routes
            .iter()
            .filter_map(|route| serde_json::to_value(route).ok())
            .collect(),
        proxy: full
            .network
            .proxy
            .as_ref()
            .and_then(|proxy| serde_json::to_value(proxy).ok()),
        dns: DnsSection {
            servers: full.network.dns.servers.clone(),
            queries: full
                .network
                .dns
                .queries
                .iter()
                .map(|query| DnsQueryReport {
                    server: query.server.clone(),
                    ok: query.ok,
                    rtt_ms: query.rtt_ms,
                })
                .collect(),
        },
    };
    report.wifi = Some(WifiSection {
        scan_status: full.wifi.scan_status.clone(),
        current: full
            .wifi
            .current
            .as_ref()
            .and_then(|current| serde_json::to_value(current).ok()),
        scan: full
            .wifi
            .scan
            .iter()
            .filter_map(|entry| serde_json::to_value(entry).ok())
            .collect(),
    });
    report.location = serde_json::to_value(&full.location).ok();
    // A06：系统快照采集失败时报告带 collect_error，UI 据此不渲染 0 核/0MB/0GB。
    report.system = system_section(&full.system, full.system_collect_error.clone());
    report.perf.targets = full
        .perf
        .targets
        .iter()
        .filter_map(|target| serde_json::to_value(target).ok())
        .collect();
    report.traceroute = full
        .traceroute
        .iter()
        .filter_map(|trace| serde_json::to_value(trace).ok())
        .collect();
    report.speed = serde_json::to_value(&full.speed).ok();
    report.fixes = full.fixes.clone();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{Ipv4Config, SystemSnapshot};
    use crate::probe::precheck::{build_result, PrecheckStep};

    fn adapter(name: &str) -> AdapterSnapshot {
        AdapterSnapshot {
            name: name.to_string(),
            description: "Intel Wi-Fi".to_string(),
            adapter_type: "wifi".to_string(),
            mac: Some("24:EB:16:4C:96:9F".to_string()),
            driver: None,
            status: "up".to_string(),
            link_speed_kbps: Some(866_700),
            mtu: 1500,
            is_virtual: false,
            ipv4: vec![Ipv4Config {
                address: "10.1.2.3".to_string(),
                prefix: 24,
                gateway: Some("10.1.2.1".to_string()),
            }],
            ipv6: vec!["2001:db8::1".to_string()],
            gateways: vec!["10.1.2.1".to_string()],
            dns: vec!["10.2.12.153".to_string()],
            guid: None,
            if_index: 0,
        }
    }

    fn system() -> SystemSnapshot {
        SystemSnapshot {
            os_name: "Windows 11 Pro".to_string(),
            os_version: "10.0.22631".to_string(),
            os_build: "22631.1".to_string(),
            arch: "x86_64".to_string(),
            timezone: "China Standard Time".to_string(),
            local_time: "2026-12-13T10:00:00+08:00".to_string(),
            utc_offset_min: 480,
            uptime_seconds: 1000,
            memory_total_mb: 16384,
            disk_total_gb: 512,
            disk_free_gb: 200,
            battery_present: true,
            battery_percent: Some(80),
            battery_charging: Some(true),
            cpu_model: "Intel Core i7".to_string(),
            cpu_cores_logical: 16,
            cpu_cores_physical: Some(8),
            device_manufacturer: "LENOVO".to_string(),
            device_model: "ThinkPad".to_string(),
            device_type: "laptop".to_string(),
            is_vm: false,
            gpu: Some("Intel Iris Xe".to_string()),
            display_screen: "1920x1080@1".to_string(),
            language: "zh-CN".to_string(),
        }
    }

    fn snapshot() -> CollectSnapshot {
        CollectSnapshot {
            run_id: "run-test".to_string(),
            started_at: "2026-12-13T10:00:00Z".to_string(),
            finished_at: "2026-12-13T10:00:05Z".to_string(),
            cancelled: false,
            precheck: Some(build_result(
                PrecheckStep::ok("gateway", Some(3)),
                PrecheckStep::ok("campus_dns", Some(9)),
                PrecheckStep::ok("campus_site", Some(40)),
                PrecheckStep::failed("internet", "timeout"),
            )),
            adapters: vec![adapter("WLAN"), adapter("Ethernet")],
            system: Some(system()),
            campus_dns: vec!["10.2.12.153".to_string()],
        }
    }

    #[test]
    fn builds_minimal_report_without_collection() {
        let built = build_trimmed(ReportInput {
            ticket_no: Some("ZX-20260308-0001"),
            snapshot: None,
        })
        .expect("组装应成功");
        assert!(built.bytes.len() < MAX_REPORT_BYTES);
        assert_eq!(built.hash.len(), 64);
        assert_eq!(built.ticket_no.as_deref(), Some("ZX-20260308-0001"));
        assert!(!built.summary.is_empty());
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["ticket"]["no"], "ZX-20260308-0001");
        assert!(value["wifi"].is_null());
    }

    #[test]
    fn builds_report_from_snapshot() {
        let snapshot = snapshot();
        let built = build_trimmed(ReportInput {
            ticket_no: Some("ZX-20260308-0001"),
            snapshot: Some(&snapshot),
        })
        .expect("组装应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_eq!(value["precheck"]["classification"], "A");
        assert_eq!(value["precheck"]["status"], "campus_no_internet");
        assert_eq!(value["network"]["adapters"].as_array().unwrap().len(), 2);
        assert_eq!(value["system"]["os"]["vm"], false);
        assert_eq!(value["system"]["memory_total_mb"], 16384);
        assert!(value["perf"]["targets"].as_array().unwrap().is_empty());
        assert_eq!(built.verdict_level, "warn");
        assert_eq!(built.issue_count, 1);
    }

    #[test]
    fn canonical_encoding_rejects_float_and_matches_hash() {
        let built = build_trimmed(ReportInput {
            ticket_no: None,
            snapshot: None,
        })
        .expect("组装应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("JSON");
        let canonical_bytes = canonical::canonical_bytes(&value).expect("禁止 float，必须可编码");
        assert_eq!(canonical_bytes, built.bytes);
        assert_eq!(canonical::sha256_hex(&canonical_bytes), built.hash);
    }

    #[test]
    fn trims_oversized_report_under_limit() {
        let mut report = Report::minimal(None);
        report.logs.steps = (0..200_000u64)
            .map(|index| LogStep {
                t: index,
                stage: "probe".to_string(),
                msg: "日志条目".to_string(),
            })
            .collect();
        report.wifi = Some(WifiSection {
            scan_status: "ok".to_string(),
            current: None,
            scan: (0..2000)
                .map(|index| serde_json::json!({"ssid": format!("sdu-net-{index}"), "rssi_dbm": -50}))
                .collect(),
        });
        let built = finalize(report, MAX_REPORT_BYTES).expect("裁剪应成功");
        assert!(built.bytes.len() <= MAX_REPORT_BYTES);
        let value: Value = serde_json::from_slice(&built.bytes).expect("JSON");
        assert!(value["logs"]["steps"].as_array().unwrap().len() <= 200);
    }

    #[test]
    fn summarizes_classifications() {
        let snapshot = snapshot();
        let report = build_report(ReportInput {
            ticket_no: None,
            snapshot: Some(&snapshot),
        });
        assert_eq!(summarize(&report).0, "warn");

        let mut c_snapshot = snapshot.clone();
        c_snapshot.precheck = Some(build_result(
            PrecheckStep::failed("gateway", "timeout"),
            PrecheckStep::failed("campus_dns", "timeout"),
            PrecheckStep::failed("campus_site", "timeout"),
            PrecheckStep::failed("internet", "timeout"),
        ));
        let report = build_report(ReportInput {
            ticket_no: None,
            snapshot: Some(&c_snapshot),
        });
        assert_eq!(summarize(&report).0, "bad");

        let mut ok_snapshot = snapshot.clone();
        ok_snapshot.precheck = Some(build_result(
            PrecheckStep::ok("gateway", Some(1)),
            PrecheckStep::ok("campus_dns", Some(2)),
            PrecheckStep::ok("campus_site", Some(3)),
            PrecheckStep::ok("internet", Some(4)),
        ));
        let report = build_report(ReportInput {
            ticket_no: None,
            snapshot: Some(&ok_snapshot),
        });
        assert_eq!(summarize(&report).0, "ok");
    }

    #[test]
    fn builds_from_full_with_probe_and_fix_sections() {
        use crate::collect::full::{
            CollectFull, HopStats, PerfSection, PingStats, SpeedResult, TraceResult,
        };
        let full = CollectFull {
            perf: PerfSection {
                targets: vec![PingStats {
                    key: "gateway".to_string(),
                    host: "10.0.0.1".to_string(),
                    method: "icmp".to_string(),
                    sent: 10,
                    received: 9,
                    loss_pct: 10,
                    min_ms: 2,
                    median_ms: 3,
                    p90_ms: 5,
                    max_ms: 8,
                    jitter_ms: 1,
                }],
            },
            traceroute: vec![TraceResult {
                key: "gateway".to_string(),
                target: "10.0.0.1".to_string(),
                family: "v4".to_string(),
                method: "icmp".to_string(),
                reached: true,
                hops: vec![HopStats {
                    ttl: 1,
                    addrs: vec!["10.0.0.1".to_string()],
                    sent: 5,
                    recv: 5,
                    loss_pct: 0,
                    min_ms: 2,
                    median_ms: 3,
                    max_ms: 5,
                    jitter_ms: 1,
                }],
            }],
            speed: SpeedResult {
                status: "ok".to_string(),
                down_kbps: 92_300,
                up_kbps: 8_100,
                ping_ms: 8,
                jitter_ms: 2,
                server: "test.sdu.edu.cn".to_string(),
                elapsed_ms: 10_500,
            },
            fixes: vec![serde_json::json!({
                "key": "dns",
                "result": "changed",
                "restored": false,
            })],
            ..CollectFull::default()
        };
        let built = finalize(
            build_from_full(Some("ZX-20260308-0001"), &full),
            MAX_REPORT_BYTES,
        )
        .expect("组装应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_eq!(value["perf"]["targets"][0]["method"], "icmp");
        assert_eq!(value["perf"]["targets"][0]["loss_pct"], 10);
        assert_eq!(value["traceroute"][0]["family"], "v4");
        assert_eq!(value["traceroute"][0]["hops"][0]["ttl"], 1);
        assert_eq!(value["speed"]["status"], "ok");
        assert_eq!(value["speed"]["down_kbps"], 92_300);
        assert_eq!(value["fixes"][0]["result"], "changed");
        assert!(
            crate::canonical::canonical_bytes(&value).is_ok(),
            "报告禁止 float"
        );
    }

    #[test]
    fn build_from_full_carries_network_access() {
        // A03 回归：人类导出的 report.json 缺失 network.access；build_from_full 必须写入。
        let full = crate::collect::full::CollectFull {
            network: crate::collect::full::NetworkSection {
                access: "not_campus".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let report = build_from_full(Some("ZX-20260308-0001"), &full);
        assert_eq!(report.network.access.as_deref(), Some("not_campus"));

        let built = finalize(report, MAX_REPORT_BYTES).expect("组装应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_eq!(value["network"]["access"], "not_campus");
        assert_eq!(
            value["network"]["adapters"].as_array().map(Vec::len),
            Some(0)
        );

        // 所有 classify_access 返回值都能原样落盘（枚举以实际返回值为准）。
        for access in [
            "campus_wifi",
            "campus_wired",
            "not_campus",
            "ap_offline",
            "no_network",
        ] {
            let full = crate::collect::full::CollectFull {
                network: crate::collect::full::NetworkSection {
                    access: access.to_string(),
                    ..Default::default()
                },
                ..Default::default()
            };
            let value = report_value(&build_from_full(None, &full)).expect("序列化应成功");
            assert_eq!(
                value["network"]["access"], access,
                "access 枚举必须原样写入报告"
            );
        }

        // minimal 路径没有采集接入分类，不输出该键（skip_serializing_if）。
        let minimal = finalize(Report::minimal(None), MAX_REPORT_BYTES).expect("minimal 应成功");
        let value: Value = serde_json::from_slice(&minimal.bytes).expect("报告 JSON");
        assert!(value["network"].get("access").is_none());
    }

    #[test]
    fn build_from_full_filters_abnormal_link_speed() {
        use crate::collect::full::{CollectFull, FullAdapter, NetworkSection};
        fn full_adapter(name: &str, status: &str, link_speed_kbps: Option<u64>) -> FullAdapter {
            FullAdapter {
                name: name.to_string(),
                adapter_type: "ethernet".to_string(),
                mac: None,
                driver: None,
                status: status.to_string(),
                link_speed_kbps,
                ipv4: Vec::new(),
                gateway: None,
                dns: Vec::new(),
                mtu: 1500,
                is_virtual: false,
            }
        }
        let full = CollectFull {
            network: NetworkSection {
                access: "campus_wired".to_string(),
                adapters: vec![
                    // A05 现场报告里的异常值：u64::MAX / 1000。
                    full_adapter("Down-Unknown", "down", Some(18_446_744_073_709_551)),
                    full_adapter("Zero", "down", Some(0)),
                    full_adapter("WLAN", "up", Some(866_700)),
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        let report = build_from_full(None, &full);
        assert_eq!(report.network.adapters[0].link_speed_kbps, None);
        assert_eq!(report.network.adapters[1].link_speed_kbps, None);
        assert_eq!(report.network.adapters[2].link_speed_kbps, Some(866_700));

        let built = finalize(report, MAX_REPORT_BYTES).expect("组装应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        let adapters = value["network"]["adapters"].as_array().expect("网卡数组");
        assert!(
            adapters[0].get("link_speed_kbps").is_none(),
            "异常速率不得写入报告: {}",
            adapters[0]
        );
        assert!(
            adapters[1].get("link_speed_kbps").is_none(),
            "0 速率不得写入报告: {}",
            adapters[1]
        );
        assert_eq!(adapters[2]["link_speed_kbps"], 866_700, "正常速率保留");
    }

    #[test]
    fn build_from_full_carries_system_collect_error() {
        // A06 回归：系统快照采集失败时必须落盘 collect_error（UI 展示失败而非 0 值）。
        let full = crate::collect::full::CollectFull {
            system_collect_error: Some("系统信息采集失败: 平台调用失败".to_string()),
            ..Default::default()
        };
        let report = build_from_full(None, &full);
        assert_eq!(
            report.system.collect_error.as_deref(),
            Some("系统信息采集失败: 平台调用失败")
        );
        let built = finalize(report, MAX_REPORT_BYTES).expect("组装应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_eq!(
            value["system"]["collect_error"],
            "系统信息采集失败: 平台调用失败"
        );

        // 正常采集不输出 collect_error 键。
        let normal = finalize(
            build_from_full(None, &crate::collect::full::CollectFull::default()),
            MAX_REPORT_BYTES,
        )
        .expect("组装应成功");
        let value: Value = serde_json::from_slice(&normal.bytes).expect("报告 JSON");
        assert!(value["system"].get("collect_error").is_none());
    }

    fn assert_top_level_within_whitelist(value: &Value, label: &str) {
        let object = value.as_object().expect("报告必须是 JSON 对象");
        for key in object.keys() {
            assert!(
                ALLOWED_TOP_LEVEL_KEYS.contains(&key.as_str()),
                "{label} 报告顶层出现服务端白名单外键: {key}"
            );
        }
        assert!(
            object.get("cancelled").is_none(),
            "{label} 报告顶层不得输出 cancelled（architecture §10.3 / 服务端白名单）"
        );
    }

    #[test]
    fn top_level_keys_within_server_whitelist() {
        // 1) minimal（未采集）
        let built = finalize(Report::minimal(None), MAX_REPORT_BYTES).expect("minimal 应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_top_level_within_whitelist(&value, "minimal");

        // 2) CollectSnapshot 路径（取消场景：取消状态只能出现在 logs）
        let mut snapshot = snapshot();
        snapshot.cancelled = true;
        let built = build_trimmed(ReportInput {
            ticket_no: Some("ZX-20260308-0001"),
            snapshot: Some(&snapshot),
        })
        .expect("snapshot 报告应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_top_level_within_whitelist(&value, "snapshot");
        assert_eq!(value["logs"]["steps"][0]["msg"], "cancelled");

        // 3) CollectFull 路径（取消场景）
        let full = crate::collect::full::CollectFull {
            cancelled: true,
            ..Default::default()
        };
        let built = finalize(
            build_from_full(Some("ZX-20260308-0001"), &full),
            MAX_REPORT_BYTES,
        )
        .expect("full 报告应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告 JSON");
        assert_top_level_within_whitelist(&value, "full");
        assert!(
            value["logs"]["steps"]
                .as_array()
                .expect("logs.steps 必须是数组")
                .iter()
                .any(|step| step["msg"] == "cancelled"),
            "取消状态应记录到 logs 步骤"
        );
    }

    #[test]
    fn empty_ticket_is_null_in_standalone_mode() {
        let built = build_trimmed(ReportInput {
            ticket_no: None,
            snapshot: None,
        })
        .expect("组装应成功");
        let value: Value = serde_json::from_slice(&built.bytes).expect("JSON");
        assert!(value["ticket"].is_null());
    }
}
