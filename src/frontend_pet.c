/* pet frontend: SCoPs are extracted by pet (clang based), which provides
 * isl domains and typed expression trees directly. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "frontend.h"

#ifndef SCOP2FLOP_HAVE_PET

int s2f_pet_available(void) { return 0; }

isl_ctx *s2f_pet_ctx_alloc(const struct s2f_options *opts) {
  (void)opts;
  return isl_ctx_alloc();
}

int s2f_extract_pet(isl_ctx *ctx, const struct s2f_options *opts,
                    struct s2f_program *prog) {
  (void)ctx;
  (void)opts;
  (void)prog;
  fprintf(stderr, "scop2flop: this build does not include the pet frontend\n");
  return -1;
}

#else

#include <isl/id.h>
#include <isl/map.h>
#include <isl/printer.h>
#include <isl/set.h>
#include <pet.h>

#include "ast.h"
#include "util.h"

#ifndef SCOP2FLOP_PET_SYSTEM_INCLUDES
#define SCOP2FLOP_PET_SYSTEM_INCLUDES ""
#endif

int s2f_pet_available(void) { return 1; }

static void push_arg(char ***argv, int *argc, size_t *cap, const char *s) {
  s2f_reserve((void **)argv, cap, (size_t)*argc + 2, sizeof(**argv));
  (*argv)[(*argc)++] = s2f_strdup(s);
  (*argv)[*argc] = NULL;
}

isl_ctx *s2f_pet_ctx_alloc(const struct s2f_options *opts) {
  struct pet_options *popts = pet_options_new_with_defaults();
  char **argv = NULL;
  int argc = 0;
  size_t cap = 0;
  push_arg(&argv, &argc, &cap, "scop2flop");
  for (size_t i = 0; i < opts->nincludes; i++) {
    push_arg(&argv, &argc, &cap, "-I");
    push_arg(&argv, &argc, &cap, opts->includes[i]);
  }
  /* Colon-separated list of system include directories set at build
   * time (pet's in-process clang may not find the C library headers). */
  const char *sys = SCOP2FLOP_PET_SYSTEM_INCLUDES;
  while (*sys) {
    const char *colon = strchr(sys, ':');
    size_t n = colon ? (size_t)(colon - sys) : strlen(sys);
    if (n) {
      char *dir = s2f_strndup(sys, n);
      push_arg(&argv, &argc, &cap, "-I");
      push_arg(&argv, &argc, &cap, dir);
      free(dir);
    }
    sys += n + (colon ? 1 : 0);
  }
  for (size_t i = 0; i < opts->ndefines; i++) {
    push_arg(&argv, &argc, &cap, "-D");
    push_arg(&argv, &argc, &cap, opts->defines[i]);
  }
  /* isl's argument parser compacts argv in place: keep the original
   * pointers to free them. */
  char **owned = s2f_calloc((size_t)argc, sizeof(*owned));
  memcpy(owned, argv, (size_t)argc * sizeof(*owned));
  pet_options_parse(popts, argc, argv, ISL_ARG_ALL);
  for (int i = 0; i < argc; i++)
    free(owned[i]);
  free(owned);
  free(argv);

  isl_ctx *ctx = isl_ctx_alloc_with_options(&pet_options_args, popts);
  pet_options_set_autodetect(ctx, opts->autodetect);
  return ctx;
}

struct pet_state {
  const struct s2f_options *opts;
  struct s2f_program *prog;
  const char *src; /* source text, for statement locations */
  size_t srclen;
  int scop_index;
  int error;
};

/* Classify a C type name as integer or floating-point. */
static enum s2f_type classify_type(const char *name, pet_scop *scop,
                                   int depth) {
  if (strstr(name, "float") || strstr(name, "double"))
    return S2F_FLOAT;
  static const char *const ints[] = {"int",    "char",     "short",
                                     "long",   "unsigned", "signed",
                                     "size_t", "_Bool",    "bool"};
  for (size_t i = 0; i < sizeof(ints) / sizeof(*ints); i++)
    if (strstr(name, ints[i]))
      return S2F_INT;
  /* A typedef declared in the scop. */
  for (int i = 0; depth < 8 && i < scop->n_type; i++)
    if (!strcmp(scop->types[i]->name, name))
      return classify_type(scop->types[i]->definition, scop, depth + 1);
  return S2F_FLOAT;
}

