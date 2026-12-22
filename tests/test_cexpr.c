/* Unit tests for statement parsing, typing and operation counting. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "ast.h"
#include "cexpr.h"
#include "ops.h"
#include "symtab.h"

/* Declarations shared by the cases: the symbol table is filled from them the
 * same way the Clan frontend scans a source file. */
static const char decls[] =
    "#define DATA_TYPE double\n"
    "typedef float real;\n"
    "void kernel(int n, int m, double alpha, double A[n][m], double B[n][m],\n"
    "            double C[n][m], DATA_TYPE q, real r, int *idx) {\n"
    "  int i, j, k;\n"
    "  double a, b, c, x, y, *p;\n"
    "  struct { double v; int len; } s;\n"
    "  for (int t = 0; t < n; t++) ;\n"
    "}\n";

static int failures, total;

static char *count_to_str(const char *text, int fma, int count_int,
                          const char *const *weights, char **err) {
  struct s2f_symtab *st = s2f_symtab_new();
  s2f_symtab_scan(st, decls, strlen(decls));
  struct s2f_node *n = s2f_cexpr_parse(text, st, err);
  s2f_symtab_free(st);
  if (!n)
    return NULL;

  struct s2f_weights w;
  s2f_weights_init(&w);
  for (; weights && *weights; weights++)
    if (s2f_weights_parse(&w, *weights))
      abort();
  struct s2f_count_opts opts = {count_int, fma};
  struct s2f_ops ops;
  s2f_ops_init(&ops);
  s2f_ast_count(n, &opts, &w, &ops);
  s2f_node_free(n);

  char *buf = NULL;
  size_t len = 0;
  FILE *f = open_memstream(&buf, &len);
  s2f_ops_print(f, &ops);
  fclose(f);
  s2f_ops_clear(&ops);
  s2f_weights_clear(&w);
  return buf;
}

static void check_w(const char *text, int fma, int count_int,
                    const char *const *weights, const char *expected) {
  total++;
  char *err = NULL;
  char *got = count_to_str(text, fma, count_int, weights, &err);
  if (!got) {
    printf("FAIL: \"%s\": parse error: %s\n", text, err);
    failures++;
  } else if (strcmp(got, expected)) {
    printf("FAIL: \"%s\"%s%s: expected \"%s\", got \"%s\"\n", text,
           fma ? " --fma" : "", count_int ? " --count-int" : "", expected, got);
    failures++;
  }
  free(got);
  free(err);
}

static void check(const char *text, const char *expected) {
  check_w(text, 0, 0, NULL, expected);
}

static void check_error(const char *text) {
  total++;
  char *err = NULL;
  char *got = count_to_str(text, 0, 0, NULL, &err);
  if (got) {
    printf("FAIL: \"%s\": expected a parse error, got \"%s\"\n", text, got);
    failures++;
  }
  free(got);
  free(err);
}

static void check_weight(const char *spec, int ok) {
  total++;
  struct s2f_weights w;
  s2f_weights_init(&w);
  int r = s2f_weights_parse(&w, spec);
  if ((r == 0) != ok) {
    printf("FAIL: weight \"%s\": expected %s\n", spec,
           ok ? "success" : "an error");
    failures++;
  }
  s2f_weights_clear(&w);
}

