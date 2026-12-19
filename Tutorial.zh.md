# Velox 语言完全教程（详细版）

**Velox** 是一门静态类型、直接编译为 C 的系统与应用编程语言。它兼顾 C 语言的原生运行性能与现代语言的开发体验：支持类型推断、代数数据类型（`enum` 与 `Result<T, E>`）、带约束的泛型与 Trait、确定性 `defer` 资源清理、内置标准库以及完整的命令行工具链（`veloxc`、`velox-lsp`、格式化器、包管理器与文档生成器）。

---

## 1. 快速开始与编译模型

每个可执行的 Velox 程序都必须包含一个名为 `main` 的入口函数，且签名必须为 `fn main()`：

```velox
fn main() {
    println("Hello, Velox!");
}
```

执行 `veloxc hello.vx -o hello` 时，编译器会依次完成四个阶段：
1. **词法分析（Lexing）**：将 UTF-8 源码切分为 Token，自动跳过 `//` 单行注释与 `/* ... */` 块注释。
2. **语法分析（Parsing）**：按照完整的运算符优先级构建抽象语法树（AST），并记录源码位置（Span）用于精准报错。
3. **类型检查（Type Checking）**：检查变量类型、可变性、泛型单态化、Trait 约束以及 `Result` 错误传播。
4. **C 代码生成与链接（Codegen）**：生成 C99 兼容代码并调用系统 C 编译器（`clang`/`gcc`）输出原生可执行文件。

---

## 2. 关键字详解

Velox 保留以下关键字，不能用作普通变量、函数或类型名（`switch` 为上下文关键字除外）：

- **声明类**：
  - `fn`：声明函数或方法。
  - `struct`：声明结构体（具名字段的乘积类型）。
  - `enum`：声明枚举（带标签的联合体，支持携带载荷）。
  - `trait`：声明共享行为接口。
  - `impl`：为类型实现 Trait 或关联方法。
  - `type`：声明自定义类型别名（如 `type UserId = i64`）。
  - `pub` / `export`：将声明标记为公开或导出。
- **绑定与可变性**：
  - `let`：声明局部变量。**默认不可变**，若尝试修改未加 `mut` 的变量会在编译期报错。
  - `mut`：显式声明可变绑定（`let mut x = 1;`）或可变引用（`&mut T`）。
- **控制流**：
  - `if` / `else`：条件分支。
  - `switch`：多分支值选择表达式。
  - `match`：模式匹配表达式，支持 `if` 守卫条件。
  - `while`：条件循环。
  - `for` / `in`：遍历区间（`0..10`）或列表。
  - `loop`：无限循环，可通过 `break value;` 返回一个值。
  - `break` / `continue`：跳出循环或进入下一轮迭代，支持 `'label` 标签跳转。
  - `return`：从函数返回（返回前会触发已注册的 `defer` 语句）。
  - `defer`：延迟执行语句，在函数退出时按 **LIFO（后进先出）** 顺序执行，适合文件关闭与资源清理。
  - `guard`：前置守卫语句（`guard cond else { return; }`），用于提前返回，减少深层嵌套。
  - `parallel`：修饰 `for` 循环以启用并行归约/执行（`parallel for`）。
- **字面量与错误构造**：
  - `true`、`false`：布尔字面量。
  - `null`：表示可选类型的空值。
  - `Ok`、`Err`：内置 `Result<T, E>` 的成功与失败构造器。

---

## 3. 基础类型、变量与引用

### 基础类型
- **`i64`**：64 位有符号整数。运行时会检查算术溢出与除零错误。
- **`f64`**：64 位 IEEE-754 浮点数，支持常规小数（`3.14`）与科学计数法（`1.5e-3`）。
- **`bool`**：布尔值（`true` / `false`）。`if`、`while`、`guard`、`assert` 的条件**必须是 `bool`**，整数不会隐式转换为布尔值。
- **`str`**：不可变 UTF-8 字符串，支持 `\n`、`\t`、`\r`、`\0`、`\\`、`\"` 转义。
- **`void`**：表示无返回值。

### 类型别名、联合类型与引用
- **类型别名**：`type UserId = i64;` 为已有类型创建清晰语义别名。
- **联合类型**：`i64 | str` 允许变量持有多种类型之一，可通过 `match` 收窄处理。
- **引用**：`&T` 表示不可变借用，`&mut T` 表示可变借用，使用 `*r` 解引用。

---

## 4. 运算符与表达式

