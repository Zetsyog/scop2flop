/* The domain is a union whose parts overlap when N < 20: each instance must
 * be counted once. min(N, 20) multiplications for N >= 0. */
void edges(int N, double A[N]) {
  int i;
#pragma scop
  for (i = 0; i < N; i++)
    if (i < 10 || i >= N - 10)
      A[i] = A[i] * 2.0;
#pragma endscop
}
