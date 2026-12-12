//! 任务 A：契约属性测试（proptest）——canonical JSON / 配置信封 / 深链与剪贴板 / 报告裁剪。
//!
//! 对应 11 类测试矩阵第 9 类（模糊/属性）：把「异常输入不崩溃、不误放行」写成可复跑属性。
//! 每条 proptest 显式设置用例数（>= 64：常规 128 例、重裁剪 64 例），可在
//! cargo nextest run --workspace 中稳定通过（目标总时长 < 60s）。
//!
//! 说明：cargo-fuzz 的持续运行不属本文件范围；本文件补齐契约级属性覆盖。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

use proptest::prelude::*;
use serde_json::Value;

use sdu_net_scanner_lib::canonical::{self, CanonicalError};
use sdu_net_scanner_lib::config::default_server;
use sdu_net_scanner_lib::config::import::{self, DetectedInput};
use sdu_net_scanner_lib::config::signature;
use sdu_net_scanner_lib::encoding;
use sdu_net_scanner_lib::ipc::codes;
use sdu_net_scanner_lib::report::{self, LogStep, LogsSection, Report, MAX_REPORT_BYTES};
use sdu_net_scanner_lib::workflow::deep_link::{self, ScanResult};

/// 契约信封向量（内置 kid=test-2026-12 公钥；见 contract/README.md）。
fn envelope_vector() -> Value {
    let raw: Value = serde_json::from_str(include_str!(
        "../../contract/vectors/config-envelope.test.json"
    ))
    .expect("契约信封向量必须是合法 JSON");
    raw.get("envelope").cloned().expect("向量必须包含 envelope")
}

/// 复用的 HTTP 客户端（属性用例共享，避免反复建立 TLS 栈）。
fn shared_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("构建测试 HTTP 客户端")
    })
}

// ---------------------------------------------------------------------------
// 1) canonical JSON：任意整数/字符串/数组/对象（禁 float）编码确定性 + 键序无关
// ---------------------------------------------------------------------------

/// 任意 JSON 值策略（不含 float；object/map 键唯一由 Map 保证）。
fn arb_json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|number| Value::Number(number.into())),
        any::<String>().prop_map(Value::String),
    ];
    leaf.prop_recursive(4, 48, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::hash_map(any::<String>(), inner, 0..6)
                .prop_map(|entries| Value::Object(entries.into_iter().collect())),
        ]
    })
}

/// 逐层把对象键序倒序序列化（值递归同样处理），用于验证 canonical 字节与输入键序无关。
fn unordered_json_text(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let mut out = String::from("[");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&unordered_json_text(item));
            }
            out.push(']');
            out
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.reverse();
            let mut out = String::from("{");
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).expect("对象键必须可序列化"));
                out.push(':');
                out.push_str(&unordered_json_text(&map[key]));
            }
            out.push('}');
            out
        }
        scalar => serde_json::to_string(scalar).expect("标量必须可序列化"),
    }
}

// ---------------------------------------------------------------------------
// 2) 配置信封：任意篡改必须验签失败（原信封通过内置公钥验签）
// ---------------------------------------------------------------------------

/// 契约 payload 顶层字段（删除字段用例的选择表）。
const PAYLOAD_FIELDS: [&str; 14] = [
    "schema_version",
    "config_id",
    "iat",
    "exp",
    "ticket",
    "server",
    "token",
    "network",
    "targets",
    "dns_presets",
    "campuses",
    "collect",
    "upload",
    "features",
];

/// 单次篡改操作（payload 改一字节 / 删除字段 / 改 kid / 改 sig 一位）。
#[derive(Debug, Clone)]
enum EnvelopeTamper {
    /// 在 canonical payload 文本的字符串字面量内翻转一个 ASCII 字母字节。
    PayloadOneByte(usize),
    /// 删除 payload 的一个顶层字段。
    RemovePayloadField(usize),
    /// 把 kid 改为未知值。
    ChangeKid(String),
    /// 翻转签名中的一个比特位。
    SignatureBit { byte: usize, bit: u8 },
}

fn arb_envelope_tamper() -> impl Strategy<Value = EnvelopeTamper> {
    prop_oneof![
        any::<usize>().prop_map(EnvelopeTamper::PayloadOneByte),
        (0usize..PAYLOAD_FIELDS.len()).prop_map(EnvelopeTamper::RemovePayloadField),
        "[a-zA-Z0-9_-]{1,32}"
            .prop_map(|suffix| EnvelopeTamper::ChangeKid(format!("unknown-{suffix}"))),
        (0usize..64, 0u8..8).prop_map(|(byte, bit)| EnvelopeTamper::SignatureBit { byte, bit }),
    ]
}

