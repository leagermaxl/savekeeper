//! Just enough of the Rust lexer to find string literals: comments, doc comments, character
//! literals and lifetimes never look like strings here.

/// A token; numbers count as identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    /// Contents of a string literal as written, escapes included.
    Str(String),
    Open(char),
    Close(char),
    Punct(char),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub tok: Tok,
    /// 1-based.
    pub line: usize,
}

impl Token {
    pub fn is_ident(&self, name: &str) -> bool {
        matches!(&self.tok, Tok::Ident(ident) if ident == name)
    }

    pub fn ident(&self) -> Option<&str> {
        match &self.tok {
            Tok::Ident(ident) => Some(ident),
            _ => None,
        }
    }

    /// The token as in the source.
    pub fn text(&self) -> String {
        match &self.tok {
            Tok::Ident(ident) => ident.clone(),
            Tok::Str(text) => format!("\"{text}\""),
            Tok::Open(c) | Tok::Close(c) | Tok::Punct(c) => c.to_string(),
        }
    }

    pub fn is(&self, tok: &Tok) -> bool {
        self.tok == *tok
    }
}

/// Index after the bracket that closes the one at `open`; the end if it is not closed.
pub fn group_end(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, token) in tokens.iter().enumerate().skip(open) {
        match token.tok {
            Tok::Open(_) => depth += 1,
            Tok::Close(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

pub fn lex(source: &str) -> Vec<Token> {
    let mut lexer = Lexer {
        chars: source.chars().collect(),
        at: 0,
        line: 1,
        out: Vec::new(),
    };
    lexer.run();
    lexer.out
}

struct Lexer {
    chars: Vec<char>,
    at: usize,
    line: usize,
    out: Vec<Token>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Lexer {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.at += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    fn push(&mut self, tok: Tok, line: usize) {
        self.out.push(Token { tok, line });
    }

    fn run(&mut self) {
        while let Some(c) = self.peek(0) {
            let line = self.line;
            match c {
                '/' if self.peek(1) == Some('/') => {
                    while self.peek(0).is_some_and(|c| c != '\n') {
                        self.next();
                    }
                }
                '/' if self.peek(1) == Some('*') => self.block_comment(),
                '"' => {
                    self.next();
                    let text = self.quoted('"');
                    self.push(Tok::Str(text), line);
                }
                '\'' => {
                    self.next();
                    // `'a'` and `'\n'` are characters, `'a` is a lifetime.
                    if self.peek(0) == Some('\\') || self.peek(1) == Some('\'') {
                        self.quoted('\'');
                    }
                }
                c if is_word(c) => self.word(line),
                _ => {
                    self.next();
                    match c {
                        '(' | '[' | '{' => self.push(Tok::Open(c), line),
                        ')' | ']' | '}' => self.push(Tok::Close(c), line),
                        c if c.is_whitespace() => {}
                        c => self.push(Tok::Punct(c), line),
                    }
                }
            }
        }
    }

    /// Block comments nest.
    fn block_comment(&mut self) {
        let mut depth = 0usize;
        while let Some(c) = self.next() {
            match (c, self.peek(0)) {
                ('/', Some('*')) => {
                    self.next();
                    depth += 1;
                }
                ('*', Some('/')) => {
                    self.next();
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    /// The rest of a literal, up to and without the closing `quote`.
    fn quoted(&mut self, quote: char) -> String {
        let mut text = String::new();
        while let Some(c) = self.next() {
            if c == quote {
                break;
            }
            text.push(c);
            if c == '\\' {
                text.extend(self.next());
            }
        }
        text
    }

    /// An identifier, a number, or a literal with a prefix: `r"…"`, `br#"…"#`, `b'…'`.
    fn word(&mut self, line: usize) {
        let mut word = String::new();
        while let Some(c) = self.peek(0).filter(|c| is_word(*c)) {
            word.push(c);
            self.next();
        }
        let raw = matches!(word.as_str(), "r" | "br" | "cr");
        let hashes = (0..).take_while(|i| self.peek(*i) == Some('#')).count();
        if raw && self.peek(hashes) == Some('"') {
            for _ in 0..=hashes {
                self.next();
            }
            let text = self.raw_string(hashes);
            self.push(Tok::Str(text), line);
        } else if word == "r" && hashes == 1 {
            // `r#type`: the name follows as an identifier of its own.
            self.next();
        } else if !(matches!(word.as_str(), "b" | "c") && matches!(self.peek(0), Some('"' | '\'')))
        {
            self.push(Tok::Ident(word), line);
        }
    }

    fn raw_string(&mut self, hashes: usize) -> String {
        let mut text = String::new();
        while let Some(c) = self.next() {
            if c == '"' && (0..hashes).all(|i| self.peek(i) == Some('#')) {
                for _ in 0..hashes {
                    self.next();
                }
                break;
            }
            text.push(c);
        }
        text
    }
}
