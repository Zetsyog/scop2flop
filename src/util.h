#ifndef SCOP2FLOP_UTIL_H
#define SCOP2FLOP_UTIL_H

#include <stddef.h>

/* Allocation helpers that abort on out-of-memory. */
void *s2f_malloc(size_t size);
void *s2f_calloc(size_t n, size_t size);
void *s2f_realloc(void *ptr, size_t size);
char *s2f_strdup(const char *s);
char *s2f_strndup(const char *s, size_t n);

/* Grow *v (an array of elements of size "elem") so that it can hold at least
 * "need" elements. */
void s2f_reserve(void **v, size_t *cap, size_t need, size_t elem);

/* Read a whole file into a NUL-terminated buffer. Returns NULL on error. */
char *s2f_read_file(const char *path, size_t *len);

#endif
