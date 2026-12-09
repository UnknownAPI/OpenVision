//! Syntax tree and recursive-descent parser.
//!
//! Precedence, loosest first:
//!
//! 1. `if c then a else b`
//! 2. `??` (right-associative)
//! 3. `or`
//! 4. `and`
//! 5. `not`
//! 6. `==` `!=` `<` `<=` `>` `>=` (do not chain)
//! 7. `+` `-`
//! 8. `*` `/` `%`
//! 9. unary `-`
//! 10. `.field`, `[index]`, calls

use std::collections::BTreeSet;

use ov_core::TextSpan;

use crate::lexer::{Token, lex};
use crate::{ErrorKind, ExprError, MAX_DEPTH, MAX_SOURCE_LEN, MAX_TREE_DEPTH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    Negate,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
    Coalesce,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Remainder => "%",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Less => "<",
            BinaryOp::LessEqual => "<=",
            BinaryOp::Greater => ">",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::And => "and",
            BinaryOp::Or => "or",
            BinaryOp::Coalesce => "??",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    pub kind: Kind,
    pub span: TextSpan,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    None,
    /// `#variant`
    Variant(String),
    Variable(String),
    /// `@input`
    Input(String),
    /// `$node.port`
    Output {
        node: String,
        port: String,
    },
    List(Vec<Node>),
    /// `{field: value, …}`
    Struct(Vec<(String, TextSpan, Node)>),
    Unary {
        op: UnaryOp,
        operand: Box<Node>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Node>,
        right: Box<Node>,
    },
    If {
        condition: Box<Node>,
        then: Box<Node>,
        otherwise: Box<Node>,
    },
    Field {
        target: Box<Node>,
        field: String,
        field_span: TextSpan,
    },
    Index {
        target: Box<Node>,
        index: Box<Node>,
    },
    Call {
        function: String,
        name_span: TextSpan,
        args: Vec<Node>,
    },
}

/// What an expression reads, found from its text alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct References {
    pub variables: BTreeSet<String>,
    /// Workflow inputs.
    pub inputs: BTreeSet<String>,
    /// Node outputs as `(node, port)`.
    pub outputs: BTreeSet<(String, String)>,
    /// Names of the functions called.
    pub functions: BTreeSet<String>,
}

/// A parsed expression. Parsing checks the syntax only; names and types are
/// resolved by [`crate::check`].
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub(crate) root: Node,
}

impl Expr {
    /// Everything the expression refers to, whether or not it exists.
    pub fn references(&self) -> References {
        let mut references = References::default();
        collect(&self.root, &mut references);
        references
    }
}

/// One name in an expression that refers to something outside it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reference {
    /// `name`
    Variable(String),
    /// `@name`
    Input(String),
    /// `$node.port`
    Output { node: String, port: String },
}

impl Reference {
    /// The reference as it is written in an expression.
    pub fn text(&self) -> String {
        match self {
            Reference::Variable(name) => quoted(name),
            Reference::Input(name) => format!("@{}", quoted(name)),
            Reference::Output { node, port } => format!("${}.{}", quoted(node), quoted(port)),
        }
    }
}

/// A name as a plain word where it is one, between backticks otherwise.
fn quoted(name: &str) -> String {
    const KEYWORDS: [&str; 9] = [
        "true", "false", "none", "if", "then", "else", "and", "or", "not",
    ];
    let mut chars = name.chars();
    let plain = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&name);
    if plain {
        name.to_owned()
    } else {
        format!("`{name}`")
    }
}

impl Expr {
    /// The text of the expression with some of its references replaced.
    /// `source` must be the text this expression was parsed from. `replace`
    /// is asked once per occurrence and returns `None` to keep it; nothing
    /// else in the text changes.
    pub fn rewrite(
        &self,
        source: &str,
        mut replace: impl FnMut(&Reference) -> Option<Reference>,
    ) -> String {
        let mut found = Vec::new();
        occurrences(&self.root, &mut found);
        found.sort_by_key(|(span, _)| span.start);
        let mut text = String::with_capacity(source.len());
        let mut at = 0;
        for (span, reference) in found {
            let Some(replacement) = replace(&reference) else {
                continue;
            };
            let (Some(before), true) = (source.get(at..span.start), span.end <= source.len())
            else {
                // Not the text this expression was parsed from.
                return source.to_owned();
            };
            text.push_str(before);
            text.push_str(&replacement.text());
            at = span.end;
        }
        text.push_str(source.get(at..).unwrap_or_default());
        text
    }
}