- **三目表达式**（`cond ? yes : no`）：根据 `cond` 的布尔结果选择求值 `yes` 或 `no`，两个分支类型需兼容。
- **空值合并**（`opt ?? fallback`）：若 `opt` 非空则返回其内部值，否则返回 `fallback`。
- **可选链**（`user?.name`）：安全访问可选值的字段，若接收者为 `null` 则整体返回 `null`。
- **范围表达式**：`a..b` 表示左闭右开区间 `[a, b)`，`a..=b` 表示闭区间 `[a, b]`。
- **错误传播运算符**（`expr?`）：用于 `Result<T, E>` 表达式。若为 `Ok(v)` 则解包为 `v`；若为 `Err(e)` 则立即从当前函数返回 `Err(e)`（并执行 `defer`）。

---

## 5. 函数、命名参数与多返回值

函数通过 `fn name(param: Type) -> RetType` 定义：
- **默认参数**：参数可指定默认值，且后续参数的默认值可以引用前面的参数。
- **命名参数**：调用时可显式写出参数名（如 `greet(name: "Velox")`），提高可读性。
- **多返回值与元组解构**：函数可返回 `(i64, str)` 等元组，调用方使用 `let (a, b) = pair();` 一次性解构。

---

## 6. 数据结构

### 列表（`[T]`）
支持强类型列表（`[i64]`、`[f64]`、`[bool]`、`[str]`）以及异构列表（`[10, "Velox", true]`）。常用方法：
- `push(val)`：末尾追加元素。
- `insert(index, val)`：在指定索引插入元素。
- `remove(index)`：移除并返回指定索引的元素。
- `clear()`：清空列表。
- `sort()` / `reverse()`：原地排序或反转。
- `items[start..end]`：切片生成子列表。

### 结构体、枚举与模式解构
- **结构体**：使用 `struct Point { x: i64, y: i64 }` 定义，支持 `let Point { x, y } = p;` 直接解构字段。
- **枚举**：使用 `enum Shape { Circle(f64), Rect(f64, f64) }` 定义带数据的变体，配合 `match` 进行穷尽匹配。

### HashMap 与 HashSet
- **HashMap**：通过 `map_new()` 创建字符串键映射，使用 `map_set(m, k, v)` 写入、`map_get(m, k)` 读取（返回 `Result<i64, str>`）、`map_has(m, k)` 判断存在性、`map_remove(m, k)` 删除、`map_len(m)` 获取大小。
- **HashSet**：通过 `set_new()` 创建唯一字符串集合，使用 `set_insert(s, v)` 插入（已存在时返回 `false`）、`set_contains(s, v)` 查询、`set_remove(s, v)` 删除、`set_len(s)` 获取元素个数。

---

## 7. 泛型与 Trait

- **泛型函数与结构体**：使用 `<T>` 参数化类型（如 `fn identity<T>(x: T) -> T`、`struct Box<T> { value: T }`）。Velox 在编译期进行单态化展开，无运行时开销。
- **Trait 与约束**：使用 `trait` 定义接口，并通过 `T: Numeric`、`T: Equatable`、`T: Printable` 或自定义 Trait 约束泛型参数。

---

## 8. 控制流与错误处理

- **`match` 与守卫**：支持值匹配、`Ok`/`Err` 匹配、枚举与结构体模式匹配，并可用 `n if n > 0 => ...` 附加守卫条件。
- **`loop` 与带标签 `break`**：使用 `'outer: loop { ... break 'outer; }` 从多层嵌套循环中直接跳出。
- **`defer`**：保证在函数退出路径上按注册的逆序执行清理逻辑。
- **`guard`**：`guard is_valid else { return; }` 用于在函数开头拦截非法状态。
- **`assert` 与 `panic`**：`assert(cond)` 在条件为假时触发运行时 `PANIC`；`panic("msg")` 立即中止程序并打印错误信息。

---

## 9. 标准库内置函数

- **数学（Math）**：`sqrt`、`pow`、`sin`、`cos`、`tan`、`floor`、`ceil`、`fabs`（支持 `f64` 或 `i64`，返回 `f64`）。
- **随机数（Random）**：`rand_seed(seed)` 设置随机种子；`rand_int(min, max)` 生成 `[min, max]` 区间整数；`rand_float()` 生成 `[0.0, 1.0]` 浮点数。
- **文件系统（FS）**：`fs_read(path)` 与 `fs_write(path, content)` 返回 `Result`；`fs_exists`、`fs_remove`、`fs_mkdir` 返回 `bool`。
- **JSON**：`json_get_str`、`json_get_int`、`json_get_bool` 从 JSON 字符串中提取字段并返回 `Result`；`json_stringify_kv(k, v)` 生成键值 JSON 字符串。
- **字符串格式化**：`format("Hello {}, {}!", name, 42)` 按顺序将 `i64`、`f64`、`bool`、`str` 填入 `{}` 占位符。

