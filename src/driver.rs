fn add_python_link_flags(cmd: &mut Command) -> Result<(), String> {
    let includes = Command::new("python3-config")
        .arg("--includes")
        .output()
        .map_err(|e| format!("Python embedding requires `python3-config`: {}", e))?;
    if !includes.status.success() {
        return Err("python3-config --includes failed".into());
    }
    cmd.args(String::from_utf8_lossy(&includes.stdout).split_whitespace());

    let libdir = Command::new("python3")
        .args([
            "-c",
            "import sysconfig; print(sysconfig.get_config_var('LIBDIR') or '')",
        ])
        .output()
        .map_err(|e| format!("failed to query Python library directory: {}", e))?;
    if !libdir.status.success() {
        return Err("failed to query Python library directory".into());
    }

    let path = String::from_utf8_lossy(&libdir.stdout).trim().to_string();
    if path.is_empty() {
        return Err("Python LIBDIR is empty".into());
    }
    cmd.arg(format!("-L{}", path));
    cmd.arg(format!("-Wl,-rpath,{}", path));

    let ldflags = Command::new("python3-config")
        .args(["--ldflags", "--embed"])
        .output()
        .map_err(|e| format!("failed to query Python linker flags: {}", e))?;
    if !ldflags.status.success() {
        return Err("python3-config --ldflags --embed failed".into());
    }
    cmd.args(String::from_utf8_lossy(&ldflags.stdout).split_whitespace());

    Ok(())
}

use crate::ast::{
    EnumDef, FnDef, ImplDef, Program, StaticDef, StructDef, TestDef, TraitDef, TypeAliasDef, Vis,
};
use crate::ffi::{self, FfiFn};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn format_loc_err(file: &str, src: &str, span: Option<crate::lexer::Span>, msg: &str) -> String {
    if let Some(sp) = span {
        let mut off = sp.start.min(src.len());
        while !src.is_char_boundary(off) {
            off -= 1;
        }
        let prefix = &src[..off];
        let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
        let col = prefix
            .rsplit('\n')
            .next()
            .map(|l| l.chars().count() + 1)
            .unwrap_or(1);
        format!("{}:{}:{}: {}", file, line, col, msg)
    } else {
        format!("{}: {}", file, msg)
    }
}

fn mask_imports_preserving_offsets(raw: &str) -> String {
    let mut masked = raw.as_bytes().to_vec();
    let mut offset = 0usize;
    for line in raw.split_inclusive('\n') {
        if line.trim_start().starts_with("import \"") {
            for byte in &mut masked[offset..offset + line.len()] {
                if *byte != b'\n' && *byte != b'\r' {
                    *byte = b' ';
                }
            }
        }
        offset += line.len();
    }
    String::from_utf8(masked).unwrap_or_else(|_| strip_imports(raw))
}

