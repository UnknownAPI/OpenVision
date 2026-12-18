//! The engineering guidance (docs/engineering-guidance.md) by topic: the
//! document is the source, so that people and agents read the same text.

use serde_json::{Value, json};

use crate::error::ToolError;

const TEXT: &str = include_str!("../../../docs/engineering-guidance.md");

/// The sections: topic id, title, text.
fn sections() -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for line in TEXT.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let (title, id) = match heading.rsplit_once(" [") {
                Some((t, id)) => (t.to_owned(), id.trim_end_matches(']').to_owned()),
                None => (heading.to_owned(), heading.to_lowercase()),
            };
            out.push((id, title, String::new()));
        } else if let Some(last) = out.last_mut() {
            last.2.push_str(line);
            last.2.push('\n');
        }
    }
    for s in &mut out {
        s.2 = s.2.trim().to_owned();
    }
    out
}

pub fn guidance(topic: Option<&str>) -> Result<Value, ToolError> {
    let all = sections();
    match topic {
        None => Ok(
            json!({"topics": all.iter().map(|(id, title, _)| json!({"topic": id, "title": title})).collect::<Vec<_>>(),
                          "note": "Ask for a topic to read it; `plan` first."}),
        ),
        Some(t) => all
            .into_iter()
            .find(|(id, _, _)| id == t)
            .map(|(id, title, text)| json!({"topic": id, "title": title, "text": text}))
            .ok_or_else(|| {
                ToolError::new(
                    "not-found",
                    format!("there is no topic `{t}`; leave `topic` out to list them"),
                )
            }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_has_text_and_none_names_a_benchmark() {
        let listed = guidance(None).unwrap();
        let topics = listed["topics"].as_array().unwrap();
        assert!(topics.len() >= 8);
        for t in topics {
            let one = guidance(t["topic"].as_str()).unwrap();
            assert!(one["text"].as_str().unwrap().len() > 100, "{one}");
        }
        let lower = TEXT.to_lowercase();
        for name in ["visa", "mvtec", "pcb1", "capsules", "benchmark result"] {
            assert!(!lower.contains(name), "the guidance names `{name}`");
        }
        assert_eq!(guidance(Some("nothing")).unwrap_err().code, "not-found");
    }
}
