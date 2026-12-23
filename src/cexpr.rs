//! Parser for the C expression statements that Clan stores as text.

use crate::ast::{Kind, Node, Opcode, Type};
use crate::lexer::{Lexer, TokKind, Token};
use crate::symtab::Symtab;

const PREC_COMMA: u8 = 1;
const PREC_ASSIGN: u8 = 2;
const PREC_COND: u8 = 3;
const PREC_LOR: u8 = 4;
const PREC_LAND: u8 = 5;
const PREC_BOR: u8 = 6;
const PREC_BXOR: u8 = 7;
const PREC_BAND: u8 = 8;
const PREC_EQ: u8 = 9;
const PREC_REL: u8 = 10;
const PREC_SHIFT: u8 = 11;
const PREC_ADD: u8 = 12;
const PREC_MUL: u8 = 13;

struct BinOp {
    tok: &'static str,
    prec: u8,
    op: Opcode,
    assign: bool,
}

const fn b(tok: &'static str, prec: u8, op: Opcode, assign: bool) -> BinOp {
    BinOp {
        tok,
        prec,
        op,
        assign,
    }
}

const BINOPS: &[BinOp] = &[
    b(",", PREC_COMMA, Opcode::Assign, false),
    b("=", PREC_ASSIGN, Opcode::Assign, true),
    b("+=", PREC_ASSIGN, Opcode::Add, true),
    b("-=", PREC_ASSIGN, Opcode::Sub, true),
    b("*=", PREC_ASSIGN, Opcode::Mul, true),
    b("/=", PREC_ASSIGN, Opcode::Div, true),
    b("%=", PREC_ASSIGN, Opcode::Mod, true),
    b("&=", PREC_ASSIGN, Opcode::Bit, true),
    b("|=", PREC_ASSIGN, Opcode::Bit, true),
    b("^=", PREC_ASSIGN, Opcode::Bit, true),
    b("<<=", PREC_ASSIGN, Opcode::Bit, true),
    b(">>=", PREC_ASSIGN, Opcode::Bit, true),
    b("?", PREC_COND, Opcode::Assign, false),
    b("||", PREC_LOR, Opcode::Logic, false),
    b("&&", PREC_LAND, Opcode::Logic, false),
    b("|", PREC_BOR, Opcode::Bit, false),
    b("^", PREC_BXOR, Opcode::Bit, false),
    b("&", PREC_BAND, Opcode::Bit, false),
    b("==", PREC_EQ, Opcode::Cmp, false),
    b("!=", PREC_EQ, Opcode::Cmp, false),
    b("<", PREC_REL, Opcode::Cmp, false),
    b(">", PREC_REL, Opcode::Cmp, false),
    b("<=", PREC_REL, Opcode::Cmp, false),
    b(">=", PREC_REL, Opcode::Cmp, false),
    b("<<", PREC_SHIFT, Opcode::Bit, false),
    b(">>", PREC_SHIFT, Opcode::Bit, false),
    b("+", PREC_ADD, Opcode::Add, false),
    b("-", PREC_ADD, Opcode::Sub, false),
    b("*", PREC_MUL, Opcode::Mul, false),
    b("/", PREC_MUL, Opcode::Div, false),
    b("%", PREC_MUL, Opcode::Mod, false),
];

const UNOPS: &[(&str, Opcode)] = &[
    ("-", Opcode::Neg),
    ("+", Opcode::Plus),
    ("!", Opcode::Not),
    ("~", Opcode::Not),
    ("*", Opcode::Deref),
    ("&", Opcode::Addr),
];

fn find_binop(t: &Token) -> Option<&'static BinOp> {
    if t.kind != TokKind::Punct {
        return None;
    }
    BINOPS.iter().find(|b| t.is(b.tok))
}

type PResult<T> = Result<T, String>;

struct Parser<'a> {
    lx: Lexer<'a>,
    cur: Token<'a>,
    /// one token of lookahead beyond cur
    next: Token<'a>,
    st: &'a Symtab,
}

impl<'a> Parser<'a> {
    fn advance(&mut self) {
        self.cur = self.next;
        self.next = self.lx.next_token();
    }

    fn error_at<T>(&self, what: &str) -> PResult<T> {
        if self.cur.kind == TokKind::End {
            Err(format!("{what} at end of statement"))
        } else {
            Err(format!("{what} at '{}'", self.cur.as_str()))
        }
    }

