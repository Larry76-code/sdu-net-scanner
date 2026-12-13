//! 系统时钟修复（architecture §7.2 / service_logic §3.6.1，BR-07）。
//!
//! 检测：服务器 HTTP Date 头（或 NTP，T17 用 HTTP Date）与本地时间比较，偏差 >120s 判异常。
//! 修复：提权助手 SetSystemTime 同步；复测仍 >120s 记失败并提示手动处理；
//! 时间不回滚（architecture §7.1：时间不回滚——记录即可）。

use serde_json::json;

use super::helper::{HelperOp, HelperOutcome};
use super::{
    current_value, make_result, FixApplyRequest, FixApplyResult, FixEnvironment, FixItem,
    FixOption, OPTION_GUIDE,
};

/// 修复项 key。
pub const KEY: &str = "clock";
/// 选项：立即同步。
pub const OPTION_SYNC: &str = "sync";
/// 异常阈值（BR-07）。
pub const SKEW_THRESHOLD_SECS: i64 = 120;

/// 检测时钟偏差（BR-07）。
pub async fn detect(env: &dyn FixEnvironment) -> FixItem {
    let now = env.now_unix();
    let server = env.server_unix().await;
    let skew = server.map(|value| value - now);
    let abnormal = skew
        .map(|value| value.abs() > SKEW_THRESHOLD_SECS)
        .unwrap_or(false);
    let options = if abnormal {
        if env.can_elevate() {
            vec![FixOption::new(OPTION_SYNC, "立即同步")]
        } else {
            vec![FixOption::guide()]
        }
    } else {
        Vec::new()
    };
    FixItem {
        key: KEY.to_string(),
        abnormal,
        detected: json!({"skew_sec": skew.unwrap_or(0)}),
        needs_privilege: abnormal && env.can_elevate(),
        options,
    }
}