int main(void) {
  /* Basic arithmetic. */
  check("a = b + c;", "add=1");
  check("a = b - c", "sub=1");
  check("A[i][j] = A[i][j] - B[i][j] / C[i][j];", "sub=1 div=1");
  check("x = (a + b) * (a - b);", "add=1 sub=1 mul=1");

  /* Compound assignments count their operator. */
  check("C[i][j] += A[i][k] * B[k][j];", "add=1 mul=1");
  check("C[i][j] *= alpha;", "mul=1");
  check("x -= y;", "sub=1");
  check("x /= 2;", "div=1");

  /* Unary minus is a negation, not a subtraction. */
  check("x = -y;", "neg=1");
  check("x = - y * c;", "mul=1 neg=1");
  check("x = +y;", "none");

  /* Exponents in literals are not operators. */
  check("x = 1e-5 * y;", "mul=1");
  check("x = y - 1.5e+3;", "sub=1");
  check("x = 0x1p-3 * y;", "mul=1");
  check("x = .5f * y;", "mul=1");

  /* Subscripts are address computations. */
  check("A[i+1][j-1] = 0.0;", "none");
  check("x = A[i*2][j+k];", "none");
  check("x = A[idx[i] + 1][j];", "none");

  /* Integer arithmetic is only counted with --count-int. */
  check("k = i + 1;", "none");
  check("k = i * j + k % 3;", "none");
  check_w("k = i * j + k % 3;", 0, 1, NULL, "add=1 mul=1 div=1");
  check("x = 2 * 3;", "none");
  check("x = x * 2;", "mul=1");
  check("i++;", "none");
  check("x++;", "add=1");
  check("--x;", "add=1");

  /* Casts change the type of the operation. */
  check("x = (double)i / j;", "div=1");
  check("k = (int)x * i;", "none");
  check("x = (DATA_TYPE)(i + j);", "none");

  /* Types from typedefs and #define. */
  check("q = q * r;", "mul=1");
  check("r = r + 1;", "add=1");

  /* Pointers and members. */
  check("*p = *p * x;", "mul=1");
  check("p[i] = p[i] + 1.0;", "add=1");
  check("s.v = s.v * 2;", "mul=1");
  check("s.len = s.len * 2;", "none");

  /* Comparisons and the conditional operator: only the costlier branch. */
  check("x = y > 0.0 ? y * y : -y;", "mul=1 cmp=1");
  check("x = i > j ? a + b : a;", "add=1");
  check("x = i > j ? a : a / b;", "div=1");
  {
    const char *w[] = {"neg=5", NULL};
    check_w("x = y > 0.0 ? y * y : -y;", 0, 0, w, "neg=1 cmp=1");
  }

  /* Calls. */
  check("y = sqrt(x);", "sqrt()=1");
  check("y = sqrtf(x) + expl(x);", "add=1 sqrt()=1 exp()=1");
  check("x = foo(a, b + c) * 2;", "add=1 mul=1 foo()=1");
  check("S1(i, j);", "S1()=1");
  check("x = fma(a, b, c);", "fma=1");

  /* FMA fusion. */
  check_w("C[i][j] += A[i][k] * B[k][j];", 1, 0, NULL, "fma=1");
  check_w("x = a * b + c;", 1, 0, NULL, "fma=1");
  check_w("x = c - a * b;", 1, 0, NULL, "fma=1");
  check_w("x = a * b + c * y;", 1, 0, NULL, "mul=1 fma=1");
  check_w("x = alpha * a * b + c;", 1, 0, NULL, "mul=1 fma=1");
  check_w("x = a * b;", 1, 0, NULL, "mul=1");
  check_w("k = i * j + k;", 1, 0, NULL, "none");

  /* Several expressions. */
  check("x = a + b, y = a * b;", "add=1 mul=1");

  /* Syntax errors are reported, not miscounted. */
  check_error("x = a + ;");
  check_error("x = (a + b;");
  check_error("x = a b;");
  check_error("x = foo(a, b;");
  check_error("x = A[i;");

  /* Weight specifications. */
  check_weight("div=4", 1);
  check_weight("sqrt=8", 1);
  check_weight("fma=1/2", 1);
  check_weight("call=1", 1);
  check_weight("math=2", 1);
  check_weight("add=-1", 0);
  check_weight("add=1/0", 0);
  check_weight("add=", 0);
  check_weight("=1", 0);
  check_weight("add", 0);
  check_weight("foo bar=1", 0);
  check_weight("add=1.5", 0);

  printf("%d/%d checks passed\n", total - failures, total);
  return failures ? 1 : 0;
}