fn occurrences(node: &Node, into: &mut Vec<(TextSpan, Reference)>) {
    match &node.kind {
        Kind::Bool(_)
        | Kind::Int(_)
        | Kind::Float(_)
        | Kind::Str(_)
        | Kind::None
        | Kind::Variant(_) => {}
        Kind::Variable(name) => into.push((node.span, Reference::Variable(name.clone()))),
        Kind::Input(name) => into.push((node.span, Reference::Input(name.clone()))),
        Kind::Output { node: source, port } => into.push((
            node.span,
            Reference::Output {
                node: source.clone(),
                port: port.clone(),
            },
        )),
        Kind::List(items) => items.iter().for_each(|item| occurrences(item, into)),
        Kind::Struct(fields) => fields
            .iter()
            .for_each(|(_, _, value)| occurrences(value, into)),
        Kind::Unary { operand, .. } => occurrences(operand, into),
        Kind::Binary { left, right, .. } => {
            occurrences(left, into);
            occurrences(right, into);
        }
        Kind::If {
            condition,
            then,
            otherwise,
        } => {
            occurrences(condition, into);
            occurrences(then, into);
            occurrences(otherwise, into);
        }
        Kind::Field { target, .. } => occurrences(target, into),
        Kind::Index { target, index } => {
            occurrences(target, into);
            occurrences(index, into);
        }
        Kind::Call { args, .. } => args.iter().for_each(|arg| occurrences(arg, into)),
    }
}

fn collect(node: &Node, into: &mut References) {
    match &node.kind {
        Kind::Bool(_)
        | Kind::Int(_)
        | Kind::Float(_)
        | Kind::Str(_)
        | Kind::None
        | Kind::Variant(_) => {}
        Kind::Variable(name) => {
            into.variables.insert(name.clone());
        }
        Kind::Input(name) => {
            into.inputs.insert(name.clone());
        }
        Kind::Output { node, port } => {
            into.outputs.insert((node.clone(), port.clone()));
        }
        Kind::List(items) => items.iter().for_each(|item| collect(item, into)),
        Kind::Struct(fields) => fields.iter().for_each(|(_, _, value)| collect(value, into)),
        Kind::Unary { operand, .. } => collect(operand, into),
        Kind::Binary { left, right, .. } => {
            collect(left, into);
            collect(right, into);
        }
        Kind::If {
            condition,
            then,
            otherwise,
        } => {
            collect(condition, into);
            collect(then, into);
            collect(otherwise, into);
        }
        Kind::Field { target, .. } => collect(target, into),
        Kind::Index { target, index } => {
            collect(target, into);
            collect(index, into);
        }
        Kind::Call { function, args, .. } => {
            into.functions.insert(function.clone());
            args.iter().for_each(|arg| collect(arg, into));
        }
    }
}

/// Parses the text of an expression.
pub fn parse(source: &str) -> Result<Expr, ExprError> {
    crate::count_parse();
    if source.len() > MAX_SOURCE_LEN {
        return Err(ExprError::new(
            ErrorKind::TooComplex,
            TextSpan::new(0, source.len()),
            format!(
                "the expression is {} bytes long; the limit is {MAX_SOURCE_LEN}",
                source.len()
            ),
        ));
    }
    let tokens = lex(source)?;
    let mut parser = Parser {
        tokens,
        at: 0,
        depth: 0,
    };
    if parser.peek() == &Token::End {
        return Err(parser.error("the expression is empty"));
    }
    let root = parser.expression()?;
    if parser.peek() != &Token::End {
        let found = parser.peek().describe();
        return Err(parser.error(format!("expected an operator or the end, found {found}")));
    }
    // A chain such as `a + b + c + …` nests to the left without nesting the
    // parser. Checking and evaluation recurse over the tree, so its height
    // is bounded as well.
    if height_exceeds(&root, MAX_TREE_DEPTH) {
        return Err(ExprError::new(
            ErrorKind::TooComplex,
            root.span,
            format!(
                "the expression chains more than {MAX_TREE_DEPTH} operations; split it using                  variables"
            ),
        ));
    }
    Ok(Expr { root })
}

