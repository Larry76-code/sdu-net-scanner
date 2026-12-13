//! 时间工具：统一 RFC3339 UTC 格式与文件名时间戳（禁止 float）。

use time::format_description::well_known::Rfc3339;
use time::format_description::FormatItem;
use time::macros::format_description;
use time::OffsetDateTime;

const FILE_STAMP: &[FormatItem<'static>] =
    format_description!("[year][month][day]-[hour][minute][second]");

/// 当前 UTC 时间。
pub fn now_utc() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// 当前 UTC 时间（RFC3339 字符串）。
pub fn now_rfc3339() -> String {
    now_utc().format(&Rfc3339).unwrap_or_default()
}

/// 解析 RFC3339 时间（支持 Z 与 +08:00 偏移）。
pub fn parse_rfc3339(text: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(text.trim(), &Rfc3339).ok()
}

/// 格式化为 RFC3339 字符串。
pub fn format_rfc3339(value: OffsetDateTime) -> String {
    value.format(&Rfc3339).unwrap_or_default()
}

/// 文件名安全时间戳（本地时间，YYYYMMDD-HHMMSS）。
pub fn file_timestamp() -> String {
    let now = OffsetDateTime::now_utc()
        .to_offset(time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC));
    now.format(FILE_STAMP)
        .unwrap_or_else(|_| "00000000-000000".to_string())
}

/// 判断 RFC3339 时间是否已过期（解析失败视为过期）。
pub fn is_expired(text: &str) -> bool {
    match parse_rfc3339(text) {
        Some(value) => value <= now_utc(),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_z_and_offset() {
        assert!(parse_rfc3339("2026-12-20T00:00:00Z").is_some());
        assert!(parse_rfc3339("2026-12-20T08:00:00+08:00").is_some());
        assert!(parse_rfc3339("not-a-time").is_none());
    }

    #[test]
    fn detects_expired() {
        assert!(is_expired("2000-01-01T00:00:00Z"));
        assert!(!is_expired("2999-01-01T00:00:00Z"));
    }

    #[test]
    fn file_timestamp_has_expected_shape() {
        let stamp = file_timestamp();
        assert_eq!(stamp.len(), 15, "YYYYMMDD-HHMMSS: {stamp}");
        assert_eq!(&stamp[8..9], "-");
    }
}
