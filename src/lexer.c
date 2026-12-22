#include "lexer.h"

#include <ctype.h>
#include <string.h>

void s2f_lexer_init(struct s2f_lexer *lx, const char *src, size_t len,
                    int directives) {
  lx->begin = src;
  lx->p = src;
  lx->end = src + len;
  lx->directives = directives;
}

int s2f_tok_is(const struct s2f_token *t, const char *s) {
  size_t n = strlen(s);
  return t->len == n && !strncmp(t->start, s, n);
}

static int at_line_start(const struct s2f_lexer *lx, const char *p) {
  while (p > lx->begin && (p[-1] == ' ' || p[-1] == '\t'))
    p--;
  return p == lx->begin || p[-1] == '\n';
}

/* Skip whitespace and comments. */
static void skip_space(struct s2f_lexer *lx) {
  for (;;) {
    while (lx->p < lx->end && isspace((unsigned char)*lx->p))
      lx->p++;
    if (lx->end - lx->p >= 2 && lx->p[0] == '/' && lx->p[1] == '/') {
      while (lx->p < lx->end && *lx->p != '\n')
        lx->p++;
      continue;
    }
    if (lx->end - lx->p >= 2 && lx->p[0] == '/' && lx->p[1] == '*') {
      const char *q = lx->p + 2;
      while (q + 1 < lx->end && !(q[0] == '*' && q[1] == '/'))
        q++;
      lx->p = q + 1 < lx->end ? q + 2 : lx->end;
      continue;
    }
    break;
  }
}

static const char *const puncts[] = {
    "<<=", ">>=", "...", "->", "++", "--", "<<", ">>", "<=", ">=", "==",
    "!=",  "&&",  "||",  "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
};

/* Scan a numeric literal starting at p. */
static struct s2f_token number(struct s2f_lexer *lx) {
  const char *s = lx->p, *p = lx->p;
  int is_float = 0;
  if (p + 1 < lx->end && p[0] == '0' && (p[1] == 'x' || p[1] == 'X')) {
    p += 2;
    while (p < lx->end && (isxdigit((unsigned char)*p) || *p == '.')) {
      if (*p == '.')
        is_float = 1;
      p++;
    }
    if (p < lx->end && (*p == 'p' || *p == 'P')) {
      is_float = 1;
      p++;
      if (p < lx->end && (*p == '+' || *p == '-'))
        p++;
      while (p < lx->end && isdigit((unsigned char)*p))
        p++;
    }
  } else {
    while (p < lx->end && (isdigit((unsigned char)*p) || *p == '.')) {
      if (*p == '.')
        is_float = 1;
      p++;
    }
    if (p < lx->end && (*p == 'e' || *p == 'E')) {
      is_float = 1;
      p++;
      if (p < lx->end && (*p == '+' || *p == '-'))
        p++;
      while (p < lx->end && isdigit((unsigned char)*p))
        p++;
    }
  }
  /* Suffixes: u, l, ll, f, ... An 'f' suffix makes a float only after a
   * decimal literal with a point or exponent, which is_float already says. */
  while (p < lx->end && isalnum((unsigned char)*p))
    p++;
  lx->p = p;
  struct s2f_token t = {is_float ? S2F_TOK_FLOAT : S2F_TOK_INT, s,
                        (size_t)(p - s)};
  return t;
}

static struct s2f_token quoted(struct s2f_lexer *lx, char q) {
  const char *s = lx->p;
  const char *p = s + 1;
  while (p < lx->end && *p != q) {
    if (*p == '\\' && p + 1 < lx->end)
      p++;
    p++;
  }
  if (p >= lx->end) {
    lx->p = lx->end;
    struct s2f_token t = {S2F_TOK_ERROR, s, (size_t)(lx->end - s)};
    return t;
  }
  lx->p = p + 1;
  struct s2f_token t = {q == '"' ? S2F_TOK_STRING : S2F_TOK_INT, s,
                        (size_t)(lx->p - s)};
  return t;
}

struct s2f_token s2f_lexer_next(struct s2f_lexer *lx) {
  skip_space(lx);
  struct s2f_token t = {S2F_TOK_END, lx->p, 0};
  if (lx->p >= lx->end)
    return t;

  const char *s = lx->p;
  char ch = *s;

  if (lx->directives && ch == '#' && at_line_start(lx, s)) {
    const char *p = s;
    while (p < lx->end && *p != '\n') {
      if (*p == '\\' && p + 1 < lx->end && p[1] == '\n')
        p++;
      p++;
    }
    lx->p = p;
    t.kind = S2F_TOK_DIRECTIVE;
    t.len = (size_t)(p - s);
    return t;
  }

  if (isalpha((unsigned char)ch) || ch == '_') {
    const char *p = s;
    while (p < lx->end && (isalnum((unsigned char)*p) || *p == '_'))
      p++;
    lx->p = p;
    t.kind = S2F_TOK_IDENT;
    t.len = (size_t)(p - s);
    return t;
  }
  if (isdigit((unsigned char)ch) ||
      (ch == '.' && s + 1 < lx->end && isdigit((unsigned char)s[1])))
    return number(lx);
  if (ch == '"' || ch == '\'')
    return quoted(lx, ch);

  for (size_t i = 0; i < sizeof(puncts) / sizeof(*puncts); i++) {
    size_t n = strlen(puncts[i]);
    if ((size_t)(lx->end - s) >= n && !strncmp(s, puncts[i], n)) {
      lx->p = s + n;
      t.kind = S2F_TOK_PUNCT;
      t.len = n;
      return t;
    }
  }
  if (strchr("+-*/%<>=!~&|^?:;,.()[]{}#", ch)) {
    lx->p = s + 1;
    t.kind = S2F_TOK_PUNCT;
    t.len = 1;
    return t;
  }
  lx->p = s + 1;
  t.kind = S2F_TOK_ERROR;
  t.len = 1;
  return t;
}
