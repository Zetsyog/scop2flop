//! A small expression tree shared by the frontends. Each frontend translates
//! statement bodies into this tree; [`count`] then applies the same counting
//! rules whatever the frontend.

use std::cmp::Ordering;

use crate::isl::Ctx;
use crate::ops::{math_function, Op, Ops, Weights};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Int,
    Float,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// literal constant
    Lit,
    /// scalar variable or array access; index expressions dropped
    Var,
    /// function call; args = arguments
    Call,
    Unary,
    Binary,
    /// op = Assign or the compound operator; args[0] = lhs
    Assign,
    /// ++/-- (pre or post)
    IncDec,
    /// args = cond, then, else
    Cond,
    /// ty = target type; args[0] = operand
    Cast,
    /// args evaluated in sequence
    Comma,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcode {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    /// == != < <= > >=
    Cmp,
    /// & | ^ << >>
    Bit,
    /// && ||
    Logic,
    Neg,
    Plus,
    /// ! ~
    Not,
    /// *p
    Deref,
    /// &x
    Addr,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub op: Opcode,
    pub ty: Type,
    /// Var, Call
    pub name: Option<String>,
    pub args: Vec<Node>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CountOpts {
    /// also count integer arithmetic
    pub count_int: bool,
    /// fuse a multiplication feeding an addition into an fma
    pub fma: bool,
}

fn promote(a: Type, b: Type) -> Type {
    if a == Type::Float || b == Type::Float {
        Type::Float
    } else {
        Type::Int
    }
}

fn is_fma_call(name: &str) -> bool {
    matches!(name, "fma" | "fmaf" | "fmal")
}

// Constructors infer the type of a node from its operands (C promotion).
impl Node {
    fn new(kind: Kind, op: Opcode, ty: Type, args: Vec<Node>) -> Node {
        Node {
            kind,
            op,
            ty,
            name: None,
            args,
        }
    }

    pub fn lit(ty: Type) -> Node {
        Node::new(Kind::Lit, Opcode::Assign, ty, Vec::new())
    }

    pub fn var(name: &str, ty: Type) -> Node {
        Node {
            name: Some(name.to_string()),
            ..Node::new(Kind::Var, Opcode::Assign, ty, Vec::new())
        }
    }

    pub fn call(name: &str, args: Vec<Node>) -> Node {
        // Math functions return floating-point values; for other functions
        // the best guess without a prototype is the promoted type of the
        // arguments.
        let mut ty = if math_function(name).is_some() || is_fma_call(name) {
            Type::Float
        } else {
            Type::Int
        };
        for a in &args {
            ty = promote(ty, a.ty);
        }
        Node {
            name: Some(name.to_string()),
            ..Node::new(Kind::Call, Opcode::Assign, ty, args)
        }
    }

    pub fn unary(op: Opcode, a: Node) -> Node {
        let ty = if matches!(op, Opcode::Not | Opcode::Addr) {
            Type::Int
        } else {
            a.ty
        };
        Node::new(Kind::Unary, op, ty, vec![a])
    }

    pub fn binary(op: Opcode, a: Node, b: Node) -> Node {
        let ty = match op {
            Opcode::Cmp | Opcode::Bit | Opcode::Logic | Opcode::Mod => Type::Int,
            _ => promote(a.ty, b.ty),
        };
        Node::new(Kind::Binary, op, ty, vec![a, b])
    }

    /// op is Assign for plain assignment, or the arithmetic operator of a
    /// compound assignment.
    pub fn assign(op: Opcode, lhs: Node, rhs: Node) -> Node {
        let ty = lhs.ty;
        Node::new(Kind::Assign, op, ty, vec![lhs, rhs])
    }

    pub fn incdec(a: Node) -> Node {
        let ty = a.ty;
        Node::new(Kind::IncDec, Opcode::Add, ty, vec![a])
    }

    pub fn cond(c: Node, t: Node, e: Node) -> Node {
        let ty = promote(t.ty, e.ty);
        Node::new(Kind::Cond, Opcode::Assign, ty, vec![c, t, e])
    }

    pub fn cast(ty: Type, a: Node) -> Node {
        Node::new(Kind::Cast, Opcode::Assign, ty, vec![a])
    }

    pub fn comma(a: Node, b: Node) -> Node {
        let ty = b.ty;
        Node::new(Kind::Comma, Opcode::Assign, ty, vec![a, b])
    }
}

struct Counter<'a> {
    opts: &'a CountOpts,
    w: &'a Weights,
    ctx: &'a Ctx,
}

