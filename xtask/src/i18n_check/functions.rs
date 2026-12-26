//! Functions and constants of the sources, for following a key to the place it is written.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use super::lexer::{group_end, Tok, Token};
use super::modules::{arguments, Source};

/// A function, or a closure bound by `let name = |…| …`.
#[derive(Debug)]
pub struct Function<'a> {
    pub name: &'a str,
    /// Index of its source.
    pub source: usize,
    /// `pub` without a restriction: other crates can call it.
    public: bool,
    owner: Owner<'a>,
    has_self: bool,
    /// Without `self`; `None` for a parameter that cannot be a key by its type.
    pub params: Vec<Option<&'a str>>,
    /// Token range of the body.
    pub body: Range<usize>,
}

/// What a function belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner<'a> {
    /// A module or another function.
    Free,
    Type(&'a str),
    /// A trait, or an `impl` for a type parameter: it can be called on many types.
    Any,
}

/// Values of the string constants: name to `(file, value)`.
pub type Constants<'a> = BTreeMap<&'a str, Vec<(&'a Path, &'a str)>>;

/// All functions, by name.
#[derive(Debug)]
pub struct Functions<'a> {
    pub all: Vec<Function<'a>>,
    by_name: BTreeMap<&'a str, Vec<usize>>,
    sources: &'a [Source],
    /// `use a::b as c;` and `type c = a::b;`, in all sources: `c` to `b`.
    aliases: BTreeMap<&'a str, Vec<&'a str>>,
}

impl<'a> Functions<'a> {
    pub fn new(sources: &'a [Source]) -> Self {
        let mut all = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            for i in 0..source.tokens.len() {
                all.extend(
                    function(&source.tokens, i, index)
                        .or_else(|| closure(&source.tokens, i, index)),
                );
            }
        }
        let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, function) in all.iter().enumerate() {
            by_name.entry(function.name).or_default().push(i);
        }
        let mut aliases: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for source in sources {
            for (alias, name) in (0..source.tokens.len()).flat_map(|i| renamed(&source.tokens, i)) {
                aliases.entry(alias).or_default().push(name);
            }
        }
        Self {
            all,
            by_name,
            sources,
            aliases,
        }
    }

    /// `name` and what it may be an alias of.
    fn names<'n>(&'n self, name: &'n str) -> impl Iterator<Item = &'n str> {
        let aliases = self.aliases.get(name).into_iter().flatten().copied();
        std::iter::once(name).chain(aliases)
    }

    /// Functions that the call of the name at `i` with `args` arguments may mean, each with the
    /// number of arguments before its parameters: 1 if `self` is written as an argument. What
    /// cannot be told apart is included.
    pub fn called(&self, source: usize, i: usize, args: usize) -> Vec<(usize, usize)> {
        let caller = &self.sources[source];
        let call = Call::new(&caller.tokens, i);
        let name = caller.tokens[i].ident().unwrap_or_default();
        self.names(name)
            .filter_map(|name| self.by_name.get(name))
            .flatten()
            .filter_map(|index| {
                let function = &self.all[*index];
                let same_crate = self.sources[function.source].krate == caller.krate;
                let explicit = !matches!(call, Call::Method(_) | Call::Free) && function.has_self;
                let offset = usize::from(explicit);
                (args == function.params.len() + offset
                    && (same_crate || function.public)
                    && self.fits(function, &call))
                .then_some((*index, offset))
            })
            .collect()
    }

    fn fits(&self, function: &Function<'_>, call: &Call<'_>) -> bool {
        match (call, function.owner) {
            (Call::Free, owner) => owner == Owner::Free,
            (Call::Method(None), owner) => function.has_self && owner != Owner::Free,
            (Call::Method(Some(_)), _) if !function.has_self => false,
            (Call::Method(Some(called)) | Call::Of(called), Owner::Type(owner)) => {
                self.names(called).any(|name| name == owner)
            }
            (Call::Method(Some(_)) | Call::Of(_), owner) => owner == Owner::Any,
            (Call::Unknown, _) => true,
        }
    }

    /// Functions whose bodies contain the token `at`, the innermost first.
    pub fn around(&self, source: usize, at: usize) -> Vec<usize> {
        let mut found: Vec<usize> = (0..self.all.len())
            .filter(|i| self.all[*i].source == source && self.all[*i].body.contains(&at))
            .collect();
        found.sort_by_key(|i| self.all[*i].body.len());
        found
    }
}

