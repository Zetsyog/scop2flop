//! Operation categories, weights and per-statement operation counts.

use std::cmp::Ordering;
use std::fmt;

use crate::isl::{Ctx, Val};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Neg,
    Cmp,
    Fma,
}

pub const OP_COUNT: usize = 7;

const OP_NAMES: [&str; OP_COUNT] = ["add", "sub", "mul", "div", "neg", "cmp", "fma"];

/// Math functions counted as one operation each by default.
const MATH_FUNCTIONS: &[&str] = &[
    "sqrt", "cbrt", "hypot", "exp", "exp2", "expm1", "log", "log2", "log10", "log1p", "pow", "sin",
    "cos", "tan", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh",
    "atanh", "erf", "erfc", "fabs", "fmin", "fmax", "fmod", "floor", "ceil", "round", "trunc",
    "rint", "fdim",
];

/// Normalize a math function name: "sqrtf" and "sqrtl" become "sqrt".
/// Returns the canonical name if the function is a known math function.
pub fn math_function(name: &str) -> Option<&'static str> {
    MATH_FUNCTIONS.iter().copied().find(|f| {
        name == *f
            || (name.len() == f.len() + 1
                && name.starts_with(f)
                && matches!(name.as_bytes()[f.len()], b'f' | b'l'))
    })
}

/// A non-negative rational weight num/den (den > 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight {
    pub num: u64,
    pub den: u64,
}

impl Weight {
    const fn int(num: u64) -> Self {
        Weight { num, den: 1 }
    }
}

#[derive(Clone, Debug)]
pub struct Weights {
    pub op: [Weight; OP_COUNT],
    /// Weight of calls to functions that are neither known math functions nor
    /// given an explicit weight.
    pub unknown_call: Weight,
    /// Weight of known math functions without an explicit weight.
    pub known_call: Weight,
    pub funcs: Vec<(String, Weight)>,
}

impl Default for Weights {
    fn default() -> Self {
        Weights {
            op: [
                Weight::int(1), // add
                Weight::int(1), // sub
                Weight::int(1), // mul
                Weight::int(1), // div
                Weight::int(0), // neg
                Weight::int(0), // cmp
                Weight::int(2), // fma
            ],
            unknown_call: Weight::int(0),
            known_call: Weight::int(1),
            funcs: Vec::new(),
        }
    }
}

/// strtoul-style parse of a whole decimal string that must start with a digit.
fn parse_ulong(s: &str) -> Option<u64> {
    if !s.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    if !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_weight(s: &str) -> Option<Weight> {
    match s.split_once('/') {
        Some((n, d)) => {
            let num = parse_ulong(n)?;
            let den = parse_ulong(d)?;
            (den != 0).then_some(Weight { num, den })
        }
        None => parse_ulong(s).map(Weight::int),
    }
}

impl Weights {
    /// Parse "OP=W" where OP is an operation category, "call", "math" or a
    /// function name and W a non-negative integer or fraction. On error, the
    /// message to print is returned.
    pub fn parse(&mut self, spec: &str) -> Result<(), String> {
        let eq = match spec.find('=') {
            Some(i) if i > 0 => i,
            _ => return Err(format!("invalid weight '{spec}', expected OP=W")),
        };
        let value = parse_weight(&spec[eq + 1..]).ok_or_else(|| {
            format!(
                "invalid weight value in '{spec}': expected a non-negative integer or \
                 fraction such as 3 or 1/2"
            )
        })?;
        let name = &spec[..eq];

        if let Some(i) = OP_NAMES.iter().position(|n| *n == name) {
            self.op[i] = value;
            return Ok(());
        }
        match name {
            "call" => {
                self.unknown_call = value;
                return Ok(());
            }
            "math" => {
                self.known_call = value;
                return Ok(());
            }
            _ => {}
        }
        if !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err(format!("invalid operation name '{name}' in weight"));
        }
        // Function weight: canonicalize known math functions so that
        // "-w sqrt=8" also applies to sqrtf.
        let name = math_function(name).unwrap_or(name);
        match self.funcs.iter_mut().find(|(n, _)| n == name) {
            Some((_, w)) => *w = value,
            None => self.funcs.push((name.to_string(), value)),
        }
        Ok(())
    }

    /// Weight that applies to a call to "name".
    pub fn call(&self, name: &str) -> Weight {
        if let Some((_, w)) = self.funcs.iter().find(|(n, _)| n == name) {
            return *w;
        }
        if math_function(name).is_some() {
            self.known_call
        } else {
            self.unknown_call
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ops {
    pub n: [u64; OP_COUNT],
    /// Calls by name, in order of first occurrence.
    pub calls: Vec<(String, u64)>,
}

impl Ops {
    pub fn incr(&mut self, op: Op) {
        self.n[op as usize] += 1;
    }

    pub fn add_call(&mut self, name: &str, n: u64) {
        match self.calls.iter_mut().find(|(c, _)| c == name) {
            Some((_, k)) => *k += n,
            None => self.calls.push((name.to_string(), n)),
        }
    }

    /// self += other
    pub fn merge(&mut self, other: &Ops) {
        for (d, s) in self.n.iter_mut().zip(other.n) {
            *d += s;
        }
        for (name, n) in &other.calls {
            self.add_call(name, *n);
        }
    }

    /// Exact weighted cost.
    pub fn cost<'c>(&self, ctx: &'c Ctx, w: &Weights) -> Val<'c> {
        let term = |n: u64, w: Weight| {
            Val::from_u64(ctx, n)
                .mul_u64(w.num)
                .div(Val::from_u64(ctx, w.den))
        };
        let mut cost = Val::zero(ctx);
        for (i, &n) in self.n.iter().enumerate() {
            if n != 0 {
                cost = cost.add(term(n, w.op[i]));
            }
        }
        for (name, n) in &self.calls {
            cost = cost.add(term(*n, w.call(name)));
        }
        cost
    }

    /// Compare the weighted costs of two operation counts.
    pub fn cost_cmp(&self, other: &Ops, ctx: &Ctx, w: &Weights) -> Ordering {
        let a = self.cost(ctx, w);
        let b = other.cost(ctx, w);
        if a.lt(&b) {
            Ordering::Less
        } else if a.gt(&b) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

/// A breakdown such as "add=2 mul=1 sqrt()=1" (or "none").
impl fmt::Display for Ops {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        for (i, &n) in self.n.iter().enumerate() {
            if n != 0 {
                parts.push(format!("{}={n}", OP_NAMES[i]));
            }
        }
        for (name, n) in &self.calls {
            parts.push(format!("{name}()={n}"));
        }
        if parts.is_empty() {
            f.write_str("none")
        } else {
            f.write_str(&parts.join(" "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weight_specs() {
        let ok = ["div=4", "sqrt=8", "fma=1/2", "call=1", "math=2"];
        let bad = [
            "add=-1",
            "add=1/0",
            "add=",
            "=1",
            "add",
            "foo bar=1",
            "add=1.5",
        ];
        for spec in ok {
            assert!(Weights::default().parse(spec).is_ok(), "{spec}");
        }
        for spec in bad {
            assert!(Weights::default().parse(spec).is_err(), "{spec}");
        }
    }

    #[test]
    fn math_names() {
        assert_eq!(math_function("sqrtf"), Some("sqrt"));
        assert_eq!(math_function("expl"), Some("exp"));
        assert_eq!(math_function("sqrtx"), None);
        assert_eq!(math_function("fma"), None);
    }
}
