//! scop2flop: count the floating-point operations executed by the SCoPs of a
//! C file.

mod ast;
mod cexpr;
mod ffi;
mod flops;
mod frontend;
mod getopt;
mod isl;
mod lexer;
mod ops;
mod options;
mod symtab;

use std::process::ExitCode;

use frontend::{clan, pet, Program};
use getopt::{Arg, HasArg, LongOpt};
use options::{Frontend, Options};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn usage(prog: &str) -> String {
    format!(
        "Usage: {prog} [OPTION]... FILE.c [PARAM=VALUE]...
Count the floating-point operations executed by the SCoPs (static
control parts) of FILE.c. With a value for every parameter the count
is an exact integer; otherwise it is printed as a piecewise
quasi-polynomial in the remaining parameters.

Options:
  -f, --frontend=NAME   SCoP extractor: clan (default) or pet{}
  -w, --weight=OP=W     weight of an operation (repeatable). OP is one
                        of add sub mul div neg cmp fma, 'math' (known
                        math functions), 'call' (other functions) or a
                        function name; W is an integer or a fraction
                        such as 1/2. Defaults: add=sub=mul=div=1,
                        neg=cmp=0, fma=2, math=1, call=0
      --fma             count a multiplication feeding an addition or
                        subtraction as one fma
      --count-int       also count integer arithmetic
      --autodetect      detect SCoPs without #pragma scop/endscop
  -I DIR                add an include directory (pet only)
  -D NAME[=VALUE]       define a macro (pet only)
  -v, --verbose         print a per-statement breakdown on stderr
  -h, --help            print this help
      --version         print the version

Exit status: 0 on success, 1 on usage or input errors, 2 on invalid
parameter values, 3 if the count cannot be computed.
",
        if pet::available() {
            ""
        } else {
            " (pet not built in)"
        }
    )
}

const FMA: char = '\u{100}';
const COUNT_INT: char = '\u{101}';
const AUTODETECT: char = '\u{102}';
const VERSION_OPT: char = '\u{103}';

const LONG_OPTIONS: &[LongOpt] = &[
    LongOpt {
        name: "frontend",
        has_arg: HasArg::Required,
        val: 'f',
    },
    LongOpt {
        name: "weight",
        has_arg: HasArg::Required,
        val: 'w',
    },
    LongOpt {
        name: "fma",
        has_arg: HasArg::No,
        val: FMA,
    },
    LongOpt {
        name: "count-int",
        has_arg: HasArg::No,
        val: COUNT_INT,
    },
    LongOpt {
        name: "autodetect",
        has_arg: HasArg::No,
        val: AUTODETECT,
    },
    LongOpt {
        name: "verbose",
        has_arg: HasArg::No,
        val: 'v',
    },
    LongOpt {
        name: "help",
        has_arg: HasArg::No,
        val: 'h',
    },
    LongOpt {
        name: "version",
        has_arg: HasArg::No,
        val: VERSION_OPT,
    },
];

fn run() -> u8 {
    let mut args: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let prog = if args.is_empty() {
        "scop2flop".to_string()
    } else {
        args.remove(0)
    };
    let mut opts = Options::default();

    let mut parser = getopt::Parser::new(&prog, args, "f:w:I:D:vh", LONG_OPTIONS);
    for arg in parser.by_ref() {
        match arg {
            Arg::Opt('f', Some(name)) => {
                opts.frontend = match name.as_str() {
                    "clan" => Frontend::Clan,
                    "pet" => Frontend::Pet,
                    _ => {
                        eprintln!("scop2flop: unknown frontend '{name}'");
                        return flops::ERR_USAGE;
                    }
                }
            }
            Arg::Opt('w', Some(spec)) => {
                if let Err(e) = opts.weights.parse(&spec) {
                    eprintln!("scop2flop: {e}");
                    return flops::ERR_USAGE;
                }
            }
            Arg::Opt(FMA, _) => opts.count.fma = true,
            Arg::Opt(COUNT_INT, _) => opts.count.count_int = true,
            Arg::Opt(AUTODETECT, _) => opts.autodetect = true,
            Arg::Opt('I', Some(dir)) => opts.includes.push(dir),
            Arg::Opt('D', Some(def)) => opts.defines.push(def),
            Arg::Opt('v', _) => opts.verbose = true,
            Arg::Opt('h', _) => {
                print!("{}", usage(&prog));
                return flops::OK;
            }
            Arg::Opt(VERSION_OPT, _) => {
                let fe = if pet::available() {
                    " (clan, pet)"
                } else {
                    " (clan)"
                };
                println!("scop2flop {VERSION}{fe}");
                return flops::OK;
            }
            Arg::Opt(..) | Arg::Error(_) => {
                if let Arg::Error(msg) = arg {
                    eprintln!("{msg}");
                }
                eprint!("{}", usage(&prog));
                return flops::ERR_USAGE;
            }
        }
    }

    let mut operands = parser.operands().into_iter();
    let Some(input) = operands.next() else {
        eprint!("{}", usage(&prog));
        return flops::ERR_USAGE;
    };
    opts.input = input;

    for a in operands {
        match a.split_once('=') {
            Some((name, value)) if !name.is_empty() => {
                opts.params.push((name.to_string(), value.to_string()))
            }
            _ => {
                eprintln!("scop2flop: invalid parameter '{a}', expected NAME=VALUE");
                return flops::ERR_PARAM;
            }
        }
    }

    if opts.frontend == Frontend::Pet && !pet::available() {
        eprintln!("scop2flop: this build does not include the pet frontend");
        return flops::ERR_USAGE;
    }
    if opts.frontend == Frontend::Clan && (!opts.includes.is_empty() || !opts.defines.is_empty()) {
        eprintln!("scop2flop: warning: -I and -D only apply to the pet frontend");
    }

    let ctx = match opts.frontend {
        Frontend::Pet => pet::ctx_alloc(&opts),
        Frontend::Clan => isl::Ctx::new(),
    };
    let mut prog = Program::new();
    let r = match opts.frontend {
        Frontend::Pet => pet::extract(&ctx, &opts, &mut prog),
        Frontend::Clan => clan::extract(&ctx, &opts, &mut prog),
    };
    match r {
        Ok(()) => flops::report(&ctx, &prog, &opts),
        Err(()) => flops::ERR_USAGE,
    }
}

fn main() -> ExitCode {
    ExitCode::from(run())
}
