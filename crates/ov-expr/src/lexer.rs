//! Tokens.

use ov_core::TextSpan;

use crate::{ErrorKind, ExprError};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Token {
    /// The magnitude of an integer literal; the parser applies a sign.
    Int(u64),
    Float(f64),
    Str(String),
    /// A plain word that is not a keyword.
    Ident(String),
    /// A name written between backticks.
    Quoted(String),
    True,
    False,
    None,
    If,
    Then,
    Else,
    And,
    Or,
    Not,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Dot,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Coalesce,
    Hash,
    At,
    Dollar,
    End,
}

impl Token {
    /// How the token is named in an error message.
    pub fn describe(&self) -> String {
        match self {
            Token::Int(value) => format!("`{value}`"),
            Token::Float(value) => format!("`{value}`"),
            Token::Str(_) => "a string".into(),
            Token::Ident(name) => format!("`{name}`"),
            Token::Quoted(name) => format!("`` `{name}` ``"),
            Token::End => "the end of the expression".into(),
            other => format!("`{}`", other.text()),
        }
    }

    fn text(&self) -> &'static str {
        match self {
            Token::True => "true",
            Token::False => "false",
            Token::None => "none",
            Token::If => "if",
            Token::Then => "then",
            Token::Else => "else",
            Token::And => "and",
            Token::Or => "or",
            Token::Not => "not",
            Token::LParen => "(",
            Token::RParen => ")",
            Token::LBracket => "[",
            Token::RBracket => "]",
            Token::LBrace => "{",
            Token::RBrace => "}",
            Token::Comma => ",",
            Token::Colon => ":",
            Token::Dot => ".",
            Token::Plus => "+",
            Token::Minus => "-",
            Token::Star => "*",
            Token::Slash => "/",
            Token::Percent => "%",
            Token::Equal => "==",
            Token::NotEqual => "!=",
            Token::Less => "<",
            Token::LessEqual => "<=",
            Token::Greater => ">",
            Token::GreaterEqual => ">=",
            Token::Coalesce => "??",
            Token::Hash => "#",
            Token::At => "@",
            Token::Dollar => "$",
            _ => "",
        }
    }
}

fn keyword(word: &str) -> Option<Token> {
    Some(match word {
        "true" => Token::True,
        "false" => Token::False,
        "none" => Token::None,
        "if" => Token::If,
        "then" => Token::Then,
        "else" => Token::Else,
        "and" => Token::And,
        "or" => Token::Or,
        "not" => Token::Not,
        _ => return None,
    })
}

fn syntax(start: usize, end: usize, message: impl Into<String>) -> ExprError {
    ExprError::new(ErrorKind::Syntax, TextSpan::new(start, end), message)
}

/// Splits `source` into tokens, ending with [`Token::End`].
pub(crate) fn lex(source: &str) -> Result<Vec<(Token, TextSpan)>, ExprError> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        let start = at;
        let byte = bytes[at];
        if byte.is_ascii_whitespace() {
            at += 1;
            continue;
        }
        if byte == b'/' && bytes.get(at + 1) == Some(&b'/') {
            while at < bytes.len() && bytes[at] != b'\n' {
                at += 1;
            }
            continue;
        }
        let token = if byte.is_ascii_digit() {
            at = number_end(bytes, at);
            number(&source[start..at], start, at)?
        } else if byte.is_ascii_alphabetic() || byte == b'_' {
            while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                at += 1;
            }
            let word = &source[start..at];
            keyword(word).unwrap_or_else(|| Token::Ident(word.to_owned()))
        } else if byte == b'"' {
            let (text, end) = string(source, start)?;
            at = end;
            Token::Str(text)
        } else if byte == b'`' {
            let Some(length) = source[start + 1..].find('`') else {
                return Err(syntax(start, bytes.len(), "this quoted name is not closed"));
            };
            at = start + 1 + length + 1;
            let name = &source[start + 1..at - 1];
            if name.is_empty() {
                return Err(syntax(start, at, "a quoted name cannot be empty"));
            }
            Token::Quoted(name.to_owned())
        } else {
            let two = bytes.get(at + 1).copied();
            let (token, length) = match (byte, two) {
                (b'=', Some(b'=')) => (Token::Equal, 2),
                (b'!', Some(b'=')) => (Token::NotEqual, 2),
                (b'<', Some(b'=')) => (Token::LessEqual, 2),
                (b'>', Some(b'=')) => (Token::GreaterEqual, 2),
                (b'?', Some(b'?')) => (Token::Coalesce, 2),
                (b'<', _) => (Token::Less, 1),
                (b'>', _) => (Token::Greater, 1),
                (b'(', _) => (Token::LParen, 1),
                (b')', _) => (Token::RParen, 1),
                (b'[', _) => (Token::LBracket, 1),
                (b']', _) => (Token::RBracket, 1),
                (b'{', _) => (Token::LBrace, 1),
                (b'}', _) => (Token::RBrace, 1),
                (b',', _) => (Token::Comma, 1),
                (b':', _) => (Token::Colon, 1),
                (b'.', _) => (Token::Dot, 1),
                (b'+', _) => (Token::Plus, 1),
                (b'-', _) => (Token::Minus, 1),
                (b'*', _) => (Token::Star, 1),
                (b'/', _) => (Token::Slash, 1),
                (b'%', _) => (Token::Percent, 1),
                (b'#', _) => (Token::Hash, 1),
                (b'@', _) => (Token::At, 1),
                (b'$', _) => (Token::Dollar, 1),
                (b'=', _) => {
                    return Err(syntax(start, start + 1, "use `==` to compare"));
                }
                (b'!', _) => {
                    return Err(syntax(start, start + 1, "use `not` to negate"));
                }
                (b'&', _) | (b'|', _) => {
                    return Err(syntax(
                        start,
                        start + 1,
                        "use the words `and` and `or` for logic",
                    ));
                }
                _ => {
                    let character = source[start..].chars().next().unwrap_or('?');
                    return Err(syntax(
                        start,
                        start + character.len_utf8(),
                        format!("unexpected character `{character}`"),
                    ));
                }
            };
            at += length;
            token
        };
        tokens.push((token, TextSpan::new(start, at)));
    }
    tokens.push((Token::End, TextSpan::new(bytes.len(), bytes.len())));
    Ok(tokens)
}

