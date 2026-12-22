#include "ast.h"

#include <stdlib.h>
#include <string.h>

#include "util.h"

struct s2f_node *s2f_node_new(enum s2f_kind kind, enum s2f_opcode op,
                              enum s2f_type type, const char *name, int nargs) {
  struct s2f_node *n = s2f_calloc(1, sizeof(*n));
  n->kind = kind;
  n->op = op;
  n->type = type;
  n->name = name ? s2f_strdup(name) : NULL;
  n->nargs = nargs;
  n->args = nargs ? s2f_calloc((size_t)nargs, sizeof(*n->args)) : NULL;
  return n;
}

void s2f_node_free(struct s2f_node *n) {
  if (!n)
    return;
  for (int i = 0; i < n->nargs; i++)
    s2f_node_free(n->args[i]);
  free(n->args);
  free(n->name);
  free(n);
}

static enum s2f_type promote(enum s2f_type a, enum s2f_type b) {
  return (a == S2F_FLOAT || b == S2F_FLOAT) ? S2F_FLOAT : S2F_INT;
}

struct s2f_node *s2f_node_lit(enum s2f_type type) {
  return s2f_node_new(S2F_LIT, S2F_B_ASSIGN, type, NULL, 0);
}

struct s2f_node *s2f_node_var(const char *name, enum s2f_type type) {
  return s2f_node_new(S2F_VAR, S2F_B_ASSIGN, type, name, 0);
}

struct s2f_node *s2f_node_call(const char *name, int nargs,
                               struct s2f_node **args) {
  /* Math functions return floating-point values; for other functions the
   * best guess without a prototype is the promoted type of the arguments. */
  enum s2f_type type = S2F_INT;
  if (s2f_math_function(name) || !strcmp(name, "fma") || !strcmp(name, "fmaf") ||
      !strcmp(name, "fmal"))
    type = S2F_FLOAT;
  for (int i = 0; i < nargs; i++)
    type = promote(type, args[i]->type);
  struct s2f_node *n = s2f_node_new(S2F_CALL, S2F_B_ASSIGN, type, name, nargs);
  for (int i = 0; i < nargs; i++)
    n->args[i] = args[i];
  return n;
}

struct s2f_node *s2f_node_unary(enum s2f_opcode op, struct s2f_node *a) {
  enum s2f_type type = a->type;
  if (op == S2F_U_NOT || op == S2F_U_ADDR)
    type = S2F_INT;
  struct s2f_node *n = s2f_node_new(S2F_UNARY, op, type, NULL, 1);
  n->args[0] = a;
  return n;
}

struct s2f_node *s2f_node_binary(enum s2f_opcode op, struct s2f_node *a,
                                 struct s2f_node *b) {
  enum s2f_type type;
  switch (op) {
  case S2F_B_CMP:
  case S2F_B_BIT:
  case S2F_B_LOGIC:
  case S2F_B_MOD:
    type = S2F_INT;
    break;
  default:
    type = promote(a->type, b->type);
  }
  struct s2f_node *n = s2f_node_new(S2F_BINARY, op, type, NULL, 2);
  n->args[0] = a;
  n->args[1] = b;
  return n;
}

struct s2f_node *s2f_node_assign(enum s2f_opcode op, struct s2f_node *lhs,
                                 struct s2f_node *rhs) {
  struct s2f_node *n = s2f_node_new(S2F_ASSIGN, op, lhs->type, NULL, 2);
  n->args[0] = lhs;
  n->args[1] = rhs;
  return n;
}

struct s2f_node *s2f_node_incdec(struct s2f_node *a) {
  struct s2f_node *n = s2f_node_new(S2F_INCDEC, S2F_B_ADD, a->type, NULL, 1);
  n->args[0] = a;
  return n;
}

struct s2f_node *s2f_node_cond(struct s2f_node *c, struct s2f_node *t,
                               struct s2f_node *e) {
  struct s2f_node *n =
      s2f_node_new(S2F_COND, S2F_B_ASSIGN, promote(t->type, e->type), NULL, 3);
  n->args[0] = c;
  n->args[1] = t;
  n->args[2] = e;
  return n;
}

struct s2f_node *s2f_node_cast(enum s2f_type type, struct s2f_node *a) {
  struct s2f_node *n = s2f_node_new(S2F_CAST, S2F_B_ASSIGN, type, NULL, 1);
  n->args[0] = a;
  return n;
}

struct s2f_node *s2f_node_comma(struct s2f_node *a, struct s2f_node *b) {
  struct s2f_node *n = s2f_node_new(S2F_COMMA, S2F_B_ASSIGN, b->type, NULL, 2);
  n->args[0] = a;
  n->args[1] = b;
  return n;
}

struct counter {
  const struct s2f_count_opts *opts;
  const struct s2f_weights *w;
};

static int counted(const struct counter *c, enum s2f_type type) {
  return type == S2F_FLOAT || c->opts->count_int;
}

static void count(const struct counter *c, const struct s2f_node *n,
                  struct s2f_ops *ops);

/* Is "n" a multiplication that may be fused into an enclosing add/sub? */
static int fusable_mul(const struct counter *c, const struct s2f_node *n) {
  return c->opts->fma && n->kind == S2F_BINARY && n->op == S2F_B_MUL &&
         counted(c, n->type);
}

