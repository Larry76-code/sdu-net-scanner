//! 提权助手（architecture §7.6）：同一二进制隐藏模式 --privileged-helper --op=<json>。
//!
//! 约束：助手不加载 UI、不联网、只接受白名单 op（set_time / set_dns / set_proxy），
//! 参数严格校验后经平台白名单 API 执行；不执行任意命令、不调用 shell。
//! stdout 返回 JSON；由于 ShellExecuteExW(runas) 无法回传 stdout，父进程另用
//! --result-file 读取同一份 JSON（文件仅允许位于系统临时目录且前缀固定）。

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 助手模式命令行开关。
pub const HELPER_FLAG: &str = "--privileged-helper";
/// op 参数前缀。
pub const OP_PREFIX: &str = "--op=";
/// 结果文件参数前缀。
pub const RESULT_FILE_PREFIX: &str = "--result-file=";
/// 系统时间允许区间下界（2000-01-01T00:00:00Z）。
pub const MIN_EPOCH_SECS: i64 = 946_684_800;
/// 系统时间允许区间上界（2100-01-01T00:00:00Z）。
pub const MAX_EPOCH_SECS: i64 = 4_102_444_800;
/// 结果文件名前缀（限制父进程指定的写入目标）。
const RESULT_FILE_STEM: &str = "sdu-net-scanner-helper-";

/// 白名单提权操作（助手只接受这些）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum HelperOp {
    /// 设置系统时间（epoch 秒，UTC）。
    SetTime {
        /// 目标 Unix 时间戳（秒）。
        epoch_secs: i64,
    },
    /// 设置接口 DNS。
    SetDns {
        /// 接口 GUID（{...}）。
        adapter_guid: String,
        /// DNS 服务器列表（1..=4）。
        servers: Vec<String>,
    },
    /// 设置/禁用 WinINET 代理（HKCU 用户级）。
    SetProxy {
        /// 是否启用。
        enabled: bool,
        /// 代理服务器 host:port（可带 socks= 前缀）。
        server: Option<String>,
        /// PAC 地址。
        pac: Option<String>,
    },
}

impl HelperOp {
    /// op 名称（日志/响应）。
    pub fn name(&self) -> &'static str {
        match self {
            Self::SetTime { .. } => "set_time",
            Self::SetDns { .. } => "set_dns",
            Self::SetProxy { .. } => "set_proxy",
        }
    }
}

/// 助手执行结果（父进程视角）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperOutcome {
    /// 执行成功。
    Ok,
    /// 用户取消 UAC / 拒绝授权。
    Denied,
    /// 执行失败（原因）。
    Failed(String),
}

/// 解析后的助手请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperRequest {
    /// 白名单操作。
    pub op: HelperOp,
    /// 可选结果文件（仅临时目录）。
    pub result_file: Option<PathBuf>,
}

/// 助手 stdout/结果文件 JSON。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperResponse {
    /// 是否成功。
    pub ok: bool,
    /// 操作名。
    pub op: String,
    /// 失败原因。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn valid_guid(text: &str) -> bool {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|value| value.strip_suffix('}'))
        .unwrap_or(trimmed);
    if inner.len() != 36 {
        return false;
    }
    inner.char_indices().all(|(index, ch)| match index {
        8 | 13 | 18 | 23 => ch == '-',
        _ => ch.is_ascii_hexdigit(),
    })
}

fn validate_result_path(text: &str) -> Result<PathBuf, String> {
    if text.is_empty() {
        return Err("结果文件路径为空".to_string());
    }
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err("结果文件必须是绝对路径".to_string());
    }
    let Some(file_name) = path.file_name().and_then(|value| value.to_str()) else {
        return Err("结果文件名非法".to_string());
    };
    if !file_name.starts_with(RESULT_FILE_STEM) || !file_name.ends_with(".json") {
        return Err("结果文件名必须以 sdu-net-scanner-helper- 开头且为 .json".to_string());
    }
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let temp = std::env::temp_dir();
    let temp_canonical = std::fs::canonicalize(&temp).unwrap_or(temp);
    let parent_canonical =
        std::fs::canonicalize(parent).map_err(|_| "结果文件父目录不存在".to_string())?;
    if parent_canonical != temp_canonical {
        return Err("结果文件必须位于系统临时目录".to_string());
    }
    Ok(path)
}

