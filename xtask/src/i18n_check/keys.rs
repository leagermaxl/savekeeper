//! Search for i18n keys in the tokens of the Rust sources.
//!
//! There are two independent ways to find a key:
//! - any string `<file>.<path>`, where `<file>` is a file of texts;
//! - the places of keys: the value of a field `message_key`, an assignment to it, and the
//!   argument for a parameter that gets to such a place. The value is followed through
//!   constants, `let`, parameters, and the strings in the body of a called function. Here a key
//!   is found even if its first segment has no file. A place whose key is not found is a problem
//!   unless it is in [`UNRESOLVED`]. A key copied from the `message_key` of another message is
//!   checked where that message is made.
//!
//! The type of `x` in `x.name(key)` is not known, so methods of one name with the same number of
//! parameters count as one: a false alarm there needs another name.
//!
//! A string that is only a part of a key is a problem unless it is in [`BUILT`].
//!
//! What stays unseen is a key whose first segment has no file (or, for the kind of a message, is
//! in `NOT_ISSUES`) in one of these cases:
//! - another key is found for the same place, and this one comes from something that is not
//!   followed: a field, a pattern, a function called by the called function;
//! - it is passed through a function used as a value (`map(issue)`), if the function also has
//!   ordinary calls;
//! - its place is in [`UNRESOLVED`] without a function;
//! - it is passed to a method of a trait: from another crate, if the method also has a call in
//!   its own, or by the name of the trait (`Trait::method(key)`);
//! - it is passed to a method that `self` has through `Deref` (`self.method(key)`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::bindings::{binding, Binding};
use super::functions::{
    after_dot, constants, impl_type, struct_value, value_end, Constants, Functions,
};
use super::lexer::{group_end, Tok, Token};
use super::lists::{BUILT, NOT_KEYS, UNRESOLVED};
use super::modules::{arguments, shown, Source};

/// Where a key was found and what is known about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    /// `path:line` of the first place.
    pub place: String,
    /// The key is the message of a `ScanIssue` for sure.
    pub issue: bool,
}

/// Keys to their uses.
pub type Keys = BTreeMap<String, Use>;

/// Parameters that become keys, `(function, index)`, and whether of a `ScanIssue`.
type Sinks = BTreeMap<(usize, usize), bool>;

/// Finds the keys in `sources`; `files` are the first segments of the keys with texts.
pub fn find(
    root: &Path,
    sources: &[Source],
    files: &BTreeSet<String>,
    problems: &mut Vec<String>,
) -> Keys {
    let functions = Functions::new(sources);
    let constants = constants(sources);
    let mut sinks = Sinks::new();
    loop {
        let mut search = Search {
            root,
            sources,
            files,
            constants: &constants,
            functions: &functions,
            sinks: sinks.clone(),
            called: BTreeSet::new(),
            keys: Keys::new(),
            problems: Vec::new(),
        };
        for source in 0..sources.len() {
            search.strings(source);
            search.places(source);
        }
        // A new sink makes its calls places of keys.
        if search.sinks == sinks {
            search.uncalled();
            problems.append(&mut search.problems);
            return search.keys;
        }
        sinks = search.sinks;
    }
}

struct Search<'a> {
    root: &'a Path,
    sources: &'a [Source],
    files: &'a BTreeSet<String>,
    constants: &'a Constants<'a>,
    functions: &'a Functions<'a>,
    sinks: Sinks,
    /// Functions with calls.
    called: BTreeSet<usize>,
    keys: Keys,
    problems: Vec<String>,
}

impl<'a> Search<'a> {
    fn file(&self, source: usize) -> String {
        shown(self.root, &self.sources[source].path)
    }

    fn problem(&mut self, source: usize, token: &Token, text: &str) {
        let place = format!("{}:{}", self.file(source), token.line);
        self.problems.push(format!("{place}: {text}"));
    }

    fn add(&mut self, key: &str, source: usize, token: &Token, issue: bool) {
        if NOT_KEYS.iter().any(|(text, _)| *text == key) {
            return;
        }
        let place = format!("{}:{}", self.file(source), token.line);
        let found = self
            .keys
            .entry(key.to_owned())
            .or_insert(Use { place, issue });
        found.issue |= issue;
    }

    fn built(&mut self, text: &str, source: usize, token: &Token) {
        let file = self.file(source);
        if !BUILT
            .iter()
            .any(|(at, known, _)| *at == file && *known == text)
        {
            let text = format!(
                "a key made at run time from `{text}` cannot be checked; write the keys out, or \
                 add the text to BUILT in xtask/src/i18n_check/lists.rs"
            );
            self.problem(source, token, &text);
        }
    }

