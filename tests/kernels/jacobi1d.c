/* T time steps of a 3-point stencil: 2 add + 1 mul per point, the copy-back
 * statement does no arithmetic. Total 3 * T * (N - 2). */
void jacobi1d(int T, int N, double A[N], double B[N]) {
  int t, i;
#pragma scop
  for (t = 0; t < T; t++) {
    for (i = 1; i < N - 1; i++)
      B[i] = 0.33333 * (A[i - 1] + A[i] + A[i + 1]);
    for (i = 1; i < N - 1; i++)
      A[i] = B[i];
  }
#pragma endscop
}
