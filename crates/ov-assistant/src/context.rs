//! What the model is given besides the conversation (spec section 5): the
//! context card of what the person has in front of them, bounded at 2 KB,
//! and the shaping of the history to the model's limits.
//!
//! The shaping depends on the provider (results README, "Orchestration and
//! context, targeted"): a provider that caches an unchanged prefix bills a
//! stable long history far below a changing short one, so with a cache the
//! history is cut rarely and in large steps, and the tool list never
//! changes during a conversation; without one, old results and images
//! leave the history every turn. Whatever leaves is replaced by a note
//! naming the call that can fetch it again: a reference is never taken
//! for the pixels.

use serde::{Deserialize, Serialize};

use crate::provider::{Message, Part, Role};

/// The bound of the card in bytes of its JSON.
pub const CARD_LIMIT: usize = 2048;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct WorkflowRef {
    /// The document the tools know it by.
    pub document: String,
    pub path: Option<String>,
    pub revision: u64,
    pub content_hash: String,
    pub errors: usize,
    pub warnings: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ImageRef {
    /// What the image is: a run output (`node.port`), a sample, a file.
    pub reference: String,
    pub width: u32,
    pub height: u32,
    pub frame: Option<String>,
    /// `[x, y, width, height]` in pixels of the image, if a region is marked.
    pub region: Option<[f64; 4]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct DatasetRef {
    pub path: String,
    pub version: Option<String>,
}

/// What the person has in front of them, as references.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ContextCard {
    pub project: Option<String>,
    /// Where in the window: `workflow`, `data`, `training`, `inspect`.
    pub place: Option<String>,
    pub workflow: Option<WorkflowRef>,
    /// Selected node ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selection: Vec<String>,
    pub image: Option<ImageRef>,
    pub dataset: Option<DatasetRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<String>,
}

impl ContextCard {
    /// The card as JSON within [`CARD_LIMIT`]: lists are shortened first,
    /// and what was left out is counted.
    pub fn render(&self) -> String {
        let mut card = self.clone();
        let mut text = serde_json::to_string(&card).unwrap_or_default();
        let mut left_out = 0usize;
        // Room for the note that says how much was left out.
        const NOTE: usize = 24;
        while text.len() > CARD_LIMIT || (left_out > 0 && text.len() + NOTE > CARD_LIMIT) {
            if card.selection.len() > 1 {
                card.selection.pop();
            } else if card.tasks.len() > 1 {
                card.tasks.pop();
            } else if card.image.is_some() {
                card.image = None;
            } else if card.dataset.is_some() {
                card.dataset = None;
            } else {
                // Only long names remain: cut the text itself.
                let cut = text
                    .char_indices()
                    .take_while(|(i, _)| *i < CARD_LIMIT - 40)
                    .last()
                    .map_or(0, |(i, _)| i);
                text.truncate(cut);
                text.push_str("…(cut at 2 KB)");
                return text;
            }
            left_out += 1;
            text = serde_json::to_string(&card).unwrap_or_default();
        }
        if left_out > 0 {
            let note = format!(",\"left_out\":{left_out}}}");
            text.pop();
            text.push_str(&note);
        }
        text
    }
}

/// How the history is shaped for a provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    /// The provider caches an unchanged prefix: change the history rarely.
    StablePrefix,
    /// No cache: send as little as possible every turn.
    Minimal,
}

/// Limits of the history, in estimated tokens.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Shape {
    pub strategy: Strategy,
    /// Above this, the history is cut …
    pub high: u64,
    /// … down to this.
    pub low: u64,
    /// Tool results kept whole in the minimal strategy.
    pub recent_results: usize,
    /// Tool messages whose images stay in the minimal strategy.
    pub recent_images: usize,
}

impl Shape {
    /// The shape for a model with `context` tokens and the given strategy.
    pub fn for_model(context: Option<u64>, strategy: Strategy) -> Self {
        // A history that uses at most half of a large window leaves room for
        // tools, the card and the answer; small windows get a fixed floor.
        let context = context.unwrap_or(32_000).max(8_000);
        let high = (context / 2).min(120_000);
        Shape {
            strategy,
            high,
            low: high / 2,
            recent_results: 6,
            recent_images: 2,
        }
    }
}

/// An estimate of a message's tokens: characters, and a fixed allowance
/// per image (the same rule as the budget's ceiling).
pub fn estimate(message: &Message) -> u64 {
    let calls = serde_json::to_string(&message.tool_calls).map_or(0, |s| s.len());
    (message.text().chars().count() + calls) as u64
        + message.images() as u64 * crate::budget::TOKENS_PER_IMAGE
}

fn left_out_note(message: &Message, what: &str) -> Part {
    let call = message.tool_call_id.as_deref().unwrap_or("?");
    Part::Text {
        text: format!(
            "[{what} of call {call} left the conversation to keep it within its limits; they are no longer visible. Call the tool again with the same arguments to see them.]"
        ),
    }
}

