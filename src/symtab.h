/* Name -> type table, filled from a light scan of the declarations in a C
 * source file. Clan only provides the text of statements, so this is how the
 * Clan frontend tells integer variables from floating-point ones. */
#ifndef SCOP2FLOP_SYMTAB_H
#define SCOP2FLOP_SYMTAB_H

#include <stddef.h>

#include "ast.h"

struct s2f_symtab;

struct s2f_symtab *s2f_symtab_new(void);
void s2f_symtab_free(struct s2f_symtab *st);

/* Declare variable "name" with type "type". A name declared both as an
 * integer and as a floating-point variable is treated as floating-point. */
void s2f_symtab_declare(struct s2f_symtab *st, const char *name,
                        enum s2f_type type);
/* Force the type of "name", overriding declarations. */
void s2f_symtab_set(struct s2f_symtab *st, const char *name,
                    enum s2f_type type);
/* Returns 1 and sets *type if "name" is a known variable. */
int s2f_symtab_lookup(const struct s2f_symtab *st, const char *name,
                      enum s2f_type *type);
/* Returns 1 and sets *type if "name" is a type name (keyword, typedef or
 * object-like macro expanding to a type). */
int s2f_symtab_type_name(const struct s2f_symtab *st, const char *name,
                         enum s2f_type *type);

/* Scan "src" for declarations ("double A[N][N], x;", "int i;", function
 * parameters, typedefs and "#define DATA_TYPE double"). */
void s2f_symtab_scan(struct s2f_symtab *st, const char *src, size_t len);

#endif
