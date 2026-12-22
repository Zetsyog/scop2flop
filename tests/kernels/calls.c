/* Math functions: per iteration sqrt, div, add, neg, exp. */
double sqrt(double);
double exp(double);

void calls(int N, double x[N], double y[N]) {
  int i;
#pragma scop
  for (i = 0; i < N; i++)
    y[i] = sqrt(x[i]) / x[i] + exp(-x[i]);
#pragma endscop
}
