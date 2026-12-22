/* Clan frontend: SCoPs are extracted by Clan into OpenScop; domains are
 * converted to isl sets and statement bodies, which OpenScop only stores as
 * text, are parsed by cexpr. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <clan/clan.h>
#include <osl/osl.h>

#include <isl/mat.h>
#include <isl/space.h>
#include <isl/val.h>

#include "cexpr.h"
#include "frontend.h"
#include "symtab.h"
#include "util.h"

static __isl_give isl_val *osl_int_to_isl_val(isl_ctx *ctx, int precision,
                                              osl_int_t v) {
  size_t size = osl_int_size_in_base_10(precision, v) + 8;
  /* OSL pads single and double precision values to four characters. */
  if (size < 32)
    size = 32;
  char *buf = s2f_malloc(size);
  osl_int_sprint(buf, precision, v);
  const char *s = buf;
  while (*s == ' ')
    s++;
  isl_val *val = isl_val_read_from_str(ctx, s);
  free(buf);
  return val;
}

/* Convert one part of an OpenScop relation (without its "next" parts) whose
 * columns are [eq/ineq | output dims | locals | params | constant] into a
 * basic set in "space". Locals become existentially quantified variables. */
static __isl_give isl_basic_set *osl_part_to_isl(osl_relation_p r,
                                                 __isl_take isl_space *space) {
  isl_ctx *ctx = isl_space_get_ctx(space);
  int n_eq = 0, n_ineq = 0;
  for (int i = 0; i < r->nb_rows; i++) {
    if (osl_int_zero(r->precision, r->m[i][0]))
      n_eq++;
    else
      n_ineq++;
  }
  int ncols = r->nb_columns - 1;
  isl_mat *eq = isl_mat_alloc(ctx, n_eq, ncols);
  isl_mat *ineq = isl_mat_alloc(ctx, n_ineq, ncols);
  n_eq = n_ineq = 0;
  for (int i = 0; i < r->nb_rows; i++) {
    int is_eq = osl_int_zero(r->precision, r->m[i][0]);
    isl_mat **m = is_eq ? &eq : &ineq;
    int row = is_eq ? n_eq++ : n_ineq++;
    for (int j = 0; j < ncols; j++) {
      isl_val *v = osl_int_to_isl_val(ctx, r->precision, r->m[i][1 + j]);
      *m = isl_mat_set_element_val(*m, row, j, v);
    }
  }
  return isl_basic_set_from_constraint_matrices(
      space, eq, ineq, isl_dim_set, isl_dim_div, isl_dim_param, isl_dim_cst);
}

/* Convert a (union of) OpenScop relation(s) to an isl set in "space". */
static __isl_give isl_set *osl_to_isl_set(osl_relation_p r,
                                          __isl_take isl_space *space) {
  isl_set *set = isl_set_empty(isl_space_copy(space));
  for (; r; r = r->next) {
    if (r->nb_input_dims > 0) {
      fprintf(stderr, "scop2flop: unexpected input dimensions in domain\n");
      isl_space_free(space);
      return isl_set_free(set);
    }
    isl_basic_set *bset = osl_part_to_isl(r, isl_space_copy(space));
    set = isl_set_union(set, isl_set_from_basic_set(bset));
  }
  isl_space_free(space);
  return isl_set_coalesce(set);
}

static __isl_give isl_space *name_params(__isl_take isl_space *space,
                                         osl_strings_p names, int nparam) {
  for (int i = 0; i < nparam; i++)
    space = isl_space_set_dim_name(space, isl_dim_param, i, names->string[i]);
  return space;
}

