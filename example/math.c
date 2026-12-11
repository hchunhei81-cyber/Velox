#include <stdio.h>
#include <stdint.h>

typedef const char* velox_str;

int64_t square(int64_t x);
int64_t cube(int64_t x);
int64_t internal_helper(int64_t x);


int64_t square(int64_t x) {
  return (x * x);
  return 0;
}
int64_t cube(int64_t x) {
  return ((x * x) * x);
  return 0;
}
int64_t internal_helper(int64_t x) {
  return x;
  return 0;
}
