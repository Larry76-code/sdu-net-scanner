//! 快速修复子系统（architecture §7，ipc-contract §2A.2/§2A.3）：时钟 / 代理 / DNS。
//!
//! 通用流程（BR-20）：检测 -> 用户选择 -> 需要提权则经自研助手（--privileged-helper）执行
//! -> 验证 -> 失败/取消回滚原值。保存原值、不改无关系统设置、不写密钥。
//! 提权助手协议见 helper.rs；参数/结果全部整数与字符串，禁止 float（D38）。

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::platform::ProxyInfo;
use helper::{HelperOp, HelperOutcome};

pub mod clock;
pub mod dns;
pub mod helper;
pub mod proxy;

/// 选项：跳过（用户选择暂不修复）。
pub const OPTION_SKIP: &str = "skip";
/// 选项：引导（Android/无提权能力平台只检测+引导）。
pub const OPTION_GUIDE: &str = "guide";

/// 修复项可选项（ipc-contract §2A.2）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixOption {
    /// 选项 id。
    pub id: String,
    /// 展示文案。
    pub label: String,
    /// 需要用户输入的格式提示（如 host:port / ip）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires_value: Option<String>,
    /// 可选值列表（如 DNS 预设）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<String>>,
}

impl FixOption {
    /// 普通选项。
    pub fn new(id: &str, label: &str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            requires_value: None,
            values: None,
        }
    }

    /// 需要输入值的选项。
    pub fn with_value(id: &str, label: &str, requires_value: &str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            requires_value: Some(requires_value.to_string()),
            values: None,
        }
    }

    /// 带候选值的选项（DNS 预设）。
    pub fn with_values(id: &str, label: &str, values: Vec<String>) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            requires_value: None,
            values: Some(values),
        }
    }

    /// 无提权能力平台的引导选项。
    pub fn guide() -> Self {
        Self::new(OPTION_GUIDE, "去设置中修改")
    }
}

/// 单个修复项检测结果（ipc-contract §2A.2）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixItem {
    /// 修复项 key：clock / proxy / dns。
    pub key: String,
    /// 是否异常。
    pub abnormal: bool,
    /// 检测值（对象，禁止 float）。
    pub detected: Value,
    /// 是否需要提权。
    pub needs_privilege: bool,
    /// 可选修复方式。
    pub options: Vec<FixOption>,
}

/// fix_apply 请求（ipc-contract §2A.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixApplyRequest {
    /// 修复项 key。
    pub key: String,
    /// 选项 id。
    pub option_id: String,
    /// 用户输入值（如 host:port / ip）。
    pub value: Option<String>,
}

/// fix_apply 结果（result 六值：fixed/changed/disabled/failed/denied/skipped）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixApplyResult {
    /// 修复项 key。
    pub key: String,
    /// 结果。
    pub result: String,
    /// 说明。
    pub detail: String,
    /// 原始值（报告 fixes.original）。
    pub original: Value,
    /// 是否已回滚到原值。
    pub restored: bool,
}

/// 构造修复结果。
pub fn make_result(
    key: &str,
    result: &str,
    detail: impl Into<String>,
    original: Value,
    restored: bool,
) -> FixApplyResult {
    FixApplyResult {
        key: key.to_string(),
        result: result.to_string(),
        detail: detail.into(),
        original,
        restored,
    }
}

/// 修复环境异步返回类型。
pub type FixFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 修复环境抽象（单元/组件测试注入 mock，不触碰真实系统设置）。
pub trait FixEnvironment: Send + Sync {
    /// 当前平台是否支持提权修复（Android/macOS Step1 为 false → 只检测+引导）。
    fn can_elevate(&self) -> bool;
    /// 本地当前时间（epoch 秒）。
    fn now_unix(&self) -> i64;
    /// 服务器时间（HTTP Date / NTP）；不可用返回 None。
    fn server_unix(&self) -> FixFuture<'_, Option<i64>>;
    /// 当前代理配置（未启用返回 None）。
    fn proxy(&self) -> Option<ProxyInfo>;
    /// 系统 DNS 服务器列表。
    fn dns_servers(&self) -> Vec<String>;
    /// 用于设置 DNS 的主网卡接口 GUID。
    fn adapter_guid(&self) -> Option<String>;
    /// 代理可达性（TCP + HTTP CONNECT）。
    fn probe_proxy(&self, host: String, port: u16) -> FixFuture<'_, bool>;
    /// 指定 DNS 服务器可用性（UDP/TCP 53 查询）。
    fn probe_dns(&self, server: String) -> FixFuture<'_, bool>;
    /// 系统解析验证（修复后复测）。
    fn verify_resolution(&self) -> FixFuture<'_, bool>;
    /// 经提权助手应用白名单操作。
    fn apply_privileged(&self, op: HelperOp) -> FixFuture<'_, HelperOutcome>;
}

