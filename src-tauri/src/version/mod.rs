//! 版本检查（API-08，D33）：仅提示、不自动更新；失败静默降级。
//!
//! 走内置默认服务地址（default_server）；配置中的 server 不参与版本检查。

use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::config::default_server;

/// 版本检查超时。
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(5);
/// 版本检查路径。
pub const VERSION_PATH: &str = "/api/net-tool/version";

/// 版本检查结果（ipc-contract §2.9）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    /// 最新版本。
    pub latest: String,
    /// 最低支持版本。
    pub min_supported: String,
    /// 下载页路径（默认 /net-tool）。
    pub download_page: String,
    /// 服务端可选下发的新默认服务地址。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_base_url: Option<String>,
}

/// 拼接版本检查 URL（含查询参数）。
pub fn version_url(base_url: &Url) -> Url {
    let platform = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let mut url = Url::parse(&format!(
        "{}{}",
        base_url.as_str().trim_end_matches('/'),
        VERSION_PATH
    ))
    .unwrap_or_else(|_| base_url.clone());
    url.query_pairs_mut()
        .append_pair("platform", platform)
        .append_pair("arch", arch)
        .append_pair("tool_version", env!("CARGO_PKG_VERSION"));
    url
}

/// 解析版本检查响应；失败返回 None（静默降级）。
pub fn parse_version_response(body: &[u8]) -> Option<VersionInfo> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let latest = value.get("latest")?.as_str()?.to_string();
    let min_supported = value
        .get("min_supported")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let download_page = value
        .get("download_page")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("/net-tool")
        .to_string();
    let default_base_url = value
        .get("default_base_url")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    Some(VersionInfo {
        latest,
        min_supported,
        download_page,
        default_base_url,
    })
}

/// 执行版本检查；任何失败返回 None（B14/B20：仅提示、静默降级）。
pub async fn check(client: &reqwest::Client, base_url: &Url) -> Option<VersionInfo> {
    if !default_server::is_safe_report_url(base_url) {
        return None;
    }
    let url = version_url(base_url);
    let response = client.get(url).timeout(VERSION_TIMEOUT).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    parse_version_response(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::{spawn_http_mock, MockResponse};

    fn client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("构建 HTTP 客户端")
    }

    #[test]
    fn builds_version_url_with_query() {
        let url = Url::parse("https://net-tool.sdu.edu.cn").expect("URL");
        let version = version_url(&url);
        assert_eq!(version.path(), "/api/net-tool/version");
        let query = version.query().unwrap_or_default();
        assert!(query.contains("platform="));
        assert!(query.contains("tool_version=0.1.0"));
    }

    #[test]
    fn parses_version_response() {
        let body = serde_json::json!({
            "latest": "0.2.0",
            "min_supported": "0.1.0",
            "download_page": "/net-tool",
            "default_base_url": "https://net-tool.sdu.edu.cn"
        })
        .to_string();
        let info = parse_version_response(body.as_bytes()).expect("应可解析");
        assert_eq!(info.latest, "0.2.0");
        assert_eq!(
            info.default_base_url.as_deref(),
            Some("https://net-tool.sdu.edu.cn")
        );
        assert!(parse_version_response(b"not-json").is_none());
    }

    #[tokio::test]
    async fn checks_via_loopback_server() {
        let body = serde_json::json!({"latest": "9.9.9", "min_supported": "0.1.0"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(200, body)]).await;
        let base = Url::parse(&server.base_url).expect("URL");
        let info = check(&client(), &base).await.expect("应成功");
        assert_eq!(info.latest, "9.9.9");
        assert_eq!(info.download_page, "/net-tool");
    }

    #[tokio::test]
    async fn failure_returns_none() {
        let body = serde_json::json!({"error": "boom"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(500, body)]).await;
        let base = Url::parse(&server.base_url).expect("URL");
        assert!(check(&client(), &base).await.is_none());
    }
}
