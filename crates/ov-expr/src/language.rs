//! A structured description of the language itself, for tools that write or
//! complete expressions without a person reading `docs/expressions.md`:
//! editors and automated agents. Functions are not listed here; they are
//! registered and come from the registry.
//!
//! The tables are data about the parser, not a second implementation of it.
//! The tests in this module parse every example and compare the binding
//! order with what the parser does, so the two cannot drift apart silently.

use serde::Serialize;

use crate::{MAX_DEPTH, MAX_SOURCE_LEN, MAX_TREE_DEPTH};

/// One operator or other construct that combines expressions.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct OperatorInfo {
    /// How it is written, with `a`, `b`, `c` for operands.
    pub syntax: &'static str,
    /// Binding strength: a higher number binds tighter.
    pub precedence: u8,
    pub description: &'static str,
    /// An expression that uses it and parses.
    pub example: &'static str,
}

/// A way of writing a constant or of referring to a value.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct FormInfo {
    pub syntax: &'static str,
    pub description: &'static str,
    pub example: &'static str,
}

/// What the parser refuses, whatever the content.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LanguageLimits {
    /// Longest accepted text, in bytes.
    pub max_source_bytes: usize,
    /// Deepest nesting of parentheses, brackets and calls.
    pub max_nesting: usize,
    /// Highest syntax tree, e.g. the length of a chain of `+`.
    pub max_tree_height: usize,
}

/// The expression language, as data.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LanguageInfo {
    pub operators: &'static [OperatorInfo],
    pub literals: &'static [FormInfo],
    pub references: &'static [FormInfo],
    /// Words that cannot be used as plain names.
    pub keywords: &'static [&'static str],
    pub limits: LanguageLimits,
}

const fn op(
    syntax: &'static str,
    precedence: u8,
    description: &'static str,
    example: &'static str,
) -> OperatorInfo {
    OperatorInfo {
        syntax,
        precedence,
        description,
        example,
    }
}

const fn form(syntax: &'static str, description: &'static str, example: &'static str) -> FormInfo {
    FormInfo {
        syntax,
        description,
        example,
    }
}

const OPERATORS: &[OperatorInfo] = &[
    op(
        "if c then a else b",
        1,
        "a when the boolean c is true, else b; only the chosen branch is evaluated. Both branches must have a common type.",
        "if x > 0 then x else 0",
    ),
    op(
        "a ?? b",
        2,
        "The value held by the optional a, or b when a is absent; b is evaluated only then. Right-associative.",
        "x ?? 0",
    ),
    op(
        "a or b",
        3,
        "Boolean or; b is evaluated only if a is false.",
        "x or y",
    ),
    op(
        "a and b",
        4,
        "Boolean and; b is evaluated only if a is true.",
        "x and y",
    ),
    op("not a", 5, "Boolean negation.", "not x"),
    op(
        "a == b",
        6,
        "Equality of two values of one equatable type; an integer and a float are compared as floats. Comparisons do not chain.",
        "x == 1",
    ),
    op("a != b", 6, "Inequality; see ==.", "x != 1"),
    op(
        "a < b",
        6,
        "Less than, for two numbers or two values of one comparable type.",
        "x < 1",
    ),
    op("a <= b", 6, "Less than or equal; see <.", "x <= 1"),
    op("a > b", 6, "Greater than; see <.", "x > 1"),
    op("a >= b", 6, "Greater than or equal; see <.", "x >= 1"),
    op(
        "a + b",
        7,
        "Sum of two numbers, or concatenation of two strings. Integer overflow is an error.",
        "x + 1",
    ),
    op(
        "a - b",
        7,
        "Difference of two numbers. Integer overflow is an error.",
        "x - 1",
    ),
    op(
        "a * b",
        8,
        "Product of two numbers. Integer overflow is an error.",
        "x * 2",
    ),
    op(
        "a / b",
        8,
        "Quotient of two numbers, always a float (7 / 2 is 3.5). Division by zero is an error.",
        "x / 2",
    ),
    op(
        "a % b",
        8,
        "Remainder of two numbers. Division by zero is an error.",
        "x % 2",
    ),
    op(
        "-a",
        9,
        "Negation of a number. Integer overflow is an error.",
        "-x",
    ),
    op("a.field", 10, "The field of a structure.", "spec.nominal"),
    op(
        "a[i]",
        10,
        "The element of a list at a zero-based integer index. An index outside the list is an error.",
        "items[0]",
    ),
    op(
        "f(a, b)",
        10,
        "A call of a registered function. Names are dot-separated words; arguments are positional.",
        "max(x, 1)",
    ),
];

