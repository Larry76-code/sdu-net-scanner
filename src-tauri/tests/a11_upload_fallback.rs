//! A11 上传失败兜底端到端验收（自动化）。
//!
//! 验收路径（对应 acceptance-matrix A11「上传失败兜底」）：
//! 1. 读取服务端签发的配置（M1_CONFIG，服务端 T06/T07 产物）并验签；
//! 2. 保存为当前配置（数据目录 M1_DATA_DIR，否则用临时目录）；
//! 3. **仅把上报基地址指向未监听端口** `http://127.0.0.1:1`（debug 下 loopback http
//!    通过安全校验，连接被立即拒绝），其余配置（令牌/上传路径/工单）保持服务端签发值；
//! 4. 执行 `report_build_and_upload` 的核心实现（命令体）：
//!    - 必须返回 `ok:false` 且 `saved_path` 非空；
//!    - 兜底导出的文件必须存在，内容为合法报告 JSON（含 schema_version / ticket）；
//!    - 同时保留 `pending-report.json`（A18 续传提示）。
//!
//! 运行（真机/需环境；未设置 M1_CONFIG 时打印 SKIP 并直接通过，不阻塞常规门禁）：
//! ```text
//! $env:M1_CONFIG="<config-envelope.json>"
//! $env:M1_DATA_DIR="<临时数据目录>"   # 可选
//! cargo test --test a11_upload_fallback -- --ignored --nocapture
//! ```

use std::path::PathBuf;
use std::time::Duration;

use sdu_net_scanner_lib::config::signature;
use sdu_net_scanner_lib::ipc::{build_and_upload_report, AppState};
use sdu_net_scanner_lib::upload::pending;

/// 未监听端口（连接立即被拒绝；debug 下 loopback http 允许上报）。
const DEAD_BASE_URL: &str = "http://127.0.0.1:1";

fn skip(message: &str) {
    println!("SKIP a11_upload_fallback: {message}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "真机/需环境：需 M1_CONFIG（服务端签发配置）；由 A11 验收编排 --ignored 运行"]
async fn upload_failure_falls_back_to_saved_report_file() {
    let Ok(config_path) = std::env::var("M1_CONFIG") else {
        skip("未设置 M1_CONFIG（由 A11 验收编排注入服务端签发配置）");
        return;
    };
    let config_path = PathBuf::from(config_path.trim());
    if config_path.as_os_str().is_empty() {
        skip("M1_CONFIG 为空");
        return;
    }
    let data_dir = std::env::var("M1_DATA_DIR")
        .map(|value| PathBuf::from(value.trim()))
        .unwrap_or_else(|_| {
            std::env::temp_dir().join(format!("sdu-net-scanner-a11-e2e-{}", std::process::id()))
        });
    std::fs::create_dir_all(&data_dir).expect("创建 A11 数据目录失败");

    // 1) 服务端签发的配置：读取 + 验签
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

    // 2) 保存当前配置（数据目录独立，避免污染真实应用数据）
    let state = AppState::with_data_root(data_dir.clone());
    state
        .store
        .save(&verified, "a11-e2e")
        .unwrap_or_else(|err| panic!("保存配置失败: {} ({})", err.message, err.code));
    assert_eq!(
        state
            .store
            .current_view()
            .expect("读取当前配置视图")
            .expect("保存后必须能读回配置")
            .ticket_no,
        ticket_no
    );

    // 3) 上传地址指向未监听端口（其余配置仍为服务端签发值）
    let started = std::time::Instant::now();
    let result = build_and_upload_report(&state, Some(DEAD_BASE_URL))
        .await
        .expect("report_build_and_upload 失败也应以 ok:false 结果返回（不得抛 IPC 错误）");
    println!(
        "report_build_and_upload: ok={}, elapsed={}ms",
        result.ok,
        started.elapsed().as_millis()
    );

    // 4) 断言失败兜底：ok:false + 非空 saved_path + 文件存在 + 合法报告 JSON
    assert!(!result.ok, "上报地址不可达时必须返回 ok:false");
    let saved_path = result
        .saved_path
        .clone()
        .expect("上传失败必须返回非空 saved_path（BR-12）");
    assert!(!saved_path.is_empty(), "saved_path 不得为空串");
    let saved = PathBuf::from(&saved_path);
    assert!(
        saved.exists(),
        "兜底导出文件必须存在（可能被清理或写盘失败）: {saved_path}"
    );
    let file_bytes = std::fs::read(&saved).expect("读取兜底导出文件失败");
    assert!(!file_bytes.is_empty(), "兜底导出文件不得为空");
    let report: serde_json::Value =
        serde_json::from_slice(&file_bytes).expect("兜底导出文件必须是合法 JSON 报告");
    assert_eq!(report["schema_version"], 1, "报告缺少 schema_version");
    assert_eq!(
        report["ticket"]["no"], ticket_no,
        "兜底报告 ticket.no 与服务端签发配置不一致"
    );
    assert!(!saved_path.contains(".tmp"), "saved_path 不得是临时文件");

    // 5) 失败同时保留 pending-report.json（A18 续传提示，不删除）
    let pending = pending::read_at(&data_dir)
        .expect("读取 pending-report.json")
        .expect("上传失败必须保留 pending-report.json");
    assert_eq!(pending.ticket_no.as_deref(), Some(ticket_no.as_str()));
    assert_eq!(
        pending.bytes,
        file_bytes.len(),
        "pending 报告字节数与导出文件一致"
    );
    let reused = pending
        .to_built()
        .expect("pending 报告必须可恢复（同一 hash）");
    assert_eq!(
        reused.bytes, file_bytes,
        "续传报告与兜底导出必须为同一 bytes"
    );

    // 6) 输出可解析 JSON（验收编排读取）
    println!(
        "{}",
        serde_json::json!({
            "ok": false,
            "saved_path": saved_path,
            "report_bytes": file_bytes.len(),
            "ticket_no": ticket_no,
            "pending": pending::path_at(&data_dir).to_string_lossy(),
            "elapsed_ms": started.elapsed().as_millis(),
        })
    );
    let _ = Duration::from_millis(0);
}