/// Whether the name at `i` is a field or method of a value, `x.name` and not `..name`.
pub fn after_dot(tokens: &[Token], i: usize) -> bool {
    let dot = |back: usize| i >= back && tokens[i - back].is(&Tok::Punct('.'));
    dot(1) && !dot(2)
}

/// How a function is called.
#[derive(Debug)]
enum Call<'a> {
    /// `name(…)`, `module::name(…)`
    Free,
    /// `x.name(…)`; the type is known if `x` is `self`.
    Method(Option<&'a str>),
    /// `Type::name(…)`, `Self::name(…)`
    Of(&'a str),
    /// `<T as Trait>::name(…)`, `T::name(…)`, `Self::Item::name(…)`
    Unknown,
}

impl<'a> Call<'a> {
    fn new(tokens: &'a [Token], i: usize) -> Self {
        let punct = |i: usize, c| tokens.get(i).is_some_and(|t| t.is(&Tok::Punct(c)));
        let path = |i: usize| i >= 2 && punct(i - 1, ':') && punct(i - 2, ':');
        if after_dot(tokens, i) {
            let this = i > 1 && tokens[i - 2].is_ident("self") && !(i > 2 && punct(i - 3, '.'));
            return Self::Method(if this { impl_type(tokens, i) } else { None });
        }
        if !path(i) {
            return Self::Free;
        }
        let mut end = i - 2;
        // `Type::<A, B>::name`
        if punct(end - 1, '>') {
            let mut depth = 0i32;
            while end > 0 {
                end -= 1;
                depth += i32::from(punct(end, '>')) - i32::from(punct(end, '<'));
                if depth == 0 {
                    break;
                }
            }
            if path(end) {
                end -= 2;
            }
        }
        let Some(at) = end.checked_sub(1) else {
            return Self::Unknown;
        };
        let upper = |name: &str| name.starts_with(|c: char| c.is_uppercase());
        match tokens[at].ident() {
            Some("Self") => impl_type(tokens, i).map_or(Self::Unknown, Self::Of),
            Some(name) if !upper(name) => Self::Free,
            Some(name) => {
                let nested = path(at) && at >= 3 && tokens[at - 3].ident().is_some_and(upper);
                let parameter = (1..tokens.len()).any(|i| {
                    let bound = punct(i + 1, ':') && !punct(i + 2, ':');
                    let listed = punct(i - 1, '<') || punct(i - 1, ',');
                    tokens[i].is_ident(name) && bound && (listed || tokens[i - 1].is_ident("where"))
                });
                if nested || parameter {
                    Self::Unknown
                } else {
                    Self::Of(name)
                }
            }
            None => Self::Unknown,
        }
    }
}

/// Aliases made by the statement at `i`: `(alias, name)`.
fn renamed(tokens: &[Token], i: usize) -> Vec<(&str, &str)> {
    let end = tokens[i..]
        .iter()
        .position(|t| t.is(&Tok::Punct(';')))
        .map_or(tokens.len(), |length| i + length);
    if tokens[i].is_ident("use") {
        let words = tokens[i..end].windows(3);
        return words
            .filter(|t| t[1].is_ident("as"))
            .filter_map(|t| Some((t[2].ident()?, t[0].ident()?)))
            .collect();
    }
    if tokens[i].is_ident("type") {
        let alias = tokens.get(i + 1).and_then(Token::ident);
        let value = tokens[i..end]
            .iter()
            .skip_while(|t| !t.is(&Tok::Punct('=')))
            .skip(1);
        return alias.zip(last_name(value)).into_iter().collect();
    }
    Vec::new()
}

/// `C` of `a::b::C<D>`.
fn last_name<'a>(path: impl Iterator<Item = &'a Token>) -> Option<&'a str> {
    let mut angle = 0i32;
    let mut name = None;
    for token in path {
        match &token.tok {
            Tok::Punct('<') => angle += 1,
            Tok::Punct('>') => angle -= 1,
            Tok::Ident(ident) if angle == 0 => name = Some(ident.as_str()),
            _ => {}
        }
    }
    name
}

