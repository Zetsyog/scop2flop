/* Integer arithmetic is not counted unless --count-int is given.
 * Default: N (one float add); with --count-int: 4 N. */
void integer(int N, int cnt[N], int k[N], double x[N]) {
  int i;
#pragma scop
  for (i = 0; i < N; i++) {
    cnt[i] = cnt[i] * k[i] + cnt[i] % 3;
    x[i] = x[i] + 1;
  }
#pragma endscop
}
