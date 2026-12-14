//! A difference of two workflows as a sentence, for a commit message or a
//! list. The same difference is always the same sentence; nothing here judges
//! whether it matters.

use std::fmt::Write;

use ov_core::{NodeTypeId, Registry};
use serde_json::Value;

use crate::compare::{Change, ChangeKind, ChangedPart, WorkflowComparison};

const LONG: usize = 60;

fn short(text: &str) -> String {
    match text.char_indices().nth(LONG - 1) {
        Some((at, _)) if text.chars().count() > LONG => format!("{}…", &text[..at]),
        _ => text.to_owned(),
    }
}

/// A value as it stands in a binding.
fn literal(value: &Value) -> String {
    match value {
        Value::String(text) => short(text),
        other => short(&other.to_string()),
    }
}

fn bound(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "the default".into();
    };
    let of = |key: &str| value.get(key);
    let named = |key: &str| of(key).and_then(Value::as_str);
    if let Some(constant) = of("const") {
        return literal(constant);
    }
    if let Some(from) = of("connection") {
        let part = |key: &str| from.get(key).and_then(Value::as_str).unwrap_or("?");
        return format!("{}.{}", part("node"), part("port"));
    }
    if let Some(input) = named("input") {
        return format!("input {input}");
    }
    if let Some(variable) = named("variable") {
        return format!("variable {variable}");
    }
    if let Some(expression) = named("expression") {
        return format!("= {}", short(expression));
    }
    literal(value)
}

fn verb(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "Added",
        ChangeKind::Removed => "Removed",
        ChangeKind::Changed => "Changed",
    }
}

impl Change {
    /// `Changed dark.threshold from 120 to 145`.
    pub fn sentence(&self, registry: &Registry) -> String {
        let verb = verb(self.kind);
        let place = match &self.port {
            Some(port) => format!("{}.{port}", self.id),
            None => self.id.clone(),
        };
        let (was, is) = (bound(self.before.as_ref()), bound(self.after.as_ref()));
        let what = |name: &str| format!("{verb} the {name} {place}");
        let mut said = match self.part {
            ChangedPart::Node => {
                let node = self.after.as_ref().or(self.before.as_ref());
                let ty = node.and_then(|n| n.get("type")).and_then(Value::as_str);
                let title = ty
                    .and_then(|ty| registry.node(&NodeTypeId::new(ty).ok()?))
                    .map(|n| n.definition.display_name.clone());
                match title.or(ty.map(str::to_owned)) {
                    Some(title) => format!("{verb} {title} ({place})"),
                    None => what("node"),
                }
            }
            ChangedPart::Connection => format!("Connected {place} to {is} instead of {was}"),
            ChangedPart::Parameter | ChangedPart::Expression | ChangedPart::Resource => {
                format!("Changed {place} from {was} to {is}")
            }
            ChangedPart::Operation => format!("Changed what {place} runs"),
            ChangedPart::NodeType => format!("Changed the kind or version of {place}"),
            ChangedPart::Order => format!("Changed what {place} waits for"),
            ChangedPart::Variable => what("variable"),
            ChangedPart::Input => what("input"),
            ChangedPart::Output => what("output"),
            ChangedPart::Function => what("function"),
            ChangedPart::Arrangement => "Arranged the inputs and outputs in another way".to_owned(),
            ChangedPart::Description => "Changed the name or description".to_owned(),
        };
        if let Some(function) = &self.function {
            // Writing to a string does not fail.
            let _ = write!(said, " in {function}");
        }
        said
    }
}

impl WorkflowComparison {
    /// One sentence for each difference; one when only the canvas differs.
    pub fn sentences(&self, registry: &Registry) -> Vec<String> {
        if self.layout_only() {
            return vec!["Moved things on the canvas only".into()];
        }
        (self.changes.iter())
            .map(|c| c.sentence(registry))
            .collect()
    }
}