/// `fn name<…>(…) … { … }` at `i`.
fn function(tokens: &[Token], i: usize, source: usize) -> Option<Function<'_>> {
    if !tokens[i].is_ident("fn") {
        return None;
    }
    let name = tokens.get(i + 1)?.ident()?;
    // Generic parameters can have brackets of their own, `F: Fn(A) -> B`.
    let mut open = i + 2;
    let mut angle = 0i32;
    loop {
        match tokens.get(open)?.tok {
            Tok::Punct('<') => angle += 1,
            Tok::Punct('>') if !tokens[open - 1].is(&Tok::Punct('-')) => angle -= 1,
            Tok::Open('(') if angle == 0 => break,
            _ => {}
        }
        open += 1;
    }
    let end = group_end(tokens, open);
    let mut body = end;
    while !tokens.get(body)?.is(&Tok::Open('{')) {
        // A method of a trait without a body.
        if tokens[body].is(&Tok::Punct(';')) {
            return None;
        }
        body += 1;
    }
    let mut params = parameters(&tokens[open + 1..end - 1]);
    let has_self = params
        .first()
        .is_some_and(|param| param.iter().take(4).any(|t| t.is_ident("self")));
    if has_self {
        params.remove(0);
    }
    let public = i > 0 && {
        let words = ["const", "async", "unsafe"];
        let mut before = tokens[..i].iter().rev();
        before
            .find(|t| !t.ident().is_some_and(|word| words.contains(&word)))
            .is_some_and(|t| t.is_ident("pub"))
    };
    Some(Function {
        name,
        source,
        public,
        owner: owner(tokens, i),
        has_self,
        params: params.into_iter().map(param).collect(),
        body: body..group_end(tokens, body),
    })
}

/// `let name = |…| …;` at `i`.
fn closure(tokens: &[Token], i: usize, source: usize) -> Option<Function<'_>> {
    if !tokens[i].is_ident("let") || !tokens.get(i + 2)?.is(&Tok::Punct('=')) {
        return None;
    }
    let name = tokens.get(i + 1)?.ident()?;
    let bar = i + 3 + usize::from(tokens.get(i + 3)?.is_ident("move"));
    if !tokens.get(bar)?.is(&Tok::Punct('|')) {
        return None;
    }
    let end = bar
        + 1
        + tokens[bar + 1..]
            .iter()
            .position(|t| t.is(&Tok::Punct('|')))?;
    Some(Function {
        name,
        source,
        public: false,
        owner: Owner::Free,
        has_self: false,
        params: arguments(&tokens[bar + 1..end])
            .into_iter()
            .map(param)
            .collect(),
        body: end + 1..value_end(tokens, end + 1),
    })
}

/// The parameters of a function. Unlike arguments they have types with commas, `Map<K, V>`.
fn parameters(list: &[Token]) -> Vec<&[Token]> {
    let mut parts: Vec<&[Token]> = Vec::new();
    let mut start = 0;
    let mut end = 0;
    for part in arguments(list) {
        end += part.len();
        let count = |c| {
            list[start..end]
                .iter()
                .filter(|t| t.is(&Tok::Punct(c)))
                .count()
        };
        let arrows = list[start..end]
            .windows(2)
            .filter(|t| t[0].is(&Tok::Punct('-')) && t[1].is(&Tok::Punct('>')))
            .count();
        if count('<') + arrows == count('>') {
            parts.push(&list[start..end]);
            start = end + 1;
        }
        end += 1;
    }
    parts
}

/// Name of a parameter that is a string, or whose type is not written.
fn param(tokens: &[Token]) -> Option<&str> {
    let name = tokens.iter().find(|t| !t.is_ident("mut"))?.ident()?;
    let mut types = tokens
        .iter()
        .skip_while(|t| !t.is(&Tok::Punct(':')))
        .peekable();
    (types.peek().is_none() || types.any(|t| t.is_ident("str") || t.is_ident("String")))
        .then_some(name)
}

