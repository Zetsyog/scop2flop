#include "symtab.h"

#include <ctype.h>
#include <stdlib.h>
#include <string.h>

#include "lexer.h"
#include "util.h"

struct entry {
  char *name;
  enum s2f_type type;
  int forced;
};

struct s2f_symtab {
  struct entry *vars;
  size_t nvars, capvars;
  struct entry *types; /* typedef / macro type aliases */
  size_t ntypes, captypes;
};

struct s2f_symtab *s2f_symtab_new(void) {
  return s2f_calloc(1, sizeof(struct s2f_symtab));
}

void s2f_symtab_free(struct s2f_symtab *st) {
  if (!st)
    return;
  for (size_t i = 0; i < st->nvars; i++)
    free(st->vars[i].name);
  for (size_t i = 0; i < st->ntypes; i++)
    free(st->types[i].name);
  free(st->vars);
  free(st->types);
  free(st);
}

static struct entry *find(struct entry *v, size_t n, const char *name) {
  for (size_t i = 0; i < n; i++)
    if (!strcmp(v[i].name, name))
      return &v[i];
  return NULL;
}

static struct entry *add(struct entry **v, size_t *n, size_t *cap,
                         const char *name, enum s2f_type type) {
  s2f_reserve((void **)v, cap, *n + 1, sizeof(**v));
  struct entry *e = &(*v)[(*n)++];
  e->name = s2f_strdup(name);
  e->type = type;
  e->forced = 0;
  return e;
}

void s2f_symtab_declare(struct s2f_symtab *st, const char *name,
                        enum s2f_type type) {
  struct entry *e = find(st->vars, st->nvars, name);
  if (!e) {
    add(&st->vars, &st->nvars, &st->capvars, name, type);
    return;
  }
  if (!e->forced && type == S2F_FLOAT)
    e->type = S2F_FLOAT;
}

void s2f_symtab_set(struct s2f_symtab *st, const char *name,
                    enum s2f_type type) {
  struct entry *e = find(st->vars, st->nvars, name);
  if (!e)
    e = add(&st->vars, &st->nvars, &st->capvars, name, type);
  e->type = type;
  e->forced = 1;
}

int s2f_symtab_lookup(const struct s2f_symtab *st, const char *name,
                      enum s2f_type *type) {
  struct entry *e = find(st->vars, st->nvars, name);
  if (!e)
    return 0;
  *type = e->type;
  return 1;
}

static const char *const int_keywords[] = {
    "char",      "short",    "int",       "long",     "signed",
    "unsigned",  "_Bool",    "bool",      "size_t",   "ssize_t",
    "ptrdiff_t", "intptr_t", "uintptr_t", "intmax_t", "uintmax_t",
};

static const char *const float_keywords[] = {
    "float",    "double",    "_Float16",   "_Float32",
    "_Float64", "_Float128", "__float128",
};

/* Qualifiers and storage classes that may appear among type specifiers. */
static const char *const qualifiers[] = {
    "const",      "volatile",     "static", "extern", "register", "restrict",
    "__restrict", "__restrict__", "inline", "auto",   "_Complex",
};

static int in_list(const char *const *list, size_t n, const char *s,
                   size_t len) {
  for (size_t i = 0; i < n; i++)
    if (strlen(list[i]) == len && !strncmp(list[i], s, len))
      return 1;
  return 0;
}

#define IN(list, s, len) in_list(list, sizeof(list) / sizeof(*list), s, len)

/* intN_t / uintN_t */
static int is_stdint(const char *s, size_t len) {
  size_t i = 0;
  if (i < len && s[i] == 'u')
    i++;
  if (len - i < 6 || strncmp(s + i, "int", 3))
    return 0;
  i += 3;
  size_t d = i;
  while (i < len && isdigit((unsigned char)s[i]))
    i++;
  if (i == d)
    return 0;
  return len - i == 2 && s[i] == '_' && s[i + 1] == 't';
}

static int type_word(const struct s2f_symtab *st, const char *s, size_t len,
                     enum s2f_type *type) {
  if (IN(float_keywords, s, len)) {
    *type = S2F_FLOAT;
    return 1;
  }
  if (IN(int_keywords, s, len) || is_stdint(s, len)) {
    *type = S2F_INT;
    return 1;
  }
  for (size_t i = 0; i < st->ntypes; i++) {
    if (strlen(st->types[i].name) == len &&
        !strncmp(st->types[i].name, s, len)) {
      *type = st->types[i].type;
      return 1;
    }
  }
  return 0;
}

int s2f_symtab_type_name(const struct s2f_symtab *st, const char *name,
                         enum s2f_type *type) {
  return type_word(st, name, strlen(name), type);
}

static int is_qualifier(const struct s2f_token *t) {
  return t->kind == S2F_TOK_IDENT && IN(qualifiers, t->start, t->len);
}

