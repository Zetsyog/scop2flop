/* Uses a system header: pet must find the C library headers. */
#include <math.h>

void norm(int N, double x[N], double y[N]) {
  int i;
#pragma scop
  for (i = 0; i < N; i++)
    y[i] = fabs(x[i]) + sqrt(x[i] * x[i]);
#pragma endscop
}