const LITERALS: &[FormInfo] = &[
    form("true, false", "A boolean.", "true"),
    form("42", "A 64-bit signed integer.", "42"),
    form("1.5, 1e-3", "A float.", "1.5"),
    form(
        "\"text\"",
        "A string; escapes are \\\" \\\\ \\n \\t.",
        "\"ok\"",
    ),
    form(
        "[a, b, c]",
        "A list; the element type is the common type of the elements. An empty list takes its type from where it stands.",
        "[1, 2, 3]",
    ),
    form(
        "none",
        "The absent value of an optional type; takes its type from where it stands.",
        "x ?? none",
    ),
    form(
        "#variant",
        "A variant of an enum, by identifier; the enum is taken from where it stands.",
        "mode == #strict",
    ),
    form(
        "{field: a, other: b}",
        "A structure; its type is taken from where it stands. Fields with a default and optional fields may be left out.",
        "{nominal: 10.0}",
    ),
];

const REFERENCES: &[FormInfo] = &[
    form("name", "The variable with this identifier.", "tolerance"),
    form("@name", "The workflow input with this identifier.", "@raw"),
    form(
        "$node.port",
        "The output port of a node; the node then runs before the reader.",
        "$measure.width",
    ),
    form(
        "`any identifier`",
        "Backquotes around an identifier that is not a plain word or is a keyword; usable in each of the forms above.",
        "$`stage-1`.result",
    ),
];

const KEYWORDS: &[&str] = &[
    "true", "false", "none", "if", "then", "else", "and", "or", "not",
];

/// The language as structured data: operators from loosest to tightest
/// binding, literal and reference forms, keywords and limits.
pub fn language() -> LanguageInfo {
    LanguageInfo {
        operators: OPERATORS,
        literals: LITERALS,
        references: REFERENCES,
        keywords: KEYWORDS,
        limits: LanguageLimits {
            max_source_bytes: MAX_SOURCE_LEN,
            max_nesting: MAX_DEPTH,
            max_tree_height: MAX_TREE_DEPTH,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn every_example_parses() {
        let info = language();
        let examples = info
            .operators
            .iter()
            .map(|o| o.example)
            .chain(info.literals.iter().map(|f| f.example))
            .chain(info.references.iter().map(|f| f.example));
        for example in examples {
            assert!(parse(example).is_ok(), "`{example}` does not parse");
        }
    }

    #[test]
    fn operators_are_listed_from_loosest_to_tightest() {
        let levels: Vec<u8> = language().operators.iter().map(|o| o.precedence).collect();
        assert!(
            levels.windows(2).all(|pair| pair[0] <= pair[1]),
            "{levels:?}"
        );
    }

    /// Two expressions that differ only in where the parentheses are parse
    /// to the same tree exactly when the parser groups that way by itself.
    fn same(a: &str, b: &str) -> bool {
        format!("{:?}", strip(a)) == format!("{:?}", strip(b))
    }

    /// The tree without source positions, which differ with parentheses.
    fn strip(text: &str) -> String {
        let tree = format!("{:?}", parse(text).unwrap());
        let mut out = String::new();
        let mut rest = tree.as_str();
        // Drop every `TextSpan { start: N, end: M }`.
        while let Some(at) = rest.find("TextSpan {") {
            out.push_str(&rest[..at]);
            let end = rest[at..].find('}').map_or(rest.len(), |e| at + e + 1);
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn the_listed_binding_order_is_the_parser_s() {
        // Each line: an unparenthesised text and the grouping the table
        // implies for neighbouring levels.
        let cases = [
            ("if c then a else b ?? d", "if c then a else (b ?? d)"),
            ("a ?? b or c", "a ?? (b or c)"),
            ("a or b and c", "a or (b and c)"),
            ("not a and b", "(not a) and b"),
            ("not a == b", "not (a == b)"),
            ("a == b + c", "a == (b + c)"),
            ("a + b * c", "a + (b * c)"),
            ("a - b / c", "a - (b / c)"),
            ("-a * b", "(-a) * b"),
            ("-a.f", "-(a.f)"),
            ("-a[0]", "-(a[0])"),
            ("a ?? b ?? c", "a ?? (b ?? c)"),
            ("a - b - c", "(a - b) - c"),
        ];
        for (plain, grouped) in cases {
            assert!(same(plain, grouped), "`{plain}` is not `{grouped}`");
        }
        // And the comparison level does not chain.
        assert!(parse("a < b < c").is_err());
    }

    #[test]
    fn keywords_are_not_plain_names() {
        for keyword in language().keywords {
            let text = format!("{keyword} + 1");
            let is_variable = parse(&text)
                .map(|expr| expr.references().variables.iter().any(|v| v == keyword))
                .unwrap_or(false);
            assert!(!is_variable, "`{keyword}` was read as a variable");
        }
    }
}
