//! What leaves the computer (spec section 14): an endpoint is local only if
//! its host is a loopback address; for a remote one, the first transfer of
//! each kind in a conversation needs the person's consent, and every
//! transfer is listed.

use std::collections::BTreeSet;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum TransferClass {
    Local,
    Remote,
}

impl TransferClass {
    /// The class of an endpoint address. Anything that is not a loopback
    /// host, including a name that is not `localhost`, is remote.
    pub fn of(endpoint: &str) -> Self {
        let rest = endpoint
            .split_once("://")
            .map_or(endpoint, |(_, rest)| rest);
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = if let Some(inner) = host_port.strip_prefix('[') {
            inner.split(']').next().unwrap_or("")
        } else {
            host_port.split(':').next().unwrap_or("")
        };
        let local = host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        if local {
            TransferClass::Local
        } else {
            TransferClass::Remote
        }
    }
}

/// What a request carries that comes from the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum TransferKind {
    /// Names, descriptions and text of the project (the context card).
    ProjectText,
    /// The structure of a workflow (nodes, connections, parameters).
    WorkflowStructure,
    /// Pixels of an image or region.
    Image,
    /// Statistics and listings of a dataset.
    DatasetStatistics,
}

impl TransferKind {
    pub fn name(self) -> &'static str {
        match self {
            TransferKind::ProjectText => "project text",
            TransferKind::WorkflowStructure => "workflow structure",
            TransferKind::Image => "images",
            TransferKind::DatasetStatistics => "dataset statistics",
        }
    }
}

/// One request that left the computer, and what it carried.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Transfer {
    pub endpoint: String,
    pub kinds: Vec<TransferKind>,
    pub images: usize,
    pub characters: usize,
}

/// The consent and record of one conversation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct TransferGate {
    consented: BTreeSet<TransferKind>,
    /// The project allows no remote provider.
    pub remote_forbidden: bool,
    pub sent: Vec<Transfer>,
}

impl TransferGate {
    pub fn consented(&self) -> Vec<TransferKind> {
        self.consented.iter().copied().collect()
    }

    /// Recorded when the person consents in the window; no tool calls it.
    pub fn consent(&mut self, kind: TransferKind) {
        self.consented.insert(kind);
    }

    /// The kinds of `wanted` still to be consented to for `class`.
    pub fn missing(
        &self,
        class: TransferClass,
        wanted: &BTreeSet<TransferKind>,
    ) -> Vec<TransferKind> {
        match class {
            TransferClass::Local => vec![],
            TransferClass::Remote => wanted.difference(&self.consented).copied().collect(),
        }
    }

    pub fn record(&mut self, transfer: Transfer) {
        self.sent.push(transfer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_hosts_are_local() {
        for local in [
            "http://127.0.0.1:8080/v1",
            "http://localhost:11434/v1",
            "http://[::1]:1234",
            "http://127.4.5.6",
        ] {
            assert_eq!(TransferClass::of(local), TransferClass::Local, "{local}");
        }
        for remote in [
            "https://openrouter.ai/api/v1",
            "http://localhost.example.com/v1",
            "http://127.0.0.1.nip.io/v1",
            "http://user@10.0.0.2:80",
            "http://192.168.1.5:8080",
            "localhostx",
        ] {
            assert_eq!(TransferClass::of(remote), TransferClass::Remote, "{remote}");
        }
    }

    #[test]
    fn a_remote_transfer_needs_consent_per_kind() {
        let mut gate = TransferGate::default();
        let wanted: BTreeSet<_> = [TransferKind::ProjectText, TransferKind::Image].into();
        assert_eq!(gate.missing(TransferClass::Local, &wanted), vec![]);
        assert_eq!(gate.missing(TransferClass::Remote, &wanted).len(), 2);
        gate.consent(TransferKind::ProjectText);
        assert_eq!(
            gate.missing(TransferClass::Remote, &wanted),
            vec![TransferKind::Image]
        );
    }
}
