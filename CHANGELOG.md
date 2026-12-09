# Changelog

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
