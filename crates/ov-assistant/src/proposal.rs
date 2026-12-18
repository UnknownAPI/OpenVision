//! Proposals (ADR 0091): a change the assistant suggests to a workflow is
//! a patch checked against a copy (`edit_workflow` with `dry_run`), kept
//! with the revision it was built against and its semantic difference.
//! Only the person accepts it, through the window; accepting applies it as
//! one transaction with the base revision, so a document changed since is
//! refused (`stale-revision`) and the person's changes stay.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Proposed,
    Accepted,
    Rejected,
    /// The document changed before the person decided.
    Stale,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Proposal {
    pub id: String,
    /// The document the tools know.
    pub document: String,
    pub base_revision: u64,
    /// What the assistant says the change does.
    pub summary: String,
    /// The edit commands, as `edit_workflow` takes them.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub operations: Vec<Value>,
    /// `edit_workflow`'s check of the patch on a copy: the change summary,
    /// diagnostics, whether the result is executable.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub check: Value,
    /// Each change with its two sides (`Session::patch_changes`), for the
    /// person to review: the same difference the window shows when two
    /// versions of a workflow are compared.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub changes: Value,
    pub status: ProposalStatus,
    /// What the workflow with the change gave when the person tried it on a
    /// copy (`AgentService::preview_patch`): status, outputs beside those of
    /// the document's last run, failed nodes. Absent until tried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown", optional))]
    pub trial: Option<Value>,
    /// The revision the accepted change made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_revision: Option<u64>,
}

impl Proposal {
    /// Whether the checked result compiles.
    pub fn executable(&self) -> bool {
        self.check
            .pointer("/outcome/executable")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}