impl Counter<'_> {
    fn counted(&self, ty: Type) -> bool {
        ty == Type::Float || self.opts.count_int
    }

    /// Is "n" a multiplication that may be fused into an enclosing add/sub?
    fn fusable_mul(&self, n: &Node) -> bool {
        self.opts.fma && n.kind == Kind::Binary && n.op == Opcode::Mul && self.counted(n.ty)
    }

    /// Count an addition or subtraction "a op b" of type "ty", fusing a
    /// multiplication operand into an fma when enabled.
    fn addsub(&self, op: Opcode, ty: Type, a: &Node, b: &Node, ops: &mut Ops) {
        if self.counted(ty) {
            let fused = if self.fusable_mul(b) {
                Some((b, a))
            } else if self.fusable_mul(a) {
                Some((a, b))
            } else {
                None
            };
            if let Some((mul, other)) = fused {
                self.count(&mul.args[0], ops);
                self.count(&mul.args[1], ops);
                self.count(other, ops);
                ops.incr(Op::Fma);
                return;
            }
        }
        self.count(a, ops);
        self.count(b, ops);
        if self.counted(ty) {
            ops.incr(if op == Opcode::Add { Op::Add } else { Op::Sub });
        }
    }

    /// Record the arithmetic operator "op" applied to values of type "ty".
    fn arith(&self, op: Opcode, ty: Type, ops: &mut Ops) {
        if !self.counted(ty) {
            return;
        }
        match op {
            Opcode::Add => ops.incr(Op::Add),
            Opcode::Sub => ops.incr(Op::Sub),
            Opcode::Mul => ops.incr(Op::Mul),
            Opcode::Div | Opcode::Mod => ops.incr(Op::Div),
            _ => {}
        }
    }

    fn count(&self, n: &Node, ops: &mut Ops) {
        match n.kind {
            Kind::Lit | Kind::Var => {}

            Kind::Call => {
                for a in &n.args {
                    self.count(a, ops);
                }
                let name = n.name.as_deref().unwrap_or("");
                if is_fma_call(name) {
                    ops.incr(Op::Fma);
                    return;
                }
                ops.add_call(math_function(name).unwrap_or(name), 1);
            }

            Kind::Unary => {
                self.count(&n.args[0], ops);
                if n.op == Opcode::Neg && self.counted(n.ty) {
                    ops.incr(Op::Neg);
                }
            }

            Kind::Binary => {
                let (a, b) = (&n.args[0], &n.args[1]);
                match n.op {
                    Opcode::Add | Opcode::Sub => self.addsub(n.op, n.ty, a, b, ops),
                    Opcode::Mod => {
                        self.count(a, ops);
                        self.count(b, ops);
                        self.arith(n.op, promote(a.ty, b.ty), ops);
                    }
                    Opcode::Cmp => {
                        self.count(a, ops);
                        self.count(b, ops);
                        if self.counted(promote(a.ty, b.ty)) {
                            ops.incr(Op::Cmp);
                        }
                    }
                    Opcode::Bit | Opcode::Logic => {
                        self.count(a, ops);
                        self.count(b, ops);
                    }
                    _ => {
                        self.count(a, ops);
                        self.count(b, ops);
                        self.arith(n.op, n.ty, ops);
                    }
                }
            }

            Kind::Assign => {
                let (lhs, rhs) = (&n.args[0], &n.args[1]);
                if n.op == Opcode::Assign {
                    self.count(lhs, ops);
                    self.count(rhs, ops);
                    return;
                }
                let ty = promote(lhs.ty, rhs.ty);
                if matches!(n.op, Opcode::Add | Opcode::Sub) {
                    self.addsub(n.op, ty, lhs, rhs, ops);
                    return;
                }
                self.count(lhs, ops);
                self.count(rhs, ops);
                self.arith(n.op, ty, ops);
            }

            Kind::IncDec => {
                self.count(&n.args[0], ops);
                if self.counted(n.ty) {
                    ops.incr(Op::Add);
                }
            }

            Kind::Cond => {
                // Only one branch is evaluated: charge the costlier one.
                let mut t = Ops::default();
                let mut e = Ops::default();
                self.count(&n.args[0], ops);
                self.count(&n.args[1], &mut t);
                self.count(&n.args[2], &mut e);
                let pick = if t.cost_cmp(&e, self.ctx, self.w) != Ordering::Less {
                    &t
                } else {
                    &e
                };
                ops.merge(pick);
            }

            Kind::Cast | Kind::Comma => {
                for a in &n.args {
                    self.count(a, ops);
                }
            }
        }
    }
}

/// Add the operations performed by one evaluation of "n" to "ops".
/// The weights are only used to pick the costlier branch of a ?:
pub fn count(n: &Node, opts: &CountOpts, w: &Weights, ctx: &Ctx, ops: &mut Ops) {
    Counter { opts, w, ctx }.count(n, ops);
}