/// Shapes `history` in place. Never touches the newest user message (the
/// person's words of this turn), and keeps every call paired with its
/// result. Returns how many messages were shortened.
pub fn shape(history: &mut [Message], shape: &Shape) -> usize {
    let newest_user = history.iter().rposition(|m| m.role == Role::User);
    let mut changed = 0;
    let tool_positions: Vec<usize> = history
        .iter()
        .enumerate()
        .filter(|(_, m)| m.role == Role::Tool)
        .map(|(i, _)| i)
        .collect();
    let total: u64 = history.iter().map(estimate).sum();
    let shorten = |message: &mut Message, images_only: bool| -> bool {
        let has_images = message.images() > 0;
        if images_only {
            if !has_images {
                return false;
            }
            let note = left_out_note(message, "the images");
            message.parts.retain(|p| matches!(p, Part::Text { .. }));
            message.parts.push(note);
            return true;
        }
        if message.parts.len() == 1
            && matches!(&message.parts[0], Part::Text { text } if text.starts_with('['))
        {
            return false;
        }
        let note = left_out_note(message, "the result and any images");
        message.parts = vec![note];
        true
    };
    match shape.strategy {
        Strategy::Minimal => {
            let n = tool_positions.len();
            for (k, &i) in tool_positions.iter().enumerate() {
                if Some(i) == newest_user {
                    continue;
                }
                let age = n - k; // 1 for the newest
                if age > shape.recent_results {
                    changed += usize::from(shorten(&mut history[i], false));
                } else if age > shape.recent_images {
                    changed += usize::from(shorten(&mut history[i], true));
                }
            }
        }
        Strategy::StablePrefix => {
            if total <= shape.high {
                return 0;
            }
            // Cut the oldest results until the history is down to `low`, so
            // that the next cuts are many turns away.
            let mut now = total;
            for &i in &tool_positions {
                if now <= shape.low {
                    break;
                }
                let before = estimate(&history[i]);
                if shorten(&mut history[i], false) {
                    changed += 1;
                    now = now - before + estimate(&history[i]);
                }
            }
        }
    }
    changed
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn tool(id: usize, text_len: usize, images: usize) -> Message {
        let mut parts = vec![Part::Text {
            text: "x".repeat(text_len),
        }];
        for _ in 0..images {
            parts.push(Part::Image {
                media_type: "image/png".into(),
                data_base64: "AAAA".into(),
                reference: format!("call {id}"),
            });
        }
        Message {
            role: Role::Tool,
            parts,
            tool_calls: vec![],
            tool_call_id: Some(format!("c{id}")),
        }
    }

    #[test]
    fn the_card_stays_within_two_kilobytes_and_says_what_it_left_out() {
        let card = ContextCard {
            project: Some("p".into()),
            selection: (0..400).map(|i| format!("node_{i}")).collect(),
            ..Default::default()
        };
        let text = card.render();
        assert!(text.len() <= CARD_LIMIT, "{}", text.len());
        assert!(text.contains("left_out"));
        let small = ContextCard {
            selection: vec!["a".into()],
            ..Default::default()
        };
        assert!(!small.render().contains("left_out"));
    }

    #[test]
    fn without_a_cache_old_results_and_images_leave_every_turn() {
        let mut history = vec![Message::user("goal")];
        for i in 0..10 {
            history.push(tool(i, 100, 1));
        }
        let shape_ = Shape {
            strategy: Strategy::Minimal,
            high: 1_000_000,
            low: 1,
            recent_results: 4,
            recent_images: 2,
        };
        shape(&mut history, &shape_);
        let with_images = history.iter().filter(|m| m.images() > 0).count();
        assert_eq!(with_images, 2);
        let whole = history
            .iter()
            .filter(|m| m.role == Role::Tool && m.text().starts_with('x'))
            .count();
        assert_eq!(whole, 4);
        assert!(history[1].text().contains("Call the tool again"));
        assert_eq!(history[0].text(), "goal");
    }

    #[test]
    fn with_a_cache_the_history_is_cut_rarely_and_far() {
        let shape_ = Shape {
            strategy: Strategy::StablePrefix,
            high: 10_000,
            low: 5_000,
            recent_results: 4,
            recent_images: 2,
        };
        let mut history = vec![Message::user("goal")];
        for i in 0..8 {
            history.push(tool(i, 1000, 0));
        }
        // Under the high mark nothing changes, so the prefix stays cacheable.
        assert_eq!(shape(&mut history, &shape_), 0);
        for i in 8..12 {
            history.push(tool(i, 1000, 0));
        }
        let cut = shape(&mut history, &shape_);
        let total: u64 = history.iter().map(estimate).sum();
        assert!(cut >= 6 && total <= 5_000 + 1000, "{cut} {total}");
        // And the next turn changes nothing again.
        history.push(tool(12, 1000, 0));
        assert_eq!(shape(&mut history, &shape_), 0);
    }
}
