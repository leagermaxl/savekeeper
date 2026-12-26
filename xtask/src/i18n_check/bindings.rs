//! What a variable is bound to: enough to follow a key, and to say when it cannot be followed.

use std::ops::Range;

use super::functions::{opening, value_end};
use super::lexer::{group_end, Tok, Token};

#[derive(Debug, PartialEq, Eq)]
pub enum Binding {
    /// `let name = value;`: the tokens of the value.
    Value(Range<usize>),
    /// `let ScanIssue { message_key, .. } = issue;`: the key is checked where the issue is made.
    Copied,
    /// A loop, `if let`, a match arm, a parameter of a closure, a later assignment.
    Unknown,
}

/// The last binding of `name` in `start..at` that is still visible at `at`.
pub fn binding(tokens: &[Token], start: usize, at: usize, name: &str) -> Option<Binding> {
    let mut assigned = false;
    for i in (start..at).rev() {
        let next = |ahead: usize, c| tokens.get(i + ahead).is_some_and(|t| t.is(&Tok::Punct(c)));
        let before = i.checked_sub(1).map(|i| &tokens[i]);
        match &tokens[i].tok {
            Tok::Ident(word) if word == name => {
                let field = before.is_some_and(|t| t.is(&Tok::Punct('.')));
                assigned |= !field
                    && next(1, '=')
                    && !next(2, '=')
                    && !next(2, '>')
                    && !before.is_some_and(|t| t.is_ident("let") || t.is_ident("mut"));
            }
            Tok::Ident(word) if word == "let" => {
                let equals = pattern_end(tokens, i + 1, |t| matches!(t.tok, Tok::Punct('=' | ';')));
                if !binds(tokens, i + 1..equals, name) {
                    continue;
                }
                let condition = before.is_some_and(|t| {
                    t.is_ident("if") || t.is_ident("while") || t.is(&Tok::Punct('&'))
                });
                if condition {
                    if block(tokens, equals).contains(&at) {
                        return Some(Binding::Unknown);
                    }
                    continue;
                }
                let end = value_end(tokens, equals + 1);
                let scope = opening(tokens, i).map_or(tokens.len(), |open| group_end(tokens, open));
                // `at` can be in the value itself, which uses an older variable of this name.
                if end > at || scope <= at {
                    continue;
                }
                return Some(if copies(tokens, i + 1..equals, name) {
                    Binding::Copied
                } else if assigned || tokens[equals].is(&Tok::Punct(';')) {
                    Binding::Unknown
                } else {
                    Binding::Value(equals + 1..end)
                });
            }
            Tok::Ident(word) if word == "for" => {
                let end = pattern_end(tokens, i + 1, |t| t.is_ident("in"));
                if binds(tokens, i + 1..end, name) && block(tokens, end).contains(&at) {
                    return Some(Binding::Unknown);
                }
            }
            // A match arm.
            Tok::Punct('=') if next(1, '>') => {
                let pattern = arm_start(tokens, i)..i;
                if binds(tokens, pattern, name) && arm_end(tokens, i + 2) > at {
                    return Some(Binding::Unknown);
                }
            }
            // A closure: after a value `|` is an operator.
            Tok::Punct('|')
                if !before.is_some_and(|t| match &t.tok {
                    Tok::Ident(word) => word != "move" && word != "return",
                    Tok::Close(_) | Tok::Str(_) | Tok::Punct('|') => true,
                    _ => false,
                }) =>
            {
                let end = pattern_end(tokens, i + 1, |t| t.is(&Tok::Punct('|')));
                let body = end + 1..value_end(tokens, end + 1);
                if binds(tokens, i + 1..end, name) && body.contains(&at) {
                    return Some(Binding::Unknown);
                }
            }
            _ => {}
        }
    }
    None
}

/// The first token outside brackets for which `is_end` is true, or the bracket around `i`.
fn pattern_end(tokens: &[Token], mut i: usize, is_end: impl Fn(&Token) -> bool) -> usize {
    while let Some(token) = tokens.get(i).filter(|t| !is_end(t)) {
        match token.tok {
            Tok::Open(_) => i = group_end(tokens, i),
            Tok::Close(_) => break,
            _ => i += 1,
        }
    }
    i.min(tokens.len() - 1)
}

/// The block after a condition or the head of a loop.
fn block(tokens: &[Token], i: usize) -> Range<usize> {
    let open = pattern_end(tokens, i, |t| t.is(&Tok::Open('{')));
    open..group_end(tokens, open)
}

fn arm_start(tokens: &[Token], arrow: usize) -> usize {
    let mut depth = 0usize;
    for i in (0..arrow).rev() {
        match tokens[i].tok {
            // `=> { … } Pattern` has no comma between the arms.
            Tok::Close('}') if depth == 0 && !tokens[i + 1].is(&Tok::Punct('=')) => return i + 1,
            Tok::Close(_) => depth += 1,
            Tok::Open(_) if depth == 0 => return i + 1,
            Tok::Open(_) => depth -= 1,
            Tok::Punct(',') if depth == 0 => return i + 1,
            _ => {}
        }
    }
    0
}

fn arm_end(tokens: &[Token], value: usize) -> usize {
    match tokens.get(value) {
        Some(token) if token.is(&Tok::Open('{')) => group_end(tokens, value),
        _ => value_end(tokens, value),
    }
}

/// Whether a pattern binds `name`; in `Name { field: x }` the field is not bound.
fn binds(tokens: &[Token], pattern: Range<usize>, name: &str) -> bool {
    pattern.clone().any(|i| {
        let colon = tokens[i + 1].is(&Tok::Punct(':'));
        let field = colon && opening(tokens, i).is_some_and(|open| pattern.contains(&open));
        tokens[i].is_ident(name) && !field
    })
}

/// Whether `name` gets the field `message_key` in a pattern.
fn copies(tokens: &[Token], pattern: Range<usize>, name: &str) -> bool {
    pattern.clone().any(|i| {
        let braces = opening(tokens, i)
            .is_some_and(|open| pattern.contains(&open) && tokens[open].is(&Tok::Open('{')));
        let bound = if tokens[i + 1].is(&Tok::Punct(':')) {
            let words = tokens[i + 2..pattern.end].iter();
            words
                .take_while(|t| t.ident().is_some())
                .last()
                .is_some_and(|t| t.is_ident(name))
        } else {
            name == "message_key"
        };
        tokens[i].is_ident("message_key") && braces && bound
    })
}
