# Velox Language Tutorial (Comprehensive Guide)

**Velox** is a statically typed, compiled systems and application programming language that compiles directly to C. It combines C-level runtime performance with modern ergonomics: type inference, algebraic data types (`enum` and `Result<T, E>`), generics with trait constraints, deterministic `defer` cleanup, a built-in standard library, and an integrated toolchain (`veloxc`, `velox-lsp`, formatter, package manager, and doc generator).

---

## 1. Getting Started & Compilation Model

Every executable Velox program must define an entry point function named `main` with the exact signature `fn main()`.

```velox
fn main() {
    println("Hello, Velox!");
}
```

When you run `veloxc hello.vx -o hello`, the compiler performs four stages:
1. **Lexing**: Converts UTF-8 source text into tokens, ignoring `//` line comments and `/* ... */` block comments.
2. **Parsing**: Builds an Abstract Syntax Tree (AST) with full operator precedence and source spans.
3. **Type Checking**: Validates types, mutability, generics, trait bounds, and `Result` error propagation.
4. **C Codegen & Native Linking**: Emits C99-compatible code and invokes the system C compiler (`clang`/`gcc`) to produce a native binary.

---

## 2. Reserved Keywords

Velox reserves the following keywords. They cannot be used as variable, function, or type names (except `switch`, which is contextual):

- **Declarations**:
  - `fn`: Defines a function or method.
  - `struct`: Defines a product type (record with named fields).
  - `enum`: Defines a sum type (tagged union with variants).
  - `trait`: Defines a shared behavior interface.
  - `impl`: Implements a trait or methods for a type.
  - `type`: Defines a custom type alias (`type UserId = i64`).
  - `pub` / `export`: Marks declarations as public or exported.
- **Bindings & Mutability**:
  - `let`: Introduces a local variable binding. Bindings are **immutable by default**.
  - `mut`: Marks a binding or reference as mutable (`let mut x = 1;`, `&mut T`).
- **Control Flow**:
  - `if` / `else`: Conditional branching.
  - `switch`: Multi-branch expression matching values.
  - `match`: Pattern-matching expression with optional `if` guards.
  - `while`: Condition-controlled loop.
  - `for` / `in`: Iterator loop over ranges (`0..10`) or lists.
  - `loop`: Infinite loop that can return a value via `break value;`.
  - `break` / `continue`: Exits or skips to the next iteration of a loop (supports `'label` targeting).
  - `return`: Returns a value from a function (also triggers `defer` statements).
  - `defer`: Schedules a statement to run in **LIFO (Last-In, First-Out)** order when the enclosing function exits.
  - `guard`: Early-exit assertion (`guard cond else { return; }`) that keeps the happy path unindented.
  - `parallel`: Marks a `for` loop for parallel execution (`parallel for`).
- **Literals & Error Constructors**:
  - `true`, `false`: Boolean literals.
  - `null`: Represents an empty optional value.
  - `Ok`, `Err`: Built-in constructors for `Result<T, E>`.

---

## 3. Types, Variables & Mutability

### Primitive Types
- **`i64`**: 64-bit signed integer. Arithmetic overflow and division by zero are checked at runtime.
- **`f64`**: 64-bit IEEE-754 floating-point number. Supports standard decimals (`3.14`) and scientific notation (`1.5e-3`).
- **`bool`**: `true` or `false`. Conditions in `if`, `while`, `guard`, and `assert` **must** be `bool` (integers do not implicitly convert to `bool`).
- **`str`**: Immutable UTF-8 string. Supports escapes `\n`, `\t`, `\r`, `\0`, `\\`, `\"`.
- **`void`**: Represents no return value.

### Variables & Type Inference
Variables are declared with `let`. If an initializer is provided, Velox infers the type automatically; otherwise, an explicit type annotation is required. Reassigning an immutable `let` binding is a compile-time error—use `let mut` when mutation is needed.

### Type Aliases, Union Types & References
- **Type Aliases** (`type UserId = i64`) create a transparent alias for readability.
- **Union Types** (`i64 | str`) allow a value to hold one of several types, narrowed via `match` or type checks.
- **References** (`&T` for immutable borrow, `&mut T` for mutable borrow) allow passing data without copying; dereference with `*r`.

---

## 4. Operators & Expressions

