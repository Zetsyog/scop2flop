//! Frontends extract, for every statement of every SCoP, its iteration domain
//! and the operations of one execution.

pub mod clan;
pub mod pet;

use crate::isl::Set;
use crate::ops::Ops;

pub struct Stmt<'c> {
    pub label: String,
    /// source text of the statement, for reports
    pub text: String,
    /// parameters are named after the source
    pub domain: Set<'c>,
    pub ops: Ops,
    /// the domain over-approximates the executed instances
    pub approximate: bool,
}

pub type Program<'c> = Vec<Stmt<'c>>;

/// The message for a file without SCoPs.
pub fn no_scop_message(input: &str, autodetect: bool) -> String {
    format!(
        "scop2flop: no SCoP found in {input} (mark it with #pragma scop and #pragma endscop{})",
        if autodetect {
            ""
        } else {
            ", or use --autodetect"
        }
    )
}
