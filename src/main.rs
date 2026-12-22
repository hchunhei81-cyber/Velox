use std::env;
use std::fs;
use std::process;
use veloxc::driver;

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() >= 2 && (args[1] == "--help" || args[1] == "-h") {
        println!("Velox compiler {}", env!("CARGO_PKG_VERSION"));
        println!("Usage:");
        println!("  veloxc <file.vx> [-o <output>] [--safe-mode] [--deny-exec] [--deny-fs-write] [--sanitize]");
        println!("  veloxc <file.vx> --check [--error-format=json] [--safe-mode]");
        println!("  veloxc symbols <file.vx> [--json]");
        println!("  veloxc test <file.vx> | veloxc <file.vx> --test");
        println!("  veloxc <file.vx> --py [-o <output-dir>]");
        println!("  veloxc pkg <init|add|list> ...");
        println!("  veloxc fmt <file.vx> [--check]");
        println!("  veloxc doc <file.vx> [-o <out.md>]");
        println!("  veloxc --emit-ir <file.vx>");
        println!("  veloxc --backend=vm <file.vx>");
        println!("  veloxc --backend=cranelift <file.vx>  (requires --features native)");
        println!("  veloxc --explain <ERROR_CODE>");
        println!("  veloxc --version");
        return;
    }
    if args.len() >= 3 && args[1] == "--emit-ir" {
        let src = match fs::read_to_string(&args[2]) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: failed to read `{}`: {}", args[2], e);
                process::exit(1);
            }
        };
        let tokens = match veloxc::lexer::Lexer::new(&src).tokenize_spanned() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: {}", e.message);
                process::exit(1);
            }
        };
        let prog = match veloxc::parser::Parser::new_spanned(tokens).program_with_span() {
            Ok(p) => p,
            Err((m, _)) => {
                eprintln!("error: {}", m);
                process::exit(1);
            }
        };
        let mut checker = veloxc::types::Checker::new();
        if let Err(e) = checker.check(&prog) {
            eprintln!("error: {}", e);
            process::exit(1);
        }
        match veloxc::ir::lower_program(&prog) {
            Ok(ir) => print!("{}", ir.format()),
            Err(e) => {
                eprintln!("error: {}", e);
                process::exit(1);
            }
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--backend=vm" {
        let src = match fs::read_to_string(&args[2]) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: failed to read `{}`: {}", args[2], e);
                process::exit(1);
            }
        };
        let tokens = match veloxc::lexer::Lexer::new(&src).tokenize_spanned() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: {}", e.message);
                process::exit(1);
            }
        };
        let prog = match veloxc::parser::Parser::new_spanned(tokens).program_with_span() {
            Ok(p) => p,
            Err((m, _)) => {
                eprintln!("error: {}", m);
                process::exit(1);
            }
        };
        let mut checker = veloxc::types::Checker::new();
        if let Err(e) = checker.check(&prog) {
            eprintln!("error: {}", e);
            process::exit(1);
        }
        let ir = match veloxc::ir::lower_program(&prog) {
            Ok(ir) => ir,
            Err(e) => {
                eprintln!("error: {}", e);
                process::exit(1);
            }
        };
        if let Err(e) = veloxc::vm::run_program(&ir) {
            eprintln!("error: {}", e);
            process::exit(1);
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--backend=cranelift" {
        #[cfg(feature = "native")]
        {
            let src = match fs::read_to_string(&args[2]) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: failed to read `{}`: {}", args[2], e);
                    process::exit(1);
                }
            };
            let tokens = match veloxc::lexer::Lexer::new(&src).tokenize_spanned() {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("error: {}", e.message);
                    process::exit(1);
                }
            };
            let prog = match veloxc::parser::Parser::new_spanned(tokens).program_with_span() {
                Ok(p) => p,
                Err((m, _)) => {
                    eprintln!("error: {}", m);
                    process::exit(1);
                }
            };
            let mut checker = veloxc::types::Checker::new();
            if let Err(e) = checker.check(&prog) {
                eprintln!("error: {}", e);
                process::exit(1);
            }
            let ir = match veloxc::ir::lower_program(&prog) {
                Ok(ir) => ir,
                Err(e) => {
                    eprintln!("error: {}", e);
                    process::exit(1);
                }
            };
            if let Err(e) = veloxc::codegen::cranelift::run_jit(&ir) {
                eprintln!("error: {}", e);
                process::exit(1);
            }
            return;
        }
        #[cfg(not(feature = "native"))]
        {
            eprintln!(
                "error: `--backend=cranelift` requires building veloxc with `--features native`"
            );
            process::exit(1);
        }
    }
    if args.len() >= 2 && args[1] == "--version" {
        println!("veloxc {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.len() >= 3 && args[1] == "--explain" {
        explain(&args[2]);
        return;
    }

    if args.len() >= 2 && args[1] == "symbols" {
        let Some(path) = args.iter().skip(2).find(|a| !a.starts_with('-')) else {
            eprintln!("usage: veloxc symbols <file.vx> [--json]");
            process::exit(1);
        };
        match driver::symbols_json(path) {
            Ok(json) => println!("{}", json),
            Err(e) => {
                report_cli_err(
                    &e,
                    args.iter()
                        .any(|a| a == "--json" || a == "--error-format=json"),
                );
                process::exit(1);
            }
        }
        return;
    }

    if args.len() >= 2 && args[1] == "test" {
        if args.len() < 3 {
            eprintln!("usage: veloxc test <file.vx>");
            process::exit(1);
        }
        let path = &args[2];
        match driver::run_tests(path) {
            Ok(true) => return,
            Ok(false) => process::exit(1),
            Err(e) => {
                eprintln!("error: {}", e);
                process::exit(1);
            }
        }
    }

    if args.len() >= 2 && args[1] == "fmt" {
        if args.len() < 3 {
            eprintln!("usage: veloxc fmt <file.vx> [--check]");
            process::exit(1);
        }
        let path = &args[2];
        let src = fs::read_to_string(path).unwrap_or_else(|e| {
            eprintln!("error: {}", e);
            process::exit(1);
        });
        let formatted = veloxc::fmt::format_source(&src);
        if args.iter().any(|a| a == "--check") {
            if src != formatted {
                eprintln!("needs formatting: {}", path);
                process::exit(1);
            }
        } else if let Err(e) = fs::write(path, formatted) {
            eprintln!("error: {}", e);
            process::exit(1);
        }
        return;
    }

    if args.len() >= 2 && args[1] == "doc" {
        if args.len() < 3 {
            eprintln!("usage: veloxc doc <file.vx> [-o <out.md>]");
            process::exit(1);
        }
        let path = &args[2];
        let src = fs::read_to_string(path).unwrap_or_else(|e| {
            eprintln!("error: {}", e);
            process::exit(1);
        });
        let md = veloxc::docgen::generate_markdown(&src, path).unwrap_or_else(|e| {
            eprintln!("error: {}", e);
            process::exit(1);
        });
        if let Some(out) = find_after(&args, "-o") {
            if let Err(e) = fs::write(&out, md) {
                eprintln!("error: {}", e);
                process::exit(1);
            }
        } else {
            print!("{}", md);
        }
        return;
    }

    if args.len() >= 2 && args[1] == "pkg" {
        let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        match args.get(2).map(|s| s.as_str()) {
            Some("init") => {
                let name = args.get(3).map(|s| s.as_str()).unwrap_or("velox-app");
                if let Err(e) = veloxc::pkg::init_package(&cwd, name) {
                    eprintln!("error: {}", e);
                    process::exit(1);
                }
            }
            Some("add") => {
                let Some(dep) = args.get(3) else {
                    eprintln!("usage: veloxc pkg add <name> [version]");
                    process::exit(1);
                };
                let ver = args.get(4).map(|s| s.as_str()).unwrap_or("0.1.0");
                if let Err(e) = veloxc::pkg::add_dependency(&cwd, dep, ver) {
                    eprintln!("error: {}", e);
                    process::exit(1);
                }
            }
            Some("list") => match veloxc::pkg::list_dependencies(&cwd) {
                Ok(deps) => {
                    for (k, v) in deps {
                        println!("{} = {}", k, v);
                    }
                }
                Err(e) => {
                    eprintln!("error: {}", e);
                    process::exit(1);
                }
            },
            _ => {
                eprintln!("usage: veloxc pkg <init|add|list>");
                process::exit(1);
            }
        }
        return;
    }

    if args.len() < 2 {
        eprintln!("usage:");
        eprintln!("  veloxc <file.vx> [-o <out>]");
        eprintln!("  veloxc <file.vx> --py [-o <outdir>]");
        eprintln!("  veloxc --explain <CODE>");
        process::exit(1);
    }

    let check_only = args.iter().any(|a| a == "--check");
    let json_errors = args
        .iter()
        .any(|a| a == "--error-format=json" || a == "--json");
    let safe_mode = args.iter().any(|a| a == "--safe-mode");
    let deny_exec = args.iter().any(|a| a == "--deny-exec");
    let deny_fs_write = args.iter().any(|a| a == "--deny-fs-write");
    let foreign_inherit_env = args.iter().any(|a| a == "--foreign-inherit-env");
    let allowed_foreign_langs = args.iter().find_map(|a| {
        a.strip_prefix("--allow-foreign=").map(|list| {
            list.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<std::collections::HashSet<String>>()
        })
    });
    let sanitize = args.iter().any(|a| a == "--sanitize");
    let debug_info = args.iter().any(|a| a == "-g" || a == "--debug");
    let protect = args.iter().any(|a| a == "--protect" || a == "--obfuscate");
    let keep_c = args.iter().any(|a| a == "--keep-c");
    if protect && debug_info {
        eprintln!("error: --protect/--obfuscate cannot be combined with -g/--debug");
        process::exit(1);
    }
    let compile_opts = driver::CompileOptions {
        policy: veloxc::types::SafetyPolicy {
            deny_exec: deny_exec || safe_mode,
            deny_fs_write: deny_fs_write || safe_mode,
            safe_mode,
            allowed_foreign_langs,
            foreign_inherit_env,
        },
        sanitize,
        debug_info,
        protect,
        keep_c,
    };

    let mut src_opt: Option<&String> = None;
    let mut idx = 1;
    while idx < args.len() {
        if args[idx] == "-o" {
            idx += 2;
            continue;
        }
        if !args[idx].starts_with('-') {
            src_opt = Some(&args[idx]);
            break;
        }
        idx += 1;
    }

    let Some(src_path) = src_opt else {
        eprintln!("usage:");
        eprintln!("  veloxc <file.vx> [-o <out>] [--check] [--error-format=json]");
        eprintln!("  veloxc <file.vx> --py [-o <outdir>]");
        eprintln!("  veloxc --explain <CODE>");
        process::exit(1);
    };

    // --test mode
    if args.iter().any(|a| a == "--test") {
        match driver::run_tests(src_path) {
            Ok(true) => return,
            Ok(false) => process::exit(1),
            Err(e) => {
                report_cli_err(&e, json_errors);
                process::exit(1);
            }
        }
    }

    // --py mode
    if args.iter().any(|a| a == "--py") {
        let out_dir = find_after(&args, "-o").unwrap_or_else(|| ".".to_string());
        match driver::compile_py(src_path, &out_dir) {
            Ok(_) => {}
            Err(e) => {
                report_cli_err(&e, json_errors);
                process::exit(1);
            }
        }
        return;
    }

    if check_only {
        match driver::check_with_options(src_path, compile_opts) {
            Ok(_) => {
                if json_errors {
                    println!("{{\"status\":\"ok\"}}");
                } else {
                    println!("check passed: {}", src_path);
                }
            }
            Err(e) => {
                report_cli_err(&e, json_errors);
                process::exit(1);
            }
        }
        return;
    }

    let out = find_after(&args, "-o").unwrap_or_else(|| {
        if src_path.ends_with(".vx") {
            src_path.trim_end_matches(".vx").to_string()
        } else {
            "a.out".to_string()
        }
    });

    match driver::compile_with_options(src_path, &out, compile_opts) {
        Ok(_) => {
            if json_errors {
                println!("{}", serde_json::json!({ "status": "ok", "output": out }));
            } else {
                println!("built: {}", out);
            }
        }
        Err(e) => {
            report_cli_err(&e, json_errors);
            process::exit(1);
        }
    }
}