    /// Strings that begin with a file of texts.
    fn strings(&mut self, source: usize) {
        for token in &self.sources[source].tokens {
            let Tok::Str(text) = &token.tok else { continue };
            let known = text
                .split_once('.')
                .is_some_and(|(file, _)| self.files.contains(file));
            if !known || text.contains(char::is_whitespace) {
                continue;
            }
            if is_key(text) {
                self.add(text, source, token, false);
            } else if is_part(text) {
                self.built(text, source, token);
            } else if !NOT_KEYS.iter().any(|(known, _)| known == text) {
                let text = format!(
                    "`{text}` looks like a key, but keys have only letters, digits and `_`; if it \
                     is not a key, add it to NOT_KEYS in xtask/src/i18n_check/lists.rs"
                );
                self.problem(source, token, &text);
            }
        }
    }

    /// Keys by their places.
    fn places(&mut self, source: usize) {
        let tokens = &self.sources[source].tokens;
        let punct = |i: usize, c| tokens.get(i).is_some_and(|t| t.is(&Tok::Punct(c)));
        for (i, token) in tokens.iter().enumerate() {
            let Some(name) = token.ident() else { continue };
            if name == "message_key" {
                let assigned =
                    i > 0 && punct(i - 1, '.') && punct(i + 1, '=') && !punct(i + 2, '=');
                if assigned {
                    // Only messages of issues are changed after they are made.
                    self.place(source, i + 2, value_end(tokens, i + 2), true);
                    continue;
                }
                let field = punct(i + 1, ':');
                // `Name { message_key, .. }`
                let short = i > 0
                    && matches!(tokens[i - 1].tok, Tok::Open('{') | Tok::Punct(','))
                    && (punct(i + 1, ',')
                        || tokens.get(i + 1).is_some_and(|t| t.is(&Tok::Close('}'))));
                let made = struct_value(tokens, i).filter(|_| field || short);
                if let Some(name) = made {
                    let start = if field { i + 2 } else { i };
                    self.place(source, start, value_end(tokens, start), name == "ScanIssue");
                }
            } else if name == "CmdError"
                || name == "Self" && impl_type(tokens, i) == Some("CmdError")
            {
                self.error_code(source, i);
            } else if tokens.get(i + 1).is_some_and(|t| t.is(&Tok::Open('(')))
                && !(i > 0 && tokens[i - 1].is_ident("fn"))
            {
                self.call(source, i);
            }
        }
    }

    /// The arguments of the call at `i` that become keys.
    fn call(&mut self, source: usize, i: usize) {
        let tokens = &self.sources[source].tokens;
        let inner = i + 2..group_end(tokens, i + 1) - 1;
        let args = arguments(&tokens[inner.clone()]);
        let mut start = inner.start;
        let called = self.functions.called(source, i, args.len());
        self.called
            .extend(called.iter().map(|(function, _)| function));
        for (index, arg) in args.iter().enumerate() {
            let sinks = called.iter().filter_map(|(function, offset)| {
                let param = index.checked_sub(*offset)?;
                self.sinks.get(&(*function, param))
            });
            if let Some(issue) = sinks.copied().reduce(|a, b| a || b) {
                self.place(source, start, start + arg.len(), issue);
            }
            start += arg.len() + 1;
        }
    }

    /// A function that makes messages and is never called: its calls are not understood.
    fn uncalled(&mut self) {
        let sinks: BTreeSet<usize> = self.sinks.keys().map(|(function, _)| *function).collect();
        let uncalled: Vec<usize> = sinks.difference(&self.called).copied().collect();
        for function in uncalled {
            let function = &self.functions.all[function];
            let token = &self.sources[function.source].tokens[function.body.start];
            let text = format!(
                "no call of `{}` is found, so the keys passed to it are not checked",
                function.name
            );
            self.problem(function.source, token, &text);
        }
    }

    /// The value in the tokens `start..end` is a key.
    fn place(&mut self, source: usize, start: usize, end: usize, issue: bool) {
        if self.follow(source, start, end, issue) {
            return;
        }
        let tokens = &self.sources[source].tokens;
        let value: String = tokens[start..end].iter().map(Token::text).collect();
        let file = self.file(source);
        let listed = UNRESOLVED
            .iter()
            .find(|(at, known, _, _)| *at == file && *known == value);
        match listed {
            Some((_, _, None, _)) => {}
            Some((_, _, Some(name), _)) if self.listed(source, name, issue) => {}
            _ => {
                let text = format!(
                    "the key of the message is not found from `{value}`: a value from a loop, \
                     `if let`, a match arm, a closure, a macro or a later assignment is not \
                     followed; use a string, a constant, `let name = match … {{ … }}` or a \
                     function that returns the key, or add the place to UNRESOLVED in \
                     xtask/src/i18n_check/lists.rs"
                );
                self.problem(source, &tokens[start], &text);
            }
        }
    }

