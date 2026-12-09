# Installing Velox

## Prerequisites
- **Rust toolchain** (`rustc` + `cargo` stable)
- **C compiler** (`clang` or `gcc`)
- **Optional**: `python3` in `PATH` if your Velox programs use `python { ... }` inline blocks. (Note: `rust { ... }` and `java { ... }` currently emit inline C comment markers only.)

## Install from Source

```bash
./scripts/install.sh
```

By default this installs `veloxc` and `velox-lsp` to `/usr/local/bin`. To install to a custom prefix:

```bash
PREFIX="$HOME/.local/bin" ./scripts/install.sh
```

## Verify Installation

```bash
veloxc --version
veloxc hello.vx -o hello && ./hello
```

## Uninstall

```bash
rm -f /usr/local/bin/veloxc /usr/local/bin/velox-lsp
```
