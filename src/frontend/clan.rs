//! Clan frontend: SCoPs are extracted by Clan into OpenScop; domains are
//! converted to isl sets and statement bodies, which OpenScop only stores as
//! text, are parsed by cexpr.

use std::ffi::{c_char, CStr, CString};
use std::ptr;

use super::{no_scop_message, Program, Stmt};
use crate::ast::{self, Type};
use crate::cexpr;
use crate::ffi;
use crate::isl::{self, BasicSet, Ctx, Mat, Set, Space, Val};
use crate::ops::Ops;
use crate::options::Options;
use crate::symtab::Symtab;

/// # Safety
/// "s" must be a valid NUL-terminated string.
unsafe fn cstr(s: *const c_char) -> String {
    CStr::from_ptr(s).to_string_lossy().into_owned()
}

/// The i-th string of an osl_strings.
///
/// # Safety
/// "strings" must hold more than "i" strings.
unsafe fn osl_string(strings: *mut ffi::osl_strings, i: usize) -> String {
    cstr(*(*strings).string.add(i))
}

fn osl_int_to_isl_val<'c>(ctx: &'c Ctx, precision: i32, v: ffi::osl_int_t) -> Val<'c> {
    // SAFETY: the buffer is large enough for the printed value.
    unsafe {
        // OSL pads single and double precision values to four characters.
        let size = (ffi::osl_int_size_in_base_10(precision, v) + 8).max(32);
        let mut buf = vec![0u8; size];
        ffi::osl_int_sprint(buf.as_mut_ptr().cast(), precision, v);
        let s = CStr::from_bytes_until_nul(&buf).unwrap().to_string_lossy();
        Val::read(ctx, s.trim_start_matches(' '))
    }
}

/// Convert one part of an OpenScop relation (without its "next" parts)
/// whose columns are [eq/ineq | output dims | locals | params | constant]
/// into a basic set in "space". Locals become existentially quantified
/// variables.
///
/// # Safety
/// "r" must be a valid relation.
unsafe fn osl_part_to_isl<'c>(
    ctx: &'c Ctx,
    r: *mut ffi::osl_relation,
    space: Space<'c>,
) -> BasicSet<'c> {
    let r = &*r;
    let rows = r.nb_rows.max(0) as usize;
    let row = |i: usize| *r.m.add(i);
    let is_eq = |i: usize| ffi::osl_int_zero(r.precision, *row(i)) != 0;
    let n_eq = (0..rows).filter(|&i| is_eq(i)).count();
    let n_ineq = rows - n_eq;
    let ncols = (r.nb_columns - 1).max(0);
    let mut eq = Mat::alloc(ctx, n_eq as u32, ncols as u32);
    let mut ineq = Mat::alloc(ctx, n_ineq as u32, ncols as u32);
    let (mut ie, mut ii) = (0, 0);
    for i in 0..rows {
        let (m, k) = if is_eq(i) {
            ie += 1;
            (&mut eq, ie - 1)
        } else {
            ii += 1;
            (&mut ineq, ii - 1)
        };
        for j in 0..ncols {
            let v = osl_int_to_isl_val(ctx, r.precision, *row(i).add(1 + j as usize));
            let old = std::mem::replace(m, Mat::from_raw(ptr::null_mut()));
            *m = old.set_element_val(k, j, v);
        }
    }
    BasicSet::from_constraint_matrices(
        space,
        eq,
        ineq,
        [
            isl::isl_dim_set,
            isl::isl_dim_div,
            isl::isl_dim_param,
            isl::isl_dim_cst,
        ],
    )
}

/// Convert a (union of) OpenScop relation(s) to an isl set in "space".
///
/// # Safety
/// "r" must be null or a valid relation list.
unsafe fn osl_to_isl_set<'c>(
    ctx: &'c Ctx,
    mut r: *mut ffi::osl_relation,
    space: Space<'c>,
) -> Set<'c> {
    let mut set = Set::empty(space.clone());
    while !r.is_null() {
        if (*r).nb_input_dims > 0 {
            eprintln!("scop2flop: unexpected input dimensions in domain");
            return Set::from_raw(ptr::null_mut());
        }
        let bset = osl_part_to_isl(ctx, r, space.clone());
        set = set.union(Set::from_basic_set(bset));
        r = (*r).next;
    }
    set.coalesce()
}

fn name_params<'c>(mut space: Space<'c>, names: &[String]) -> Space<'c> {
    for (i, n) in names.iter().enumerate() {
        space = space.set_dim_name(isl::isl_dim_param, i as u32, n);
    }
    space
}

