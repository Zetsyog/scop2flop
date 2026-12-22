/* No #pragma scop: only found with --autodetect. N multiplications. */
void noscop(int N, double A[N]) {
  int i;
  for (i = 0; i < N; i++)
    A[i] = A[i] * 2.0;
}
