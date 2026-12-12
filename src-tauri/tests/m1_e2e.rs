//! T15 M1 端到端集成测试（无 GUI）：导入验签 -> 保存配置 -> 最小采集 -> 报告组装 -> 上传。
//!
//! 运行（由主 agent 的 T15 冒烟编排注入环境变量）：
//!   $env:M1_CONFIG="<config-envelope.json>"
//!   $env:M1_DATA_DIR="<临时数据目录>"
//!   cargo test --test m1_e2e -- --nocapture
//! 可选 M1_SKIP_COLLECT=1：跳过真实采集，仅验证报告/上传链路。
//!
//! M1_CONFIG 文件形状（服务端 T06/T07 产物）：
//!   {"envelope": {...}, "public_key_b64": "...", "base_url": "...", "ticket_no": "..."}
//! 也接受直接传信封 JSON。
//!
//! 未设置 M1_CONFIG 时测试打印跳过信息并直接通过（不阻塞常规门禁）。

use std::path::PathBuf;

use sdu_net_scanner_lib::collect::{self, NetworkTargets};
use sdu_net_scanner_lib::config::signature;
use sdu_net_scanner_lib::config::store::ConfigStore;
use sdu_net_scanner_lib::platform;
use sdu_net_scanner_lib::probe::precheck::SystemProbe;
use sdu_net_scanner_lib::report::{self, ReportInput, MAX_REPORT_BYTES};
use sdu_net_scanner_lib::upload::{self, RetryPolicy, UploadRequest};