/// 解析助手命令行参数（不含程序名）。
pub fn parse_helper_args(args: &[String]) -> Result<HelperRequest, String> {
    if args.first().map(String::as_str) != Some(HELPER_FLAG) {
        return Err(format!("首个参数必须为 {HELPER_FLAG}"));
    }
    let mut op_raw: Option<&str> = None;
    let mut result_raw: Option<&str> = None;
    for arg in args.iter().skip(1) {
        if let Some(value) = arg.strip_prefix(OP_PREFIX) {
            if op_raw.is_some() {
                return Err("--op 只能出现一次".to_string());
            }
            op_raw = Some(value);
        } else if let Some(value) = arg.strip_prefix(RESULT_FILE_PREFIX) {
            if result_raw.is_some() {
                return Err("--result-file 只能出现一次".to_string());
            }
            result_raw = Some(value);
        } else {
            return Err(format!("未知参数: {arg}"));
        }
    }
    let Some(op_raw) = op_raw else {
        return Err("缺少 --op=<json>".to_string());
    };
    let op: HelperOp =
        serde_json::from_str(op_raw).map_err(|err| format!("--op 不是合法白名单操作: {err}"))?;
    let result_file = match result_raw {
        Some(text) => Some(validate_result_path(text)?),
        None => None,
    };
    Ok(HelperRequest { op, result_file })
}

/// 白名单参数校验（执行前必须通过）。
pub fn validate_op(op: &HelperOp) -> Result<(), String> {
    match op {
        HelperOp::SetTime { epoch_secs } => {
            if *epoch_secs < MIN_EPOCH_SECS || *epoch_secs > MAX_EPOCH_SECS {
                return Err(format!("时间戳超出允许范围: {epoch_secs}"));
            }
        }
        HelperOp::SetDns {
            adapter_guid,
            servers,
        } => {
            if !valid_guid(adapter_guid) {
                return Err("接口 GUID 格式非法".to_string());
            }
            if servers.is_empty() || servers.len() > 4 {
                return Err("DNS 服务器数量必须为 1..=4".to_string());
            }
            for server in servers {
                if server.parse::<std::net::IpAddr>().is_err() {
                    return Err(format!("DNS 服务器不是合法 IP: {server}"));
                }
            }
        }
        HelperOp::SetProxy {
            enabled,
            server,
            pac,
        } => {
            if let Some(pac) = pac {
                if !(pac.starts_with("http://") || pac.starts_with("https://")) {
                    return Err("PAC 地址必须为 http(s) URL".to_string());
                }
                if pac.len() > 2048 || pac.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
                    return Err("PAC 地址包含非法字符".to_string());
                }
                if server.is_some() {
                    return Err("PAC 与代理服务器不能同时设置".to_string());
                }
                if !*enabled {
                    return Err("设置 PAC 时 enabled 必须为 true".to_string());
                }
            } else if *enabled {
                let Some(server) = server else {
                    return Err("启用代理时必须提供服务器地址".to_string());
                };
                super::proxy::parse_host_port(server)?;
            } else if server.is_some() {
                return Err("禁用代理时不能提供服务器地址".to_string());
            }
        }
    }
    Ok(())
}

/// 经平台白名单 API 执行操作（仅在助手进程内调用）。
pub fn execute_op(op: &HelperOp) -> Result<(), String> {
    match op {
        HelperOp::SetTime { epoch_secs } => crate::platform::current()
            .set_system_time(*epoch_secs)
            .map_err(|err| err.to_string()),
        HelperOp::SetDns {
            adapter_guid,
            servers,
        } => crate::platform::current()
            .set_dns_servers(adapter_guid, servers)
            .map_err(|err| err.to_string()),
        HelperOp::SetProxy {
            enabled,
            server,
            pac,
        } => crate::platform::current()
            .set_wininet_proxy(*enabled, server.as_deref(), pac.as_deref())
            .map_err(|err| err.to_string()),
    }
}

fn write_result_file(path: &Path, text: &str) -> Result<(), String> {
    use std::fs::OpenOptions;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|err| format!("创建结果文件失败: {err}"))?;
    file.write_all(text.as_bytes())
        .map_err(|err| format!("写入结果文件失败: {err}"))?;
    file.flush()
        .map_err(|err| format!("刷新结果文件失败: {err}"))?;
    Ok(())
}

