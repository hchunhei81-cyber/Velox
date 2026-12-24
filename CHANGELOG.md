# Changelog

## [2.4.0] - 2026-12-24

### 6 New Standard Library Modules (60 Functions) + `input()`
- Added 6 new `E0504`-gated standard library modules (10 real functions each) in `src/codegen/stdlib_rt.c`, `src/types.rs`, and `src/codegen/c.rs`:
  - `std.csv`, `std.log`, `std.bit`, `std.rand`, `std.toml`, `std.cli` (with automatic `argc`/`argv` capture in `main`)
- Added `input(prompt: str) -> str` and `input_line() -> str` under `std.io`.

### Ownership / Linear `Task<T>` Move Checking (`E0314`)
- Added `E0314` compile-time checking in `src/types.rs` to reject double-`join` on a moved `Task<T>` handle.
- Added `docs/errors/E0314.md` and wired `E0314` into `veloxc --explain E0314`.
- Added end-to-end tests `test_e0314_double_join_rejected` and `test_v24_new_stdlib_modules`.

## [2.3.0] - 2026-12-24

### Native & Self-Hosted Compiler Backends
- Added typed Velox IR (`src/ir.rs`), Clang-free safe register VM (`--backend=vm`, `src/vm.rs`), and optional Cranelift JIT backend (`--backend=cranelift`, `--features native`, `src/codegen/cranelift.rs`) with full `import` expansion via `driver::check_and_lower_ir`.
- Added self-hosted IR and WebAssembly binary emitter (`selfhost/src/ir.vx`, `selfhost/src/wasm.vx`) with signed LEB128 encoding, wired end-to-end into `selfhost/src/driver.vx` (`compile_source_wasm` / `compile_file_wasm`).
- Added `tc_stdlib_ret_ty` and exclusive borrow checking (`E0313`) scaffolding in `selfhost/src/types.vx`.

### Security, Correctness & Hardening
- **Cranelift / VM / IR**: Added short-circuit lowering for `&&`/`||`, integer division/modulo-by-zero traps, and `INT64_MIN / -1` / `INT64_MIN % -1` handling in Cranelift.
- **C Codegen & Runtimes**: Added `pthread_mutex_t` synchronization for `memo`/`memo_disk`, atomic `checkpoint` counter, overflow-safe `batch` bounds, strict `\uXXXX` and boolean/null boundary checks in `foreign_rt.c`, `SIGPIPE` ignore in warm workers, Java compile cache fix, IPv6 URL host/port support and `arc4random_buf` in `stdlib_rt.c`.
- **Self-Hosted Compiler**: Fixed path normalization (`/./` and `//`) and import dedup in `driver.vx`, unary span and parse-error list handling in `parser.vx`, raw newline rejection in `lexer.vx`, `print`/`write`/`println` typing & codegen, recursive `parallel for` reduction detection, and `fallback_val` usage in `compile_source_wasm`.
- **LSP & Tooling**: Improved cross-file diagnostics and go-to-definition, added `for` loop symbol collection, scoped `for`/`parallel for`/`batch` variables to loop bodies, deduplicated completion keywords, and fixed `docgen`, `pkg`, `fmt`, and `python` wrapper edge cases.

## [2.2.0] - 2026-12-19

### 10 × 10 Standard Library Expansion (100 Functions)
- Added `src/codegen/stdlib_rt.c` and table-driven `lookup_stdlib_builtin` / `stdlib_builtin_ret_ty` to provide **10 real, `E0504`-gated functions** in each of 10 standard libraries:
  - `std.str`, `std.path`, `std.base64`, `std.net`, `std.time`, `std.env`, `std.os`, `std.crypto`, `std.regex`, `std.uuid`
- Added core debugging helper `dbg(expr) -> T` and contextual keywords `scope { ... }` and `measure "<label>" { ... }`.

