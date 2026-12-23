//! Count the operations of a program and print the result.

use crate::frontend::{Program, Stmt};
use crate::isl::{self, Ctx, Point, PwQp, Set, Val};
use crate::ops::math_function;
use crate::options::Options;

pub const OK: u8 = 0;
pub const ERR_USAGE: u8 = 1;
pub const ERR_PARAM: u8 = 2;
pub const ERR_COUNT: u8 = 3;

/// Names in order of first insertion, without duplicates.
#[derive(Default)]
struct Names(Vec<String>);

impl Names {
    fn add(&mut self, name: &str) {
        if !self.has(name) {
            self.0.push(name.to_string());
        }
    }

    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|n| n == name)
    }

    fn list(&self) -> String {
        if self.0.is_empty() {
            "(none)".to_string()
        } else {
            self.0.join(", ")
        }
    }
}

/// An integer: optional sign followed by decimal digits.
fn is_integer(s: &str) -> bool {
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())
}

fn is_unbounded(pwqp: &PwQp) -> bool {
    if pwqp.involves_nan() {
        return true;
    }
    let mut bad = false;
    pwqp.foreach_piece(|qp| {
        if qp.is_nan() || qp.is_infty() || qp.is_neginfty() {
            bad = true;
        }
    });
    bad
}

fn pwqp_str(pwqp: &PwQp) -> String {
    pwqp.to_str().unwrap_or_else(|| "?".to_string())
}

fn report_stmt(s: &Stmt, cost: &Val, card: &PwQp) {
    eprintln!("{}: {}", s.label, s.text);
    eprintln!("  ops:       {}", s.ops);
    eprintln!(
        "  cost:      {}",
        cost.to_str().unwrap_or_else(|| "(null)".into())
    );
    eprintln!("  instances: {}", pwqp_str(card));
    if s.approximate {
        eprintln!(
            "  note:      data-dependent control; every instance of the enclosing loops is counted"
        );
    }
}

/// Warn once per unknown function with zero weight, even without -v.
fn warn_unknown_calls(prog: &Program, opts: &Options) {
    let mut seen = Names::default();
    for s in prog {
        for (name, _) in &s.ops.calls {
            let w = opts.weights.call(name);
            if w.num == 0 && math_function(name).is_none() && !seen.has(name) {
                seen.add(name);
                eprintln!(
                    "scop2flop: warning: calls to unknown function {name}() are counted as 0 \
                     operations (set a weight with -w {name}=W)"
                );
            }
        }
    }
}

/// Count the operations of "prog", weighted per "opts", and print the result
/// on stdout: an exact number when every parameter has a value, otherwise a
/// piecewise quasi-polynomial in the remaining parameters. Returns the exit
/// status.
pub fn report<'c>(ctx: &'c Ctx, prog: &Program<'c>, opts: &Options) -> u8 {
    let mut known = Names::default();
    let mut total: Option<PwQp<'c>> = None;
    let mut silent = 0usize;

    warn_unknown_calls(prog, opts);

    for s in prog {
        for j in 0..s.domain.dim(isl::isl_dim_param) {
            if let Some(name) = s.domain.dim_name(isl::isl_dim_param, j) {
                known.add(&name);
            }
        }

        let cost = s.ops.cost(ctx, &opts.weights);
        let card = s.domain.clone().card();
        if card.is_null() {
            eprintln!("scop2flop: cannot count the instances of {}", s.label);
            return ERR_COUNT;
        }
        if opts.verbose {
            if cost.is_zero() {
                silent += 1;
            } else {
                report_stmt(s, &cost, &card);
            }
        }
        let term = card.scale_val(cost);
        total = Some(match total {
            Some(t) => t.add(term),
            None => term,
        });
    }
    if silent > 0 {
        eprintln!(
            "({silent} statement{} with no counted operations not shown)",
            if silent > 1 { "s" } else { "" }
        );
    }

    // Validate parameter assignments.
    let mut values = Vec::with_capacity(opts.params.len());
    for (i, (name, value)) in opts.params.iter().enumerate() {
        if !known.has(name) {
            eprintln!(
                "scop2flop: unknown parameter '{name}'; parameters are: {}",
                known.list()
            );
            return ERR_PARAM;
        }
        if opts.params[..i].iter().any(|(n, _)| n == name) {
            eprintln!("scop2flop: parameter '{name}' given more than once");
            return ERR_PARAM;
        }
        if !is_integer(value) {
            eprintln!("scop2flop: value of parameter '{name}' is not an integer: '{value}'");
            return ERR_PARAM;
        }
        values.push(Val::read(ctx, value.strip_prefix('+').unwrap_or(value)));
    }

    let Some(total) = total else {
        println!("0");
        return OK;
    };
    let mut total = total.coalesce();

    if opts.params.len() == known.0.len() {
        // Every parameter has a value: evaluate exactly.
        let mut pt = Point::zero(total.domain_space().params());
        for ((name, _), v) in opts.params.iter().zip(&values) {
            let pos = total.find_dim_by_name(isl::isl_dim_param, name);
            pt = pt.set_coordinate_val(isl::isl_dim_param, pos, v.clone());
        }
        let v = total.eval(pt);
        if v.is_null() || v.is_nan() || v.is_infty() || v.is_neginfty() {
            eprintln!(
                "scop2flop: the operation count is unbounded or undefined for these parameter values"
            );
            return ERR_COUNT;
        }
        println!("{}", v.to_str().unwrap_or_else(|| "(null)".into()));
        return OK;
    }

    // Some parameters are free: specialize the given ones and print the
    // remaining piecewise quasi-polynomial.
    for ((name, _), v) in opts.params.iter().zip(&values) {
        let pos = total.find_dim_by_name(isl::isl_dim_param, name) as u32;
        total = total.fix_val(isl::isl_dim_param, pos, v.clone());
        let ps = total.domain_space().params();
        let eq = Set::universe(ps).fix_val(isl::isl_dim_param, pos, v.clone());
        total = total.gist_params(eq);
    }
    let total = total.drop_unused_params().coalesce();
    if total.is_null() {
        return ERR_COUNT;
    }
    if is_unbounded(&total) {
        eprintln!("scop2flop: the operation count is unbounded for some parameter values");
        return ERR_COUNT;
    }
    println!("{}", pwqp_str(&total));
    OK
}
