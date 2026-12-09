use std::env;
use std::fs;
use std::process;
use veloxc::driver;

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() >= 2 && (args[1] == "--help" || args[1] == "-h") {
        println!("Velox compiler {}", env!("CARGO_PKG_VERSION"));
        println!("\nUsage:");
        println!("  veloxc <file.vx> [-o <output>]");
        println!("  veloxc <file.vx> --py [-o <output-dir>]");
        println!("  veloxc pkg <init|add|list> ...");
        println!("  veloxc fmt <file.vx> [--check]");
        println!("  veloxc doc <file.vx> [-o <out.md>]");
        println!("  veloxc --explain <ERROR_CODE>");
        println!("  veloxc --version");
        return;
    }
    if args.len() >= 2 && args[1] == "--version" {
        println!("veloxc {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.len() >= 3 && args[1] == "--explain" {
        explain(&args[2]);
        return;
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

    let src_path = &args[1];

    // --py mode
    if args.iter().any(|a| a == "--py") {
        let out_dir = find_after(&args, "-o").unwrap_or_else(|| ".".to_string());
        match driver::compile_py(src_path, &out_dir) {
            Ok(_) => {}
            Err(e) => {
                eprintln!("error: {}", e);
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

    match driver::compile(src_path, &out) {
        Ok(_) => println!("built: {}", out),
        Err(e) => {
            eprintln!("error: {}", e);
            process::exit(1);
        }
    }
}

fn find_after(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn explain(code: &str) {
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
