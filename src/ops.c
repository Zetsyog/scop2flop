#include "ops.h"

#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>

#include "util.h"

static const char *const op_names[S2F_OP_COUNT] = {
    "add", "sub", "mul", "div", "neg", "cmp", "fma",
};

const char *s2f_op_name(enum s2f_op op) { return op_names[op]; }

/* Math functions counted as one operation each by default. */
static const char *const math_functions[] = {
    "sqrt",  "cbrt",  "hypot", "exp",  "exp2", "expm1", "log",   "log2",
    "log10", "log1p", "pow",   "sin",  "cos",  "tan",   "asin",  "acos",
    "atan",  "atan2", "sinh",  "cosh", "tanh", "asinh", "acosh", "atanh",
    "erf",   "erfc",  "fabs",  "fmin", "fmax", "fmod",  "floor", "ceil",
    "round", "trunc", "rint",  "fdim",
};

const char *s2f_math_function(const char *name) {
  size_t len = strlen(name);
  for (size_t i = 0; i < sizeof(math_functions) / sizeof(*math_functions);
       i++) {
    const char *f = math_functions[i];
    size_t flen = strlen(f);
    if (len == flen && !strcmp(name, f))
      return f;
    if (len == flen + 1 && !strncmp(name, f, flen) &&
        (name[flen] == 'f' || name[flen] == 'l'))
      return f;
  }
  return NULL;
}

static struct s2f_weight weight(unsigned long num) {
  struct s2f_weight w = {num, 1};
  return w;
}

void s2f_weights_init(struct s2f_weights *w) {
  memset(w, 0, sizeof(*w));
  w->op[S2F_OP_ADD] = weight(1);
  w->op[S2F_OP_SUB] = weight(1);
  w->op[S2F_OP_MUL] = weight(1);
  w->op[S2F_OP_DIV] = weight(1);
  w->op[S2F_OP_NEG] = weight(0);
  w->op[S2F_OP_CMP] = weight(0);
  w->op[S2F_OP_FMA] = weight(2);
  w->known_call = weight(1);
  w->unknown_call = weight(0);
}

void s2f_weights_clear(struct s2f_weights *w) {
  for (size_t i = 0; i < w->nfuncs; i++)
    free(w->funcs[i].name);
  free(w->funcs);
  w->funcs = NULL;
  w->nfuncs = 0;
}

static int parse_ulong(const char *s, const char *end, unsigned long *out) {
  if (s == end || !isdigit((unsigned char)*s))
    return -1;
  errno = 0;
  char *e;
  unsigned long v = strtoul(s, &e, 10);
  if (errno || e != end)
    return -1;
  *out = v;
  return 0;
}

static int parse_weight(const char *s, struct s2f_weight *w) {
  const char *end = s + strlen(s);
  const char *slash = strchr(s, '/');
  w->den = 1;
  if (slash) {
    if (parse_ulong(s, slash, &w->num) || parse_ulong(slash + 1, end, &w->den))
      return -1;
    if (w->den == 0)
      return -1;
  } else if (parse_ulong(s, end, &w->num)) {
    return -1;
  }
  return 0;
}

int s2f_weights_parse(struct s2f_weights *w, const char *spec) {
  const char *eq = strchr(spec, '=');
  if (!eq || eq == spec) {
    fprintf(stderr, "scop2flop: invalid weight '%s', expected OP=W\n", spec);
    return -1;
  }
  struct s2f_weight value;
  if (parse_weight(eq + 1, &value)) {
    fprintf(stderr,
            "scop2flop: invalid weight value in '%s': expected a "
            "non-negative integer or fraction such as 3 or 1/2\n",
            spec);
    return -1;
  }
  char *name = s2f_strndup(spec, (size_t)(eq - spec));

  for (int i = 0; i < S2F_OP_COUNT; i++) {
    if (!strcmp(name, op_names[i])) {
      w->op[i] = value;
      free(name);
      return 0;
    }
  }
  if (!strcmp(name, "call")) {
    w->unknown_call = value;
    free(name);
    return 0;
  }
  if (!strcmp(name, "math")) {
    w->known_call = value;
    free(name);
    return 0;
  }
  for (const char *p = name; *p; p++) {
    if (!(isalnum((unsigned char)*p) || *p == '_')) {
      fprintf(stderr, "scop2flop: invalid operation name '%s' in weight\n",
              name);
      free(name);
      return -1;
    }
  }
  /* Function weight: canonicalize known math functions so that "-w sqrt=8"
   * also applies to sqrtf. */
  const char *canon = s2f_math_function(name);
  if (canon) {
    char *c = s2f_strdup(canon);
    free(name);
    name = c;
  }
  for (size_t i = 0; i < w->nfuncs; i++) {
    if (!strcmp(w->funcs[i].name, name)) {
      w->funcs[i].w = value;
      free(name);
      return 0;
    }
  }
  w->funcs = s2f_realloc(w->funcs, (w->nfuncs + 1) * sizeof(*w->funcs));
  w->funcs[w->nfuncs].name = name;
  w->funcs[w->nfuncs].w = value;
  w->nfuncs++;
  return 0;
}