// Merge declarations from multiple headers before type checking and codegen.
// Identical declarations share one C symbol; incompatible ABI declarations fail.
fn merge_extern_fn(functions: &mut Vec<FnDef>, candidate: FnDef) -> Result<(), String> {
    if let Some(existing) = functions.iter().find(|f| f.name == candidate.name) {
        let same_params = existing.params.len() == candidate.params.len()
            && existing
                .params
                .iter()
                .zip(&candidate.params)
                .all(|((_, a), (_, b))| a == b);
        let same_signature = same_params && existing.ret == candidate.ret;

        if same_signature {
            return Ok(());
        }

        return Err(format!(
            "E0203: conflicting declarations for extern function `{}` in `{}` and `{}`",
            candidate.name, existing.origin, candidate.origin
        ));
    }

    functions.push(candidate);
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct CompileOptions {
    pub policy: crate::types::SafetyPolicy,
    pub sanitize: bool,
    pub debug_info: bool,
    pub protect: bool,
    pub keep_c: bool,
}

pub fn check_and_lower_ir(src_path: &str) -> Result<crate::ir::IrProgram, String> {
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let (vx_files, h_files) = collect_files(Path::new(src_path), &mut visited, &mut active)?;
    let (mut prog, _) = check_and_emit_c_mode(
        &vx_files,
        &h_files,
        false,
        crate::types::SafetyPolicy::default(),
    )?;
    let entry_origin = vx_files
        .last()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    prog.fns
        .retain(|f| f.name != "main" || f.origin == entry_origin);
    crate::ir::lower_program(&prog)
}

pub fn check(src_path: &str) -> Result<(), String> {
    check_with_options(src_path, CompileOptions::default())
}

pub fn check_with_options(src_path: &str, opts: CompileOptions) -> Result<(), String> {
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let (vx_files, h_files) = collect_files(Path::new(src_path), &mut visited, &mut active)?;
    check_and_emit_c_mode(&vx_files, &h_files, false, opts.policy).map(|_| ())
}

pub fn compile(src_path: &str, out: &str) -> Result<(), String> {
    compile_with_options(src_path, out, CompileOptions::default())
}

pub fn compile_with_options(src_path: &str, out: &str, opts: CompileOptions) -> Result<(), String> {
    let output_path = Path::new(out);

    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let (vx_files, h_files) = collect_files(Path::new(src_path), &mut visited, &mut active)?;

    // Never allow the executable output to overwrite a source or header file.
    if let Ok(output_canonical) = output_path.canonicalize() {
        for input in vx_files.iter().chain(h_files.iter()) {
            if input.canonicalize().ok().as_ref() == Some(&output_canonical) {
                return Err(format!(
                    "E0204: output path `{}` conflicts with an input file",
                    out
                ));
            }
        }
    }

    // Remove stale output only after verifying it cannot overwrite an input.
    if output_path.exists() {
        fs::remove_file(output_path)
            .map_err(|e| format!("failed to remove previous output `{}`: {}", out, e))?;
    }

    let (prog, c) =
        check_and_emit_c_mode_opts(&vx_files, &h_files, false, opts.policy, opts.protect)?;

    // 5. Generate C source and compile it
    let cfile = format!("{}.c", out);
    fs::write(&cfile, &c).map_err(|e| format!("cannot write {}: {}", cfile, e))?;

    let openmp = has_openmp();
    let mut cmd = Command::new("clang");
    if opts.protect {
        cmd.args(["-O3", "-fvisibility=hidden", "-fno-ident"]);
        #[cfg(target_os = "linux")]
        cmd.arg("-fno-asynchronous-unwind-tables");
    } else if opts.debug_info && !opts.sanitize {
        cmd.args(["-O0", "-g"]);
    } else {
        cmd.arg("-O2");
    }
    if opts.sanitize {
        cmd.args([
            "-g",
            "-fsanitize=address,undefined",
            "-fno-omit-frame-pointer",
        ]);
    }
    if !prog.python_imports.is_empty() {
        add_python_link_flags(&mut cmd)?;
    }
    if openmp {
        cmd.arg("-fopenmp");
    } else {
        cmd.arg("-Wno-unknown-pragmas");
    }
    for h in &h_files {
        if h.file_name().is_some() {
            if let Some(lib) = ffi::lib_for_header(h) {
                cmd.arg(format!("-l{}", lib));
            }
        }
    }
    cmd.arg("-lpthread");
    cmd.arg("-lm");
    cmd.args(["-o", out, &cfile]);
    let status = cmd
        .status()
        .map_err(|e| format!("failed to start clang: {}", e))?;
    if !status.success() {
        return Err(format!("clang compilation failed: {}", cfile));
    }
    if opts.protect {
        let mut strip_cmd = Command::new("strip");
        #[cfg(target_os = "macos")]
        strip_cmd.arg("-x");
        #[cfg(not(target_os = "macos"))]
        strip_cmd.arg("--strip-unneeded");
        let _ = strip_cmd.arg(out).status();
        if !opts.keep_c {
            let _ = fs::remove_file(&cfile);
        }
    }
    Ok(())
}

pub fn symbols_json(src_path: &str) -> Result<String, String> {
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let (vx_files, h_files) = collect_files(Path::new(src_path), &mut visited, &mut active)?;

    let mut files_meta = Vec::new();
    let mut fn_list = Vec::new();
    let mut struct_list = Vec::new();
    let mut enum_list = Vec::new();
    let mut static_list = Vec::new();

    for f in &vx_files {
        let raw = fs::read_to_string(f)
            .map_err(|e| format!("E0200: cannot read `{}`: {}", f.display(), e))?;
        let masked = mask_imports_preserving_offsets(&raw);
        let origin = f.to_string_lossy().to_string();
        let toks = crate::lexer::Lexer::new(&masked)
            .tokenize_spanned()
            .map_err(|e| format_loc_err(&origin, &raw, Some(e.span), &e.message))?;
        let prog = crate::parser::Parser::new_spanned(toks)
            .program_with_span()
            .map_err(|(m, sp)| format_loc_err(&origin, &raw, Some(sp), &m))?;
        files_meta.push(origin.clone());
        for fd in &prog.fns {
            fn_list.push(serde_json::json!({
                "name": fd.name,
                "file": origin,
                "pure": fd.is_pure,
                "cached": fd.cached,
                "params": fd.params.iter().map(|(n, t)| format!("{}: {:?}", n, t)).collect::<Vec<_>>(),
                "ret": format!("{:?}", fd.ret),
                "requires_count": fd.requires.len(),
                "ensures_count": fd.ensures.len(),
            }));
        }
        for sd in &prog.structs {
            struct_list.push(serde_json::json!({
                "name": sd.name,
                "file": origin,
                "fields": sd.fields.iter().map(|(n, t)| format!("{}: {:?}", n, t)).collect::<Vec<_>>(),
            }));
        }
        for en in &prog.enums {
            enum_list.push(serde_json::json!({
                "name": en.name,
                "file": origin,
                "variants": en.variants.iter().map(|v| v.name.clone()).collect::<Vec<_>>(),
            }));
        }
        for st in &prog.statics {
            static_list.push(serde_json::json!({
                "name": st.name,
                "file": origin,
                "mutable": st.mut_,
            }));
        }
    }

    let payload = serde_json::json!({
        "entry": src_path,
        "files": files_meta,
        "headers": h_files.iter().map(|h| h.to_string_lossy().to_string()).collect::<Vec<_>>(),
        "functions": fn_list,
        "structs": struct_list,
        "enums": enum_list,
        "statics": static_list,
    });
    serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("failed to serialize symbols: {}", e))
}