fn skip(message: &str) {
    println!("SKIP m1_e2e: {message}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn m1_end_to_end_import_collect_report_upload() {
    let Ok(config_path) = std::env::var("M1_CONFIG") else {
        skip("未设置 M1_CONFIG（由 T15 冒烟编排注入）");
        return;
    };
    let config_path = PathBuf::from(config_path.trim());
    if config_path.as_os_str().is_empty() {
        skip("M1_CONFIG 为空");
        return;
    }
    let data_dir = std::env::var("M1_DATA_DIR")
        .map(|value| PathBuf::from(value.trim()))
        .unwrap_or_else(|_| std::env::temp_dir().join("sdu-net-scanner-m1-e2e"));
    std::fs::create_dir_all(&data_dir).expect("创建 M1_DATA_DIR 失败");
    std::env::set_var(
        sdu_net_scanner_lib::config::default_server::ENV_DATA_DIR,
        &data_dir,
    );

    // 1) 读取并验签配置信封
    let raw = std::fs::read_to_string(&config_path)
        .unwrap_or_else(|err| panic!("读取 M1_CONFIG 失败（{}）: {err}", config_path.display()));
    let value: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|err| panic!("M1_CONFIG 不是合法 JSON: {err}"));
    let envelope = value
        .get("envelope")
        .cloned()
        .unwrap_or_else(|| value.clone());
    let verified = signature::verify_envelope(&envelope)
        .unwrap_or_else(|err| panic!("配置验签失败: {} ({})", err.message, err.code));
    if let Some(ticket_no) = value.get("ticket_no").and_then(|field| field.as_str()) {
        assert_eq!(
            ticket_no, verified.payload.ticket.no,
            "M1_CONFIG.ticket_no 与信封 payload 不一致"
        );
    }
    let ticket_no = verified.payload.ticket.no.clone();
    println!(
        "verified config: ticket_no={ticket_no}, kid={}, server={}",
        verified.kid, verified.payload.server.base_url
    );

    // 2) 单一当前配置：保存 -> 读回
    let store = ConfigStore::at(&data_dir);
    store
        .save(&verified, "m1-e2e")
        .unwrap_or_else(|err| panic!("保存配置失败: {} ({})", err.message, err.code));
    let loaded = store
        .load()
        .unwrap_or_else(|err| panic!("读取配置失败: {} ({})", err.message, err.code))
        .expect("保存后必须能读回配置");
    assert_eq!(loaded.payload.ticket.no, ticket_no);
    let view = store
        .current_view()
        .unwrap_or_else(|err| panic!("读取当前配置视图失败: {} ({})", err.message, err.code))
        .expect("当前配置视图必须存在");
    assert_eq!(view.ticket_no, ticket_no);
    assert_eq!(view.mode, "configured");
    println!(
        "config store ok: ticket_no={}, campus={}, server_host={}",
        view.ticket_no, view.campus_name, view.server_host
    );

    // 3) 最小采集（真实平台 + 真实预检；可用 M1_SKIP_COLLECT=1 跳过）
    let skip_collect = std::env::var("M1_SKIP_COLLECT")
        .map(|value| value.trim() == "1")
        .unwrap_or(false);
    let snapshot = if skip_collect {
        println!("M1_SKIP_COLLECT=1：跳过真实采集");
        None
    } else {
        let targets = NetworkTargets::from_payload(&verified.payload);
        let run_id = collect::new_run_id();
        let progress = move |stage: &str, pct: u8, message: &str| {
            println!("collect_progress stage={stage} pct={pct} message={message}");
        };
        let snapshot = collect::collect_minimal(
            platform::current(),
            &SystemProbe::new(),
            &targets,
            run_id,
            &progress,
        )
        .await
        .unwrap_or_else(|err| panic!("最小采集失败: {} ({})", err.message, err.code));
        let classification = snapshot
            .precheck
            .as_ref()
            .map(|precheck| precheck.classification.clone())
            .unwrap_or_else(|| "none".to_string());
        let adapters = snapshot.adapters.len();
        let system = snapshot
            .system
            .as_ref()
            .map(|system| format!("{} {} ({})", system.os_name, system.os_version, system.arch))
            .unwrap_or_else(|| "none".to_string());
        println!(
            "collect ok: classification={classification}, adapters={adapters}, system={system}"
        );
        Some(snapshot)
    };

    // 4) 报告组装（含 precheck/network/system，<=2MB）
    let built = report::build_trimmed(ReportInput {
        ticket_no: Some(&ticket_no),
        snapshot: snapshot.as_ref(),
    })
    .unwrap_or_else(|err| panic!("报告组装失败: {} ({})", err.message, err.code));
    assert!(
        built.bytes.len() <= MAX_REPORT_BYTES,
        "报告超过 2MB: {}",
        built.bytes.len()
    );
    let report_value: serde_json::Value =
        serde_json::from_slice(&built.bytes).expect("报告必须是合法 JSON");
    assert_eq!(report_value["schema_version"], 1);
    assert_eq!(report_value["ticket"]["no"], ticket_no);
    assert!(report_value["precheck"].is_object());
    assert!(report_value["network"].is_object());
    assert!(report_value["system"].is_object());
    let precheck_classification = report_value["precheck"]["classification"]
        .as_str()
        .unwrap_or("none")
        .to_string();
    println!(
        "report ok: bytes={}, hash={}, verdict={}, issue_count={}, precheck={}",
        built.bytes.len(),
        built.hash,
        built.verdict_level,
        built.issue_count,
        precheck_classification
    );

    // 5) 上传（服务端 T08 API-07；loopback http 由 is_safe_report_url 在 debug 放行）
    let upload_request = UploadRequest {
        base_url: &verified.payload.server.base_url,
        upload_path: &verified.payload.server.upload_path,
        token: &verified.payload.token.value,
        report_bytes: &built.bytes,
        report_hash: &built.hash,
        tool_version: report::TOOL_VERSION,
    };
    assert!(
        sdu_net_scanner_lib::config::default_server::is_safe_report_url(
            &url::Url::parse(&format!(
                "{}{}",
                verified.payload.server.base_url.trim_end_matches('/'),
                verified.payload.server.upload_path
            ))
            .expect("上报 URL 非法")
        ),
        "上报地址未通过安全校验（需 https 或 debug loopback http）"
    );
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .expect("构建 HTTP 客户端失败");
    let success = upload::upload_report(&client, upload_request, &RetryPolicy::immediate())
        .await
        .unwrap_or_else(|err| panic!("上传失败: {} ({})", err.message, err.code()));
    let code = success.code.clone().expect("上传响应缺少报告短码 code");
    assert!(code.starts_with("DIAG-"), "报告短码格式错误: {code}");
    let ticket_no_response = success.ticket_no.unwrap_or_else(|| ticket_no.clone());
    let verdict_level = success
        .verdict_level
        .unwrap_or_else(|| built.verdict_level.clone());

    // 6) 输出可解析 JSON（T15 冒烟编排读取）
    println!(
        "{}",
        serde_json::json!({
            "ok": true,
            "code": code,
            "ticket_no": ticket_no_response,
            "verdict_level": verdict_level,
            "bytes": built.bytes.len(),
            "precheck": precheck_classification,
            "report_hash": built.hash,
        })
    );
}
