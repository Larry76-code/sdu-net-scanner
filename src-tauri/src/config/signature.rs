//! 配置信封 Ed25519 验签（D38 canonical JSON + kid 公钥表）。
//!
//! 内置测试公钥 kid=test-2026-12（见 contract/vectors/config-envelope.test.json 与
//! evidence/step1/keys-fingerprint.txt）；生产 kid 在 Step 3 追加，Step 1 不写私钥。

use std::sync::OnceLock;

#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::sync::Mutex;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;

use crate::canonical;
use crate::config::{default_server, ConfigPayload};
use crate::ipc::{codes, AppError};
use crate::timeutil;

/// 契约向量中的测试公钥（kid=test-2026-12）。
const BUILTIN_TEST_PUBLIC_KEY_B64: &str = "JuffK7AMaHN832WFxlpGMJx4Zv0SLOF30YgDMr4UMJs=";

/// 单个 payload 的 canonical 上限（契约 §2：payload <= 32KB）。
pub const MAX_PAYLOAD_BYTES: usize = 32 * 1024;

/// 验证通过的信封。
#[derive(Debug, Clone)]
pub struct VerifiedEnvelope {
    /// 原始信封 JSON（保存到本地配置时使用）。
    pub envelope: Value,
    /// 解析后的 payload。
    pub payload: ConfigPayload,
    /// payload 原始 JSON（用于计算 canonical sha256 / 调试）。
    pub payload_value: Value,
    /// 签名 kid。
    pub kid: String,
}

/// 某 kid 对应的公钥字节（32B）。
pub type PublicKeyBytes = [u8; 32];

fn decode_key(text: &str) -> Option<PublicKeyBytes> {
    let bytes = crate::encoding::decode_b64url(text)?;
    bytes.try_into().ok()
}

/// 内置公钥表（可保留多个历史 kid 便于轮换）。
pub fn builtin_keys() -> &'static [(&'static str, PublicKeyBytes)] {
    static KEYS: OnceLock<Vec<(&'static str, PublicKeyBytes)>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let key = decode_key(BUILTIN_TEST_PUBLIC_KEY_B64)
            .expect("内置测试公钥必须是合法 32 字节 base64url");
        vec![("test-2026-12", key)]
    })
}

#[cfg(test)]
fn test_keys() -> &'static Mutex<HashMap<String, PublicKeyBytes>> {
    static KEYS: OnceLock<Mutex<HashMap<String, PublicKeyBytes>>> = OnceLock::new();
    KEYS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 测试专用：注册临时 kid 公钥（不写入生产表）。
#[cfg(test)]
pub(crate) fn register_test_key(kid: &str, public_key: PublicKeyBytes) {
    let mut keys = test_keys().lock().expect("测试公钥表锁不可中毒");
    keys.insert(kid.to_string(), public_key);
}

fn lookup_key(kid: &str) -> Option<PublicKeyBytes> {
    if let Some((_, key)) = builtin_keys().iter().find(|(id, _)| *id == kid) {
        return Some(*key);
    }
    #[cfg(test)]
    {
        let keys = test_keys().lock().expect("测试公钥表锁不可中毒");
        if let Some(key) = keys.get(kid) {
            return Some(*key);
        }
    }
    None
}

/// 取信封中的 kid（保存/展示用；不验签）。
pub fn envelope_kid(envelope: &Value) -> Option<&str> {
    envelope.get("kid").and_then(Value::as_str)
}

