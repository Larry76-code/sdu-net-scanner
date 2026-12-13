//! T19 M2 全量端到端集成测试（无 GUI）：导入验签 -> 保存配置 -> 全量采集（真实 Windows
//! 引擎：wifi/perf/traceroute/speed）-> 报告组装 -> 上传。
//!
//! 运行（由主 agent 的 M2 冒烟编排注入环境变量；与 m1_e2e 一致）：
//!   $env:M1_CONFIG="<config-envelope.json>"
//!   $env:M1_DATA_DIR="<临时数据目录>"
//!   cargo test --test m2_e2e -- --nocapture
//!
//! M1_CONFIG 文件形状（服务端 T06/T07 产物）：
//!   {"envelope": {...}, "public_key_b64": "...", "base_url": "...", "ticket_no": "..."}
//! 也接受直接传信封 JSON。
//!
//! 可选 M2_REPORT_OUT="<报告 JSON 输出路径>"：上传前把报告原文落盘（便于复验/排查，
//! 即使上传失败也可检查报告顶层键与内容）。
//!
//! 未设置 M1_CONFIG 时打印 SKIP 并直接通过（不阻塞常规门禁）。

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use sdu_net_scanner_lib::canonical;
use sdu_net_scanner_lib::collect;
use sdu_net_scanner_lib::collect::full::{
    self as full_collect, CollectContext, OwnedCollectEngines,
};
use sdu_net_scanner_lib::config::default_server;
use sdu_net_scanner_lib::config::signature;
use sdu_net_scanner_lib::config::store::ConfigStore;
use sdu_net_scanner_lib::platform;
use sdu_net_scanner_lib::probe::precheck::SystemProbe;
use sdu_net_scanner_lib::report::{self, MAX_REPORT_BYTES};
use sdu_net_scanner_lib::upload::{self, RetryPolicy, UploadRequest};

