# Velox Error Code Index

- `E0100`–`E0106`: Lexer & Parser syntax errors
- `E0200`–`E0204`: Module, import, and dependency errors
- `E0301`–`E0313`: Type, mutability, return type, constant division-by-zero, dangling local ref return (`E0311`), unsafe `&mut` in `spawn` (`E0312`), and conflicting mutable/immutable borrows (`E0313`) errors (`E0314` reserved for future Move errors)
- `E0400`–`E0406`: Name resolution, arity, signature, control-flow, and exhaustive-match (`E0406`) errors
- `E0500`–`E0505`: Mutability, sandbox/`pure`/`--safe-mode`/`--allow-foreign` capability, FFI, parallel reduction, missing `std.*` import (`E0504`), and impure side-effects in `transaction` (`E0505`) errors
- `E0601`–`E0606`: Struct, field, enum, and pattern-matching errors