/// 检测全部修复项（顺序固定：clock / proxy / dns）。
pub async fn detect_all(env: &dyn FixEnvironment) -> Vec<FixItem> {
    vec![
        clock::detect(env).await,
        proxy::detect(env).await,
        dns::detect(env).await,
    ]
}

/// 当前值（报告 fixes.original / skip 记录）。
pub async fn current_value(env: &dyn FixEnvironment, key: &str) -> Value {
    match key {
        clock::KEY => {
            let now = env.now_unix();
            let server = env.server_unix().await;
            json!({"skew_sec": server.map(|value| value - now).unwrap_or(0)})
        }
        proxy::KEY => proxy::original_value(env.proxy().as_ref()),
        dns::KEY => json!({"servers": env.dns_servers()}),
        _ => Value::Null,
    }
}

/// 应用修复（skip 直接记录未修复；其余按 key 分派）。
pub async fn apply(env: &dyn FixEnvironment, request: &FixApplyRequest) -> FixApplyResult {
    if request.option_id == OPTION_SKIP {
        let original = current_value(env, &request.key).await;
        return make_result(
            &request.key,
            "skipped",
            "用户已跳过该修复项，未修改系统设置",
            original,
            false,
        );
    }
    match request.key.as_str() {
        clock::KEY => clock::apply(env, request).await,
        proxy::KEY => proxy::apply(env, request).await,
        dns::KEY => dns::apply(env, request).await,
        other => {
            let original = current_value(env, other).await;
            make_result(
                other,
                "failed",
                format!("未知修复项: {other}"),
                original,
                false,
            )
        }
    }
}

async fn http_date(client: &reqwest::Client, url: &str) -> Option<i64> {
    let response = client
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    let value = response
        .headers()
        .get(reqwest::header::DATE)?
        .to_str()
        .ok()?;
    let datetime =
        time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc2822).ok()?;
    Some(datetime.unix_timestamp())
}

async fn server_time(client: &reqwest::Client) -> Option<i64> {
    for url in ["https://test.sdu.edu.cn/", "https://www.sdu.edu.cn/"] {
        if let Some(value) = http_date(client, url).await {
            return Some(value);
        }
    }
    None
}

fn system_dns_servers() -> Vec<String> {
    let mut servers = Vec::new();
    if let Ok(adapters) = crate::platform::current().adapters() {
        for adapter in adapters.iter().filter(|adapter| adapter.status == "up") {
            for server in &adapter.dns {
                if !servers.contains(server) {
                    servers.push(server.clone());
                }
            }
        }
    }
    servers
}

fn primary_adapter_guid() -> Option<String> {
    let adapters = crate::platform::current().adapters().ok()?;
    let find = |allow_virtual: bool| {
        adapters
            .iter()
            .filter(|adapter| adapter.status == "up" && (allow_virtual || !adapter.is_virtual))
            .find_map(|adapter| adapter.guid.clone())
    };
    find(false).or_else(|| find(true))
}

/// 真实修复环境（Windows：平台 API + 自研提权助手；其它平台只检测+引导）。
pub struct SystemFixEnvironment {
    http: reqwest::Client,
}

impl SystemFixEnvironment {
    /// 创建真实修复环境（复用应用 HTTP 客户端）。
    pub fn new(http: reqwest::Client) -> Self {
        Self { http }
    }
}

impl FixEnvironment for SystemFixEnvironment {
    fn can_elevate(&self) -> bool {
        cfg!(target_os = "windows")
    }

    fn now_unix(&self) -> i64 {
        time::OffsetDateTime::now_utc().unix_timestamp()
    }