/// End of the value at `i`: the `,`, `;` or bracket after it.
pub fn value_end(tokens: &[Token], mut i: usize) -> usize {
    while let Some(token) = tokens.get(i) {
        match token.tok {
            Tok::Open(_) => i = group_end(tokens, i),
            Tok::Close(_) | Tok::Punct(',' | ';') => return i,
            _ => i += 1,
        }
    }
    i.min(tokens.len())
}

/// The bracket around the token `i`.
pub fn opening(tokens: &[Token], i: usize) -> Option<usize> {
    let mut depth = 0usize;
    for at in (0..i).rev() {
        match tokens[at].tok {
            Tok::Close(_) => depth += 1,
            Tok::Open(_) if depth == 0 => return Some(at),
            Tok::Open(_) => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `Name` if the field at `i` is in a value `Name { … }`, not in a definition or a pattern.
pub fn struct_value(tokens: &[Token], i: usize) -> Option<&str> {
    let open = opening(tokens, i).filter(|open| tokens[*open].is(&Tok::Open('{')))?;
    let name = tokens.get(open.checked_sub(1)?)?.ident()?;
    let next = |ahead: usize| tokens.get(group_end(tokens, open) + ahead).map(|t| &t.tok);
    let pattern = match next(0) {
        Some(Tok::Punct('=')) => next(1) != Some(&Tok::Punct('=')),
        Some(Tok::Punct('|' | ':')) => true,
        _ => false,
    };
    let defined = open >= 2 && tokens[open - 2].is_ident("struct");
    if pattern || defined || !name.starts_with(|c: char| c.is_uppercase()) {
        return None;
    }
    if name == "Self" {
        return impl_type(tokens, i);
    }
    Some(name)
}

/// The tokens before the bracket `open`, from the end of the statement before it.
fn header(tokens: &[Token], open: usize) -> &[Token] {
    let start = tokens[..open]
        .iter()
        .rposition(|t| matches!(t.tok, Tok::Punct(';') | Tok::Open('{') | Tok::Close('}')))
        .map_or(0, |at| at + 1);
    &tokens[start..open]
}

/// The type of `impl … for T` or `impl T`.
fn header_type(header: &[Token]) -> Option<&str> {
    let has = |word: &str| header.iter().any(|t| t.is_ident(word));
    // Not `fn f() -> impl Trait`.
    if !has("impl") || has("fn") {
        return None;
    }
    last_name(header.iter().take_while(|t| !t.is_ident("where")))
}

/// The type `Self` means at `i`.
pub fn impl_type(tokens: &[Token], mut i: usize) -> Option<&str> {
    while let Some(open) = opening(tokens, i) {
        let found = header_type(header(tokens, open));
        if found.is_some() && tokens[open].is(&Tok::Open('{')) {
            return found;
        }
        i = open;
    }
    None
}

/// What the function at `i` belongs to.
fn owner(tokens: &[Token], i: usize) -> Owner<'_> {
    let Some(open) = opening(tokens, i) else {
        return Owner::Free;
    };
    let header = header(tokens, open);
    if let Some(name) = header_type(header) {
        // `impl<T> Trait for T`, or `impl Trait for $name` in a macro.
        let parameter = header.iter().filter(|t| t.is_ident(name)).count() > 1;
        if parameter || header.iter().any(|t| t.is(&Tok::Punct('$'))) {
            return Owner::Any;
        }
        return Owner::Type(name);
    }
    let is_trait = header.iter().any(|t| t.is_ident("trait")) && tokens[open].is(&Tok::Open('{'));
    if is_trait {
        Owner::Any
    } else {
        Owner::Free
    }
}

/// `const NAME: &str = "value";`
pub fn constants(sources: &[Source]) -> Constants<'_> {
    let mut out = Constants::new();
    for source in sources {
        for (i, token) in source.tokens.iter().enumerate() {
            if !(token.is_ident("const") || token.is_ident("static")) {
                continue;
            }
            let Some(name) = source.tokens.get(i + 1).and_then(Token::ident) else {
                continue;
            };
            let value = source.tokens[i..]
                .iter()
                .take_while(|t| !t.is(&Tok::Punct(';')))
                .skip_while(|t| !t.is(&Tok::Punct('=')))
                .nth(1);
            if let Some(Tok::Str(value)) = value.map(|t| &t.tok) {
                out.entry(name).or_default().push((&source.path, value));
            }
        }
    }
    out
}
