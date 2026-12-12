# Changelog

## [1.0.1] - 2026-12-12

### AI / Machine Learning Keywords & Tooling
- **`tensor` & ML Builtins**: `tensor [mut] w = [0.1, 0.2];` (`[f64]`), plus dimension-checked vector/activation builtins: `tensor_sum`, `tensor_mean`, `tensor_dot`, `tensor_scale`, `tensor_add`, `tensor_sub`, `tensor_mul`, `tensor_relu`, `tensor_sigmoid`, `tensor_argmax`, `tensor_zeros`.
- **`batch` Mini-batch Loop**: `batch chunk in dataset size 32 { ... }` for automatic slice iteration across all list types (supports `'label: batch` and validates `size > 0`).
- **`cache fn` Memoization**: `cache fn embed(text: str) -> [f64]` / `cache fn dp(i: i64, j: i64) -> i64` supporting 1–2 parameters (`i64`, `f64`, `bool`, `str`) and any non-void return type.
- **`bench` Monotonic Wall-clock Timer**: `bench "step" { ... }` using `CLOCK_MONOTONIC` for accurate OpenMP multi-threaded timing.
- **`retry` Loop**: `retry N { ... }` with `break` / `continue` and optional loop labels (`'outer: retry`).
- **`sh { ... }` Foreign Shell Block**: Executes raw inline shell commands (preserving `$VAR`, pipes, single quotes, multi-line scripts) via `fork()` + `execl("/bin/sh", "sh", "-c", ...)` + `waitpid()`.
- **AI Agent CLI Flags**: `veloxc --check` (fast type & safety check without invoking Clang) and `veloxc --error-format=json` (structured JSON diagnostics).
- **Release Automation**: Added `.github/workflows/release.yml` for 4-platform `veloxc` + `velox-lsp` prebuilt tarballs.

## [1.0.0-rc.1] - 2026-12-09

### Language & Compiler (50/50 Milestones + P1.5)
- **Syntax & Expressions**: Ternary `?:`, multi-return & tuple destructuring, `match` guards, range expressions (`..`, `..=`), spread operator (`...`), named arguments, default parameters, optional chaining (`?.`), null coalescing (`??`).
- **Data Structures**: Typed lists (`[i64]`, `[f64]`, `[bool]`, `[str]`), heterogeneous lists, list methods (`remove`, `clear`, `sort`, `reverse`, `insert`, `slice`), `struct` & `enum` pattern destructuring, `HashMap`, `HashSet`.
- **Type System**: Generic functions & structs, `Result<T, E>`, custom `type` aliases, union types (`A | B`), type inference, `trait` & `impl` with generic constraints, immutable (`&T`) and mutable (`&mut T`) references.
- **Control Flow & Error Handling**: `switch`, `loop`, labeled `break`/`continue`, LIFO `defer`, `?` try operator, `assert`, `panic`, `guard`.
- **P1.5 Custom Keywords**:
  - `unless cond { ... }` (inverted `if`), `until cond { ... }` (inverted `while`), `repeat count { ... }` (counted loop).
  - `python { ... }`: executes inline Python via `fork()` + `execlp("python3", "python3", "-c", ...)` (no shell invocation, checks exit status).
  - `rust { ... }` and `java { ... }`: currently emit inline C comment markers (not executed at runtime).

### Standard Library & Toolchain
- Builtins: Math (`sqrt`, `pow`, `sin`, `cos`, `tan`, `floor`, `ceil`, `fabs`), Random (`rand_seed`, `rand_int`, `rand_float`), File System (`fs_read`, `fs_write`, `fs_exists`, `fs_remove`, `fs_mkdir`), JSON (`json_get_str`, `json_get_int`, `json_get_bool`, `json_stringify_kv`), String Formatting (`format`).
- CLI & Tooling: `veloxc` (`compile`, `--py`, `pkg`, `fmt`, `doc`, `--explain`), `velox-lsp`.

### Verification & Benchmarks
- `cargo test --all-targets`: **158 passed, 0 failed**.
- `./scripts/test_stage1.sh`: **PASS** (Stage 0 -> Stage 1 -> Stage 2 -> Stage 3).
- `fib(30)` macOS ARM64 benchmark (5 runs): compile median `0.115s` (`0.154s`, `0.121s`, `0.115s`, `0.113s`, `0.112s`); runtime median `0.031s` (`0.256s`, `0.031s`, `0.027s`, `0.026s`, `0.037s`).
