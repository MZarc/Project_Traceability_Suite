//! Data models — mirrors the SQLite shapes the original app served over REST,
//! so the bundled UI can talk to Tauri commands unchanged.
//!
//! Every field has a serde default so partial input from the UI is accepted.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

// ── Stage structure — single source of truth. "FG" renamed to "Finished Goods". ──

#[derive(Debug, Clone)]
pub struct StageSub {
  pub name: &'static str,
  pub sub: &'static [&'static str],
}

pub const STAGE_STRUCTURE: &[StageSub] = &[
  StageSub { name: "Procurement / ordersheet", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "Kitting", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "SMT", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "AOI", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "TH", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "QC", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "Programming", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "TESTING", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "COATING", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "Finished Goods", sub: &["status", "Start date", "Due date", "Done date"] },
  StageSub { name: "Dispatch", sub: &["status", "Start date", "Due date", "Done date", "Shipped Qty", "Remaining Qty"] },
];

/// Serialisable view of a stage, sent to the UI so the stage list lives in one place.
#[derive(Debug, Clone, Serialize)]
pub struct StageView {
  pub name: String,
  pub sub: Vec<String>,
}

pub fn stage_views() -> Vec<StageView> {
  STAGE_STRUCTURE
    .iter()
    .map(|s| StageView { name: s.name.to_string(), sub: s.sub.iter().map(|x| x.to_string()).collect() })
    .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
  pub id: Option<i64>,
  pub sr_no: String,
  pub customer: String,
  pub project_name: String,
  pub qty: i32,
  pub priority: String,
  pub due_date: String,
  pub completion_date: String,
  pub remarks: String,
  /// Stage data, keyed "<stage name>_<field>" (see STAGE_STRUCTURE sub-fields).
  pub stages: BTreeMap<String, Value>,
  pub created_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomerContact {
  pub contact_person: String,
  pub contact_no: String,
  pub email: String,
  pub designation: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Customer {
  pub id: Option<i64>,
  pub name: String,
  pub address: String,
  pub credibility: String,
  pub gst_no: String,
  pub remarks: String,
  pub contacts: Vec<CustomerContact>,
  pub created_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Todo {
  pub id: Option<i64>,
  pub task: String,
  pub priority: String,
  pub category: String,
  pub due_date: String,
  pub due_time: String,
  pub completed: bool,
  pub created_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DynamicColumn {
  pub id: Option<i64>,
  pub name: String,
  #[serde(rename = "type")]
  pub r#type: String,
  pub display_order: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DbConfig {
  pub id: Option<i64>,
  pub backend_type: String,
  pub connection_string: String,
  pub api_key: String,
  pub is_active: bool,
  pub created_at: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DbConfigInput {
  pub backend_type: String,
  pub connection_string: String,
  pub api_key: String,
  pub is_active: bool,
}

/// Backends this build can actually store data in.
pub const WIRED_BACKENDS: &[&str] = &["json", "local"];