static enum s2f_type access_type(pet_expr *expr, pet_scop *scop) {
  if (pet_expr_is_affine(expr) == isl_bool_true)
    return S2F_INT; /* iterators, parameters and affine combinations */
  isl_id *id = pet_expr_access_get_id(expr);
  if (!id)
    return S2F_INT;
  enum s2f_type type = S2F_FLOAT;
  for (int i = 0; i < scop->n_array; i++) {
    isl_id *aid = isl_set_get_tuple_id(scop->arrays[i]->extent);
    int match = aid == id;
    isl_id_free(aid);
    if (match) {
      type = classify_type(scop->arrays[i]->element_type, scop, 0);
      break;
    }
  }
  isl_id_free(id);
  return type;
}

/* Translate a pet expression; returns NULL for expressions that do not
 * perform computations (kills, assumptions). */
static struct s2f_node *translate(pet_expr *expr, pet_scop *scop);

static struct s2f_node *arg(pet_expr *expr, int pos, pet_scop *scop) {
  pet_expr *a = pet_expr_get_arg(expr, pos);
  struct s2f_node *n = translate(a, scop);
  pet_expr_free(a);
  if (!n)
    n = s2f_node_lit(S2F_INT);
  return n;
}

static struct s2f_node *translate_op(pet_expr *expr, pet_scop *scop) {
  enum pet_op_type op = pet_expr_op_get_type(expr);
  switch (op) {
  case pet_op_assume:
  case pet_op_kill:
    return NULL;
  case pet_op_assign:
    return s2f_node_assign(S2F_B_ASSIGN, arg(expr, 0, scop),
                           arg(expr, 1, scop));
  case pet_op_add_assign:
    return s2f_node_assign(S2F_B_ADD, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_sub_assign:
    return s2f_node_assign(S2F_B_SUB, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_mul_assign:
    return s2f_node_assign(S2F_B_MUL, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_div_assign:
    return s2f_node_assign(S2F_B_DIV, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_and_assign:
  case pet_op_xor_assign:
  case pet_op_or_assign:
    return s2f_node_assign(S2F_B_BIT, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_add:
    return s2f_node_binary(S2F_B_ADD, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_sub:
    return s2f_node_binary(S2F_B_SUB, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_mul:
    return s2f_node_binary(S2F_B_MUL, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_div:
    return s2f_node_binary(S2F_B_DIV, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_mod:
    return s2f_node_binary(S2F_B_MOD, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_shl:
  case pet_op_shr:
  case pet_op_and:
  case pet_op_xor:
  case pet_op_or:
    return s2f_node_binary(S2F_B_BIT, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_eq:
  case pet_op_ne:
  case pet_op_le:
  case pet_op_ge:
  case pet_op_lt:
  case pet_op_gt:
    return s2f_node_binary(S2F_B_CMP, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_land:
  case pet_op_lor:
    return s2f_node_binary(S2F_B_LOGIC, arg(expr, 0, scop), arg(expr, 1, scop));
  case pet_op_minus:
    return s2f_node_unary(S2F_U_NEG, arg(expr, 0, scop));
  case pet_op_not:
  case pet_op_lnot:
    return s2f_node_unary(S2F_U_NOT, arg(expr, 0, scop));
  case pet_op_address_of:
    return s2f_node_unary(S2F_U_ADDR, arg(expr, 0, scop));
  case pet_op_post_inc:
  case pet_op_post_dec:
  case pet_op_pre_inc:
  case pet_op_pre_dec:
    return s2f_node_incdec(arg(expr, 0, scop));
  case pet_op_cond:
    return s2f_node_cond(arg(expr, 0, scop), arg(expr, 1, scop),
                         arg(expr, 2, scop));
  default:
    break;
  }
  /* Unknown operator: keep the operands' operations. */
  struct s2f_node *n = NULL;
  for (int i = 0; i < pet_expr_get_n_arg(expr); i++) {
    struct s2f_node *a = arg(expr, i, scop);
    n = n ? s2f_node_comma(n, a) : a;
  }
  return n;
}

static struct s2f_node *translate(pet_expr *expr, pet_scop *scop) {
  switch (pet_expr_get_type(expr)) {
  case pet_expr_access:
    return s2f_node_var("access", access_type(expr, scop));
  case pet_expr_call: {
    int n = pet_expr_get_n_arg(expr);
    struct s2f_node **args = s2f_calloc((size_t)(n > 0 ? n : 1), sizeof(*args));
    for (int i = 0; i < n; i++)
      args[i] = arg(expr, i, scop);
    struct s2f_node *c = s2f_node_call(pet_expr_call_get_name(expr), n, args);
    free(args);
    return c;
  }
  case pet_expr_cast:
    /* pet does not expose the target type of a cast; casts in numerical
     * kernels are overwhelmingly to floating-point types. */
    return s2f_node_cast(S2F_FLOAT, arg(expr, 0, scop));
  case pet_expr_int:
    return s2f_node_lit(S2F_INT);
  case pet_expr_double:
    return s2f_node_lit(S2F_FLOAT);
  case pet_expr_op:
    return translate_op(expr, scop);
  default:
    return NULL;
  }
}

struct count_ctx {
  pet_scop *scop;
  const struct s2f_options *opts;
  struct s2f_ops *ops;
};

static int count_expr(__isl_keep pet_expr *expr, void *user) {
  struct count_ctx *c = user;
  struct s2f_node *n = translate(expr, c->scop);
  if (n) {
    s2f_ast_count(n, &c->opts->count, &c->opts->weights, c->ops);
    s2f_node_free(n);
  }
  return 0;
}

static char *stmt_text(const struct pet_state *st, struct pet_stmt *stmt) {
  unsigned start = pet_loc_get_start(stmt->loc);
  unsigned end = pet_loc_get_end(stmt->loc);
  if (!st->src || start >= end || end > st->srclen)
    return s2f_strdup("");
  char *t = s2f_strndup(st->src + start, end - start);
  /* Collapse whitespace so that the text fits on one line. */
  char *w = t;
  int space = 0;
  for (char *r = t; *r; r++) {
    if (*r == ' ' || *r == '\t' || *r == '\n' || *r == '\r') {
      space = w != t;
    } else {
      if (space)
        *w++ = ' ';
      space = 0;
      *w++ = *r;
    }
  }
  *w = '\0';
  return t;
}

static __isl_give isl_printer *collect(__isl_take isl_printer *p,
                                       __isl_take pet_scop *scop, void *user) {
  struct pet_state *st = user;
  int index = st->scop_index++;
  if (!scop) {
    st->error = 1;
    return p;
  }
  for (int i = 0; i < scop->n_stmt; i++) {
    struct pet_stmt *stmt = scop->stmts[i];
    if (pet_stmt_is_kill(stmt))
      continue;

    struct s2f_ops ops;
    s2f_ops_init(&ops);
    struct count_ctx c = {scop, st->opts, &ops};
    pet_tree_foreach_expr(stmt->body, &count_expr, &c);

    isl_set *domain = isl_set_copy(stmt->domain);
    int approximate = 0;
    if (isl_set_is_wrapping(domain) == isl_bool_true) {
      /* Statement with data-dependent arguments (dynamic control): count
       * every instance of the enclosing iteration domain. */
      domain = isl_map_domain(isl_set_unwrap(domain));
      approximate = 1;
    }
    domain = isl_set_intersect_params(domain, isl_set_copy(scop->context));

    struct s2f_stmt *s = s2f_program_add(st->prog);
    const char *name = isl_set_get_tuple_name(stmt->domain);
    int len = snprintf(NULL, 0, "S%d.%s", index, name ? name : "?");
    s->label = s2f_malloc((size_t)len + 1);
    snprintf(s->label, (size_t)len + 1, "S%d.%s", index, name ? name : "?");
    s->text = stmt_text(st, stmt);
    s->domain = domain;
    s->ops = ops;
    s->approximate = approximate;
  }
  p = pet_scop_print_original(scop, p);
  pet_scop_free(scop);
  return p;
}

int s2f_extract_pet(isl_ctx *ctx, const struct s2f_options *opts,
                    struct s2f_program *prog) {
  struct pet_state st = {opts, prog, NULL, 0, 0, 0};
  st.src = s2f_read_file(opts->input, &st.srclen);
  if (!st.src) {
    fprintf(stderr, "scop2flop: cannot read %s\n", opts->input);
    return -1;
  }
  /* pet_transform_C_source visits every SCoP of the file; the rewritten
   * source it produces is discarded. */
  FILE *sink = tmpfile();
  if (!sink) {
    fprintf(stderr, "scop2flop: cannot create a temporary file\n");
    free((char *)st.src);
    return -1;
  }
  int r = pet_transform_C_source(ctx, opts->input, sink, &collect, &st);
  fclose(sink);
  free((char *)st.src);
  if (r < 0 || st.error) {
    fprintf(stderr, "scop2flop: pet failed to extract SCoPs from %s\n",
            opts->input);
    return -1;
  }
  if (st.scop_index == 0) {
    fprintf(stderr,
            "scop2flop: no SCoP found in %s (mark it with #pragma scop and "
            "#pragma endscop%s)\n",
            opts->input, opts->autodetect ? "" : ", or use --autodetect");
    return -1;
  }
  return 0;
}

#endif
