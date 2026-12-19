use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn veloxc_bin() -> &'static str {
    env!("CARGO_BIN_EXE_veloxc")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir =
        std::env::temp_dir().join(format!("velox-new-kw-{}-{}-{}", std::process::id(), tag, n));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn compile_and_run(tag: &str, src: &str) -> String {
    let dir = temp_dir(tag);
    let vx = dir.join("main.vx");
    let bin = dir.join("app");
    fs::write(&vx, src).expect("write vx");

    let compile_out = Command::new(veloxc_bin())
        .arg(&vx)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("run veloxc");
    assert!(
        compile_out.status.success(),
        "compile failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&compile_out.stdout),
        String::from_utf8_lossy(&compile_out.stderr)
    );

    let run_out = Command::new(&bin).output().expect("run compiled binary");
    assert!(
        run_out.status.success(),
        "binary failed with {:?}:\nstdout:\n{}\nstderr:\n{}",
        run_out.status.code(),
        String::from_utf8_lossy(&run_out.stdout),
        String::from_utf8_lossy(&run_out.stderr)
    );

    let stdout = String::from_utf8_lossy(&run_out.stdout).to_string();
    let _ = fs::remove_dir_all(&dir);
    stdout
}

fn compile_expect_err(tag: &str, src: &str) -> String {
    let dir = temp_dir(tag);
    let vx = dir.join("main.vx");
    fs::write(&vx, src).expect("write vx");

    let out = Command::new(veloxc_bin())
        .arg(&vx)
        .arg("--check")
        .output()
        .expect("run veloxc --check");
    assert!(
        !out.status.success(),
        "expected compilation error, but succeeded!\nstdout:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );

    let err = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = fs::remove_dir_all(&dir);
    err
}

#[test]
fn spawn_join_and_lock_work_end_to_end() {
    let src = r#"
import std.async;
static mut SHARED: i64 = 0;
static mut NAMED_SUM: i64 = 0;

fn double(x: i64) -> i64 {
    return x * 2;
}

fn main() {
    let base: i64 = 15;
    let t1: Task<i64> = spawn double(base);
    let t2 = spawn {
        let local = base + 5;
        return local * 3;
    };

    let w1 = spawn {
        for i in 0..1000 {
            lock {
                SHARED = SHARED + 1;
            }
            lock "named_counter" {
                NAMED_SUM = NAMED_SUM + 2;
            }
        }
    };
    let w2 = spawn {
        for i in 0..1000 {
            lock {
                SHARED = SHARED + 1;
            }
            lock "named_counter" {
                NAMED_SUM = NAMED_SUM + 2;
            }
        }
    };

    let r1 = join t1;
    let r2 = join t2;
    join w1;
    join w2;

    println(r1);
    println(r2);
    println(SHARED);
    println(NAMED_SUM);
}
"#;
    let out = compile_and_run("spawn_join_lock", src);
    assert_eq!(out, "30\n60\n2000\n4000\n");
}

#[test]
fn join_non_task_is_rejected() {
    let err = compile_expect_err(
        "join_non_task",
        r#"
fn main() {
    let x = 42;
    let y = join x;
    println(y);
}
"#,
    );
    assert!(
        err.contains("Task") || err.contains("join"),
        "unexpected error: {}",
        err
    );
}

#[test]
fn timeout_and_once_work_end_to_end() {
    let src = r#"
import std.async;
static mut INIT_COUNT: i64 = 0;

fn ensure_init() {
    once {
        INIT_COUNT = INIT_COUNT + 1;
    }
}

fn main() {
    // 1. once inside loop and across threads
    for i in 0..5 {
        ensure_init();
    }
    let t1 = spawn { ensure_init(); };
    let t2 = spawn { ensure_init(); };
    join t1;
    join t2;
    println(INIT_COUNT);

    // 2. timeout that completes in time
    let mut fast_done: i64 = 0;
    let mut fast_timed_out: i64 = 0;
    timeout 500 {
        fast_done = 99;
    } else {
        fast_timed_out = 1;
    }
    println(fast_done);
    println(fast_timed_out);

    // 3. timeout that exceeds deadline
    let mut slow_timed_out: i64 = 0;
    timeout 40 {
        let mut spin: i64 = 0;
        while true {
            spin = spin + 1;
        }
    } else {
        slow_timed_out = 1;
    }
    println(slow_timed_out);
}
"#;
    let out = compile_and_run("timeout_once", src);
    assert_eq!(out, "1\n99\n0\n1\n");
}

#[test]
fn timeout_rejects_non_integer_ms() {
    let err = compile_expect_err(
        "timeout_bad_ms",
        r#"
fn main() {
    timeout "fast" {
        println(1);
    }
}
"#,
    );
    assert!(
        err.contains("i64") || err.contains("timeout"),
        "unexpected error: {}",
        err
    );
}

#[test]
fn transaction_and_rollback_restore_locals_structs_and_statics() {
    let src = r#"
import std.async;
struct Account {
    balance: i64,
}

static mut LEDGER: i64 = 100;

fn main() {
    let mut x: i64 = 10;
    let mut acc = Account { balance: 500 };
    let mut rolled_back: i64 = 0;

    // 1. Committed transaction
    transaction {
        x = 20;
        acc.balance = 600;
        LEDGER = 200;
    } else {
        rolled_back = 1;
    }
    println(x);
    println(acc.balance);
    println(LEDGER);
    println(rolled_back);

    // 2. Rolled-back transaction
    transaction {
        x = 999;
        acc.balance = 0;
        LEDGER = -50;
        rollback;
        x = 888;
    } else {
        rolled_back = 1;
    }
    println(x);
    println(acc.balance);
    println(LEDGER);
    println(rolled_back);

    // 3. Nested transaction: inner rolls back, outer commits
    transaction {
        x = 30;
        transaction {
            x = 777;
            rollback;
        }
        LEDGER = 300;
    }
    println(x);
    println(LEDGER);
}
"#;
    let out = compile_and_run("transaction_rollback", src);
    assert_eq!(out, "20\n600\n200\n0\n20\n600\n200\n1\n30\n300\n");
}

#[test]
fn rollback_outside_transaction_is_rejected() {
    let err = compile_expect_err(
        "rollback_outside_tx",
        r#"
fn main() {
    rollback;
}
"#,
    );
    assert!(
        err.contains("rollback") || err.contains("transaction"),
        "unexpected error: {}",
        err
    );
}

#[test]
fn static_and_mod_namespaces_and_visibility_work() {
    let src = r#"
static BASE: i64 = 10;
static DERIVED = BASE * 3;
static mut COUNTER: i64 = 0;

mod math {
    static SECRET_OFFSET: i64 = 7;
    pub static SCALE: i64 = 2;

    pub struct Vec2 {
        x: i64,
        y: i64,
    }

    fn helper(v: i64) -> i64 {
        return v + SECRET_OFFSET;
    }

    pub fn compute(v: i64) -> i64 {
        return helper(v) * SCALE;
    }

    pub mod inner {
        pub fn triple(n: i64) -> i64 {
            return n * 3;
        }
    }
}

fn bump() {
    COUNTER = COUNTER + 1;
}

fn main() {
    bump();
    bump();
    let p: math::Vec2 = math::Vec2 { x: BASE, y: DERIVED };
    println(p.x);
    println(p.y);
    println(COUNTER);
    println(math::SCALE);
    println(math::compute(3));
    println(math::inner::triple(4));
}
"#;
    let out = compile_and_run("static_mod", src);
    assert_eq!(out, "10\n30\n2\n2\n20\n12\n");
}

#[test]
fn immutable_static_and_private_mod_items_are_rejected() {
    let err1 = compile_expect_err(
        "immutable_static",
        r#"
static LIMIT: i64 = 5;
fn main() {
    LIMIT = 6;
}
"#,
    );
    assert!(
        err1.contains("immutable") || err1.contains("cannot assign"),
        "unexpected error: {}",
        err1
    );

    let err2 = compile_expect_err(
        "private_mod_fn",
        r#"
mod secret {
    fn hidden() -> i64 { return 1; }
}
fn main() {
    println(secret::hidden());
}
"#,
    );
    assert!(err2.contains("private"), "unexpected error: {}", err2);
}

#[test]
fn builtin_test_runner_cli_passes_and_isolates_failures() {
    let dir = temp_dir("builtin_test_cli");

    // Passing test file (with `veloxc test <file>`)
    let pass_vx = dir.join("pass.vx");
    fs::write(
        &pass_vx,
        r#"
import std.async;
static ANSWER: i64 = 42;

mod arith {
    pub fn add(a: i64, b: i64) -> i64 {
        return a + b;
    }

    test "mod addition" {
        assert(add(20, 22) == 42);
    }
}

test "static answer" {
    assert(ANSWER == 42);
}

test "spawn inside test" {
    let t = spawn arith::add(10, 5);
    assert(join t == 15);
}

fn main() {
    println(999);
}
"#,
    )
    .expect("write pass.vx");

    let out_pass = Command::new(veloxc_bin())
        .arg("test")
        .arg(&pass_vx)
        .output()
        .expect("run veloxc test");
    let stdout_pass = String::from_utf8_lossy(&out_pass.stdout);
    assert!(
        out_pass.status.success(),
        "veloxc test failed:\nstdout:\n{}\nstderr:\n{}",
        stdout_pass,
        String::from_utf8_lossy(&out_pass.stderr)
    );
    assert!(stdout_pass.contains("[PASS] arith::mod addition"));
    assert!(stdout_pass.contains("[PASS] static answer"));
    assert!(stdout_pass.contains("[PASS] spawn inside test"));
    assert!(stdout_pass.contains("Tests: 3 passed, 0 failed, 3 total"));

    // Failing test file (with `veloxc <file> --test`) — failure is isolated so next test still passes
    let fail_vx = dir.join("fail.vx");
    fs::write(
        &fail_vx,
        r#"
test "will fail" {
    assert(1 == 2);
}

test "still runs after failure" {
    assert(2 + 2 == 4);
}
"#,
    )
    .expect("write fail.vx");

    let out_fail = Command::new(veloxc_bin())
        .arg(&fail_vx)
        .arg("--test")
        .output()
        .expect("run veloxc --test");
    let stdout_fail = String::from_utf8_lossy(&out_fail.stdout);
    assert!(
        !out_fail.status.success(),
        "expected non-zero exit code when a test fails"
    );
    assert!(stdout_fail.contains("[FAIL] will fail"));
    assert!(stdout_fail.contains("[PASS] still runs after failure"));
    assert!(stdout_fail.contains("Tests: 1 passed, 1 failed, 2 total"));

    let _ = fs::remove_dir_all(&dir);
}