    fn server_unix(&self) -> FixFuture<'_, Option<i64>> {
        Box::pin(async move { server_time(&self.http).await })
    }

    fn proxy(&self) -> Option<ProxyInfo> {
        crate::platform::current().proxy_info()
    }

    fn dns_servers(&self) -> Vec<String> {
        system_dns_servers()
    }

    fn adapter_guid(&self) -> Option<String> {
        primary_adapter_guid()
    }

    fn probe_proxy(&self, host: String, port: u16) -> FixFuture<'_, bool> {
        Box::pin(async move {
            let info = ProxyInfo {
                enabled: true,
                proxy_type: "http".to_string(),
                host,
                port,
                pac: String::new(),
                sources: Vec::new(),
                reachable: None,
            };
            crate::collect::full::probe_proxy(&info)
                .await
                .unwrap_or(false)
        })
    }

    fn probe_dns(&self, server: String) -> FixFuture<'_, bool> {
        Box::pin(async move {
            let Ok(address) = server.parse::<std::net::Ipv4Addr>() else {
                return false;
            };
            crate::probe::dns::query_a(address, dns::VERIFY_DOMAIN, Duration::from_secs(2))
                .await
                .is_ok()
        })
    }

    fn verify_resolution(&self) -> FixFuture<'_, bool> {
        Box::pin(async move {
            tokio::net::lookup_host((dns::VERIFY_DOMAIN, 443))
                .await
                .is_ok()
        })
    }

    fn apply_privileged(&self, op: HelperOp) -> FixFuture<'_, HelperOutcome> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || helper::run_elevated(&op))
                .await
                .unwrap_or_else(|err| HelperOutcome::Failed(format!("提权助手任务失败: {err}")))
        })
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Mutex;

    use super::helper::{HelperOp, HelperOutcome};
    use super::*;
    use crate::platform::ProxyInfo;

    /// 可脚本化的修复环境 mock（不触碰真实系统设置）。
    pub struct MockEnvironment {
        can_elevate: bool,
        now: Mutex<i64>,
        server: Mutex<Option<i64>>,
        proxy: Mutex<Option<ProxyInfo>>,
        dns: Mutex<Vec<String>>,
        guid: Option<String>,
        proxy_reachable: Mutex<bool>,
        dns_reachable: Mutex<bool>,
        resolution_ok: Mutex<bool>,
        outcome: Mutex<HelperOutcome>,
        apply_effective: bool,
        applied: Mutex<Vec<HelperOp>>,
    }

    impl MockEnvironment {
        /// 默认：有提权能力、时钟正常、无代理、无 DNS 记录、验证均通过。
        pub fn new() -> Self {
            Self {
                can_elevate: true,
                now: Mutex::new(1_700_000_000),
                server: Mutex::new(Some(1_700_000_000)),
                proxy: Mutex::new(None),
                dns: Mutex::new(Vec::new()),
                guid: None,
                proxy_reachable: Mutex::new(true),
                dns_reachable: Mutex::new(true),
                resolution_ok: Mutex::new(true),
                outcome: Mutex::new(HelperOutcome::Ok),
                apply_effective: true,
                applied: Mutex::new(Vec::new()),
            }
        }

        pub fn with_elevation(mut self) -> Self {
            self.can_elevate = true;
            self
        }

        pub fn without_elevation(mut self) -> Self {
            self.can_elevate = false;
            self
        }

        pub fn with_clock(mut self, now: i64, server: Option<i64>) -> Self {
            *self.now.get_mut().expect("锁") = now;
            *self.server.get_mut().expect("锁") = server;
            self
        }

        pub fn with_proxy(mut self, proxy: ProxyInfo) -> Self {
            *self.proxy.get_mut().expect("锁") = Some(proxy);
            self
        }

        pub fn with_dns(mut self, servers: Vec<String>) -> Self {
            *self.dns.get_mut().expect("锁") = servers;
            self
        }

        pub fn with_guid(mut self, guid: String) -> Self {
            self.guid = Some(guid);
            self
        }

        pub fn with_proxy_reachable(mut self, reachable: bool) -> Self {
            *self.proxy_reachable.get_mut().expect("锁") = reachable;
            self
        }

        pub fn with_dns_reachable(mut self, reachable: bool) -> Self {
            *self.dns_reachable.get_mut().expect("锁") = reachable;
            self
        }

        pub fn with_resolution(mut self, ok: bool) -> Self {
            *self.resolution_ok.get_mut().expect("锁") = ok;
            self
        }

        pub fn with_outcome(mut self, outcome: HelperOutcome) -> Self {
            *self.outcome.get_mut().expect("锁") = outcome;
            self
        }

        pub fn without_apply_effect(mut self) -> Self {
            self.apply_effective = false;
            self
        }

        pub fn applied_ops(&self) -> Vec<HelperOp> {
            self.applied.lock().expect("锁").clone()
        }
    }

    impl Default for MockEnvironment {
        fn default() -> Self {
            Self::new()
        }
    }

    impl FixEnvironment for MockEnvironment {
        fn can_elevate(&self) -> bool {
            self.can_elevate
        }

        fn now_unix(&self) -> i64 {
            *self.now.lock().expect("锁")
        }

        fn server_unix(&self) -> FixFuture<'_, Option<i64>> {
            let value = *self.server.lock().expect("锁");
            Box::pin(async move { value })
        }

        fn proxy(&self) -> Option<ProxyInfo> {
            self.proxy.lock().expect("锁").clone()
        }

        fn dns_servers(&self) -> Vec<String> {
            self.dns.lock().expect("锁").clone()
        }

        fn adapter_guid(&self) -> Option<String> {
            self.guid.clone()
        }

        fn probe_proxy(&self, _host: String, _port: u16) -> FixFuture<'_, bool> {
            let value = *self.proxy_reachable.lock().expect("锁");
            Box::pin(async move { value })
        }

        fn probe_dns(&self, _server: String) -> FixFuture<'_, bool> {
            let value = *self.dns_reachable.lock().expect("锁");
            Box::pin(async move { value })
        }

        fn verify_resolution(&self) -> FixFuture<'_, bool> {
            let value = *self.resolution_ok.lock().expect("锁");
            Box::pin(async move { value })
        }

        fn apply_privileged(&self, op: HelperOp) -> FixFuture<'_, HelperOutcome> {
            self.applied.lock().expect("锁").push(op.clone());
            let outcome = self.outcome.lock().expect("锁").clone();
            if outcome == HelperOutcome::Ok && self.apply_effective {
                match &op {
                    HelperOp::SetTime { epoch_secs } => {
                        *self.now.lock().expect("锁") = *epoch_secs;
                    }
                    HelperOp::SetProxy {
                        enabled,
                        server,
                        pac,
                    } => {
                        let next = if *enabled {
                            let text = server.clone().unwrap_or_default();
                            let (host, port) = proxy::parse_host_port(&text)
                                .unwrap_or_else(|_| ("127.0.0.1".to_string(), 1));
                            Some(ProxyInfo {
                                enabled: true,
                                proxy_type: if pac.is_some() {
                                    "pac".to_string()
                                } else {
                                    "http".to_string()
                                },
                                host,
                                port,
                                pac: pac.clone().unwrap_or_default(),
                                sources: Vec::new(),
                                reachable: None,
                            })
                        } else {
                            None
                        };
                        *self.proxy.lock().expect("锁") = next;
                    }
                    HelperOp::SetDns { servers, .. } => {
                        *self.dns.lock().expect("锁") = servers.clone();
                    }
                }
            }
            Box::pin(async move { outcome })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::MockEnvironment;
    use super::*;

    #[tokio::test]
    async fn detect_all_returns_three_fixed_keys_in_order() {
        let env = MockEnvironment::new()
            .with_dns(Vec::new())
            .with_dns_reachable(false);
        let items = detect_all(&env).await;
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].key, clock::KEY);
        assert_eq!(items[1].key, proxy::KEY);
        assert_eq!(items[2].key, dns::KEY);
        assert!(!items[0].abnormal);
        assert!(items[2].abnormal);
    }

    #[tokio::test]
    async fn fix_items_serialize_to_contract_shape() {
        let env = MockEnvironment::new()
            .with_dns(Vec::new())
            .with_dns_reachable(false)
            .with_guid("{4D36E972-E325-11CE-BFC1-08002BE10318}".to_string())
            .with_elevation();
        let items = detect_all(&env).await;
        let value = serde_json::to_value(&items).expect("可序列化");
        let array = value.as_array().expect("必须是数组");
        assert_eq!(array.len(), 3);
        let clock_item = &array[0];
        assert_eq!(clock_item["key"], "clock");
        assert_eq!(clock_item["abnormal"], false);
        assert!(clock_item["detected"]["skew_sec"].is_i64());
        assert!(clock_item["needs_privilege"].is_boolean());
        let proxy_item = &array[1];
        assert_eq!(proxy_item["key"], "proxy");
        assert_eq!(proxy_item["detected"]["enabled"], false);
        let dns_item = &array[2];
        assert_eq!(dns_item["key"], "dns");
        assert_eq!(dns_item["detected"]["ok"], false);
        assert_eq!(dns_item["options"][0]["id"], dns::OPTION_PRESET);
        assert!(dns_item["options"][0]["values"].is_array());
        assert_eq!(dns_item["options"][1]["requires_value"], "ip");
        assert_eq!(dns_item["needs_privilege"], true);
    }

    #[tokio::test]
    async fn skip_records_original_without_applying() {
        let env = MockEnvironment::new().with_dns(vec!["10.2.12.153".to_string()]);
        let request = FixApplyRequest {
            key: dns::KEY.to_string(),
            option_id: OPTION_SKIP.to_string(),
            value: None,
        };
        let result = apply(&env, &request).await;
        assert_eq!(result.result, "skipped");
        assert!(!result.restored);
        assert_eq!(result.original["servers"][0], "10.2.12.153");
        assert!(env.applied_ops().is_empty());
    }

    #[tokio::test]
    async fn unknown_key_fails_with_original_value() {
        let env = MockEnvironment::new();
        let request = FixApplyRequest {
            key: "bogus".to_string(),
            option_id: "fix".to_string(),
            value: None,
        };
        let result = apply(&env, &request).await;
        assert_eq!(result.result, "failed");
        assert!(result.detail.contains("未知修复项"));
        assert!(env.applied_ops().is_empty());
    }

    #[test]
    fn system_environment_reflects_platform_capability() {
        let client = reqwest::Client::new();
        let env = SystemFixEnvironment::new(client);
        assert_eq!(env.can_elevate(), cfg!(target_os = "windows"));
    }
}