/// 收集 canonical 文本中「字符串字面量内的 ASCII 字母」字节偏移（跳过转义序列）。
fn string_letter_positions(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut positions = Vec::new();
    let mut index = 0usize;
    let mut in_string = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            if byte == b'\\' {
                // 跳过转义：\uXXXX 为 6 字节，其余为 2 字节。
                let escape_len = if bytes.get(index + 1) == Some(&b'u') {
                    6
                } else {
                    2
                };
                index += escape_len;
                continue;
            }
            if byte == b'"' {
                in_string = false;
                index += 1;
                continue;
            }
            if byte.is_ascii_alphabetic() {
                positions.push(index);
            }
            index += 1;
        } else {
            if byte == b'"' {
                in_string = true;
            }
            index += 1;
        }
    }
    positions
}

/// payload 改一个字节：在 canonical payload 文本中翻转一个字符串内 ASCII 字母。
fn tamper_payload_one_byte(payload: &Value, selector: usize) -> Value {
    let canonical = canonical::canonical_bytes(payload).expect("payload 必须可 canonical 化");
    let mut text = String::from_utf8(canonical).expect("canonical 输出必须是 UTF-8");
    let positions = string_letter_positions(&text);
    assert!(
        !positions.is_empty(),
        "契约 payload 必须包含可篡改的字符串字节"
    );
    let position = positions[selector % positions.len()];
    let original = text.as_bytes()[position];
    let replacement = if original == b'a' { b'b' } else { b'a' };
    text.replace_range(position..position + 1, &(replacement as char).to_string());
    serde_json::from_str(&text).expect("单字节篡改后仍必须是合法 JSON")
}

fn apply_tamper(base: &Value, tamper: &EnvelopeTamper) -> Value {
    let mut envelope = base.clone();
    match tamper {
        EnvelopeTamper::PayloadOneByte(selector) => {
            let payload = envelope.get("payload").expect("信封必须含 payload").clone();
            envelope["payload"] = tamper_payload_one_byte(&payload, *selector);
        }
        EnvelopeTamper::RemovePayloadField(index) => {
            let mut payload = envelope["payload"]
                .as_object()
                .expect("payload 必须是 JSON 对象")
                .clone();
            payload.remove(PAYLOAD_FIELDS[*index % PAYLOAD_FIELDS.len()]);
            envelope["payload"] = Value::Object(payload);
        }
        EnvelopeTamper::ChangeKid(kid) => {
            envelope["kid"] = Value::String(kid.clone());
        }
        EnvelopeTamper::SignatureBit { byte, bit } => {
            let signature = envelope["sig"]
                .as_str()
                .expect("信封必须含 sig")
                .to_string();
            let mut bytes = encoding::decode_b64url(&signature).expect("sig 必须是 base64url");
            let position = *byte % bytes.len();
            bytes[position] ^= 1u8 << (bit % 8);
            envelope["sig"] = Value::String(encoding::encode_b64url(&bytes));
        }
    }
    envelope
}

#[test]
fn contract_envelope_verifies_with_builtin_key() {
    let verified = signature::verify_envelope(&envelope_vector()).expect("契约信封必须验签通过");
    assert_eq!(verified.kid, "test-2026-12");
    assert_eq!(verified.payload.ticket.no, "ZX-20260308-0001");
}

// ---------------------------------------------------------------------------
// 3) 深链 / 剪贴板 / srv 校验
// ---------------------------------------------------------------------------

/// 合法的深链导入码（字母数字，长度 1..64）。
fn arb_import_code() -> impl Strategy<Value = String> {
    "[A-Za-z0-9]{1,64}"
}