/// The end of the number starting at `at`: digits, an optional fraction and
/// an optional exponent. `1.` and `1.x` end after the `1`.
fn number_end(bytes: &[u8], mut at: usize) -> usize {
    let digits = |mut at: usize| {
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            at += 1;
        }
        at
    };
    at = digits(at);
    if bytes.get(at) == Some(&b'.') && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
        at = digits(at + 1);
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let mut exponent = at + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        if bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
            at = digits(exponent);
        }
    }
    at
}

fn number(text: &str, start: usize, end: usize) -> Result<Token, ExprError> {
    if text.bytes().all(|b| b.is_ascii_digit()) {
        return text
            .parse::<u64>()
            .ok()
            .filter(|value| *value <= i64::MAX as u64 + 1)
            .map(Token::Int)
            .ok_or_else(|| syntax(start, end, "this integer is too large (64-bit integers)"));
    }
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(Token::Float(value)),
        _ => Err(syntax(start, end, "this number is too large")),
    }
}

/// Reads the string literal starting at the quote at `start`; returns its
/// content and the position after the closing quote.
fn string(source: &str, start: usize) -> Result<(String, usize), ExprError> {
    let mut text = String::new();
    let mut chars = source[start + 1..].char_indices();
    while let Some((offset, character)) = chars.next() {
        let position = start + 1 + offset;
        match character {
            '"' => return Ok((text, position + 1)),
            '\n' => break,
            '\\' => match chars.next() {
                Some((_, 'n')) => text.push('\n'),
                Some((_, 't')) => text.push('\t'),
                Some((_, '"')) => text.push('"'),
                Some((_, '\\')) => text.push('\\'),
                _ => {
                    return Err(syntax(
                        position,
                        position + 1,
                        "unknown escape; use `\\n`, `\\t`, `\\\"` or `\\\\`",
                    ));
                }
            },
            other => text.push(other),
        }
    }
    Err(syntax(start, source.len(), "this string is not closed"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tokens(source: &str) -> Vec<Token> {
        lex(source).unwrap().into_iter().map(|(t, _)| t).collect()
    }

    #[test]
    fn numbers_words_and_operators() {
        assert_eq!(
            tokens("a1 >= 2.5e-1 and not `x-y`"),
            vec![
                Token::Ident("a1".into()),
                Token::GreaterEqual,
                Token::Float(0.25),
                Token::And,
                Token::Not,
                Token::Quoted("x-y".into()),
                Token::End
            ]
        );
        // A dot after an integer is a separate token, not a fraction.
        assert_eq!(
            tokens("1.x"),
            vec![
                Token::Int(1),
                Token::Dot,
                Token::Ident("x".into()),
                Token::End
            ]
        );
        assert_eq!(tokens("3 // rest\n"), vec![Token::Int(3), Token::End]);
    }

    #[test]
    fn strings_and_escapes() {
        assert_eq!(
            tokens(r#""a\"b\n""#),
            vec![Token::Str("a\"b\n".into()), Token::End]
        );
        assert!(lex("\"open").unwrap_err().message.contains("not closed"));
        assert!(lex(r#""\q""#).unwrap_err().message.contains("escape"));
    }

    #[test]
    fn spans_are_byte_ranges() {
        let spans: Vec<TextSpan> = lex("ab + 12")
            .unwrap()
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        assert_eq!(
            spans,
            vec![
                TextSpan::new(0, 2),
                TextSpan::new(3, 4),
                TextSpan::new(5, 7),
                TextSpan::new(7, 7)
            ]
        );
    }

    #[test]
    fn mistakes_from_other_languages_get_a_hint() {
        assert!(lex("a = b").unwrap_err().message.contains("=="));
        assert!(lex("a && b").unwrap_err().message.contains("and"));
        assert!(lex("!a").unwrap_err().message.contains("not"));
        assert!(lex("a ; b").unwrap_err().message.contains("`;`"));
        assert!(
            lex("99999999999999999999")
                .unwrap_err()
                .message
                .contains("too large")
        );
        assert!(lex("1e999").unwrap_err().message.contains("too large"));
    }
}
