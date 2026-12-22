/* A small expression tree shared by the frontends. Each frontend translates
 * statement bodies into this tree; s2f_ast_count then applies the same
 * counting rules whatever the frontend. */
#ifndef SCOP2FLOP_AST_H
#define SCOP2FLOP_AST_H

#include <stdio.h>

#include "ops.h"

enum s2f_type { S2F_INT, S2F_FLOAT };

enum s2f_kind {
  S2F_LIT,    /* literal constant */
  S2F_VAR,    /* scalar variable or array access; index expressions dropped */
  S2F_CALL,   /* function call; args = arguments */
  S2F_UNARY,  /* op = S2F_U_* */
  S2F_BINARY, /* op = S2F_B_* */
  S2F_ASSIGN, /* op = S2F_B_ASSIGN or the compound operator; args[0] = lhs */
  S2F_INCDEC, /* ++/-- (pre or post) */
  S2F_COND,   /* args = cond, then, else */
  S2F_CAST,   /* type = target type; args[0] = operand */
  S2F_COMMA,  /* args evaluated in sequence */
};

enum s2f_opcode {
  S2F_B_ASSIGN,
  S2F_B_ADD,
  S2F_B_SUB,
  S2F_B_MUL,
  S2F_B_DIV,
  S2F_B_MOD,
  S2F_B_CMP,   /* == != < <= > >= */
  S2F_B_BIT,   /* & | ^ << >> */
  S2F_B_LOGIC, /* && || */
  S2F_U_NEG,
  S2F_U_PLUS,
  S2F_U_NOT,   /* ! ~ */
  S2F_U_DEREF, /* *p */
  S2F_U_ADDR,  /* &x */
};

struct s2f_node {
  enum s2f_kind kind;
  enum s2f_opcode op;
  enum s2f_type type;
  char *name; /* S2F_VAR, S2F_CALL */
  int nargs;
  struct s2f_node **args;
};

struct s2f_count_opts {
  int count_int; /* also count integer arithmetic */
  int fma;       /* fuse a multiplication feeding an addition into an fma */
};

struct s2f_node *s2f_node_new(enum s2f_kind kind, enum s2f_opcode op,
                              enum s2f_type type, const char *name, int nargs);
void s2f_node_free(struct s2f_node *n);

/* Build nodes and infer their type from their operands (C promotion). */
struct s2f_node *s2f_node_lit(enum s2f_type type);
struct s2f_node *s2f_node_var(const char *name, enum s2f_type type);
struct s2f_node *s2f_node_call(const char *name, int nargs,
                               struct s2f_node **args);
struct s2f_node *s2f_node_unary(enum s2f_opcode op, struct s2f_node *a);
struct s2f_node *s2f_node_binary(enum s2f_opcode op, struct s2f_node *a,
                                 struct s2f_node *b);
/* op is S2F_B_ASSIGN for plain assignment, or the arithmetic operator of a
 * compound assignment. */
struct s2f_node *s2f_node_assign(enum s2f_opcode op, struct s2f_node *lhs,
                                 struct s2f_node *rhs);
struct s2f_node *s2f_node_incdec(struct s2f_node *a);
struct s2f_node *s2f_node_cond(struct s2f_node *c, struct s2f_node *t,
                               struct s2f_node *e);
struct s2f_node *s2f_node_cast(enum s2f_type type, struct s2f_node *a);
struct s2f_node *s2f_node_comma(struct s2f_node *a, struct s2f_node *b);

/* Add the operations performed by one evaluation of "n" to "ops".
 * The weights are only used to pick the costlier branch of a ?: */
void s2f_ast_count(const struct s2f_node *n, const struct s2f_count_opts *opts,
                   const struct s2f_weights *w, struct s2f_ops *ops);

#endif