struct s2f_weight s2f_weights_call(const struct s2f_weights *w,
                                   const char *name) {
  for (size_t i = 0; i < w->nfuncs; i++)
    if (!strcmp(w->funcs[i].name, name))
      return w->funcs[i].w;
  return s2f_math_function(name) ? w->known_call : w->unknown_call;
}

void s2f_ops_init(struct s2f_ops *ops) { memset(ops, 0, sizeof(*ops)); }

void s2f_ops_clear(struct s2f_ops *ops) {
  for (size_t i = 0; i < ops->ncalls; i++)
    free(ops->calls[i].name);
  free(ops->calls);
  s2f_ops_init(ops);
}

void s2f_ops_add_call(struct s2f_ops *ops, const char *name, unsigned long n) {
  for (size_t i = 0; i < ops->ncalls; i++) {
    if (!strcmp(ops->calls[i].name, name)) {
      ops->calls[i].n += n;
      return;
    }
  }
  s2f_reserve((void **)&ops->calls, &ops->cap, ops->ncalls + 1,
              sizeof(*ops->calls));
  ops->calls[ops->ncalls].name = s2f_strdup(name);
  ops->calls[ops->ncalls].n = n;
  ops->ncalls++;
}

void s2f_ops_merge(struct s2f_ops *dst, const struct s2f_ops *src) {
  for (int i = 0; i < S2F_OP_COUNT; i++)
    dst->n[i] += src->n[i];
  for (size_t i = 0; i < src->ncalls; i++)
    s2f_ops_add_call(dst, src->calls[i].name, src->calls[i].n);
}

int s2f_ops_is_zero(const struct s2f_ops *ops) {
  for (int i = 0; i < S2F_OP_COUNT; i++)
    if (ops->n[i])
      return 0;
  for (size_t i = 0; i < ops->ncalls; i++)
    if (ops->calls[i].n)
      return 0;
  return 1;
}

__isl_give isl_val *s2f_ops_cost(isl_ctx *ctx, const struct s2f_ops *ops,
                                 const struct s2f_weights *w) {
  isl_val *cost = isl_val_zero(ctx);
  for (int i = 0; i < S2F_OP_COUNT; i++) {
    if (!ops->n[i])
      continue;
    isl_val *term = isl_val_int_from_ui(ctx, ops->n[i]);
    term = isl_val_mul_ui(term, w->op[i].num);
    term = isl_val_div(term, isl_val_int_from_ui(ctx, w->op[i].den));
    cost = isl_val_add(cost, term);
  }
  for (size_t i = 0; i < ops->ncalls; i++) {
    struct s2f_weight cw = s2f_weights_call(w, ops->calls[i].name);
    isl_val *term = isl_val_int_from_ui(ctx, ops->calls[i].n);
    term = isl_val_mul_ui(term, cw.num);
    term = isl_val_div(term, isl_val_int_from_ui(ctx, cw.den));
    cost = isl_val_add(cost, term);
  }
  return cost;
}

int s2f_ops_cost_cmp(const struct s2f_ops *a, const struct s2f_ops *b,
                     const struct s2f_weights *w) {
  isl_ctx *ctx = isl_ctx_alloc();
  isl_val *ca = s2f_ops_cost(ctx, a, w);
  isl_val *cb = s2f_ops_cost(ctx, b, w);
  int r = isl_val_lt(ca, cb) ? -1 : isl_val_gt(ca, cb) ? 1 : 0;
  isl_val_free(ca);
  isl_val_free(cb);
  isl_ctx_free(ctx);
  return r;
}

void s2f_ops_print(FILE *out, const struct s2f_ops *ops) {
  int first = 1;
  for (int i = 0; i < S2F_OP_COUNT; i++) {
    if (!ops->n[i])
      continue;
    fprintf(out, "%s%s=%lu", first ? "" : " ", op_names[i], ops->n[i]);
    first = 0;
  }
  for (size_t i = 0; i < ops->ncalls; i++) {
    fprintf(out, "%s%s()=%lu", first ? "" : " ", ops->calls[i].name,
            ops->calls[i].n);
    first = 0;
  }
  if (first)
    fprintf(out, "none");
}
