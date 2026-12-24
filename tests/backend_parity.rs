use std::process::Command;

fn run_vm(src: &str) -> String {
    let tokens = veloxc::lexer::Lexer::new(src).tokenize_spanned().unwrap();
    let prog = veloxc::parser::Parser::new_spanned(tokens)
        .program_with_span()
        .unwrap();
    let mut checker = veloxc::types::Checker::new();
    checker.check(&prog).unwrap();
    let ir = veloxc::ir::lower_program(&prog).unwrap();
    let mut buf = Vec::new();
    veloxc::vm::run_program_with_writer(&ir, &mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

#[test]
fn vm_runs_arithmetic_recursion_loops_and_strings_without_clang() {
    let src = r#"
import std.str;

fn fib(n: i64) -> i64 {
    if n <= 1 {
        return n;
    }
    return fib(n - 1) + fib(n - 2);
}

fn main() -> void {
    let mut sum: i64 = 0;
    for i in 1..=10 {
        if i == 5 {
            continue;
        }
        sum = sum + i;
    }
    println(sum);
    println(fib(10));
    println(str_upper(str_trim("  velox vm  ")));
    let _d = dbg(6 * 7);
}
"#;
    assert_eq!(run_vm(src), "50\n55\nVELOX VM\n[dbg] 42\n");
}

#[test]
fn vm_catches_division_by_zero_safely() {
    let src = r#"
fn main() -> void {
    let a: i64 = 10;
    let b: i64 = 0;
    println(a / b);
}
"#;
    let tokens = veloxc::lexer::Lexer::new(src).tokenize_spanned().unwrap();
    let prog = veloxc::parser::Parser::new_spanned(tokens)
        .program_with_span()
        .unwrap();
    let mut checker = veloxc::types::Checker::new();
    checker.check(&prog).unwrap();
    let ir = veloxc::ir::lower_program(&prog).unwrap();
    let mut buf = Vec::new();
    let err = veloxc::vm::run_program_with_writer(&ir, &mut buf).unwrap_err();
    assert!(err.contains("division by zero"), "got: {err}");
}

#[test]
fn cli_emit_ir_and_backend_vm_work() {
    let path = "/tmp/velox_vm_cli_smoke.vx";
    std::fs::write(path, "fn main() -> void {\n    println(21 * 2);\n}\n").unwrap();
    let bin = env!("CARGO_BIN_EXE_veloxc");

    let ir_out = Command::new(bin)
        .args(["--emit-ir", path])
        .output()
        .unwrap();
    assert!(ir_out.status.success());
    let ir_text = String::from_utf8_lossy(&ir_out.stdout);
    assert!(ir_text.contains("fn main()"), "got: {ir_text}");

    let vm_out = Command::new(bin)
        .args(["--backend=vm", path])
        .output()
        .unwrap();
    assert!(vm_out.status.success());
    assert_eq!(String::from_utf8_lossy(&vm_out.stdout), "42\n");
    let _ = std::fs::remove_file(path);
}

#[cfg(feature = "native")]
#[test]
fn cranelift_jit_executes_fib_and_loops_natively_without_clang() {
    let path = "/tmp/velox_cranelift_cli_smoke.vx";
    let src = r#"
fn fib(n: i64) -> i64 {
    if n <= 1 {
        return n;
    }
    return fib(n - 1) + fib(n - 2);
}

fn main() -> void {
    let mut sum: i64 = 0;
    for i in 1..=10 {
        sum = sum + i;
    }
    println(sum);
    println(fib(10));
    println(sum == 55);
}
"#;
    std::fs::write(path, src).unwrap();
    let bin = env!("CARGO_BIN_EXE_veloxc");
    let out = Command::new(bin)
        .args(["--backend=cranelift", path])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "55\n55\ntrue\n");
    let _ = std::fs::remove_file(path);
}

#[test]
fn vm_short_circuits_and_handles_exhaustive_if_else_returns() {
    let src = r#"
fn pick(c: bool) -> i64 {
    if c {
        return 1;
    } else {
        return 2;
    }
}

fn main() -> void {
    let x: i64 = 0;
    println(x == 0 || 10 / x > 1);
    println(x != 0 && 10 / x > 1);
    println(pick(true));
    println(pick(false));
}
"#;
    assert_eq!(run_vm(src), "true\nfalse\n1\n2\n");
}
