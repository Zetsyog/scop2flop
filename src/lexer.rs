//! Minimal C tokenizer used to parse statement bodies and scan declarations.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokKind {
    End,
    Ident,
    /// integer or character literal
    Int,
    /// floating-point literal
    Float,
    String,
    /// operator or punctuator
    Punct,
    /// a whole preprocessor line, from '#' (scan mode only)
    Directive,
    Error,
}

#[derive(Clone, Copy, Debug)]
pub struct Token<'a> {
    pub kind: TokKind,
    pub text: &'a [u8],
    /// Offset of the token in the lexer's input.
    pub pos: usize,
}

impl Token<'_> {
    /// Does the token have exactly the text "s"?
    pub fn is(&self, s: &str) -> bool {
        self.text == s.as_bytes()
    }

    pub fn is_punct(&self, s: &str) -> bool {
        self.kind == TokKind::Punct && self.is(s)
    }

    pub fn as_str(&self) -> String {
        String::from_utf8_lossy(self.text).into_owned()
    }
}

pub struct Lexer<'a> {
    src: &'a [u8],
    p: usize,
    /// report preprocessor lines as Directive
    directives: bool,
}

const PUNCTS: &[&str] = &[
    "<<=", ">>=", "...", "->", "++", "--", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=",
    "-=", "*=", "/=", "%=", "&=", "|=", "^=",
];

/// Single-character punctuators. The NUL byte is included, as in the C
/// version where strchr() also matches the terminator.
const PUNCT1: &[u8] = b"+-*/%<>=!~&|^?:;,.()[]{}#\0";

