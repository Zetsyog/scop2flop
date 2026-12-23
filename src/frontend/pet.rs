//! pet frontend: SCoPs are extracted by pet (clang based), which provides
//! isl domains and typed expression trees directly.
//!
//! pet is optional: [`available`] says whether it was built in.

#[cfg(scop2flop_pet)]
pub use imp::{ctx_alloc, extract};

pub fn available() -> bool {
    cfg!(scop2flop_pet)
}

#[cfg(not(scop2flop_pet))]
pub fn ctx_alloc(_opts: &crate::options::Options) -> crate::isl::Ctx {
    crate::isl::Ctx::new()
}

#[cfg(not(scop2flop_pet))]
pub fn extract<'c>(
    _ctx: &'c crate::isl::Ctx,
    _opts: &crate::options::Options,
    _prog: &mut super::Program<'c>,
) -> Result<(), ()> {
    eprintln!("scop2flop: this build does not include the pet frontend");
    Err(())
}

#[cfg(scop2flop_pet)]
mod imp {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};

    use super::super::{no_scop_message, Program, Stmt};
    use crate::ast::{self, Node, Opcode, Type};
    use crate::ffi;
    use crate::isl::{Ctx, Set};
    use crate::ops::Ops;
    use crate::options::Options;

    /// Colon-separated list of system include directories set at build time
    /// (pet's in-process clang may not find the C library headers).
    const SYSTEM_INCLUDES: &str = env!("SCOP2FLOP_PET_SYSTEM_INCLUDES");

    /// The isl context pet needs, created with pet's options.
    pub fn ctx_alloc(opts: &Options) -> Ctx {
        let mut args: Vec<&str> = vec!["scop2flop"];
        for i in &opts.includes {
            args.extend(["-I", i]);
        }
        for dir in SYSTEM_INCLUDES.split(':').filter(|d| !d.is_empty()) {
            args.extend(["-I", dir]);
        }
        for d in &opts.defines {
            args.extend(["-D", d]);
        }
        let owned: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
        // isl's argument parser compacts argv in place: it gets its own array.
        let mut argv: Vec<*mut c_char> = owned.iter().map(|a| a.as_ptr() as *mut c_char).collect();
        argv.push(std::ptr::null_mut());
        // SAFETY: argv is a NULL-terminated array of strings that outlive the
        // call; the options are handed over to the context.
        unsafe {
            let popts = ffi::pet_options_new_with_defaults();
            ffi::pet_options_parse(
                popts,
                owned.len() as c_int,
                argv.as_mut_ptr(),
                ffi::ISL_ARG_ALL,
            );
            let ctx = ffi::isl_ctx_alloc_with_options(&raw mut ffi::pet_options_args, popts.cast());
            ffi::pet_options_set_autodetect(ctx, opts.autodetect as c_int);
            Ctx::from_raw(ctx)
        }
    }

    struct State<'a, 'c> {
        ctx: &'c Ctx,
        opts: &'a Options,
        prog: &'a mut Program<'c>,
        /// source text, for statement locations
        src: &'a [u8],
        scop_index: usize,
        error: bool,
    }

    /// # Safety
    /// "s" must be a valid NUL-terminated string.
    unsafe fn cstr<'a>(s: *const c_char) -> std::borrow::Cow<'a, str> {
        CStr::from_ptr(s).to_string_lossy()
    }

    /// Classify a C type name as integer or floating-point.
    ///
    /// # Safety
    /// "scop" must be a valid scop.
    unsafe fn classify_type(name: &str, scop: *mut ffi::pet_scop, depth: u32) -> Type {
        if name.contains("float") || name.contains("double") {
            return Type::Float;
        }
        const INTS: &[&str] = &[
            "int", "char", "short", "long", "unsigned", "signed", "size_t", "_Bool", "bool",
        ];
        if INTS.iter().any(|i| name.contains(i)) {
            return Type::Int;
        }
        // A typedef declared in the scop.
        if depth < 8 {
            let scop = &*scop;
            for i in 0..scop.n_type.max(0) as usize {
                let t = &**scop.types.add(i);
                if cstr(t.name) == name {
                    return classify_type(
                        &cstr(t.definition),
                        scop as *const _ as *mut _,
                        depth + 1,
                    );
                }
            }
        }
        Type::Float
    }

    /// # Safety
    /// "expr" must be an access expression of "scop".
    unsafe fn access_type(expr: *mut ffi::pet_expr, scop: *mut ffi::pet_scop) -> Type {
        if ffi::pet_expr_is_affine(expr) == ffi::isl_bool_true {
            return Type::Int; // iterators, parameters and affine combinations
        }
        let id = ffi::pet_expr_access_get_id(expr);
        if id.is_null() {
            return Type::Int;
        }
        let mut ty = Type::Float;
        let s = &*scop;
        for i in 0..s.n_array.max(0) as usize {
            let array = &**s.arrays.add(i);
            let aid = ffi::isl_set_get_tuple_id(array.extent);
            let matched = aid == id;
            ffi::isl_id_free(aid);
            if matched {
                ty = classify_type(&cstr(array.element_type), scop, 0);
                break;
            }
        }
        ffi::isl_id_free(id);
        ty
    }

    /// # Safety
    /// "expr" must have an argument at "pos".
    unsafe fn arg(expr: *mut ffi::pet_expr, pos: c_int, scop: *mut ffi::pet_scop) -> Node {
        let a = ffi::pet_expr_get_arg(expr, pos);
        let n = translate(a, scop);
        ffi::pet_expr_free(a);
        n.unwrap_or_else(|| Node::lit(Type::Int))
    }

    /// # Safety
    /// "expr" must be an operation expression of "scop".
    unsafe fn translate_op(expr: *mut ffi::pet_expr, scop: *mut ffi::pet_scop) -> Option<Node> {
        let a = |i| arg(expr, i, scop);
        let assign = |op| Some(Node::assign(op, a(0), a(1)));
        let binary = |op| Some(Node::binary(op, a(0), a(1)));
        match ffi::pet_expr_op_get_type(expr) {
            ffi::pet_op_assume | ffi::pet_op_kill => None,
            ffi::pet_op_assign => assign(Opcode::Assign),
            ffi::pet_op_add_assign => assign(Opcode::Add),
            ffi::pet_op_sub_assign => assign(Opcode::Sub),
            ffi::pet_op_mul_assign => assign(Opcode::Mul),
            ffi::pet_op_div_assign => assign(Opcode::Div),
            ffi::pet_op_and_assign | ffi::pet_op_xor_assign | ffi::pet_op_or_assign => {
                assign(Opcode::Bit)
            }
            ffi::pet_op_add => binary(Opcode::Add),
            ffi::pet_op_sub => binary(Opcode::Sub),
            ffi::pet_op_mul => binary(Opcode::Mul),
            ffi::pet_op_div => binary(Opcode::Div),
            ffi::pet_op_mod => binary(Opcode::Mod),
            ffi::pet_op_shl
            | ffi::pet_op_shr
            | ffi::pet_op_and
            | ffi::pet_op_xor
            | ffi::pet_op_or => binary(Opcode::Bit),
            ffi::pet_op_eq
            | ffi::pet_op_ne
            | ffi::pet_op_le
            | ffi::pet_op_ge
            | ffi::pet_op_lt
            | ffi::pet_op_gt => binary(Opcode::Cmp),
            ffi::pet_op_land | ffi::pet_op_lor => binary(Opcode::Logic),
            ffi::pet_op_minus => Some(Node::unary(Opcode::Neg, a(0))),
            ffi::pet_op_not | ffi::pet_op_lnot => Some(Node::unary(Opcode::Not, a(0))),
            ffi::pet_op_address_of => Some(Node::unary(Opcode::Addr, a(0))),
            ffi::pet_op_post_inc
            | ffi::pet_op_post_dec
            | ffi::pet_op_pre_inc
            | ffi::pet_op_pre_dec => Some(Node::incdec(a(0))),
            ffi::pet_op_cond => Some(Node::cond(a(0), a(1), a(2))),
            _ => {
                // Unknown operator: keep the operands' operations.
                let mut n: Option<Node> = None;
                for i in 0..ffi::pet_expr_get_n_arg(expr) {
                    let x = a(i);
                    n = Some(match n {
                        Some(n) => Node::comma(n, x),
                        None => x,
                    });
                }
                n
            }
        }
    }

    /// Translate a pet expression; returns None for expressions that do not
    /// perform computations (kills, assumptions).
    ///
    /// # Safety
    /// "expr" must be an expression of "scop".
    unsafe fn translate(expr: *mut ffi::pet_expr, scop: *mut ffi::pet_scop) -> Option<Node> {
        match ffi::pet_expr_get_type(expr) {
            ffi::pet_expr_access => Some(Node::var("access", access_type(expr, scop))),
            ffi::pet_expr_call => {
                let n = ffi::pet_expr_get_n_arg(expr);
                let args = (0..n).map(|i| arg(expr, i, scop)).collect();
                Some(Node::call(&cstr(ffi::pet_expr_call_get_name(expr)), args))
            }
            // pet does not expose the target type of a cast; casts in
            // numerical kernels are overwhelmingly to floating-point types.
            ffi::pet_expr_cast => Some(Node::cast(Type::Float, arg(expr, 0, scop))),
            ffi::pet_expr_int => Some(Node::lit(Type::Int)),
            ffi::pet_expr_double => Some(Node::lit(Type::Float)),
            ffi::pet_expr_op => translate_op(expr, scop),
            _ => None,
        }
    }

    struct CountCtx<'a> {
        scop: *mut ffi::pet_scop,
        opts: &'a Options,
        ctx: &'a Ctx,
        ops: Ops,
    }

    unsafe extern "C" fn count_expr(expr: *mut ffi::pet_expr, user: *mut c_void) -> c_int {
        let c = &mut *(user as *mut CountCtx);
        if let Some(n) = translate(expr, c.scop) {
            ast::count(&n, &c.opts.count, &c.opts.weights, c.ctx, &mut c.ops);
        }
        0
    }

    /// The source text of a statement, on one line.
    fn stmt_text(src: &[u8], start: usize, end: usize) -> String {
        if start >= end || end > src.len() {
            return String::new();
        }
        let t = &src[start..end];
        let t = &t[..t.iter().position(|&c| c == 0).unwrap_or(t.len())];
        // Collapse whitespace so that the text fits on one line.
        let mut out = Vec::with_capacity(t.len());
        let mut space = false;
        for &c in t {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                space = !out.is_empty();
            } else {
                if space {
                    out.push(b' ');
                }
                space = false;
                out.push(c);
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    unsafe extern "C" fn collect(
        p: *mut ffi::isl_printer,
        scop: *mut ffi::pet_scop,
        user: *mut c_void,
    ) -> *mut ffi::isl_printer {
        let st = &mut *(user as *mut State);
        let index = st.scop_index;
        st.scop_index += 1;
        if scop.is_null() {
            st.error = true;
            return p;
        }
        let sc = &*scop;
        for i in 0..sc.n_stmt.max(0) as usize {
            let stmt = *sc.stmts.add(i);
            if ffi::pet_stmt_is_kill(stmt) != 0 {
                continue;
            }
            let stmt = &*stmt;

            let mut c = CountCtx {
                scop,
                opts: st.opts,
                ctx: st.ctx,
                ops: Ops::default(),
            };
            ffi::pet_tree_foreach_expr(
                stmt.body,
                Some(count_expr),
                (&mut c as *mut CountCtx).cast(),
            );

            let mut domain = Set::from_raw(ffi::isl_set_copy(stmt.domain));
            let mut approximate = false;
            if domain.is_wrapping() {
                // Statement with data-dependent arguments (dynamic control):
                // count every instance of the enclosing iteration domain.
                domain = domain.unwrap().domain();
                approximate = true;
            }
            domain = domain.intersect_params(Set::from_raw(ffi::isl_set_copy(sc.context)));

            let name = ffi::isl_set_get_tuple_name(stmt.domain);
            let name = if name.is_null() {
                "?".into()
            } else {
                cstr(name)
            };
            let start = ffi::pet_loc_get_start(stmt.loc) as usize;
            let end = ffi::pet_loc_get_end(stmt.loc) as usize;
            st.prog.push(Stmt {
                label: format!("S{index}.{name}"),
                text: stmt_text(st.src, start, end),
                domain,
                ops: c.ops,
                approximate,
            });
        }
        let p = ffi::pet_scop_print_original(scop, p);
        ffi::pet_scop_free(scop);
        p
    }

    /// The context must come from [`ctx_alloc`].
    pub fn extract<'c>(ctx: &'c Ctx, opts: &Options, prog: &mut Program<'c>) -> Result<(), ()> {
        let Ok(src) = std::fs::read(&opts.input) else {
            eprintln!("scop2flop: cannot read {}", opts.input);
            return Err(());
        };
        let path = CString::new(opts.input.as_str()).map_err(|_| ())?;
        let mut st = State {
            ctx,
            opts,
            prog,
            src: &src,
            scop_index: 0,
            error: false,
        };
        // pet_transform_C_source visits every SCoP of the file; the rewritten
        // source it produces is discarded.
        // SAFETY: the callback gets "st", which outlives the call.
        let r = unsafe {
            let sink = libc::tmpfile();
            if sink.is_null() {
                eprintln!("scop2flop: cannot create a temporary file");
                return Err(());
            }
            let r = ffi::pet_transform_C_source(
                ctx.as_ptr(),
                path.as_ptr(),
                sink,
                Some(collect),
                (&mut st as *mut State).cast(),
            );
            libc::fclose(sink);
            r
        };
        if r < 0 || st.error {
            eprintln!("scop2flop: pet failed to extract SCoPs from {}", opts.input);
            return Err(());
        }
        if st.scop_index == 0 {
            eprintln!("{}", no_scop_message(&opts.input, opts.autodetect));
            return Err(());
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::stmt_text;

        #[test]
        fn collapses_whitespace() {
            let src = b"  x[i] =\n\t  y[i]  ;  ";
            assert_eq!(stmt_text(src, 0, src.len()), "x[i] = y[i] ;");
            assert_eq!(stmt_text(src, 3, 2), "");
        }
    }
}
