#ifndef SCOP2FLOP_OPTIONS_H
#define SCOP2FLOP_OPTIONS_H

#include <stddef.h>

#include "ast.h"
#include "ops.h"

enum s2f_frontend { S2F_FRONTEND_CLAN, S2F_FRONTEND_PET };

struct s2f_param {
  const char *name;  /* points into argv */
  const char *value; /* textual value, validated by the core */
};

struct s2f_options {
  const char *input;
  enum s2f_frontend frontend;
  struct s2f_count_opts count;
  struct s2f_weights weights;
  int autodetect;
  int verbose;
  /* pet only: -I and -D */
  const char **includes;
  size_t nincludes;
  const char **defines;
  size_t ndefines;
  struct s2f_param *params;
  size_t nparams;
};

#endif