pub fn compile_tests(src_path: &str, out: &str) -> Result<(), String> {
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let (vx_files, h_files) = collect_files(Path::new(src_path), &mut visited, &mut active)?;

    let (prog, c) = check_and_emit_c_mode(
        &vx_files,
        &h_files,
        true,
        crate::types::SafetyPolicy::default(),
    )?;
    let cfile = format!("{}.c", out);
    fs::write(&cfile, &c).map_err(|e| format!("cannot write {}: {}", cfile, e))?;

    let openmp = has_openmp();
    let mut cmd = Command::new("clang");
    cmd.arg("-O2");
    if !prog.python_imports.is_empty() {
        add_python_link_flags(&mut cmd)?;
    }
    if openmp {
        cmd.arg("-fopenmp");
    } else {
        cmd.arg("-Wno-unknown-pragmas");
    }
    for h in &h_files {
        if h.file_name().is_some() {
            if let Some(lib) = ffi::lib_for_header(h) {
                cmd.arg(format!("-l{}", lib));
            }
        }
    }
    cmd.arg("-lpthread");
    cmd.arg("-lm");
    cmd.args(["-o", out, &cfile]);
    let status = cmd
        .status()
        .map_err(|e| format!("failed to start clang: {}", e))?;
    if !status.success() {
        return Err(format!("clang compilation failed: {}", cfile));
    }
    Ok(())
}

