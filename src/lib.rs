pub mod ast;
pub mod codegen {
    pub mod c;
    #[cfg(feature = "native")]
    pub mod cranelift;
}
pub mod docgen;
pub mod driver;
pub mod ffi;
pub mod fmt;
pub mod ir;
pub mod lexer;
pub mod parser;
pub mod pkg;
pub mod python;
pub mod types;
pub mod vm;

use lexer::Span;

/// Severity of a compiler diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

/// A compiler diagnostic suitable for IDE and command-line consumers.
///
/// `line` and `column` are 1-based when source positions are available.
/// Columns count Unicode scalar values; `start` and `end` are UTF-8 byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisDiagnostic {
    pub code: Option<String>,
    pub message: String,
    pub severity: DiagnosticSeverity,
    pub line: Option<u32>,
    pub column: Option<u32>,
    /// UTF-8 byte offsets in the original source.
    pub start: Option<usize>,
    pub end: Option<usize>,
}

impl AnalysisDiagnostic {
    fn from_message(message: impl Into<String>) -> Self {
        let message = message.into();
        let code = message
            .split_once(':')
            .map(|(prefix, _)| prefix.trim())
            .filter(|prefix| {
                prefix.len() >= 2
                    && prefix.starts_with('E')
                    && prefix[1..].chars().all(|c| c.is_ascii_digit())
            })
            .map(str::to_string);

        Self {
            code,
            message,
            severity: DiagnosticSeverity::Error,
            line: None,
            column: None,
            start: None,
            end: None,
        }
    }

    fn at_span(message: impl Into<String>, span: Span) -> Self {
        let mut diagnostic = Self::from_message(message);
        diagnostic.start = Some(span.start);
        diagnostic.end = Some(span.end);
        diagnostic
    }

    fn at_source_span(message: impl Into<String>, span: Span, source: &str) -> Self {
        let mut diagnostic = Self::at_span(message, span);
        let mut offset = span.start.min(source.len());

        while !source.is_char_boundary(offset) {
            offset -= 1;
        }

        let prefix = &source[..offset];

        diagnostic.line = Some(prefix.bytes().filter(|byte| *byte == b'\n').count() as u32 + 1);

        let column = prefix.rsplit('\n').next().unwrap_or("");
        diagnostic.column = Some(column.chars().count() as u32 + 1);

        diagnostic
    }
}

