#include "cexpr.h"

#include <setjmp.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>

#include "lexer.h"
#include "util.h"

struct parser {
  struct s2f_lexer lx;
  struct s2f_token cur;
  struct s2f_token next; /* one token of lookahead beyond cur */
  const struct s2f_symtab *st;
  jmp_buf fail;
  char *err;
  /* Nodes are tracked so that they can be freed on a syntax error. */
  struct s2f_node **live;
  size_t nlive, caplive;
};

static void advance(struct parser *p) {
  p->cur = p->next;
  p->next = s2f_lexer_next(&p->lx);
}

static void error(struct parser *p, const char *fmt, ...) {
  char buf[256];
  va_list ap;
  va_start(ap, fmt);
  vsnprintf(buf, sizeof(buf), fmt, ap);
  va_end(ap);
  p->err = s2f_strdup(buf);
  longjmp(p->fail, 1);
}

static void error_at(struct parser *p, const char *what) {
  if (p->cur.kind == S2F_TOK_END)
    error(p, "%s at end of statement", what);
  error(p, "%s at '%.*s'", what, (int)p->cur.len, p->cur.start);
}

/* Register a freshly built node; its children are now owned by it. */
static struct s2f_node *track(struct parser *p, struct s2f_node *n) {
  for (int i = 0; i < n->nargs; i++) {
    for (size_t j = 0; j < p->nlive; j++) {
      if (p->live[j] == n->args[i]) {
        p->live[j] = p->live[--p->nlive];
        break;
      }
    }
  }
  s2f_reserve((void **)&p->live, &p->caplive, p->nlive + 1, sizeof(*p->live));
  p->live[p->nlive++] = n;
  return n;
}

static void untrack(struct parser *p, struct s2f_node *n) {
  for (size_t j = 0; j < p->nlive; j++) {
    if (p->live[j] == n) {
      p->live[j] = p->live[--p->nlive];
      return;
    }
  }
}

static void drop(struct parser *p, struct s2f_node *n) {
  untrack(p, n);
  s2f_node_free(n);
}

static int is_punct(const struct s2f_token *t, const char *s) {
  return t->kind == S2F_TOK_PUNCT && s2f_tok_is(t, s);
}

static void expect(struct parser *p, const char *s) {
  if (!is_punct(&p->cur, s)) {
    char what[32];
    snprintf(what, sizeof(what), "expected '%s'", s);
    error_at(p, what);
  }
  advance(p);
}

static char *tok_str(const struct s2f_token *t) {
  return s2f_strndup(t->start, t->len);
}

static enum s2f_type var_type(struct parser *p, const char *name) {
  enum s2f_type t;
  if (s2f_symtab_lookup(p->st, name, &t))
    return t;
  return S2F_FLOAT;
}

static int is_type_word(struct parser *p, const struct s2f_token *t,
                        enum s2f_type *type) {
  static const char *const quals[] = {"const", "volatile", "signed", "unsigned",
                                      "struct"};
  if (t->kind != S2F_TOK_IDENT)
    return 0;
  for (size_t i = 0; i < sizeof(quals) / sizeof(*quals); i++) {
    if (s2f_tok_is(t, quals[i])) {
      *type = S2F_INT;
      return 1;
    }
  }
  char *s = tok_str(t);
  int r = s2f_symtab_type_name(p->st, s, type);
  free(s);
  return r;
}

enum {
  PREC_COMMA = 1,
  PREC_ASSIGN,
  PREC_COND,
  PREC_LOR,
  PREC_LAND,
  PREC_BOR,
  PREC_BXOR,
  PREC_BAND,
  PREC_EQ,
  PREC_REL,
  PREC_SHIFT,
  PREC_ADD,
  PREC_MUL,
};

struct binop {
  const char *tok;
  int prec;
  enum s2f_opcode op;
  int assign;
};

