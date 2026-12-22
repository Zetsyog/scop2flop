/* Forward substitution on a triangular domain:
 * N (N - 1) / 2 times (sub + mul), N divisions. */
void trisolv(int N, double L[N][N], double x[N], double b[N]) {
  int i, j;
#pragma scop
  for (i = 0; i < N; i++) {
    x[i] = b[i];
    for (j = 0; j < i; j++)
      x[i] -= L[i][j] * x[j];
    x[i] = x[i] / L[i][i];
  }
#pragma endscop
}