    fn expect(&mut self, s: &str) -> PResult<()> {
        if !self.cur.is_punct(s) {
            return self.error_at(&format!("expected '{s}'"));
        }
        self.advance();
        Ok(())
    }

    fn var_type(&self, name: &[u8]) -> Type {
        self.st.lookup(name).unwrap_or(Type::Float)
    }

    fn type_word(&self, t: &Token) -> Option<Type> {
        const QUALS: &[&str] = &["const", "volatile", "signed", "unsigned", "struct"];
        if t.kind != TokKind::Ident {
            return None;
        }
        if QUALS.iter().any(|q| t.is(q)) {
            return Some(Type::Int);
        }
        self.st.type_name(t.text)
    }

    fn primary(&mut self) -> PResult<Node> {
        let t = self.cur;
        match t.kind {
            TokKind::Ident => {
                self.advance();
                if t.is("sizeof") {
                    // sizeof is a compile-time integer constant: parse and
                    // drop the operand.
                    if self.cur.is_punct("(") && self.type_word(&self.next).is_some() {
                        let mut depth = 0;
                        loop {
                            if self.cur.is_punct("(") {
                                depth += 1;
                            } else if self.cur.is_punct(")") {
                                depth -= 1;
                            }
                            if self.cur.kind == TokKind::End {
                                return self.error_at("unterminated sizeof");
                            }
                            self.advance();
                            if depth <= 0 {
                                break;
                            }
                        }
                        return Ok(Node::lit(Type::Int));
                    }
                    self.unary()?;
                    return Ok(Node::lit(Type::Int));
                }
                Ok(Node::var(&t.as_str(), self.var_type(t.text)))
            }
            TokKind::Int | TokKind::String => {
                self.advance();
                Ok(Node::lit(Type::Int))
            }
            TokKind::Float => {
                self.advance();
                Ok(Node::lit(Type::Float))
            }
            TokKind::Punct if t.is("(") => {
                self.advance();
                let n = self.expr(PREC_COMMA)?;
                self.expect(")")?;
                Ok(n)
            }
            _ => self.error_at("expected an expression"),
        }
    }

    fn postfix(&mut self) -> PResult<Node> {
        let mut n = self.primary()?;
        loop {
            if self.cur.is_punct("[") {
                // Subscripts are address computations: parse them for syntax
                // only.
                self.advance();
                self.expr(PREC_COMMA)?;
                self.expect("]")?;
            } else if self.cur.is_punct("(") {
                if n.kind != Kind::Var {
                    return self.error_at("unsupported call through an expression");
                }
                self.advance();
                let mut args = Vec::new();
                if !self.cur.is_punct(")") {
                    loop {
                        args.push(self.expr(PREC_ASSIGN)?);
                        if !self.cur.is_punct(",") {
                            break;
                        }
                        self.advance();
                    }
                }
                self.expect(")")?;
                n = Node::call(n.name.as_deref().unwrap_or(""), args);
            } else if self.cur.is_punct(".") || self.cur.is_punct("->") {
                self.advance();
                if self.cur.kind != TokKind::Ident {
                    return self.error_at("expected a member name");
                }
                // A member has the type declared for its name, if any.
                let field = self.cur;
                self.advance();
                let ty = self.st.lookup(field.text).unwrap_or(Type::Float);
                n = Node::var(&field.as_str(), ty);
            } else if self.cur.is_punct("++") || self.cur.is_punct("--") {
                self.advance();
                n = Node::incdec(n);
            } else {
                return Ok(n);
            }
        }
    }

    fn unary(&mut self) -> PResult<Node> {
        let t = self.cur;
        if t.kind == TokKind::Punct {
            if t.is("++") || t.is("--") {
                self.advance();
                return Ok(Node::incdec(self.unary()?));
            }
            if let Some(&(_, op)) = UNOPS.iter().find(|(s, _)| t.is(s)) {
                self.advance();
                return Ok(Node::unary(op, self.unary()?));
            }
            if t.is("(") && self.type_word(&self.next).is_some() {
                // Cast: "(" type-words "*"* ")" unary
                self.advance();
                let mut cast = Type::Int;
                while let Some(w) = self.type_word(&self.cur) {
                    if w == Type::Float {
                        cast = Type::Float;
                    }
                    self.advance();
                }
                while self.cur.is_punct("*") {
                    self.advance();
                }
                self.expect(")")?;
                return Ok(Node::cast(cast, self.unary()?));
            }
        }
        self.postfix()
    }