fn children(node: &Node) -> Vec<&Node> {
    match &node.kind {
        Kind::List(items) => items.iter().collect(),
        Kind::Struct(fields) => fields.iter().map(|(_, _, value)| value).collect(),
        Kind::Unary { operand, .. } => vec![operand],
        Kind::Binary { left, right, .. } => vec![left, right],
        Kind::If {
            condition,
            then,
            otherwise,
        } => vec![condition, then, otherwise],
        Kind::Field { target, .. } => vec![target],
        Kind::Index { target, index } => vec![target, index],
        Kind::Call { args, .. } => args.iter().collect(),
        _ => Vec::new(),
    }
}

/// Whether the tree is higher than `limit`, found without recursion.
fn height_exceeds(root: &Node, limit: usize) -> bool {
    let mut pending = vec![(root, 1usize)];
    while let Some((node, depth)) = pending.pop() {
        if depth > limit {
            return true;
        }
        pending.extend(children(node).into_iter().map(|child| (child, depth + 1)));
    }
    false
}

struct Parser {
    tokens: Vec<(Token, TextSpan)>,
    at: usize,
    depth: usize,
}

type Parsed = Result<Node, ExprError>;

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.at.min(self.tokens.len() - 1)].0
    }

    fn peek_at(&self, offset: usize) -> &Token {
        &self.tokens[(self.at + offset).min(self.tokens.len() - 1)].0
    }

    fn span(&self) -> TextSpan {
        self.tokens[self.at.min(self.tokens.len() - 1)].1
    }

    fn previous_span(&self) -> TextSpan {
        self.tokens[self.at.saturating_sub(1)].1
    }

    fn advance(&mut self) -> (Token, TextSpan) {
        let token = self.tokens[self.at.min(self.tokens.len() - 1)].clone();
        if self.at < self.tokens.len() - 1 {
            self.at += 1;
        }
        token
    }

    fn eat(&mut self, token: &Token) -> bool {
        if self.peek() == token {
            self.advance();
            true
        } else {
            false
        }
    }

    fn error(&self, message: impl Into<String>) -> ExprError {
        ExprError::new(ErrorKind::Syntax, self.span(), message)
    }

    fn expect(&mut self, token: &Token, context: &str) -> Result<TextSpan, ExprError> {
        if self.peek() == token {
            Ok(self.advance().1)
        } else {
            Err(self.error(format!(
                "expected {} {context}, found {}",
                token.describe(),
                self.peek().describe()
            )))
        }
    }

    /// A name: a plain word or a quoted one.
    fn name(&mut self, what: &str) -> Result<(String, TextSpan), ExprError> {
        match self.peek().clone() {
            Token::Ident(name) | Token::Quoted(name) => {
                let span = self.advance().1;
                Ok((name, span))
            }
            other => Err(self.error(format!("expected {what}, found {}", other.describe()))),
        }
    }

    /// Guards the recursion: every nested construct passes through here.
    fn nested(&mut self, parse: impl FnOnce(&mut Self) -> Parsed) -> Parsed {
        if self.depth >= MAX_DEPTH {
            return Err(ExprError::new(
                ErrorKind::TooComplex,
                self.span(),
                format!("the expression is nested more than {MAX_DEPTH} levels deep"),
            ));
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    fn expression(&mut self) -> Parsed {
        self.nested(|parser| {
            if parser.peek() != &Token::If {
                return parser.coalesce();
            }
            let start = parser.advance().1;
            let condition = parser.expression()?;
            parser.expect(&Token::Then, "after the condition")?;
            let then = parser.expression()?;
            if parser.peek() != &Token::Else {
                return Err(
                    parser.error("an `if` needs an `else`: an expression always has a value")
                );
            }
            parser.advance();
            let otherwise = parser.expression()?;
            Ok(Node {
                span: start.to(otherwise.span),
                kind: Kind::If {
                    condition: Box::new(condition),
                    then: Box::new(then),
                    otherwise: Box::new(otherwise),
                },
            })
        })
    }

    fn binary(op: BinaryOp, left: Node, right: Node) -> Node {
        Node {
            span: left.span.to(right.span),
            kind: Kind::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            },
        }
    }

    fn coalesce(&mut self) -> Parsed {
        let left = self.or()?;
        if self.eat(&Token::Coalesce) {
            // Right-associative: `a ?? b ?? c` is `a ?? (b ?? c)`.
            let right = self.nested(Self::coalesce)?;
            return Ok(Self::binary(BinaryOp::Coalesce, left, right));
        }
        Ok(left)
    }

    fn or(&mut self) -> Parsed {
        let mut left = self.and()?;
        while self.eat(&Token::Or) {
            let right = self.and()?;
            left = Self::binary(BinaryOp::Or, left, right);
        }
        Ok(left)
    }

    fn and(&mut self) -> Parsed {
        let mut left = self.not()?;
        while self.eat(&Token::And) {
            let right = self.not()?;
            left = Self::binary(BinaryOp::And, left, right);
        }
        Ok(left)
    }

    fn not(&mut self) -> Parsed {
        if self.peek() == &Token::Not {
            let start = self.advance().1;
            let operand = self.nested(Self::not)?;
            return Ok(Node {
                span: start.to(operand.span),
                kind: Kind::Unary {
                    op: UnaryOp::Not,
                    operand: Box::new(operand),
                },
            });
        }
        self.comparison()
    }

    fn comparison_op(&self) -> Option<BinaryOp> {
        Some(match self.peek() {
            Token::Equal => BinaryOp::Equal,
            Token::NotEqual => BinaryOp::NotEqual,
            Token::Less => BinaryOp::Less,
            Token::LessEqual => BinaryOp::LessEqual,
            Token::Greater => BinaryOp::Greater,
            Token::GreaterEqual => BinaryOp::GreaterEqual,
            _ => return None,
        })
    }

    fn comparison(&mut self) -> Parsed {
        let left = self.additive()?;
        let Some(op) = self.comparison_op() else {
            return Ok(left);
        };
        self.advance();
        let right = self.additive()?;
        if self.comparison_op().is_some() {
            return Err(self.error("comparisons do not chain; write `a < b and b < c`"));
        }
        Ok(Self::binary(op, left, right))
    }

    fn additive(&mut self) -> Parsed {
        let mut left = self.multiplicative()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Subtract,
                _ => return Ok(left),
            };
            self.advance();
            let right = self.multiplicative()?;
            left = Self::binary(op, left, right);
        }
    }

    fn multiplicative(&mut self) -> Parsed {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinaryOp::Multiply,
                Token::Slash => BinaryOp::Divide,
                Token::Percent => BinaryOp::Remainder,
                _ => return Ok(left),
            };
            self.advance();
            let right = self.unary()?;
            left = Self::binary(op, left, right);
        }
    }

    fn unary(&mut self) -> Parsed {
        if self.peek() != &Token::Minus {
            return self.postfix();
        }
        let start = self.advance().1;
        // A negative literal, so that the smallest integer can be written.
        if let Token::Int(magnitude) = *self.peek() {
            let end = self.advance().1;
            let value = if magnitude == i64::MAX as u64 + 1 {
                i64::MIN
            } else {
                -(magnitude as i64)
            };
            let literal = Node {
                kind: Kind::Int(value),
                span: start.to(end),
            };
            return self.postfix_of(literal);
        }
        let operand = self.nested(Self::unary)?;
        Ok(Node {
            span: start.to(operand.span),
            kind: Kind::Unary {
                op: UnaryOp::Negate,
                operand: Box::new(operand),
            },
        })
    }

    fn postfix(&mut self) -> Parsed {
        let primary = self.primary()?;
        self.postfix_of(primary)
    }

    fn postfix_of(&mut self, mut target: Node) -> Parsed {
        loop {
            if self.eat(&Token::Dot) {
                let (field, field_span) = self.name("a field name after `.`")?;
                target = Node {
                    span: target.span.to(field_span),
                    kind: Kind::Field {
                        target: Box::new(target),
                        field,
                        field_span,
                    },
                };
            } else if self.eat(&Token::LBracket) {
                let index = self.expression()?;
                let end = self.expect(&Token::RBracket, "after the index")?;
                target = Node {
                    span: target.span.to(end),
                    kind: Kind::Index {
                        target: Box::new(target),
                        index: Box::new(index),
                    },
                };
            } else if self.peek() == &Token::LParen {
                return Err(
                    self.error("only a function name can be called; values are not functions")
                );
            } else {
                return Ok(target);
            }
        }
    }

    /// Whether the plain words starting here are a dotted function name
    /// followed by `(`; returns the number of tokens of the name.
    fn call_ahead(&self) -> Option<usize> {
        let mut offset = 1;
        loop {
            match (self.peek_at(offset), self.peek_at(offset + 1)) {
                (Token::LParen, _) => return Some(offset),
                (Token::Dot, Token::Ident(_)) => offset += 2,
                _ => return None,
            }
        }
    }

    fn primary(&mut self) -> Parsed {
        let (token, span) = self.advance();
        let kind = match token {
            Token::True => Kind::Bool(true),
            Token::False => Kind::Bool(false),
            Token::None => Kind::None,
            Token::Float(value) => Kind::Float(value),
            Token::Str(text) => Kind::Str(text),
            Token::Int(magnitude) => match i64::try_from(magnitude) {
                Ok(value) => Kind::Int(value),
                Err(_) => {
                    return Err(ExprError::new(
                        ErrorKind::Syntax,
                        span,
                        "this integer is too large (64-bit integers)",
                    ));
                }
            },
            Token::Ident(name) => {
                self.at -= 1;
                if let Some(length) = self.call_ahead() {
                    return self.call(length);
                }
                self.at += 1;
                Kind::Variable(name)
            }
            Token::Quoted(name) => Kind::Variable(name),
            Token::At => {
                let (name, end) = self.name("the name of a workflow input after `@`")?;
                return Ok(Node {
                    kind: Kind::Input(name),
                    span: span.to(end),
                });
            }
            Token::Dollar => {
                let (node, _) = self.name("the name of a node after `$`")?;
                self.expect(&Token::Dot, "between the node and its output port")?;
                let (port, end) = self.name("the name of an output port")?;
                return Ok(Node {
                    kind: Kind::Output { node, port },
                    span: span.to(end),
                });
            }
            Token::Hash => {
                let (variant, end) = self.name("the name of an enum variant after `#`")?;
                return Ok(Node {
                    kind: Kind::Variant(variant),
                    span: span.to(end),
                });
            }
            Token::LParen => {
                let inner = self.expression()?;
                self.expect(&Token::RParen, "to close the parenthesis")?;
                return Ok(inner);
            }
            Token::LBracket => {
                let (items, end) = self.sequence(&Token::RBracket, "to close the list")?;
                return Ok(Node {
                    kind: Kind::List(items),
                    span: span.to(end),
                });
            }
            Token::LBrace => return self.structure(span),
            other => {
                self.at = self.at.saturating_sub(usize::from(other != Token::End));
                return Err(self.error(format!("expected a value, found {}", other.describe())));
            }
        };
        Ok(Node { kind, span })
    }

    /// Comma-separated expressions up to `close`. A trailing comma is fine.
    fn sequence(
        &mut self,
        close: &Token,
        context: &str,
    ) -> Result<(Vec<Node>, TextSpan), ExprError> {
        let mut items = Vec::new();
        loop {
            if self.peek() == close {
                return Ok((items, self.advance().1));
            }
            items.push(self.expression()?);
            if !self.eat(&Token::Comma) {
                return Ok((items, self.expect(close, context)?));
            }
        }
    }

    fn call(&mut self, name_tokens: usize) -> Parsed {
        let start = self.span();
        let mut function = String::new();
        for _ in 0..name_tokens {
            match self.advance().0 {
                Token::Ident(word) => function.push_str(&word),
                _ => function.push('.'),
            }
        }
        let name_span = start.to(self.previous_span());
        self.expect(&Token::LParen, "after the function name")?;
        let (args, end) = self.sequence(&Token::RParen, "to close the argument list")?;
        Ok(Node {
            kind: Kind::Call {
                function,
                name_span,
                args,
            },
            span: start.to(end),
        })
    }

    fn structure(&mut self, start: TextSpan) -> Parsed {
        let mut fields: Vec<(String, TextSpan, Node)> = Vec::new();
        loop {
            if self.peek() == &Token::RBrace {
                break;
            }
            let (field, span) = self.name("a field name")?;
            if fields.iter().any(|(existing, _, _)| existing == &field) {
                return Err(ExprError::new(
                    ErrorKind::Syntax,
                    span,
                    format!("field `{field}` is given twice"),
                ));
            }
            self.expect(&Token::Colon, "after the field name")?;
            let value = self.expression()?;
            fields.push((field, span, value));
            if !self.eat(&Token::Comma) {
                break;
            }
        }
        let end = self.expect(&Token::RBrace, "to close the structure")?;
        Ok(Node {
            kind: Kind::Struct(fields),
            span: start.to(end),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn references_are_rewritten_in_place_and_nothing_else_changes() {
        let source =
            "if  $a.value > limit then @x + $a.value else len(\"limit $a.value\") + `limit`";
        let expr = super::parse(source).unwrap();
        let text = expr.rewrite(source, |reference| match reference {
            super::Reference::Output { node, port } if node == "a" => {
                Some(super::Reference::Input(format!("{node}_{port}")))
            }
            super::Reference::Variable(name) if name == "limit" => {
                Some(super::Reference::Input("upper-limit".into()))
            }
            _ => None,
        });
        assert_eq!(
            text,
            "if  @a_value > @`upper-limit` then @x + @a_value else len(\"limit $a.value\") + @`upper-limit`"
        );
        // The result is an expression again, with the new references.
        let references = super::parse(&text).unwrap().references();
        assert!(references.outputs.is_empty() && references.variables.is_empty());
        assert_eq!(references.inputs.len(), 3);
        // Keeping everything returns the text unchanged.
        assert_eq!(expr.rewrite(source, |_| None), source);
    }

    /// A fully parenthesised rendering, to check precedence and grouping.
    fn show(node: &Node) -> String {
        match &node.kind {
            Kind::Bool(value) => value.to_string(),
            Kind::Int(value) => value.to_string(),
            Kind::Float(value) => format!("{value:?}"),
            Kind::Str(text) => format!("{text:?}"),
            Kind::None => "none".into(),
            Kind::Variant(name) => format!("#{name}"),
            Kind::Variable(name) => name.clone(),
            Kind::Input(name) => format!("@{name}"),
            Kind::Output { node, port } => format!("${node}.{port}"),
            Kind::List(items) => {
                format!(
                    "[{}]",
                    items.iter().map(show).collect::<Vec<_>>().join(", ")
                )
            }
            Kind::Struct(fields) => format!(
                "{{{}}}",
                fields
                    .iter()
                    .map(|(name, _, value)| format!("{name}: {}", show(value)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Kind::Unary { op, operand } => match op {
                UnaryOp::Negate => format!("(-{})", show(operand)),
                UnaryOp::Not => format!("(not {})", show(operand)),
            },
            Kind::Binary { op, left, right } => {
                format!("({} {} {})", show(left), op.symbol(), show(right))
            }
            Kind::If {
                condition,
                then,
                otherwise,
            } => format!(
                "(if {} then {} else {})",
                show(condition),
                show(then),
                show(otherwise)
            ),
            Kind::Field { target, field, .. } => format!("{}.{field}", show(target)),
            Kind::Index { target, index } => format!("{}[{}]", show(target), show(index)),
            Kind::Call { function, args, .. } => format!(
                "{function}({})",
                args.iter().map(show).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    fn parsed(source: &str) -> String {
        show(&parse(source).unwrap().root)
    }

    fn error(source: &str) -> ExprError {
        parse(source).unwrap_err()
    }

    #[test]
    fn precedence_and_associativity() {
        assert_eq!(parsed("1 + 2 * 3 - 4"), "((1 + (2 * 3)) - 4)");
        assert_eq!(parsed("a - b - c"), "((a - b) - c)");
        assert_eq!(parsed("-a * b"), "((-a) * b)");
        assert_eq!(
            parsed("a or b and not c == d"),
            "(a or (b and (not (c == d))))"
        );
        assert_eq!(parsed("a ?? b ?? c"), "(a ?? (b ?? c))");
        assert_eq!(parsed("a + 1 < b * 2"), "((a + 1) < (b * 2))");
        assert_eq!(
            parsed("if a then 1 else if b then 2 else 3"),
            "(if a then 1 else (if b then 2 else 3))"
        );
        assert_eq!(parsed("(1 + 2) * 3"), "((1 + 2) * 3)");
    }

    #[test]
    fn references_and_postfix_forms() {
        assert_eq!(parsed("$measure.width"), "$measure.width");
        assert_eq!(parsed("@limit + `my-var`"), "(@limit + my-var)");
        assert_eq!(parsed("spec.nominal"), "spec.nominal");
        assert_eq!(parsed("$a.list[i + 1].x"), "$a.list[(i + 1)].x");
        assert_eq!(parsed("$`node-1`.`out.2`"), "$node-1.out.2");
        assert_eq!(parsed("mode == #strict"), "(mode == #strict)");
    }

    #[test]
    fn calls_literals_and_composites() {
        assert_eq!(parsed("abs(x - 1)"), "abs((x - 1))");
        assert_eq!(
            parsed("acme.gauge.deviation(a, b,)"),
            "acme.gauge.deviation(a, b)"
        );
        // A dotted name is a call only when a parenthesis follows.
        assert_eq!(parsed("acme.gauge"), "acme.gauge");
        assert_eq!(parsed("[1, 2.5, -3]"), "[1, 2.5, -3]");
        assert_eq!(parsed("[]"), "[]");
        assert_eq!(parsed("{low: 1, high: x}"), "{low: 1, high: x}");
        assert_eq!(parsed("\"a\" == none"), "(\"a\" == none)");
        assert_eq!(parsed("-9223372036854775808"), "-9223372036854775808");
    }

    #[test]
    fn references_are_collected_from_the_text() {
        let references = parse("abs($m.width - nominal) <= @tol and f.g($m.width, `x-y`)")
            .unwrap()
            .references();
        assert_eq!(
            references.variables.into_iter().collect::<Vec<_>>(),
            ["nominal", "x-y"]
        );
        assert_eq!(references.inputs.into_iter().collect::<Vec<_>>(), ["tol"]);
        assert_eq!(
            references.outputs.into_iter().collect::<Vec<_>>(),
            [("m".to_owned(), "width".to_owned())]
        );
        assert_eq!(
            references.functions.into_iter().collect::<Vec<_>>(),
            ["abs", "f.g"]
        );
    }

    #[test]
    fn syntax_errors_say_where_and_what() {
        let e = error("1 +");
        assert_eq!(e.kind, ErrorKind::Syntax);
        assert_eq!(e.span, TextSpan::new(3, 3));
        assert!(e.message.contains("expected a value"), "{}", e.message);

        assert!(error("").message.contains("empty"));
        assert!(error("   // only a comment").message.contains("empty"));
        assert!(error("(1 + 2").message.contains("to close the parenthesis"));
        assert!(error("1 2").message.contains("expected an operator"));
        assert!(error("if a then b").message.contains("needs an `else`"));
        assert!(error("a < b < c").message.contains("do not chain"));
        assert!(error("$node").message.contains("output port"));
        assert!(error("x(1)(2)").message.contains("only a function name"));
        assert!(error("{a: 1, a: 2}").message.contains("twice"));
        assert!(error("9223372036854775808").message.contains("too large"));
        let e = error("a + * b");
        assert_eq!(e.span, TextSpan::new(4, 5));
    }

    #[test]
    fn size_and_nesting_are_bounded() {
        let deep = format!("{}1{}", "(".repeat(500), ")".repeat(500));
        let e = error(&deep);
        assert_eq!(e.kind, ErrorKind::TooComplex);
        assert!(e.message.contains("nested"));

        let minus = format!("{}1", "-".repeat(500));
        assert_eq!(error(&minus).kind, ErrorKind::TooComplex);
        let nots = format!("{}true", "not ".repeat(500));
        assert_eq!(error(&nots).kind, ErrorKind::TooComplex);

        let long = format!("1{}", " + 1".repeat(MAX_SOURCE_LEN));
        assert_eq!(error(&long).kind, ErrorKind::TooComplex);

        // A long chain nests the tree, not the parser.
        let chain = format!("1{}", " + 1".repeat(900));
        let e = error(&chain);
        assert_eq!(e.kind, ErrorKind::TooComplex);
        assert!(e.message.contains("chains"));
        let field_chain = format!("a{}", ".b".repeat(900));
        assert_eq!(error(&field_chain).kind, ErrorKind::TooComplex);

        let modest = format!("1{}", " + 1".repeat(100));
        assert!(parse(&modest).is_ok());
    }
}
