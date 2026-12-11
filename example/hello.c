#include <stdio.h>
#include <stdint.h>

typedef const char* velox_str;

int64_t fib(int64_t n);


int64_t fib(int64_t n) {
  int64_t a = 0;
  int64_t b = 1;
  int64_t i = 0;
  while ((i < n)) {
    int64_t t = (a + b);
    a = b;
    b = t;
    i = (i + 1);
  }
  return a;
  return 0;
}
int main() {
  printf("%lld\n", (long long)(fib(20)));
  return 0;
}