static const struct binop binops[] = {
    {",", PREC_COMMA, S2F_B_ASSIGN, 0}, {"=", PREC_ASSIGN, S2F_B_ASSIGN, 1},
    {"+=", PREC_ASSIGN, S2F_B_ADD, 1},  {"-=", PREC_ASSIGN, S2F_B_SUB, 1},
    {"*=", PREC_ASSIGN, S2F_B_MUL, 1},  {"/=", PREC_ASSIGN, S2F_B_DIV, 1},
    {"%=", PREC_ASSIGN, S2F_B_MOD, 1},  {"&=", PREC_ASSIGN, S2F_B_BIT, 1},
    {"|=", PREC_ASSIGN, S2F_B_BIT, 1},  {"^=", PREC_ASSIGN, S2F_B_BIT, 1},
    {"<<=", PREC_ASSIGN, S2F_B_BIT, 1}, {">>=", PREC_ASSIGN, S2F_B_BIT, 1},
    {"?", PREC_COND, S2F_B_ASSIGN, 0},  {"||", PREC_LOR, S2F_B_LOGIC, 0},
    {"&&", PREC_LAND, S2F_B_LOGIC, 0},  {"|", PREC_BOR, S2F_B_BIT, 0},
    {"^", PREC_BXOR, S2F_B_BIT, 0},     {"&", PREC_BAND, S2F_B_BIT, 0},
    {"==", PREC_EQ, S2F_B_CMP, 0},      {"!=", PREC_EQ, S2F_B_CMP, 0},
    {"<", PREC_REL, S2F_B_CMP, 0},      {">", PREC_REL, S2F_B_CMP, 0},
    {"<=", PREC_REL, S2F_B_CMP, 0},     {">=", PREC_REL, S2F_B_CMP, 0},
    {"<<", PREC_SHIFT, S2F_B_BIT, 0},   {">>", PREC_SHIFT, S2F_B_BIT, 0},
    {"+", PREC_ADD, S2F_B_ADD, 0},      {"-", PREC_ADD, S2F_B_SUB, 0},
    {"*", PREC_MUL, S2F_B_MUL, 0},      {"/", PREC_MUL, S2F_B_DIV, 0},
    {"%", PREC_MUL, S2F_B_MOD, 0},
};

static const struct binop *find_binop(const struct s2f_token *t) {
  if (t->kind != S2F_TOK_PUNCT)
    return NULL;
  for (size_t i = 0; i < sizeof(binops) / sizeof(*binops); i++)
    if (s2f_tok_is(t, binops[i].tok))
      return &binops[i];
  return NULL;
}

static struct s2f_node *expr(struct parser *p, int min_prec);
static struct s2f_node *unary(struct parser *p);

static struct s2f_node *primary(struct parser *p) {
  struct s2f_token t = p->cur;
  switch (t.kind) {
  case S2F_TOK_IDENT: {
    advance(p);
    if (s2f_tok_is(&t, "sizeof")) {
      /* sizeof is a compile-time integer constant: parse and drop the
       * operand. */
      if (is_punct(&p->cur, "(")) {
        enum s2f_type ty;
        if (is_type_word(p, &p->next, &ty)) {
          int depth = 0;
          do {
            if (is_punct(&p->cur, "("))
              depth++;
            else if (is_punct(&p->cur, ")"))
              depth--;
            if (p->cur.kind == S2F_TOK_END)
              error_at(p, "unterminated sizeof");
            advance(p);
          } while (depth > 0);
          return track(p, s2f_node_lit(S2F_INT));
        }
      }
      drop(p, unary(p));
      return track(p, s2f_node_lit(S2F_INT));
    }
    char *name = tok_str(&t);
    struct s2f_node *n = track(p, s2f_node_var(name, var_type(p, name)));
    free(name);
    return n;
  }
  case S2F_TOK_INT:
  case S2F_TOK_STRING:
    advance(p);
    return track(p, s2f_node_lit(S2F_INT));
  case S2F_TOK_FLOAT:
    advance(p);
    return track(p, s2f_node_lit(S2F_FLOAT));
  case S2F_TOK_PUNCT:
    if (s2f_tok_is(&t, "(")) {
      advance(p);
      struct s2f_node *n = expr(p, PREC_COMMA);
      expect(p, ")");
      return n;
    }
    break;
  default:
    break;
  }
  error_at(p, "expected an expression");
  return NULL;
}