### Ownership / Exclusive Borrow Checking (`E0313`)
- Added simplified Rust-style exclusive borrow checking (`E0313`) with root-variable projection stripping (`Field`/`OptField`/`Index`), shallow recursive argument walk (`Ternary`/`Tuple`/`Array`/`Match`/etc.), and `MethodCall` receiver checks.
- Embedded `docs/errors/E0313.md` into `veloxc --explain E0313` and aligned `docs/errors/README.md` (`E0314` reserved for future Move errors).

### Showcase & Tests
- Updated `example/complex.vx` to highlight `parallel for` with `python {}` / `js {}` warm pools and the expanded 10×10 standard library.
- Added `test_e0313_rejects_aliased_mut_and_shared_borrows`, `test_std_net_crypto_env_scope_and_measure`, `test_std_time_str_path_regex_uuid_base64_os_and_dbg`, and `test_10x10_stdlib_modules` (121/121 compiler tests passing).

## [2.1.0] - 2026-12-19

### Feature Deepening & Performance
- **Concurrent Warm Foreign Worker Pool**: Upgraded `capture python` and `capture js` to 4-worker round-robin persistent pools (`velox_py_pool` / `velox_js_pool`) with `pthread_mutex_trylock`, `poll()` timeout enforcement, and automatic `posix_spawnp` fallback.
- **Exact Dual-Number Forward-Mode AD (`grad`)**: Added `velox_dual` emitter for pure scalar expressions (`+`, `-`, `*`, `/`, unary `-`, `sin`/`cos`/`exp`/`log`/`sqrt`/`tanh`/`abs`) with automatic 4th-order Richardson fallback.
- **Real `checkpoint`, `memo_disk`, and `budget(mem_mb)` Semantics**:
  - `checkpoint "<path>" every N { ... }` atomically writes `{"iter": N, "ts": <unix>}` via temp file + `rename()` and enforces `import std.fs;` (`E0504`).
  - `memo_disk fn` persists `i64`/`f64`/`bool`/`str` results to disk with optional `VELOX_MEMO_TTL_SEC` expiration and enforces `import std.fs;` (`E0504`).
  - `budget(time: ms, mem_mb: mb)` uses live RSS (`mach_task_basic_info` on macOS, `/proc/self/statm` on Linux) and enforces `import std.async;` (`E0504`).
  - Compile-time array-literal shape checking (`E0308`) for `tensor[N]` / `matrix[R, C]`.
- **Codegen & LSP Polish**:
  - Fixed `expr_ty(Expr::Match)` pattern-variable type inference (`let data = match fs_read(path) { Ok(s) => s, Err(e) => e };` needs no `: str`).
  - Eliminated Clang `-Wparentheses-equality` warnings via `strip_outer_parens` (preserving GNU statement expressions).
  - Added mtime-keyed incremental import parse cache in `src/lib.rs` for `velox-lsp`.
  - Added `velox_arena` bump-allocator preamble helper.

## [2.0.0] - 2026-12-19

### Breaking Changes
- **Unified `import` & Zero-Import Core (`E0504`)**: Consolidated `using` into `import` (`import "path.vx";`, `import std.<mod>;`, `import py.<mod>;`) and gated advanced capabilities behind `std.*` imports.
- **Removed Redundant Keywords**: Removed `using`, `seal`, `retry`, `unless`, `until`, `switch`, `async`, `await`, `shard`, `pulse`, and `fuse`.

### Polyglot & Python Integration
- **Unrestricted `import py.<module>;`**: Supports arbitrary/pip Python modules (e.g. `numpy`, `cmath`) with `velox_py_call_str` for complex/string returns.
- **13-Language Typed Foreign Blocks**: `capture <lang>(...) [timeout <ms>] [-> T] { ... }` with `vx_return(...)` over fd 3 JSON pipe across `python`, `sh`, `js`, `ts`, `ruby`, `lua`, `r`, `julia`, `rust`, `java`, `c`, `cpp`, and `go` — thread-safe in `parallel for`/`par_map`, env-isolated by default, process-group timeout `SIGKILL`, and content-hash cached compilation.

