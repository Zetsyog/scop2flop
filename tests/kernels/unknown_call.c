/* A call to a function that is not a known math function. */
double myfunc(double);

void unknown(int N, double x[N], double y[N]) {
  int i;
#pragma scop
  for (i = 0; i < N; i++)
    y[i] = myfunc(x[i]) * 2.0;
#pragma endscop
}
