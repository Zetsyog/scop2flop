#include "flops.h"

#include <ctype.h>
#include <stdlib.h>
#include <string.h>

#include <barvinok/isl.h>
#include <isl/polynomial.h>
#include <isl/set.h>
#include <isl/space.h>
#include <isl/val.h>

#include "util.h"

struct names {
  char **v;
  size_t n, cap;
};

static void names_add(struct names *ns, const char *name) {
  for (size_t i = 0; i < ns->n; i++)
    if (!strcmp(ns->v[i], name))
      return;
  s2f_reserve((void **)&ns->v, &ns->cap, ns->n + 1, sizeof(*ns->v));
  ns->v[ns->n++] = s2f_strdup(name);
}

static int names_has(const struct names *ns, const char *name) {
  for (size_t i = 0; i < ns->n; i++)
    if (!strcmp(ns->v[i], name))
      return 1;
  return 0;
}

static void names_clear(struct names *ns) {
  for (size_t i = 0; i < ns->n; i++)
    free(ns->v[i]);
  free(ns->v);
}

static void print_names(FILE *f, const struct names *ns) {
  if (!ns->n) {
    fprintf(f, "(none)");
    return;
  }
  for (size_t i = 0; i < ns->n; i++)
    fprintf(f, "%s%s", i ? ", " : "", ns->v[i]);
}

/* An integer: optional sign followed by decimal digits. */
static int is_integer(const char *s) {
  if (*s == '-' || *s == '+')
    s++;
  if (!*s)
    return 0;
  for (; *s; s++)
    if (!isdigit((unsigned char)*s))
      return 0;
  return 1;
}

static isl_stat check_piece(__isl_take isl_set *set,
                            __isl_take isl_qpolynomial *qp, void *user) {
  int *bad = user;
  if (isl_qpolynomial_is_nan(qp) == isl_bool_true ||
      isl_qpolynomial_is_infty(qp) == isl_bool_true ||
      isl_qpolynomial_is_neginfty(qp) == isl_bool_true)
    *bad = 1;
  isl_set_free(set);
  isl_qpolynomial_free(qp);
  return isl_stat_ok;
}

static int is_unbounded(isl_pw_qpolynomial *pwqp) {
  int bad = 0;
  if (isl_pw_qpolynomial_involves_nan(pwqp) == isl_bool_true)
    return 1;
  isl_pw_qpolynomial_foreach_piece(pwqp, &check_piece, &bad);
  return bad;
}

static void print_pwqp(FILE *f, isl_pw_qpolynomial *pwqp) {
  char *s = isl_pw_qpolynomial_to_str(pwqp);
  fprintf(f, "%s", s ? s : "?");
  free(s);
}

static void report_stmt(FILE *err, const struct s2f_stmt *s, isl_val *cost,
                        isl_pw_qpolynomial *card) {
  fprintf(err, "%s: %s\n", s->label, s->text);
  fprintf(err, "  ops:       ");
  s2f_ops_print(err, &s->ops);
  char *c = isl_val_to_str(cost);
  fprintf(err, "\n  cost:      %s\n", c);
  free(c);
  fprintf(err, "  instances: ");
  print_pwqp(err, card);
  fprintf(err, "\n");
  if (s->approximate)
    fprintf(err, "  note:      data-dependent control; every instance of "
                 "the enclosing loops is counted\n");
}

/* Warn once per unknown function with zero weight, even without -v. */
static void warn_unknown_calls(const struct s2f_program *prog,
                               const struct s2f_options *opts) {
  struct names seen = {0};
  for (size_t i = 0; i < prog->n; i++) {
    const struct s2f_ops *ops = &prog->stmts[i].ops;
    for (size_t j = 0; j < ops->ncalls; j++) {
      const char *name = ops->calls[j].name;
      struct s2f_weight w = s2f_weights_call(&opts->weights, name);
      if (w.num == 0 && !s2f_math_function(name) && !names_has(&seen, name)) {
        names_add(&seen, name);
        fprintf(stderr,
                "scop2flop: warning: calls to unknown function %s() are "
                "counted as 0 operations (set a weight with -w %s=W)\n",
                name, name);
      }
    }
  }
  names_clear(&seen);
}