### Security, Debugging & Anti-Reverse Protection
- **`--protect` / `--obfuscate` (+ `--keep-c`)**: Thread-safe 3-state `_Atomic` XOR string decryption (`velox_dec_str`), FNV-1a symbol hashing, `#line` suppression, `-O3 -fvisibility=hidden -fno-ident`, `strip -x` (macOS) / `strip --strip-unneeded` (Linux), and automatic `.c` deletion.
- **Source-Level Debug & Static Safety (`E0311`, `E0312`, `E0505`)**: Added `-g`/`--debug` with `#line` directives and `PANIC: ... (at file:line)`, static lifetime/safety diagnostics, 4th-order Richardson `grad`, `velox.lock` (`write_lockfile`/`read_lockfile`), and LSP cross-file `textDocument/definition`.

### Original Features
- **`fallback` Expression**: `fallback { try => a(), default => b() }` short-circuits on the first `Ok`.
- **`budget` Statement**: `budget(time: ..., mem_mb: ...) { ... } else { ... }`.
- **`checkpoint` Statement**: `checkpoint "<path>" [every <expr>] { ... }`.
- **`memo_disk fn`**: Disk-backed memoization modifier for functions.
- **Shape Annotations**: `tensor[N]` and `matrix[R, C]` type annotations.

### Safety & Security Hardening
- **Compile-time Capability Sandbox & Pure Functions**: Added `pure fn` and `sandbox { ... }` (statically forbids foreign exec, file writes, `static mut` mutation, and calling impure functions), plus CLI policy flags `--safe-mode`, `--deny-exec`, `--deny-fs-write`, and `--sanitize` (ASan + UBSan).
- **Design-by-Contract Keywords**: Added `require`, `ensure` (with `result` binding on function signatures), and `invariant` statements.
- **Exhaustive `match` Checking (`E0406`)**: Compile-time verification for `enum`, `bool`, and `Result<T, E>` with missing-variant diagnostics and embedded `veloxc --explain E0406`.
- **Deterministic Scoped Cleanup (`with`)**: `with res = init defer { ... } { ... }` guarantees cleanup on scope exit and early returns.
- **Injection-Proof Foreign Env Bridge**: `sh(KEY: expr) { ... }`, `python(KEY: expr) { ... }`, and `js(KEY: expr) { ... }` pass Velox values via child-process `setenv` rather than string interpolation.

### AI / ML Keywords & Builtins
- **Pipeline Operator `|>` & `pipeline { ... }`**: Zero-overhead left-to-right data transformation pipelines.
- **Autodiff (`grad`)**: `grad(w: x) { ... }` computes numerical derivatives with automatic outer variable capture.
- **2D Matrix (`matrix`) & ML/RAG Builtins**: `matrix [mut] A = [[...], [...]];` plus `tensor_softmax`, `tensor_norm`, `tensor_cosine_sim`, `tensor_clip`, `tensor_randn`, `matmul` (OpenMP accelerated), `mse_loss`, and `cross_entropy`.
- **Race-Free Parallel Mapping (`par_map`)**: `par_map x in list { ... }` maps lists in parallel into preallocated slots.
- **Foreign Output Capture & `js {}`**: `capture sh/python/js(...) { ... }` returns `Result<str, str>` with captured stdout.

### AI Coding Agent Tooling & Deep Audit Fixes
- **`veloxc symbols <file.vx> --json`**: Exports structured JSON symbol, contract, and dependency maps for LLM context.
- **AI Fix Hints**: `--error-format=json` now includes a `"hint"` field for common mistakes (e.g., string `==` vs `str_eq`, mutability, `E0406`).
- **Compiler & Toolchain Bugfixes**: Fixed `veloxc fmt` foreign-block indentation preservation, multi-file error attribution/line alignment, lexer unterminated-span reporting, cross-platform `--py` (`.dylib`/`.so`/`.dll`) + static constructor init, control-flow escape checks (`defer`/`timeout`/`spawn`), `timeout` cancellation in all loop forms, and `docgen`/`pkg` edge cases.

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
