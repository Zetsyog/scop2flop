/* Minimal C tokenizer used to parse statement bodies and scan declarations. */
#ifndef SCOP2FLOP_LEXER_H
#define SCOP2FLOP_LEXER_H

#include <stddef.h>

enum s2f_tok_kind {
  S2F_TOK_END,
  S2F_TOK_IDENT,
  S2F_TOK_INT,   /* integer or character literal */
  S2F_TOK_FLOAT, /* floating-point literal */
  S2F_TOK_STRING,
  S2F_TOK_PUNCT,     /* operator or punctuator; text holds it */
  S2F_TOK_DIRECTIVE, /* a whole preprocessor line, from '#' (scan mode only) */
  S2F_TOK_ERROR,
};

struct s2f_token {
  enum s2f_tok_kind kind;
  const char *start;
  size_t len;
};

struct s2f_lexer {
  const char *begin;
  const char *p;
  const char *end;
  int directives; /* report preprocessor lines as S2F_TOK_DIRECTIVE */
};

void s2f_lexer_init(struct s2f_lexer *lx, const char *src, size_t len,
                    int directives);
struct s2f_token s2f_lexer_next(struct s2f_lexer *lx);

/* Does token "t" have exactly the text "s"? */
int s2f_tok_is(const struct s2f_token *t, const char *s);

#endif
