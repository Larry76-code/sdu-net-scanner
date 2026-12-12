//! D38 Canonical JSON（与 Python `json.dumps(sort_keys=True, separators=(",", ":"), ensure_ascii=False)` 逐字节一致）。
//!
//! 用于配置信封验签与报告 hash；**禁止浮点数**（D38），整数范围 ±2^63。

use serde_json::{Number, Value};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Canonical JSON 编码错误。
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CanonicalError {
    /// payload 含浮点数（D38 禁止）。
    #[error("payload 含浮点数（D38 禁止）")]
    FloatNotAllowed,
    /// 整数超出 i64 范围（D38）。
    #[error("整数超出 ±2^63 范围（D38）")]
    IntegerOutOfRange,
}

/// 输出 Canonical JSON UTF-8 字节。
pub fn canonical_bytes(value: &Value) -> Result<Vec<u8>, CanonicalError> {
    let mut out = Vec::with_capacity(256);
    write_value(value, &mut out)?;
    Ok(out)
}

/// 输出 Canonical JSON 字符串。
pub fn canonical_string(value: &Value) -> Result<String, CanonicalError> {
    let bytes = canonical_bytes(value)?;
    String::from_utf8(bytes).map_err(|_| CanonicalError::IntegerOutOfRange)
}

/// 计算 sha256 十六进制小写摘要。
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// 报告 hash：sha256(canonical JSON 的 UTF-8 字节)（契约 §4）。
pub fn report_hash(value: &Value) -> Result<String, CanonicalError> {
    Ok(sha256_hex(&canonical_bytes(value)?))
}

fn write_value(value: &Value, out: &mut Vec<u8>) -> Result<(), CanonicalError> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(number) => write_number(number, out)?,
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push(b'[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_value(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            out.push(b'{');
            // Rust `str` 的字节序比较对合法 UTF-8 等价于 Unicode 码点序。
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_unstable();
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                write_value(&map[key], out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

fn write_number(number: &Number, out: &mut Vec<u8>) -> Result<(), CanonicalError> {
    if let Some(value) = number.as_i64() {
        out.extend_from_slice(value.to_string().as_bytes());
        return Ok(());
    }
    if let Some(value) = number.as_u64() {
        if value <= i64::MAX as u64 {
            out.extend_from_slice(value.to_string().as_bytes());
            return Ok(());
        }
        return Err(CanonicalError::IntegerOutOfRange);
    }
    Err(CanonicalError::FloatNotAllowed)
}

fn write_string(text: &str, out: &mut Vec<u8>) {
    out.push(b'"');
    for ch in text.chars() {
        match ch {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\u{08}' => out.extend_from_slice(b"\\b"),
            '\u{0c}' => out.extend_from_slice(b"\\f"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            ch if (ch as u32) < 0x20 => {
                out.extend_from_slice(format!("\\u{:04x}", ch as u32).as_bytes());
            }
            ch => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out.push(b'"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(serde::Deserialize)]
    struct VectorCase {
        name: String,
        payload: Value,
        canonical_utf8: String,
        canonical_sha256: String,
    }

    #[derive(serde::Deserialize)]
    struct VectorFile {
        cases: Vec<VectorCase>,
    }

    #[test]
    fn matches_contract_vectors_byte_for_byte() {
        let raw = include_str!("../../contract/vectors/canonical-json.json");
        let vectors: VectorFile = serde_json::from_str(raw).expect("契约向量必须可解析");
        assert!(!vectors.cases.is_empty(), "契约向量不能为空");
        for case in vectors.cases {
            let canonical = canonical_string(&case.payload)
                .unwrap_or_else(|err| panic!("用例 {} 编码失败: {err}", case.name));
            assert_eq!(
                canonical, case.canonical_utf8,
                "用例 {} canonical 字符串不匹配",
                case.name
            );
            assert_eq!(
                sha256_hex(canonical.as_bytes()),
                case.canonical_sha256,
                "用例 {} sha256 不匹配",
                case.name
            );
        }
    }

    #[test]
    fn rejects_float_payload() {
        let value = json!({"ratio": 1.5});
        assert_eq!(
            canonical_bytes(&value).unwrap_err(),
            CanonicalError::FloatNotAllowed
        );
    }

    #[test]
    fn rejects_out_of_range_u64() {
        let value = json!({"big": u64::MAX});
        assert_eq!(
            canonical_bytes(&value).unwrap_err(),
            CanonicalError::IntegerOutOfRange
        );
    }

    #[test]
    fn sorts_non_ascii_keys_by_code_point() {
        let value = json!({"值": 1, "z": 2, "Ä": 3});
        let canonical = canonical_string(&value).expect("必须可编码");
        // 码点序：'z'(U+007A) < 'Ä'(U+00C4) < '值'(U+503C)
        assert_eq!(canonical, "{\"z\":2,\"Ä\":3,\"值\":1}");
    }
}
