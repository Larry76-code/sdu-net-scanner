//! 导入码换取签名配置（API-06）：POST srv/api/net-tool/import。
//!
//! srv 已在导入识别阶段通过白名单校验；本模块仅做网络请求与错误码映射。

use std::time::Duration;

use serde_json::{json, Value};
use url::Url;

use crate::config::default_server;
use crate::ipc::{codes, AppError};

/// 导入码换取超时（契约：网络请求 15s）。
pub const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(15);

/// 拼接服务地址与路径。
pub fn join_url(base: &Url, path: &str) -> Url {
    let joined = format!(
        "{}{}{}",
        base.as_str().trim_end_matches('/'),
        if path.starts_with('/') { "" } else { "/" },
        path.trim()
    );
    Url::parse(&joined).unwrap_or_else(|_| base.clone())
}

/// 用导入码换取签名配置信封（返回信封 JSON）。
pub async fn exchange_code(
    client: &reqwest::Client,
    server: &Url,
    code: &str,
) -> Result<Value, AppError> {
    let url = join_url(server, "/api/net-tool/import");
    if !default_server::is_safe_report_url(&url) {
        return Err(AppError::config_server_unsafe(
            "导入码换取地址必须为 HTTPS（debug/测试仅允许 loopback http）",
        ));
    }
    let body = json!({
        "code": code,
        "platform": std::env::consts::OS,
        "tool_version": env!("CARGO_PKG_VERSION"),
    });
    let response = client
        .post(url)
        .timeout(EXCHANGE_TIMEOUT)
        .json(&body)
        .send()
        .await
        .map_err(|err| AppError::config_network(format!("导入码换取网络错误: {err}")))?;
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .map_err(|err| AppError::config_network(format!("读取导入码响应失败: {err}")))?;

    if status.is_success() {
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|err| AppError::config_invalid(format!("导入码响应不是合法 JSON: {err}")))?;
        return value
            .get("config")
            .cloned()
            .ok_or_else(|| AppError::config_invalid("导入码响应缺少 config 信封"));
    }

    let server_code = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| {
            value
                .get("code")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    Err(map_exchange_error(status.as_u16(), &server_code))
}

fn map_exchange_error(status: u16, server_code: &str) -> AppError {
    match server_code {
        "expired" => AppError::new(
            codes::CONFIG_CODE_EXPIRED,
            "配置链接已过期，请回到工单页重新复制",
        ),
        "used" => AppError::new(
            codes::CONFIG_CODE_USED,
            "配置链接已使用，请回到工单页重新复制",
        ),
        "invalid_code" => AppError::config_invalid("配置链接无效，请回到工单页重新复制"),
        "ticket_closed" => AppError::new(codes::CONFIG_TICKET_CLOSED, "该工单已结束，无法导入配置"),
        "ticket_not_found" | "not_found" => AppError::config_invalid("工单不存在或无权查看"),
        "rate_limited" => AppError::config_network("请求过于频繁，请稍后重试"),
        "signing_unavailable" => AppError::config_network("服务端签名暂不可用，请稍后重试"),
        _ => AppError::config_network(format!("导入码换取失败（HTTP {status}）")),
    }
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

    #[tokio::test]
    async fn exchanges_code_and_returns_envelope() {
        let envelope = crate::config::test_support::vector_envelope();
        let body = serde_json::json!({"ok": true, "config": envelope}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(200, body)]).await;

        let server_url = Url::parse(&server.base_url).expect("mock URL");
        let result = exchange_code(&client(), &server_url, "K7F3Q2M9XZ")
            .await
            .expect("换取应成功");
        assert!(result.get("payload").is_some());

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/api/net-tool/import");
        let body: Value = serde_json::from_slice(&requests[0].body).expect("请求体 JSON");
        assert_eq!(body["code"], "K7F3Q2M9XZ");
    }

    #[tokio::test]
    async fn maps_expired_code() {
        let body = serde_json::json!({"ok": false, "code": "expired"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(400, body)]).await;
        let server_url = Url::parse(&server.base_url).expect("mock URL");
        let error = exchange_code(&client(), &server_url, "CODE")
            .await
            .expect_err("过期必须失败");
        assert_eq!(error.code, codes::CONFIG_CODE_EXPIRED);
    }

    #[tokio::test]
    async fn maps_ticket_closed() {
        let body = serde_json::json!({"ok": false, "code": "ticket_closed"}).to_string();
        let server = spawn_http_mock(vec![MockResponse::json(409, body)]).await;
        let server_url = Url::parse(&server.base_url).expect("mock URL");
        let error = exchange_code(&client(), &server_url, "CODE")
            .await
            .expect_err("工单结束必须失败");
        assert_eq!(error.code, codes::CONFIG_TICKET_CLOSED);
    }

    #[tokio::test]
    async fn network_error_maps_config_network() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        drop(listener);
        let server_url = Url::parse(&format!("http://{addr}")).expect("URL");
        let error = exchange_code(&client(), &server_url, "CODE")
            .await
            .expect_err("无服务必须失败");
        assert_eq!(error.code, codes::CONFIG_NETWORK);
    }
}