fn loopback_srv(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

fn deep_link_with_srv(code: &str, srv: &str) -> String {
    format!(
        "sdunetscanner://import?code={code}&srv={}",
        encoding::encode_b64url(srv.as_bytes())
    )
}

/// 判断 JSON 值中是否含 float（报告禁止 float，D38）。
fn contains_float(value: &Value) -> bool {
    match value {
        Value::Number(number) => number.as_i64().is_none() && number.as_u64().is_none(),
        Value::Array(items) => items.iter().any(contains_float),
        Value::Object(map) => map.values().any(contains_float),
        Value::Null | Value::Bool(_) | Value::String(_) => false,
    }
}

// ---------------------------------------------------------------------------
// 4) 报告：任意报告裁剪后 <= 2MB 且是 canonical JSON；float 必须被拒绝
// ---------------------------------------------------------------------------

/// 生成可能超过 2MB 的报告：超大内容只放在可裁剪分区（logs.steps）。
fn arb_oversized_report() -> impl Strategy<Value = Report> {
    (0usize..40usize, any::<bool>(), 0usize..2_600_000usize).prop_map(
        |(steps, inject_huge_log, huge_len)| {
            let mut report = Report::minimal(Some("ZX-20260308-0001"));
            let mut log_steps: Vec<LogStep> = (0..steps)
                .map(|index| LogStep {
                    t: index as u64,
                    stage: "probe".to_string(),
                    msg: "预检步骤".to_string(),
                })
                .collect();
            if inject_huge_log && huge_len > 0 {
                log_steps.push(LogStep {
                    t: steps as u64,
                    stage: "probe".to_string(),
                    msg: "x".repeat(huge_len),
                });
            }
            report.logs = LogsSection { steps: log_steps };
            report
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// 1a) canonical：任意禁用 float 的 JSON 值两次编码逐字节一致，且输出可再解析、编码幂等。
    #[test]
    fn canonical_encoding_is_deterministic_and_idempotent(value in arb_json_value()) {
        let first = canonical::canonical_bytes(&value).expect("整数/字符串/数组/对象必须可编码");
        let second = canonical::canonical_bytes(&value).expect("再次编码必须成功");
        prop_assert_eq!(&first, &second);
        let reparsed: Value = serde_json::from_slice(&first).expect("canonical 输出必须是合法 JSON");
        prop_assert_eq!(canonical::canonical_bytes(&reparsed).expect("可编码"), first);
    }

    /// 1b) canonical：逐层打乱对象键序（文本级倒序）后重新解析，canonical 字节必须相同。
    #[test]
    fn canonical_bytes_ignore_object_key_order(value in arb_json_value()) {
        let shuffled: Value = serde_json::from_str(&unordered_json_text(&value))
            .expect("打乱键序后必须仍是合法 JSON");
        prop_assert_eq!(
            canonical::canonical_bytes(&shuffled).expect("可编码"),
            canonical::canonical_bytes(&value).expect("可编码")
        );
    }

    /// 2) 配置信封：payload 改一字节 / 删除字段 / 改 kid / 改 sig 一位，必须验签失败。
    #[test]
    fn tampered_envelope_is_always_rejected(tamper in arb_envelope_tamper()) {
        let original = envelope_vector();
        let tampered = apply_tamper(&original, &tamper);
        let error = signature::verify_envelope(&tampered)
            .err()
            .unwrap_or_else(|| panic!("篡改必须失败：{tamper:?}"));
        let expected = match tamper {
            EnvelopeTamper::ChangeKid(_) => codes::CONFIG_INVALID,
            _ => codes::CONFIG_TAMPERED,
        };
        prop_assert_eq!(error.code.as_str(), expected);
    }

    /// 3a) 任意剪贴板文本/随机串：detect 不得 panic，只能是 Err 或合法识别结果。
    #[test]
    fn arbitrary_text_never_panics_in_detect(text in any::<String>()) {
        let outcome = catch_unwind(AssertUnwindSafe(|| import::detect(&text)));
        prop_assert!(outcome.is_ok(), "detect 对任意输入不得 panic: {text:?}");
        if let Ok(detected) = outcome.expect("已确认不 panic") {
            match detected {
                DetectedInput::DeepLink { .. }
                | DetectedInput::Envelope(_)
                | DetectedInput::RawCode(_) => {}
            }
        }
    }

    /// 3b) 任意随机 argv 文本：深链参数扫描不得 panic；识别成功时日志脱敏不得泄露 query。
    #[test]
    fn arbitrary_argv_never_panics_in_deep_link_scan(text in any::<String>()) {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            deep_link::scan_deep_link_args(std::slice::from_ref(&text))
        }));
        prop_assert!(outcome.is_ok(), "scan_deep_link_args 对任意输入不得 panic: {text:?}");
        let scan = outcome.expect("已确认不 panic");
        if let ScanResult::Valid { url, .. } = scan {
            let masked = deep_link::mask_url(&url);
            prop_assert!(!masked.contains('?'), "脱敏结果不得包含 query: {masked}");
            prop_assert!(!masked.contains(&text), "脱敏结果不得回显原始参数");
        }
    }

    /// 3c) 合法深链：code/srv 解析逐字段正确。
    #[test]
    fn valid_deep_link_parses_code_and_srv(code in arb_import_code(), port in 1u16..=65535u16) {
        let srv = loopback_srv(port);
        let encoded_srv = encoding::encode_b64url(srv.as_bytes());
        let link = format!("sdunetscanner://import?code={code}&srv={encoded_srv}");
        match import::detect(&link) {
            Ok(DetectedInput::DeepLink { code: parsed_code, srv: parsed_srv, envelope }) => {
                prop_assert_eq!(parsed_code.as_deref(), Some(code.as_str()));
                prop_assert_eq!(parsed_srv.as_deref(), Some(encoded_srv.as_str()));
                prop_assert!(envelope.is_none());
            }
            other => prop_assert!(false, "合法深链必须识别为 DeepLink，实际 {other:?}"),
        }
    }

    /// 3d) srv 安全边界：非 https / 非白名单地址在联网前即被拒绝（validate + prepare）。
    #[test]
    fn unsafe_srv_is_rejected_before_network(
        host in "[a-z0-9-]{1,24}",
        port in 1u16..=65535u16,
        use_https in any::<bool>(),
    ) {
        let scheme = if use_https { "https" } else { "http" };
        let raw = format!("{scheme}://{host}.example.invalid:{port}");
        let host_label = format!("{host}.example.invalid");
        let allowed = default_server::allowed_https_hosts();
        prop_assume!(!allowed.iter().any(|entry| entry.eq_ignore_ascii_case(&host_label)));
        prop_assert!(
            default_server::validate_server_hint(&raw).is_err(),
            "非白名单/非 https srv 必须拒绝: {raw}"
        );
        let link = deep_link_with_srv("K7F3Q2M9XZ", &raw);
        let prepared =
            tokio_test::block_on(import::prepare(shared_client(), &link, "imp-proptest".to_string()));
        match prepared {
            Err(error) => prop_assert_eq!(error.code, codes::CONFIG_SERVER_UNSAFE),
            Ok(_) => prop_assert!(false, "不安全 srv 必须在发起网络请求前拒绝: {raw}"),
        }
    }

    /// 3e) 任意 srv 字符串：校验不得 panic，且放行地址只能是 https 或 debug loopback http。
    #[test]
    fn arbitrary_server_hint_never_panics(raw in any::<String>()) {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            default_server::validate_server_hint(&raw)
        }));
        prop_assert!(outcome.is_ok(), "validate_server_hint 对任意输入不得 panic: {raw:?}");
        if let Ok(url) = outcome.expect("已确认不 panic") {
            let https = url.scheme() == "https";
            let loopback_http = cfg!(debug_assertions)
                && url.scheme() == "http"
                && url
                    .host_str()
                    .map(default_server::is_loopback_host)
                    .unwrap_or(false);
            prop_assert!(https || loopback_http, "仅 https/debug loopback http 可放行: {url}");
        }
    }

    /// 3f) 非 https/http 协议（ftp/ws/file 等）一律拒绝。
    #[test]
    fn non_https_scheme_is_always_rejected(
        scheme in "[a-z]{2,6}",
        host in "[a-z0-9-]{1,24}",
        port in 0u16..=65535u16,
    ) {
        prop_assume!(scheme != "https" && scheme != "http");
        let raw = format!("{scheme}://{host}.example.invalid:{port}");
        prop_assert!(
            default_server::validate_server_hint(&raw).is_err(),
            "非 https/loopback-http 协议必须拒绝: {raw}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 4a) 任意报告（可能 >2MB）裁剪后必须 <= 2MB 且仍是合法 canonical JSON（hash 一致）。
    #[test]
    fn arbitrary_report_is_trimmed_to_limit_and_canonical(report in arb_oversized_report()) {
        let built = report::finalize(report, MAX_REPORT_BYTES).expect("可裁剪报告必须成功");
        prop_assert!(
            built.bytes.len() <= MAX_REPORT_BYTES,
            "裁剪后仍超过 2MB: {}",
            built.bytes.len()
        );
        let value: Value = serde_json::from_slice(&built.bytes).expect("报告必须是合法 JSON");
        prop_assert!(!contains_float(&value), "报告不得包含 float（D38）");
        prop_assert_eq!(
            canonical::canonical_bytes(&value).expect("报告必须可 canonical 化"),
            built.bytes.clone()
        );
        prop_assert_eq!(canonical::sha256_hex(&built.bytes), built.hash);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// 4b) 报告中出现 float 必须被拒绝（canonical 层）。
    #[test]
    fn canonical_rejects_any_float(value in any::<f64>()) {
        prop_assume!(value.is_finite());
        let number = serde_json::Number::from_f64(value).expect("有限 float 可构造 JSON number");
        let payload = serde_json::json!({"ratio": Value::Number(number)});
        prop_assert_eq!(
            canonical::canonical_bytes(&payload),
            Err(CanonicalError::FloatNotAllowed)
        );
    }

    /// 4c) 报告中出现 float 必须被拒绝（报告最终化层，返回 export_failed）。
    #[test]
    fn report_with_float_is_rejected(value in any::<f64>()) {
        prop_assume!(value.is_finite());
        let number = serde_json::Number::from_f64(value).expect("有限 float 可构造 JSON number");
        let mut report = Report::minimal(None);
        report.speed = Some(Value::Number(number));
        let error = report::finalize(report, MAX_REPORT_BYTES).expect_err("报告含 float 必须拒绝");
        prop_assert_eq!(error.code, codes::EXPORT_FAILED);
    }
}
