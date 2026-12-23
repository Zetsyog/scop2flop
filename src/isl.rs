//! Safe owning wrappers over the isl and barvinok functions scop2flop uses.
//!
//! Each wrapper owns one reference to an isl object and frees it on drop.
//! Methods taking `self` correspond to `__isl_take` arguments, methods taking
//! `&self` to `__isl_keep` ones. As in isl, a failed operation yields a null
//! object, which every later operation propagates; check with `is_null`.

use std::ffi::{c_char, c_void, CStr, CString};
use std::marker::PhantomData;
use std::mem::ManuallyDrop;

use crate::ffi;

pub use ffi::isl_dim_type as DimType;
pub use ffi::{isl_dim_cst, isl_dim_div, isl_dim_param, isl_dim_set};

/// An isl context. Every object created from it borrows it.
pub struct Ctx {
    ptr: *mut ffi::isl_ctx,
}

impl Ctx {
    pub fn new() -> Ctx {
        // SAFETY: isl_ctx_alloc has no preconditions.
        let ptr = unsafe { ffi::isl_ctx_alloc() };
        assert!(!ptr.is_null(), "cannot allocate an isl context");
        Ctx { ptr }
    }

    /// Take ownership of a context allocated elsewhere (such as one with pet
    /// options).
    ///
    /// # Safety
    /// "ptr" must be a valid isl_ctx that nothing else frees.
    pub unsafe fn from_raw(ptr: *mut ffi::isl_ctx) -> Ctx {
        assert!(!ptr.is_null(), "cannot allocate an isl context");
        Ctx { ptr }
    }

    pub fn as_ptr(&self) -> *mut ffi::isl_ctx {
        self.ptr
    }
}

impl Default for Ctx {
    fn default() -> Self {
        Ctx::new()
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        // SAFETY: we own the context and every object borrowing it is gone.
        unsafe { ffi::isl_ctx_free(self.ptr) };
    }
}

fn is_true(b: ffi::isl_bool) -> bool {
    b == ffi::isl_bool_true
}

/// Copy a C string returned by isl and free it.
///
/// # Safety
/// "s" must be null or a string allocated with malloc that the caller owns.
unsafe fn take_string(s: *mut c_char) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let r = CStr::from_ptr(s).to_string_lossy().into_owned();
    libc::free(s.cast());
    Some(r)
}

/// Copy a C string owned by isl.
///
/// # Safety
/// "s" must be null or a valid NUL-terminated string.
unsafe fn borrow_string(s: *const c_char) -> Option<String> {
    (!s.is_null()).then(|| CStr::from_ptr(s).to_string_lossy().into_owned())
}

fn cstring(s: &str) -> CString {
    CString::new(s).expect("string with a NUL byte")
}

macro_rules! isl_object {
    ($name:ident, $raw:ident, $copy:ident, $free:ident) => {
        pub struct $name<'c> {
            ptr: *mut ffi::$raw,
            _ctx: PhantomData<&'c Ctx>,
        }

        #[allow(dead_code)]
        impl<'c> $name<'c> {
            /// # Safety
            /// "ptr" must be null or an object of the right type, from a
            /// context that outlives 'c, whose reference is given to us.
            pub unsafe fn from_raw(ptr: *mut ffi::$raw) -> Self {
                $name {
                    ptr,
                    _ctx: PhantomData,
                }
            }

            pub fn as_ptr(&self) -> *mut ffi::$raw {
                self.ptr
            }

            /// Give up ownership, for an `__isl_take` argument.
            pub fn into_raw(self) -> *mut ffi::$raw {
                ManuallyDrop::new(self).ptr
            }

            pub fn is_null(&self) -> bool {
                self.ptr.is_null()
            }
        }

        impl Clone for $name<'_> {
            fn clone(&self) -> Self {
                // SAFETY: copying a valid (or null) object.
                unsafe { Self::from_raw(ffi::$copy(self.ptr)) }
            }
        }

        impl Drop for $name<'_> {
            fn drop(&mut self) {
                // SAFETY: we own one reference; isl accepts null.
                unsafe { ffi::$free(self.ptr) };
            }
        }
    };
}

