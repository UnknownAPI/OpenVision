//! Modes (ADR 0089): the person chooses one; it is the grant the tool layer
//! enforces. No tool changes it.

use ov_agent::Permission;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Read the project and explain; change nothing, run nothing that writes.
    ReadAndExplain,
    /// Also build proposals the person may accept.
    Suggest,
    /// Also edit and run the open documents, each change one undo step.
    Interactive,
    /// Also write files, train and evaluate, inside a budget.
    Experiment,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::ReadAndExplain => "read and explain",
            Mode::Suggest => "suggest",
            Mode::Interactive => "interactive engineering",
            Mode::Experiment => "experiment",
        }
    }

    /// The tool layer's grant: the highest permission and whether training
    /// is allowed.
    pub fn grant(self) -> (Permission, bool) {
        match self {
            Mode::ReadAndExplain | Mode::Suggest => (Permission::Read, false),
            Mode::Interactive => (Permission::Run, false),
            Mode::Experiment => (Permission::Write, true),
        }
    }

    /// Whether the assistant may build proposals.
    pub fn proposes(self) -> bool {
        self >= Mode::Suggest
    }

    /// What the mode allows, for the system text.
    pub fn allows(self) -> &'static str {
        match self {
            Mode::ReadAndExplain => {
                "read the project, workflows, catalog, documentation and results; look at images; check without changing. Nothing is changed or run."
            }
            Mode::Suggest => {
                "everything of read and explain, and propose changes with `propose_change`; the person accepts or rejects each proposal. Nothing is changed or run by you."
            }
            Mode::Interactive => {
                "everything of suggest, and run workflows and checks, and build and change workflows of your own; the workflow the person has open changes only by proposals they accept. No files are written, no training is started."
            }
            Mode::Experiment => {
                "everything of interactive engineering, and write new workflow files, run studies, searches and trainings within the budget the person set; the workflow the person has open still changes only by proposals, and person-only decisions stay refused."
            }
        }
    }
}
