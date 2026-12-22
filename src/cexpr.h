/* Parser for the C expression statements that Clan stores as text. */
#ifndef SCOP2FLOP_CEXPR_H
#define SCOP2FLOP_CEXPR_H

#include "ast.h"
#include "symtab.h"

/* Parse the statement "text" (an expression, optionally followed by ';').
 * Names are typed with "st": unknown variables are floating-point.
 * Returns NULL and sets *err (to be freed) on a syntax error. */
struct s2f_node *s2f_cexpr_parse(const char *text, const struct s2f_symtab *st,
                                 char **err);

#endif
