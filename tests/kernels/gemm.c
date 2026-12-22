/* C = beta * C + alpha * A * B: N^2 mul + N^3 (add + 2 mul). */
void gemm(int N, double alpha, double beta, double C[N][N], double A[N][N],
          double B[N][N]) {
  int i, j, k;
#pragma scop
  for (i = 0; i < N; i++)
    for (j = 0; j < N; j++) {
      C[i][j] *= beta;
      for (k = 0; k < N; k++)
        C[i][j] += alpha * A[i][k] * B[k][j];
    }
#pragma endscop
}
