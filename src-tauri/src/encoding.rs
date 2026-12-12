//! base64url（无 padding）编解码工具：配置信封 sig、导入码链接 srv/cfg 参数共用。

use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;

/// base64url 无 padding 编码。
pub fn encode_b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// 宽松解码：先按无 padding，再按带 padding 的 base64url。
pub fn decode_b64url(text: &str) -> Option<Vec<u8>> {
    let trimmed = text.trim();
    URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| URL_SAFE.decode(trimmed))
        .ok()
}

/// 解码为 UTF-8 字符串。
pub fn decode_b64url_string(text: &str) -> Option<String> {
    let bytes = decode_b64url(text)?;
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_no_padding() {
        let text = "https://net-tool.test.invalid";
        let encoded = encode_b64url(text.as_bytes());
        assert!(!encoded.contains('='));
        assert_eq!(decode_b64url_string(&encoded).as_deref(), Some(text));
    }

    #[test]
    fn decodes_padded_input_too() {
        let padded = URL_SAFE.encode(b"abc");
        assert_eq!(decode_b64url(&padded), Some(b"abc".to_vec()));
    }
}
