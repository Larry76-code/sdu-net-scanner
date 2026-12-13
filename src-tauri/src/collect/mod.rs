//! 信息采集子系统（T13 实现最小采集；T16 扩展 WiFi/定位/驱动/代理）。
//!
//! T12 先定义报告组装所需的采集快照类型；T13 填充真实采集与 IPC 命令。

pub mod full;

use serde::{Deserialize, Serialize};

use crate::platform::{AdapterSnapshot, SystemSnapshot};
use crate::probe::precheck::PrecheckResult;

/// 一次最小采集的快照（报告组装 + IPC 返回的数据源）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectSnapshot {
    /// run_id（run-<uuid>）。
    pub run_id: String,
    /// 开始时间（RFC3339）。
    pub started_at: String,
    /// 结束时间（RFC3339）。
    pub finished_at: String,
    /// 是否被取消（M1 恒 false，T18 支持取消）。
    pub cancelled: bool,
    /// 预检结果。
    pub precheck: Option<PrecheckResult>,
    /// 网卡快照。
    pub adapters: Vec<AdapterSnapshot>,
    /// 系统信息快照。
    pub system: Option<SystemSnapshot>,
    /// 校内 DNS（来自配置或默认值），用于报告 network.dns.servers。
    pub campus_dns: Vec<String>,
}

impl CollectSnapshot {
    /// 空快照（未采集时报告组装用）。
    pub fn empty() -> Self {
        let now = crate::timeutil::now_rfc3339();
        Self {
            run_id: "run-empty".to_string(),
            started_at: now.clone(),
            finished_at: now,
            cancelled: false,
            precheck: None,
            adapters: Vec::new(),
            system: None,
            campus_dns: Vec::new(),
        }
    }
}
use std::net::Ipv4Addr;

use uuid::Uuid;

use crate::config::ConfigPayload;
use crate::ipc::{codes, AppError};
use crate::platform::Platform;
use crate::probe::precheck::{self, PrecheckProbe};

/// 默认校内 DNS。
pub const DEFAULT_CAMPUS_DNS: &str = "10.2.12.153";
/// 默认校内站点（任一可达即视为校内服务可达）。
pub const DEFAULT_CAMPUS_SITES: [&str; 2] = ["https://www.sdu.edu.cn/", "https://test.sdu.edu.cn/"];
/// 默认公网站点（参考）。
pub const DEFAULT_INTERNET_SITES: [&str; 1] = ["https://www.baidu.com/"];

/// 预检/采集目标（来自签名配置快照，缺省用内置默认值）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkTargets {
    /// 校内 DNS。
    pub campus_dns: Vec<Ipv4Addr>,
    /// 校内站点。
    pub campus_sites: Vec<String>,
    /// 公网站点。
    pub internet_sites: Vec<String>,
}

impl Default for NetworkTargets {
    fn default() -> Self {
        Self {
            campus_dns: vec![DEFAULT_CAMPUS_DNS.parse().expect("内置 DNS 合法")],
            campus_sites: DEFAULT_CAMPUS_SITES
                .iter()
                .map(|site| site.to_string())
                .collect(),
            internet_sites: DEFAULT_INTERNET_SITES
                .iter()
                .map(|site| site.to_string())
                .collect(),
        }
    }
}

impl NetworkTargets {
    /// 从签名配置解析目标（非法项忽略并回退默认值）。
    pub fn from_payload(payload: &ConfigPayload) -> Self {
        let mut targets = Self::default();
        let dns: Vec<Ipv4Addr> = payload
            .network
            .campus_dns
            .iter()
            .filter_map(|server| server.parse::<Ipv4Addr>().ok())
            .collect();
        if !dns.is_empty() {
            targets.campus_dns = dns;
        }
        let ping_targets: Vec<String> = payload
            .targets
            .ping
            .iter()
            .filter_map(|target| {
                if target.host.contains('.') {
                    Some(if target.host.starts_with("http") {
                        target.host.clone()
                    } else {
                        format!("https://{}/", target.host)
                    })
                } else {
                    None
                }
            })
            .collect();
        // M1 仅使用内置校内站点；配置中的 ping 目标在 T17 用于延迟探测。
        let _ = ping_targets;
        targets
    }
}

