/* Frontends extract, for every statement of every SCoP, its iteration domain
 * and the operations of one execution. */
#ifndef SCOP2FLOP_FRONTEND_H
#define SCOP2FLOP_FRONTEND_H

#include <stddef.h>

#include <isl/ctx.h>
#include <isl/set.h>

#include "ops.h"
#include "options.h"

struct s2f_stmt {
  char *label;
  char *text;      /* source text of the statement, for reports */
  isl_set *domain; /* parameters are named after the source */
  struct s2f_ops ops;
  int approximate; /* the domain over-approximates the executed instances */
};

struct s2f_program {
  struct s2f_stmt *stmts;
  size_t n, cap;
};

struct s2f_stmt *s2f_program_add(struct s2f_program *prog);
void s2f_program_clear(struct s2f_program *prog);

/* Return 0 on success; on failure print a message and return -1. */
int s2f_extract_clan(isl_ctx *ctx, const struct s2f_options *opts,
                     struct s2f_program *prog);

/* pet is optional: s2f_pet_available() says whether it was compiled in. */
int s2f_pet_available(void);
/* The isl_ctx must have been created with s2f_pet_ctx_alloc. */
isl_ctx *s2f_pet_ctx_alloc(const struct s2f_options *opts);
int s2f_extract_pet(isl_ctx *ctx, const struct s2f_options *opts,
                    struct s2f_program *prog);

#endif
