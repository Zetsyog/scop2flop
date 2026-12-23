//! Find the C libraries scop2flop links against and generate their bindings.
//!
//! - barvinok (which provides isl, and pet when built with it) is found with
//!   pkg-config and is required.
//! - osl and clan are taken from an installation (OSL_PREFIX / CLAN_PREFIX,
//!   pkg-config or the compiler's search paths). If they are missing and
//!   SCOP2FLOP_FETCH_DEPS is not 0/OFF, they are downloaded and built.
//! - pet is used according to SCOP2FLOP_WITH_PET (AUTO, ON or OFF).
//! - SCOP2FLOP_PET_SYSTEM_INCLUDES (colon-separated) lists the include
//!   directories always passed to pet's clang; it defaults to the C
//!   library directories of the C compiler.

use std::collections::BTreeSet;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const OSL_REPO: &str = "https://github.com/periscop/openscop.git";
const OSL_TAG: &str = "0.9.7";
const CLAN_REPO: &str = "https://github.com/periscop/clan.git";
const CLAN_TAG: &str = "0.8.1";

#[derive(Default)]
struct Paths {
    include: Vec<PathBuf>,
    lib: Vec<PathBuf>,
}

impl Paths {
    fn extend(&mut self, other: &Paths) {
        for d in &other.include {
            if !self.include.contains(d) {
                self.include.push(d.clone());
            }
        }
        for d in &other.lib {
            if !self.lib.contains(d) {
                self.lib.push(d.clone());
            }
        }
    }
}

fn env_var(name: &str) -> Option<String> {
    println!("cargo:rerun-if-env-changed={name}");
    env::var(name).ok()
}

fn is_off(v: &str) -> bool {
    matches!(
        v.to_ascii_lowercase().as_str(),
        "0" | "off" | "no" | "false"
    )
}

fn out_dir() -> PathBuf {
    PathBuf::from(env::var("OUT_DIR").unwrap())
}

fn compiler() -> cc::Tool {
    cc::Build::new().cargo_metadata(false).get_compiler()
}

/// The directories searched by the C compiler for #include <...>.
fn compiler_include_dirs(cc: &cc::Tool) -> Vec<PathBuf> {
    let out = cc
        .to_command()
        .args(["-E", "-v", "-xc", "/dev/null"])
        .output()
        .expect("cannot run the C compiler");
    let text = String::from_utf8_lossy(&out.stderr);
    let mut dirs = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with("#include <...> search starts here:") {
            inside = true;
        } else if line.starts_with("End of search list.") {
            break;
        } else if inside {
            // macOS marks framework directories.
            let dir = line.trim().trim_end_matches(" (framework directory)");
            dirs.push(PathBuf::from(dir));
        }
    }
    dirs
}

/// Can a program including "header" and calling "func" be built and linked
/// against "libs" with the extra search paths?
fn probe(
    cc: &cc::Tool,
    name: &str,
    header: &str,
    func: &str,
    libs: &[&str],
    paths: &Paths,
) -> bool {
    let dir = out_dir().join("probe");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join(format!("{name}.c"));
    std::fs::write(
        &src,
        format!("#include <{header}>\nint main(void) {{ return (int)(long)&{func}; }}\n"),
    )
    .unwrap();
    let mut cmd = cc.to_command();
    for d in &paths.include {
        cmd.arg("-I").arg(d);
    }
    cmd.arg(&src).arg("-o").arg(dir.join(name));
    for d in &paths.lib {
        cmd.arg("-L").arg(d);
    }
    for l in libs {
        cmd.arg(format!("-l{l}"));
    }
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

fn prefix_paths(prefix: &Path) -> Paths {
    Paths {
        include: vec![prefix.join("include")],
        lib: vec![prefix.join("lib"), prefix.join("lib64")]
            .into_iter()
            .filter(|d| d.is_dir())
            .collect(),
    }
}

fn pkg_paths(name: &str) -> Option<Paths> {
    let lib = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe(name)
        .ok()?;
    Some(Paths {
        include: lib.include_paths,
        lib: lib.link_paths,
    })
}

fn run(cmd: &mut Command) {
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("cannot run {cmd:?}: {e}"));
    if !status.success() {
        panic!("command failed ({status}): {cmd:?}");
    }
}

/// Download and build one autotools package into "prefix", unless its
/// library is already installed there. A source tree left by a failed
/// attempt is never reused.
fn fetch_and_build(name: &str, repo: &str, tag: &str, prefix: &Path, configure: &[String]) {
    if prefix.join(format!("lib/lib{name}.a")).exists() {
        return;
    }
    let src = out_dir().join(format!("{name}-src"));
    let _ = std::fs::remove_dir_all(&src);
    run(Command::new("git")
        .args(["clone", "--depth", "1", "-b", tag, repo])
        .arg(&src));
    let jobs = env::var("NUM_JOBS").unwrap_or_else(|_| "1".into());
    run(Command::new("sh").arg("./autogen.sh").current_dir(&src));
    run(Command::new("sh")
        .arg("./configure")
        .arg(format!("--prefix={}", prefix.display()))
        .arg("--disable-shared")
        .args(configure)
        .current_dir(&src));
    run(Command::new("make")
        .arg(format!("-j{jobs}"))
        .current_dir(&src));
    run(Command::new("make").arg("install").current_dir(&src));
}