/// 校验信封：字段版本/alg/kid/签名/时效/结构/上报地址。
pub fn verify_envelope(envelope: &Value) -> Result<VerifiedEnvelope, AppError> {
    let object = envelope
        .as_object()
        .ok_or_else(|| AppError::config_invalid("配置信封必须是 JSON 对象"))?;

    let envelope_version = object
        .get("envelope_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| AppError::config_invalid("配置信封缺少 envelope_version"))?;
    if envelope_version != 1 {
        return Err(AppError::config_invalid(format!(
            "不支持的配置信封版本 {envelope_version}"
        )));
    }

    let alg = object
        .get("alg")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::config_invalid("配置信封缺少 alg"))?;
    if alg != "Ed25519" {
        return Err(AppError::config_invalid(format!("不支持的签名算法 {alg}")));
    }

    let kid = object
        .get("kid")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::config_invalid("配置信封缺少 kid"))?;
    if kid.trim().is_empty() {
        return Err(AppError::config_invalid("配置信封 kid 为空"));
    }

    let payload_value = object
        .get("payload")
        .ok_or_else(|| AppError::config_invalid("配置信封缺少 payload"))?;
    if !payload_value.is_object() {
        return Err(AppError::config_invalid("配置 payload 必须是 JSON 对象"));
    }

    let sig_text = object
        .get("sig")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::config_invalid("配置信封缺少 sig"))?;
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sig_text.trim())
        .map_err(|_| AppError::config_tampered("配置签名不是合法 base64url"))?;
    if sig_bytes.len() != 64 {
        return Err(AppError::config_tampered("配置签名长度必须为 64 字节"));
    }

    let canonical_bytes = canonical::canonical_bytes(payload_value).map_err(|err| {
        AppError::config_invalid(format!("配置 payload 无法 canonical 化: {err}"))
    })?;
    if canonical_bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(AppError::config_invalid("配置 payload 超过 32KB 上限"));
    }

    let public_key = lookup_key(kid)
        .ok_or_else(|| AppError::config_invalid(format!("未知的配置签名 kid: {kid}")))?;
    let verifying_key = VerifyingKey::from_bytes(&public_key)
        .map_err(|_| AppError::config_invalid("内置公钥无效"))?;
    let signature = Signature::from_slice(&sig_bytes)
        .map_err(|_| AppError::config_tampered("配置签名格式无效"))?;
    verifying_key
        .verify_strict(&canonical_bytes, &signature)
        .map_err(|_| AppError::config_tampered("配置签名校验失败（内容可能被篡改）"))?;

    let payload: ConfigPayload = serde_json::from_value(payload_value.clone())
        .map_err(|err| AppError::config_invalid(format!("配置 payload 结构不支持: {err}")))?;
    validate_payload(&payload)?;

    Ok(VerifiedEnvelope {
        envelope: envelope.clone(),
        payload,
        payload_value: payload_value.clone(),
        kid: kid.to_string(),
    })
}

fn validate_payload(payload: &ConfigPayload) -> Result<(), AppError> {
    if payload.schema_version != 1 {
        return Err(AppError::config_invalid(format!(
            "不支持的配置 schema_version {}",
            payload.schema_version
        )));
    }
    if payload.ticket.no.trim().is_empty() {
        return Err(AppError::config_invalid("配置缺少工单号"));
    }
    if payload.token.value.trim().is_empty() {
        return Err(AppError::config_invalid("配置缺少上传令牌"));
    }
    if payload.server.upload_path.trim().is_empty() {
        return Err(AppError::config_invalid("配置缺少上报路径"));
    }

    let base_url = url::Url::parse(&payload.server.base_url)
        .map_err(|_| AppError::config_invalid("配置中的上报地址不是合法 URL"))?;
    if !default_server::is_safe_report_url(&base_url) {
        return Err(AppError::config_invalid(
            "配置中的上报地址必须为 HTTPS（debug/测试仅允许 loopback http）",
        ));
    }

    let expires_at = timeutil::parse_rfc3339(&payload.exp)
        .ok_or_else(|| AppError::config_invalid("配置 exp 不是合法 RFC3339 时间"))?;
    if expires_at <= timeutil::now_utc() {
        return Err(AppError::config_expired(
            "配置已过期，请回到工单页重新复制配置",
        ));
    }
    if !payload.token.expires_at.trim().is_empty() {
        let token_expires = timeutil::parse_rfc3339(&payload.token.expires_at)
            .ok_or_else(|| AppError::config_invalid("令牌 expires_at 不是合法 RFC3339 时间"))?;
        if token_expires <= timeutil::now_utc() {
            return Err(AppError::config_expired("上传令牌已过期，请重新导入配置"));
        }
    }
    Ok(())
}

