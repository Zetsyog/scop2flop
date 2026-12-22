/* Unary minus, literals with exponents, the conditional operator:
 * per iteration 1 mul + 1 add (+ 1 neg, weight 0), then 1 add + 1 cmp
 * (weight 0) + the costlier branch (1 mul). */
void expressions(int N, double a[N], double b[N], double c[N]) {
  int i;
#pragma scop
  for (i = 0; i < N; i++) {
    a[i] = -b[i] * 1e-5 + c[i];
    a[i] += b[i] > 0.0 ? b[i] * c[i] : 0.0;
  }
#pragma endscop
}