/// Find osl and clan, or build them. Returns their paths and whether they
/// were built here (and must be linked statically).
fn osl_clan(cc: &cc::Tool) -> (Paths, bool) {
    let mut paths = Paths::default();
    for (var, pkg) in [("OSL_PREFIX", "osl"), ("CLAN_PREFIX", "clan")] {
        if let Some(p) = env_var(var) {
            paths.extend(&prefix_paths(Path::new(&p)));
        } else if let Some(p) = pkg_paths(pkg) {
            paths.extend(&p);
        }
    }
    if probe(
        cc,
        "clan",
        "clan/clan.h",
        "clan_scop_extract",
        &["clan", "osl", "gmp"],
        &paths,
    ) {
        return (paths, false);
    }

    let fetch = env_var("SCOP2FLOP_FETCH_DEPS").is_none_or(|v| !is_off(&v));
    if !fetch {
        panic!(
            "osl and clan were not found and SCOP2FLOP_FETCH_DEPS is off; install them, \
             or set OSL_PREFIX and CLAN_PREFIX"
        );
    }
    println!("cargo:warning=osl/clan not found: they will be downloaded and built");
    let prefix = out_dir().join("deps");
    fetch_and_build("osl", OSL_REPO, OSL_TAG, &prefix, &[]);
    fetch_and_build(
        "clan",
        CLAN_REPO,
        CLAN_TAG,
        &prefix,
        &[
            "--with-osl=system".into(),
            format!("--with-osl-prefix={}", prefix.display()),
            // The static libosl needs GMP, which configure's link test of
            // -losl does not add.
            "LIBS=-lgmp".into(),
        ],
    );
    (prefix_paths(&prefix), true)
}

fn find_file(dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    dirs.iter()
        .find(|d| names.iter().any(|n| d.join(n).exists()))
        .cloned()
}

fn is_system_dir(d: &Path) -> bool {
    ["/usr/lib", "/usr/lib64", "/lib", "/lib64", "/usr/local/lib"]
        .iter()
        .any(|s| d == Path::new(s))
        || d.starts_with("/usr/lib/x86_64-linux-gnu")
        || d.starts_with("/usr/lib/aarch64-linux-gnu")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rustc-check-cfg=cfg(scop2flop_pet)");

    let cc = compiler();
    let cc_includes = compiler_include_dirs(&cc);

    // barvinok, with isl
    let barvinok = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("barvinok")
        .expect("barvinok (with its barvinok.pc) is required");
    let mut paths = Paths {
        include: barvinok.include_paths.clone(),
        lib: barvinok.link_paths.clone(),
    };

    // osl and clan
    let (oc_paths, oc_static) = osl_clan(&cc);
    paths.extend(&oc_paths);

    // pet
    let with_pet = env_var("SCOP2FLOP_WITH_PET")
        .unwrap_or_else(|| "auto".into())
        .to_ascii_lowercase();
    let mut have_pet = false;
    if !is_off(&with_pet) {
        let mut inc = barvinok.include_paths.clone();
        inc.extend(cc_includes.iter().cloned());
        let header = find_file(&inc, &["pet.h"]);
        let lib = find_file(
            &barvinok.link_paths,
            &["libpet.so", "libpet.dylib", "libpet.a"],
        );
        match (header, lib) {
            (Some(h), Some(l)) => {
                have_pet = true;
                paths.extend(&Paths { include: vec![h], lib: vec![l] });
            }
            _ if with_pet == "on" => panic!(
                "SCOP2FLOP_WITH_PET=ON but pet was not found (build barvinok with --with-pet=bundled)"
            ),
            _ => {}
        }
    }
    if have_pet {
        println!("cargo:rustc-cfg=scop2flop_pet");
        let sys = env_var("SCOP2FLOP_PET_SYSTEM_INCLUDES")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                cc_includes
                    .iter()
                    .filter(|d| d.join("stdio.h").exists())
                    .map(|d| d.to_string_lossy().into_owned())
                    .filter(|d| !d.contains("/gcc/") && !d.contains("/clang/"))
                    .collect::<Vec<_>>()
                    .join(":")
            });
        println!("cargo:rustc-env=SCOP2FLOP_PET_SYSTEM_INCLUDES={sys}");
    }

    // Link. Dependents come before their dependencies.
    let mut rpath = BTreeSet::new();
    for d in &paths.lib {
        println!("cargo:rustc-link-search=native={}", d.display());
        if !is_system_dir(d) {
            rpath.insert(d.clone());
        }
    }
    if have_pet {
        println!("cargo:rustc-link-lib=pet");
    }
    let kind = if oc_static { "static=" } else { "" };
    println!("cargo:rustc-link-lib={kind}clan");
    println!("cargo:rustc-link-lib={kind}osl");
    for l in &barvinok.libs {
        println!("cargo:rustc-link-lib={l}");
    }
    println!("cargo:rustc-link-lib=gmp");
    // barvinok and NTL are C++.
    let cxx = if env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        "c++"
    } else {
        "stdc++"
    };
    println!("cargo:rustc-link-lib={cxx}");
    for d in rpath {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", d.display());
    }

    // Bindings.
    let mut builder = bindgen::Builder::default()
        .header("wrapper.h")
        .allowlist_function("(isl|osl|clan|pet|barvinok)_.*")
        .allowlist_var("pet_options_args")
        .allowlist_var("ISL_ARG_ALL")
        .blocklist_type("FILE")
        .blocklist_type("_IO_FILE")
        .raw_line("pub use libc::FILE;")
        .default_enum_style(bindgen::EnumVariation::Consts)
        .prepend_enum_name(false)
        .layout_tests(false)
        .generate_comments(false)
        .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()));
    for d in &paths.include {
        builder = builder.clang_arg(format!("-I{}", d.display()));
    }
    if have_pet {
        builder = builder.clang_arg("-DSCOP2FLOP_HAVE_PET");
    }
    builder
        .generate()
        .expect("cannot generate the bindings")
        .write_to_file(out_dir().join("bindings.rs"))
        .expect("cannot write the bindings");
}