/// 应用时钟修复：先取服务器时间，再提权设置并复测。
pub async fn apply(env: &dyn FixEnvironment, request: &FixApplyRequest) -> FixApplyResult {
    let original = current_value(env, KEY).await;
    if request.option_id == OPTION_GUIDE {
        return make_result(
            KEY,
            "skipped",
            "当前平台不支持自动同步时间，请按引导在系统设置中开启自动时间",
            original,
            false,
        );
    }
    if request.option_id != OPTION_SYNC {
        return make_result(
            KEY,
            "failed",
            format!("未知时钟修复选项: {}", request.option_id),
            original,
            false,
        );
    }
    let now = env.now_unix();
    let Some(server) = env.server_unix().await else {
        return make_result(
            KEY,
            "failed",
            "无法获取服务器时间（HTTP Date），请手动校准系统时间",
            original,
            false,
        );
    };
    match env
        .apply_privileged(HelperOp::SetTime { epoch_secs: server })
        .await
    {
        HelperOutcome::Denied => make_result(
            KEY,
            "denied",
            "已取消授权（UAC），系统时间未修改",
            original,
            true,
        ),
        HelperOutcome::Failed(error) => make_result(
            KEY,
            "failed",
            format!("同步系统时间失败：{error}"),
            original,
            true,
        ),
        HelperOutcome::Ok => {
            let now_after = env.now_unix();
            let server_after = env.server_unix().await.unwrap_or(server);
            let skew_after = (server_after - now_after).abs();
            if skew_after <= SKEW_THRESHOLD_SECS {
                make_result(
                    KEY,
                    "fixed",
                    format!(
                        "已同步系统时间（原偏差 {} 秒，复测偏差 {} 秒）",
                        server - now,
                        skew_after
                    ),
                    original,
                    false,
                )
            } else {
                make_result(
                    KEY,
                    "failed",
                    format!(
                        "系统时间已设置但复测仍偏差 {skew_after} 秒，请手动检查自动时间设置（时间不回滚）"
                    ),
                    original,
                    false,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fix::test_support::MockEnvironment;

    fn request(option_id: &str) -> FixApplyRequest {
        FixApplyRequest {
            key: KEY.to_string(),
            option_id: option_id.to_string(),
            value: None,
        }
    }

    #[tokio::test]
    async fn detect_marks_skew_above_threshold() {
        let env = MockEnvironment::new().with_clock(1_700_000_000, Some(1_700_000_300));
        let item = detect(&env).await;
        assert!(item.abnormal);
        assert_eq!(item.key, KEY);
        assert_eq!(item.detected["skew_sec"], 300);
        assert_eq!(item.options.len(), 1);
        assert_eq!(item.options[0].id, OPTION_SYNC);
        assert!(item.needs_privilege);
    }

    #[tokio::test]
    async fn detect_ignores_small_skew_and_missing_server_time() {
        let env = MockEnvironment::new().with_clock(1_700_000_000, Some(1_700_000_100));
        let item = detect(&env).await;
        assert!(!item.abnormal);
        assert!(item.options.is_empty());
        assert!(!item.needs_privilege);

        let env = MockEnvironment::new().with_clock(1_700_000_000, None);
        let item = detect(&env).await;
        assert!(!item.abnormal);
        assert_eq!(item.detected["skew_sec"], 0);
    }

    #[tokio::test]
    async fn detect_shows_guide_when_privilege_unavailable() {
        let env = MockEnvironment::new()
            .without_elevation()
            .with_clock(1_700_000_000, Some(1_700_000_300));
        let item = detect(&env).await;
        assert!(item.abnormal);
        assert!(!item.needs_privilege);
        assert_eq!(item.options[0].id, OPTION_GUIDE);
    }

    #[tokio::test]
    async fn apply_sync_succeeds_and_reports_fixed() {
        let env = MockEnvironment::new().with_clock(1_700_000_000, Some(1_700_000_300));
        let result = apply(&env, &request(OPTION_SYNC)).await;
        assert_eq!(result.result, "fixed");
        assert!(!result.restored);
        assert_eq!(result.original["skew_sec"], 300);
        assert_eq!(env.applied_ops().len(), 1);
        assert!(matches!(
            env.applied_ops()[0],
            HelperOp::SetTime {
                epoch_secs: 1_700_000_300
            }
        ));
    }

    #[tokio::test]
    async fn apply_sync_denied_by_uac() {
        let env = MockEnvironment::new()
            .with_clock(1_700_000_000, Some(1_700_000_300))
            .with_outcome(HelperOutcome::Denied);
        let result = apply(&env, &request(OPTION_SYNC)).await;
        assert_eq!(result.result, "denied");
        assert!(result.restored);
    }

    #[tokio::test]
    async fn apply_sync_failure_before_change_restores() {
        let env = MockEnvironment::new()
            .with_clock(1_700_000_000, Some(1_700_000_300))
            .with_outcome(HelperOutcome::Failed("access denied".to_string()));
        let result = apply(&env, &request(OPTION_SYNC)).await;
        assert_eq!(result.result, "failed");
        assert!(result.restored);
    }

    #[tokio::test]
    async fn apply_sync_verification_failure_does_not_rollback_time() {
        // 助手返回成功但时间未真正改变（模拟）：复测仍偏差，时间不回滚。
        let env = MockEnvironment::new()
            .with_clock(1_700_000_000, Some(1_700_000_300))
            .without_apply_effect();
        let result = apply(&env, &request(OPTION_SYNC)).await;
        assert_eq!(result.result, "failed");
        assert!(!result.restored, "时间不回滚，restored 必须为 false");
    }

    #[tokio::test]
    async fn apply_handles_unknown_option_and_missing_server_time() {
        let env = MockEnvironment::new().with_clock(1_700_000_000, None);
        let result = apply(&env, &request(OPTION_SYNC)).await;
        assert_eq!(result.result, "failed");
        assert!(!result.restored);
        let result = apply(&env, &request("bogus")).await;
        assert_eq!(result.result, "failed");
        assert!(result.detail.contains("未知时钟修复选项"));
        let result = apply(&env, &request(OPTION_GUIDE)).await;
        assert_eq!(result.result, "skipped");
    }
}