    fn expr(&mut self, min_prec: u8) -> PResult<Node> {
        let mut lhs = self.unary()?;
        loop {
            let b = match find_binop(&self.cur) {
                Some(b) if b.prec >= min_prec => b,
                _ => return Ok(lhs),
            };
            self.advance();
            lhs = if b.prec == PREC_COND {
                let then = self.expr(PREC_COMMA)?;
                self.expect(":")?;
                let els = self.expr(PREC_COND)?;
                Node::cond(lhs, then, els)
            } else if b.assign {
                let rhs = self.expr(PREC_ASSIGN)?;
                Node::assign(b.op, lhs, rhs)
            } else if b.prec == PREC_COMMA {
                let rhs = self.expr(PREC_ASSIGN)?;
                Node::comma(lhs, rhs)
            } else {
                let rhs = self.expr(b.prec + 1)?;
                Node::binary(b.op, lhs, rhs)
            };
        }
    }
}

/// Parse the statement "text" (an expression, optionally followed by ';').
/// Names are typed with "st": unknown variables are floating-point.
pub fn parse(text: &str, st: &Symtab) -> Result<Node, String> {
    let mut lx = Lexer::new(text.as_bytes(), false);
    let next = lx.next_token();
    let mut p = Parser {
        lx,
        cur: next,
        next,
        st,
    };
    p.advance();
    let n = p.expr(PREC_COMMA)?;
    if p.cur.is_punct(";") {
        p.advance();
    }
    if p.cur.kind != TokKind::End {
        return p.error_at("unexpected token");
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{count, CountOpts};
    use crate::isl::Ctx;
    use crate::ops::{Ops, Weights};

    /// Declarations shared by the cases: the symbol table is filled from them
    /// the same way the Clan frontend scans a source file.
    const DECLS: &str = "#define DATA_TYPE double\n\
        typedef float real;\n\
        void kernel(int n, int m, double alpha, double A[n][m], double B[n][m],\n\
        \x20           double C[n][m], DATA_TYPE q, real r, int *idx) {\n\
        \x20 int i, j, k;\n\
        \x20 double a, b, c, x, y, *p;\n\
        \x20 struct { double v; int len; } s;\n\
        \x20 for (int t = 0; t < n; t++) ;\n\
        }\n";

    fn count_to_str(
        text: &str,
        fma: bool,
        count_int: bool,
        weights: &[&str],
    ) -> Result<String, String> {
        let mut st = Symtab::new();
        st.scan(DECLS.as_bytes());
        let n = parse(text, &st)?;
        let mut w = Weights::default();
        for spec in weights {
            w.parse(spec).unwrap();
        }
        let ctx = Ctx::new();
        let mut ops = Ops::default();
        count(&n, &CountOpts { count_int, fma }, &w, &ctx, &mut ops);
        Ok(ops.to_string())
    }

    #[track_caller]
    fn check_w(text: &str, fma: bool, count_int: bool, weights: &[&str], expected: &str) {
        match count_to_str(text, fma, count_int, weights) {
            Ok(got) => assert_eq!(got, expected, "{text:?} fma={fma} count_int={count_int}"),
            Err(e) => panic!("{text:?}: parse error: {e}"),
        }
    }

    #[track_caller]
    fn check(text: &str, expected: &str) {
        check_w(text, false, false, &[], expected);
    }

    #[track_caller]
    fn check_error(text: &str) {
        if let Ok(got) = count_to_str(text, false, false, &[]) {
            panic!("{text:?}: expected a parse error, got {got:?}");
        }
    }

    #[test]
    fn basic_arithmetic() {
        check("a = b + c;", "add=1");
        check("a = b - c", "sub=1");
        check("A[i][j] = A[i][j] - B[i][j] / C[i][j];", "sub=1 div=1");
        check("x = (a + b) * (a - b);", "add=1 sub=1 mul=1");
    }

    #[test]
    fn compound_assignments() {
        check("C[i][j] += A[i][k] * B[k][j];", "add=1 mul=1");
        check("C[i][j] *= alpha;", "mul=1");
        check("x -= y;", "sub=1");
        check("x /= 2;", "div=1");
    }

    #[test]
    fn unary_minus() {
        check("x = -y;", "neg=1");
        check("x = - y * c;", "mul=1 neg=1");
        check("x = +y;", "none");
    }

    #[test]
    fn literal_exponents() {
        check("x = 1e-5 * y;", "mul=1");
        check("x = y - 1.5e+3;", "sub=1");
        check("x = 0x1p-3 * y;", "mul=1");
        check("x = .5f * y;", "mul=1");
    }

    #[test]
    fn subscripts() {
        check("A[i+1][j-1] = 0.0;", "none");
        check("x = A[i*2][j+k];", "none");
        check("x = A[idx[i] + 1][j];", "none");
    }

    #[test]
    fn integer_arithmetic() {
        check("k = i + 1;", "none");
        check("k = i * j + k % 3;", "none");
        check_w("k = i * j + k % 3;", false, true, &[], "add=1 mul=1 div=1");
        check("x = 2 * 3;", "none");
        check("x = x * 2;", "mul=1");
        check("i++;", "none");
        check("x++;", "add=1");
        check("--x;", "add=1");
    }

    #[test]
    fn casts() {
        check("x = (double)i / j;", "div=1");
        check("k = (int)x * i;", "none");
        check("x = (DATA_TYPE)(i + j);", "none");
    }

    #[test]
    fn typedefs_and_macros() {
        check("q = q * r;", "mul=1");
        check("r = r + 1;", "add=1");
    }

    #[test]
    fn pointers_and_members() {
        check("*p = *p * x;", "mul=1");
        check("p[i] = p[i] + 1.0;", "add=1");
        check("s.v = s.v * 2;", "mul=1");
        check("s.len = s.len * 2;", "none");
    }

    #[test]
    fn conditionals() {
        check("x = y > 0.0 ? y * y : -y;", "mul=1 cmp=1");
        check("x = i > j ? a + b : a;", "add=1");
        check("x = i > j ? a : a / b;", "div=1");
        check_w(
            "x = y > 0.0 ? y * y : -y;",
            false,
            false,
            &["neg=5"],
            "neg=1 cmp=1",
        );
    }

    #[test]
    fn calls() {
        check("y = sqrt(x);", "sqrt()=1");
        check("y = sqrtf(x) + expl(x);", "add=1 sqrt()=1 exp()=1");
        check("x = foo(a, b + c) * 2;", "add=1 mul=1 foo()=1");
        check("S1(i, j);", "S1()=1");
        check("x = fma(a, b, c);", "fma=1");
    }

    #[test]
    fn fma_fusion() {
        check_w("C[i][j] += A[i][k] * B[k][j];", true, false, &[], "fma=1");
        check_w("x = a * b + c;", true, false, &[], "fma=1");
        check_w("x = c - a * b;", true, false, &[], "fma=1");
        check_w("x = a * b + c * y;", true, false, &[], "mul=1 fma=1");
        check_w("x = alpha * a * b + c;", true, false, &[], "mul=1 fma=1");
        check_w("x = a * b;", true, false, &[], "mul=1");
        check_w("k = i * j + k;", true, false, &[], "none");
    }

    #[test]
    fn several_expressions() {
        check("x = a + b, y = a * b;", "add=1 mul=1");
    }

    #[test]
    fn sizeof_is_constant() {
        check("x = sizeof(double) * y;", "mul=1");
        check("x = sizeof x * y;", "mul=1");
    }

    #[test]
    fn syntax_errors() {
        check_error("x = a + ;");
        check_error("x = (a + b;");
        check_error("x = a b;");
        check_error("x = foo(a, b;");
        check_error("x = A[i;");
        check_error("x = sizeof(int;");
    }

    #[test]
    fn error_messages() {
        let st = Symtab::new();
        assert_eq!(
            parse("x = a b;", &st).unwrap_err(),
            "unexpected token at 'b'"
        );
        assert_eq!(
            parse("x = a +", &st).unwrap_err(),
            "expected an expression at end of statement"
        );
        assert_eq!(parse("x = (a;", &st).unwrap_err(), "expected ')' at ';'");
    }
}
