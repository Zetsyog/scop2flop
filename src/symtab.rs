//! Name -> type table, filled from a light scan of the declarations in a C
//! source file. Clan only provides the text of statements, so this is how the
//! Clan frontend tells integer variables from floating-point ones.

use std::collections::HashMap;

use crate::ast::Type;
use crate::lexer::{Lexer, TokKind, Token};

#[derive(Clone, Copy)]
struct Entry {
    ty: Type,
    forced: bool,
}

#[derive(Default)]
pub struct Symtab {
    vars: HashMap<Vec<u8>, Entry>,
    /// typedef / macro type aliases
    types: HashMap<Vec<u8>, Type>,
}

const INT_KEYWORDS: &[&str] = &[
    "char",
    "short",
    "int",
    "long",
    "signed",
    "unsigned",
    "_Bool",
    "bool",
    "size_t",
    "ssize_t",
    "ptrdiff_t",
    "intptr_t",
    "uintptr_t",
    "intmax_t",
    "uintmax_t",
];

const FLOAT_KEYWORDS: &[&str] = &[
    "float",
    "double",
    "_Float16",
    "_Float32",
    "_Float64",
    "_Float128",
    "__float128",
];

/// Qualifiers and storage classes that may appear among type specifiers.
const QUALIFIERS: &[&str] = &[
    "const",
    "volatile",
    "static",
    "extern",
    "register",
    "restrict",
    "__restrict",
    "__restrict__",
    "inline",
    "auto",
    "_Complex",
];

fn in_list(list: &[&str], s: &[u8]) -> bool {
    list.iter().any(|w| w.as_bytes() == s)
}

/// intN_t / uintN_t
fn is_stdint(s: &[u8]) -> bool {
    let s = s.strip_prefix(b"u").unwrap_or(s);
    let Some(rest) = s.strip_prefix(b"int") else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(b"_t") else {
        return false;
    };
    !digits.is_empty() && digits.iter().all(u8::is_ascii_digit)
}

fn is_qualifier(t: &Token) -> bool {
    t.kind == TokKind::Ident && in_list(QUALIFIERS, t.text)
}

impl Symtab {
    pub fn new() -> Self {
        Self::default()
    }

    /// Declare variable "name" with type "ty". A name declared both as an
    /// integer and as a floating-point variable is treated as floating-point.
    pub fn declare(&mut self, name: &[u8], ty: Type) {
        match self.vars.get_mut(name) {
            None => {
                self.vars.insert(name.to_vec(), Entry { ty, forced: false });
            }
            Some(e) => {
                if !e.forced && ty == Type::Float {
                    e.ty = Type::Float;
                }
            }
        }
    }

    /// Force the type of "name", overriding declarations.
    pub fn set(&mut self, name: &str, ty: Type) {
        self.vars
            .insert(name.as_bytes().to_vec(), Entry { ty, forced: true });
    }

    /// The type of "name" if it is a known variable.
    pub fn lookup(&self, name: &[u8]) -> Option<Type> {
        self.vars.get(name).map(|e| e.ty)
    }

    /// The type named by "name" if it is a type name (keyword, typedef or
    /// object-like macro expanding to a type).
    pub fn type_name(&self, name: &[u8]) -> Option<Type> {
        if in_list(FLOAT_KEYWORDS, name) {
            return Some(Type::Float);
        }
        if in_list(INT_KEYWORDS, name) || is_stdint(name) {
            return Some(Type::Int);
        }
        self.types.get(name).copied()
    }

    fn add_alias(&mut self, name: &[u8], ty: Type) {
        self.types.insert(name.to_vec(), ty);
    }

    /// Scan "src" for declarations ("double A[N][N], x;", "int i;", function
    /// parameters, typedefs and "#define DATA_TYPE double").
    pub fn scan(&mut self, src: &[u8]) {
        let mut s = Stream::new(src, true);
        while s.cur.kind != TokKind::End {
            if s.cur.kind == TokKind::Directive {
                let d = s.cur;
                self.directive(d.text);
                s.advance();
                continue;
            }
            let mut is_typedef = false;
            if s.cur.kind == TokKind::Ident && s.cur.is("typedef") {
                is_typedef = true;
                s.advance();
            }
            if s.cur.kind == TokKind::Ident {
                if let Some(ty) = self.specifiers(&mut s) {
                    self.declarators(&mut s, ty, is_typedef);
                    continue;
                }
            }
            if !is_typedef {
                s.advance();
            }
        }
    }

    /// Parse a type specifier sequence starting at the current token. Returns
    /// the resulting type if at least one type word was found.
    fn specifiers(&self, s: &mut Stream) -> Option<Type> {
        let mut found = false;
        let mut ty = Type::Int;
        while s.cur.kind == TokKind::Ident {
            if is_qualifier(&s.cur) {
                s.advance();
            } else if let Some(t) = self.type_name(s.cur.text) {
                if t == Type::Float {
                    ty = Type::Float;
                }
                found = true;
                s.advance();
            } else {
                break;
            }
        }
        found.then_some(ty)
    }

    /// "#define NAME double" makes NAME a type alias.
    fn directive(&mut self, d: &[u8]) {
        let body = &d[1..];
        let mut s = Stream::new(body, false);
        if !s.cur.is("define") {
            return;
        }
        s.advance();
        if s.cur.kind != TokKind::Ident {
            return;
        }
        let name = s.cur;
        // Function-like macros have '(' right after the name.
        if body.get(name.pos + name.text.len()) == Some(&b'(') {
            return;
        }
        s.advance();
        let Some(ty) = self.specifiers(&mut s) else {
            return;
        };
        if s.cur.kind == TokKind::End {
            self.add_alias(name.text, ty);
        }
    }

    /// Declarators after a specifier sequence: "*p, A[N][M] = {0}, x".
    fn declarators(&mut self, s: &mut Stream, ty: Type, is_typedef: bool) {
        loop {
            while s.cur.is_punct("*") || is_qualifier(&s.cur) {
                s.advance();
            }
            if s.cur.kind != TokKind::Ident {
                return;
            }
            let name = s.cur;
            s.advance();
            if s.cur.is_punct("(") {
                // function declaration or definition
                return;
            }
            if is_typedef {
                self.add_alias(name.text, ty);
            } else {
                self.declare(name.text, ty);
            }
            s.skip_to_separator();
            if !s.cur.is_punct(",") {
                return;
            }
            s.advance();
            // In a parameter list the next item starts with its own type.
            if s.cur.kind == TokKind::Ident
                && (self.type_name(s.cur.text).is_some() || is_qualifier(&s.cur))
            {
                return;
            }
        }
    }
}

/// Token stream with the current token.
struct Stream<'a> {
    lx: Lexer<'a>,
    cur: Token<'a>,
}

impl<'a> Stream<'a> {
    fn new(src: &'a [u8], directives: bool) -> Self {
        let mut lx = Lexer::new(src, directives);
        let cur = lx.next_token();
        Stream { lx, cur }
    }

    fn advance(&mut self) {
        self.cur = self.lx.next_token();
    }

    /// Skip an initializer or array dimensions up to the next ',' ';' or
    /// closing delimiter at nesting depth 0.
    fn skip_to_separator(&mut self) {
        let mut depth = 0;
        while self.cur.kind != TokKind::End {
            if self.cur.kind == TokKind::Punct && self.cur.text.len() == 1 {
                match self.cur.text[0] {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' => {
                        if depth == 0 {
                            return;
                        }
                        depth -= 1;
                    }
                    b',' | b';' if depth == 0 => return,
                    _ => {}
                }
            }
            self.advance();
        }
    }
}
