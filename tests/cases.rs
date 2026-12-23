//! End-to-end cases on the kernels of tests/kernels, run once per frontend
//! built in. Each case checks the exit status, stdout and optionally stderr.

use std::path::{Path, PathBuf};
use std::process::Command;

use regex::Regex;

const EXE: &str = env!("CARGO_BIN_EXE_scop2flop");

#[derive(Clone, Copy)]
enum Expect {
    /// stdout, without the trailing newline
    Text(&'static str),
    /// file of tests/expected holding stdout; @FE@ is the frontend name
    File(&'static str),
    /// stdout is not checked
    Any,
}

struct Case {
    name: &'static str,
    file: &'static str,
    args: &'static str,
    expect: Expect,
    exit: i32,
    stderr: Option<&'static str>,
}

const fn case(
    name: &'static str,
    file: &'static str,
    args: &'static str,
    expect: &'static str,
) -> Case {
    Case {
        name,
        file,
        args,
        expect: Expect::Text(expect),
        exit: 0,
        stderr: None,
    }
}

const fn case_file(
    name: &'static str,
    file: &'static str,
    args: &'static str,
    expected: &'static str,
) -> Case {
    Case {
        name,
        file,
        args,
        expect: Expect::File(expected),
        exit: 0,
        stderr: None,
    }
}

const fn fails(name: &'static str, file: &'static str, args: &'static str, exit: i32) -> Case {
    Case {
        name,
        file,
        args,
        expect: Expect::Any,
        exit,
        stderr: None,
    }
}

impl Case {
    const fn stderr(self, re: &'static str) -> Case {
        Case {
            stderr: Some(re),
            ..self
        }
    }
}

const CASES: &[Case] = &[
    // gemm: N^2 + 3 N^3
    case("gemm", "gemm.c", "N=10", "3100"),
    case("gemm-zero", "gemm.c", "N=0", "0"),
    case("gemm-negative", "gemm.c", "N=-5", "0"),
    case("gemm-big", "gemm.c", "N=10000000", "3000000100000000000000"),
    case("gemm-fma", "gemm.c", "--fma N=10", "3100"),
    case("gemm-fma-1", "gemm.c", "--fma -w fma=1 N=10", "2100"),
    case("gemm-mul-0", "gemm.c", "-w mul=0 N=10", "1000"),
    case_file("gemm-symbolic", "gemm.c", "", "gemm.@FE@.txt"),
    case("gemm-verbose", "gemm.c", "-v N=10", "3100").stderr("ops: +add=1 mul=2"),
    // jacobi-1d: 3 T (N - 2)
    case("jacobi1d", "jacobi1d.c", "T=10 N=100", "2940"),
    case("jacobi1d-no-steps", "jacobi1d.c", "T=0 N=100", "0"),
    case("jacobi1d-small", "jacobi1d.c", "T=10 N=2", "0"),
    case_file(
        "jacobi1d-partial",
        "jacobi1d.c",
        "T=10",
        "jacobi1d-T10.@FE@.txt",
    ),
    // trisolv: N (N - 1) (sub + mul) / 2 + N div
    case("trisolv", "trisolv.c", "N=100", "10000"),
    case("trisolv-div4", "trisolv.c", "-w div=4 N=100", "10300"),
    case("trisolv-rational", "trisolv.c", "-w div=1/2 N=3", "15/2"),
    // Union domains are counted without double counting the overlap.
    case("union", "union.c", "N=100", "20"),
    case("union-overlap", "union.c", "N=15", "15"),
    case("union-small", "union.c", "N=5", "5"),
    // Strided loops.
    case("stride-even", "stride.c", "N=10", "5"),
    case("stride-odd", "stride.c", "N=11", "6"),
    // Every SCoP of the file is counted.
    case("two-scops", "two_scops.c", "N=10 M=5", "60"),
    // Integer arithmetic.
    case("integer", "integer.c", "N=50", "50"),
    case("integer-count-int", "integer.c", "--count-int N=50", "200"),
    // Calls and weights.
    case("calls", "calls.c", "N=10", "40"),
    case(
        "calls-weights",
        "calls.c",
        "-w div=4 -w sqrt=8 -w neg=1 N=10",
        "150",
    ),
    case("calls-math-0", "calls.c", "-w math=0 N=10", "20"),
    case("unknown-call", "unknown_call.c", "N=10", "10").stderr("unknown function myfunc"),
    case(
        "unknown-call-weight",
        "unknown_call.c",
        "-w myfunc=5 N=10",
        "60",
    ),
    case("math-include", "math_include.c", "N=10", "40"),
    // Unary minus, exponent literals, ?:.
    case("expressions", "expressions.c", "N=10", "40"),
    case("expressions-cmp", "expressions.c", "-w cmp=1 N=10", "50"),
    case(
        "expressions-fma",
        "expressions.c",
        "--fma -w fma=1 N=10",
        "30",
    ),
    // SCoP detection.
    fails("noscop", "noscop.c", "N=10", 1).stderr("no SCoP found"),
    case("autodetect", "noscop.c", "--autodetect N=10", "10"),
    // Parameter errors.
    fails("unknown-param", "gemm.c", "M=10", 2).stderr("unknown parameter 'M'"),
    fails("bad-value", "gemm.c", "N=abc", 2).stderr("not an integer"),
    fails("fractional-value", "gemm.c", "N=1.5", 2),
    fails("missing-equal", "gemm.c", "N", 2),
    fails("duplicate-param", "gemm.c", "N=1 N=2", 2),
    fails("bad-weight", "gemm.c", "-w add=x N=1", 1),
    fails("missing-file", "does_not_exist.c", "", 1),
    case_file("jacobi1d-symbolic", "jacobi1d.c", "", "jacobi1d.@FE@.txt"),
    case_file("union-symbolic", "union.c", "", "union.@FE@.txt"),
];

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn frontends() -> Vec<&'static str> {
    let out = Command::new(EXE)
        .arg("--version")
        .output()
        .expect("cannot run scop2flop");
    let version = String::from_utf8_lossy(&out.stdout);
    let mut fe = vec!["clan"];
    if version.contains("pet") {
        fe.push("pet");
    }
    fe
}

/// Run one case; returns a description of what went wrong, if anything.
fn run(c: &Case, fe: &str) -> Option<String> {
    let file = tests_dir().join("kernels").join(c.file);
    let out = Command::new(EXE)
        .args(["-f", fe])
        .arg(&file)
        .args(c.args.split_whitespace())
        .output()
        .expect("cannot run scop2flop");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stdout = stdout.strip_suffix('\n').unwrap_or(&stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    let mut errors = Vec::new();
    if out.status.code() != Some(c.exit) {
        errors.push(format!(
            "exit status: expected {}, got {:?}",
            c.exit,
            out.status.code()
        ));
    }
    let expected = match c.expect {
        Expect::Text(t) => Some(t.to_string()),
        Expect::File(f) => {
            let path = tests_dir().join("expected").join(f.replace("@FE@", fe));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            Some(text.strip_suffix('\n').unwrap_or(&text).to_string())
        }
        Expect::Any => None,
    };
    if let Some(e) = expected {
        if stdout != e {
            errors.push(format!("stdout:\n  expected: {e}\n  got:      {stdout}"));
        }
    }
    if let Some(re) = c.stderr {
        if !Regex::new(re).unwrap().is_match(&stderr) {
            errors.push(format!("stderr does not match '{re}'"));
        }
    }
    (!errors.is_empty()).then(|| {
        format!(
            "{fe}/{}: {}\n  command: {EXE} -f {fe} {} {}\n  stderr:\n{stderr}",
            c.name,
            errors.join("\n"),
            file.display(),
            c.args
        )
    })
}

#[test]
fn cases() {
    let mut failures = Vec::new();
    let mut total = 0;
    for fe in frontends() {
        for c in CASES {
            total += 1;
            if let Some(f) = run(c, fe) {
                failures.push(f);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!("{total} cases passed");
}