fn origin_to_file_path(origin: &str) -> Option<std::path::PathBuf> {
    let raw = origin.strip_prefix("file://").unwrap_or(origin);
    let path = std::path::PathBuf::from(raw);
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

fn mask_local_imports(source: &str) -> String {
    let mut masked = source.as_bytes().to_vec();
    let mut offset = 0usize;
    for line in source.split_inclusive('\n') {
        let content = line.trim_start();
        if content.starts_with("import \"") {
            for byte in &mut masked[offset..offset + line.len()] {
                if *byte != b'\n' && *byte != b'\r' {
                    *byte = b' ';
                }
            }
        }
        offset += line.len();
    }
    String::from_utf8(masked).expect("space masking preserves valid UTF-8")
}

fn extract_local_vx_imports(source: &str) -> Vec<String> {
    let mut imports = Vec::new();
    for line in source.lines() {
        let content = line.trim_start();
        if let Some(rest) = content.strip_prefix("import \"") {
            if let Some(end) = rest.find('"') {
                let target = &rest[..end];
                if target.ends_with(".vx") {
                    imports.push(target.to_string());
                }
            }
        }
    }
    imports
}

type CachedImportEntry = (Option<std::time::SystemTime>, String, Option<ast::Program>);

fn import_parse_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, CachedImportEntry>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, CachedImportEntry>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn load_imported_vx_decls(
    base_dir: &std::path::Path,
    source: &str,
    visited: &mut std::collections::HashSet<std::path::PathBuf>,
    out: &mut ast::Program,
) {
    for rel in extract_local_vx_imports(source) {
        let candidate = base_dir.join(&rel);
        let canonical = std::fs::canonicalize(&candidate).unwrap_or(candidate);
        if !visited.insert(canonical.clone()) {
            continue;
        }
        let mtime = std::fs::metadata(&canonical)
            .ok()
            .and_then(|m| m.modified().ok());
        let cached = import_parse_cache().lock().ok().and_then(|map| {
            map.get(&canonical).and_then(|(c_mtime, c_src, c_prog)| {
                if *c_mtime == mtime && mtime.is_some() {
                    Some((c_src.clone(), c_prog.clone()))
                } else {
                    None
                }
            })
        });
        let (imp_src, imp_prog_opt) = if let Some(hit) = cached {
            hit
        } else {
            let Ok(src) = std::fs::read_to_string(&canonical) else {
                continue;
            };
            let masked = mask_local_imports(&src);
            let parsed = lexer::Lexer::new(&masked)
                .tokenize_spanned()
                .ok()
                .and_then(|tokens| parser::Parser::new_spanned(tokens).program_with_span().ok());
            if let Ok(mut map) = import_parse_cache().lock() {
                map.insert(canonical.clone(), (mtime, src.clone(), parsed.clone()));
            }
            (src, parsed)
        };
        if let Some(imp_dir) = canonical.parent() {
            load_imported_vx_decls(imp_dir, &imp_src, visited, out);
        }
        let Some(mut imp_prog) = imp_prog_opt else {
            continue;
        };
        let imp_origin = canonical.to_string_lossy().to_string();
        for f in &mut imp_prog.fns {
            if f.name == "main" {
                continue;
            }
            f.origin = imp_origin.clone();
            f.is_extern = false;
            out.fns.push(f.clone());
        }
        for s in &mut imp_prog.structs {
            s.origin = imp_origin.clone();
            out.structs.push(s.clone());
        }
        for a in &mut imp_prog.type_aliases {
            a.origin = imp_origin.clone();
            out.type_aliases.push(a.clone());
        }
        for tr in &mut imp_prog.traits {
            tr.origin = imp_origin.clone();
            out.traits.push(tr.clone());
        }
        for im in &mut imp_prog.impls {
            im.origin = imp_origin.clone();
            for m in &mut im.methods {
                m.origin = imp_origin.clone();
                m.is_extern = false;
            }
            out.impls.push(im.clone());
        }
        for en in &mut imp_prog.enums {
            en.origin = imp_origin.clone();
            out.enums.push(en.clone());
        }
        for st in &mut imp_prog.statics {
            st.origin = imp_origin.clone();
            out.statics.push(st.clone());
        }
        for si in imp_prog.std_imports {
            if !out.std_imports.contains(&si) {
                out.std_imports.push(si);
            }
        }
        for pi in imp_prog.python_imports {
            if !out.python_imports.contains(&pi) {
                out.python_imports.push(pi);
            }
        }
    }
}

/// Analyze one Velox source file without generating C or invoking Clang.
///
/// This API runs the same lexer, parser and type checker used by `veloxc`.
/// When `origin` points to an existing local `.vx` file (or `file://` URI),
/// local `import "...vx";` declarations are loaded recursively so cross-file
/// symbols resolve cleanly in `velox-lsp`.
pub fn analyze_source(source: &str, origin: &str) -> Result<(), AnalysisDiagnostic> {
    let masked = mask_local_imports(source);

    let tokens = lexer::Lexer::new(&masked)
        .tokenize_spanned()
        .map_err(|error| AnalysisDiagnostic::at_source_span(error.message, error.span, source))?;

    let mut program = parser::Parser::new_spanned(tokens)
        .program_with_span()
        .map_err(|(message, span)| AnalysisDiagnostic::at_source_span(message, span, source))?;

    for function in &mut program.fns {
        function.origin = origin.to_string();
        function.is_extern = false;
    }

    for structure in &mut program.structs {
        structure.origin = origin.to_string();
    }
    for alias in &mut program.type_aliases {
        alias.origin = origin.to_string();
    }
    for tr in &mut program.traits {
        tr.origin = origin.to_string();
    }
    for im in &mut program.impls {
        im.origin = origin.to_string();
        for m in &mut im.methods {
            m.origin = origin.to_string();
            m.is_extern = false;
        }
    }
    for en in &mut program.enums {
        en.origin = origin.to_string();
    }
    for st in &mut program.statics {
        st.origin = origin.to_string();
    }
    for t in &mut program.tests {
        t.origin = origin.to_string();
    }

    if let Some(file_path) = origin_to_file_path(origin) {
        if let Some(base_dir) = file_path.parent() {
            let mut visited = std::collections::HashSet::new();
            if let Ok(canon) = std::fs::canonicalize(&file_path) {
                visited.insert(canon);
            } else {
                visited.insert(file_path.clone());
            }
            load_imported_vx_decls(base_dir, source, &mut visited, &mut program);
        }
    }

    let mut checker = types::Checker::new();
    if let Err(message) = checker.check(&program) {
        let checker_origin = checker.last_error_origin();
        let same_origin = checker_origin.as_deref().is_none_or(|err_o| {
            err_o == origin
                || origin_to_file_path(origin).is_some_and(|fp| {
                    let canon = std::fs::canonicalize(&fp).unwrap_or(fp);
                    canon.to_string_lossy() == err_o
                })
        });
        return Err(match checker.last_error_span() {
            Some(span) if same_origin => AnalysisDiagnostic::at_source_span(message, span, source),
            _ => {
                let mut msg = message;
                if let Some(err_o) = checker_origin.filter(|_| !same_origin) {
                    msg = format!("{} (in `{}`)", msg, err_o);
                }
                AnalysisDiagnostic::from_message(msg)
            }
        });
    }

    Ok(())
}