isl_object!(Val, isl_val, isl_val_copy, isl_val_free);
isl_object!(Space, isl_space, isl_space_copy, isl_space_free);
isl_object!(Mat, isl_mat, isl_mat_copy, isl_mat_free);
isl_object!(
    BasicSet,
    isl_basic_set,
    isl_basic_set_copy,
    isl_basic_set_free
);
isl_object!(Set, isl_set, isl_set_copy, isl_set_free);
isl_object!(Map, isl_map, isl_map_copy, isl_map_free);
isl_object!(Point, isl_point, isl_point_copy, isl_point_free);
isl_object!(
    PwQp,
    isl_pw_qpolynomial,
    isl_pw_qpolynomial_copy,
    isl_pw_qpolynomial_free
);
isl_object!(
    Qp,
    isl_qpolynomial,
    isl_qpolynomial_copy,
    isl_qpolynomial_free
);

// SAFETY (for all methods below): the arguments are valid or null objects
// owned as the isl signatures require; `into_raw` hands over the references
// isl takes.

impl<'c> Val<'c> {
    pub fn zero(ctx: &'c Ctx) -> Self {
        unsafe { Val::from_raw(ffi::isl_val_zero(ctx.ptr)) }
    }

    pub fn from_u64(ctx: &'c Ctx, n: u64) -> Self {
        unsafe { Val::from_raw(ffi::isl_val_int_from_ui(ctx.ptr, n as _)) }
    }

    /// Parse an integer or rational number.
    pub fn read(ctx: &'c Ctx, s: &str) -> Self {
        let s = cstring(s);
        unsafe { Val::from_raw(ffi::isl_val_read_from_str(ctx.ptr, s.as_ptr())) }
    }

    pub fn add(self, other: Val<'c>) -> Self {
        unsafe { Val::from_raw(ffi::isl_val_add(self.into_raw(), other.into_raw())) }
    }

    pub fn div(self, other: Val<'c>) -> Self {
        unsafe { Val::from_raw(ffi::isl_val_div(self.into_raw(), other.into_raw())) }
    }

    pub fn mul_u64(self, n: u64) -> Self {
        unsafe { Val::from_raw(ffi::isl_val_mul_ui(self.into_raw(), n as _)) }
    }

    pub fn lt(&self, other: &Val) -> bool {
        unsafe { is_true(ffi::isl_val_lt(self.ptr, other.ptr)) }
    }

    pub fn gt(&self, other: &Val) -> bool {
        unsafe { is_true(ffi::isl_val_gt(self.ptr, other.ptr)) }
    }

    pub fn is_zero(&self) -> bool {
        unsafe { is_true(ffi::isl_val_is_zero(self.ptr)) }
    }

    pub fn is_nan(&self) -> bool {
        unsafe { is_true(ffi::isl_val_is_nan(self.ptr)) }
    }

    pub fn is_infty(&self) -> bool {
        unsafe { is_true(ffi::isl_val_is_infty(self.ptr)) }
    }

    pub fn is_neginfty(&self) -> bool {
        unsafe { is_true(ffi::isl_val_is_neginfty(self.ptr)) }
    }

    pub fn to_str(&self) -> Option<String> {
        unsafe { take_string(ffi::isl_val_to_str(self.ptr)) }
    }
}

impl<'c> Space<'c> {
    /// A set space with "nparam" parameters and "dim" set dimensions.
    pub fn set_alloc(ctx: &'c Ctx, nparam: u32, dim: u32) -> Self {
        unsafe { Space::from_raw(ffi::isl_space_set_alloc(ctx.ptr, nparam, dim)) }
    }

    pub fn set_dim_name(self, ty: DimType, pos: u32, name: &str) -> Self {
        let name = cstring(name);
        unsafe {
            Space::from_raw(ffi::isl_space_set_dim_name(
                self.into_raw(),
                ty,
                pos,
                name.as_ptr(),
            ))
        }
    }

    pub fn params(self) -> Self {
        unsafe { Space::from_raw(ffi::isl_space_params(self.into_raw())) }
    }
}