/// 供内部错误映射使用（避免无用导入告警）。
pub fn code_for_unknown_kid() -> &'static str {
    codes::CONFIG_INVALID
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support;

    fn vector() -> Value {
        test_support::vector_envelope()
    }

    #[test]
    fn verifies_contract_vector() {
        let verified = verify_envelope(&vector()).expect("契约向量必须验签通过");
        assert_eq!(verified.kid, "test-2026-12");
        assert_eq!(verified.payload.ticket.no, "ZX-20260308-0001");
        let canonical = canonical::canonical_bytes(&verified.payload_value).expect("可编码");
        assert_eq!(
            canonical::sha256_hex(&canonical),
            test_support::vector_canonical_sha256()
        );
    }

    #[test]
    fn rejects_tampered_payload() {
        let mut envelope = vector();
        envelope["payload"]["ticket"]["no"] = Value::String("ZX-19990101-9999".to_string());
        let error = verify_envelope(&envelope).expect_err("篡改 payload 必须拒绝");
        assert_eq!(error.code, codes::CONFIG_TAMPERED);
    }

    #[test]
    fn rejects_tampered_signature() {
        let mut envelope = vector();
        let sig = envelope["sig"].as_str().expect("sig").to_string();
        let mut bytes = URL_SAFE_NO_PAD.decode(sig).expect("解码");
        bytes[0] ^= 0x01;
        envelope["sig"] = Value::String(URL_SAFE_NO_PAD.encode(bytes));
        let error = verify_envelope(&envelope).expect_err("篡改签名必须拒绝");
        assert_eq!(error.code, codes::CONFIG_TAMPERED);
    }

    #[test]
    fn rejects_unknown_kid() {
        let mut envelope = vector();
        envelope["kid"] = Value::String("test-unknown-kid".to_string());
        let error = verify_envelope(&envelope).expect_err("未知 kid 必须拒绝");
        assert_eq!(error.code, codes::CONFIG_INVALID);
    }

    #[test]
    fn rejects_expired_config_with_valid_signature() {
        let signer = test_support::TestSigner::new("test-expired");
        let mut payload = test_support::base_payload();
        payload["exp"] = Value::String("2000-01-01T00:00:00Z".to_string());
        payload["iat"] = Value::String("1999-12-01T00:00:00Z".to_string());
        payload["token"]["expires_at"] = Value::String("2000-01-01T00:00:00Z".to_string());
        let envelope = signer.envelope(payload);
        let error = verify_envelope(&envelope).expect_err("过期配置必须拒绝");
        assert_eq!(error.code, codes::CONFIG_EXPIRED);
    }

    #[test]
    fn rejects_float_payload() {
        let signer = test_support::TestSigner::new("test-float");
        let mut payload = test_support::base_payload();
        payload["ratio"] = serde_json::json!(1.5);
        // 含 float 的 payload 无法 canonical 化，签名时也无法构造；直接构造信封测试错误路径。
        let envelope = serde_json::json!({
            "envelope_version": 1,
            "alg": "Ed25519",
            "kid": signer.kid,
            "payload": payload,
            "sig": base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([0u8; 64]),
        });
        let error = verify_envelope(&envelope).expect_err("float payload 必须拒绝");
        assert_eq!(error.code, codes::CONFIG_INVALID);
    }

    #[test]
    fn accepts_https_report_server() {
        let signer = test_support::TestSigner::new("test-ok");
        let envelope = signer.envelope(test_support::base_payload());
        let verified = verify_envelope(&envelope).expect("合法信封必须通过");
        assert_eq!(
            verified.payload.server.base_url,
            "https://net-tool.test.invalid"
        );
    }
}