/* Token stream with one token of lookahead. */
struct stream {
  struct s2f_lexer lx;
  struct s2f_token cur;
};

static void advance(struct stream *s) { s->cur = s2f_lexer_next(&s->lx); }

static void add_alias(struct s2f_symtab *st, const struct s2f_token *name,
                      enum s2f_type type) {
  char *n = s2f_strndup(name->start, name->len);
  struct entry *e = find(st->types, st->ntypes, n);
  if (e)
    e->type = type;
  else
    add(&st->types, &st->ntypes, &st->captypes, n, type);
  free(n);
}

/* Parse a type specifier sequence starting at the current token. Returns 1
 * and the resulting type if at least one type word was found. */
static int specifiers(struct s2f_symtab *st, struct stream *s,
                      enum s2f_type *type) {
  int found = 0;
  *type = S2F_INT;
  while (s->cur.kind == S2F_TOK_IDENT) {
    enum s2f_type t;
    if (is_qualifier(&s->cur)) {
      advance(s);
    } else if (type_word(st, s->cur.start, s->cur.len, &t)) {
      if (t == S2F_FLOAT)
        *type = S2F_FLOAT;
      found = 1;
      advance(s);
    } else {
      break;
    }
  }
  return found;
}

/* "#define NAME double" makes NAME a type alias. */
static void directive(struct s2f_symtab *st, const struct s2f_token *d) {
  struct stream s;
  s2f_lexer_init(&s.lx, d->start + 1, d->len - 1, 0);
  advance(&s);
  if (!s2f_tok_is(&s.cur, "define"))
    return;
  advance(&s);
  if (s.cur.kind != S2F_TOK_IDENT)
    return;
  struct s2f_token name = s.cur;
  /* Function-like macros have '(' right after the name. */
  if (name.start + name.len < d->start + d->len && name.start[name.len] == '(')
    return;
  advance(&s);
  enum s2f_type type;
  if (!specifiers(st, &s, &type))
    return;
  if (s.cur.kind == S2F_TOK_END)
    add_alias(st, &name, type);
}

static int is_punct(const struct s2f_token *t, const char *p) {
  return t->kind == S2F_TOK_PUNCT && s2f_tok_is(t, p);
}

/* Skip an initializer or array dimensions up to the next ',' ';' or closing
 * delimiter at nesting depth 0. */
static void skip_to_separator(struct stream *s) {
  int depth = 0;
  while (s->cur.kind != S2F_TOK_END) {
    if (s->cur.kind == S2F_TOK_PUNCT) {
      char c = s->cur.start[0];
      if (s->cur.len == 1 && (c == '(' || c == '[' || c == '{'))
        depth++;
      else if (s->cur.len == 1 && (c == ')' || c == ']' || c == '}')) {
        if (depth == 0)
          return;
        depth--;
      } else if (depth == 0 && s->cur.len == 1 && (c == ',' || c == ';'))
        return;
    }
    advance(s);
  }
}

/* Declarators after a specifier sequence: "*p, A[N][M] = {0}, x". */
static void declarators(struct s2f_symtab *st, struct stream *s,
                        enum s2f_type type, int is_typedef) {
  for (;;) {
    while (is_punct(&s->cur, "*") || is_qualifier(&s->cur))
      advance(s);
    if (s->cur.kind != S2F_TOK_IDENT)
      return;
    struct s2f_token name = s->cur;
    advance(s);
    if (is_punct(&s->cur, "(")) /* function declaration or definition */
      return;
    if (is_typedef) {
      add_alias(st, &name, type);
    } else {
      char *n = s2f_strndup(name.start, name.len);
      s2f_symtab_declare(st, n, type);
      free(n);
    }
    skip_to_separator(s);
    if (!is_punct(&s->cur, ","))
      return;
    advance(s);
    /* In a parameter list the next item starts with its own type. */
    enum s2f_type t;
    if (s->cur.kind == S2F_TOK_IDENT &&
        (type_word(st, s->cur.start, s->cur.len, &t) || is_qualifier(&s->cur)))
      return;
  }
}

void s2f_symtab_scan(struct s2f_symtab *st, const char *src, size_t len) {
  struct stream s;
  s2f_lexer_init(&s.lx, src, len, 1);
  advance(&s);
  while (s.cur.kind != S2F_TOK_END) {
    if (s.cur.kind == S2F_TOK_DIRECTIVE) {
      struct s2f_token d = s.cur;
      directive(st, &d);
      advance(&s);
      continue;
    }
    int is_typedef = 0;
    if (s.cur.kind == S2F_TOK_IDENT && s2f_tok_is(&s.cur, "typedef")) {
      is_typedef = 1;
      advance(&s);
    }
    enum s2f_type type;
    if (s.cur.kind == S2F_TOK_IDENT && specifiers(st, &s, &type)) {
      declarators(st, &s, type, is_typedef);
      continue;
    }
    if (!is_typedef)
      advance(&s);
  }
}
