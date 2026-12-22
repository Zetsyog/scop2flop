#ifndef SCOP2FLOP_FLOPS_H
#define SCOP2FLOP_FLOPS_H

#include <stdio.h>

#include <isl/ctx.h>

#include "frontend.h"
#include "options.h"

enum s2f_status {
  S2F_OK = 0,
  S2F_ERR_USAGE = 1,
  S2F_ERR_PARAM = 2,
  S2F_ERR_COUNT = 3,
};

/* Count the operations of "prog", weighted per "opts", and print the result
 * on "out": an exact number when every parameter has a value, otherwise a
 * piecewise quasi-polynomial in the remaining parameters. */
enum s2f_status s2f_report(isl_ctx *ctx, const struct s2f_program *prog,
                           const struct s2f_options *opts, FILE *out);

#endif