/// 选择默认网关：优先已连接的物理网卡（非虚拟/VPN）IPv4 网关。
pub fn select_gateway(adapters: &[AdapterSnapshot]) -> Option<Ipv4Addr> {
    let parse = |adapter: &AdapterSnapshot| -> Option<Ipv4Addr> {
        adapter
            .ipv4
            .iter()
            .filter_map(|config| config.gateway.as_deref())
            .find_map(|gateway| gateway.parse::<Ipv4Addr>().ok())
            .or_else(|| {
                adapter
                    .gateways
                    .iter()
                    .filter(|gateway| !gateway.contains(':'))
                    .find_map(|gateway| gateway.parse::<Ipv4Addr>().ok())
            })
    };
    adapters
        .iter()
        .filter(|adapter| adapter.status == "up" && !adapter.is_virtual)
        .find_map(parse)
        .or_else(|| {
            adapters
                .iter()
                .filter(|adapter| adapter.status == "up")
                .find_map(parse)
        })
}

/// 生成 run_id（run-<8 位十六进制>）。
pub fn new_run_id() -> String {
    let simple = Uuid::new_v4().simple().to_string();
    format!("run-{}", &simple[..8])
}

/// 最小采集：网卡 + 预检 + 系统信息（T13）。
///
/// 进度事件阶段固定为 precheck / adapters / system / done（ipc-contract §2.6）。
pub async fn collect_minimal<P: Platform + ?Sized, B: PrecheckProbe + ?Sized>(
    platform: &P,
    prober: &B,
    targets: &NetworkTargets,
    run_id: String,
    progress: &(dyn Fn(&str, u8, &str) + Sync),
) -> Result<CollectSnapshot, AppError> {
    let started_at = crate::timeutil::now_rfc3339();
    progress("precheck", 5, "正在检查网络连通性…");

    let adapters = platform
        .adapters()
        .map_err(|err| AppError::new(codes::COLLECT_FAILED, err.to_string()))?;
    let gateway = select_gateway(&adapters);
    progress("precheck", 20, "正在探测网关/校内服务/公网…");

    let precheck = precheck::run_precheck(
        prober,
        gateway,
        targets.campus_dns.clone(),
        targets.campus_sites.clone(),
        targets.internet_sites.clone(),
    )
    .await;
    progress("precheck", 55, "预检完成");

    progress("adapters", 65, "正在读取网卡信息…");
    progress("system", 80, "正在读取系统信息…");
    let system = platform
        .system_snapshot()
        .map_err(|err| AppError::new(codes::COLLECT_FAILED, err.to_string()))?;
    let finished_at = crate::timeutil::now_rfc3339();
    progress("done", 100, "采集完成");

    let _ = crate::log::write_event(
        "info",
        "stage",
        &[
            ("stage", "collect"),
            ("classification", &precheck.classification),
        ],
    );

    Ok(CollectSnapshot {
        run_id,
        started_at,
        finished_at,
        cancelled: false,
        precheck: Some(precheck),
        adapters,
        system: Some(system),
        campus_dns: targets.campus_dns.iter().map(ToString::to_string).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{Ipv4Config, PlatformError, SystemSnapshot};
    use crate::probe::precheck::{PrecheckProbe, ProbeFuture};
    use std::sync::Mutex;

    fn adapter(name: &str, adapter_type: &str, is_virtual: bool, gateway: &str) -> AdapterSnapshot {
        AdapterSnapshot {
            name: name.to_string(),
            description: name.to_string(),
            adapter_type: adapter_type.to_string(),
            mac: Some("24:EB:16:4C:96:9F".to_string()),
            driver: None,
            status: "up".to_string(),
            link_speed_kbps: Some(866_700),
            mtu: 1500,
            is_virtual,
            ipv4: vec![Ipv4Config {
                address: "10.1.2.3".to_string(),
                prefix: 24,
                gateway: Some(gateway.to_string()),
            }],
            ipv6: Vec::new(),
            gateways: vec![gateway.to_string()],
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

    struct MockPlatform {
        adapters: Vec<AdapterSnapshot>,
    }

    impl Platform for MockPlatform {
        fn name(&self) -> &'static str {
            "mock"
        }

        fn adapters(&self) -> Result<Vec<AdapterSnapshot>, PlatformError> {
            Ok(self.adapters.clone())
        }

        fn system_snapshot(&self) -> Result<SystemSnapshot, PlatformError> {
            Ok(system())
        }
    }

    struct MockProbe {
        gateway: bool,
        dns: bool,
        site: bool,
        internet: bool,
        calls: Mutex<Vec<&'static str>>,
    }

    impl PrecheckProbe for MockProbe {
        fn gateway(&self, _gateway: Option<Ipv4Addr>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("gateway");
                if self.gateway {
                    precheck::PrecheckStep::ok("gateway", Some(2))
                } else {
                    precheck::PrecheckStep::failed("gateway", "timeout")
                }
            })
        }

        fn campus_dns(&self, _servers: Vec<Ipv4Addr>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("campus_dns");
                if self.dns {
                    precheck::PrecheckStep::ok("campus_dns", Some(8))
                } else {
                    precheck::PrecheckStep::failed("campus_dns", "timeout")
                }
            })
        }

        fn campus_site(&self, _sites: Vec<String>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("campus_site");
                if self.site {
                    precheck::PrecheckStep::ok("campus_site", Some(30))
                } else {
                    precheck::PrecheckStep::failed("campus_site", "timeout")
                }
            })
        }

        fn internet(&self, _sites: Vec<String>) -> ProbeFuture<'_> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("internet");
                if self.internet {
                    precheck::PrecheckStep::ok("internet", Some(20))
                } else {
                    precheck::PrecheckStep::failed("internet", "timeout")
                }
            })
        }
    }

    fn mock_probe(gateway: bool, dns: bool, site: bool, internet: bool) -> MockProbe {
        MockProbe {
            gateway,
            dns,
            site,
            internet,
            calls: Mutex::new(Vec::new()),
        }
    }

    #[tokio::test]
    async fn collects_snapshot_with_precheck_a() {
        let platform = MockPlatform {
            adapters: vec![adapter("WLAN", "wifi", false, "10.1.2.1")],
        };
        let probe = mock_probe(true, true, true, false);
        let stages = Mutex::new(Vec::new());
        let progress = |stage: &str, pct: u8, _message: &str| {
            stages.lock().unwrap().push((stage.to_string(), pct));
        };
        let snapshot = collect_minimal(
            &platform,
            &probe,
            &NetworkTargets::default(),
            "run-test".to_string(),
            &progress,
        )
        .await
        .expect("采集应成功");

        assert_eq!(snapshot.run_id, "run-test");
        assert_eq!(snapshot.adapters.len(), 1);
        assert_eq!(snapshot.campus_dns, vec!["10.2.12.153".to_string()]);
        let precheck = snapshot.precheck.expect("必须有预检");
        assert_eq!(precheck.classification, "A");
        assert_eq!(precheck.status, "campus_no_internet");
        assert_eq!(
            snapshot.system.expect("必须有系统信息").os_name,
            "Windows 11 Pro"
        );

        let calls = probe.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec!["gateway", "campus_dns", "campus_site", "internet"]
        );
        let stages = stages.lock().unwrap().clone();
        let stage_names: Vec<&str> = stages
            .iter()
            .map(|(stage, _)| stage.as_str())
            .collect::<Vec<_>>();
        assert!(stage_names.contains(&"precheck"));
        assert!(stage_names.contains(&"adapters"));
        assert!(stage_names.contains(&"system"));
        assert_eq!(
            stages.last().map(|(stage, pct)| (stage.as_str(), *pct)),
            Some(("done", 100))
        );
    }

    #[tokio::test]
    async fn collects_snapshot_with_precheck_c_when_gateway_down() {
        let platform = MockPlatform {
            adapters: vec![adapter("WLAN", "wifi", false, "10.1.2.1")],
        };
        let probe = mock_probe(false, false, false, false);
        let snapshot = collect_minimal(
            &platform,
            &probe,
            &NetworkTargets::default(),
            "run-c".to_string(),
            &|_, _, _| {},
        )
        .await
        .expect("采集应成功");
        assert_eq!(snapshot.precheck.as_ref().unwrap().classification, "C");
    }

    #[test]
    fn selects_gateway_preferring_physical_adapter() {
        let adapters = vec![
            adapter("VPN", "vpn", true, "172.16.0.1"),
            adapter("WLAN", "wifi", false, "10.1.2.1"),
        ];
        assert_eq!(select_gateway(&adapters), Some("10.1.2.1".parse().unwrap()));
        assert_eq!(select_gateway(&[]), None);
    }

    #[test]
    fn targets_from_payload_uses_config_dns() {
        let payload_value = crate::config::test_support::base_payload();
        let payload: ConfigPayload =
            serde_json::from_value(payload_value).expect("payload 应可解析");
        let targets = NetworkTargets::from_payload(&payload);
        assert_eq!(
            targets.campus_dns,
            vec!["10.2.12.153".parse::<Ipv4Addr>().unwrap()]
        );
        assert!(!targets.campus_sites.is_empty());
    }

    #[test]
    fn generated_run_id_has_prefix() {
        let run_id = new_run_id();
        assert!(run_id.starts_with("run-"));
        assert_eq!(run_id.len(), 12);
    }

    #[test]
    fn collect_snapshot_feeds_report_sections() {
        let platform = MockPlatform {
            adapters: vec![adapter("WLAN", "wifi", false, "10.1.2.1")],
        };
        let probe = mock_probe(true, true, true, false);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("构建测试 runtime");
        let snapshot = runtime
            .block_on(collect_minimal(
                &platform,
                &probe,
                &NetworkTargets::default(),
                "run-report".to_string(),
                &|_, _, _| {},
            ))
            .expect("采集应成功");
        let built = crate::report::build_trimmed(crate::report::ReportInput {
            ticket_no: Some("ZX-20260308-0001"),
            snapshot: Some(&snapshot),
        })
        .expect("报告组装应成功");
        let value: serde_json::Value =
            serde_json::from_slice(&built.bytes).expect("报告必须是合法 JSON");
        assert_eq!(value["precheck"]["classification"], "A");
        assert_eq!(value["network"]["adapters"].as_array().unwrap().len(), 1);
        assert_eq!(value["network"]["dns"]["servers"][0], "10.2.12.153");
        assert_eq!(value["system"]["os"]["name"], "Windows 11 Pro");
        assert!(built.bytes.len() < crate::report::MAX_REPORT_BYTES);
    }

    #[test]
    #[ignore = "真机功能验证：需要本机存在带默认网关的网卡（T13 手工执行）"]
    fn collects_real_gateway_on_windows() {
        let adapters = crate::platform::current()
            .adapters()
            .expect("网卡采集应成功");
        let gateway = select_gateway(&adapters).expect("真机应能选出默认网关");
        assert!(!gateway.is_unspecified());
        let system = crate::platform::current()
            .system_snapshot()
            .expect("系统信息应成功");
        assert!(system.memory_total_mb > 0);
        println!(
            "real adapters={}, gateway={gateway}, os={} {}",
            adapters.len(),
            system.os_name,
            system.os_version
        );
    }
}
