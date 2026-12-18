//! Approvals (ADR 0089): an operation that needs a person's consent waits
//! for it. A request is bound to the tool, the hash of its arguments, the
//! revision it was checked against and an expiry; it is granted only by
//! the window ([`Approvals::grant`] is no tool) and covers one call.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Granted,
    Rejected,
    Used,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ApprovalRequest {
    pub id: String,
    pub tool: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub arguments: Value,
    pub arguments_hash: String,
    /// The document revision the operation was checked against, if any.
    pub revision: Option<u64>,
    /// Seconds since the Unix epoch.
    pub expires: u64,
    pub status: ApprovalStatus,
    /// Why it is asked, in words for the person.
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApprovalError {
    #[error("no approval request `{0}`")]
    Unknown(String),
    #[error("the approval request expired")]
    Expired,
    #[error("the approval request was already {0}")]
    Decided(&'static str),
}

/// The approvals of one conversation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Approvals {
    requests: BTreeMap<String, ApprovalRequest>,
    next: u64,
}

/// A hash of the arguments that does not depend on the order of keys.
pub fn arguments_hash(arguments: &Value) -> String {
    fn canonical(value: &Value, out: &mut String) {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                out.push('{');
                for key in keys {
                    out.push_str(&Value::String(key.clone()).to_string());
                    out.push(':');
                    canonical(&map[key], out);
                    out.push(',');
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for item in items {
                    canonical(item, out);
                    out.push(',');
                }
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut text = String::new();
    canonical(arguments, &mut text);
    // FNV-1a, 64 bits: an identity of the request, not a security measure
    // (the request itself is kept and compared too).
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

impl Approvals {
    /// Asks for consent to one call; an identical pending request is reused.
    pub fn request(
        &mut self,
        tool: &str,
        arguments: &Value,
        revision: Option<u64>,
        now: u64,
        lifetime: u64,
        reason: impl Into<String>,
    ) -> ApprovalRequest {
        let hash = arguments_hash(arguments);
        if let Some(existing) = self.requests.values().find(|r| {
            r.status == ApprovalStatus::Pending
                && r.tool == tool
                && r.arguments_hash == hash
                && r.revision == revision
                && r.expires > now
        }) {
            return existing.clone();
        }
        self.next += 1;
        let request = ApprovalRequest {
            id: format!("a{}", self.next),
            tool: tool.to_owned(),
            arguments: arguments.clone(),
            arguments_hash: hash,
            revision,
            expires: now + lifetime,
            status: ApprovalStatus::Pending,
            reason: reason.into(),
        };
        self.requests.insert(request.id.clone(), request.clone());
        request
    }

    /// The person's decision, from the window.
    pub fn decide(&mut self, id: &str, grant: bool, now: u64) -> Result<(), ApprovalError> {
        let request = self
            .requests
            .get_mut(id)
            .ok_or_else(|| ApprovalError::Unknown(id.to_owned()))?;
        match request.status {
            ApprovalStatus::Pending if request.expires <= now => Err(ApprovalError::Expired),
            ApprovalStatus::Pending => {
                request.status = if grant {
                    ApprovalStatus::Granted
                } else {
                    ApprovalStatus::Rejected
                };
                Ok(())
            }
            ApprovalStatus::Granted => Err(ApprovalError::Decided("granted")),
            ApprovalStatus::Rejected => Err(ApprovalError::Decided("rejected")),
            ApprovalStatus::Used => Err(ApprovalError::Decided("used")),
        }
    }

    /// Uses a granted approval for exactly this call, if there is one.
    pub fn take(&mut self, tool: &str, arguments: &Value, revision: Option<u64>, now: u64) -> bool {
        let hash = arguments_hash(arguments);
        let found = self.requests.values_mut().find(|r| {
            r.status == ApprovalStatus::Granted
                && r.tool == tool
                && r.arguments_hash == hash
                && r.arguments == *arguments
                && r.revision == revision
                && r.expires > now
        });
        match found {
            Some(r) => {
                r.status = ApprovalStatus::Used;
                true
            }
            None => false,
        }
    }

    /// Approvals the person granted that have not been used yet.
    pub fn granted(&self, now: u64) -> Vec<ApprovalRequest> {
        self.requests
            .values()
            .filter(|r| r.status == ApprovalStatus::Granted && r.expires > now)
            .cloned()
            .collect()
    }

    pub fn pending(&self, now: u64) -> Vec<&ApprovalRequest> {
        self.requests
            .values()
            .filter(|r| r.status == ApprovalStatus::Pending && r.expires > now)
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_approval_covers_one_identical_call_before_it_expires() {
        let mut approvals = Approvals::default();
        let args = json!({"b": 1, "a": [1, 2]});
        let r = approvals.request("train_execute", &args, Some(3), 100, 60, "a training");
        // Not granted yet.
        assert!(!approvals.take("train_execute", &args, Some(3), 110));
        approvals.decide(&r.id, true, 110).unwrap();
        // Another call, another revision, another tool: no.
        assert!(!approvals.take("train_execute", &json!({"b": 2, "a": [1, 2]}), Some(3), 111));
        assert!(!approvals.take("train_execute", &args, Some(4), 111));
        assert!(!approvals.take("data_change", &args, Some(3), 111));
        // The same call, keys in another order: yes, once.
        assert!(approvals.take("train_execute", &json!({"a": [1, 2], "b": 1}), Some(3), 111));
        assert!(!approvals.take("train_execute", &args, Some(3), 112));
    }

    #[test]
    fn an_expired_or_decided_request_cannot_be_granted() {
        let mut approvals = Approvals::default();
        let r = approvals.request("t", &json!({}), None, 100, 10, "x");
        assert_eq!(
            approvals.decide(&r.id, true, 110),
            Err(ApprovalError::Expired)
        );
        let r = approvals.request("t", &json!({}), None, 200, 10, "x");
        approvals.decide(&r.id, false, 201).unwrap();
        assert!(approvals.decide(&r.id, true, 202).is_err());
        assert!(!approvals.take("t", &json!({}), None, 203));
        // Granted, then expired before use.
        let r = approvals.request("t", &json!({"x": 1}), None, 300, 10, "x");
        approvals.decide(&r.id, true, 301).unwrap();
        assert!(!approvals.take("t", &json!({"x": 1}), None, 311));
    }
}
