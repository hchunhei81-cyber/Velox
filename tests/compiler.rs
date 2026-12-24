use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct Case {
    root: PathBuf,
    source: PathBuf,
    executable: PathBuf,
}

impl Case {
    fn new(source_text: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("velox-integration-{}-{}", std::process::id(), id));

        fs::create_dir_all(&root).unwrap();

        let source = root.join("main.vx");
        let executable = root.join("program");

        fs::write(&source, source_text).unwrap();

        Self {
            root,
            source,
            executable,
        }
    }

    fn compile(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_veloxc"))
            .arg(&self.source)
            .arg("-o")
            .arg(&self.executable)
            .output()
            .expect("failed to launch veloxc")
    }

    fn compile_without_openmp(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_veloxc"))
            .arg(&self.source)
            .arg("-o")
            .arg(&self.executable)
            .env("VELOX_DISABLE_OPENMP", "1")
            .output()
            .expect("failed to launch veloxc without OpenMP")
    }

    fn compile_and_run(&self) -> Output {
        let compiled = self.compile();
        assert!(
            compiled.status.success(),
            "compile failed: {}",
            stderr(&compiled)
        );
        self.run()
    }

    fn run(&self) -> Output {
        Command::new(&self.executable)
            .output()
            .expect("failed to launch compiled program")
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn parallel_plus_reduction_executes_correctly() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum: i64 = 0;
    parallel for i in 0..1000 {
        sum = sum + i;
    }
    print(sum);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "499500");
}

#[test]
fn multiple_parallel_reductions_work() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut a: i64 = 0;
    let mut b: i64 = 0;

    parallel for i in 0..100 {
        a = a + i;
        b = b + (i * 2);
    }

    print(a + b);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "14850");
}

#[test]
fn reduction_inside_if_branches_works() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum: i64 = 0;

    parallel for i in 0..100 {
        if i < 50 {
            sum = sum + i;
        } else {
            sum = sum + i;
        }
    }

    print(sum);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "4950");
}

#[test]
fn read_only_shared_capture_is_allowed() {
    let case = Case::new(
        r#"
fn main() -> void {
    let base: i64 = 7;

    parallel for i in 0..10 {
        let x: i64 = base + i;
    }
}
"#,
    );

    let build = case.compile();
    assert!(
        build.status.success(),
        "read-only capture rejected: {}",
        stderr(&build)
    );

    let run = case.run();
    assert!(run.status.success());
}

#[test]
fn unsafe_shared_assignment_is_rejected_and_old_binary_removed() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut x: i64 = 0;

    parallel for i in 0..10 {
        x = i;
    }
}
"#,
    );

    // Simulate a stale binary left by a previous successful build.
    fs::write(&case.executable, "stale executable").unwrap();

    let build = case.compile();

    assert!(!build.status.success());
    assert!(
        stderr(&build).contains("E0601"),
        "expected E0601, got: {}",
        stderr(&build)
    );
    assert!(
        !case.executable.exists(),
        "stale executable survived failed compilation"
    );
}

#[test]
fn extra_reduction_variable_read_is_rejected() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum: i64 = 0;

    parallel for i in 0..10 {
        sum = sum + i;
        print(sum);
    }
}
"#,
    );

    let build = case.compile();

    assert!(
        !build.status.success(),
        "unsafe reduction read unexpectedly compiled"
    );
    assert!(
        stderr(&build).contains("E0601"),
        "expected E0601, got: {}",
        stderr(&build)
    );
}

#[test]
fn non_add_shared_update_is_rejected() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut product: i64 = 1;

    parallel for i in 0..10 {
        product = product * i;
    }
}
"#,
    );

    let build = case.compile();
    assert!(!build.status.success());
    assert!(
        stderr(&build).contains("E0601"),
        "expected E0601, got: {}",
        stderr(&build)
    );
}

#[test]
fn reduction_variable_read_in_condition_is_rejected() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum: i64 = 0;

    parallel for i in 0..10 {
        sum = sum + i;
        if sum > 0 {
            let x: i64 = i;
        }
    }
}
"#,
    );

    let build = case.compile();
    assert!(!build.status.success());
    assert!(
        stderr(&build).contains("E0601"),
        "expected E0601, got: {}",
        stderr(&build)
    );
}

#[test]
fn f64_plus_reduction_executes_correctly() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum: f64 = 0.0;

    parallel for i in 0..10 {
        sum = sum + 0.5;
    }

    print(sum);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "5");
}

#[test]
fn reduction_inside_nested_while_executes_correctly() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum: i64 = 0;

    parallel for i in 0..10 {
        let mut j: i64 = 0;
        while j < 2 {
            sum = sum + i;
            j = j + 1;
        }
    }

    print(sum);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "90");
}

#[test]
fn no_openmp_fallback_executes_reduction_serially() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum: i64 = 0;

    parallel for i in 0..1000 {
        sum = sum + i;
    }

    print(sum);
}
"#,
    );

    let build = case.compile_without_openmp();
    assert!(
        build.status.success(),
        "serial fallback compile failed: {}",
        stderr(&build)
    );

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "499500");
}