- **Ternary Expression** (`cond ? yes : no`): Evaluates `cond`; if `true`, evaluates and returns `yes`, otherwise `no`. Both branches must have compatible types.
- **Null Coalescing** (`opt ?? fallback`): Returns the inner value if `opt` is present, or `fallback` if `opt` is `null`.
- **Optional Chaining** (`user?.name`): Safely accesses a field on an optional value, yielding `null` if the receiver is `null`.
- **Range Expressions**: `a..b` creates a half-open range `[a, b)`, while `a..=b` creates an inclusive range `[a, b]`.
- **Try Operator** (`expr?`): When `expr` evaluates to `Result<T, E>`, `?` unwraps `Ok(v)` to `v`, or immediately returns `Err(e)` from the enclosing function (running any pending `defer` blocks first).

---

## 5. Functions, Named Arguments & Multi-return

Functions declare parameter types and a return type after `->`.
- **Default Parameters**: Parameters can specify default values, which may even reference earlier parameters.
- **Named Arguments**: Callers can pass arguments by name (`greet(name: "Velox")`) for clarity.
- **Multi-return & Tuple Destructuring**: Functions can return multiple values as a tuple `(i64, str)`, which callers unpack with `let (a, b) = pair();`.

---

## 6. Data Structures

### Lists (`[T]`)
Velox supports typed lists (`[i64]`, `[f64]`, `[bool]`, `[str]`) as well as heterogeneous lists (`[10, "Velox", true]`).
Built-in list methods:
- `push(val)`: Appends an element.
- `insert(index, val)`: Inserts at `index`.
- `remove(index)`: Removes and returns the element at `index`.
- `clear()`: Empties the list.
- `sort()` / `reverse()`: Sorts or reverses the list in place.
- `items[start..end]`: Produces a sliced sublist.

### Structs, Enums & Destructuring
- **Structs** group named fields (`struct Point { x: i64, y: i64 }`). You can destructure them with `let Point { x, y } = p;`.
- **Enums** define variants with optional payloads (`enum Shape { Circle(f64), Rect(f64, f64) }`) and are inspected with `match`.

### HashMap & HashSet
- **HashMap**: `map_new()` creates a string-keyed map. Use `map_set(m, k, v)`, `map_get(m, k)` (returns `Result<i64, str>`), `map_has(m, k)`, `map_remove(m, k)`, and `map_len(m)`.
- **HashSet**: `set_new()` creates a unique string set. Use `set_insert(s, v)` (returns `false` if already present), `set_contains(s, v)`, `set_remove(s, v)`, and `set_len(s)`.

---

## 7. Generics & Traits

- **Generic Functions & Structs**: Parameterize over types using `<T>` (`fn identity<T>(x: T) -> T`, `struct Box<T> { value: T }`). Velox monomorphizes generics at compile time for zero runtime overhead.
- **Traits & Constraints**: Define shared interfaces with `trait` and constrain type parameters with `T: Numeric`, `T: Equatable`, `T: Printable`, or custom traits.

---

## 8. Control Flow & Error Handling

- **`match` & Guards**: Matches values, `Ok`/`Err`, enum variants, or struct patterns. Add `if cond` guards to refine arms (`n if n > 0 => ...`).
- **`loop` & Labeled `break`**: Use `'outer: loop { ... break 'outer; }` to break out of nested loops cleanly.
- **`defer`**: Ideal for closing files or releasing resources; guaranteed to execute in reverse registration order when the function returns.
- **`guard`**: `guard is_valid else { return; }` enforces preconditions early.
- **`assert` & `panic`**: `assert(cond)` aborts with `PANIC` if `cond` is false; `panic("msg")` aborts immediately.

---

## 9. Standard Library Builtins

- **Math**: `sqrt`, `pow`, `sin`, `cos`, `tan`, `floor`, `ceil`, `fabs` (accept `f64` or `i64`, return `f64`).
- **Random**: `rand_seed(seed)` seeds the PRNG; `rand_int(min, max)` returns an integer in `[min, max]`; `rand_float()` returns a float in `[0.0, 1.0]`.
- **File System**: `fs_read(path)` and `fs_write(path, content)` return `Result`s; `fs_exists`, `fs_remove`, and `fs_mkdir` return `bool`.
- **JSON**: `json_get_str`, `json_get_int`, `json_get_bool` extract fields from JSON strings as `Result`s; `json_stringify_kv(k, v)` builds a JSON object string.
- **Formatting**: `format("Hello {}, {}!", name, 42)` formats `i64`, `f64`, `bool`, and `str` into `{}` placeholders.