impl<'c> Mat<'c> {
    pub fn alloc(ctx: &'c Ctx, rows: u32, cols: u32) -> Self {
        unsafe { Mat::from_raw(ffi::isl_mat_alloc(ctx.ptr, rows, cols)) }
    }

    pub fn set_element_val(self, row: i32, col: i32, v: Val<'c>) -> Self {
        unsafe {
            Mat::from_raw(ffi::isl_mat_set_element_val(
                self.into_raw(),
                row,
                col,
                v.into_raw(),
            ))
        }
    }
}

impl<'c> BasicSet<'c> {
    /// Columns of "eq" and "ineq" are ordered as given by c1..c4.
    pub fn from_constraint_matrices(
        space: Space<'c>,
        eq: Mat<'c>,
        ineq: Mat<'c>,
        c: [DimType; 4],
    ) -> Self {
        unsafe {
            BasicSet::from_raw(ffi::isl_basic_set_from_constraint_matrices(
                space.into_raw(),
                eq.into_raw(),
                ineq.into_raw(),
                c[0],
                c[1],
                c[2],
                c[3],
            ))
        }
    }
}

impl<'c> Set<'c> {
    pub fn empty(space: Space<'c>) -> Self {
        unsafe { Set::from_raw(ffi::isl_set_empty(space.into_raw())) }
    }

    pub fn universe(space: Space<'c>) -> Self {
        unsafe { Set::from_raw(ffi::isl_set_universe(space.into_raw())) }
    }

    pub fn from_basic_set(b: BasicSet<'c>) -> Self {
        unsafe { Set::from_raw(ffi::isl_set_from_basic_set(b.into_raw())) }
    }

    pub fn union(self, other: Set<'c>) -> Self {
        unsafe { Set::from_raw(ffi::isl_set_union(self.into_raw(), other.into_raw())) }
    }

    pub fn coalesce(self) -> Self {
        unsafe { Set::from_raw(ffi::isl_set_coalesce(self.into_raw())) }
    }

    pub fn params(self) -> Self {
        unsafe { Set::from_raw(ffi::isl_set_params(self.into_raw())) }
    }

    pub fn intersect_params(self, params: Set<'c>) -> Self {
        unsafe {
            Set::from_raw(ffi::isl_set_intersect_params(
                self.into_raw(),
                params.into_raw(),
            ))
        }
    }

    pub fn fix_val(self, ty: DimType, pos: u32, v: Val<'c>) -> Self {
        unsafe { Set::from_raw(ffi::isl_set_fix_val(self.into_raw(), ty, pos, v.into_raw())) }
    }

    pub fn is_wrapping(&self) -> bool {
        unsafe { is_true(ffi::isl_set_is_wrapping(self.ptr)) }
    }

    pub fn unwrap(self) -> Map<'c> {
        unsafe { Map::from_raw(ffi::isl_set_unwrap(self.into_raw())) }
    }

    /// Number of dimensions of type "ty" (0 on error).
    pub fn dim(&self, ty: DimType) -> u32 {
        let n = unsafe { ffi::isl_set_dim(self.ptr, ty) };
        n.max(0) as u32
    }

    pub fn dim_name(&self, ty: DimType, pos: u32) -> Option<String> {
        unsafe { borrow_string(ffi::isl_set_get_dim_name(self.ptr, ty, pos)) }
    }

    /// The number of elements, as a piecewise quasi-polynomial in the
    /// parameters (barvinok).
    pub fn card(self) -> PwQp<'c> {
        unsafe { PwQp::from_raw(ffi::isl_set_card(self.into_raw())) }
    }
}

impl<'c> Map<'c> {
    pub fn domain(self) -> Set<'c> {
        unsafe { Set::from_raw(ffi::isl_map_domain(self.into_raw())) }
    }
}

impl<'c> Point<'c> {
    pub fn zero(space: Space<'c>) -> Self {
        unsafe { Point::from_raw(ffi::isl_point_zero(space.into_raw())) }
    }

    pub fn set_coordinate_val(self, ty: DimType, pos: i32, v: Val<'c>) -> Self {
        unsafe {
            Point::from_raw(ffi::isl_point_set_coordinate_val(
                self.into_raw(),
                ty,
                pos,
                v.into_raw(),
            ))
        }
    }
}

