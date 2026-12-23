# scop2flop

Count the floating-point operations (FLOPs) executed by the static control
parts (SCoPs) of a C program, exactly and symbolically.

For every statement of every SCoP, scop2flop counts the operations of one
execution, counts the statement's executions with
[barvinok](https://barvinok.sourceforge.io/) (Ehrhart quasi-polynomials) and
sums the weighted products. The result is either an exact integer of any size,
or a piecewise quasi-polynomial in the parameters you left free.

```console
$ scop2flop gemm.c N=1000
3001000000
$ scop2flop gemm.c
[N] -> { (N^2 + 3 * N^3) : N > 0 }
$ scop2flop jacobi1d.c T=10
[N] -> { (-60 + 30 * N) : N >= 3 }
```

## Usage

```text
scop2flop [OPTION]... FILE.c [PARAM=VALUE]...
```

The SCoPs must be delimited with `#pragma scop` / `#pragma endscop`, or found
with `--autodetect`. All SCoPs of the file are counted.

| Option | Meaning |
| --- | --- |
| `-f, --frontend clan\|pet` | SCoP extractor (default `clan`; `pet` if built in) |
| `-w, --weight OP=W` | weight of an operation, repeatable (see below) |
| `--fma` | count a multiplication feeding an addition/subtraction as one `fma` |
| `--count-int` | also count integer arithmetic |
| `--autodetect` | find SCoPs without pragmas |
| `-I DIR`, `-D NAME[=VAL]` | include directory / macro definition (pet only) |
| `-v, --verbose` | per-statement breakdown on stderr |

The result goes to stdout on a single line. Diagnostics go to stderr. Exit
status:

- 0: success.
- 1: usage or input error, such as a missing file or no SCoP found.
- 2: invalid parameter, such as an unknown name, a non-integer value or a
  duplicate.
- 3: the count cannot be computed, for example because the domain is
  unbounded.

### Parameters

- If you give a value to every parameter, the result is an exact integer.
- If you give values to only some of them, the result is a quasi-polynomial in
  the others.
- With no values, you get the full formula.

Values are arbitrary-precision integers, e.g. `N=10000000` for gemm gives
`3000000100000000000000`.

### What is counted

The operations below are counted when they act on floating-point values.

- **`add` `sub` `mul` `div`:** `+ - * /`, including compound assignments
  (`x += a * b` is one `add` and one `mul`) and `++`/`--` on floating-point
  variables.
- **`neg`:** unary minus.
- **`cmp`:** comparisons of floating-point values.
- **`fma`:** calls to `fma()`. With `--fma`, also a multiplication that is the
  direct operand of an addition or subtraction.
- **math functions:** `sqrt`, `exp`, `log`, `pow`, `sin`, `fabs`, `fmin`, …
  and their `f`/`l` variants.
- **other calls:** counted by name. They weigh 0 unless you give them a weight,
  and scop2flop prints a warning for each one.

Some things are never counted:

- Array subscripts. They are address computations.
- Casts, literals and assignments.
- Integer arithmetic, unless you pass `--count-int`.

For `c ? a : b`, the condition and the costlier branch are counted.

Default weights: `add=sub=mul=div=1`, `neg=cmp=0`, `fma=2`, `math=1` (known
math functions), `call=0` (other functions). Override them with `-w`.

- `OP` is an operation name, `math`, `call`, or a function name, e.g.
  `-w div=4 -w sqrt=8`.
- `W` is a non-negative integer or fraction, e.g. `-w fma=1/2`.

### Frontends

- **clan** (default): [Clan](https://github.com/periscop/clan) extracts the
  SCoPs into OpenScop. OpenScop keeps statement bodies as text, so scop2flop
  parses them and infers types:
  - loop iterators, parameters and integer literals are integers;
  - variables declared in the file with an integer type are integers. This
    covers `typedef`s and `#define DATA_TYPE double`;
  - everything else is floating-point.
  - Clan does not run the preprocessor.
- **pet**: [pet](https://repo.or.cz/pet.git) parses the file with clang. It
  sees the real types of arrays and scalars, runs the preprocessor (`-I`,
  `-D`), and handles more of C.
  - Casts are treated as converting to floating-point, because pet does not
    expose a cast's target type.
  - Statements under data-dependent control count every instance of their
    enclosing loops, and `-v` says so.
  - pet bounds parameters by the range of their C type, which shows up in
    symbolic results (`N <= 2147483647`).

## Building

### With Nix

```sh
nix build            # scop2flop with the clan and pet frontends
nix build .#no-pet   # without pet (no LLVM/clang dependency)
nix run . -- file.c N=100
nix develop          # shell with every dependency, for the Cargo build below
```

The flake builds osl, clan, NTL and barvinok (with the pet bundled in its
tarball) from source and runs the test suite as part of the build.

### With Cargo

scop2flop is written in Rust and links against the C libraries that do the
polyhedral work. Requirements:

- Rust (stable) with Cargo, and a C compiler.
- pkg-config, and libclang for bindgen, which generates the bindings to the C
  libraries at build time.
- GMP, and barvinok (≥ 0.41) installed with its `barvinok.pc`. barvinok
  depends on NTL.
- For pet, barvinok must be configured with `--with-pet=bundled`, which needs
  clang/LLVM development files.

If osl and clan are not installed, the build downloads and builds them, which
needs git, autotools, bison and flex. Set `SCOP2FLOP_FETCH_DEPS=0` to forbid
this.

```sh
cargo build --release
cargo test --release
cargo install --path .
```

Settings, read from the environment at build time:

- `SCOP2FLOP_WITH_PET=auto|on|off`: whether to build the pet frontend
  (default `auto`).
- `SCOP2FLOP_PET_SYSTEM_INCLUDES=dir1:dir2`: where pet's clang looks for the C
  library headers. It defaults to the C compiler's own directories.
- `SCOP2FLOP_FETCH_DEPS=0`: fail instead of downloading osl and clan.
- `OSL_PREFIX`, `CLAN_PREFIX`: installation prefixes of osl and clan, when
  they are not in a standard location.

## Tests

`cargo test` runs:

- **unit tests** of expression parsing and counting (in `src/cexpr.rs` and
  the other modules);
- **end-to-end cases** on small kernels (`tests/kernels/`), once per available
  frontend, comparing the output with closed forms such as 3·N³ + N² for gemm
  (`tests/cases.rs`).

The cases cover:

- non-rectangular domains;
- unions with overlapping parts;
- strides;
- several SCoPs in one file;
- large parameters;
- weights;
- symbolic and partial evaluation;
- error handling.

To add a case, put a kernel in `tests/kernels/` and add a line to `CASES` in
`tests/cases.rs`.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