static struct s2f_node *postfix(struct parser *p) {
  struct s2f_node *n = primary(p);
  for (;;) {
    if (is_punct(&p->cur, "[")) {
      /* Subscripts are address computations: parse them for syntax only. */
      advance(p);
      drop(p, expr(p, PREC_COMMA));
      expect(p, "]");
    } else if (is_punct(&p->cur, "(")) {
      if (n->kind != S2F_VAR)
        error_at(p, "unsupported call through an expression");
      advance(p);
      /* Collect the arguments in a tracked holder node so that they are
       * freed if a syntax error occurs half-way. */
      struct s2f_node *holder =
          track(p, s2f_node_new(S2F_COMMA, S2F_B_ASSIGN, S2F_INT, NULL, 0));
      size_t cap = 0;
      if (!is_punct(&p->cur, ")")) {
        for (;;) {
          struct s2f_node *arg = expr(p, PREC_ASSIGN);
          size_t need = (size_t)holder->nargs + 1;
          s2f_reserve((void **)&holder->args, &cap, need,
                      sizeof(*holder->args));
          holder->args[holder->nargs++] = arg;
          untrack(p, arg); /* now owned by "holder" */
          if (!is_punct(&p->cur, ","))
            break;
          advance(p);
        }
      }
      expect(p, ")");
      char *name = s2f_strdup(n->name);
      drop(p, n);
      struct s2f_node *call = s2f_node_call(name, holder->nargs, holder->args);
      free(name);
      holder->nargs = 0;
      drop(p, holder);
      n = track(p, call);
    } else if (is_punct(&p->cur, ".") || is_punct(&p->cur, "->")) {
      advance(p);
      if (p->cur.kind != S2F_TOK_IDENT)
        error_at(p, "expected a member name");
      /* A member has the type declared for its name, if any. */
      char *field = tok_str(&p->cur);
      advance(p);
      enum s2f_type t;
      if (!s2f_symtab_lookup(p->st, field, &t))
        t = S2F_FLOAT;
      drop(p, n);
      n = track(p, s2f_node_var(field, t));
      free(field);
    } else if (is_punct(&p->cur, "++") || is_punct(&p->cur, "--")) {
      advance(p);
      n = track(p, s2f_node_incdec(n));
    } else {
      return n;
    }
  }
}

static struct s2f_node *unary(struct parser *p) {
  struct s2f_token t = p->cur;
  if (t.kind == S2F_TOK_PUNCT) {
    if (s2f_tok_is(&t, "++") || s2f_tok_is(&t, "--")) {
      advance(p);
      return track(p, s2f_node_incdec(unary(p)));
    }
    static const struct {
      const char *tok;
      enum s2f_opcode op;
    } uops[] = {{"-", S2F_U_NEG}, {"+", S2F_U_PLUS},  {"!", S2F_U_NOT},
                {"~", S2F_U_NOT}, {"*", S2F_U_DEREF}, {"&", S2F_U_ADDR}};
    for (size_t i = 0; i < sizeof(uops) / sizeof(*uops); i++) {
      if (s2f_tok_is(&t, uops[i].tok)) {
        advance(p);
        return track(p, s2f_node_unary(uops[i].op, unary(p)));
      }
    }
    enum s2f_type ty;
    if (s2f_tok_is(&t, "(") && is_type_word(p, &p->next, &ty)) {
      /* Cast: "(" type-words "*"* ")" unary */
      advance(p);
      enum s2f_type cast = S2F_INT, w;
      while (is_type_word(p, &p->cur, &w)) {
        if (w == S2F_FLOAT)
          cast = S2F_FLOAT;
        advance(p);
      }
      while (is_punct(&p->cur, "*"))
        advance(p);
      expect(p, ")");
      return track(p, s2f_node_cast(cast, unary(p)));
    }
  }
  return postfix(p);
}

static struct s2f_node *expr(struct parser *p, int min_prec) {
  struct s2f_node *lhs = unary(p);
  for (;;) {
    const struct binop *b = find_binop(&p->cur);
    if (!b || b->prec < min_prec)
      return lhs;
    advance(p);
    if (b->prec == PREC_COND) {
      struct s2f_node *then = expr(p, PREC_COMMA);
      expect(p, ":");
      struct s2f_node *els = expr(p, PREC_COND);
      lhs = track(p, s2f_node_cond(lhs, then, els));
    } else if (b->assign) {
      struct s2f_node *rhs = expr(p, PREC_ASSIGN);
      lhs = track(p, s2f_node_assign(b->op, lhs, rhs));
    } else if (b->prec == PREC_COMMA) {
      struct s2f_node *rhs = expr(p, PREC_ASSIGN);
      lhs = track(p, s2f_node_comma(lhs, rhs));
    } else {
      struct s2f_node *rhs = expr(p, b->prec + 1);
      lhs = track(p, s2f_node_binary(b->op, lhs, rhs));
    }
  }
}

struct s2f_node *s2f_cexpr_parse(const char *text, const struct s2f_symtab *st,
                                 char **err) {
  struct parser p;
  memset(&p, 0, sizeof(p));
  p.st = st;
  s2f_lexer_init(&p.lx, text, strlen(text), 0);
  p.next = s2f_lexer_next(&p.lx);
  advance(&p);
  *err = NULL;

  struct s2f_node *volatile result = NULL;
  if (setjmp(p.fail) == 0) {
    struct s2f_node *n = expr(&p, PREC_COMMA);
    if (is_punct(&p.cur, ";"))
      advance(&p);
    if (p.cur.kind != S2F_TOK_END)
      error_at(&p, "unexpected token");
    result = n;
  } else {
    for (size_t i = 0; i < p.nlive; i++)
      s2f_node_free(p.live[i]);
    *err = p.err;
  }
  free(p.live);
  return result;
}