pub fn run_tests(src_path: &str) -> Result<bool, String> {
    let tmp_bin = std::env::temp_dir().join(format!(
        "velox_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let out = tmp_bin.to_string_lossy().to_string();
    compile_tests(src_path, &out)?;
    let status = Command::new(&out)
        .status()
        .map_err(|e| format!("failed to run test binary `{}`: {}", out, e))?;
    let _ = fs::remove_file(&out);
    let _ = fs::remove_file(format!("{}.c", out));
    Ok(status.success())
}

fn check_and_emit_c(
    vx_files: &[PathBuf],
    h_files: &[PathBuf],
) -> Result<(Program, String), String> {
    check_and_emit_c_mode(
        vx_files,
        h_files,
        false,
        crate::types::SafetyPolicy::default(),
    )
}

fn check_and_emit_c_mode(
    vx_files: &[PathBuf],
    h_files: &[PathBuf],
    test_mode: bool,
    policy: crate::types::SafetyPolicy,
) -> Result<(Program, String), String> {
    check_and_emit_c_mode_opts(vx_files, h_files, test_mode, policy, false)
}

fn check_and_emit_c_mode_opts(
    vx_files: &[PathBuf],
    h_files: &[PathBuf],
    test_mode: bool,
    policy: crate::types::SafetyPolicy,
    protect: bool,
) -> Result<(Program, String), String> {
    let mut vx_fns = Vec::new();
    let mut vx_structs: Vec<StructDef> = Vec::new();
    let mut vx_type_aliases: Vec<TypeAliasDef> = Vec::new();
    let mut vx_traits: Vec<TraitDef> = Vec::new();
    let mut vx_impls: Vec<ImplDef> = Vec::new();
    let mut vx_enums: Vec<EnumDef> = Vec::new();
    let mut vx_statics: Vec<StaticDef> = Vec::new();
    let mut vx_tests: Vec<TestDef> = Vec::new();
    let mut python_imports = Vec::new();
    let mut std_imports = Vec::new();
    let mut file_sources: HashMap<String, String> = HashMap::new();
    let mut main_src: Option<(String, String)> = None;
    for f in vx_files {
        let raw = fs::read_to_string(f)
            .map_err(|e| format!("E0200: cannot read `{}`: {}", f.display(), e))?;
        let masked = mask_imports_preserving_offsets(&raw);
        let origin = f.to_string_lossy().to_string();
        file_sources.insert(origin.clone(), raw.clone());
        main_src = Some((origin.clone(), raw.clone()));
        let toks = crate::lexer::Lexer::new(&masked)
            .tokenize_spanned()
            .map_err(|e| format_loc_err(&origin, &raw, Some(e.span), &e.message))?;
        let mut prog = crate::parser::Parser::new_spanned(toks)
            .program_with_span()
            .map_err(|(m, sp)| format_loc_err(&origin, &raw, Some(sp), &m))?;
        for fd in &mut prog.fns {
            fd.origin = origin.clone();
            fd.is_extern = false;
        }
        for sd in &mut prog.structs {
            sd.origin = origin.clone();
        }
        for ta in &mut prog.type_aliases {
            ta.origin = origin.clone();
        }
        for tr in &mut prog.traits {
            tr.origin = origin.clone();
        }
        for im in &mut prog.impls {
            im.origin = origin.clone();
            for m in &mut im.methods {
                m.origin = origin.clone();
                m.is_extern = false;
            }
        }
        for en in &mut prog.enums {
            en.origin = origin.clone();
        }
        for st in &mut prog.statics {
            st.origin = origin.clone();
        }
        for t in &mut prog.tests {
            t.origin = origin.clone();
        }
        python_imports.extend(prog.python_imports);
        for m in prog.std_imports {
            if !std_imports.contains(&m) {
                std_imports.push(m);
            }
        }
        vx_fns.extend(prog.fns);
        vx_structs.extend(prog.structs);
        vx_type_aliases.extend(prog.type_aliases);
        vx_traits.extend(prog.traits);
        vx_impls.extend(prog.impls);
        vx_enums.extend(prog.enums);
        vx_statics.extend(prog.statics);
        vx_tests.extend(prog.tests);
    }

    // 2. Extract FFI functions from .h headers
    let mut extern_fns: Vec<FnDef> = Vec::new();
    for h in h_files {
        let raw = ffi::extract_functions(h)?;
        for f in raw {
            merge_extern_fn(
                &mut extern_fns,
                FnDef {
                    name: f.name,
                    vis: Vis::Export,
                    origin: h.to_string_lossy().to_string(),
                    is_extern: true,
                    cached: false,
                    memo_disk: false,
                    is_pure: false,
                    requires: Vec::new(),
                    ensures: Vec::new(),
                    type_params: Vec::new(),
                    params: f
                        .params
                        .iter()
                        .enumerate()
                        .map(|(i, t)| (format!("a{}", i), t.clone()))
                        .collect(),
                    default_params: vec![None; f.params.len()],
                    ret: f.ret,
                    body: Vec::new(),
                },
            )?;
        }
    }

    // 3. Perform type checking
    let mut prog = Program {
        fns: vx_fns,
        structs: vx_structs,
        type_aliases: vx_type_aliases,
        traits: vx_traits,
        impls: vx_impls,
        enums: vx_enums,
        statics: vx_statics,
        tests: vx_tests,
        python_imports,
        std_imports,
    };
    let foreign_inherit_env = policy.foreign_inherit_env;
    let mut checker = crate::types::Checker::new().with_policy(policy);
    for f in &extern_fns {
        checker.register_extern(
            &f.name,
            f.params.iter().map(|(_, t)| t.clone()).collect(),
            f.ret.clone(),
        )?;
    }
    if let Err(msg) = checker.check_program(&mut prog) {
        if let Some(err_origin) = checker.last_error_origin() {
            if let Some(fsrc) = file_sources.get(&err_origin) {
                return Err(format_loc_err(
                    &err_origin,
                    fsrc,
                    checker.last_error_span(),
                    &msg,
                ));
            }
        }
        if let Some((ref fname, ref fsrc)) = main_src {
            return Err(format_loc_err(fname, fsrc, checker.last_error_span(), &msg));
        }
        return Err(msg);
    }

    // 4. Merge extern and user functions for code generation
    let mut all = extern_fns;
    all.extend(prog.fns);
    let prog = Program {
        fns: all,
        structs: prog.structs,
        type_aliases: prog.type_aliases,
        traits: prog.traits,
        impls: prog.impls,
        enums: prog.enums,
        statics: prog.statics,
        tests: prog.tests,
        python_imports: prog.python_imports,
        std_imports: prog.std_imports,
    };
    let c = if test_mode {
        crate::codegen::c::CEmitter::new()
            .with_foreign_inherit_env(foreign_inherit_env)
            .with_protect(protect)
            .emit_tests(&prog)?
    } else {
        crate::codegen::c::CEmitter::new()
            .with_foreign_inherit_env(foreign_inherit_env)
            .with_protect(protect)
            .emit(&prog)?
    };
    Ok((prog, c))
}

/// --py mode: generate _<stem>.<dylib|so> and <stem>.py
pub fn compile_py(src_path: &str, out_dir: &str) -> Result<(), String> {
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let (vx_files, h_files) = collect_files(Path::new(src_path), &mut visited, &mut active)?;

    let (prog, c) = check_and_emit_c(&vx_files, &h_files)?;
    if !prog.python_imports.is_empty() {
        return Err("E0503: Python imports are not supported in `--py` mode yet".into());
    }

    let mut exports: Vec<FfiFn> = Vec::new();
    for fd in &prog.fns {
        if !fd.is_extern && fd.vis == Vis::Export {
            if fd.params.iter().any(|(_, t)| {
                !matches!(
                    t,
                    crate::ast::Ty::I64
                        | crate::ast::Ty::F64
                        | crate::ast::Ty::Bool
                        | crate::ast::Ty::Str
                        | crate::ast::Ty::List(_)
                )
            }) || !matches!(
                &fd.ret,
                crate::ast::Ty::Void
                    | crate::ast::Ty::I64
                    | crate::ast::Ty::F64
                    | crate::ast::Ty::Bool
                    | crate::ast::Ty::Str
                    | crate::ast::Ty::List(_)
            ) {
                return Err(format!(
                    "E0501: --py does not yet support exporting functions that use struct/composite ABI `{}`",
                    fd.name
                ));
            }
            exports.push(FfiFn {
                name: fd.name.clone(),
                params: fd.params.iter().map(|(_, t)| t.clone()).collect(),
                ret: fd.ret.clone(),
            });
        }
    }

    if exports.is_empty() {
        return Err("E0500: --py mode requires at least one `export fn`".into());
    }

    let stem = Path::new(src_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "invalid filename".to_string())?;
    let ext = if cfg!(target_os = "macos") {
        "dylib"
    } else if cfg!(target_os = "windows") {
        "dll"
    } else {
        "so"
    };
    let libname = format!("_{}.{}", stem, ext);
    let cfile_path = Path::new(out_dir).join(format!("{}.c", stem));
    let libpath = Path::new(out_dir).join(&libname);
    let pypath = Path::new(out_dir).join(format!("{}.py", stem));

    fs::write(&cfile_path, &c).map_err(|e| format!("failed to write C source file: {}", e))?;

    let mut cmd = Command::new("clang");
    cmd.args(["-O2", "-shared", "-fPIC"]);
    if has_openmp() {
        cmd.arg("-fopenmp");
    } else {
        cmd.arg("-Wno-unknown-pragmas");
    }
    for h in &h_files {
        if h.file_name().is_some() {
            if let Some(lib) = ffi::lib_for_header(h) {
                cmd.arg(format!("-l{}", lib));
            }
        }
    }
    cmd.arg("-lpthread")
        .arg("-lm")
        .arg("-o")
        .arg(&libpath)
        .arg(&cfile_path);
    let status = cmd
        .status()
        .map_err(|e| format!("clang compilation failed: {}", e))?;
    if !status.success() {
        return Err("clang shared-library compilation failed".into());
    }

    let py = crate::python::generate_wrapper(&libname, &exports);
    fs::write(&pypath, py).map_err(|e| format!("failed to write Python wrapper: {}", e))?;
    Ok(())
}

fn strip_imports(src: &str) -> String {
    src.lines()
        .filter(|l| !l.trim_start().starts_with("import \""))
        .map(|l| format!("{}\n", l))
        .collect()
}

/// Collect .vx source files and .h headers using depth-first traversal (dependencies first).
fn collect_files(
    path: &Path,
    visited: &mut HashSet<PathBuf>,
    active: &mut HashSet<PathBuf>,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let canonical = path
        .canonicalize()
        .map_err(|e| format!("E0200: cannot find `{}`: {}", path.display(), e))?;

    if active.contains(&canonical) {
        return Err(format!(
            "E0203: circular dependency detected `{}`",
            canonical.display()
        ));
    }

    if visited.contains(&canonical) {
        return Ok((Vec::new(), Vec::new()));
    }

    active.insert(canonical.clone());
    let dir = canonical.parent().unwrap_or_else(|| Path::new("."));
    let src = fs::read_to_string(&canonical)
        .map_err(|e| format!("E0200: cannot read `{}`: {}", path.display(), e))?;

    let mut vx = Vec::new();
    let mut h = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("import \"") {
            let dep = match rest.find('"') {
                Some(i) => &rest[..i],
                None => return Err(format!("malformed import directive: {}", line)),
            };
            let dep_path = dir.join(dep);
            if dep.ends_with(".h") {
                let dc = match dep_path.canonicalize() {
                    Ok(path) => path,
                    Err(_) if ffi::is_system_header(dep) => PathBuf::from(dep),
                    Err(e) => {
                        return Err(format!(
                            "E0200: cannot find header file `{}`: {}",
                            dep_path.display(),
                            e
                        ));
                    }
                };
                if visited.insert(dc.clone()) {
                    h.push(dc);
                }
            } else {
                let (dv, dh) = collect_files(&dep_path, visited, active)?;
                vx.extend(dv);
                h.extend(dh);
            }
        }
    }
    active.remove(&canonical);
    visited.insert(canonical.clone());
    vx.push(canonical);
    Ok((vx, h))
}

fn has_openmp() -> bool {
    if std::env::var_os("VELOX_DISABLE_OPENMP").is_some() {
        return false;
    }
    let stem = format!("_velox_omp_test_{}", std::process::id());
    let test = std::env::temp_dir().join(format!("{}.c", stem));
    let binary = std::env::temp_dir().join(&stem);

    if fs::write(&test, "int main(){return 0;}").is_err() {
        return false;
    }

    let ok = Command::new("clang")
        .arg("-fopenmp")
        .arg("-o")
        .arg(&binary)
        .arg(&test)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);

    let _ = fs::remove_file(&test);
    let _ = fs::remove_file(&binary);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Ty;

    fn declaration(origin: &str, params: Vec<Ty>, ret: Ty) -> FnDef {
        FnDef {
            name: "shared_api".into(),
            vis: Vis::Export,
            origin: origin.into(),
            is_extern: true,
            cached: false,
            memo_disk: false,
            is_pure: false,
            requires: Vec::new(),
            ensures: Vec::new(),
            type_params: Vec::new(),
            params: params
                .iter()
                .enumerate()
                .map(|(i, ty)| (format!("a{i}"), ty.clone()))
                .collect(),
            default_params: vec![None; params.len()],
            ret,
            body: Vec::new(),
        }
    }

    #[test]
    fn identical_extern_declarations_across_headers_are_merged() {
        let mut functions = Vec::new();

        merge_extern_fn(
            &mut functions,
            declaration("first.h", vec![Ty::I64, Ty::Str], Ty::I64),
        )
        .unwrap();
        merge_extern_fn(
            &mut functions,
            declaration("second.h", vec![Ty::I64, Ty::Str], Ty::I64),
        )
        .unwrap();

        assert_eq!(functions.len(), 1);
        assert_eq!(functions[0].origin, "first.h");
    }

    #[test]
    fn conflicting_extern_declarations_across_headers_are_rejected() {
        let mut functions = Vec::new();

        merge_extern_fn(
            &mut functions,
            declaration("first.h", vec![Ty::I64], Ty::I64),
        )
        .unwrap();

        let error = merge_extern_fn(
            &mut functions,
            declaration("second.h", vec![Ty::F64], Ty::I64),
        )
        .unwrap_err();

        assert!(error.contains("E0203"));
        assert!(error.contains("shared_api"));
        assert!(error.contains("first.h"));
        assert!(error.contains("second.h"));
        assert_eq!(functions.len(), 1);
    }
}