fn print_json(text: &str) {
    let mut stdout = std::io::stdout();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

/// 若命令行是提权助手模式则执行并退出进程；返回 false 表示正常应用模式。
pub fn run_if_helper<I: IntoIterator<Item = String>>(args: I) -> bool {
    let args: Vec<String> = args.into_iter().collect();
    if args.first().map(String::as_str) != Some(HELPER_FLAG) {
        return false;
    }
    let (response, exit_code) = match parse_helper_args(&args) {
        Ok(request) => {
            let outcome = validate_op(&request.op).and_then(|()| execute_op(&request.op));
            let (response, exit_code) = match outcome {
                Ok(()) => (
                    HelperResponse {
                        ok: true,
                        op: request.op.name().to_string(),
                        error: None,
                    },
                    0,
                ),
                Err(error) => (
                    HelperResponse {
                        ok: false,
                        op: request.op.name().to_string(),
                        error: Some(error),
                    },
                    1,
                ),
            };
            if let Some(path) = &request.result_file {
                let text = serde_json::to_string(&response).unwrap_or_else(|_| {
                    "{\"ok\":false,\"op\":\"unknown\",\"error\":\"serialize\"}".to_string()
                });
                if let Err(error) = write_result_file(path, &text) {
                    tracing_free_stderr(&format!("结果文件写入失败: {error}"));
                }
            }
            (response, exit_code)
        }
        Err(error) => (
            HelperResponse {
                ok: false,
                op: "unknown".to_string(),
                error: Some(error),
            },
            2,
        ),
    };
    let text = serde_json::to_string(&response).unwrap_or_else(|_| {
        "{\"ok\":false,\"op\":\"unknown\",\"error\":\"serialize\"}".to_string()
    });
    print_json(&text);
    std::process::exit(exit_code);
}

fn tracing_free_stderr(message: &str) {
    let _ = writeln!(std::io::stderr(), "{message}");
}

/// 父进程拉起提权助手（ShellExecuteExW runas）；UAC 取消返回 Denied。
pub fn run_elevated(op: &HelperOp) -> HelperOutcome {
    if let Err(error) = validate_op(op) {
        return HelperOutcome::Failed(error);
    }
    #[cfg(windows)]
    {
        elevated_windows::launch(op)
    }
    #[cfg(not(windows))]
    {
        HelperOutcome::Failed("当前平台不支持提权助手".to_string())
    }
}

#[cfg(windows)]
mod elevated_windows {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HINSTANCE, HWND, WAIT_OBJECT_0};
    use windows::Win32::System::Registry::HKEY;
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    use super::{
        HelperOp, HelperOutcome, HelperResponse, HELPER_FLAG, OP_PREFIX, RESULT_FILE_PREFIX,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// 按 CommandLineToArgvW 规则转义：整体加引号；引号前反斜杠按 2n+1 加倍，
    /// 末尾反斜杠按 2n 加倍（保证路径与 JSON 原样传递）。
    fn quote_arg(text: &str) -> String {
        let mut escaped = String::with_capacity(text.len() + 2);
        escaped.push('"');
        let mut backslashes = 0usize;
        for ch in text.chars() {
            match ch {
                '\\' => backslashes += 1,
                '"' => {
                    escaped.push_str(&"\\".repeat(backslashes * 2 + 1));
                    escaped.push('"');
                    backslashes = 0;
                }
                _ => {
                    escaped.push_str(&"\\".repeat(backslashes));
                    escaped.push(ch);
                    backslashes = 0;
                }
            }
        }
        escaped.push_str(&"\\".repeat(backslashes * 2));
        escaped.push('"');
        escaped
    }

    fn read_result(path: &std::path::Path) -> HelperOutcome {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                return HelperOutcome::Failed(format!("提权助手未返回结果: {err}"));
            }
        };
        let response: HelperResponse = match serde_json::from_slice(&bytes) {
            Ok(response) => response,
            Err(err) => {
                return HelperOutcome::Failed(format!("提权助手结果不是合法 JSON: {err}"));
            }
        };
        if response.ok {
            HelperOutcome::Ok
        } else {
            HelperOutcome::Failed(
                response
                    .error
                    .unwrap_or_else(|| "提权助手执行失败".to_string()),
            )
        }
    }

    pub fn launch(op: &HelperOp) -> HelperOutcome {
        let op_json = match serde_json::to_string(op) {
            Ok(text) => text,
            Err(err) => return HelperOutcome::Failed(format!("序列化 op 失败: {err}")),
        };
        let result_path = std::env::temp_dir().join(format!(
            "sdu-net-scanner-helper-{}.json",
            uuid::Uuid::new_v4().simple()
        ));
        let result_text = result_path.to_string_lossy().to_string();
        let parameters = format!(
            "{HELPER_FLAG} {OP_PREFIX}{} {RESULT_FILE_PREFIX}{}",
            quote_arg(&op_json),
            quote_arg(&result_text)
        );
        let exe = match std::env::current_exe() {
            Ok(path) => path,
            Err(err) => return HelperOutcome::Failed(format!("获取自身路径失败: {err}")),
        };
        let exe_text = exe.to_string_lossy().to_string();
        let verb = wide("runas");
        let file = wide(&exe_text);
        let params = wide(&parameters);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            hwnd: HWND::default(),
            lpVerb: PCWSTR::from_raw(verb.as_ptr()),
            lpFile: PCWSTR::from_raw(file.as_ptr()),
            lpParameters: PCWSTR::from_raw(params.as_ptr()),
            lpDirectory: PCWSTR::null(),
            nShow: SW_HIDE.0,
            hInstApp: HINSTANCE::default(),
            lpIDList: std::ptr::null_mut::<c_void>(),
            lpClass: PCWSTR::null(),
            hkeyClass: HKEY::default(),
            dwHotKey: 0,
            Anonymous: Default::default(),
            hProcess: HANDLE::default(),
        };
        if let Err(err) = unsafe { ShellExecuteExW(&mut info) } {
            // ERROR_CANCELLED = 1223：用户在 UAC 对话框点了取消。
            if err.code().0 as u32 == 1223 {
                return HelperOutcome::Denied;
            }
            return HelperOutcome::Failed(format!("启动提权助手失败: {err}"));
        }
        let process = info.hProcess;
        if process.is_invalid() {
            return HelperOutcome::Failed("未获取提权助手进程句柄".to_string());
        }
        let wait = unsafe { WaitForSingleObject(process, 60_000) };
        let outcome = if wait == WAIT_OBJECT_0 {
            read_result(&result_path)
        } else {
            HelperOutcome::Failed("提权助手执行超时（60s）".to_string())
        };
        let _ = unsafe { CloseHandle(process) };
        let _ = std::fs::remove_file(&result_path);
        outcome
    }

    #[cfg(test)]
    mod tests {
        use super::quote_arg;

        #[test]
        fn quotes_arguments_per_command_line_rules() {
            assert_eq!(quote_arg("a b"), r#""a b""#);
            assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
            assert_eq!(quote_arg(r"C:\Temp\x.json"), r#""C:\Temp\x.json""#);
            // 末尾反斜杠必须加倍，否则会吃掉右引号。
            assert_eq!(quote_arg(r"C:\"), r#""C:\\""#);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_valid_helper_arguments() {
        let request = parse_helper_args(&args(&[
            HELPER_FLAG,
            "--op={\"op\":\"set_time\",\"epoch_secs\":1700000000}",
        ]))
        .expect("解析应成功");
        assert_eq!(
            request.op,
            HelperOp::SetTime {
                epoch_secs: 1_700_000_000
            }
        );
        assert!(request.result_file.is_none());

        let request = parse_helper_args(&args(&[
            HELPER_FLAG,
            "--op={\"op\":\"set_dns\",\"adapter_guid\":\"{4D36E972-E325-11CE-BFC1-08002BE10318}\",\"servers\":[\"10.2.12.153\"]}",
        ]))
        .expect("解析应成功");
        assert!(matches!(request.op, HelperOp::SetDns { .. }));
    }

    #[test]
    fn rejects_non_helper_or_malformed_arguments() {
        assert!(!run_if_helper(Vec::<String>::new()));
        assert!(!run_if_helper(args(&["--other"])));
        assert!(parse_helper_args(&args(&[])).is_err());
        assert!(
            parse_helper_args(&args(&["--op={\"op\":\"set_time\",\"epoch_secs\":1}"])).is_err()
        );
        assert!(
            parse_helper_args(&args(&[HELPER_FLAG, "--op={\"op\":\"calc\",\"x\":1}"])).is_err()
        );
        assert!(parse_helper_args(&args(&[
            HELPER_FLAG,
            "--op={\"op\":\"set_time\",\"epoch_secs\":1,\"cmd\":\"whoami\"}"
        ]))
        .is_err());
        assert!(parse_helper_args(&args(&[
            HELPER_FLAG,
            "--op={\"op\":\"set_time\",\"epoch_secs\":1}",
            "--unknown"
        ]))
        .is_err());
    }

    #[test]
    fn validates_whitelisted_operations() {
        assert!(validate_op(&HelperOp::SetTime {
            epoch_secs: 1_700_000_000
        })
        .is_ok());
        assert!(validate_op(&HelperOp::SetTime { epoch_secs: 0 }).is_err());
        assert!(validate_op(&HelperOp::SetTime {
            epoch_secs: MAX_EPOCH_SECS + 1
        })
        .is_err());

        let guid = "{4D36E972-E325-11CE-BFC1-08002BE10318}".to_string();
        assert!(validate_op(&HelperOp::SetDns {
            adapter_guid: guid.clone(),
            servers: vec!["10.2.12.153".to_string(), "223.5.5.5".to_string()],
        })
        .is_ok());
        assert!(validate_op(&HelperOp::SetDns {
            adapter_guid: guid.clone(),
            servers: Vec::new(),
        })
        .is_err());
        assert!(validate_op(&HelperOp::SetDns {
            adapter_guid: guid.clone(),
            servers: (0..5).map(|_| "10.2.12.153".to_string()).collect(),
        })
        .is_err());
        assert!(validate_op(&HelperOp::SetDns {
            adapter_guid: guid.clone(),
            servers: vec!["not-an-ip".to_string()],
        })
        .is_err());
        assert!(validate_op(&HelperOp::SetDns {
            adapter_guid: "bad-guid".to_string(),
            servers: vec!["10.2.12.153".to_string()],
        })
        .is_err());

        assert!(validate_op(&HelperOp::SetProxy {
            enabled: true,
            server: Some("127.0.0.1:7890".to_string()),
            pac: None,
        })
        .is_ok());
        assert!(validate_op(&HelperOp::SetProxy {
            enabled: true,
            server: Some("127.0.0.1".to_string()),
            pac: None,
        })
        .is_err());
        assert!(validate_op(&HelperOp::SetProxy {
            enabled: false,
            server: None,
            pac: None,
        })
        .is_ok());
        assert!(validate_op(&HelperOp::SetProxy {
            enabled: false,
            server: Some("127.0.0.1:7890".to_string()),
            pac: None,
        })
        .is_err());
        assert!(validate_op(&HelperOp::SetProxy {
            enabled: true,
            server: None,
            pac: Some("https://pac.sdu.edu.cn/proxy.pac".to_string()),
        })
        .is_ok());
        assert!(validate_op(&HelperOp::SetProxy {
            enabled: true,
            server: Some("127.0.0.1:7890".to_string()),
            pac: Some("https://pac.sdu.edu.cn/proxy.pac".to_string()),
        })
        .is_err());
        assert!(validate_op(&HelperOp::SetProxy {
            enabled: true,
            server: None,
            pac: Some("file:///c:/evil.pac".to_string()),
        })
        .is_err());
    }

    #[test]
    fn restricts_result_file_to_temp_directory() {
        assert!(parse_helper_args(&args(&[
            HELPER_FLAG,
            "--op={\"op\":\"set_time\",\"epoch_secs\":1700000000}",
            "--result-file=C:\\Windows\\evil.json",
        ]))
        .is_err());
        assert!(parse_helper_args(&args(&[
            HELPER_FLAG,
            "--op={\"op\":\"set_time\",\"epoch_secs\":1700000000}",
            "--result-file=relative.json",
        ]))
        .is_err());
    }

    #[test]
    fn invalid_operations_never_launch_elevation() {
        // run_elevated 在校验失败时直接返回，不触发 UAC（测试环境安全）。
        let outcome = run_elevated(&HelperOp::SetTime { epoch_secs: 0 });
        assert!(matches!(outcome, HelperOutcome::Failed(_)));
        let outcome = run_elevated(&HelperOp::SetProxy {
            enabled: true,
            server: Some("bad host".to_string()),
            pac: None,
        });
        assert!(matches!(outcome, HelperOutcome::Failed(_)));
    }
}
