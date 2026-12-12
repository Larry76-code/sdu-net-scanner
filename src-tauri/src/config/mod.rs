//! 配置子系统（T11）：单一当前配置存储、导入识别、Ed25519 验签、默认服务地址。
//!
//! 契约：architecture §8 / docs/step1/contract.md §1-§2 / ipc-contract §2.2-2.5。
//! 不写任何密钥；仅内置测试公钥（kid=test-2026-12），生产 kid 预留。

pub mod default_server;
pub mod exchange;
pub mod import;
pub mod signature;
pub mod store;

#[cfg(test)]
pub(crate) mod test_support;

use serde::{Deserialize, Serialize};

use crate::ipc::AppError;

/// 配置 payload（architecture §8.3；与 server 签发字段一致，未知字段忽略）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigPayload {
    /// payload schema 版本（必须为 1）。
    pub schema_version: u32,
    /// 配置 id（服务端审计用）。
    pub config_id: String,
    /// 签发时间（RFC3339）。
    pub iat: String,
    /// 过期时间（RFC3339）。
    pub exp: String,
    /// 工单信息。
    pub ticket: TicketInfo,
    /// 上报地址。
    pub server: ServerInfo,
    /// 上传令牌。
    pub token: TokenInfo,
    /// 网络判定参数。
    #[serde(default)]
    pub network: NetworkInfo,
    /// 探测目标。
    #[serde(default)]
    pub targets: TargetsInfo,
    /// DNS 预设。
    #[serde(default)]
    pub dns_presets: Vec<DnsPreset>,
    /// 校区目录。
    #[serde(default)]
    pub campuses: Vec<CampusInfo>,
    /// 采集参数。
    #[serde(default)]
    pub collect: CollectParams,
    /// 上传参数。
    #[serde(default)]
    pub upload: UploadParams,
    /// 功能开关。
    #[serde(default)]
    pub features: FeaturesInfo,
}

/// 工单信息。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketInfo {
    /// 工单 id。
    pub id: i64,
    /// 工单号。
    pub no: String,
    /// 校区 code。
    pub campus_code: String,
    /// 工单状态（new/pending 等）。
    pub status: String,
}

/// 上报地址。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    /// 服务基地址（必须 https；debug/测试允许 loopback http）。
    pub base_url: String,
    /// 报告上传路径。
    pub upload_path: String,
}

/// 上传令牌。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenInfo {
    /// HMAC 令牌（v1.b64u_payload.hex）。
    pub value: String,
    /// 令牌过期时间。
    pub expires_at: String,
    /// 令牌 jti。
    pub jti: String,
}

/// 网络判定参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkInfo {
    /// 校园网 SSID 名单。
    #[serde(default)]
    pub ssids: Vec<String>,
    /// 校内 CIDR。
    #[serde(default)]
    pub campus_cidrs: Vec<String>,
    /// 网关 CIDR。
    #[serde(default)]
    pub gateway_cidrs: Vec<String>,
    /// 校内 DNS。
    #[serde(default)]
    pub campus_dns: Vec<String>,
}

/// 探测目标集合。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetsInfo {
    /// ping 目标。
    #[serde(default)]
    pub ping: Vec<Target>,
    /// trace 目标。
    #[serde(default)]
    pub trace: Vec<Target>,
}

/// 单个探测目标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// 目标 key（campus_dns/gateway 等）。
    pub key: String,
    /// 主机（IP/域名）。
    pub host: String,
}

/// DNS 预设。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsPreset {
    /// 展示名。
    pub label: String,
    /// DNS 服务器列表。
    #[serde(default)]
    pub servers: Vec<String>,
}

/// 校区目录项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampusInfo {
    /// 校区 code。
    pub code: String,
    /// 校区名称。
    pub name: String,
}

/// 采集参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectParams {
    /// 延迟采样次数。
    #[serde(default)]
    pub latency_samples: u32,
    /// tracert 最大跳数。
    #[serde(default)]
    pub traceroute_hops: u32,
    /// tracert 每跳探测次数。
    #[serde(default)]
    pub traceroute_probes: u32,
    /// 下行测速秒数。
    #[serde(default)]
    pub speed_down_seconds: u32,
    /// 上行测速秒数。
    #[serde(default)]
    pub speed_up_seconds: u32,
}

/// 上传参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadParams {
    /// 报告字节上限（默认 2MB）。
    #[serde(default)]
    pub max_bytes: u64,
}

/// 功能开关。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeaturesInfo {
    /// 定位采集。
    #[serde(default)]
    pub location: bool,
    /// 测速。
    #[serde(default)]
    pub speed: bool,
    /// 日志上报。
    #[serde(default)]
    pub logs: bool,
}

impl ConfigPayload {
    /// 工单号。
    pub fn ticket_no(&self) -> &str {
        &self.ticket.no
    }

    /// 校区 code。
    pub fn campus_code(&self) -> &str {
        &self.ticket.campus_code
    }

    /// 校区名称（未找到时回退 code）。
    pub fn campus_name(&self) -> String {
        self.campuses
            .iter()
            .find(|campus| campus.code == self.ticket.campus_code)
            .map(|campus| campus.name.clone())
            .unwrap_or_else(|| self.ticket.campus_code.clone())
    }

    /// 上报服务器主机名。
    pub fn server_host(&self) -> String {
        url::Url::parse(&self.server.base_url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_string))
            .unwrap_or_else(|| self.server.base_url.clone())
    }

    /// 报告上传完整 URL。
    pub fn upload_url(&self) -> Result<url::Url, AppError> {
        let base = url::Url::parse(&self.server.base_url)
            .map_err(|_| AppError::config_invalid("配置中的上报地址不是合法 URL"))?;
        let path = self.server.upload_path.trim();
        let joined = format!(
            "{}{}{}",
            base.as_str().trim_end_matches('/'),
            if path.starts_with('/') { "" } else { "/" },
            path
        );
        url::Url::parse(&joined)
            .map_err(|_| AppError::config_invalid("配置中的上报路径不是合法 URL"))
    }

    /// 报告字节上限（默认 2MB）。
    pub fn upload_max_bytes(&self) -> u64 {
        if self.upload.max_bytes == 0 {
            2 * 1024 * 1024
        } else {
            self.upload.max_bytes.min(2 * 1024 * 1024)
        }
    }
}

/// 当前配置视图（ipc-contract §2.2）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentConfigView {
    /// 工单号。
    pub ticket_no: String,
    /// 校区 code。
    pub campus_code: String,
    /// 校区名称。
    pub campus_name: String,
    /// 上报服务器主机。
    pub server_host: String,
    /// 配置过期时间。
    pub expires_at: String,
    /// 签名 kid。
    pub kid: String,
    /// 模式：configured（存在配置）。
    pub mode: String,
}

impl CurrentConfigView {
    /// 从 payload + kid 构造视图。
    pub fn from_payload(payload: &ConfigPayload, kid: &str) -> Self {
        Self {
            ticket_no: payload.ticket_no().to_string(),
            campus_code: payload.campus_code().to_string(),
            campus_name: payload.campus_name(),
            server_host: payload.server_host(),
            expires_at: payload.exp.clone(),
            kid: kid.to_string(),
            mode: "configured".to_string(),
        }
    }
}
