//! 信息采集子系统（T13 实现最小采集；T16 扩展 WiFi/定位/驱动/代理）。
//!
//! T12 先定义报告组装所需的采集快照类型；T13 填充真实采集与 IPC 命令。

use serde::{Deserialize, Serialize};

use crate::platform::{AdapterSnapshot, SystemSnapshot};
use crate::probe::precheck::PrecheckResult;

/// 一次最小采集的快照（报告组装 + IPC 返回的数据源）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectSnapshot {
    /// run_id（run-<uuid>）。
    pub run_id: String,
    /// 开始时间（RFC3339）。
    pub started_at: String,
    /// 结束时间（RFC3339）。
    pub finished_at: String,
    /// 是否被取消（M1 恒 false，T18 支持取消）。
    pub cancelled: bool,
    /// 预检结果。
    pub precheck: Option<PrecheckResult>,
    /// 网卡快照。
    pub adapters: Vec<AdapterSnapshot>,
    /// 系统信息快照。
    pub system: Option<SystemSnapshot>,
    /// 校内 DNS（来自配置或默认值），用于报告 network.dns.servers。
    pub campus_dns: Vec<String>,
}

impl CollectSnapshot {
    /// 空快照（未采集时报告组装用）。
    pub fn empty() -> Self {
        let now = crate::timeutil::now_rfc3339();
        Self {
            run_id: "run-empty".to_string(),
            started_at: now.clone(),
            finished_at: now,
            cancelled: false,
            precheck: None,
            adapters: Vec::new(),
            system: None,
            campus_dns: Vec::new(),
        }
    }
}