#[test]
fn bool_literals_and_print_work() {
    let case = Case::new(
        r#"
fn main() -> void {
    let yes: bool = true;
    let no: bool = false;
    print(yes);
    print(no);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "true\nfalse");
}

#[test]
fn not_equal_comparison_works() {
    let case = Case::new(
        r#"
fn main() -> void {
    print(1 != 2);
    print(2 != 2);
    print(1.5 != 2.5);
    print(2.5 != 2.5);
    print(true != false);
    print(false != false);
    print(!(1 != 1));
    print((1 != 2) && (3 != 4));
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(
        stdout(&run).trim(),
        "true\nfalse\ntrue\nfalse\ntrue\nfalse\ntrue\ntrue"
    );
}

#[test]
fn comparisons_produce_bool_and_control_flow_works() {
    let case = Case::new(
        r#"
fn positive(x: i64) -> bool {
    return x > 0;
}

fn main() -> void {
    let ok: bool = positive(5);
    let mut i: i64 = 0;

    while i < 3 {
        if ok {
            print(i);
        }
        i = i + 1;
    }
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "0\n1\n2");
}

#[test]
fn bool_function_parameter_and_return_work() {
    let case = Case::new(
        r#"
fn invert(x: bool) -> bool {
    return x == false;
}

fn main() -> void {
    print(invert(false));
    print(invert(true));
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "true\nfalse");
}

#[test]
fn integer_condition_is_rejected() {
    let case = Case::new(
        r#"
fn main() -> void {
    if 1 {
        print(1);
    }
}
"#,
    );

    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0401"));
}

#[test]
fn bool_arithmetic_is_rejected() {
    let case = Case::new(
        r#"
fn main() -> void {
    let x: bool = true + false;
}
"#,
    );

    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"));
}

#[test]
fn bool_return_type_mismatch_is_rejected() {
    let case = Case::new(
        r#"
fn broken() -> bool {
    return 1;
}

fn main() -> void {}
"#,
    );

    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0309"));
}

#[test]
fn bool_logical_operators_short_circuit() {
    let case = Case::new(
        r#"
fn mark() -> bool {
    print(99);
    return true;
}
fn main() -> void {
    let a: bool = false && mark();
    let b: bool = true || mark();
    let c: bool = !false;
    let d: bool = true && !false || false;
    print(a);
    print(b);
    print(c);
    print(d);
}
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "false\ntrue\ntrue\ntrue");
}

#[test]
fn bool_logical_precedence_is_correct() {
    let case = Case::new(
        r#"
fn main() -> void {
    let a: bool = true || false && false;
    let b: bool = (true || false) && false;
    print(a);
    print(b);
}
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "true\nfalse");
}

#[test]
fn logical_operators_reject_non_bool_operands() {
    let case = Case::new(
        r#"
fn main() -> void {
    let x: bool = 1 && true;
}
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"));
}

#[test]
fn logical_not_rejects_non_bool_operand() {
    let case = Case::new(
        r#"
fn main() -> void {
    let x: bool = !1;
}
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"));
}

#[test]
fn struct_literal_field_access_and_arithmetic_work() {
    let case = Case::new(
        r#"
struct Point { x: f64, y: f64 }
fn norm2(p: Point) -> f64 { return p.x * p.x + p.y * p.y; }
fn main() -> void {
    let p = Point { x: 3.0, y: 4.0 };
    print(norm2(p));
}
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "25");
}

#[test]
fn struct_can_be_returned_by_value() {
    let case = Case::new(
        r#"
struct Pair { a: i64, b: i64 }
fn make_pair(x: i64) -> Pair { return Pair { a: x, b: x + 1 }; }
fn main() -> void { let p = make_pair(40); print(p.a + p.b); }
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "81");
}

#[test]
fn struct_missing_field_is_rejected() {
    let case = Case::new(
        r#"
struct Point { x: i64, y: i64 }
fn main() -> void { let p = Point { x: 1 }; print(p.x); }
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"), "got: {}", stderr(&build));
}

#[test]
fn struct_unknown_field_is_rejected() {
    let case = Case::new(
        r#"
struct Point { x: i64 }
fn main() -> void { let p = Point { x: 1, z: 2 }; print(p.x); }
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"), "got: {}", stderr(&build));
}

#[test]
fn duplicate_struct_fields_are_rejected() {
    let case = Case::new(
        r#"
struct Point { x: i64, x: i64 }
fn main() -> void { let p = Point { x: 1 }; print(p.x); }
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0106"), "got: {}", stderr(&build));
}

#[test]
fn nested_struct_fields_work() {
    let case = Case::new(
        r#"
struct Point { x: f64, y: f64 }
struct Rectangle { top_left: Point, bottom_right: Point }

fn main() -> void {
    let p = Point { x: 3.0, y: 4.0 };
    let r = Rectangle {
        top_left: p,
        bottom_right: Point { x: 20.0, y: 30.0 }
    };
    print(r.top_left.x + r.bottom_right.y);
}
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "33");
}

#[test]
fn mutable_struct_field_assignment_works() {
    let case = Case::new(
        r#"
struct Point { x: i64, y: i64 }
fn main() -> void {
    let mut p = Point { x: 1, y: 2 };
    p.x = 40;
    p.y = p.x + 2;
    print(p.x + p.y);
}
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run).trim(), "82");
}

#[test]
fn immutable_struct_field_assignment_is_rejected() {
    let case = Case::new(
        r#"
struct Point { x: i64 }
fn main() -> void {
    let p = Point { x: 1 };
    p.x = 2;
    print(p.x);
}
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0500"), "got: {}", stderr(&build));
}

#[test]
fn struct_field_assignment_type_mismatch_is_rejected() {
    let case = Case::new(
        r#"
struct Point { x: i64 }
fn main() -> void {
    let mut p = Point { x: 1 };
    p.x = true;
}
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"), "got: {}", stderr(&build));
}

#[test]
fn recursive_struct_value_type_is_rejected() {
    let case = Case::new(
        r#"
struct A { b: B }
struct B { a: A }
fn main() -> void {}
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"), "got: {}", stderr(&build));
}

#[test]
fn print_and_println_support_all_primitive_types() {
    let case = Case::new(
        r#"
fn main() -> void {
    print("hello");
    println(42);
    println(2.5);
    println(true);
    print(false);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "hello\n42\n2.5\ntrue\nfalse\n");
}

#[test]
fn write_outputs_without_newline_for_all_primitive_types() {
    let case = Case::new(
        r#"
fn main() -> void {
    write("hello");
    write(42);
    write(2.5);
    write(true);
    write(false);
    println("!");
}
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "hello422.5truefalse!\n");
}

#[test]
fn unary_minus_supports_integer_float_variables_and_parentheses() {
    let case = Case::new(
        r#"
fn main() -> void {
    let x = -42;
    let y = -3.5;
    let z = -(x + 8);
    println(x);
    println(y);
    println(z);
    println(-(-5));
}
"#,
    );
    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "-42\n-3.5\n34\n5\n");
}

#[test]
fn unary_minus_rejects_non_numeric_operands() {
    let case = Case::new(
        r#"
fn main() -> void {
    let invalid = -true;
}
"#,
    );
    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"), "got: {}", stderr(&build));
}

#[test]
fn lexer_rejects_raw_nul_byte_in_source() {
    let case = Case::new("fn main() -> void {}\0");
    let build = case.compile();
    assert!(!build.status.success());
    assert!(
        stderr(&build).contains("NUL byte"),
        "got: {}",
        stderr(&build)
    );
}

#[test]
fn print_and_println_reject_unsupported_types() {
    let case = Case::new(
        r#"
struct Point { x: i64 }
fn main() -> void {
    let p = Point { x: 1 };
    println(p);
}
"#,
    );

    let build = case.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("E0308"));
}

#[test]
fn ordinary_loop_bound_expression_is_evaluated_once() {
    let case = Case::new(
        r#"
fn get_limit() -> i64 {
    println("bound");
    return 3;
}

fn main() -> void {
    for i in 0..get_limit() {
        println(i);
    }
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "bound\n0\n1\n2\n");
}

#[test]
fn parallel_loop_bound_expression_is_evaluated_once() {
    let case = Case::new(
        r#"
fn get_limit() -> i64 {
    println("bound");
    return 3;
}

fn main() -> void {
    parallel for i in 0..get_limit() {
        let x: i64 = i;
    }
}
"#,
    );

    let build = case.compile_without_openmp();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "bound\n");
}

#[test]
fn c_backend_mangles_c_keywords_and_library_identifiers() {
    let case = Case::new(
        r#"
struct switch { default: i64 }
fn printf() -> i64 { return 41; }
fn main() -> void {
    let int = 1;
    let value = switch(default: printf());
    println(value.default + int);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "42\n");
}

fn assert_i64_runtime_error(source: &str, expected: &str) {
    let case = Case::new(source);

    let build = case.compile();
    assert!(
        build.status.success(),
        "compile failed unexpectedly: {}",
        stderr(&build)
    );

    let run = case.run();
    assert!(
        !run.status.success(),
        "program unexpectedly succeeded; stdout: {}",
        stdout(&run)
    );

    assert!(
        stderr(&run).contains(expected),
        "expected runtime error {:?}, got stderr: {}",
        expected,
        stderr(&run)
    );
}

#[test]
fn i64_addition_overflow_is_reported_at_runtime() {
    assert_i64_runtime_error(
        r#"
fn main() {
    let max: i64 = 9223372036854775807;
    let one: i64 = 1;
    let result: i64 = max + one;
    print(result);
}
"#,
        "i64 addition overflow",
    );
}

#[test]
fn i64_subtraction_overflow_is_reported_at_runtime() {
    assert_i64_runtime_error(
        r#"
fn main() {
    let min: i64 = -9223372036854775807 - 1;
    let one: i64 = 1;
    let result: i64 = min - one;
    print(result);
}
"#,
        "i64 subtraction overflow",
    );
}

#[test]
fn i64_multiplication_overflow_is_reported_at_runtime() {
    assert_i64_runtime_error(
        r#"
fn main() {
    let max: i64 = 9223372036854775807;
    let two: i64 = 2;
    let result: i64 = max * two;
    print(result);
}
"#,
        "i64 multiplication overflow",
    );
}

#[test]
fn i64_division_by_zero_is_reported_at_runtime() {
    assert_i64_runtime_error(
        r#"
fn main() {
    let one: i64 = 1;
    let zero: i64 = 0;
    let result: i64 = one / zero;
    print(result);
}
"#,
        "i64 division by zero",
    );
}

#[test]
fn i64_min_divided_by_negative_one_is_reported_at_runtime() {
    assert_i64_runtime_error(
        r#"
fn main() {
    let min: i64 = -9223372036854775807 - 1;
    let negative_one: i64 = -1;
    let result: i64 = min / negative_one;
    print(result);
}
"#,
        "i64 division overflow",
    );
}

#[test]
fn i64_negation_overflow_is_reported_at_runtime() {
    assert_i64_runtime_error(
        r#"
fn main() {
    let min: i64 = -9223372036854775807 - 1;
    let result: i64 = -min;
    print(result);
}
"#,
        "i64 negation overflow",
    );
}

#[test]
fn i64_modulo_by_zero_is_reported_at_runtime() {
    assert_i64_runtime_error(
        r#"
fn main() {
    let one: i64 = 1;
    let zero: i64 = 0;
    let result: i64 = one % zero;
    print(result);
}
"#,
        "i64 modulo by zero",
    );
}

#[test]
fn i64_min_modulo_negative_one_returns_zero() {
    let case = Case::new(
        r#"
fn main() {
    let min: i64 = -9223372036854775807 - 1;
    let negative_one: i64 = -1;
    print(min % negative_one);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run).trim(), "0");
}

#[test]
fn bootstrap_runtime_strings_files_and_integer_lists_work() {
    let case = Case::new("");
    let input = case.root.join("runtime-input.txt");
    let output = case.root.join("runtime-output.txt");
    fs::write(&input, "hello").unwrap();

    let input_literal = input.to_str().unwrap();
    let output_literal = output.to_str().unwrap();
    let source = format!(
        r#"
fn main() {{
    let content: str = read_file("{}");
    println(str_len(content));
    println(str_byte_at(content, 1));
    let part: str = str_slice(content, 1, 4);
    let joined: str = str_concat(part, "!");
    println(joined);
    println(str_eq(joined, "ell!"));
    let values: i64 = list_i64_new();
    list_i64_push(values, 7);
    list_i64_push(values, 9);
    println(list_i64_len(values));
    println(list_i64_get(values, 1));
    let written: bool = write_file("{}", joined);
    println(written);
}}
"#,
        input_literal, output_literal
    );
    fs::write(&case.source, source).unwrap();

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "run failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "5\n101\nell!\ntrue\n2\n9\ntrue\n");
    assert_eq!(fs::read_to_string(output).unwrap(), "ell!");
}

#[test]
fn comparison_operator_matrix_works() {
    let case = Case::new(
        r#"
fn main() -> void {
    print(1 == 1);
    print(1 != 2);
    print(1 < 2);
    print(2 > 1);
    print(2 <= 2);
    print(2 >= 2);
    print(1.5 < 2.5);
    print(2.5 >= 2.5);
    print(true == true);
    print(true != false);
    print((1 + 2) < 4);
    print((1 < 2) && (3 >= 3));
    print(2 < 1);
    print(2 > 3);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(
        stdout(&run).trim(),
        "true\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\nfalse\nfalse"
    );
}

#[test]
fn f64_print_preserves_round_trip_precision() {
    let case = Case::new(
        r#"
fn main() -> void {
    println(0.1 + 0.2);
    let pi: f64 = 3.141592653589793;
    println(pi);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "0.30000000000000004\n3.1415926535897931\n");
}

#[test]
fn scientific_notation_literals_work() {
    let case = Case::new(
        r#"
fn main() -> void {
    println(1e3 == 1000.0);
    println(2.5E+2 == 250.0);
    println(1.25e-2 > 0.0124);
    println(1e-3 + 2.5e-4 > 0.0012);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "true\ntrue\ntrue\ntrue\n");
}

#[test]
fn ternary_expression_normal_inputs_work() {
    let case = Case::new(
        r#"
struct Pair {
    a: i64,
    b: i64,
}

fn abs_i64(x: i64) -> i64 {
    return x > 0 ? x : -x;
}

fn main() -> void {
    println(abs_i64(7));
    println(abs_i64(-9));
    println(abs_i64(0));

    let nested: i64 = false ? 1 : true ? 2 : 3;
    println(nested);

    let f: f64 = 1.5 < 2.5 ? 4.5 : 9.5;
    println(f);

    let b: bool = 10 == 10 ? true : false;
    println(b);

    let s: str = false ? "no" : "yes";
    println(s);

    let p: Pair = true ? Pair { a: 10, b: 20 } : Pair { a: 1, b: 2 };
    println(p.a + p.b);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "7\n9\n0\n2\n4.5\ntrue\nyes\n30\n");
}

#[test]
fn ternary_expression_rejects_invalid_inputs() {
    let non_bool = Case::new(
        r#"
fn main() -> void {
    let x: i64 = 1 ? 2 : 3;
    println(x);
}
"#,
    )
    .compile();
    assert!(!non_bool.status.success());
    assert!(stderr(&non_bool).contains("ternary condition must be bool"));

    let mismatch = Case::new(
        r#"
fn main() -> void {
    let x: i64 = true ? 2 : "bad";
    println(x);
}
"#,
    )
    .compile();
    assert!(!mismatch.status.success());
    assert!(stderr(&mismatch).contains("ternary branches must have the same type"));

    let missing_colon = Case::new(
        r#"
fn main() -> void {
    let x: i64 = true ? 2;
    println(x);
}
"#,
    )
    .compile();
    assert!(!missing_colon.status.success());
}

#[test]
fn ternary_expression_precedence_regression() {
    let case = Case::new(
        r#"
fn main() -> void {
    let a: i64 = 1;
    let b: i64 = 2;
    let r1: i64 = a == 1 || b == 99 ? a + 10 : b + 20;
    let r2: i64 = a == 99 && b == 2 ? 100 : 200;
    let r3: i64 = 1 + (true ? 2 : 3) * 4;
    println(r1);
    println(r2);
    println(r3);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "11\n200\n9\n");
}

#[test]
fn multi_return_and_tuple_destructuring_normal_inputs_work() {
    let case = Case::new(
        r#"
struct Point {
    x: i64,
    y: i64,
}

fn div_rem(a: i64, b: i64) -> (i64, i64) {
    return (a / b, a % b);
}

fn describe(n: i64) -> (i64, str, bool, Point) {
    return (n * 2, n > 0 ? "pos" : "nonpos", n > 0, Point { x: n, y: n + 1 });
}

fn nested_pair() -> ((i64, f64), str) {
    return ((42, 3.5), "ok");
}

fn main() -> void {
    let (q, r) = div_rem(17, 5);
    println(q);
    println(r);

    let (mut doubled, label, flag, pt): (i64, str, bool, Point) = describe(3);
    doubled = doubled + 1;
    println(doubled);
    println(label);
    println(flag);
    println(pt.x + pt.y);

    let (inner, tag) = nested_pair();
    let (num, flt) = inner;
    println(num);
    println(flt);
    println(tag);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "3\n2\n7\npos\ntrue\n7\n42\n3.5\nok\n");
}

#[test]
fn multi_return_and_tuple_destructuring_reject_invalid_inputs() {
    let arity_mismatch = Case::new(
        r#"
fn pair() -> (i64, i64) {
    return (1, 2);
}
fn main() -> void {
    let (a, b, c) = pair();
    println(a);
}
"#,
    )
    .compile();
    assert!(!arity_mismatch.status.success());
    assert!(stderr(&arity_mismatch).contains("arity mismatch"));

    let non_tuple_init = Case::new(
        r#"
fn main() -> void {
    let (a, b) = 42;
    println(a);
}
"#,
    )
    .compile();
    assert!(!non_tuple_init.status.success());
    assert!(stderr(&non_tuple_init).contains("requires a tuple initializer"));

    let type_mismatch = Case::new(
        r#"
fn pair() -> (i64, str) {
    return (1, "ok");
}
fn main() -> void {
    let (a, b): (i64, bool) = pair();
    println(a);
}
"#,
    )
    .compile();
    assert!(!type_mismatch.status.success());

    let immutable_binding = Case::new(
        r#"
fn pair() -> (i64, i64) {
    return (1, 2);
}
fn main() -> void {
    let (a, b) = pair();
    a = 10;
}
"#,
    )
    .compile();
    assert!(!immutable_binding.status.success());
    assert!(stderr(&immutable_binding).contains("immutable"));

    let duplicate_binding = Case::new(
        r#"
fn pair() -> (i64, i64) {
    return (1, 2);
}
fn main() -> void {
    let (a, a) = pair();
    println(a);
}
"#,
    )
    .compile();
    assert!(!duplicate_binding.status.success());
    assert!(stderr(&duplicate_binding).contains("declared more than once"));
}

#[test]
fn tuple_return_inside_ternary_regression() {
    let case = Case::new(
        r#"
fn choose(flag: bool) -> (i64, str) {
    return flag ? (10, "yes") : (20, "no");
}
fn main() -> void {
    let (n, s) = choose(false);
    println(n);
    println(s);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "20\nno\n");
}

#[test]
fn match_guards_normal_inputs_work() {
    let case = Case::new(
        r#"
fn classify(x: i64) -> str {
    return match x {
        0 => "zero",
        n if n > 100 => "huge",
        n if n > 0 && n % 2 == 0 => "pos_even",
        n if n > 0 => "pos_odd",
        -1 => "minus_one",
        _ => "negative",
    };
}

fn main() -> void {
    println(classify(0));
    println(classify(150));
    println(classify(8));
    println(classify(7));
    println(classify(-1));
    println(classify(-42));
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(
        stdout(&run),
        "zero\nhuge\npos_even\npos_odd\nminus_one\nnegative\n"
    );
}

#[test]
fn match_guards_reject_invalid_inputs() {
    let non_bool_guard = Case::new(
        r#"
fn main() -> void {
    let r: i64 = match 5 {
        n if n + 1 => 10,
        _ => 0,
    };
    println(r);
}
"#,
    )
    .compile();
    assert!(!non_bool_guard.status.success());
    assert!(stderr(&non_bool_guard).contains("match guard must have type bool"));

    let missing_catchall = Case::new(
        r#"
fn main() -> void {
    let r: i64 = match 5 {
        n if n > 0 => 10,
    };
    println(r);
}
"#,
    )
    .compile();
    assert!(!missing_catchall.status.success());
    assert!(stderr(&missing_catchall).contains("unguarded"));
}

#[test]
fn range_expressions_normal_inputs_work() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut sum1: i64 = 0;
    for i in 1..5 {
        sum1 += i;
    }
    println(sum1);

    let mut sum2: i64 = 0;
    for i in 1..=5 {
        sum2 += i;
    }
    println(sum2);

    let r: Range = 10..=15;
    println(r.len());
    println(r.contains(10));
    println(r.contains(15));
    println(r.contains(16));
    println(r.start());
    println(r.end());

    let mut sum3: i64 = 0;
    for x in r {
        sum3 += x;
    }
    println(sum3);

    let s: str = "Velox";
    println(s[1..=3]);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(
        stdout(&run),
        "10\n15\n6\ntrue\ntrue\nfalse\n10\n15\n75\nelo\n"
    );
}

#[test]
fn range_expressions_reject_invalid_inputs() {
    let bad_start = Case::new(
        r#"
fn main() -> void {
    let r: Range = true..=10;
}
"#,
    )
    .compile();
    assert!(!bad_start.status.success());
    assert!(stderr(&bad_start).contains("range start must have type i64"));

    let bad_end = Case::new(
        r#"
fn main() -> void {
    let r: Range = 1.."10";
}
"#,
    )
    .compile();
    assert!(!bad_end.status.success());
    assert!(stderr(&bad_end).contains("range end must have type i64"));
}

#[test]
fn nested_match_and_inclusive_parallel_for_regression() {
    let case = Case::new(
        r#"
fn main() -> void {
    let x: i64 = match 2 {
        n if n > 0 => match n {
            2 => 42,
            _ => 0,
        },
        _ => -1,
    };
    println(x);

    let mut total: i64 = 0;
    parallel for i in 1..=10 {
        total = total + i;
    }
    println(total);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "42\n55\n");
}

#[test]
fn spread_operator_normal_inputs_work() {
    let case = Case::new(
        r#"
fn sum3(a: i64, b: i64, c: i64) -> i64 {
    return a + b + c;
}

fn main() -> void {
    let a: [i64] = [1, 2];
    let b: [i64] = [4, 5];
    let combined: [i64] = [...a, 3, ...b];
    println(combined.len());
    println(combined[0] + combined[2] + combined[4]);

    let args: [i64] = [10, 20, 30];
    println(sum3(...args));
    println(sum3(100, ...a));
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "5\n9\n60\n103\n");
}

#[test]
fn spread_operator_rejects_invalid_inputs() {
    let bad_array_spread = Case::new(
        r#"
fn main() -> void {
    let arr: [i64] = [...42];
    println(arr.len());
}
"#,
    )
    .compile();
    assert!(!bad_array_spread.status.success());
    assert!(stderr(&bad_array_spread).contains("must be a list"));

    let bad_call_spread = Case::new(
        r#"
fn f(a: i64, b: str) -> void {
    println(b);
}
fn main() -> void {
    let items: [i64] = [1, 2];
    f(...items);
}
"#,
    )
    .compile();
    assert!(!bad_call_spread.status.success());
    assert!(stderr(&bad_call_spread).contains("cannot bind"));

    let runtime_len_mismatch = Case::new(
        r#"
fn sum2(a: i64, b: i64) -> i64 {
    return a + b;
}
fn main() -> void {
    let items: [i64] = [1, 2, 3];
    println(sum2(...items));
}
"#,
    );
    let build = runtime_len_mismatch.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = runtime_len_mismatch.run();
    assert!(!run.status.success());
    assert!(stderr(&run).contains("spread argument length mismatch"));
}

#[test]
fn named_arguments_and_default_params_normal_inputs_work() {
    let case = Case::new(
        r#"
fn greet(name: str, prefix: str = "Hello") -> str {
    return str_concat(prefix, str_concat(" ", name));
}

fn rect_area(width: i64, height: i64 = width, scale: i64 = height + 1) -> i64 {
    return width * height * scale;
}

fn main() -> void {
    println(greet(name: "Velox"));
    println(greet(prefix: "Hi", name: "World"));
    println(rect_area(3));
    println(rect_area(3, 4));
    println(rect_area(width: 2, scale: 5));
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "Hello Velox\nHi World\n36\n60\n20\n");
}

#[test]
fn named_arguments_and_default_params_reject_invalid_inputs() {
    let unknown_name = Case::new(
        r#"
fn greet(name: str) -> void { println(name); }
fn main() -> void { greet(who: "Velox"); }
"#,
    )
    .compile();
    assert!(!unknown_name.status.success());
    assert!(stderr(&unknown_name).contains("unknown parameter"));

    let pos_after_named = Case::new(
        r#"
fn add(a: i64, b: i64) -> i64 { return a + b; }
fn main() -> void { println(add(a: 1, 2)); }
"#,
    )
    .compile();
    assert!(!pos_after_named.status.success());
    assert!(stderr(&pos_after_named).contains("positional argument cannot follow named argument"));

    let duplicate_named = Case::new(
        r#"
fn add(a: i64, b: i64) -> i64 { return a + b; }
fn main() -> void { println(add(1, a: 2)); }
"#,
    )
    .compile();
    assert!(!duplicate_named.status.success());
    assert!(stderr(&duplicate_named).contains("specified more than once"));

    let non_default_after_default = Case::new(
        r#"
fn bad(a: i64 = 1, b: i64) -> i64 { return a + b; }
fn main() -> void { println(bad(1, 2)); }
"#,
    )
    .compile();
    assert!(!non_default_after_default.status.success());
    assert!(stderr(&non_default_after_default).contains("cannot follow a default parameter"));

    let forward_ref_default = Case::new(
        r#"
fn bad(a: i64 = b, b: i64 = 1) -> i64 { return a + b; }
fn main() -> void { println(bad()); }
"#,
    )
    .compile();
    assert!(!forward_ref_default.status.success());
}

#[test]
fn named_args_no_shadowing_regression() {
    let case = Case::new(
        r#"
fn calc(x: i64, y: i64 = x * 10) -> i64 {
    return x + y;
}
fn main() -> void {
    let x: i64 = 5;
    println(calc(y: x + 2, x: 3));
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "10\n");
}

#[test]
fn optional_chaining_and_null_coalescing_normal_inputs_work() {
    let case = Case::new(
        r#"
struct Profile {
    nick: str,
    age: i64,
}

struct User {
    name: str,
    profile: Profile?,
}

fn find_user(found: bool) -> User? {
    if found {
        return User {
            name: "Velox",
            profile: Profile { nick: "vx", age: 3 },
        };
    }
    return null;
}

fn main() -> void {
    let u1: User? = find_user(true);
    let u2: User? = find_user(false);

    println(u1?.name ?? "anon");
    println(u2?.name ?? "anon");
    println(u1?.profile?.nick ?? "no_nick");
    println(u2?.profile?.nick ?? "no_nick");
    println(u1?.profile?.age ?? -1);
    println(u2?.profile?.age ?? -1);

    let a: i64? = null;
    let b: i64? = 42;
    println(a ?? b ?? 99);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "Velox\nanon\nvx\nno_nick\n3\n-1\n42\n");
}

#[test]
fn optional_chaining_and_null_coalescing_reject_invalid_inputs() {
    let non_opt_chain = Case::new(
        r#"
struct User { name: str }
fn main() -> void {
    let u: User = User { name: "Velox" };
    println(u?.name ?? "none");
}
"#,
    )
    .compile();
    assert!(!non_opt_chain.status.success());
    assert!(stderr(&non_opt_chain).contains("requires an optional struct"));

    let non_opt_coalesce = Case::new(
        r#"
fn main() -> void {
    let x: i64 = 10;
    println(x ?? 20);
}
"#,
    )
    .compile();
    assert!(!non_opt_coalesce.status.success());
    assert!(stderr(&non_opt_coalesce).contains("must be an optional type"));

    let bad_fallback = Case::new(
        r#"
fn main() -> void {
    let x: i64? = null;
    println(x ?? "bad");
}
"#,
    )
    .compile();
    assert!(!bad_fallback.status.success());
    assert!(
        stderr(&bad_fallback).contains("incompatible")
            || stderr(&bad_fallback).contains("expected")
    );

    let bare_null = Case::new(
        r#"
fn main() -> void {
    let x = null;
}
"#,
    )
    .compile();
    assert!(!bare_null.status.success());
    assert!(stderr(&bare_null).contains("cannot infer type from `null`"));
}

#[test]
fn optional_chaining_ternary_null_regression() {
    let case = Case::new(
        r#"
struct Node { val: i64 }
fn pick(flag: bool) -> Node? {
    return flag ? Node { val: 77 } : null;
}
fn main() -> void {
    println(pick(true)?.val ?? 0);
    println(pick(false)?.val ?? 0);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "77\n0\n");
}

#[test]
fn typed_lists_f64_bool_str_normal_inputs_work() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut fs: [f64] = [3.5, 1.25];
    fs.push(2.0);
    println(fs.len());
    println(fs[1]);
    println(fs.contains(2.0));
    fs[0] = 4.5;
    for f in fs {
        println(f);
    }

    let mut bs: [bool] = [true, false];
    bs.push(true);
    println(bs.len());
    println(bs.contains(false));
    println(bs.pop());

    let mut ss: [str] = ["Velox", "Lang"];
    ss.push("2026");
    println(ss.len());
    println(ss.contains("Lang"));
    for s in ss {
        println(s);
    }

    let empty_f: [f64] = [];
    println(empty_f.len());
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(
        stdout(&run),
        "3\n1.25\ntrue\n4.5\n1.25\n2\n3\ntrue\ntrue\n3\ntrue\nVelox\nLang\n2026\n0\n"
    );
}

#[test]
fn typed_lists_reject_invalid_inputs() {
    let bad_f64_push = Case::new(
        r#"
fn main() -> void {
    let mut fs: [f64] = [1.0, 2.0];
    fs.push("bad");
}
"#,
    )
    .compile();
    assert!(!bad_f64_push.status.success());

    let bad_bool_assign = Case::new(
        r#"
fn main() -> void {
    let mut bs: [bool] = [true];
    bs[0] = 1;
}
"#,
    )
    .compile();
    assert!(!bad_bool_assign.status.success());

    let bad_str_mismatch = Case::new(
        r#"
fn main() -> void {
    let ss: [str] = [1, 2];
}
"#,
    )
    .compile();
    assert!(!bad_str_mismatch.status.success());
}

#[test]
fn list_methods_remove_clear_sort_reverse_insert_slice_work() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut nums: [i64] = [30, 10, 40, 20];
    nums.sort();
    nums.reverse();
    println(nums[0]);
    println(nums[3]);

    nums.insert(1, 35);
    let removed: i64 = nums.remove(2);
    println(removed);
    println(nums.len());

    let sub: [i64] = nums[1..3];
    println(sub.len());
    println(sub[0]);
    println(sub[1]);

    let sub_inc: [i64] = nums[0..=1];
    println(sub_inc.len());

    nums.clear();
    println(nums.len());

    let mut words: [str] = ["pear", "apple", "orange"];
    words.sort();
    println(words[0]);
    println(words[2]);

    let mut floats: [f64] = [9.5, 1.5, 4.5];
    floats.sort();
    println(floats[0]);
    println(floats[2]);
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(
        stdout(&run),
        "40\n10\n30\n4\n2\n35\n20\n2\n0\napple\npear\n1.5\n9.5\n"
    );
}

#[test]
fn list_methods_reject_invalid_inputs() {
    let immutable_remove = Case::new(
        r#"
fn main() -> void {
    let xs: [i64] = [1, 2, 3];
    xs.remove(0);
}
"#,
    )
    .compile();
    assert!(!immutable_remove.status.success());
    assert!(stderr(&immutable_remove).contains("immutable"));

    let bad_insert_type = Case::new(
        r#"
fn main() -> void {
    let mut xs: [i64] = [1, 2];
    xs.insert(0, "no");
}
"#,
    )
    .compile();
    assert!(!bad_insert_type.status.success());

    let bad_slice_bound = Case::new(
        r#"
fn main() -> void {
    let xs: [i64] = [1, 2, 3];
    let s: [i64] = xs["a"..2];
}
"#,
    )
    .compile();
    assert!(!bad_slice_bound.status.success());

    let oob_remove = Case::new(
        r#"
fn main() -> void {
    let mut xs: [i64] = [1, 2];
    xs.remove(5);
}
"#,
    );
    let build = oob_remove.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = oob_remove.run();
    assert!(!run.status.success());
    assert!(stderr(&run).contains("out of bounds"));
}

#[test]
fn heterogeneous_lists_normal_and_error_inputs_work() {
    let case = Case::new(
        r#"
fn main() -> void {
    let mut mixed = [10, "Velox", true, 2.5];
    println(mixed.len());
    println(mixed.contains("Velox"));
    println(mixed.contains(99));
    mixed.insert(1, false);
    mixed.reverse();
    for item in mixed {
        println(item);
    }
    let slice: [any] = mixed[1..3];
    println(slice.len());
}
"#,
    );

    let build = case.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));

    let run = case.run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(
        stdout(&run),
        "4\ntrue\nfalse\n2.5\ntrue\nVelox\nfalse\n10\n2\n"
    );

    let bad_sort = Case::new(
        r#"
fn main() -> void {
    let mut mixed = [10, "Velox", true];
    mixed.sort();
}
"#,
    )
    .compile();
    assert!(!bad_sort.status.success());
    assert!(stderr(&bad_sort).contains("not supported"));

    let bad_typed = Case::new(
        r#"
fn main() -> void {
    let xs: [i64] = [10, "Velox"];
}
"#,
    )
    .compile();
    assert!(!bad_typed.status.success());
}

#[test]
fn project_21_generic_functions_and_26_inference() {
    let case = Case::new(
        r#"
fn identity<T>(x: T) -> T {
    return x;
}

fn first<A, B>(a: A, b: B) -> A {
    return a;
}

fn main() -> void {
    println(identity<i64>(42));
    println(identity("Velox"));
    println(first(99, true));
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "42\nVelox\n99\n");

    let bad = Case::new(
        r#"
fn identity<T>(x: T) -> T {
    return x;
}
fn main() -> void {
    println(identity<i64, bool>(1));
}
"#,
    )
    .compile();
    assert!(!bad.status.success());
}

#[test]
fn project_22_generic_structs() {
    let case = Case::new(
        r#"
struct Box<T> {
    value: T,
}

fn main() -> void {
    let bi: Box<i64> = Box<i64>(value: 7);
    let bs = Box(value: "hi");
    println(bi.value);
    println(bs.value);
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "7\nhi\n");

    let bad = Case::new(
        r#"
struct Box<T> {
    value: T,
}
fn main() -> void {
    let b: Box = Box<i64>(value: 1);
}
"#,
    )
    .compile();
    assert!(!bad.status.success());
}

#[test]
fn project_23_result_type_35_try_and_36_error_propagation() {
    let case = Case::new(
        r#"
fn parse_pos(n: i64) -> Result<i64, str> {
    if n < 0 {
        return Err("negative");
    }
    return Ok(n * 2);
}

fn double_pos(n: i64) -> Result<i64, str> {
    let v = parse_pos(n)?;
    return Ok(v + 1);
}

fn main() -> void {
    let a: Result<i64, str> = double_pos(5);
    let b: Result<i64, str> = double_pos(-1);
    println(a.is_ok());
    println(a.unwrap());
    println(b.is_err());
    println(b.unwrap_err());
    println(b.unwrap_or(99));
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "true\n11\ntrue\nnegative\n99\n");

    let bad_try = Case::new(
        r#"
fn f() -> i64 {
    let r: Result<i64, str> = Ok(1);
    return r?;
}
fn main() -> void {}
"#,
    )
    .compile();
    assert!(!bad_try.status.success());
}

#[test]
fn project_24_type_aliases_and_25_union_types() {
    let case = Case::new(
        r#"
type UserId = i64;
type IdOrName = UserId | str;

fn main() -> void {
    let id: UserId = 123;
    let mut x: IdOrName = id;
    println(x);
    x = "Alice";
    println(x);
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "123\nAlice\n");

    let bad_cycle = Case::new(
        r#"
type A = B;
type B = A;
fn main() -> void {
    let x: A = 1;
}
"#,
    )
    .compile();
    assert!(!bad_cycle.status.success());

    let bad_union = Case::new(
        r#"
fn main() -> void {
    let x: i64 | str = true;
}
"#,
    )
    .compile();
    assert!(!bad_union.status.success());
}

#[test]
fn project_27_traits_and_28_generic_constraints() {
    let case = Case::new(
        r#"
trait Describable {
    fn describe(self) -> str;
}

struct Item {
    label: str,
}

impl Describable for Item {
    fn describe(self) -> str {
        return self.label;
    }
}

fn show_desc<T: Describable>(x: T) -> str {
    return x.describe();
}

fn add_any<T: Numeric>(a: T, b: T) -> T {
    return a;
}

fn main() -> void {
    let it = Item(label: "book");
    println(it.describe());
    println(show_desc(it));
    println(add_any(10, 20));
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "book\nbook\n10\n");

    let bad_constraint = Case::new(
        r#"
fn only_num<T: Numeric>(x: T) -> T {
    return x;
}
fn main() -> void {
    println(only_num("nope"));
}
"#,
    )
    .compile();
    assert!(!bad_constraint.status.success());
}

#[test]
fn custom_keywords_compile_with_checked_semantics() {
    let case = Case::new(
        r#"
import std.bench;

fn add<T>(a: T, b: T) where T: Numeric -> T {
    return a + b;
}

fn ready() -> i64 {
    return 40;
}

trace fn observed() -> i64 {
    println("observed");
    return 7;
}

fn main() -> void {
    let answer: i64 = ready() as i64;
    println(add(answer, 2));
    println(observed());
    println(observed());
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    let output = stdout(&run);
    assert!(
        output.starts_with("42\nobserved\n"),
        "unexpected output: {output}"
    );
    assert!(
        output.contains("[trace] observed:"),
        "trace output missing: {output}"
    );
    assert!(
        output.contains("[trace] observed: call 2,"),
        "trace call count missing: {output}"
    );
    assert!(
        output.ends_with("7\n"),
        "trace return value changed: {output}"
    );

    let immutable = Case::new(
        r#"
fn main() -> void {
    seal fixed = 1;
    fixed = 2;
}
"#,
    )
    .compile();
    assert!(
        !immutable.status.success(),
        "seal binding unexpectedly mutable"
    );

    let bad_cast = Case::new(
        r#"
fn main() -> void {
    let number: i64 = "not numeric" as i64;
}
"#,
    )
    .compile();
    assert!(
        !bad_cast.status.success(),
        "non-numeric cast unexpectedly compiled"
    );

    let bad_where = Case::new(
        r#"
fn identity<T>(value: T) where Unknown: Numeric -> T {
    return value;
}
fn main() -> void {}
"#,
    )
    .compile();
    assert!(
        !bad_where.status.success(),
        "unknown where parameter unexpectedly compiled"
    );

    let bad_fuse = Case::new(
        r#"
fn main() -> void {
    let total = fuse [1, 2] {
        map value as f64;
        reduce sum;
    };
}
"#,
    )
    .compile();
    assert!(
        !bad_fuse.status.success(),
        "type-changing fused map unexpectedly compiled"
    );
}

#[test]
fn pulse_shard_and_fuse_execute() {
    let case = Case::new(
        r#"
import std.ml;
import std.async;

fn main() -> void {
    let values = [1, 2, 3, 4, 5];
    let mut total = 0;
    for value in values {
        let sq = value * value;
        if sq > 10 {
            total = total + sq;
        }
    }
    println(total);
    let mut ordered = 0;
    for value in values {
        if value < 3 {
            ordered = ordered + value * 10;
        }
    }
    println(ordered);

    let mut shard_count = 0;
    batch part in values size 2 {
        shard_count = shard_count + 1;
    }
    println(shard_count);

    let mut pulses = 0;
    while pulses < 2 {
        if pulses > 0 {
            sleep_ms(1);
        }
        pulses = pulses + 1;
    }
    println(pulses);
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "41\n30\n3\n2\n");
}

#[test]
fn pulse_intervals_and_shard_sizes_must_be_positive() {
    let pulse = Case::new(
        r#"
import std.async;

fn main() -> void {
    sleep_ms(0);
}
"#,
    );
    let build = pulse.compile();
    assert!(build.status.success(), "compile failed: {}", stderr(&build));
    let run = pulse.run();
    assert!(!run.status.success());
    assert!(stderr(&run).contains("sleep interval must be > 0"));

    let shard = Case::new(
        r#"
import std.ml;

fn main() -> void {
    let values: [i64] = [];
    batch part in values size 0 {}
}
"#,
    );
    let build = shard.compile();
    assert!(!build.status.success());
    assert!(stderr(&build).contains("batch") || stderr(&build).contains("E0308"));
}

#[test]
fn project_29_immutable_refs_and_30_mutable_refs() {
    let case = Case::new(
        r#"
struct Counter {
    val: i64,
}

fn read_ref(r: &i64) -> i64 {
    return *r;
}

fn inc_ref(r: &mut i64) -> void {
    *r = *r + 1;
}

fn bump_counter(c: &mut Counter) -> void {
    c.val = c.val + 10;
}

fn main() -> void {
    let mut x = 5;
    println(read_ref(&x));
    inc_ref(&mut x);
    println(x);
    let mut c = Counter(val: 3);
    bump_counter(&mut c);
    println(c.val);
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "5\n6\n13\n");

    let bad_mut = Case::new(
        r#"
fn main() -> void {
    let x = 1;
    let r: &mut i64 = &mut x;
}
"#,
    )
    .compile();
    assert!(!bad_mut.status.success());

    let bad_write = Case::new(
        r#"
fn main() -> void {
    let x = 1;
    let r: &i64 = &x;
    *r = 2;
}
"#,
    )
    .compile();
    assert!(!bad_write.status.success());
}

#[test]
fn project_31_switch_32_loop_33_labeled_break_34_defer() {
    let case = Case::new(
        r#"
fn classify(n: i64) -> str {
    return match n {
        1 => "small",
        2 => "small",
        10 => "ten",
        _ => "other",
    };
}

fn with_defer() -> i64 {
    defer println("cleanup2");
    defer println("cleanup1");
    println("work");
    return 42;
}

fn main() -> void {
    println(classify(2));
    println(classify(99));

    let mut i = 0;
    let found = loop {
        i = i + 1;
        if i == 4 {
            break i * 10;
        }
    };
    println(found);

    let mut total = 0;
    'outer: for a in 0..5 {
        for b in 0..5 {
            if a == 2 && b == 1 {
                break 'outer;
            }
            total = total + 1;
        }
    }
    println(total);
    println(with_defer());
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(
        stdout(&run),
        "small\nother\n40\n11\nwork\ncleanup1\ncleanup2\n42\n"
    );

    let bad_label = Case::new(
        r#"
fn main() -> void {
    for i in 0..3 {
        break 'missing;
    }
}
"#,
    )
    .compile();
    assert!(!bad_label.status.success());
}

#[test]
fn project_37_assert_38_panic_39_guard_40_destructuring() {
    let case = Case::new(
        r#"
struct Point {
    x: i64,
    y: i64,
}

enum Shape {
    Origin,
    Circle(f64),
    Rect(i64, i64),
}

fn check_pos(n: i64) -> i64 {
    guard n > 0 else {
        return -1;
    }
    return n;
}

fn area_like(s: Shape) -> i64 {
    return match s {
        Shape::Origin => 0,
        Shape::Circle(r) => 3,
        Shape::Rect(w, h) => w * h,
    };
}

fn main() -> void {
    assert(1 + 1 == 2);
    assert(true, "ok");
    println(check_pos(-5));
    println(check_pos(7));

    let p = Point(x: 3, y: 4);
    let Point { x, y: py } = p;
    println(x + py);

    let r = Shape::Rect(5, 6);
    println(area_like(r));
}
"#,
    );
    let run = case.compile_and_run();
    assert!(run.status.success(), "runtime failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "-1\n7\n7\n30\n");

    let panic_case = Case::new(
        r#"
fn main() -> void {
    panic("boom");
}
"#,
    );
    let prun = panic_case.compile_and_run();
    assert!(!prun.status.success());
    assert!(stderr(&prun).contains("PANIC: boom"));

    let bad_guard = Case::new(
        r#"
fn f(x: i64) -> void {
    guard x > 0 else {
        println("fallthrough");
    }
}
fn main() -> void {}
"#,
    )
    .compile();
    assert!(!bad_guard.status.success());
}

#[test]
fn test_math_and_random_stdlib() {
    let out = Case::new(
        r#"
        fn main() -> void {
            let s = sqrt(16.0);
            let p = pow(2.0, 3.0);
            let c = cos(0.0);
            println(s);
            println(p);
            println(c);
            rand_seed(42);
            let r = rand_int(1, 10);
            let rf = rand_float();
            assert(r >= 1 && r <= 10);
            assert(rf >= 0.0 && rf <= 1.0);
        }
        "#,
    )
    .compile_and_run();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "4\n8\n1\n");

    let err1 = Case::new("fn main() -> void { let x = sqrt(\"bad\"); }").compile();
    assert!(!err1.status.success() && String::from_utf8_lossy(&err1.stderr).contains("E0308"));
    let err2 = Case::new("fn main() -> void { let x = rand_int(\"a\", 5); }").compile();
    assert!(!err2.status.success() && String::from_utf8_lossy(&err2.stderr).contains("E0308"));
}

#[test]
fn test_fs_json_and_format_stdlib() {
    let out = Case::new(
        r#"
        import std.fs;
        fn main() -> void {
            let path = "/tmp/velox_test_43.json";
            let payload = json_stringify_kv("name", "Velox");
            let w = fs_write(path, payload);
            assert(fs_exists(path));
            let content = fs_read(path);
            match content {
                Ok(s) => match json_get_str(s, "name") {
                    Ok(v) => println(format("Hello {}!", v)),
                    Err(e) => println(e),
                },
                Err(e) => println(e),
            }
            let ok = fs_remove(path);
            assert(ok);
            println(format("num={} flag={}", 42, true));
        }
        "#,
    )
    .compile_and_run();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Hello Velox!\nnum=42 flag=true\n"
    );

    let err1 = Case::new("import std.fs; fn main() -> void { let x = fs_read(123); }").compile();
    assert!(!err1.status.success() && String::from_utf8_lossy(&err1.stderr).contains("E0308"));
    let err2 = Case::new("fn main() -> void { let x = format(123); }").compile();
    assert!(!err2.status.success() && String::from_utf8_lossy(&err2.stderr).contains("E0308"));
}

#[test]
fn test_hashmap_and_hashset_stdlib() {
    let out = Case::new(
        r#"
        fn main() -> void {
            let m = map_new();
            map_set(m, "a", 10);
            map_set(m, "b", 20);
            assert(map_has(m, "a"));
            assert(map_len(m) == 2);
            match map_get(m, "a") {
                Ok(v) => println(v),
                Err(e) => println(e),
            }
            assert(map_remove(m, "a"));
            assert(map_len(m) == 1);

            let s = set_new();
            assert(set_insert(s, "x"));
            assert(!set_insert(s, "x"));
            assert(set_contains(s, "x"));
            assert(set_len(s) == 1);
            assert(set_remove(s, "x"));
            assert(set_len(s) == 0);
        }
        "#,
    )
    .compile_and_run();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "10\n");

    let err1 = Case::new("fn main() -> void { let m = map_new(); map_set(m, 123, 1); }").compile();
    assert!(!err1.status.success() && String::from_utf8_lossy(&err1.stderr).contains("E0308"));
    let err2 = Case::new("fn main() -> void { let s = set_new(); set_insert(s, 123); }").compile();
    assert!(!err2.status.success() && String::from_utf8_lossy(&err2.stderr).contains("E0308"));
}

#[test]
fn test_pkg_fmt_and_docgen() {
    let dir = std::env::temp_dir().join("velox_pkg_test_48");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    veloxc::pkg::init_package(&dir, "demo").unwrap();
    veloxc::pkg::add_dependency(&dir, "math", "1.0.0").unwrap();
    let deps = veloxc::pkg::list_dependencies(&dir).unwrap();
    assert_eq!(deps, vec![("math".to_string(), "1.0.0".to_string())]);
    let _ = std::fs::remove_dir_all(&dir);

    let formatted = veloxc::fmt::format_source("fn main() -> i64 {\nlet x = 1;\nreturn x;\n}\n");
    assert_eq!(
        formatted,
        "fn main() -> i64 {\n    let x = 1;\n    return x;\n}\n"
    );

    let doc = veloxc::docgen::generate_markdown(
        "struct Point { x: i64, y: i64 }\nfn add(a: i64, b: i64) -> i64 { return a + b; }",
        "demo.vx",
    )
    .unwrap();
    assert!(doc.contains("## Structs"));
    assert!(doc.contains("`struct Point`"));
    assert!(doc.contains("`fn add(a: i64, b: i64) -> i64`"));
}

#[test]
fn test_p1_5_custom_keywords_and_foreign_blocks() {
    let out = Case::new(
        r#"
        import std.foreign;

        fn main() -> void {
            let mut x = 0;
            if !(x > 0) {
                x = 1;
            }
            while !(x >= 4) {
                x += 1;
            }
            repeat 3 {
                x += 10;
            }
            repeat 0 {
                x += 1000;
            }
            repeat -3 {
                x += 1000;
            }
            let mut y = 0;
            while !(y >= 2) {
                y += 1;
                x += 1;
            }
            println(x);
            python {
                print("py_inline_ok")
            }
            rust {
                let _r = 1;
            }
        }
        "#,
    )
    .compile_and_run();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("36\n"), "got: {stdout}");
    assert!(stdout.contains("py_inline_ok\n"), "got: {stdout}");

    let err = Case::new("fn main() -> void { repeat \"bad\" { } }").compile();
    assert!(!err.status.success() && String::from_utf8_lossy(&err.stderr).contains("E0308"));
}

#[test]
fn test_e1_structured_error_codes() {
    let div0 = Case::new("fn main() -> void { let x = 10 / 0; }").compile();
    assert!(!div0.status.success() && String::from_utf8_lossy(&div0.stderr).contains("E0310"));

    let mod0 = Case::new("fn main() -> void { let x = 10 % 0; }").compile();
    assert!(!mod0.status.success() && String::from_utf8_lossy(&mod0.stderr).contains("E0310"));

    let bad_esc = Case::new("fn main() -> void { let s = \"\\q\"; }").compile();
    assert!(
        !bad_esc.status.success() && String::from_utf8_lossy(&bad_esc.stderr).contains("E0102")
    );

    let unterm = Case::new("fn main() -> void { let s = \"abc; }").compile();
    assert!(!unterm.status.success() && String::from_utf8_lossy(&unterm.stderr).contains("E0101"));
}

#[test]
fn test_format_placeholder_arity_and_explain_docs() {
    let fmt_err = Case::new("fn main() -> void { let s = format(\"hi {} {}\", 1); }").compile();
    assert!(
        !fmt_err.status.success() && String::from_utf8_lossy(&fmt_err.stderr).contains("E0402")
    );

    assert!(std::path::Path::new("docs/errors/E0308.md").exists());
    assert!(std::path::Path::new("docs/errors/E0310.md").exists());
}

#[test]
fn test_until_and_repeat_break_continue_regression() {
    let out = Case::new(
        r#"
        fn main() -> void {
            let mut sum = 0;
            let mut i = 0;
            while !(i >= 10) {
                i += 1;
                if i == 2 {
                    continue;
                }
                if i == 4 {
                    break;
                }
                sum += i;
            }
            repeat 5 {
                sum += 10;
                break;
            }
            println(sum);
        }
        "#,
    )
    .compile_and_run();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "14\n");
}

#[test]
fn test_cli_error_includes_file_line_and_col() {
    let err = Case::new("fn main() -> void {\n    let x = \"unterminated;\n}").compile();
    let stderr = String::from_utf8_lossy(&err.stderr);
    assert!(!err.status.success());
    assert!(
        stderr.contains(":2:"),
        "expected line number in stderr, got: {}",
        stderr
    );
    assert!(
        stderr.contains("E0101"),
        "expected E0101 in stderr, got: {}",
        stderr
    );
}

#[test]
fn test_ai_ml_keywords_bench_retry_batch_cache_tensor() {
    let case = Case::new(
        r#"
import std.ml;
import std.bench;

cache fn fib_cached(n: i64) -> i64 {
    if n <= 1 {
        return n;
    }
    return fib_cached(n - 1) + fib_cached(n - 2);
}

fn main() -> void {
    tensor a = [1.0, 2.0, 3.0];
    tensor b = [4.0, 5.0, 6.0];
    println(tensor_sum(a));
    println(tensor_mean(a));
    println(tensor_dot(a, b));
    let scaled = tensor_scale(a, 2.0);
    println(tensor_sum(scaled));
    let added = tensor_add(a, b);
    println(tensor_sum(added));

    println(fib_cached(10));

    let mut tries: i64 = 0;
    repeat 5 {
        tries = tries + 1;
        if tries == 3 {
            break;
        }
    }
    println(tries);

    let items: [i64] = [1, 2, 3, 4, 5];
    let mut batch_count: i64 = 0;
    batch chunk in items size 2 {
        batch_count = batch_count + 1;
        println(chunk[0]);
    }
    println(batch_count);

    bench "step" {
        let mut s: i64 = 0;
        s = s + 1;
    }
}
"#,
    );
    let comp = case.compile();
    assert!(
        comp.status.success(),
        "compile failed:\n{}",
        String::from_utf8_lossy(&comp.stderr)
    );
    let out_raw = case.run();
    assert!(out_raw.status.success());
    let out = String::from_utf8_lossy(&out_raw.stdout);
    assert!(out.contains("6\n"), "got:\n{}", out);
    assert!(out.contains("2\n"), "got:\n{}", out);
    assert!(out.contains("32\n"), "got:\n{}", out);
    assert!(out.contains("12\n"), "got:\n{}", out);
    assert!(out.contains("21\n"), "got:\n{}", out);
    assert!(out.contains("55\n"), "got:\n{}", out);
    assert!(out.contains("3\n"), "got:\n{}", out);
    assert!(out.contains("[bench] step:"), "got:\n{}", out);

    let err_bench = Case::new("fn main() -> void { bench 123 { } }").compile();
    assert!(!err_bench.status.success());

    let err_retry = Case::new("fn main() -> void { retry \"no\" { } }").compile();
    assert!(!err_retry.status.success());

    let err_tensor = Case::new("fn main() -> void { tensor t = [1, 2]; }").compile();
    assert!(!err_tensor.status.success());
}

#[test]
fn test_sh_block_and_ai_ml_audit_regressions() {
    let case = Case::new(
        r#"
import std.foreign;
import std.ml;
import std.bench;

cache pub fn embed(text: str) -> [f64] {
    if str_eq(text, "ai") {
        return [1.0, 2.0, 3.0];
    }
    return [0.0, 0.0, 0.0];
}

cache fn grid_dp(r: i64, c: i64) -> i64 {
    if r == 0 || c == 0 {
        return 1;
    }
    return grid_dp(r - 1, c) + grid_dp(r, c - 1);
}

fn pair() -> (i64, i64) {
    return (10, 20);
}

fn timed_ret() -> i64 {
    bench "ret" {
        return 77;
    }
}

fn count_batches<T>(xs: [T]) -> i64 {
    let mut c: i64 = 0;
    batch sub in xs size 2 {
        c = c + sub.len();
    }
    return c;
}

fn main() -> void {
    // 1. sh {} raw shell block ($VAR, pipes, single quotes, multi-line)
    sh {
        MSG='sh_block_ok'
        echo "$MSG" | tr a-z A-Z
    }

    // 2. tensor mut + new ML ops
    tensor mut w = tensor_zeros(3);
    w = tensor_add(w, [-1.0, 0.0, 4.0]);
    let r = tensor_relu(w);
    println(tensor_sum(r));
    println(tensor_argmax(r));
    let diff = tensor_sub([5.0, 5.0, 5.0], [1.0, 2.0, 3.0]);
    let prod = tensor_mul(diff, [2.0, 2.0, 2.0]);
    println(tensor_sum(prod));
    let sig = tensor_sigmoid([0.0]);
    println(tensor_sum(sig));

    // 3. cache fn (str -> [f64] & 2-arg DP)
    println(tensor_sum(embed("ai")));
    println(tensor_sum(embed("ai")));
    println(grid_dp(3, 3));

    // 4. Outer loop + inner repeat unlabeled break + tuple inside repeat + labeled batch
    let lv = loop {
        repeat 3 {
            let (p1, p2) = pair();
            if p1 + p2 == 30 {
                break;
            }
        }
        break 99;
    };
    println(lv);

    let het = [10, "Velox", true];
    let mut het_batches: i64 = 0;
    'b_outer: batch hchunk in het size 2 {
        het_batches = het_batches + 1;
        if het_batches == 2 {
            break 'b_outer;
        }
    }
    println(het_batches);

    println(timed_ret());
    println(count_batches([10, 20, 30]));
}
"#,
    );
    let comp = case.compile();
    assert!(
        comp.status.success(),
        "compile failed:\n{}",
        String::from_utf8_lossy(&comp.stderr)
    );
    let out_raw = case.run();
    assert!(
        out_raw.status.success(),
        "runtime failed:\n{}",
        String::from_utf8_lossy(&out_raw.stderr)
    );
    let out = String::from_utf8_lossy(&out_raw.stdout);
    assert!(out.contains("SH_BLOCK_OK\n"), "got:\n{}", out);
    assert!(out.contains("4\n2\n18\n0.5\n"), "got:\n{}", out);
    assert!(out.contains("6\n6\n20\n99\n2\n77\n3\n"), "got:\n{}", out);

    // Dimension mismatch panics at runtime
    let mismatch =
        Case::new("fn main() -> void { println(tensor_dot([1.0, 2.0, 3.0], [1.0, 2.0])); }")
            .compile_and_run();
    assert!(!mismatch.status.success());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("tensor dimension mismatch"));

    // sh {} non-zero exit panics at runtime
    let sh_fail =
        Case::new("import std.foreign;\nfn main() -> void { sh { exit 3 } }").compile_and_run();
    assert!(!sh_fail.status.success());
    assert!(String::from_utf8_lossy(&sh_fail.stderr).contains("non-zero status"));

    // Compile-time rejections: batch size <= 0, cache fn returning void, parallel race inside bench
    let bad_bsz =
        Case::new("fn main() -> void { batch c in [1, 2] size 0 { println(1); } }").compile();
    assert!(!bad_bsz.status.success());

    let bad_cache =
        Case::new("cache fn bad(x: i64) -> void { println(x); }\nfn main() -> void {}").compile();
    assert!(!bad_cache.status.success());

    let bad_par = Case::new(
        "fn main() -> void { let mut s = 0; parallel for i in 0..4 { bench \"b\" { s = i; } } }",
    )
    .compile();
    assert!(!bad_par.status.success());

    // CLI --check and --error-format=json
    let ok_case = Case::new("fn main() -> void { let x: i64 = 1; println(x); }");
    let chk_ok = std::process::Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            "--check",
            "--error-format=json",
            ok_case.source.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(chk_ok.status.success());
    assert!(String::from_utf8_lossy(&chk_ok.stdout).contains("\"status\":\"ok\""));

    let bad_case = Case::new("fn main() -> void {\n  let x: i64 = \"bad\";\n}");
    let chk_err = std::process::Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            "--check",
            "--error-format=json",
            bad_case.source.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!chk_err.status.success());
    let err_json = String::from_utf8_lossy(&chk_err.stderr);
    assert!(
        err_json.contains("\"status\":\"error\""),
        "got: {}",
        err_json
    );
    assert!(err_json.contains("\"code\":\"E0308\""), "got: {}", err_json);
}

#[test]
fn test_deep_audit_bugfixes_fmt_docgen_pkg_multifile_controlflow_and_py() {
    // 1. fmt preserves multi-line Python indentation and single-line braces
    let raw_vx = "struct P { x: i64 }\nfn main() -> void {\npython {\nif True:\n    print(1)\n}\nlet y = 2;\n}\n";
    let formatted = veloxc::fmt::format_source(raw_vx);
    assert!(
        formatted.contains("if True:\n    print(1)\n"),
        "python indentation corrupted:\n{}",
        formatted
    );
    assert!(
        formatted.contains("    let y = 2;\n"),
        "indent after single-line struct/foreign block broken:\n{}",
        formatted
    );

    // 2. docgen emits generic params, Tuple/Option/Task types, statics, and impl blocks
    let doc = veloxc::docgen::generate_markdown(
        "static VERSION: i64 = 1;\nstruct Box<T> { val: T }\nimpl Box {\n  fn get(x: i64) -> (i64, i64?) { return (x, null); }\n}\nfn id<T>(v: T) -> T { return v; }",
        "audit.vx",
    )
    .unwrap();
    assert!(doc.contains("## Statics") && doc.contains("`static VERSION: i64`"));
    assert!(doc.contains("`struct Box<T>`"));
    assert!(doc.contains("## Implementations") && doc.contains("(i64, i64?)"));
    assert!(doc.contains("`fn id<T>(v: T) -> T`"));

    // 3. pkg::add_dependency inserts inside [dependencies] even when later sections exist
    let pkg_dir = std::env::temp_dir().join(format!("velox_pkg_audit_{}", std::process::id()));
    let _ = fs::remove_dir_all(&pkg_dir);
    fs::create_dir_all(&pkg_dir).unwrap();
    fs::write(
        pkg_dir.join("velox.toml"),
        "[package]\nname = \"app\"\n\n[dependencies]\nfoo_bar = \"0.1.0\"\n\n[profile]\nopt = \"2\"\n",
    )
    .unwrap();
    // Adding `foo` must NOT collide with `foo_bar`, and must stay under [dependencies]
    veloxc::pkg::add_dependency(&pkg_dir, "foo", "1.2.3").unwrap();
    let deps = veloxc::pkg::list_dependencies(&pkg_dir).unwrap();
    assert!(deps.contains(&("foo".to_string(), "1.2.3".to_string())));
    let _ = fs::remove_dir_all(&pkg_dir);

    // 4. Multi-file diagnostics report the actual failing file and exact line (not first dependency)
    let mf_case =
        Case::new("import \"helper.vx\";\nfn main() -> void {\n  let bad: i64 = \"str\";\n}\n");
    fs::write(
        mf_case.root.join("helper.vx"),
        "pub fn helper() -> i64 {\n  return 1;\n}\n",
    )
    .unwrap();
    let mf_err = mf_case.compile();
    assert!(!mf_err.status.success());
    let mf_stderr = stderr(&mf_err);
    assert!(
        mf_stderr.contains("main.vx:3:"),
        "expected error attributed to main.vx:3, got: {}",
        mf_stderr
    );

    // 5. Control-flow escapes rejected at compile time (defer break, timeout return/break, spawn ?, duplicate tensor)
    for bad_src in [
        "fn main() -> void { while true { defer { break; } break; } }",
        "fn f() -> i64 { timeout 50 { return 1; } else { return 2; } }\nfn main() -> void {}",
        "fn main() -> void { while true { timeout 50 { break; } else {} break; } }",
        "fn may_fail() -> Result<i64, str> { return Err(\"no\"); }\nfn wrap() -> Result<i64, str> { let t = spawn { let x = may_fail()?; return x; }; return Ok(join(t)); }\nfn main() -> void {}",
        "fn main() -> void { tensor w = [1.0]; tensor w = [2.0]; }",
    ] {
        let res = Case::new(bad_src).compile();
        assert!(
            !res.status.success(),
            "expected rejection for:\n{}",
            bad_src
        );
    }

    // 6. Runtime fixes: loop-break-only tuple registration, timeout cancelling loop, spawn with tensor
    let rt_case = Case::new(
        r#"
import std.async;
import std.ml;

fn main() -> void {
    let (a, b) = loop {
        break (40, 2);
    };
    println(a + b);

    let mut cancelled = 0;
    timeout 25 {
        while !false {
            let mut spin = 0;
            spin = spin + 1;
        }
    } else {
        cancelled = 1;
    }
    println(cancelled);

    let tk = spawn {
        tensor v = [1.5, 2.5];
        return v;
    };
    let res_t = join(tk);
    println(tensor_sum(res_t));
}
"#,
    );
    let rt_out = rt_case.compile_and_run();
    assert!(rt_out.status.success(), "stderr: {}", stderr(&rt_out));
    assert_eq!(stdout(&rt_out), "42\n1\n4\n");

    // 7. --py mode works with statics, enums, type aliases, and auto-initializes statics via constructor
    let py_case = Case::new(
        r#"
type Score = i64;
enum Mode { Fast, Accurate }
static BASE_OFFSET: Score = 100;

export fn compute_score(x: Score) -> Score {
    let m = Mode::Fast;
    let bonus = match m {
        Mode::Fast => 5,
        Mode::Accurate => 10,
    };
    return BASE_OFFSET + x + bonus;
}
"#,
    );
    let py_build = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            py_case.source.to_str().unwrap(),
            "--py",
            "-o",
            py_case.root.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        py_build.status.success(),
        "--py build failed: {}",
        stderr(&py_build)
    );
    assert!(py_case.root.join("main.py").exists());
}

#[test]
fn test_safety_contracts_pure_sandbox_with_and_exhaustive_match() {
    // 1. pure fn + require/ensure/invariant + sandbox + with cleanup
    let ok = Case::new(
        r#"
pure fn safe_double(x: i64) -> i64
    require x >= 0
    ensure result == x * 2
{
    invariant x >= 0;
    return x * 2;
}

fn main() -> void {
    let mut cleaned = 0;
    with h = 10 defer { cleaned = cleaned + h; } {
        println(h);
    }
    println(cleaned);
    sandbox {
        println_not_called_here:
        let v = safe_double(21);
        require v == 42;
        ensure v > 0;
    }
    println(safe_double(7));
}
"#,
    );
    // Replace label line with clean code
    let _ = ok;
    let ok_case = Case::new(
        r#"
import std.safety;

pure fn safe_double(x: i64) -> i64
    require x >= 0
    ensure result == x * 2
{
    invariant x >= 0;
    return x * 2;
}

fn main() -> void {
    let mut cleaned = 0;
    with h = 10 defer { cleaned = cleaned + h; } {
        println(h);
    }
    println(cleaned);
    let mut out = 0;
    sandbox {
        let v = safe_double(21);
        require v == 42;
        ensure v > 0;
        out = v;
    }
    println(out);
}
"#,
    );
    let out = ok_case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "10\n10\n42\n");

    // 2. Contract failure panics at runtime
    let req_fail = Case::new(
        r#"
import std.safety;

pure fn pos_only(x: i64) -> i64
    require x > 0
{
    return x;
}
fn main() -> void {
    println(pos_only(-5));
}
"#,
    )
    .compile_and_run();
    assert!(!req_fail.status.success());
    assert!(stderr(&req_fail).contains("require contract failed"));

    // 3. Static safety rejections: impure call in pure/sandbox, --safe-mode, --deny-exec, --deny-fs-write, E0406 non-exhaustive match
    let impure_in_sandbox = Case::new(
        "import std.safety;\nimport std.foreign;\nfn main() -> void { sandbox { sh { echo hi } } }",
    )
    .compile();
    assert!(!impure_in_sandbox.status.success());

    let exec_case = Case::new("import std.foreign;\nfn main() -> void { sh { echo hi } }");
    let denied_exec = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args(["--check", "--deny-exec", exec_case.source.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!denied_exec.status.success());
    assert!(stderr(&denied_exec).contains("E0500"));

    let fs_case = Case::new("fn main() -> void { let _r = fs_write(\"/tmp/v_no\", \"x\"); }");
    let denied_fs = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            "--check",
            "--safe-mode",
            "--error-format=json",
            fs_case.source.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!denied_fs.status.success());
    assert!(stderr(&denied_fs).contains("\"hint\":"));

    let non_exh = Case::new(
        "enum E { A, B, C }\nfn f(e: E) -> i64 { return match e { E::A => 1, E::B => 2 }; }\nfn main() -> void {}",
    );
    let exh_err = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            "--check",
            "--error-format=json",
            non_exh.source.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!exh_err.status.success());
    let exh_s = stderr(&exh_err);
    assert!(exh_s.contains("E0406") && exh_s.contains("missing variant(s): C"));
}

#[test]
fn test_ml_pipeline_grad_matrix_par_map_capture_env_and_symbols_json() {
    let case = Case::new(
        r#"
import std.ml;
import std.safety;
import std.foreign;

pure fn add_one(x: f64) -> f64 {
    return x + 1.0;
}

fn main() -> void {
    // 1. Pipeline |> and pipeline { ... }
    let p1 = 3.0 |> add_one() |> add_one;
    println(p1);
    let p2 = pipeline [1.0, -2.0, 3.0] {
        tensor_relu();
        tensor_scale(2.0);
        tensor_sum();
    };
    println(p2);

    // 2. Autodiff grad(w: x) { ... }
    let d = grad(w: 3.0) {
        return w * w + 2.0 * w + 1.0;
    };
    assert(fabs(d - 8.0) < 0.001, "grad accuracy");
    println(1);

    // 3. Matrix literal + matmul + ML/RAG builtins
    matrix A = [[1.0, 2.0], [3.0, 4.0]];
    matrix B = [[5.0, 6.0], [7.0, 8.0]];
    let C = matmul(A, B, 2, 2, 2);
    println(tensor_sum(C));

    let sm = tensor_softmax([1.0, 2.0, 3.0]);
    assert(fabs(tensor_sum(sm) - 1.0) < 0.0001, "softmax sums to 1");
    let nm = tensor_norm([3.0, 4.0]);
    assert(fabs(nm[0] - 0.6) < 0.0001, "norm check");
    let sim = tensor_cosine_sim([1.0, 0.0], [1.0, 0.0]);
    assert(fabs(sim - 1.0) < 0.0001, "cosine sim");
    let cl = tensor_clip([-5.0, 0.5, 9.0], 0.0, 1.0);
    println(tensor_sum(cl));
    let mse = mse_loss([1.0, 3.0], [1.0, 1.0]);
    println(mse);
    let ce = cross_entropy([0.5, 0.5], [1.0, 0.0]);
    assert(ce > 0.69 && ce < 0.70, "cross entropy");
    let rn = tensor_randn(4);
    println(rn.len());

    // 4. par_map parallel mapping
    let nums = [1, 2, 3, 4];
    let factor = 10;
    let mapped = par_map x in nums {
        return x * factor;
    };
    println(mapped[0] + mapped[3]);

    // 5. Safe env bridge (no shell injection!) & capture sh/python
    let dangerous = "safe; echo INJECTED";
    let cap_sh = capture sh(USER_VAL: dangerous) {
        printf '%s' "$USER_VAL"
    };
    println(cap_sh.unwrap());

    let cap_py = capture python(N: 21) {
        import os
        print(int(os.environ["N"]) * 2)
    };
    println(cap_py.unwrap());
}
"#,
    );
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "5\n8\n1\n134\n1.5\n2\n4\n50\nsafe; echo INJECTED\n42\n"
    );

    // 6. veloxc symbols --json
    let sym = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args(["symbols", case.source.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(sym.status.success(), "stderr: {}", stderr(&sym));
    let sym_out = stdout(&sym);
    assert!(sym_out.contains("\"add_one\"") && sym_out.contains("\"pure\": true"));
}

#[test]
fn test_second_pass_audit_with_break_void_ensure_par_map_heap_py_ctypes_and_purity() {
    // 1. `with ... defer { ... }` runs cleanup on `break`, `continue`, and early `return`,
    //    `void` function `ensure` runs on explicit `return;`,
    //    `par_map` safely maps heap-allocating `str` / nested-list elements without list-table races,
    //    and generic function `require`/`ensure` contracts substitute type parameters properly.
    let runtime_case = Case::new(
        r#"
import std.ml;
import std.safety;

static mut COUNTER: i64 = 0;

fn bump_and_check(delta: i64) -> void
    require delta > 0
    ensure COUNTER > 0
{
    COUNTER = COUNTER + delta;
    if delta == 5 {
        return;
    }
    COUNTER = COUNTER + 100;
}

pure fn checked_id<T>(x: T) -> T
    require true
    ensure true
{
    return x;
}

fn main() -> void {
    let mut cleaned = 0;
    for i in 0..4 {
        with r = 10 defer { cleaned = cleaned + r; } {
            if i == 1 {
                continue;
            }
            if i == 2 {
                break;
            }
        }
    }
    println(cleaned);

    bump_and_check(5);
    println(COUNTER);

    let xs = [1, 2, 3, 4, 5, 6, 7, 8];
    let strs = par_map x in xs {
        return format("v{}", x);
    };
    println(strs[0]);
    println(strs[7]);

    let nested = par_map x in [10, 20, 30] {
        return [x, x + 1];
    };
    println(nested[2][0] + nested[2][1]);

    println(checked_id<i64>(99));
}
"#,
    );
    let rt_out = runtime_case.compile_and_run();
    assert!(rt_out.status.success(), "stderr: {}", stderr(&rt_out));
    assert_eq!(stdout(&rt_out), "30\n5\nv1\nv8\n61\n99\n");

    // 2. Void `ensure` failure on early `return;` actually panics!
    let void_ensure_fail = Case::new(
        r#"
import std.safety;

static mut FLAG: i64 = 0;
fn bad_early() -> void
    ensure FLAG == 1
{
    return;
}
fn main() -> void {
    bad_early();
}
"#,
    )
    .compile_and_run();
    assert!(!void_ensure_fail.status.success());
    assert!(stderr(&void_ensure_fail).contains("ensure contract failed"));

    // 3. `--py` generated ctypes wrapper actually loads and calls exported function in Python!
    let py_case = Case::new(
        r#"
static OFFSET: i64 = 35;
export fn add_offset(x: i64) -> i64 {
    return x + OFFSET;
}
"#,
    );
    let py_build = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            py_case.source.to_str().unwrap(),
            "--py",
            "-o",
            py_case.root.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        py_build.status.success(),
        "--py build failed: {}",
        stderr(&py_build)
    );
    let py_run = Command::new("python3")
        .current_dir(&py_case.root)
        .args(["-c", "import main; print(main.add_offset(7))"])
        .output()
        .unwrap();
    assert!(py_run.status.success(), "py stderr: {}", stderr(&py_run));
    assert_eq!(stdout(&py_run).trim(), "42");

    // 4. `fmt` preserves Python indentation inside `let r = capture python { ... };`
    let unformatted =
        "fn main() -> void {\nlet r = capture python {\nif True:\n    print(42)\n};\n}\n";
    let formatted = veloxc::fmt::format_source(unformatted);
    assert!(
        formatted.contains("if True:\n    print(42)"),
        "formatted lost python indentation:\n{}",
        formatted
    );

    // 5. Purity & control-flow escape rejections
    let bad_cases = [
        // Pure function calling println
        "pure fn f(x: i64) -> i64 { println(x); return x; }\nfn main() -> void {}",
        // Pure function mutating static struct field
        "struct S { v: i64 }\nstatic mut G: S = S { v: 1 };\npure fn f() -> i64 { G.v = 2; return 0; }\nfn main() -> void {}",
        // Pure function taking &mut to static
        "static mut G: i64 = 1;\npure fn f() -> i64 { let r = &mut G; *r = 2; return 0; }\nfn main() -> void {}",
        // Pure function pushing to static list
        "static mut L: [i64] = [1];\npure fn f() -> i64 { L.push(2); return 0; }\nfn main() -> void {}",
        // `grad` trying to propagate `?`
        "fn f() -> Result<i64, str> { let g = grad(w: 1.0) { let _x = fs_read(\"a\")?; return w; }; return Ok(1); }\nfn main() -> void {}",
        // `with ... defer { break; }` inside a loop
        "fn main() -> void { while true { with x = 1 defer { break; } { println(x); } } }",
    ];
    for src in bad_cases {
        let c = Case::new(src);
        let res = c.compile();
        assert!(
            !res.status.success(),
            "expected compile error for:\n{}",
            src
        );
    }
}

#[test]
fn bare_return_from_main_emits_successful_c_return() {
    let case = Case::new(
        r#"
fn main() -> void {
    if true {
        return;
    }
    println(42);
}
"#,
    );
    let output = case.compile_and_run();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "");
}

#[test]
fn test_unified_import_py_std_and_local_file() {
    let case = Case::new(
        r#"
import "local_add.vx";
import py.math;
import py.cmath;
import std.ml;

fn main() -> void {
    println(local_add(20, 22));
    println(py.math.sqrt(9.0));
    println(py.cmath.sqrt(-1));
    tensor t = [1.0, 2.0, 3.0];
    println(tensor_sum(t));
}
"#,
    );
    fs::write(
        case.root.join("local_add.vx"),
        "pub fn local_add(a: i64, b: i64) -> i64 { return a + b; }\n",
    )
    .unwrap();
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let s = stdout(&out);
    assert!(s.contains("42\n"), "got: {s}");
    assert!(s.contains("3\n"), "got: {s}");
    assert!(s.contains("1j\n"), "got: {s}");
    assert!(s.contains("6\n"), "got: {s}");
}

#[test]
fn test_using_and_removed_keywords_are_rejected() {
    for src in [
        "using \"foo.vx\";\nfn main() -> void {}",
        "fn main() -> void { seal x = 1; }",
        "fn main() -> void { unless false { println(1); } }",
        "fn main() -> void { until true { println(1); } }",
        "fn main() -> void { retry 2 { println(1); } }",
        "async fn foo() -> i64 { return 1; }\nfn main() -> void {}",
    ] {
        let out = Case::new(src).compile();
        assert!(!out.status.success(), "should reject: {src}");
    }
}

#[test]
fn test_missing_std_import_reports_e0504() {
    let out = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            "--check",
            "--error-format=json",
            Case::new("fn main() -> void { tensor t = [1.0, 2.0]; }")
                .source
                .to_str()
                .unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("E0504"), "expected E0504, got: {err}");
    assert!(err.contains("\"hint\":"), "expected hint, got: {err}");
}

#[test]
fn test_foreign_typed_roundtrip_primitives_lists_and_structs() {
    let case = Case::new(
        r#"
import std.foreign;

struct Point { x: f64, y: f64 }

fn main() -> void {
    let nums: [i64] = [1, 2, 3, 4];
    let p = Point { x: 3.0, y: 4.0 };

    let total = capture python(arr: nums, pt: p) -> f64 {
        import math
        vx_return(math.hypot(pt["x"], pt["y"]) + sum(arr))
    };
    println(total.unwrap());

    let doubled = capture js(arr: nums) -> [i64] {
        vx_return(arr.map(v => v * 2));
    };
    let d = doubled.unwrap();
    println(d[0] + d[3]);

    let shifted = capture python(pt: p) -> Point {
        vx_return({"x": pt["x"] + 10.0, "y": pt["y"] + 20.0})
    };
    let sp = shifted.unwrap();
    println(sp.x + sp.y);
}
"#,
    );
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "15\n10\n37\n");
}

#[test]
fn test_foreign_blocks_in_parallel_for_and_par_map() {
    let case = Case::new(
        r#"
import std.foreign;
import std.ml;

fn main() -> void {
    let mut sum: i64 = 0;
    parallel for i in 1..5 {
        let r = capture python(x: i) -> i64 {
            vx_return(x * x)
        };
        sum = sum + r.unwrap();
    }
    println(sum);

    let mapped = par_map x in [2, 3, 4] {
        let r = capture python(v: x) -> i64 {
            vx_return(v * 10)
        };
        return r.unwrap();
    };
    println(mapped[0] + mapped[1] + mapped[2]);
}
"#,
    );
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "30\n90\n");
}

#[test]
fn test_foreign_security_env_isolation_timeout_and_allow_flag() {
    // 1. Secret env var must NOT leak into foreign subprocess by default
    let env_case = Case::new(
        r#"
import std.foreign;

fn main() -> void {
    let res = capture python -> str {
        import os
        vx_return(os.environ.get("VELOX_SECRET_TEST", "HIDDEN"))
    };
    println(res.unwrap());
}
"#,
    );
    let comp = env_case.compile();
    assert!(comp.status.success(), "stderr: {}", stderr(&comp));
    let run = Command::new(&env_case.executable)
        .env("VELOX_SECRET_TEST", "TOP_SECRET_123")
        .output()
        .unwrap();
    assert!(run.status.success(), "stderr: {}", stderr(&run));
    assert_eq!(stdout(&run), "HIDDEN\n");

    // 2. Timeout kills runaway foreign block and returns Err
    let timeout_case = Case::new(
        r#"
import std.foreign;

fn main() -> void {
    let res = capture python timeout 200 ms {
        import time
        time.sleep(5)
        vx_return("done")
    };
    if res.is_err() {
        println("TIMEOUT_OK");
    } else {
        println("UNEXPECTED_OK");
    }
}
"#,
    );
    let tout = timeout_case.compile_and_run();
    assert!(tout.status.success(), "stderr: {}", stderr(&tout));
    assert_eq!(stdout(&tout), "TIMEOUT_OK\n");

    // 3. --allow-foreign=python rejects sh {} with E0500
    let allow_case = Case::new("import std.foreign;\nfn main() -> void { sh { echo hi } }");
    let deny = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            "--check",
            "--allow-foreign=python",
            allow_case.source.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!deny.status.success());
    assert!(stderr(&deny).contains("E0500"));
}

#[test]
fn test_foreign_compiled_languages_rust_c_and_contextual_idents() {
    let case = Case::new(
        r#"
import std.foreign;

fn main() -> void {
    // Common variable names remain valid identifiers
    let c = 1;
    let r = 2;
    let go = 3;
    let ts = 4;
    println(c + r + go + ts);

    // Real compiled C block
    c {
        printf("c_ok\n");
    }

    // Real compiled Rust block
    rust {
        println!("rust_ok");
    }
}
"#,
    );
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "10\nc_ok\nrust_ok\n");
}

#[test]
fn test_protect_mode_strips_symbols_and_hides_strings() {
    let case = Case::new(
        r#"
fn secret_compute(x: i64) -> i64 {
    return x * 2;
}

fn main() -> void {
    let msg: str = "VELOX_TOP_SECRET_MARKER_9876";
    println(secret_compute(21));
    println(msg);
}
"#,
    );
    let comp = Command::new(env!("CARGO_BIN_EXE_veloxc"))
        .args([
            case.source.to_str().unwrap(),
            "-o",
            case.executable.to_str().unwrap(),
            "--protect",
        ])
        .output()
        .unwrap();
    assert!(comp.status.success(), "stderr: {}", stderr(&comp));

    // Intermediate .c file must be removed by default
    let cfile = format!("{}.c", case.executable.display());
    assert!(
        !std::path::Path::new(&cfile).exists(),
        "expected intermediate .c file to be deleted: {cfile}"
    );

    // Binary must execute identically
    let run = Command::new(&case.executable).output().unwrap();
    assert!(run.status.success(), "stderr: {}", stderr(&run));
    assert_eq!(stdout(&run), "42\nVELOX_TOP_SECRET_MARKER_9876\n");

    // Raw binary bytes must not expose plaintext marker or function name
    let bytes = fs::read(&case.executable).unwrap();
    let needle_str = b"VELOX_TOP_SECRET_MARKER_9876";
    let needle_fn = b"secret_compute";
    assert!(
        !bytes.windows(needle_str.len()).any(|w| w == needle_str),
        "plaintext secret string found in protected binary"
    );
    assert!(
        !bytes.windows(needle_fn.len()).any(|w| w == needle_fn),
        "original function name found in protected binary"
    );
}

#[test]
fn test_fallback_expression_short_circuits_and_defaults() {
    let case = Case::new(
        r#"
fn fail_step() -> Result<str, str> {
    println("fail_step");
    return Err("boom");
}

fn ok_step() -> Result<str, str> {
    println("ok_step");
    return Ok("from_ok");
}

fn skipped_step() -> Result<str, str> {
    println("SHOULD_NOT_RUN");
    return Ok("never");
}

fn main() -> void {
    let a = fallback {
        try => fail_step(),
        try => ok_step(),
        try => skipped_step(),
        default => "fallback_default",
    };
    println(a);

    let b = fallback {
        try => fail_step(),
        default => "used_default",
    };
    println(b);
}
"#,
    );
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "fail_step\nok_step\nfrom_ok\nfail_step\nused_default\n"
    );
}

#[test]
fn test_budget_statement_executes_and_accepts_mem_mb() {
    let case = Case::new(
        r#"
import std.async;

fn main() -> void {
    let mut done: i64 = 0;
    budget(time: 500, mem_mb: 64) {
        done = 42;
    } else {
        done = -1;
    }
    println(done);
}
"#,
    );
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "42\n");
}

#[test]
fn test_checkpoint_memo_disk_and_tensor_shape_annotations() {
    let case = Case::new(
        r#"
import std.ml;
import std.fs;

memo_disk fn doubled(n: i64) -> i64 {
    return n * 2;
}

fn shape_sum(x: tensor[3]) -> f64 {
    return tensor_sum(x) * 2.0;
}

fn mat_sum(w: matrix[2, 2]) -> f64 {
    return tensor_sum(w);
}

fn main() -> void {
    let mut total: f64 = 0.0;
    checkpoint "/tmp/velox_test_ckpt.json" every 1 {
        total = shape_sum([1.0, 2.0, 3.0]);
    }
    println(total);
    println(mat_sum([1.0, 2.0, 3.0, 4.0]));
    println(doubled(21));
    assert(fs_exists("/tmp/velox_test_ckpt.json"));
    let _rm = fs_remove("/tmp/velox_test_ckpt.json");
}
"#,
    );
    let out = case.compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "12\n10\n42\n");

    let missing_fs = Case::new("fn main() -> void { checkpoint \"x.json\" { } }").compile();
    assert!(
        !missing_fs.status.success() && stderr(&missing_fs).contains("E0504"),
        "expected E0504, got: {}",
        stderr(&missing_fs)
    );

    let shape_err =
        Case::new("import std.ml; fn main() -> void { let v: tensor[3] = [1.0, 2.0]; }").compile();
    assert!(
        !shape_err.status.success() && stderr(&shape_err).contains("E0308"),
        "expected E0308 shape mismatch, got: {}",
        stderr(&shape_err)
    );
}

#[test]
fn test_match_expr_type_inference_without_annotation() {
    let out = Case::new(
        r#"
import std.fs;

fn main() -> void {
    let path = "/tmp/velox_match_infer.txt";
    let _w = fs_write(path, "inferred-ok");
    let data = match fs_read(path) {
        Ok(s) => s,
        Err(e) => e,
    };
    let _rm = fs_remove(path);
    println(data);
}
"#,
    )
    .compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "inferred-ok\n");
}

#[test]
fn test_grad_exact_dual_derivative() {
    let out = Case::new(
        r#"
import std.ml;

fn main() -> void {
    let a: f64 = 2.0;
    let d1 = grad(w: 3.0) { return w * w + a * w + 1.0; };
    println(d1);
    let d2 = grad(x: 2.0) { return (x * x + 1.0) / (x + 2.0); };
    println(d2);
}
"#,
    )
    .compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "8\n0.6875\n");
}

#[test]
fn test_e0313_rejects_aliased_mut_and_shared_borrows() {
    let dup_mut = Case::new(
        r#"
fn take_two(a: &mut i64, b: &mut i64) -> i64 { return *a + *b; }
fn main() -> void {
    let mut x: i64 = 1;
    let _r = take_two(&mut x, &mut x);
}
"#,
    )
    .compile();
    assert!(
        !dup_mut.status.success() && stderr(&dup_mut).contains("E0313"),
        "expected E0313 for duplicate &mut, got: {}",
        stderr(&dup_mut)
    );

    let mixed = Case::new(
        r#"
fn mix(a: &i64, b: &mut i64) -> i64 { return *a + *b; }
fn main() -> void {
    let mut x: i64 = 1;
    let _r = mix(&x, &mut x);
}
"#,
    )
    .compile();
    assert!(
        !mixed.status.success() && stderr(&mixed).contains("E0313"),
        "expected E0313 for &x + &mut x, got: {}",
        stderr(&mixed)
    );

    let proj = Case::new(
        r#"
struct User { age: i64 }
fn clash(u: &mut User, a: &mut i64) -> i64 { return *a; }
fn main() -> void {
    let mut u = User { age: 20 };
    let _r = clash(&mut u, &mut u.age);
}
"#,
    )
    .compile();
    assert!(
        !proj.status.success() && stderr(&proj).contains("E0313"),
        "expected E0313 for projection aliasing, got: {}",
        stderr(&proj)
    );

    let nested = Case::new(
        r#"
fn mix(a: &mut i64, b: &i64) -> i64 { return *a + *b; }
fn main() -> void {
    let mut x: i64 = 1;
    let y: i64 = 2;
    let _r = mix(&mut x, true ? &x : &y);
}
"#,
    )
    .compile();
    assert!(
        !nested.status.success() && stderr(&nested).contains("E0313"),
        "expected E0313 for nested ternary borrow, got: {}",
        stderr(&nested)
    );

    let recv = Case::new(
        r#"
struct Boxed { v: i64 }
impl Boxed {
    fn take(self, other: &mut Boxed) -> i64 { return self.v + other.v; }
}
fn main() -> void {
    let mut b = Boxed { v: 1 };
    let _r = b.take(&mut b);
}
"#,
    )
    .compile();
    assert!(
        !recv.status.success() && stderr(&recv).contains("E0313"),
        "expected E0313 for method receiver borrow conflict, got: {}",
        stderr(&recv)
    );
}

#[test]
fn test_std_net_crypto_env_scope_and_measure() {
    let out = Case::new(
        r#"
import std.net;
import std.crypto;
import std.env;
import std.bench;

fn main() -> void {
    scope {
        measure "stdlib-check" {
            println(url_encode("a b+c"));
            println(hash_fnv1a("velox") != 0);
            println(str_len(env_get("VELOX_DEFINITELY_UNSET_KEY")));
        }
    }
}
"#,
    )
    .compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let s = stdout(&out);
    assert!(s.contains("a%20b%2Bc\ntrue\n0\n"), "got: {s}");
    assert!(s.contains("[bench] stdlib-check:"), "got: {s}");

    let missing_env = Case::new("fn main() -> void { let _x = env_get(\"HOME\"); }").compile();
    assert!(
        !missing_env.status.success() && stderr(&missing_env).contains("E0504"),
        "expected E0504, got: {}",
        stderr(&missing_env)
    );
}

#[test]
fn test_std_time_str_path_regex_uuid_base64_os_and_dbg() {
    let out = Case::new(
        r#"
import std.time;
import std.str;
import std.path;
import std.regex;
import std.uuid;
import std.base64;
import std.os;

fn main() -> void {
    println(time_unix_ms() > 0);
    println(str_trim("  hi  "));
    println(path_basename("/a/b/file.vx"));
    println(regex_match("^[a-z]+-[0-9]+$", "velox-2"));
    println(regex_match("^[0-9]+$", "abc"));
    println(str_len(uuid_v4()));
    println(base64_encode("Velox"));
    println(str_len(os_name()) > 0);
    let d = dbg(6 * 7);
    println(d);
}
"#,
    )
    .compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let s = stdout(&out);
    assert_eq!(
        s,
        "true\nhi\nfile.vx\ntrue\nfalse\n36\nVmVsb3g=\ntrue\n[dbg] 42\n42\n"
    );

    let missing_regex =
        Case::new("fn main() -> void { let _m = regex_match(\"a\", \"a\"); }").compile();
    assert!(
        !missing_regex.status.success() && stderr(&missing_regex).contains("E0504"),
        "expected E0504, got: {}",
        stderr(&missing_regex)
    );
}

#[test]
fn test_10x10_stdlib_modules() {
    let out = Case::new(
        r#"
import std.str;
import std.path;
import std.base64;
import std.net;
import std.time;
import std.env;
import std.os;
import std.crypto;
import std.regex;
import std.uuid;

fn main() -> void {
    // std.str
    assert(str_eq(str_trim_start("  ab"), "ab"));
    assert(str_eq(str_trim_end("ab  "), "ab"));
    assert(str_eq(str_upper("ab"), "AB"));
    assert(str_eq(str_lower("AB"), "ab"));
    assert(str_starts_with("velox", "ve"));
    assert(str_ends_with("velox", "ox"));
    assert(str_contains("velox", "elo"));
    assert(str_eq(str_replace("a-b-c", "-", "_"), "a_b_c"));
    assert(str_eq(str_repeat("ab", 3), "ababab"));

    // std.path
    assert(str_eq(path_dirname("/a/b/c.vx"), "/a/b"));
    assert(str_eq(path_ext("/a/b/c.vx"), "vx"));
    assert(str_eq(path_stem("/a/b/c.vx"), "c"));
    assert(str_eq(path_join("/a/b", "c.vx"), "/a/b/c.vx"));
    assert(path_is_abs("/a"));
    assert(path_is_rel("a/b"));
    assert(path_has_ext("c.vx", "vx"));
    assert(str_eq(path_normalize("/a//b///c/"), "/a/b/c"));
    assert(str_eq(path_with_ext("/a/b.txt", "md"), "/a/b.md"));

    // std.base64
    let b64 = base64_encode("Velox");
    assert(str_eq(base64_decode(b64), "Velox"));
    assert(str_eq(base64_url_decode(base64_url_encode("a+b/c")), "a+b/c"));
    assert(base64_is_valid(b64));
    assert(base64_encoded_len(5) == 8);
    assert(base64_decoded_len(b64) == 5);
    assert(str_eq(base64_encode_nopad("f"), "Zg"));
    assert(str_eq(hex_decode(hex_encode("hi")), "hi"));

    // std.net
    assert(str_eq(url_decode(url_encode("a b+c")), "a b+c"));
    assert(str_eq(url_scheme("https://example.com:8443/p?q=1"), "https"));
    assert(str_eq(url_host("https://example.com:8443/p?q=1"), "example.com"));
    assert(url_port("https://example.com:8443/p?q=1") == 8443);
    assert(str_eq(url_path("https://example.com:8443/p?q=1"), "/p"));
    assert(str_eq(url_query("https://example.com:8443/p?q=1"), "q=1"));
    assert(url_is_http("http://x"));
    assert(url_is_https("https://x"));
    assert(net_is_ipv4("192.168.1.1"));
    assert(!net_is_ipv4("999.1.1.1"));

    // std.time
    assert(time_unix_sec() > 0);
    assert(time_unix_ns() > 0);
    let m0 = time_mono_ms();
    assert(time_mono_ns() > 0);
    time_sleep_ms(1);
    assert(time_elapsed_ms(m0) >= 0);
    assert(time_is_leap_year(2024));
    assert(!time_is_leap_year(2023));
    assert(time_days_in_month(2024, 2) == 29);
    assert(time_current_year() >= 2024);

    // std.env
    assert(env_set("VX_TMP_TEST_KEY", "ok"));
    assert(env_has("VX_TMP_TEST_KEY"));
    assert(env_is_set_nonempty("VX_TMP_TEST_KEY"));
    assert(str_eq(env_get_or("VX_TMP_TEST_KEY", "no"), "ok"));
    assert(env_unset("VX_TMP_TEST_KEY"));
    assert(str_eq(env_get_or("VX_TMP_TEST_KEY", "fallback"), "fallback"));
    assert(str_len(env_tmp_dir()) > 0);
    assert(str_len(env_path()) > 0);
    let _h = env_home();
    let _u = env_user();

    // std.os
    assert(str_len(os_arch()) > 0);
    assert(os_pid() > 0);
    assert(os_ppid() > 0);
    assert(os_uid() >= 0);
    assert(os_gid() >= 0);
    assert(str_len(os_cwd()) > 0);
    assert(str_len(os_hostname()) > 0);
    assert(os_cpu_count() >= 1);
    assert(os_is_unix());

    // std.crypto
    assert(str_len(hash_fnv1a_hex("velox")) == 16);
    assert(hash_djb2("velox") != 0);
    assert(hash_sdbm("velox") != 0);
    assert(hash_crc32("velox") != 0);
    assert(str_len(hash_crc32_hex("velox")) == 8);
    assert(crypto_const_eq("abc", "abc"));
    assert(!crypto_const_eq("abc", "abd"));
    assert(str_eq(crypto_xor(crypto_xor("hi", 7), 7), "hi"));
    assert(crypto_is_hex("deadbeef"));
    assert(crypto_rand_u64() != crypto_rand_u64());

    // std.regex
    assert(regex_match_icase("^velox$", "VELOX"));
    assert(regex_is_valid("^[a-z]+$"));
    assert(regex_find_pos("[0-9]+", "abc123def") == 3);
    assert(regex_find_end("[0-9]+", "abc123def") == 6);
    assert(regex_count("[0-9]+", "a1 b22 c333") == 3);
    assert(regex_is_email("a@b.com"));
    assert(regex_is_digits("12345"));
    assert(regex_is_alpha("Velox"));
    assert(regex_is_alnum("Velox2"));

    // std.uuid
    let id = uuid_v4();
    assert(uuid_is_valid(id));
    assert(uuid_version(id) == 4);
    assert(uuid_variant(id) == 1);
    assert(uuid_is_nil(uuid_nil()));
    assert(uuid_is_valid(uuid_max()));
    assert(str_len(uuid_compact(id)) == 32);
    assert(str_eq(uuid_lower(uuid_upper(id)), id));

    println("ALL_100_STDLIB_OK");
}
"#,
    )
    .compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "ALL_100_STDLIB_OK\n");
}

#[test]
fn test_e0314_double_join_rejected() {
    let out = Case::new(
        r#"
import std.async;
fn main() -> void {
    let t = spawn { return 42; };
    let a = join t;
    let b = join t;
    println(a + b);
}
"#,
    )
    .compile();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("E0314"),
        "expected E0314, got: {}",
        stderr(&out)
    );
}

#[test]
fn test_v24_new_stdlib_modules() {
    let out = Case::new(
        r#"
import std.csv;
import std.log;
import std.bit;
import std.rand;
import std.toml;
import std.cli;

fn main() -> void {
    // std.csv
    let csv = "name,score\nalice,95\nbob,88";
    assert(csv_row_count(csv) == 3);
    assert(csv_col_count(csv_header(csv)) == 2);
    assert(str_eq(csv_cell(csv, 1, 0), "alice"));
    assert(str_eq(csv_field(csv_row(csv, 2), 1), "88"));
    assert(str_eq(csv_escape("a,b"), "\"a,b\""));
    assert(str_eq(csv_join2("x", "y"), "x,y"));
    assert(str_eq(csv_join3("a", "b", "c"), "a,b,c"));
    assert(csv_is_valid(csv));

    // std.log
    log_set_level(5);
    assert(log_get_level() == 5);
    assert(!log_is_enabled(2));
    assert(log_is_enabled(5));
    log_debug("hidden");
    log_info("hidden");
    log_warn("hidden");
    log_error("hidden");
    log_trace("hidden");
    log_kv("k", "v");

    // std.bit
    assert(bit_popcount(7) == 3);
    assert(bit_clz(0) == 64);
    assert(bit_ctz(8) == 3);
    assert(bit_rotl(1, 3) == 8);
    assert(bit_rotr(8, 3) == 1);
    assert(bit_get(8, 3));
    assert(bit_set(0, 2) == 4);
    assert(bit_clear(7, 1) == 5);
    assert(bit_toggle(5, 1) == 7);
    assert(bit_is_pow2(16));

    // std.rand
    rand_seed(42);
    let r = rand_range(10, 20);
    assert(r >= 10 && r < 20);
    let d = rand_dice(6);
    assert(d >= 1 && d <= 6);
    let sgn = rand_sign();
    assert(sgn == 1 || sgn == -1);
    assert(str_len(rand_hex(16)) == 16);
    assert(rand_f64() >= 0.0 && rand_f64() < 1.0);
    assert(rand_chance(1.0));
    assert(!rand_chance(0.0));

    // std.toml
    let cfg = "[package]\nname = \"velox\"\nport = 8080\nenabled = true\n";
    assert(toml_has_section(cfg, "package"));
    assert(toml_has_key(cfg, "name"));
    assert(str_eq(toml_get_str(cfg, "name"), "velox"));
    assert(toml_get_int(cfg, "port") == 8080);
    assert(toml_get_bool(cfg, "enabled"));
    assert(toml_count_sections(cfg) == 1);
    assert(toml_count_keys(cfg) == 3);
    assert(toml_is_valid(cfg));
    assert(str_eq(toml_kv_line("k", "v"), "k = \"v\""));
    assert(str_eq(toml_section_header("deps"), "[deps]"));

    // std.cli
    assert(cli_argc() >= 1);
    assert(str_len(cli_program()) > 0);
    assert(!cli_has_flag("--nope"));
    assert(str_eq(cli_opt("--missing", "def"), "def"));
    assert(cli_opt_int("--num", 7) == 7);
    assert(!cli_has_opt("--missing"));
    assert(cli_is_flag("--flag"));
    assert(!cli_is_flag("pos"));
    assert(cli_pos_count() >= 0);

    println("V24_STDLIB_OK");
}
"#,
    )
    .compile_and_run();
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(stdout(&out), "V24_STDLIB_OK\n");
}
