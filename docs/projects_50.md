# Velox: 50 Independent Development Projects

Each project requires at minimum:
1. Feature implementation
2. Normal input tests
3. Error input tests
4. Regression tests
5. README documentation
6. Stage 1 self-host verification (when compiler core is involved)

## Category 1: Syntax & Expressions (01–10)

| # | Project | Target | Status | Notes |
|---|---------|--------|--------|-------|
| 01 | Ternary Expression | `x > 0 ? x : -x` | Done | Stage 0 & Stage 1 (`selfhost`), `tests/compiler.rs`, `tests/analysis_api.rs`, `scripts/test_stage1.sh`, `README.md` |
| 02 | Multi-return | Return multiple values from functions | Done (Stage 0) | `(T1, T2, ...)` tuple types/expressions & multi-return in `ast/parser/types/codegen`, `tests/compiler.rs`, `README.md` |
| 03 | Tuple Destructuring | `let (a, b) = pair()` | Done (Stage 0) | `Stmt::LetTuple` with `mut` & type annotations, arity/type/duplicate checks, `tests/compiler.rs`, `README.md` |
| 04 | Match Guards | `match x { n if n > 0 => ... }` | Done (Stage 0) | `MatchPattern::Bind`/`Int`/`Wildcard` + `guard`, exhaustiveness checks, `tests/compiler.rs`, `README.md` |
| 05 | Range Expressions | `1..10` and `1..=10` | Done (Stage 0) | `Tok::DotDotEq`, `Ty::Range`, `Expr::Range`, `.len()`/`.contains()`/`.start()`/`.end()`, `for`/`parallel for`, `tests/compiler.rs` |
| 06 | Spread Operator | `foo(...items)` | Done (Stage 0) | `Tok::Ellipsis`, `[...a, ...b]` & `fn(...items)` with runtime length check, `tests/compiler.rs`, `README.md` |
| 07 | Named Arguments | `greet(name: "Velox")` | Done (Stage 0) | `CallArg`, positional + named resolution, struct-init disambiguation, `tests/compiler.rs`, `README.md` |
| 08 | Default Parameters Enhancement | Reference earlier parameters in defaults | Done (Stage 0) | `FnDef.default_params`, sequential scope checking, non-shadowing C emission, `tests/compiler.rs`, `README.md` |
| 09 | Optional Chaining | `user?.name` | Done (Stage 0) | `T?`, `null`, `Tok::QuestionDot`, flat `Expr::OptField`, `tests/compiler.rs`, `README.md` |
| 10 | Null Coalescing | `value ?? fallback` | Done (Stage 0) | `Tok::QuestionQuestion`, `Expr::NullCoalesce`, chaining & unwrapping, `tests/compiler.rs`, `README.md` |

## Category 2: Data Structures (11–20)

| # | Project | Target | Status | Notes |
|---|---------|--------|--------|-------|
| 11 | Float Lists | `[f64]` | Done (Stage 0) | `Ty::List(Box<Ty>)` + shared C list runtime (`VELOX_DEFINE_LIST`), `tests/compiler.rs`, `README.md` |
| 12 | Boolean Lists | `[bool]` | Done (Stage 0) | Shared C list runtime (`velox_list_bool_*`), `tests/compiler.rs`, `README.md` |
| 13 | String Lists | `[str]` | Done (Stage 0) | Shared C list runtime (`velox_list_str_*` with `strcmp`), `tests/compiler.rs`, `README.md` |
| 14 | List Remove | `items.remove(index)` | Done (Stage 0) | Bounds-checked `remove` across all list types, `tests/compiler.rs`, `README.md` |
| 15 | List Clear | `items.clear()` | Done (Stage 0) | `clear()` across all list types, `tests/compiler.rs`, `README.md` |
| 16 | List Sort | `items.sort()` | Done (Stage 0) | `qsort`-backed `sort()` for `i64`/`f64`/`bool`/`str`, rejects `[any]`, `tests/compiler.rs`, `README.md` |
| 17 | List Reverse | `items.reverse()` | Done (Stage 0) | In-place `reverse()` across all list types, `tests/compiler.rs`, `README.md` |
| 18 | List Insert | `items.insert(index, value)` | Done (Stage 0) | Bounds-checked `insert()` across all list types, `tests/compiler.rs`, `README.md` |
| 19 | List Slice | `items[1..4]` | Done (Stage 0) | `items[start..end]` & `items[start..=end]` for all list types, `tests/compiler.rs`, `README.md` |
| 20 | Heterogeneous Lists | `[10, "Velox", true]` | Done (Stage 0) | `Ty::Any` (`velox_any` tagged union) + `[any]` list runtime & `println`, `tests/compiler.rs`, `README.md` |

## Category 3: Type System (21–30)

| # | Project | Target | Status | Notes |
|---|---------|--------|--------|-------|
| 21 | Generic Functions | `fn identity<T>(x: T) -> T` | Pending | |
| 22 | Generic Structs | `struct Box<T>` | Pending | |
| 23 | Result Type | `Result<T, E>` | Pending | |
| 24 | Custom Type Aliases | `type UserId = i64` | Pending | |
| 25 | Union Types | `i64 \| str` | Pending | |
| 26 | Type Inference Enhancement | Reduce explicit annotations | Pending | |
| 27 | Trait System | Shared behavior interfaces | Pending | |
| 28 | Generic Constraints | `T: Numeric` | Pending | |
| 29 | Immutable References | `&T` | Pending | |
| 30 | Mutable References | `&mut T` | Pending | |

## Category 4: Control Flow & Error Handling (31–40)

| # | Project | Target | Status | Notes |
|---|---------|--------|--------|-------|
| 31 | Switch Expression | Multi-branch expression | Pending | |
| 32 | Loop Expression | Loops returning values | Pending | |
| 33 | Labeled Break | `break 'outer` | Pending | |
| 34 | Defer | Cleanup on function exit | Pending | |
| 35 | Try Operator | `value?` error propagation | Pending | |
| 36 | Error Propagation | Unified error propagation | Pending | |
| 37 | Assertions | `assert(condition)` | Pending | |
| 38 | Panic Handling | Runtime panic handling | Pending | |
| 39 | Guard Statements | `guard condition else { ... }` | Pending | |
| 40 | Pattern Destructuring | Struct & enum destructuring | Pending | |

## Category 5: Standard Library & Tooling (41–50)

| # | Project | Target | Status | Notes |
|---|---------|--------|--------|-------|
| 41 | Math Library | `sqrt`, `pow`, `sin`, `cos` | Pending | |
| 42 | Random Library | Random number generation | Pending | |
| 43 | File System Library | Directory, file, path operations | Pending | |
| 44 | JSON Library | JSON parse and serialize | Pending | |
| 45 | String Formatting | `format("Hello {}", name)` | Pending | |
| 46 | HashMap | Key-value map | Pending | |
| 47 | HashSet | Unique element set | Pending | |
| 48 | Package Manager | Velox package manager | Pending | |
| 49 | Formatter | `velox fmt` | Pending | |
| 50 | Documentation Generator | Auto-generate API docs | Pending | |