enum s2f_status s2f_report(isl_ctx *ctx, const struct s2f_program *prog,
                           const struct s2f_options *opts, FILE *out) {
  enum s2f_status status = S2F_OK;
  FILE *err = stderr;
  struct names known = {0};
  isl_pw_qpolynomial *total = NULL;
  isl_val **values = NULL;
  size_t silent = 0;

  warn_unknown_calls(prog, opts);

  for (size_t i = 0; i < prog->n; i++) {
    const struct s2f_stmt *s = &prog->stmts[i];
    isl_size np = isl_set_dim(s->domain, isl_dim_param);
    for (isl_size j = 0; j < np; j++) {
      const char *name = isl_set_get_dim_name(s->domain, isl_dim_param, j);
      if (name)
        names_add(&known, name);
    }

    isl_val *cost = s2f_ops_cost(ctx, &s->ops, &opts->weights);
    isl_pw_qpolynomial *card = isl_set_card(isl_set_copy(s->domain));
    if (!card) {
      fprintf(err, "scop2flop: cannot count the instances of %s\n", s->label);
      isl_val_free(cost);
      status = S2F_ERR_COUNT;
      goto done;
    }
    if (opts->verbose) {
      if (isl_val_is_zero(cost))
        silent++;
      else
        report_stmt(err, s, cost, card);
    }
    isl_pw_qpolynomial *term = isl_pw_qpolynomial_scale_val(card, cost);
    total = total ? isl_pw_qpolynomial_add(total, term) : term;
  }
  if (silent)
    fprintf(err, "(%zu statement%s with no counted operations not shown)\n",
            silent, silent > 1 ? "s" : "");

  /* Validate parameter assignments. */
  values = s2f_calloc(opts->nparams ? opts->nparams : 1, sizeof(*values));
  for (size_t i = 0; i < opts->nparams; i++) {
    const struct s2f_param *p = &opts->params[i];
    if (!names_has(&known, p->name)) {
      fprintf(err,
              "scop2flop: unknown parameter '%s'; parameters are: ", p->name);
      print_names(err, &known);
      fprintf(err, "\n");
      status = S2F_ERR_PARAM;
      goto done;
    }
    for (size_t j = 0; j < i; j++) {
      if (!strcmp(opts->params[j].name, p->name)) {
        fprintf(err, "scop2flop: parameter '%s' given more than once\n",
                p->name);
        status = S2F_ERR_PARAM;
        goto done;
      }
    }
    if (!is_integer(p->value)) {
      fprintf(err,
              "scop2flop: value of parameter '%s' is not an integer: "
              "'%s'\n",
              p->name, p->value);
      status = S2F_ERR_PARAM;
      goto done;
    }
    const char *v = p->value[0] == '+' ? p->value + 1 : p->value;
    values[i] = isl_val_read_from_str(ctx, v);
  }

  if (!total) {
    fprintf(out, "0\n");
    goto done;
  }
  total = isl_pw_qpolynomial_coalesce(total);

  if (opts->nparams == known.n) {
    /* Every parameter has a value: evaluate exactly. */
    isl_space *space = isl_pw_qpolynomial_get_domain_space(total);
    isl_point *pt = isl_point_zero(isl_space_params(space));
    for (size_t i = 0; i < opts->nparams; i++) {
      int pos = isl_pw_qpolynomial_find_dim_by_name(total, isl_dim_param,
                                                    opts->params[i].name);
      pt = isl_point_set_coordinate_val(pt, isl_dim_param, pos,
                                        isl_val_copy(values[i]));
    }
    isl_val *v = isl_pw_qpolynomial_eval(isl_pw_qpolynomial_copy(total), pt);
    if (!v || isl_val_is_nan(v) || isl_val_is_infty(v) ||
        isl_val_is_neginfty(v)) {
      fprintf(err, "scop2flop: the operation count is unbounded or "
                   "undefined for these parameter values\n");
      isl_val_free(v);
      status = S2F_ERR_COUNT;
      goto done;
    }
    char *s = isl_val_to_str(v);
    fprintf(out, "%s\n", s);
    free(s);
    isl_val_free(v);
    goto done;
  }

  /* Some parameters are free: specialize the given ones and print the
   * remaining piecewise quasi-polynomial. */
  for (size_t i = 0; i < opts->nparams; i++) {
    int pos = isl_pw_qpolynomial_find_dim_by_name(total, isl_dim_param,
                                                  opts->params[i].name);
    total = isl_pw_qpolynomial_fix_val(total, isl_dim_param, pos,
                                       isl_val_copy(values[i]));
    isl_space *ps =
        isl_space_params(isl_pw_qpolynomial_get_domain_space(total));
    isl_set *eq = isl_set_universe(ps);
    eq = isl_set_fix_val(eq, isl_dim_param, pos, isl_val_copy(values[i]));
    total = isl_pw_qpolynomial_gist_params(total, eq);
  }
  total = isl_pw_qpolynomial_drop_unused_params(total);
  total = isl_pw_qpolynomial_coalesce(total);
  if (!total) {
    status = S2F_ERR_COUNT;
    goto done;
  }
  if (is_unbounded(total)) {
    fprintf(err, "scop2flop: the operation count is unbounded for some "
                 "parameter values\n");
    status = S2F_ERR_COUNT;
    goto done;
  }
  print_pwqp(out, total);
  fprintf(out, "\n");

done:
  if (values)
    for (size_t i = 0; i < opts->nparams; i++)
      isl_val_free(values[i]);
  free(values);
  isl_pw_qpolynomial_free(total);
  names_clear(&known);
  return status;
}
