#include <getopt.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <isl/ctx.h>

#include "flops.h"
#include "frontend.h"
#include "options.h"
#include "util.h"

#ifndef SCOP2FLOP_VERSION
#define SCOP2FLOP_VERSION "unknown"
#endif

static void usage(FILE *f, const char *prog) {
  fprintf(
      f,
      "Usage: %s [OPTION]... FILE.c [PARAM=VALUE]...\n"
      "Count the floating-point operations executed by the SCoPs (static\n"
      "control parts) of FILE.c. With a value for every parameter the count\n"
      "is an exact integer; otherwise it is printed as a piecewise\n"
      "quasi-polynomial in the remaining parameters.\n"
      "\n"
      "Options:\n"
      "  -f, --frontend=NAME   SCoP extractor: clan (default) or pet%s\n"
      "  -w, --weight=OP=W     weight of an operation (repeatable). OP is one\n"
      "                        of add sub mul div neg cmp fma, 'math' (known\n"
      "                        math functions), 'call' (other functions) or a\n"
      "                        function name; W is an integer or a fraction\n"
      "                        such as 1/2. Defaults: add=sub=mul=div=1,\n"
      "                        neg=cmp=0, fma=2, math=1, call=0\n"
      "      --fma             count a multiplication feeding an addition or\n"
      "                        subtraction as one fma\n"
      "      --count-int       also count integer arithmetic\n"
      "      --autodetect      detect SCoPs without #pragma scop/endscop\n"
      "  -I DIR                add an include directory (pet only)\n"
      "  -D NAME[=VALUE]       define a macro (pet only)\n"
      "  -v, --verbose         print a per-statement breakdown on stderr\n"
      "  -h, --help            print this help\n"
      "      --version         print the version\n"
      "\n"
      "Exit status: 0 on success, 1 on usage or input errors, 2 on invalid\n"
      "parameter values, 3 if the count cannot be computed.\n",
      prog, s2f_pet_available() ? "" : " (pet not built in)");
}

enum {
  OPT_FMA = 256,
  OPT_COUNT_INT,
  OPT_AUTODETECT,
  OPT_VERSION,
};

static const struct option long_options[] = {
    {"frontend", required_argument, NULL, 'f'},
    {"weight", required_argument, NULL, 'w'},
    {"fma", no_argument, NULL, OPT_FMA},
    {"count-int", no_argument, NULL, OPT_COUNT_INT},
    {"autodetect", no_argument, NULL, OPT_AUTODETECT},
    {"verbose", no_argument, NULL, 'v'},
    {"help", no_argument, NULL, 'h'},
    {"version", no_argument, NULL, OPT_VERSION},
    {NULL, 0, NULL, 0},
};

static void push(const char ***v, size_t *n, const char *s) {
  *v = s2f_realloc((void *)*v, (*n + 1) * sizeof(**v));
  (*v)[(*n)++] = s;
}

int main(int argc, char **argv) {
  struct s2f_options opts;
  memset(&opts, 0, sizeof(opts));
  s2f_weights_init(&opts.weights);
  int status = S2F_ERR_USAGE;

  int c;
  while ((c = getopt_long(argc, argv, "f:w:I:D:vh", long_options, NULL)) !=
         -1) {
    switch (c) {
    case 'f':
      if (!strcmp(optarg, "clan")) {
        opts.frontend = S2F_FRONTEND_CLAN;
      } else if (!strcmp(optarg, "pet")) {
        opts.frontend = S2F_FRONTEND_PET;
      } else {
        fprintf(stderr, "scop2flop: unknown frontend '%s'\n", optarg);
        goto out;
      }
      break;
    case 'w':
      if (s2f_weights_parse(&opts.weights, optarg))
        goto out;
      break;
    case OPT_FMA:
      opts.count.fma = 1;
      break;
    case OPT_COUNT_INT:
      opts.count.count_int = 1;
      break;
    case OPT_AUTODETECT:
      opts.autodetect = 1;
      break;
    case 'I':
      push(&opts.includes, &opts.nincludes, optarg);
      break;
    case 'D':
      push(&opts.defines, &opts.ndefines, optarg);
      break;
    case 'v':
      opts.verbose = 1;
      break;
    case 'h':
      usage(stdout, argv[0]);
      status = S2F_OK;
      goto out;
    case OPT_VERSION:
      printf("scop2flop %s%s\n", SCOP2FLOP_VERSION,
             s2f_pet_available() ? " (clan, pet)" : " (clan)");
      status = S2F_OK;
      goto out;
    default:
      usage(stderr, argv[0]);
      goto out;
    }
  }

  if (optind >= argc) {
    usage(stderr, argv[0]);
    goto out;
  }
  opts.input = argv[optind++];

  opts.params = s2f_calloc((size_t)(argc - optind), sizeof(*opts.params));
  for (int i = optind; i < argc; i++) {
    char *eq = strchr(argv[i], '=');
    if (!eq || eq == argv[i]) {
      fprintf(stderr,
              "scop2flop: invalid parameter '%s', expected NAME=VALUE\n",
              argv[i]);
      status = S2F_ERR_PARAM;
      goto out;
    }
    *eq = '\0';
    opts.params[opts.nparams].name = argv[i];
    opts.params[opts.nparams].value = eq + 1;
    opts.nparams++;
  }

  if (opts.frontend == S2F_FRONTEND_PET && !s2f_pet_available()) {
    fprintf(stderr, "scop2flop: this build does not include the pet "
                    "frontend\n");
    goto out;
  }
  if (opts.frontend == S2F_FRONTEND_CLAN && (opts.nincludes || opts.ndefines))
    fprintf(stderr, "scop2flop: warning: -I and -D only apply to the pet "
                    "frontend\n");

  isl_ctx *ctx = opts.frontend == S2F_FRONTEND_PET ? s2f_pet_ctx_alloc(&opts)
                                                   : isl_ctx_alloc();
  struct s2f_program prog = {0};
  int r = opts.frontend == S2F_FRONTEND_PET
              ? s2f_extract_pet(ctx, &opts, &prog)
              : s2f_extract_clan(ctx, &opts, &prog);
  if (r == 0)
    status = s2f_report(ctx, &prog, &opts, stdout);
  else
    status = S2F_ERR_USAGE;
  s2f_program_clear(&prog);
  isl_ctx_free(ctx);

out:
  free(opts.params);
  free((void *)opts.includes);
  free((void *)opts.defines);
  s2f_weights_clear(&opts.weights);
  return status;
}