#[cfg(test)]
mod dependency_regression_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn test_dir() -> PathBuf {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);

        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("velox-deps-test-{}-{}", std::process::id(), id));

            match fs::create_dir(&dir) {
                Ok(()) => return dir,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("failed to create test directory: {}", error),
            }
        }
    }

    #[test]
    fn duplicate_dependencies_are_collected_once() {
        let dir = test_dir();
        let math = dir.join("math.vx");
        let main = dir.join("main.vx");

        fs::write(
            &math,
            "pub fn add(a: i64, b: i64) -> i64 { return a + b; }\n",
        )
        .unwrap();
        fs::write(
            &main,
            "import \"math.vx\";\nimport \"math.vx\";\nfn main() {}\n",
        )
        .unwrap();

        let (files, _) = collect_files(&main, &mut HashSet::new(), &mut HashSet::new()).unwrap();

        assert_eq!(files.len(), 2);
        assert_eq!(files[0], math.canonicalize().unwrap());
        assert_eq!(files[1], main.canonicalize().unwrap());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn circular_dependencies_return_e0203() {
        let dir = test_dir();
        let a = dir.join("a.vx");
        let b = dir.join("b.vx");

        fs::write(&a, "import \"b.vx\";\nfn main() {}\n").unwrap();
        fs::write(&b, "import \"a.vx\";\n").unwrap();

        let result = collect_files(&a, &mut HashSet::new(), &mut HashSet::new());

        let error = result.unwrap_err();
        assert!(error.contains("E0203"), "unexpected error: {}", error);

        fs::remove_dir_all(dir).unwrap();
    }
}