static int extract_scop(isl_ctx *ctx, const struct s2f_options *opts,
                        osl_scop_p scop, int scop_index, struct s2f_symtab *st,
                        struct s2f_program *prog) {
  int nparam = osl_scop_get_nb_parameters(scop);
  osl_strings_p params = nparam > 0 ? scop->parameters->data : NULL;
  for (int i = 0; i < nparam; i++)
    s2f_symtab_set(st, params->string[i], S2F_INT);

  isl_set *context = NULL;
  if (scop->context) {
    isl_space *space =
        name_params(isl_space_set_alloc(ctx, nparam, 0), params, nparam);
    context = isl_set_params(osl_to_isl_set(scop->context, space));
    if (!context)
      return -1;
  }

  int index = 0;
  for (osl_statement_p stmt = scop->statement; stmt; stmt = stmt->next) {
    osl_body_p body = osl_generic_lookup(stmt->extension, OSL_URI_BODY);
    int label_len = snprintf(NULL, 0, "S%d.%d", scop_index, index);
    char *label = s2f_malloc((size_t)label_len + 1);
    snprintf(label, (size_t)label_len + 1, "S%d.%d", scop_index, index);
    index++;
    if (!body || !body->expression || !body->expression->string[0]) {
      fprintf(stderr, "scop2flop: %s has no body, skipping it\n", label);
      free(label);
      continue;
    }
    const char *text = body->expression->string[0];
    int niter = osl_statement_get_nb_iterators(stmt);
    for (int i = 0; i < niter; i++)
      s2f_symtab_set(st, body->iterators->string[i], S2F_INT);

    char *err;
    struct s2f_node *ast = s2f_cexpr_parse(text, st, &err);
    if (!ast) {
      fprintf(stderr, "scop2flop: cannot parse %s \"%s\": %s\n", label, text,
              err);
      free(err);
      free(label);
      isl_set_free(context);
      return -1;
    }

    isl_space *space = isl_space_set_alloc(ctx, nparam, niter);
    space = name_params(space, params, nparam);
    for (int i = 0; i < niter; i++)
      space = isl_space_set_dim_name(space, isl_dim_set, i,
                                     body->iterators->string[i]);
    isl_set *domain = osl_to_isl_set(stmt->domain, space);
    if (context)
      domain = isl_set_intersect_params(domain, isl_set_copy(context));
    if (!domain) {
      s2f_node_free(ast);
      free(label);
      isl_set_free(context);
      return -1;
    }

    struct s2f_stmt *s = s2f_program_add(prog);
    s->label = label;
    s->text = s2f_strdup(text);
    s->domain = domain;
    s2f_ast_count(ast, &opts->count, &opts->weights, &s->ops);
    s2f_node_free(ast);
  }
  isl_set_free(context);
  return 0;
}

int s2f_extract_clan(isl_ctx *ctx, const struct s2f_options *opts,
                     struct s2f_program *prog) {
  size_t len;
  char *src = s2f_read_file(opts->input, &len);
  if (!src) {
    fprintf(stderr, "scop2flop: cannot read %s\n", opts->input);
    return -1;
  }
  struct s2f_symtab *st = s2f_symtab_new();
  s2f_symtab_scan(st, src, len);
  free(src);

  FILE *in = fopen(opts->input, "r");
  if (!in) {
    fprintf(stderr, "scop2flop: cannot open %s\n", opts->input);
    s2f_symtab_free(st);
    return -1;
  }
  clan_options_p clan_opts = clan_options_malloc();
  clan_opts->name = s2f_strdup(opts->input);
  clan_opts->autoscop = opts->autodetect;
  osl_scop_p scops = clan_scop_extract(in, clan_opts);
  fclose(in);
  clan_options_free(clan_opts);

  if (!scops) {
    fprintf(stderr,
            "scop2flop: no SCoP found in %s (mark it with #pragma scop and "
            "#pragma endscop%s)\n",
            opts->input, opts->autodetect ? "" : ", or use --autodetect");
    s2f_symtab_free(st);
    return -1;
  }

  int r = 0, index = 0;
  for (osl_scop_p scop = scops; scop && r == 0; scop = scop->next)
    r = extract_scop(ctx, opts, scop, index++, st, prog);

  osl_scop_free(scops);
  s2f_symtab_free(st);
  return r;
}
