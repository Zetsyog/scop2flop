/* Operation categories, weights and per-statement operation counts. */
#ifndef SCOP2FLOP_OPS_H
#define SCOP2FLOP_OPS_H

#include <stddef.h>
#include <stdio.h>

#include <isl/ctx.h>
#include <isl/val.h>

enum s2f_op {
  S2F_OP_ADD,
  S2F_OP_SUB,
  S2F_OP_MUL,
  S2F_OP_DIV,
  S2F_OP_NEG,
  S2F_OP_CMP,
  S2F_OP_FMA,
  S2F_OP_COUNT
};

/* Name of an operation category as used on the command line ("add", ...). */
const char *s2f_op_name(enum s2f_op op);

/* A non-negative rational weight num/den (den > 0). */
struct s2f_weight {
  unsigned long num;
  unsigned long den;
};

struct s2f_func_weight {
  char *name;
  struct s2f_weight w;
};

struct s2f_weights {
  struct s2f_weight op[S2F_OP_COUNT];
  /* Weight of calls to functions that are neither known math functions nor
   * given an explicit weight. */
  struct s2f_weight unknown_call;
  /* Weight of known math functions without an explicit weight. */
  struct s2f_weight known_call;
  struct s2f_func_weight *funcs;
  size_t nfuncs;
};

void s2f_weights_init(struct s2f_weights *w);
void s2f_weights_clear(struct s2f_weights *w);
/* Parse "OP=W" where OP is an operation category, "call" or a function name
 * and W a non-negative integer or fraction. Returns 0 on success. */
int s2f_weights_parse(struct s2f_weights *w, const char *spec);

/* Normalize a math function name: "sqrtf" and "sqrtl" become "sqrt".
 * Returns the canonical name if the function is a known math function,
 * NULL otherwise. */
const char *s2f_math_function(const char *name);

struct s2f_call_count {
  char *name;
  unsigned long n;
};

struct s2f_ops {
  unsigned long n[S2F_OP_COUNT];
  struct s2f_call_count *calls;
  size_t ncalls;
  size_t cap;
};

void s2f_ops_init(struct s2f_ops *ops);
void s2f_ops_clear(struct s2f_ops *ops);
void s2f_ops_add_call(struct s2f_ops *ops, const char *name, unsigned long n);
/* dst += src */
void s2f_ops_merge(struct s2f_ops *dst, const struct s2f_ops *src);
int s2f_ops_is_zero(const struct s2f_ops *ops);

/* Weight that applies to a call to "name". */
struct s2f_weight s2f_weights_call(const struct s2f_weights *w,
                                   const char *name);
/* Compare the weighted costs of two operation counts: <0, 0, >0. */
int s2f_ops_cost_cmp(const struct s2f_ops *a, const struct s2f_ops *b,
                     const struct s2f_weights *w);
/* Exact weighted cost of "ops". */
__isl_give isl_val *s2f_ops_cost(isl_ctx *ctx, const struct s2f_ops *ops,
                                 const struct s2f_weights *w);
/* Print a breakdown such as "add=2 mul=1 sqrt=1" (or "none"). */
void s2f_ops_print(FILE *out, const struct s2f_ops *ops);

#endif