/// C isspace() in the C locale.
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a [u8], directives: bool) -> Self {
        Lexer {
            src,
            p: 0,
            directives,
        }
    }

    fn at(&self, i: usize) -> u8 {
        self.src.get(i).copied().unwrap_or(0)
    }

    fn at_line_start(&self, mut p: usize) -> bool {
        while p > 0 && matches!(self.src[p - 1], b' ' | b'\t') {
            p -= 1;
        }
        p == 0 || self.src[p - 1] == b'\n'
    }

    /// Skip whitespace and comments.
    fn skip_space(&mut self) {
        let end = self.src.len();
        loop {
            while self.p < end && is_space(self.src[self.p]) {
                self.p += 1;
            }
            if end - self.p >= 2 && self.src[self.p] == b'/' && self.src[self.p + 1] == b'/' {
                while self.p < end && self.src[self.p] != b'\n' {
                    self.p += 1;
                }
                continue;
            }
            if end - self.p >= 2 && self.src[self.p] == b'/' && self.src[self.p + 1] == b'*' {
                let mut q = self.p + 2;
                while q + 1 < end && !(self.src[q] == b'*' && self.src[q + 1] == b'/') {
                    q += 1;
                }
                self.p = if q + 1 < end { q + 2 } else { end };
                continue;
            }
            break;
        }
    }

    fn tok(&self, kind: TokKind, start: usize, end: usize) -> Token<'a> {
        Token {
            kind,
            text: &self.src[start..end],
            pos: start,
        }
    }

    /// Scan a numeric literal.
    fn number(&mut self) -> Token<'a> {
        let end = self.src.len();
        let s = self.p;
        let mut p = s;
        let mut is_float = false;
        let digits_exp = |p: &mut usize, is_float: &mut bool, src: &[u8]| {
            *is_float = true;
            *p += 1;
            if *p < end && matches!(src[*p], b'+' | b'-') {
                *p += 1;
            }
            while *p < end && src[*p].is_ascii_digit() {
                *p += 1;
            }
        };
        if p + 1 < end && self.src[p] == b'0' && matches!(self.src[p + 1], b'x' | b'X') {
            p += 2;
            while p < end && (self.src[p].is_ascii_hexdigit() || self.src[p] == b'.') {
                if self.src[p] == b'.' {
                    is_float = true;
                }
                p += 1;
            }
            if p < end && matches!(self.src[p], b'p' | b'P') {
                digits_exp(&mut p, &mut is_float, self.src);
            }
        } else {
            while p < end && (self.src[p].is_ascii_digit() || self.src[p] == b'.') {
                if self.src[p] == b'.' {
                    is_float = true;
                }
                p += 1;
            }
            if p < end && matches!(self.src[p], b'e' | b'E') {
                digits_exp(&mut p, &mut is_float, self.src);
            }
        }
        // Suffixes: u, l, ll, f, ... An 'f' suffix makes a float only after a
        // decimal literal with a point or exponent, which is_float already says.
        while p < end && self.src[p].is_ascii_alphanumeric() {
            p += 1;
        }
        self.p = p;
        self.tok(
            if is_float {
                TokKind::Float
            } else {
                TokKind::Int
            },
            s,
            p,
        )
    }

    fn quoted(&mut self, q: u8) -> Token<'a> {
        let end = self.src.len();
        let s = self.p;
        let mut p = s + 1;
        while p < end && self.src[p] != q {
            if self.src[p] == b'\\' && p + 1 < end {
                p += 1;
            }
            p += 1;
        }
        if p >= end {
            self.p = end;
            return self.tok(TokKind::Error, s, end);
        }
        self.p = p + 1;
        self.tok(
            if q == b'"' {
                TokKind::String
            } else {
                TokKind::Int
            },
            s,
            self.p,
        )
    }

    pub fn next_token(&mut self) -> Token<'a> {
        self.skip_space();
        let end = self.src.len();
        if self.p >= end {
            return self.tok(TokKind::End, end, end);
        }
        let s = self.p;
        let ch = self.src[s];

        if self.directives && ch == b'#' && self.at_line_start(s) {
            let mut p = s;
            while p < end && self.src[p] != b'\n' {
                if self.src[p] == b'\\' && p + 1 < end && self.src[p + 1] == b'\n' {
                    p += 1;
                }
                p += 1;
            }
            self.p = p;
            return self.tok(TokKind::Directive, s, p);
        }

        if ch.is_ascii_alphabetic() || ch == b'_' {
            let mut p = s;
            while p < end && (self.src[p].is_ascii_alphanumeric() || self.src[p] == b'_') {
                p += 1;
            }
            self.p = p;
            return self.tok(TokKind::Ident, s, p);
        }
        if ch.is_ascii_digit() || (ch == b'.' && self.at(s + 1).is_ascii_digit() && s + 1 < end) {
            return self.number();
        }
        if ch == b'"' || ch == b'\'' {
            return self.quoted(ch);
        }

        for p in PUNCTS {
            if self.src[s..].starts_with(p.as_bytes()) {
                self.p = s + p.len();
                return self.tok(TokKind::Punct, s, self.p);
            }
        }
        self.p = s + 1;
        let kind = if PUNCT1.contains(&ch) {
            TokKind::Punct
        } else {
            TokKind::Error
        };
        self.tok(kind, s, s + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<(TokKind, String)> {
        let mut lx = Lexer::new(src.as_bytes(), true);
        let mut v = Vec::new();
        loop {
            let t = lx.next_token();
            if t.kind == TokKind::End {
                return v;
            }
            v.push((t.kind, t.as_str()));
        }
    }

    #[test]
    fn numbers_and_puncts() {
        use TokKind::*;
        assert_eq!(
            kinds("x <<= 1e-5f + .5 - 0x1p-3 /* c */ ++ 'a' // x"),
            vec![
                (Ident, "x".into()),
                (Punct, "<<=".into()),
                (Float, "1e-5f".into()),
                (Punct, "+".into()),
                (Float, ".5".into()),
                (Punct, "-".into()),
                (Float, "0x1p-3".into()),
                (Punct, "++".into()),
                (Int, "'a'".into()),
            ]
        );
        assert_eq!(kinds("  #define X \\\n 1\nint")[0].0, Directive);
        assert_eq!(kinds("a # b")[1], (Punct, "#".into()));
    }
}