impl<'c> PwQp<'c> {
    pub fn add(self, other: PwQp<'c>) -> Self {
        unsafe {
            PwQp::from_raw(ffi::isl_pw_qpolynomial_add(
                self.into_raw(),
                other.into_raw(),
            ))
        }
    }

    pub fn scale_val(self, v: Val<'c>) -> Self {
        unsafe {
            PwQp::from_raw(ffi::isl_pw_qpolynomial_scale_val(
                self.into_raw(),
                v.into_raw(),
            ))
        }
    }

    pub fn coalesce(self) -> Self {
        unsafe { PwQp::from_raw(ffi::isl_pw_qpolynomial_coalesce(self.into_raw())) }
    }

    pub fn domain_space(&self) -> Space<'c> {
        unsafe { Space::from_raw(ffi::isl_pw_qpolynomial_get_domain_space(self.ptr)) }
    }

    /// Position of the dimension called "name", or -1.
    pub fn find_dim_by_name(&self, ty: DimType, name: &str) -> i32 {
        let name = cstring(name);
        unsafe { ffi::isl_pw_qpolynomial_find_dim_by_name(self.ptr, ty, name.as_ptr()) }
    }

    pub fn eval(self, pt: Point<'c>) -> Val<'c> {
        unsafe { Val::from_raw(ffi::isl_pw_qpolynomial_eval(self.into_raw(), pt.into_raw())) }
    }

    pub fn fix_val(self, ty: DimType, pos: u32, v: Val<'c>) -> Self {
        unsafe {
            PwQp::from_raw(ffi::isl_pw_qpolynomial_fix_val(
                self.into_raw(),
                ty,
                pos,
                v.into_raw(),
            ))
        }
    }

    pub fn gist_params(self, context: Set<'c>) -> Self {
        unsafe {
            PwQp::from_raw(ffi::isl_pw_qpolynomial_gist_params(
                self.into_raw(),
                context.into_raw(),
            ))
        }
    }

    pub fn drop_unused_params(self) -> Self {
        unsafe { PwQp::from_raw(ffi::isl_pw_qpolynomial_drop_unused_params(self.into_raw())) }
    }

    pub fn involves_nan(&self) -> bool {
        unsafe { is_true(ffi::isl_pw_qpolynomial_involves_nan(self.ptr)) }
    }

    /// Call "f" on the quasi-polynomial of every piece.
    pub fn foreach_piece(&self, mut f: impl FnMut(&Qp<'c>)) {
        unsafe extern "C" fn trampoline<G: FnMut(*mut ffi::isl_qpolynomial)>(
            set: *mut ffi::isl_set,
            qp: *mut ffi::isl_qpolynomial,
            user: *mut c_void,
        ) -> ffi::isl_stat {
            ffi::isl_set_free(set);
            (*(user as *mut G))(qp);
            ffi::isl_stat_ok
        }
        fn run<G: FnMut(*mut ffi::isl_qpolynomial)>(pwqp: *mut ffi::isl_pw_qpolynomial, g: &mut G) {
            // SAFETY: "g" outlives the call and isl passes "user" back as is.
            unsafe {
                ffi::isl_pw_qpolynomial_foreach_piece(
                    pwqp,
                    Some(trampoline::<G>),
                    (g as *mut G).cast(),
                );
            }
        }
        // SAFETY: isl gives the callback a reference to every piece.
        let mut g = |qp| f(&unsafe { Qp::from_raw(qp) });
        run(self.ptr, &mut g);
    }

    pub fn to_str(&self) -> Option<String> {
        unsafe { take_string(ffi::isl_pw_qpolynomial_to_str(self.ptr)) }
    }
}

impl Qp<'_> {
    pub fn is_nan(&self) -> bool {
        unsafe { is_true(ffi::isl_qpolynomial_is_nan(self.ptr)) }
    }

    pub fn is_infty(&self) -> bool {
        unsafe { is_true(ffi::isl_qpolynomial_is_infty(self.ptr)) }
    }

    pub fn is_neginfty(&self) -> bool {
        unsafe { is_true(ffi::isl_qpolynomial_is_neginfty(self.ptr)) }
    }
}