fn report_cli_err(err: &str, json_mode: bool) {
    if !json_mode {
        eprintln!("error: {}", err);
        return;
    }
    let mut file: Option<&str> = None;
    let mut line: Option<usize> = None;
    let mut col: Option<usize> = None;
    let mut rest = err;
    let parts: Vec<&str> = err.splitn(4, ':').collect();
    if parts.len() == 4 {
        if let (Ok(l), Ok(c)) = (
            parts[1].trim().parse::<usize>(),
            parts[2].trim().parse::<usize>(),
        ) {
            file = Some(parts[0]);
            line = Some(l);
            col = Some(c);
            rest = parts[3].trim();
        }
    }
    let (code, message) = if rest.len() >= 6
        && rest.starts_with('E')
        && rest[1..5].chars().all(|ch| ch.is_ascii_digit())
        && rest.as_bytes()[5] == b':'
    {
        (Some(&rest[..5]), rest[6..].trim())
    } else {
        (None, rest)
    };
    let hint = suggest_fix_hint(code, message);
    eprintln!(
        "{}",
        serde_json::json!({
            "status": "error",
            "code": code,
            "file": file,
            "line": line,
            "col": col,
            "message": message,
            "hint": hint,
        })
    );
}

fn suggest_fix_hint(code: Option<&str>, message: &str) -> Option<&'static str> {
    if message.contains("equality comparison") {
        return Some("For string comparison, use `str_eq(a, b)` instead of `==`.");
    }
    if message.contains("immutable variable") || message.contains("cannot modify") {
        return Some("Declare the binding with `let mut` (or `tensor mut` / `matrix mut`).");
    }
    if message.contains("non-exhaustive `match`") {
        return Some("Add the missing variant arm(s) or a fallback `_ => ...` arm.");
    }
    if message.contains("mixed `i64` and `f64`") {
        return Some("Convert explicitly using `x as f64` or `x as i64`.");
    }
    if message.contains("pure") || message.contains("sandbox") || message.contains("--safe-mode") {
        return Some("Move side-effecting I/O or foreign blocks outside `pure`/`sandbox`, or compile without `--safe-mode`.");
    }
    match code {
        Some("E0310") => Some("Ensure the divisor is non-zero before dividing or taking modulo."),
        Some("E0406") => Some("Cover all enum/Result/bool cases or add a wildcard `_` arm."),
        Some("E0504") => Some("Add the required `import std.<module>;` at the top of the file (see `veloxc --explain E0504`)."),
        _ => None,
    }
}

