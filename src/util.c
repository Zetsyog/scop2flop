#include "util.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void oom(void) {
  fprintf(stderr, "scop2flop: out of memory\n");
  abort();
}

void *s2f_malloc(size_t size) {
  void *p = malloc(size ? size : 1);
  if (!p)
    oom();
  return p;
}

void *s2f_calloc(size_t n, size_t size) {
  void *p = calloc(n ? n : 1, size ? size : 1);
  if (!p)
    oom();
  return p;
}

void *s2f_realloc(void *ptr, size_t size) {
  void *p = realloc(ptr, size ? size : 1);
  if (!p)
    oom();
  return p;
}

char *s2f_strdup(const char *s) { return s2f_strndup(s, strlen(s)); }

char *s2f_strndup(const char *s, size_t n) {
  char *p = s2f_malloc(n + 1);
  memcpy(p, s, n);
  p[n] = '\0';
  return p;
}

void s2f_reserve(void **v, size_t *cap, size_t need, size_t elem) {
  if (need <= *cap)
    return;
  size_t ncap = *cap ? *cap : 4;
  while (ncap < need)
    ncap *= 2;
  *v = s2f_realloc(*v, ncap * elem);
  *cap = ncap;
}

char *s2f_read_file(const char *path, size_t *len) {
  FILE *f = fopen(path, "rb");
  if (!f)
    return NULL;
  size_t cap = 4096, n = 0, r;
  char *buf = s2f_malloc(cap);
  while ((r = fread(buf + n, 1, cap - n, f)) > 0) {
    n += r;
    if (n == cap) {
      cap *= 2;
      buf = s2f_realloc(buf, cap);
    }
  }
  int err = ferror(f);
  fclose(f);
  if (err) {
    free(buf);
    return NULL;
  }
  buf[n] = '\0';
  if (len)
    *len = n;
  return buf;
}