fn skip(message: &str) {
    println!("SKIP m2_e2e: {message}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn m2_full_end_to_end_collect_report_upload() {
    let Ok(config_path) = std::env::var("M1_CONFIG") else {
        skip("未设置 M1_CONFIG（由 M2 冒烟编排注入）");
        return;
    };
    let config_path = PathBuf::from(config_path.trim());
    if config_path.as_os_str().is_empty() {
        skip("M1_CONFIG 为空");
        return;
    }
    let data_dir = std::env::var("M1_DATA_DIR")
        .map(|value| PathBuf::from(value.trim()))
        .unwrap_or_else(|_| std::env::temp_dir().join("sdu-net-scanner-m2-e2e"));
    std::fs::create_dir_all(&data_dir).expect("创建 M1_DATA_DIR 失败");
    std::env::set_var(default_server::ENV_DATA_DIR, &data_dir);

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

    // 2) 单一当前配置：保存 -> 读回断言
    let store = ConfigStore::at(&data_dir);
    store
        .save(&verified, "m2-e2e")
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
    println!(
        "config store ok: ticket_no={}, campus={}, server_host={}",
        view.ticket_no, view.campus_name, view.server_host
    );

    // 3) 全量采集（真实 Windows 引擎，120s 超时）
    let run_id = collect::new_run_id();
    let progress = move |stage: &str, pct: u8, message: &str| {
        println!("collect_progress stage={stage} pct={pct} message={message}");
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .expect("构建 HTTP 客户端失败");
    let owned_engines = OwnedCollectEngines::new(client.clone());
    let engines = owned_engines.engines();
    let context = CollectContext {
        config: Some(verified.payload.clone()),
        targets: Vec::new(),
        manual: None,
        timeout_ms: 120_000,
    };
    let full = tokio::time::timeout(
        Duration::from_secs(120),
        full_collect::collect_full(
            platform::current(),
            &SystemProbe::new(),
            &engines,
            &context,
            run_id,
            Arc::new(AtomicBool::new(false)),
            &progress,
        ),
    )
    .await
    .unwrap_or_else(|_| panic!("collect_full 超时（120s）"));
    assert!(!full.cancelled, "采集被意外取消");
    assert!(
        !full.perf.targets.is_empty(),
        "perf 分区为空（至少应有默认目标）"
    );
    // speed.status=unreachable 属环境预期（如 test.sdu.edu.cn 不可达），不是缺陷；
    // 报告 speed 分区在服务端 API-07 顶层白名单内，unreachable 不影响上传校验。
    assert!(
        ["ok", "unreachable", "skipped"].contains(&full.speed.status.as_str()),
        "speed.status 非法: {}",
        full.speed.status
    );

    let first_hop = full
        .traceroute
        .first()
        .and_then(|trace| trace.hops.first())
        .and_then(|hop| hop.addrs.first().cloned())
        .unwrap_or_else(|| "*".to_string());
    let wifi_scan = full.wifi.scan.len();
    let perf_targets = full.perf.targets.len();
    let trace_targets = full.traceroute.len();
    println!(
        "collect_full ok: access={}, precheck={}, wifi_status={}, wifi_count={}, perf_targets={}, trace_targets={}, trace_first_hop={}, speed={}",
        full.network.access,
        full.precheck.classification,
        full.wifi.scan_status,
        wifi_scan,
        perf_targets,
        trace_targets,
        first_hop,
        full.speed.status
    );

    // 4) 报告组装（≤2MB、禁 float）
    let model = report::build_from_full(Some(&ticket_no), &full);
    let built = report::finalize(model, MAX_REPORT_BYTES)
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
    let canonical_bytes = canonical::canonical_bytes(&report_value).expect("报告禁止 float");
    assert_eq!(canonical_bytes, built.bytes, "报告必须是 canonical JSON");
    assert_eq!(
        report_value["precheck"]["classification"],
        full.precheck.classification.as_str()
    );
    assert_eq!(report_value["speed"]["status"], full.speed.status.as_str());
    // 跨仓契约：报告顶层键必须 ⊆ 服务端 API-07 白名单（architecture §10.3）。
    let top_object = report_value.as_object().expect("报告必须是 JSON 对象");
    for key in top_object.keys() {
        assert!(
            report::ALLOWED_TOP_LEVEL_KEYS.contains(&key.as_str()),
            "报告顶层键不在服务端白名单: {key}（会触发 400 invalid_payload）"
        );
    }
    assert!(
        top_object.get("cancelled").is_none(),
        "报告顶层不得输出 cancelled"
    );
    // 便于复验报告原文：设置 M2_REPORT_OUT 时落盘（上传前写出，失败也可检查）。
    if let Ok(out_path) = std::env::var("M2_REPORT_OUT") {
        let out_path = PathBuf::from(out_path.trim());
        if !out_path.as_os_str().is_empty() {
            if let Some(parent) = out_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&out_path, &built.bytes).unwrap_or_else(|err| {
                panic!("写入 M2_REPORT_OUT 失败（{}）: {err}", out_path.display())
            });
            println!(
                "report dump: path={}, bytes={}, hash={}",
                out_path.display(),
                built.bytes.len(),
                built.hash
            );
        }
    }
    println!(
        "report ok: bytes={}, hash={}, verdict={}, issue_count={}",
        built.bytes.len(),
        built.hash,
        built.verdict_level,
        built.issue_count
    );

    // 5) 上传（服务端 API-07；loopback http 由 is_safe_report_url 在 debug 放行）
    let upload_url = url::Url::parse(&format!(
        "{}{}",
        verified.payload.server.base_url.trim_end_matches('/'),
        verified.payload.server.upload_path
    ))
    .expect("上报 URL 非法");
    assert!(
        default_server::is_safe_report_url(&upload_url),
        "上报地址未通过安全校验（需 https 或 debug loopback http）"
    );
    let success = upload::upload_report(
        &client,
        UploadRequest {
            base_url: &verified.payload.server.base_url,
            upload_path: &verified.payload.server.upload_path,
            token: &verified.payload.token.value,
            report_bytes: &built.bytes,
            report_hash: &built.hash,
            tool_version: report::TOOL_VERSION,
        },
        &RetryPolicy::immediate(),
    )
    .await
    .unwrap_or_else(|err| panic!("上传失败: {} ({})", err.message, err.code()));
    let code = success.code.clone().expect("上传响应缺少报告短码 code");
    assert!(code.starts_with("DIAG-"), "报告短码格式错误: {code}");
    let ticket_no_response = success.ticket_no.unwrap_or_else(|| ticket_no.clone());
    let verdict_level = success
        .verdict_level
        .unwrap_or_else(|| built.verdict_level.clone());
    println!("upload ok: code={code}, ticket_no={ticket_no_response}");

    // 6) 输出可解析 JSON（M2 冒烟编排读取）
    println!(
        "{}",
        serde_json::json!({
            "ok": true,
            "code": code,
            "ticket_no": ticket_no_response,
            "verdict_level": verdict_level,
            "bytes": built.bytes.len(),
            "precheck": full.precheck.classification,
            "access": full.network.access,
            "wifi": wifi_scan,
            "perf": perf_targets,
            "trace": trace_targets,
            "speed": full.speed.status,
            "report_hash": built.hash,
        })
    );
}