fn find_after(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn explain(code: &str) {
    let embedded = match code {
        "E0100" => Some(include_str!("../docs/errors/E0100.md")),
        "E0101" => Some(include_str!("../docs/errors/E0101.md")),
        "E0102" => Some(include_str!("../docs/errors/E0102.md")),
        "E0103" => Some(include_str!("../docs/errors/E0103.md")),
        "E0104" => Some(include_str!("../docs/errors/E0104.md")),
        "E0105" => Some(include_str!("../docs/errors/E0105.md")),
        "E0106" => Some(include_str!("../docs/errors/E0106.md")),
        "E0200" => Some(include_str!("../docs/errors/E0200.md")),
        "E0202" => Some(include_str!("../docs/errors/E0202.md")),
        "E0203" => Some(include_str!("../docs/errors/E0203.md")),
        "E0204" => Some(include_str!("../docs/errors/E0204.md")),
        "E0301" => Some(include_str!("../docs/errors/E0301.md")),
        "E0308" => Some(include_str!("../docs/errors/E0308.md")),
        "E0309" => Some(include_str!("../docs/errors/E0309.md")),
        "E0310" => Some(include_str!("../docs/errors/E0310.md")),
        "E0311" => Some(include_str!("../docs/errors/E0311.md")),
        "E0312" => Some(include_str!("../docs/errors/E0312.md")),
        "E0313" => Some(include_str!("../docs/errors/E0313.md")),
        "E0400" => Some(include_str!("../docs/errors/E0400.md")),
        "E0401" => Some(include_str!("../docs/errors/E0401.md")),
        "E0402" => Some(include_str!("../docs/errors/E0402.md")),
        "E0403" => Some(include_str!("../docs/errors/E0403.md")),
        "E0404" => Some(include_str!("../docs/errors/E0404.md")),
        "E0405" => Some(include_str!("../docs/errors/E0405.md")),
        "E0406" => Some(include_str!("../docs/errors/E0406.md")),
        "E0500" => Some(include_str!("../docs/errors/E0500.md")),
        "E0501" => Some(include_str!("../docs/errors/E0501.md")),
        "E0502" => Some(include_str!("../docs/errors/E0502.md")),
        "E0503" => Some(include_str!("../docs/errors/E0503.md")),
        "E0504" => Some(include_str!("../docs/errors/E0504.md")),
        "E0505" => Some(include_str!("../docs/errors/E0505.md")),
        "E0601" => Some(include_str!("../docs/errors/E0601.md")),
        "E0602" => Some(include_str!("../docs/errors/E0602.md")),
        "E0603" => Some(include_str!("../docs/errors/E0603.md")),
        "E0604" => Some(include_str!("../docs/errors/E0604.md")),
        "E0605" => Some(include_str!("../docs/errors/E0605.md")),
        "E0606" => Some(include_str!("../docs/errors/E0606.md")),
        _ => None,
    };
    if let Some(s) = embedded {
        print!("{}", s);
        return;
    }
    let path = format!("docs/errors/{}.md", code);
    match fs::read_to_string(&path) {
        Ok(s) => print!("{}", s),
        Err(_) => {
            eprintln!("unknown error code `{}`", code);
            if let Ok(entries) = fs::read_dir("docs/errors") {
                let mut names: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| {
                        let n = e.file_name().to_string_lossy().to_string();
                        n.strip_suffix(".md").map(|s| s.to_string())
                    })
                    .filter(|s| s != "README")
                    .collect();
                names.sort();
                if !names.is_empty() {
                    eprintln!("\navailable codes:");
                    for n in names {
                        eprintln!("  {}", n);
                    }
                }
            }
            process::exit(1);
        }
    }
}
