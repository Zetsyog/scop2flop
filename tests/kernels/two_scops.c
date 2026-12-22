/* Two SCoPs in one file are summed: N muls + M * N adds. */
void two(int N, int M, double A[N], double B[M][N]) {
  int i, j;
#pragma scop
  for (i = 0; i < N; i++)
    A[i] = A[i] * A[i];
#pragma endscop

#pragma scop
  for (j = 0; j < M; j++)
    for (i = 0; i < N; i++)
      B[j][i] = B[j][i] + A[i];
#pragma endscop
}
