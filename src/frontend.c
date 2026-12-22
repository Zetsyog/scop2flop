#include "frontend.h"

#include <stdlib.h>
#include <string.h>

#include "util.h"

struct s2f_stmt *s2f_program_add(struct s2f_program *prog) {
  s2f_reserve((void **)&prog->stmts, &prog->cap, prog->n + 1,
              sizeof(*prog->stmts));
  struct s2f_stmt *s = &prog->stmts[prog->n++];
  memset(s, 0, sizeof(*s));
  s2f_ops_init(&s->ops);
  return s;
}

void s2f_program_clear(struct s2f_program *prog) {
  for (size_t i = 0; i < prog->n; i++) {
    struct s2f_stmt *s = &prog->stmts[i];
    free(s->label);
    free(s->text);
    isl_set_free(s->domain);
    s2f_ops_clear(&s->ops);
  }
  free(prog->stmts);
  memset(prog, 0, sizeof(*prog));
}
