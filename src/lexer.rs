#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    Fn,
    Struct,
    Type,
    Trait,
    Impl,
    Enum,
    Loop,
    Defer,
    Guard,
    Repeat,
    Bench,
    Batch,
    Cache,
    Tensor,
    Python,
    Rust,
    Java,
    Sh,
    Js,
    Pure,
    Sandbox,
    Require,
    Ensure,
    Invariant,
    With,
    Pipeline,
    Grad,
    Matrix,
    ParMap,
    Capture,
    ForeignCode(String),
    Let,
    Mut,
    Return,
    Break,
    Continue,
    If,
    Else,
    While,
    For,
    In,
    True,
    False,
    Parallel,
    Trace,
    Where,
    As,
    Public,
    Export,
    Spawn,
    Join,
    Lock,
    Timeout,
    Once,
    Transaction,
    Rollback,
    Test,
    Static,
    Mod,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Colon,
    ColonColon,
    Label(String),
    Arrow,
    FatArrow,
    DotDot,
    DotDotEq,
    Ellipsis,
    Dot,
    Plus,
    PlusPlus,
    PlusEq,
    Minus,
    MinusMinus,
    MinusEq,
    Star,
    StarEq,
    Slash,
    SlashEq,
    Percent,
    Caret,
    Question,
    QuestionDot,
    QuestionQuestion,
    Shl,
    Shr,
    Eq,
    EqEq,
    NotEq,
    Lt,
    Gt,
    Le,
    Ge,
    Amp,
    Pipe,
    PipeGt,
    AndAnd,
    OrOr,
    Bang,
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpannedToken {
    pub kind: Tok,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct LexError {
    pub message: String,
    pub span: Span,
}

pub struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    err_start: Option<usize>,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str) -> Self {
        Self {
            src: src.as_bytes(),
            pos: 0,
            err_start: None,
        }
    }
    fn peek(&self) -> u8 {
        *self.src.get(self.pos).unwrap_or(&0)
    }
    fn peek2(&self) -> u8 {
        *self.src.get(self.pos + 1).unwrap_or(&0)
    }

    fn scan_foreign_body(&mut self, lang: &str) -> Result<String, String> {
        let body_start = self.pos;
        let mut depth = 1usize;
        while self.pos < self.src.len() && depth > 0 {
            let b = self.peek();
            if b == 0 {
                return Err("E0101: NUL byte is not allowed in source".into());
            }
            if ((lang == "python"
                || lang == "sh"
                || lang == "ruby"
                || lang == "r"
                || lang == "julia")
                && b == b'#')
                || (lang == "lua" && b == b'-' && self.peek2() == b'-')
                || ((lang == "rust"
                    || lang == "java"
                    || lang == "js"
                    || lang == "ts"
                    || lang == "c"
                    || lang == "cpp"
                    || lang == "go")
                    && b == b'/'
                    && self.peek2() == b'/')
            {
                while self.pos < self.src.len() && self.peek() != b'\n' {
                    if self.peek() == 0 {
                        return Err("E0101: NUL byte is not allowed in source".into());
                    }
                    self.bump();
                }
            } else if (lang == "rust"
                || lang == "java"
                || lang == "js"
                || lang == "ts"
                || lang == "c"
                || lang == "cpp"
                || lang == "go")
                && b == b'/'
                && self.peek2() == b'*'
            {
                self.bump();
                self.bump();
                while self.pos < self.src.len() {
                    if self.peek() == 0 {
                        return Err("E0101: NUL byte is not allowed in source".into());
                    }
                    if self.peek() == b'*' && self.peek2() == b'/' {
                        self.bump();
                        self.bump();
                        break;
                    }
                    self.bump();
                }
            } else if b == b'"' {
                self.bump();
                while self.pos < self.src.len() {
                    let ch = self.peek();
                    if ch == 0 {
                        return Err("E0101: NUL byte is not allowed in source".into());
                    }
                    self.bump();
                    if ch == b'\\' && self.pos < self.src.len() {
                        if self.peek() == 0 {
                            return Err("E0101: NUL byte is not allowed in source".into());
                        }
                        self.bump();
                    } else if ch == b'"' {
                        break;
                    }
                }
            } else if (lang == "rust" || lang == "julia") && b == b'\'' {
                // Only treat `'x'` or `'\x'` as a character literal so Rust lifetimes
                // (`'a`) and Julia matrix transposes (`A'`) do not swallow the closing `}`.
                let is_char_lit = (self.pos + 2 < self.src.len()
                    && self.src[self.pos + 1] != b'\\'
                    && self.src[self.pos + 2] == b'\'')
                    || (self.pos + 3 < self.src.len()
                        && self.src[self.pos + 1] == b'\\'
                        && self.src[self.pos + 3] == b'\'');
                if is_char_lit {
                    let step = if self.src[self.pos + 1] == b'\\' {
                        4
                    } else {
                        3
                    };
                    for _ in 0..step {
                        if self.peek() == 0 {
                            return Err("E0101: NUL byte is not allowed in source".into());
                        }
                        self.bump();
                    }
                } else {
                    self.bump();
                }
            } else if (lang == "python"
                || lang == "sh"
                || lang == "js"
                || lang == "ts"
                || lang == "ruby"
                || lang == "lua"
                || lang == "r"
                || lang == "c"
                || lang == "cpp"
                || lang == "go"
                || lang == "java")
                && b == b'\''
            {
                self.bump();
                while self.pos < self.src.len() {
                    let ch = self.peek();
                    if ch == 0 {
                        return Err("E0101: NUL byte is not allowed in source".into());
                    }
                    self.bump();
                    if lang != "sh" && ch == b'\\' && self.pos < self.src.len() {
                        if self.peek() == 0 {
                            return Err("E0101: NUL byte is not allowed in source".into());
                        }
                        self.bump();
                    } else if ch == b'\'' {
                        break;
                    }
                }
            } else if b == b'{' {
                depth += 1;
                self.bump();
            } else if b == b'}' {
                depth -= 1;
                self.bump();
            } else {
                self.bump();
            }
        }
        if depth > 0 {
            self.err_start = Some(body_start.saturating_sub(1));
            return Err(format!("E0101: unterminated `{} {{ ... }}` block", lang));
        }
        let raw = std::str::from_utf8(&self.src[body_start..self.pos - 1])
            .map_err(|_| "E0101: invalid UTF-8 in foreign block".to_string())?;
        Ok(Self::dedent_foreign_code(raw))
    }

    fn dedent_foreign_code(raw: &str) -> String {
        let mut lines: Vec<&str> = raw.lines().map(|l| l.trim_end_matches('\r')).collect();
        while lines.first().is_some_and(|l| l.trim().is_empty()) {
            lines.remove(0);
        }
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        if lines.is_empty() {
            return String::new();
        }
        if lines.len() == 1 {
            return lines[0].trim().to_string();
        }
        let min_indent = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.bytes().take_while(|&b| b == b' ').count())
            .min()
            .unwrap_or(0);
        lines
            .into_iter()
            .map(|l| {
                if l.trim().is_empty() {
                    ""
                } else if l.len() >= min_indent {
                    &l[min_indent..]
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn bump(&mut self) -> u8 {
        let c = self.peek();
        if self.pos < self.src.len() {
            self.pos += 1;
        }
        c
    }

    pub fn tokenize(&mut self) -> Result<Vec<Tok>, String> {
        self.tokenize_inner()
            .map(|tokens| tokens.into_iter().map(|token| token.kind).collect())
    }

    pub fn tokenize_spanned(&mut self) -> Result<Vec<SpannedToken>, LexError> {
        self.tokenize_inner().map_err(|message| {
            let start = self.err_start.unwrap_or_else(|| self.pos.saturating_sub(1));
            let end = self.pos.max(start);
            LexError {
                message,
                span: Span { start, end },
            }
        })
    }

    fn tokenize_inner(&mut self) -> Result<Vec<SpannedToken>, String> {
        let mut out = Vec::new();
        loop {
            while self.peek().is_ascii_whitespace() {
                self.bump();
            }
            if self.peek() == b'/' && self.peek2() == b'/' {
                while self.peek() != b'\n' && self.peek() != 0 {
                    self.bump();
                }
                continue;
            }
            if self.peek() == b'/' && self.peek2() == b'*' {
                let comment_start = self.pos;
                self.bump();
                self.bump();
                let mut closed = false;
                while self.pos < self.src.len() {
                    if self.peek() == b'*' && self.peek2() == b'/' {
                        self.bump();
                        self.bump();
                        closed = true;
                        break;
                    }
                    self.bump();
                }
                if !closed {
                    self.err_start = Some(comment_start);
                    return Err("E0101: unterminated block comment".into());
                }
                continue;
            }
            let c = self.peek();
            if self.pos >= self.src.len() {
                out.push(SpannedToken {
                    kind: Tok::Eof,
                    span: Span {
                        start: self.pos,
                        end: self.pos,
                    },
                });
                break;
            }
            let token_start = self.pos;
            if c == 0 {
                return Err("E0101: NUL byte is not allowed in source".into());
            }

            if c.is_ascii_alphabetic() || c == b'_' {
                let start = self.pos;
                while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
                    self.bump();
                }
                let s = std::str::from_utf8(&self.src[start..self.pos])
                    .unwrap()
                    .to_string();
                let kind = match s.as_str() {
                    "fn" => Tok::Fn,
                    "struct" => Tok::Struct,
                    "type" => Tok::Type,
                    "trait" => Tok::Trait,
                    "impl" => Tok::Impl,
                    "enum" => Tok::Enum,
                    "loop" => Tok::Loop,
                    "defer" => Tok::Defer,
                    "guard" => Tok::Guard,
                    "repeat" => Tok::Repeat,
                    "bench" => Tok::Bench,
                    "batch" => Tok::Batch,
                    "cache" => Tok::Cache,
                    "tensor" => Tok::Tensor,
                    "python" => Tok::Python,
                    "rust" => Tok::Rust,
                    "java" => Tok::Java,
                    "sh" => Tok::Sh,
                    "js" => Tok::Js,
                    "pure" => Tok::Pure,
                    "sandbox" => Tok::Sandbox,
                    "require" => Tok::Require,
                    "ensure" => Tok::Ensure,
                    "invariant" => Tok::Invariant,
                    "with" => Tok::With,
                    "pipeline" => Tok::Pipeline,
                    "grad" => Tok::Grad,
                    "matrix" => Tok::Matrix,
                    "par_map" => Tok::ParMap,
                    "capture" => Tok::Capture,
                    "let" => Tok::Let,
                    "mut" => Tok::Mut,
                    "return" => Tok::Return,
                    "break" => Tok::Break,
                    "continue" => Tok::Continue,
                    "if" => Tok::If,
                    "else" => Tok::Else,
                    "while" => Tok::While,
                    "for" => Tok::For,
                    "in" => Tok::In,
                    "true" => Tok::True,
                    "false" => Tok::False,
                    "parallel" => Tok::Parallel,
                    "trace" => Tok::Trace,
                    "where" => Tok::Where,
                    "as" => Tok::As,
                    "pub" => Tok::Public,
                    "export" => Tok::Export,
                    "spawn" => Tok::Spawn,
                    "join" => Tok::Join,
                    "lock" => Tok::Lock,
                    "timeout" => Tok::Timeout,
                    "once" => Tok::Once,
                    "transaction" => Tok::Transaction,
                    "rollback" => Tok::Rollback,
                    "test" => Tok::Test,
                    "static" => Tok::Static,
                    "mod" => Tok::Mod,
                    _ => Tok::Ident(s),
                };
                let foreign_lang = match &kind {
                    Tok::Python => Some("python"),
                    Tok::Rust => Some("rust"),
                    Tok::Java => Some("java"),
                    Tok::Sh => Some("sh"),
                    Tok::Js => Some("js"),
                    Tok::Ident(id) => match id.as_str() {
                        "c" => Some("c"),
                        "cpp" => Some("cpp"),
                        "go" => Some("go"),
                        "ts" => Some("ts"),
                        "ruby" => Some("ruby"),
                        "lua" => Some("lua"),
                        "r" => Some("r"),
                        "julia" => Some("julia"),
                        _ => None,
                    },
                    _ => None,
                };
                let is_contextual_ident = matches!(kind, Tok::Ident(_));
                out.push(SpannedToken {
                    kind,
                    span: Span {
                        start: token_start,
                        end: self.pos,
                    },
                });
                let prev_allows_contextual = out.len() < 2
                    || matches!(
                        out[out.len() - 2].kind,
                        Tok::Semi | Tok::LBrace | Tok::RBrace | Tok::Capture
                    );
                if let Some(flang) = foreign_lang {
                    if is_contextual_ident && !prev_allows_contextual {
                        continue;
                    }
                    let save = self.pos;
                    while matches!(self.peek(), b' ' | b'\t' | b'\r' | b'\n') {
                        self.bump();
                    }
                    let mut scan = self.pos;
                    // Optional `(args...)`
                    if scan < self.src.len() && self.src[scan] == b'(' {
                        let mut pdepth = 0usize;
                        let mut in_str = false;
                        while scan < self.src.len() {
                            let b = self.src[scan];
                            if in_str {
                                if b == b'\\' {
                                    scan += 2;
                                    continue;
                                }
                                if b == b'"' {
                                    in_str = false;
                                }
                            } else if b == b'"' {
                                in_str = true;
                            } else if b == b'(' {
                                pdepth += 1;
                            } else if b == b')' {
                                pdepth -= 1;
                                if pdepth == 0 {
                                    scan += 1;
                                    break;
                                }
                            }
                            scan += 1;
                        }
                        if pdepth != 0 {
                            scan = self.pos;
                        }
                    }
                    // Scan optional `timeout <expr> [ms]` and optional `-> <Ty>` before `{`
                    let mut hdr_end = scan;
                    let mut found_brace = false;
                    let mut has_timeout_or_arrow = false;
                    loop {
                        while hdr_end < self.src.len()
                            && matches!(self.src[hdr_end], b' ' | b'\t' | b'\r' | b'\n')
                        {
                            hdr_end += 1;
                        }
                        if hdr_end >= self.src.len() {
                            break;
                        }
                        if self.src[hdr_end] == b'{' {
                            found_brace = true;
                            break;
                        }
                        if !has_timeout_or_arrow && self.src[hdr_end..].starts_with(b"timeout") {
                            let after_kw = hdr_end + 7;
                            if after_kw < self.src.len()
                                && matches!(self.src[after_kw], b' ' | b'\t' | b'\r' | b'\n')
                            {
                                has_timeout_or_arrow = true;
                                hdr_end = after_kw;
                                // Advance until `->` or `{`
                                while hdr_end < self.src.len()
                                    && self.src[hdr_end] != b'{'
                                    && !self.src[hdr_end..].starts_with(b"->")
                                    && self.src[hdr_end] != b';'
                                    && self.src[hdr_end] != b'\n'
                                {
                                    hdr_end += 1;
                                }
                                continue;
                            }
                        }
                        if self.src[hdr_end..].starts_with(b"->") {
                            has_timeout_or_arrow = true;
                            hdr_end += 2;
                            while hdr_end < self.src.len()
                                && self.src[hdr_end] != b'{'
                                && self.src[hdr_end] != b';'
                                && self.src[hdr_end] != b'\n'
                            {
                                hdr_end += 1;
                            }
                            continue;
                        }
                        break;
                    }
                    if found_brace {
                        let header_slice = std::str::from_utf8(&self.src[self.pos..hdr_end])
                            .map_err(|_| "E0101: invalid UTF-8 in foreign block header")?;
                        if !header_slice.trim().is_empty() {
                            let mut sub_lexer = Lexer::new(header_slice);
                            let sub_toks = sub_lexer.tokenize_inner()?;
                            for mut st in sub_toks {
                                if st.kind == Tok::Eof {
                                    continue;
                                }
                                st.span.start += self.pos;
                                st.span.end += self.pos;
                                out.push(st);
                            }
                        }
                        self.pos = hdr_end;
                        let lbrace_pos = self.pos;
                        self.bump();
                        out.push(SpannedToken {
                            kind: Tok::LBrace,
                            span: Span {
                                start: lbrace_pos,
                                end: self.pos,
                            },
                        });
                        let body_start = self.pos;
                        let code = self.scan_foreign_body(flang)?;
                        let rbrace_pos = self.pos - 1;
                        out.push(SpannedToken {
                            kind: Tok::ForeignCode(code),
                            span: Span {
                                start: body_start,
                                end: rbrace_pos,
                            },
                        });
                        out.push(SpannedToken {
                            kind: Tok::RBrace,
                            span: Span {
                                start: rbrace_pos,
                                end: self.pos,
                            },
                        });
                    } else {
                        self.pos = save;
                    }
                }
                continue;
            }

            if c.is_ascii_digit() {
                if c == b'0' && matches!(self.peek2(), b'x' | b'X' | b'b' | b'B') {
                    self.bump();
                    let base_ch = self.bump();
                    let radix = if matches!(base_ch, b'x' | b'X') {
                        16
                    } else {
                        2
                    };
                    let mut digits = String::new();
                    while (if radix == 16 {
                        self.peek().is_ascii_hexdigit()
                    } else {
                        matches!(self.peek(), b'0' | b'1')
                    }) || self.peek() == b'_'
                    {
                        let d = self.bump();
                        if d != b'_' {
                            digits.push(d as char);
                        }
                    }
                    if digits.is_empty() {
                        return Err("E0102: malformed integer literal: expected digits".into());
                    }
                    let n = u64::from_str_radix(&digits, radix)
                        .map_err(|e| format!("E0102: bad int: {}", e))?
                        as i64;
                    out.push(SpannedToken {
                        kind: Tok::Int(n),
                        span: Span {
                            start: token_start,
                            end: self.pos,
                        },
                    });
                    continue;
                }
                let start = self.pos;
                while self.peek().is_ascii_digit() || self.peek() == b'_' {
                    self.bump();
                }

                let mut is_float = false;

                // Decimal fraction; preserve `1..10` as a range.
                if self.peek() == b'.' && self.peek2().is_ascii_digit() {
                    is_float = true;
                    self.bump();
                    while self.peek().is_ascii_digit() || self.peek() == b'_' {
                        self.bump();
                    }
                }

                // Scientific notation: 1e3, 1E-3, 2.5e+8.
                if matches!(self.peek(), b'e' | b'E') {
                    is_float = true;
                    self.bump();
                    if matches!(self.peek(), b'+' | b'-') {
                        self.bump();
                    }
                    if !self.peek().is_ascii_digit() {
                        return Err("E0102: malformed exponent: expected a digit".into());
                    }
                    while self.peek().is_ascii_digit() || self.peek() == b'_' {
                        self.bump();
                    }
                }

                let clean: String = std::str::from_utf8(&self.src[start..self.pos])
                    .unwrap()
                    .chars()
                    .filter(|&ch| ch != '_')
                    .collect();

                if is_float {
                    let f: f64 = clean
                        .parse()
                        .map_err(|e| format!("E0102: bad float: {}", e))?;
                    out.push(SpannedToken {
                        kind: Tok::Float(f),
                        span: Span {
                            start: token_start,
                            end: self.pos,
                        },
                    });
                    continue;
                }

                let n: i64 = clean
                    .parse()
                    .map_err(|e| format!("E0102: bad int: {}", e))?;
                out.push(SpannedToken {
                    kind: Tok::Int(n),
                    span: Span {
                        start: token_start,
                        end: self.pos,
                    },
                });
                continue;
            }

            if c == b'"' {
                self.bump();
                let mut s = String::new();
                loop {
                    if self.pos >= self.src.len() {
                        self.err_start = Some(token_start);
                        return Err("E0101: unterminated string".into());
                    }
                    let ch = self.bump();
                    if ch == 0 {
                        return Err(
                            "E0101: NUL byte is not allowed in source; use the \\0 escape".into(),
                        );
                    }
                    if ch == b'"' {
                        break;
                    }
                    if ch == b'\\' {
                        if self.pos >= self.src.len() {
                            self.err_start = Some(token_start);
                            return Err("E0101: unterminated escape sequence".into());
                        }
                        let e = self.bump();
                        s.push(match e {
                            b'n' => '\n',
                            b't' => '\t',
                            b'r' => '\r',
                            b'0' => '\0',
                            b'\\' => '\\',
                            b'"' => '"',
                            _ => return Err(format!("E0102: bad escape \\{}", e as char)),
                        });
                    } else {
                        // bump() has consumed the first byte; decode from the start of the character.
                        let start = self.pos - 1;
                        let rest = std::str::from_utf8(&self.src[start..])
                            .map_err(|e| format!("E0102: invalid UTF-8 in string: {}", e))?;
                        let unicode_ch = rest
                            .chars()
                            .next()
                            .ok_or_else(|| "unterminated string".to_string())?;
                        self.pos = start + unicode_ch.len_utf8();
                        s.push(unicode_ch);
                    }
                }
                out.push(SpannedToken {
                    kind: Tok::Str(s),
                    span: Span {
                        start: token_start,
                        end: self.pos,
                    },
                });
                continue;
            }

            self.bump();
            let t = match c {
                b'(' => Tok::LParen,
                b')' => Tok::RParen,
                b'{' => Tok::LBrace,
                b'}' => Tok::RBrace,
                b'[' => Tok::LBracket,
                b']' => Tok::RBracket,
                b',' => Tok::Comma,
                b';' => Tok::Semi,
                b':' => {
                    if self.peek() == b':' {
                        self.bump();
                        Tok::ColonColon
                    } else {
                        Tok::Colon
                    }
                }
                b'\'' => {
                    if !(self.peek().is_ascii_alphabetic() || self.peek() == b'_') {
                        return Err("E0102: expected label identifier after `'`".into());
                    }
                    let start = self.pos;
                    while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
                        self.bump();
                    }
                    let label = std::str::from_utf8(&self.src[start..self.pos])
                        .unwrap()
                        .to_string();
                    Tok::Label(label)
                }
                b'+' => {
                    if self.peek() == b'+' {
                        self.bump();
                        Tok::PlusPlus
                    } else if self.peek() == b'=' {
                        self.bump();
                        Tok::PlusEq
                    } else {
                        Tok::Plus
                    }
                }
                b'*' => {
                    if self.peek() == b'=' {
                        self.bump();
                        Tok::StarEq
                    } else {
                        Tok::Star
                    }
                }
                b'/' => {
                    if self.peek() == b'=' {
                        self.bump();
                        Tok::SlashEq
                    } else {
                        Tok::Slash
                    }
                }
                b'%' => Tok::Percent,
                b'^' => Tok::Caret,
                b'?' => {
                    if self.peek() == b'.' {
                        self.bump();
                        Tok::QuestionDot
                    } else if self.peek() == b'?' {
                        self.bump();
                        Tok::QuestionQuestion
                    } else {
                        Tok::Question
                    }
                }
                b'&' => {
                    if self.peek() == b'&' {
                        self.bump();
                        Tok::AndAnd
                    } else {
                        Tok::Amp
                    }
                }
                b'|' => {
                    if self.peek() == b'|' {
                        self.bump();
                        Tok::OrOr
                    } else if self.peek() == b'>' {
                        self.bump();
                        Tok::PipeGt
                    } else {
                        Tok::Pipe
                    }
                }
                b'!' => {
                    if self.peek() == b'=' {
                        self.bump();
                        Tok::NotEq
                    } else {
                        Tok::Bang
                    }
                }
                b'-' => {
                    if self.peek() == b'>' {
                        self.bump();
                        Tok::Arrow
                    } else if self.peek() == b'-' {
                        self.bump();
                        Tok::MinusMinus
                    } else if self.peek() == b'=' {
                        self.bump();
                        Tok::MinusEq
                    } else {
                        Tok::Minus
                    }
                }
                b'=' => {
                    if self.peek() == b'=' {
                        self.bump();
                        Tok::EqEq
                    } else if self.peek() == b'>' {
                        self.bump();
                        Tok::FatArrow
                    } else {
                        Tok::Eq
                    }
                }
                b'<' => {
                    if self.peek() == b'=' {
                        self.bump();
                        Tok::Le
                    } else if self.peek() == b'<' {
                        self.bump();
                        Tok::Shl
                    } else {
                        Tok::Lt
                    }
                }
                b'>' => {
                    if self.peek() == b'=' {
                        self.bump();
                        Tok::Ge
                    } else if self.peek() == b'>' {
                        self.bump();
                        Tok::Shr
                    } else {
                        Tok::Gt
                    }
                }
                b'.' => {
                    if self.peek() == b'.' {
                        self.bump();
                        if self.peek() == b'.' {
                            self.bump();
                            Tok::Ellipsis
                        } else if self.peek() == b'=' {
                            self.bump();
                            Tok::DotDotEq
                        } else {
                            Tok::DotDot
                        }
                    } else {
                        Tok::Dot
                    }
                }
                _ => return Err(format!("E0102: unexpected char '{}'", c as char)),
            };
            out.push(SpannedToken {
                kind: t,
                span: Span {
                    start: token_start,
                    end: self.pos,
                },
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod comment_tests {
    use super::*;

    #[test]
    fn line_and_block_comments_are_ignored() {
        let source = r#"
            // line comment
            fn main() -> void {
                /* block
                   comment */
                let value: i64 = 42; // trailing comment
            }
        "#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        assert!(tokens.contains(&Tok::Fn));
        assert!(tokens.contains(&Tok::Let));
        assert!(tokens.contains(&Tok::Int(42)));
        assert!(!tokens
            .iter()
            .any(|t| matches!(t, Tok::Ident(s) if s == "comment")));
    }

    #[test]
    fn unterminated_block_comment_is_rejected() {
        let result = Lexer::new("fn main() -> void { /* missing end").tokenize();
        assert!(result.unwrap_err().contains("unterminated block comment"));
    }

    #[test]
    fn comment_markers_inside_strings_are_not_comments() {
        let tokens = Lexer::new(r#"fn main() -> void { let s: str = "/* text */"; }"#)
            .tokenize()
            .unwrap();
        assert!(tokens
            .iter()
            .any(|t| matches!(t, Tok::Str(s) if s == "/* text */")));
    }
}

#[cfg(test)]
mod syntax_keyword_tests {
    use super::*;

    #[test]
    fn pub_is_keyword_and_old_visibility_words_are_identifiers() {
        let tokens = Lexer::new("pub fn visible() {} public private")
            .tokenize()
            .unwrap();
        assert!(tokens.contains(&Tok::Public));
        assert!(tokens.contains(&Tok::Ident("public".into())));
        assert!(tokens.contains(&Tok::Ident("private".into())));
    }

    #[test]
    fn custom_language_keywords_are_reserved_tokens() {
        let tokens = Lexer::new("pulse shard fuse seal trace where as async await")
            .tokenize()
            .unwrap();
        for keyword in [Tok::Trace, Tok::Where, Tok::As] {
            assert!(tokens.contains(&keyword), "missing token: {keyword:?}");
        }
    }
}

#[cfg(test)]
mod scientific_notation_tests {
    use super::*;

    #[test]
    fn scientific_notation_is_tokenized_as_float() {
        let tokens = Lexer::new("1e3 1E-3 2.5e+8").tokenize().unwrap();
        assert!(tokens.contains(&Tok::Float(1000.0)));
        assert!(tokens.contains(&Tok::Float(0.001)));
        assert!(tokens.contains(&Tok::Float(250_000_000.0)));
    }

    #[test]
    fn incomplete_exponents_are_rejected() {
        for source in ["1e", "1e+", "2.5E-"] {
            assert!(
                Lexer::new(source).tokenize().is_err(),
                "accepted malformed literal: {source}"
            );
        }
    }

    #[test]
    fn range_operator_is_not_consumed_as_decimal_point() {
        let tokens = Lexer::new("1..10").tokenize().unwrap();
        assert!(tokens.contains(&Tok::Int(1)));
        assert!(tokens.contains(&Tok::Int(10)));
        assert!(tokens.iter().any(|t| matches!(t, Tok::DotDot)));
    }
}