---

## 10. Toolchain (`veloxc` & `velox-lsp`)

- `veloxc <file.vx> [-o <out>] [--safe-mode] [--deny-exec] [--deny-fs-write] [--sanitize]`: Compile to native binary with optional safety policies or ASan/UBSan.
- `veloxc <file.vx> --py [-o <outdir>]`: Generate Python FFI bindings (`.dylib`/`.so`/`.dll` + `.py`).
- `veloxc symbols <file.vx> --json`: Export project-wide JSON symbol, contract, and dependency map for AI agents.
- `veloxc pkg <init|add|list>`: Manage `velox.toml` package manifests.
- `veloxc fmt <file.vx> [--check]`: Format Velox source files (preserves `python {}` / `sh {}` / `js {}` indentation).
- `veloxc doc <file.vx> [-o <out.md>]`: Generate Markdown API documentation (including generics, `pure`/`cache`, contracts, `static`, and `impl`).
- `veloxc --explain <CODE>`: Explain compiler error codes (e.g., `E0308`, `E0406`).
- `veloxc <file.vx> --check [--error-format=json] [--safe-mode]`: Fast type/safety check and structured JSON diagnostics with AI `"hint"` suggestions.
- `velox-lsp`: Language Server Protocol binary for IDE autocomplete, hover, and diagnostics.

---

## 11. Safety, Contracts & Concurrency Keywords

- **`pure fn` & `sandbox { ... }`**: Statically forbid side effects (`sh`/`python`/`js`, file writes, `static mut` mutation, and impure calls). Combine with `--safe-mode`, `--deny-exec`, `--deny-fs-write`, and `--sanitize`.
- **`require` / `ensure` / `invariant`**: Design-by-contract preconditions, postconditions (referencing `result` on function headers), and runtime invariants.
- **`with`**: `with handle = init defer { ... } { ... }` runs deterministic cleanup when leaving scope.
- **Exhaustive `match` (`E0406`)**: Compiler enforces complete coverage for `enum`, `bool`, and `Result<T, E>`.
- **Concurrency & Transactions**: `spawn` / `join`, `lock`, `once`, `timeout ms { ... } else { ... }`, `transaction { ... rollback; } else { ... }`, `async` / `await`, `trace`, `pulse`, `shard`, `fuse`, `seal`, `static`, `mod`, `test`.

---

## 12. AI / ML & Foreign Language Keywords

- **Pipeline (`|>` & `pipeline`)**: `x |> tensor_relu() |> tensor_softmax()` or `pipeline x { stage1(); stage2(); }`.
- **Autodiff (`grad`)**: `grad(w: 3.0) { return w * w + 2.0 * w; }` computes derivatives with outer variable capture.
- **`tensor`, `matrix` & ML/RAG Builtins**: `tensor [mut] w = [0.1, 0.2];` and `matrix A = [[1.0, 2.0], [3.0, 4.0]];`. Builtins: `tensor_sum`, `tensor_mean`, `tensor_dot`, `tensor_scale`, `tensor_add`, `tensor_sub`, `tensor_mul`, `tensor_relu`, `tensor_sigmoid`, `tensor_argmax`, `tensor_zeros`, `tensor_softmax`, `tensor_norm`, `tensor_cosine_sim`, `tensor_clip`, `tensor_randn`, `matmul`, `mse_loss`, `cross_entropy`.
- **`par_map`**: `let ys = par_map x in xs { return x * 2; };` performs race-free parallel list mapping.
- **`batch` / `cache fn` / `bench` / `retry`**: Mini-batch slicing (`batch chunk in list size 32`), 1–2 param memoization (`cache fn`), `CLOCK_MONOTONIC` wall-clock benchmarking (`bench`), and retry loops (`retry N`).
- **`unless` / `until` / `repeat`**: Inverted `if`, inverted `while`, and counted loops.
- **Foreign Blocks & `capture` (`python`, `sh`, `js`, `rust`, `java`)**: Pass values safely via environment variables (`sh(MSG: input) { printf '%s' "$MSG" }`) to prevent command injection, and capture stdout as `Result<str, str>` using `capture sh/python/js(...) { ... }`.
