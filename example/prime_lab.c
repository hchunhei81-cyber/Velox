#include <stdio.h>
#include <stdint.h>
#include <stdbool.h>

typedef const char* velox_str;

typedef struct PrimeReport {
  int64_t limit;
  int64_t prime_count;
  int64_t prime_sum;
  int64_t twin_count;
  int64_t largest_gap;
  int64_t coprime_count;
  int64_t checksum;
  int64_t fibonacci;
} PrimeReport;

bool is_prime(int64_t n);
int64_t gcd(int64_t a, int64_t b);
int64_t digit_sum(int64_t n);
int64_t fibonacci_mod(int64_t n);
int64_t prime_score(int64_t n);
PrimeReport analyze_primes(int64_t limit);
bool verify_report(PrimeReport report);
void print_report(PrimeReport report);


bool is_prime(int64_t n) {
  if ((n < 2)) {
    return false;
  }
  if ((n == 2)) {
    return true;
  }
  if (((n % 2) == 0)) {
    return false;
  }
  int64_t divisor = 3;
  while (((divisor * divisor) <= n)) {
    if (((n % divisor) == 0)) {
      return false;
    }
    divisor = (divisor + 2);
  }
  return true;
}
int64_t gcd(int64_t a, int64_t b) {
  int64_t x = a;
  int64_t y = b;
  while ((y > 0)) {
    int64_t remainder = (x % y);
    x = y;
    y = remainder;
  }
  return x;
}
int64_t digit_sum(int64_t n) {
  int64_t value = n;
  int64_t result = 0;
  while ((value > 0)) {
    result = (result + (value % 10));
    value = (value / 10);
  }
  return result;
}
int64_t fibonacci_mod(int64_t n) {
  if ((n <= 0)) {
    return 0;
  }
  int64_t a = 0;
  int64_t b = 1;
  int64_t index = 0;
  while ((index < n)) {
    int64_t next = ((a + b) % 1000000007);
    a = b;
    b = next;
    index = (index + 1);
  }
  return a;
}
int64_t prime_score(int64_t n) {
  int64_t digits = digit_sum(n);
  int64_t coprime = gcd(n, 210);
  return ((digits * 100) + coprime);
}
PrimeReport analyze_primes(int64_t limit) {
  int64_t count = 0;
  int64_t sum = 0;
  int64_t twin_count = 0;
  int64_t largest_gap = 0;
  int64_t coprime_count = 0;
  int64_t checksum = 0;
  int64_t previous_prime = 0;
  int64_t score_sum = 0;
  {
    int64_t velox_internal_loop_end_0 = limit;
    for (int64_t n = 2; n < velox_internal_loop_end_0; n++) {
      if (is_prime(n)) {
        count = (count + 1);
        sum = (sum + n);
        if ((previous_prime > 0)) {
          int64_t gap = (n - previous_prime);
          if ((gap == 2)) {
            twin_count = (twin_count + 1);
          }
          if ((gap > largest_gap)) {
            largest_gap = gap;
          }
        }
        if ((gcd(n, 210) == 1)) {
          coprime_count = (coprime_count + 1);
        }
        score_sum = (score_sum + prime_score(n));
        checksum = (((checksum * 31) + n) % 1000000007);
        previous_prime = n;
      }
    }
  }
  int64_t fibonacci = fibonacci_mod(count);
  return (PrimeReport){ .limit = limit, .prime_count = count, .prime_sum = sum, .twin_count = twin_count, .largest_gap = largest_gap, .coprime_count = coprime_count, .checksum = checksum, .fibonacci = fibonacci };
}
bool verify_report(PrimeReport report) {
  if (((report).prime_count <= 0)) {
    return false;
  }
  if (((report).prime_sum <= 0)) {
    return false;
  }
  if (((report).twin_count > (report).prime_count)) {
    return false;
  }
  if (((report).largest_gap < 0)) {
    return false;
  }
  if (((report).checksum < 0)) {
    return false;
  }
  return true;
}
void print_report(PrimeReport report) {
  printf("%s\n", "================================");
  printf("%s\n", "         VELOX PRIME LAB");
  printf("%s\n", "================================");
  printf("%s\n", "Analysis upper bound:");
  printf("%lld\n", (long long)((report).limit));
  printf("%s\n", "Prime count:");
  printf("%lld\n", (long long)((report).prime_count));
  printf("%s\n", "Sum of primes:");
  printf("%lld\n", (long long)((report).prime_sum));
  printf("%s\n", "Twin prime pairs:");
  printf("%lld\n", (long long)((report).twin_count));
  printf("%s\n", "Largest consecutive prime gap:");
  printf("%lld\n", (long long)((report).largest_gap));
  printf("%s\n", "Primes coprime with 210:");
  printf("%lld\n", (long long)((report).coprime_count));
  printf("%s\n", "Prime checksum:");
  printf("%lld\n", (long long)((report).checksum));
  printf("%s\n", "Fibonacci(prime_count) modulo 1000000007:");
  printf("%lld\n", (long long)((report).fibonacci));
  printf("%s\n", "================================");
}
int main() {
  int64_t limit = 50001;
  printf("%s\n", "Starting Velox PrimeLab...");
  PrimeReport report = analyze_primes(limit);
  if (verify_report(report)) {
    printf("%s\n", "Report verification: PASSED");
  } else {
    printf("%s\n", "Report verification: FAILED");
  }
  print_report(report);
  printf("%s\n", "Additional algorithm tests:");
  int64_t a = gcd(252, 105);
  printf("%s\n", "gcd(252, 105):");
  printf("%lld\n", (long long)(a));
  int64_t b = digit_sum(987654321);
  printf("%s\n", "digit_sum(987654321):");
  printf("%lld\n", (long long)(b));
  int64_t c = fibonacci_mod(50);
  printf("%s\n", "fibonacci_mod(50):");
  printf("%lld\n", (long long)(c));
  int64_t d = prime_score(997);
  printf("%s\n", "prime_score(997):");
  printf("%lld\n", (long long)(d));
  printf("%s\n", "PrimeLab finished.");
  return 0;
}
