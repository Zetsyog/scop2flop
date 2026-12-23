//! Command-line options shared by the frontends and the report.

use crate::ast::CountOpts;
use crate::ops::Weights;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Frontend {
    #[default]
    Clan,
    Pet,
}

#[derive(Debug, Default)]
pub struct Options {
    pub input: String,
    pub frontend: Frontend,
    pub count: CountOpts,
    pub weights: Weights,
    pub autodetect: bool,
    pub verbose: bool,
    /// pet only: -I
    pub includes: Vec<String>,
    /// pet only: -D
    pub defines: Vec<String>,
    /// NAME=VALUE assignments; values are validated by the report.
    pub params: Vec<(String, String)>,
}
