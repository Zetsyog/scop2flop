/* A strided loop (existentially quantified variable in the domain):
 * ceil(N / 2) additions. */
void stride(int N, double A[N], double B[N]) {
  int i;
#pragma scop
  for (i = 0; i < N; i += 2)
    A[i] = A[i] + B[i];
#pragma endscop
}