/* Count an addition or subtraction "a op b" of type "type", fusing a
 * multiplication operand into an fma when enabled. */
static void count_addsub(const struct counter *c, enum s2f_opcode op,
                         enum s2f_type type, const struct s2f_node *a,
                         const struct s2f_node *b, struct s2f_ops *ops) {
  if (counted(c, type)) {
    const struct s2f_node *mul = NULL, *other = NULL;
    if (fusable_mul(c, b)) {
      mul = b;
      other = a;
    } else if (fusable_mul(c, a)) {
      mul = a;
      other = b;
    }
    if (mul) {
      count(c, mul->args[0], ops);
      count(c, mul->args[1], ops);
      count(c, other, ops);
      ops->n[S2F_OP_FMA]++;
      return;
    }
  }
  count(c, a, ops);
  count(c, b, ops);
  if (counted(c, type))
    ops->n[op == S2F_B_ADD ? S2F_OP_ADD : S2F_OP_SUB]++;
}

/* Record the arithmetic operator "op" applied to values of type "type". */
static void count_arith(const struct counter *c, enum s2f_opcode op,
                        enum s2f_type type, struct s2f_ops *ops) {
  if (!counted(c, type))
    return;
  switch (op) {
  case S2F_B_ADD:
    ops->n[S2F_OP_ADD]++;
    break;
  case S2F_B_SUB:
    ops->n[S2F_OP_SUB]++;
    break;
  case S2F_B_MUL:
    ops->n[S2F_OP_MUL]++;
    break;
  case S2F_B_DIV:
  case S2F_B_MOD:
    ops->n[S2F_OP_DIV]++;
    break;
  default:
    break;
  }
}

static int is_fma_call(const char *name) {
  return !strcmp(name, "fma") || !strcmp(name, "fmaf") || !strcmp(name, "fmal");
}

static void count(const struct counter *c, const struct s2f_node *n,
                  struct s2f_ops *ops) {
  switch (n->kind) {
  case S2F_LIT:
  case S2F_VAR:
    return;

  case S2F_CALL: {
    for (int i = 0; i < n->nargs; i++)
      count(c, n->args[i], ops);
    if (is_fma_call(n->name)) {
      ops->n[S2F_OP_FMA]++;
      return;
    }
    const char *canon = s2f_math_function(n->name);
    s2f_ops_add_call(ops, canon ? canon : n->name, 1);
    return;
  }

  case S2F_UNARY:
    count(c, n->args[0], ops);
    if (n->op == S2F_U_NEG && counted(c, n->type))
      ops->n[S2F_OP_NEG]++;
    return;

  case S2F_BINARY: {
    const struct s2f_node *a = n->args[0], *b = n->args[1];
    switch (n->op) {
    case S2F_B_ADD:
    case S2F_B_SUB:
      count_addsub(c, n->op, n->type, a, b, ops);
      return;
    case S2F_B_MOD:
      count(c, a, ops);
      count(c, b, ops);
      count_arith(c, n->op, promote(a->type, b->type), ops);
      return;
    case S2F_B_CMP:
      count(c, a, ops);
      count(c, b, ops);
      if (counted(c, promote(a->type, b->type)))
        ops->n[S2F_OP_CMP]++;
      return;
    case S2F_B_BIT:
    case S2F_B_LOGIC:
      count(c, a, ops);
      count(c, b, ops);
      return;
    default:
      count(c, a, ops);
      count(c, b, ops);
      count_arith(c, n->op, n->type, ops);
      return;
    }
  }

  case S2F_ASSIGN: {
    const struct s2f_node *lhs = n->args[0], *rhs = n->args[1];
    if (n->op == S2F_B_ASSIGN) {
      count(c, lhs, ops);
      count(c, rhs, ops);
      return;
    }
    enum s2f_type type = promote(lhs->type, rhs->type);
    if (n->op == S2F_B_ADD || n->op == S2F_B_SUB) {
      count_addsub(c, n->op, type, lhs, rhs, ops);
      return;
    }
    count(c, lhs, ops);
    count(c, rhs, ops);
    count_arith(c, n->op, type, ops);
    return;
  }

  case S2F_INCDEC:
    count(c, n->args[0], ops);
    if (counted(c, n->type))
      ops->n[S2F_OP_ADD]++;
    return;

  case S2F_COND: {
    /* Only one branch is evaluated: charge the costlier one. */
    struct s2f_ops t, e;
    s2f_ops_init(&t);
    s2f_ops_init(&e);
    count(c, n->args[0], ops);
    count(c, n->args[1], &t);
    count(c, n->args[2], &e);
    s2f_ops_merge(ops, s2f_ops_cost_cmp(&t, &e, c->w) >= 0 ? &t : &e);
    s2f_ops_clear(&t);
    s2f_ops_clear(&e);
    return;
  }

  case S2F_CAST:
  case S2F_COMMA:
    for (int i = 0; i < n->nargs; i++)
      count(c, n->args[i], ops);
    return;
  }
}

void s2f_ast_count(const struct s2f_node *n, const struct s2f_count_opts *opts,
                   const struct s2f_weights *w, struct s2f_ops *ops) {
  struct counter c = {opts, w};
  count(&c, n, ops);
}