/// # Safety
/// "scop" must be a valid scop.
unsafe fn extract_scop<'c>(
    ctx: &'c Ctx,
    opts: &Options,
    scop: *mut ffi::osl_scop,
    scop_index: usize,
    st: &mut Symtab,
    prog: &mut Program<'c>,
) -> Result<(), ()> {
    let nparam = ffi::osl_scop_get_nb_parameters(scop).max(0) as usize;
    let params: Vec<String> = if nparam > 0 {
        let strings = (*(*scop).parameters).data as *mut ffi::osl_strings;
        (0..nparam).map(|i| osl_string(strings, i)).collect()
    } else {
        Vec::new()
    };
    for p in &params {
        st.set(p, Type::Int);
    }

    let context = if (*scop).context.is_null() {
        None
    } else {
        let space = name_params(Space::set_alloc(ctx, nparam as u32, 0), &params);
        let c = osl_to_isl_set(ctx, (*scop).context, space).params();
        if c.is_null() {
            return Err(());
        }
        Some(c)
    };

    let mut index = 0;
    let mut stmt = (*scop).statement;
    while !stmt.is_null() {
        let s = &*stmt;
        stmt = s.next;
        let label = format!("S{scop_index}.{index}");
        index += 1;
        let body = ffi::osl_generic_lookup(s.extension, c"body".as_ptr()) as *mut ffi::osl_body;
        if body.is_null()
            || (*body).expression.is_null()
            || (*(*(*body).expression).string).is_null()
        {
            eprintln!("scop2flop: {label} has no body, skipping it");
            continue;
        }
        let body = &*body;
        let text = osl_string(body.expression, 0);
        let niter = ffi::osl_statement_get_nb_iterators(stmt_ptr(s)).max(0) as usize;
        let iters: Vec<String> = (0..niter).map(|i| osl_string(body.iterators, i)).collect();
        for it in &iters {
            st.set(it, Type::Int);
        }

        let node = match cexpr::parse(&text, st) {
            Ok(n) => n,
            Err(e) => {
                eprintln!("scop2flop: cannot parse {label} \"{text}\": {e}");
                return Err(());
            }
        };

        let mut space = name_params(Space::set_alloc(ctx, nparam as u32, niter as u32), &params);
        for (i, it) in iters.iter().enumerate() {
            space = space.set_dim_name(isl::isl_dim_set, i as u32, it);
        }
        let mut domain = osl_to_isl_set(ctx, s.domain, space);
        if let Some(c) = &context {
            domain = domain.intersect_params(c.clone());
        }
        if domain.is_null() {
            return Err(());
        }

        let mut ops = Ops::default();
        ast::count(&node, &opts.count, &opts.weights, ctx, &mut ops);
        prog.push(Stmt {
            label,
            text,
            domain,
            ops,
            approximate: false,
        });
    }
    Ok(())
}

fn stmt_ptr(s: &ffi::osl_statement) -> *mut ffi::osl_statement {
    s as *const _ as *mut ffi::osl_statement
}

pub fn extract<'c>(ctx: &'c Ctx, opts: &Options, prog: &mut Program<'c>) -> Result<(), ()> {
    let Ok(src) = std::fs::read(&opts.input) else {
        eprintln!("scop2flop: cannot read {}", opts.input);
        return Err(());
    };
    let mut st = Symtab::new();
    st.scan(&src);
    drop(src);

    let path = CString::new(opts.input.as_str()).map_err(|_| ())?;
    // SAFETY: plain calls into libc and clan with valid arguments; the scop
    // list is freed once converted.
    unsafe {
        let input = libc::fopen(path.as_ptr(), c"r".as_ptr());
        if input.is_null() {
            eprintln!("scop2flop: cannot open {}", opts.input);
            return Err(());
        }
        let clan_opts = ffi::clan_options_malloc();
        (*clan_opts).name = libc::strdup(path.as_ptr());
        (*clan_opts).autoscop = opts.autodetect as i32;
        let scops = ffi::clan_scop_extract(input, clan_opts);
        libc::fclose(input);
        ffi::clan_options_free(clan_opts);

        if scops.is_null() {
            eprintln!("{}", no_scop_message(&opts.input, opts.autodetect));
            return Err(());
        }

        let mut r = Ok(());
        let mut scop = scops;
        let mut index = 0;
        while !scop.is_null() && r.is_ok() {
            r = extract_scop(ctx, opts, scop, index, &mut st, prog);
            index += 1;
            scop = (*scop).next;
        }
        ffi::osl_scop_free(scops);
        r
    }
}