---

## 10. 命令行工具链（`veloxc` 与 `velox-lsp`）

- `veloxc <file.vx> [-o <out>] [--safe-mode] [--deny-exec] [--deny-fs-write] [--sanitize]`：编译为原生可执行文件，支持沙箱安全策略与 ASan/UBSan 内存消毒。
- `veloxc <file.vx> --py [-o <outdir>]`：生成跨平台 Python FFI 绑定（`.dylib`/`.so`/`.dll` + `.py`）。
- `veloxc symbols <file.vx> --json`：导出全项目符号、契约与依赖图 JSON（面向 AI Agent 上下文）。
- `veloxc pkg <init|add|list>`：管理 `velox.toml` 包清单与依赖。
- `veloxc fmt <file.vx> [--check]`：格式化 Velox 源码（自动保护 `python {}`/`sh {}`/`js {}` 缩进）。
- `veloxc doc <file.vx> [-o <out.md>]`：自动生成 Markdown API 文档（含泛型、`pure`/`cache`、契约、`static`、`impl`）。
- `veloxc --explain <CODE>`：查看编译器错误码（如 `E0308`、`E0406`）的详细说明。
- `velox-lsp`：语言服务器，为编辑器提供补全、悬停提示与实时诊断。
- `veloxc <file.vx> --check [--error-format=json] [--safe-mode]`：极速语法/类型/安全策略检查与带 `"hint"` 修复建议的结构化 JSON 诊断。

---

## 11. 安全体系、契约编程与并发关键词

- **`pure fn` 与 `sandbox { ... }`**：静态禁止外部命令执行、文件写入、`static mut` 修改以及调用非纯函数；可配合 `--safe-mode`、`--deny-exec`、`--deny-fs-write` 与 `--sanitize` 使用。
- **`require` / `ensure` / `invariant`**：前置条件、后置条件（函数签名处可引用返回值 `result`）与运行期不变量契约。
- **`with`**：`with h = init defer { ... } { ... }` 在离开作用域或提前返回时确定性执行清理逻辑。
- **穷尽性 `match` 检查（`E0406`）**：对 `enum`、`bool`、`Result<T, E>` 静态检查遗漏分支并明确提示缺失变体。
- **并发与事务**：`spawn` / `join`、`lock`、`once`、`timeout ms { ... } else { ... }`、`transaction { ... rollback; } else { ... }`、`async` / `await`、`trace`、`pulse`、`shard`、`fuse`、`seal`、`static`、`mod`、`test`。

---

## 12. AI / 机器学习与跨语言扩展关键词

- **管道运算符 `|>` 与 `pipeline`**：`x |> tensor_relu() |> tensor_softmax()` 或 `pipeline x { stage1(); stage2(); }`，零开销编译期展开。
- **自动求导 `grad`**：`grad(w: 3.0) { return w * w + 2.0 * w; }` 自动捕获外层变量并计算导数。
- **`tensor`、`matrix` 与 ML/RAG 算子**：`tensor [mut] w = [0.1, 0.2];` 与 `matrix A = [[1.0, 2.0], [3.0, 4.0]];`。内置算子：`tensor_sum`、`tensor_mean`、`tensor_dot`、`tensor_scale`、`tensor_add`、`tensor_sub`、`tensor_mul`、`tensor_relu`、`tensor_sigmoid`、`tensor_argmax`、`tensor_zeros`、`tensor_softmax`、`tensor_norm`、`tensor_cosine_sim`、`tensor_clip`、`tensor_randn`、`matmul`（OpenMP 加速）、`mse_loss`、`cross_entropy`。
- **`par_map` 无竞态并行映射**：`let ys = par_map x in xs { return x * 2; };` 多线程并行映射生成新列表。
- **`batch` / `cache fn` / `bench` / `retry`**：自动分批循环、1–2 参数记忆化缓存、`CLOCK_MONOTONIC` 墙钟计时与重试控制流。
- **`unless` / `until` / `repeat`**：反向条件分支、反向条件循环与定次循环。
- **跨语言块与输出捕获（`python`、`sh`、`js`、`rust`、`java`、`capture`）**：通过 `sh(MSG: input) { printf '%s' "$MSG" }` 走子进程环境变量表传值，彻底杜绝 Shell 注入；通过 `capture sh/python/js(...) { ... }` 直接捕获标准输出为 `Result<str, str>`。
