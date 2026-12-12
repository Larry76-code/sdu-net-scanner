//! 单一当前配置存储（D30）：
//! - Windows: %APPDATA%\SDU\NetScanner\config.json（创建 0600 权限尽力收紧）
//! - 原子写（tmp + rename），损坏/过期不阻塞独立模式（BR-01 / B5）。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::default_server;
use crate::config::signature::VerifiedEnvelope;
use crate::config::{ConfigPayload, CurrentConfigView};
use crate::ipc::AppError;
use crate::timeutil;

/// 当前配置文件名。
pub const CONFIG_FILE: &str = "config.json";

/// 本地配置存储。
#[derive(Debug, Clone)]
pub struct ConfigStore {
    root: PathBuf,
}

/// 从磁盘读取的当前配置（已做轻量有效性检查，不重复验签）。
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    /// payload。
    pub payload: ConfigPayload,
    /// 签名 kid。
    pub kid: String,
    /// 导入时间。
    pub imported_at: String,
    /// 导入来源（offline/clipboard/deep_link/raw_code）。
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredFile {
    envelope: Value,
    imported_at: String,
    source: String,
}

impl ConfigStore {
    /// 使用应用数据目录。
    pub fn default_store() -> Self {
        Self {
            root: default_server::data_root(),
        }
    }

    /// 使用指定目录（测试/注入用）。
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 数据根目录。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 配置文件路径。
    pub fn config_path(&self) -> PathBuf {
        self.root.join(CONFIG_FILE)
    }

    /// 读取当前配置：不存在 -> Ok(None)；损坏/过期 -> Err(对应错误码)。
    pub fn load(&self) -> Result<Option<LoadedConfig>, AppError> {
        let path = self.config_path();
        if !path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path)
            .map_err(|err| AppError::config_invalid(format!("读取本地配置失败: {err}")))?;
        let stored: StoredFile = serde_json::from_str(&text)
            .map_err(|err| AppError::config_invalid(format!("本地配置损坏: {err}")))?;
        // 低成本完整性校验：启动时重新验签（Ed25519 很快），同时校验 kid/结构/时效/上报地址。
        let verified = crate::config::signature::verify_envelope(&stored.envelope)?;
        let payload = verified.payload;
        let kid = verified.kid;

        Ok(Some(LoadedConfig {
            payload,
            kid,
            imported_at: stored.imported_at,
            source: stored.source,
        }))
    }

    /// 当前配置视图（独立模式返回 None）。
    pub fn current_view(&self) -> Result<Option<CurrentConfigView>, AppError> {
        Ok(self
            .load()?
            .map(|loaded| CurrentConfigView::from_payload(&loaded.payload, &loaded.kid)))
    }

    /// 保存已验证配置（覆盖旧配置，原子写）。
    pub fn save(
        &self,
        verified: &VerifiedEnvelope,
        source: &str,
    ) -> Result<CurrentConfigView, AppError> {
        fs::create_dir_all(&self.root)
            .map_err(|err| AppError::internal(format!("创建配置目录失败: {err}")))?;
        let stored = StoredFile {
            envelope: verified.envelope.clone(),
            imported_at: timeutil::now_rfc3339(),
            source: source.to_string(),
        };
        let bytes = serde_json::to_vec(&stored)
            .map_err(|err| AppError::internal(format!("序列化配置失败: {err}")))?;
        let path = self.config_path();
        let tmp = path.with_extension("json.tmp");
        write_private(&tmp, &bytes)
            .map_err(|err| AppError::internal(format!("写入配置失败: {err}")))?;
        replace_file_atomic(&tmp, &path)
            .map_err(|err| AppError::internal(format!("提交配置失败: {err}")))?;
        Ok(CurrentConfigView::from_payload(
            &verified.payload,
            &verified.kid,
        ))
    }

    /// 清除配置（进入独立模式）。
    pub fn clear(&self) -> Result<(), AppError> {
        let path = self.config_path();
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|err| AppError::internal(format!("清除配置失败: {err}")))?;
        }
        Ok(())
    }
}

