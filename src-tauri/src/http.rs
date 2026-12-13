//! 共享 HTTP 客户端构建（T21）。
//!
//! Windows/macOS 使用 reqwest 默认的 rustls-platform-verifier（系统根证书）；
//! Android 上没有 rustls-platform-verifier 的原生 Kotlin 组件，首次 TLS 校验会
//! panic（rustls-platform-verifier 未初始化）。因此 Android 改用
//! webpki-roots 内置 Mozilla 根证书构造 rustls ClientConfig，公共 HTTPS 可正常验证；
//! 私有 CA 场景由配置/运维侧处理（Step 1 不涉及）。全部为进程内 API，无系统命令。

use std::time::Duration;

/// 构建应用 HTTP 客户端（未设默认超时，调用方按需设置）。
pub fn client_builder() -> reqwest::ClientBuilder {
    #[cfg(target_os = "android")]
    {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("rustls 默认协议版本可用")
            .with_root_certificates(roots)
            .with_no_client_auth();
        reqwest::Client::builder().use_preconfigured_tls(tls)
    }
    #[cfg(not(target_os = "android"))]
    {
        reqwest::Client::builder()
    }
}

/// 构建带超时的客户端（构建失败与既有行为一致：直接 panic，配置合法时不会失败）。
pub fn client_with_timeout(timeout: Duration) -> reqwest::Client {
    client_builder()
        .timeout(timeout)
        .build()
        .expect("构建 HTTP 客户端失败")
}
