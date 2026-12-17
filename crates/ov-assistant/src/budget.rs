//! The budget of a conversation or an experiment, checked before every
//! request with a ceiling no real request can exceed: every character a
//! token, a fixed allowance per image, the whole output limit, at the
//! listed prices. Without prices a money limit refuses the request rather
//! than guess.

use serde::{Deserialize, Serialize};

use crate::provider::{Prices, Request, Usage};

/// Tokens an image may count for, above what providers charge for the
/// previews the tools make (at most 1024 pixels a side).
pub const TOKENS_PER_IMAGE: u64 = 3000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Limits {
    /// US dollars.
    pub usd: Option<f64>,
    pub tokens: Option<u64>,
    pub tool_calls: Option<u32>,
    /// Model requests.
    pub requests: Option<u32>,
    pub seconds: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Spent {
    pub usage: Usage,
    pub tool_calls: u32,
    pub requests: u32,
    pub seconds: u64,
}

/// The most a request could cost, in tokens and dollars.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Ceiling {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub usd: Option<f64>,
}

pub fn ceiling(request: &Request, prices: &Prices) -> Ceiling {
    let mut characters = request.system.chars().count() as u64;
    let mut images = 0u64;
    for message in &request.messages {
        characters += message.text().chars().count() as u64;
        characters += serde_json::to_string(&message.tool_calls)
            .map(|s| s.len() as u64)
            .unwrap_or(0);
        images += message.images() as u64;
    }
    characters += serde_json::to_string(&request.tools)
        .map(|s| s.len() as u64)
        .unwrap_or(0);
    let input = characters + images * TOKENS_PER_IMAGE;
    let output = u64::from(request.max_output_tokens);
    // A cache write may cost more than an ordinary input token.
    let input_price = match (prices.input, prices.cache_write) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, _) => a,
    };
    let usd = match (input_price, prices.output) {
        (Some(i), Some(o)) => Some(input as f64 * i + output as f64 * o),
        _ => None,
    };
    Ceiling {
        input_tokens: input,
        output_tokens: output,
        usd,
    }
}

impl Limits {
    /// Why the next request may not be sent, if it may not.
    pub fn refuse(&self, spent: &Spent, next: &Ceiling) -> Option<String> {
        if let Some(limit) = self.requests
            && spent.requests >= limit
        {
            return Some(format!("the {limit} model requests of the budget are used"));
        }
        if let Some(limit) = self.seconds
            && spent.seconds >= limit
        {
            return Some(format!("the {limit} seconds of the budget are used"));
        }
        if let Some(limit) = self.tokens {
            let used =
                spent.usage.input_tokens.unwrap_or(0) + spent.usage.output_tokens.unwrap_or(0);
            if used + next.input_tokens + next.output_tokens > limit {
                return Some(format!(
                    "the next request could take the {used} tokens used over the limit of {limit}"
                ));
            }
        }
        if let Some(limit) = self.usd {
            let Some(most) = next.usd else {
                return Some(
                    "the model's prices are unknown, so a request could exceed the money limit; give prices or remove the limit".into(),
                );
            };
            let used = spent.usage.cost.unwrap_or(0.0);
            if used + most > limit {
                return Some(format!(
                    "the next request could cost up to USD {most:.4}; USD {used:.4} of USD {limit:.2} is used"
                ));
            }
        }
        None
    }

    /// Whether one more tool call is allowed.
    pub fn allows_tool_call(&self, spent: &Spent) -> bool {
        self.tool_calls.is_none_or(|limit| spent.tool_calls < limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{Message, Part, Role};

    fn request(text: &str, images: usize) -> Request {
        let mut parts = vec![Part::Text { text: text.into() }];
        for _ in 0..images {
            parts.push(Part::Image {
                media_type: "image/png".into(),
                data_base64: "A".repeat(100_000),
                reference: "r".into(),
            });
        }
        Request {
            model: "m".into(),
            system: "sys".into(),
            messages: vec![Message {
                role: Role::User,
                parts,
                tool_calls: vec![],
                tool_call_id: None,
            }],
            tools: vec![],
            max_output_tokens: 1000,
            cache_breakpoints: vec![],
        }
    }

    #[test]
    fn images_count_by_number_and_unknown_prices_refuse_a_money_limit() {
        let prices = Prices {
            input: Some(1e-6),
            output: Some(2e-6),
            ..Default::default()
        };
        let c = ceiling(&request("hello", 2), &prices);
        // "sys" + "hello" + "[]" calls + "[]" tools, two images, not their
        // encoding.
        assert_eq!(c.input_tokens, 3 + 5 + 2 + 2 + 2 * TOKENS_PER_IMAGE);
        let limits = Limits {
            usd: Some(0.01),
            ..Default::default()
        };
        assert!(limits.refuse(&Spent::default(), &c).is_none());
        let spent = Spent {
            usage: Usage {
                cost: Some(0.0095),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(limits.refuse(&spent, &c).unwrap().contains("could cost"));
        let unknown = ceiling(&request("hello", 0), &Prices::default());
        assert!(
            limits
                .refuse(&Spent::default(), &unknown)
                .unwrap()
                .contains("unknown")
        );
        // Without a money limit, unknown prices are no reason to refuse.
        assert!(
            Limits::default()
                .refuse(&Spent::default(), &unknown)
                .is_none()
        );
    }
}