/// 原子替换文件：Windows 用 ReplaceFileW（失败回退 rename），其它平台 rename 覆盖。
fn replace_file_atomic(tmp: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
        if target.exists() {
            let target_wide: Vec<u16> = target
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let replacement_wide: Vec<u16> = tmp
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let result = unsafe {
                ReplaceFileW(
                    PCWSTR::from_raw(target_wide.as_ptr()),
                    PCWSTR::from_raw(replacement_wide.as_ptr()),
                    PCWSTR::null(),
                    REPLACE_FILE_FLAGS(0),
                    None,
                    None,
                )
            };
            if result.is_ok() {
                return Ok(());
            }
        }
        fs::rename(tmp, target)
    }
    #[cfg(not(target_os = "windows"))]
    {
        fs::rename(tmp, target)
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(bytes)
    }
    #[cfg(not(unix))]
    {
        // Windows: 文件位于 %APPDATA%\SDU\NetScanner（用户级 ACL），不额外改 ACL。
        fs::write(path, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::signature::verify_envelope;
    use crate::config::test_support::{base_payload, TempDir};
    use crate::ipc::codes;

    fn saved_store() -> (TempDir, ConfigStore) {
        let dir = TempDir::new();
        let store = ConfigStore::at(dir.path());
        (dir, store)
    }

    #[test]
    fn missing_config_means_standalone() {
        let (_dir, store) = saved_store();
        assert!(store.load().expect("读取应成功").is_none());
        assert!(store.current_view().expect("视图应成功").is_none());
    }

    #[test]
    fn save_load_clear_roundtrip() {
        let (_dir, store) = saved_store();
        let signer = crate::config::test_support::TestSigner::new("test-store-ok");
        let envelope = signer.envelope(base_payload());
        let verified = verify_envelope(&envelope).expect("信封合法");
        let view = store.save(&verified, "unit-test").expect("保存应成功");
        assert_eq!(view.ticket_no, "ZX-20260308-0001");
        assert_eq!(view.mode, "configured");

        let loaded = store.load().expect("读取应成功").expect("必须存在");
        assert_eq!(loaded.kid, "test-store-ok");
        assert_eq!(loaded.source, "unit-test");
        assert_eq!(loaded.payload.ticket.no, "ZX-20260308-0001");

        store.clear().expect("清除应成功");
        assert!(store.load().expect("读取应成功").is_none());
    }

    #[test]
    fn corrupted_config_reports_invalid() {
        let (dir, store) = saved_store();
        std::fs::write(dir.path().join(CONFIG_FILE), b"{not-json").expect("写坏配置");
        let error = store.load().expect_err("损坏配置必须报错");
        assert_eq!(error.code, codes::CONFIG_INVALID);
    }

    #[test]
    fn expired_config_reports_expired() {
        let (dir, store) = saved_store();
        let signer = crate::config::test_support::TestSigner::new("test-store-expired");
        let mut payload = base_payload();
        payload["exp"] = Value::String("2000-01-01T00:00:00Z".to_string());
        let envelope = signer.envelope(payload);
        let stored = StoredFile {
            envelope,
            imported_at: "2000-01-01T00:00:00Z".to_string(),
            source: "unit-test".to_string(),
        };
        std::fs::write(
            dir.path().join(CONFIG_FILE),
            serde_json::to_vec(&stored).expect("序列化"),
        )
        .expect("写配置");
        let error = store.load().expect_err("过期配置必须报错");
        assert_eq!(error.code, codes::CONFIG_EXPIRED);
    }

    #[test]
    fn unsafe_http_server_reports_invalid() {
        let (dir, store) = saved_store();
        let signer = crate::config::test_support::TestSigner::new("test-store-http");
        let mut payload = base_payload();
        payload["server"]["base_url"] = Value::String("http://net-tool.test.invalid".to_string());
        let envelope = signer.envelope(payload);
        let stored = StoredFile {
            envelope,
            imported_at: "2026-12-13T00:00:00Z".to_string(),
            source: "unit-test".to_string(),
        };
        std::fs::write(
            dir.path().join(CONFIG_FILE),
            serde_json::to_vec(&stored).expect("序列化"),
        )
        .expect("写配置");
        let error = store.load().expect_err("非 https 上报地址必须拒绝");
        assert_eq!(error.code, codes::CONFIG_INVALID);
    }
}