    /// Finds keys in a value. False if there are none.
    fn follow(&mut self, source: usize, start: usize, end: usize, issue: bool) -> bool {
        let tokens = &self.sources[source].tokens;
        let mut found = false;
        // Arguments of other functions: only strings and constants count there.
        let mut in_call = start;
        let mut i = start;
        while i < end {
            let token = &tokens[i];
            let at = i;
            i += 1;
            let Tok::Ident(name) = &token.tok else {
                found |= self.string(source, token, issue);
                continue;
            };
            if name == "match" || name == "if" {
                // What is compared is not the result.
                while i < end && !tokens[i].is(&Tok::Open('{')) {
                    i = if matches!(tokens[i].tok, Tok::Open(_)) {
                        group_end(tokens, i)
                    } else {
                        i + 1
                    };
                }
                continue;
            }
            let called = tokens.get(i).is_some_and(|t| t.is(&Tok::Open('(')));
            let field = after_dot(tokens, at);
            if name == "message_key" && field && !called {
                // The key of another message, which is checked where that one is made.
                found = true;
            } else if self.constant(source, token, name, issue) {
                found = true;
            } else if called {
                let close = group_end(tokens, i);
                let arity = arguments(&tokens[i + 1..close - 1]).len();
                let called = self.functions.called(source, at, arity);
                found |= self.bodies(called.into_iter().map(|(index, _)| index), issue);
                if name.starts_with(|c: char| c.is_lowercase()) {
                    in_call = in_call.max(close);
                }
            } else if at >= in_call && !field {
                found |= self.variable(source, at, name, issue);
            }
        }
        found
    }

    fn string(&mut self, source: usize, token: &Token, issue: bool) -> bool {
        match &token.tok {
            Tok::Str(text) if is_key(text) => self.add(text, source, token, issue),
            Tok::Str(text) if is_part(text) => self.built(text, source, token),
            _ => return false,
        }
        true
    }

    /// Constants of other files count if this one has none of that name.
    fn constant(&mut self, source: usize, token: &Token, name: &str, issue: bool) -> bool {
        let path = self.sources[source].path.as_path();
        let constants = self.constants;
        let all = constants.get(name).map_or(&[][..], Vec::as_slice);
        let own = all.iter().any(|(at, _)| *at == path);
        let mut found = false;
        for (at, value) in all {
            if is_key(value) && (!own || *at == path) {
                self.add(value, source, token, issue);
                found = true;
            }
        }
        found
    }

    /// Keys in the function `name` of the same file.
    fn listed(&mut self, source: usize, name: &str, issue: bool) -> bool {
        let all = self.functions.all.iter().enumerate();
        let found = all.filter(|(_, f)| f.source == source && f.name == name);
        self.bodies(found.map(|(index, _)| index), issue)
    }

    /// Strings and constants in functions.
    fn bodies(&mut self, called: impl Iterator<Item = usize>, issue: bool) -> bool {
        let functions = self.functions;
        let mut found = false;
        for function in called.map(|i| &functions.all[i]) {
            for token in &self.sources[function.source].tokens[function.body.clone()] {
                found |= match &token.tok {
                    Tok::Ident(name) => self.constant(function.source, token, name, issue),
                    _ => self.string(function.source, token, issue),
                };
            }
        }
        found
    }

    /// The variable `name` used at `at`.
    fn variable(&mut self, source: usize, at: usize, name: &str, issue: bool) -> bool {
        let tokens = &self.sources[source].tokens;
        for index in self.functions.around(source, at) {
            let function = &self.functions.all[index];
            match binding(tokens, function.body.start, at, name) {
                Some(Binding::Value(value)) => {
                    return self.follow(source, value.start, value.end, issue)
                }
                Some(Binding::Copied) => return true,
                Some(Binding::Unknown) => return false,
                None => {}
            }
            if let Some(param) = function.params.iter().position(|p| *p == Some(name)) {
                *self.sinks.entry((index, param)).or_default() |= issue;
                return true;
            }
        }
        false
    }

    /// `CmdError::new("code")` shows the text `error.<code>`.
    fn error_code(&mut self, source: usize, i: usize) {
        let tokens = &self.sources[source].tokens;
        let is = |ahead: usize, tok| tokens.get(i + ahead).is_some_and(|t| t.is(&tok));
        let new = tokens.get(i + 3).filter(|t| t.is_ident("new"));
        let Some(new) = new.filter(|_| is(1, Tok::Punct(':')) && is(2, Tok::Punct(':'))) else {
            return;
        };
        if is(4, Tok::Open('(')) {
            let args = arguments(&tokens[i + 5..group_end(tokens, i + 4) - 1]);
            if let [[code]] = args.as_slice() {
                if let Tok::Str(text) = &code.tok {
                    self.add(&format!("error.{text}"), source, code, false);
                    return;
                }
            }
        }
        let text = "the code of `CmdError::new` is not a string, so its text cannot be checked";
        self.problem(source, new, text);
    }
}

/// `a.b`, `a.b_c.d2`
fn is_key(text: &str) -> bool {
    text.contains('.')
        && text.split('.').all(|part| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// A piece of a key: `a.`, `a.{b}`, `{a}.b`. Texts for people have spaces.
fn is_part(text: &str) -> bool {
    (text.ends_with('.') || text.contains('.') && text.contains('{'))
        && !is_key(text)
        && text.starts_with(|c: char| c.is_ascii_lowercase() || c == '{')
        && text.contains(|c: char| c.is_ascii_alphanumeric() || c == '}')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.{}:?".contains(c))
}
