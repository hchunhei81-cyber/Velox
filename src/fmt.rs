pub fn format_source(src: &str) -> String {
    let mut out = String::new();
    let mut indent: usize = 0;
    let mut in_foreign_depth: usize = 0;
    let mut in_block_comment = false;

    for raw_line in src.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();

        // Inside a foreign block (`python { ... }`, `sh { ... }`, `rust { ... }`, `java { ... }`),
        // preserve the author's relative indentation (critical for Python blocks).
        if in_foreign_depth > 0 {
            let delta = brace_delta_in_foreign(line);
            let next_depth = (in_foreign_depth as isize + delta).max(0) as usize;
            if next_depth == 0 {
                indent = indent.saturating_sub(1);
                if trimmed == "}" {
                    for _ in 0..indent {
                        out.push_str("    ");
                    }
                    out.push_str("}\n");
                } else {
                    out.push_str(line.trim_end());
                    out.push('\n');
                }
                in_foreign_depth = 0;
                continue;
            }
            if trimmed.is_empty() {
                out.push('\n');
            } else {
                out.push_str(line.trim_end());
                out.push('\n');
            }
            in_foreign_depth = next_depth;
            continue;
        }

        if trimmed.is_empty() {
            if !out.ends_with("\n\n") && !out.is_empty() {
                out.push('\n');
            }
            continue;
        }

        let leading_closes = trimmed.chars().take_while(|&c| c == '}').count();
        indent = indent.saturating_sub(leading_closes);

        for _ in 0..indent {
            out.push_str("    ");
        }
        out.push_str(trimmed);
        out.push('\n');

        let (opens, closes, enters_foreign) =
            scan_velox_line_braces(trimmed, &mut in_block_comment);
        let remaining_closes = closes.saturating_sub(leading_closes);
        indent = (indent + opens).saturating_sub(remaining_closes);
        if enters_foreign && opens > remaining_closes {
            in_foreign_depth = opens - remaining_closes;
        }
    }

    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn is_foreign_block_header(trimmed: &str) -> bool {
    let mut s = trimmed;
    if let Some(pos) = s.find('=') {
        let lhs = s[..pos].trim();
        if lhs.starts_with("let ") || lhs.starts_with("seal ") || is_simple_ident(lhs) {
            s = s[pos + 1..].trim_start();
        }
    }
    if let Some(rest) = s.strip_prefix("return") {
        if rest.starts_with(char::is_whitespace) {
            s = rest.trim_start();
        }
    }
    if let Some(rest) = s.strip_prefix("capture") {
        if rest.starts_with(char::is_whitespace) {
            s = rest.trim_start();
        }
    }
    for kw in [
        "python", "sh", "rust", "java", "js", "ts", "ruby", "lua", "r", "julia", "c", "cpp", "go",
    ] {
        if let Some(rest) = s.strip_prefix(kw) {
            let r = rest.trim_start();
            if r.starts_with('{')
                || ((r.starts_with('(') || r.starts_with("->") || r.starts_with("timeout"))
                    && trimmed.ends_with('{'))
            {
                return true;
            }
        }
    }
    false
}

fn is_simple_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
}

fn scan_velox_line_braces(trimmed: &str, in_block_comment: &mut bool) -> (usize, usize, bool) {
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut opens = 0usize;
    let mut closes = 0usize;
    let header_foreign = !*in_block_comment && is_foreign_block_header(trimmed);

    while i < bytes.len() {
        if *in_block_comment {
            if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            break;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            *in_block_comment = true;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if bytes[i] == b'{' {
            opens += 1;
        } else if bytes[i] == b'}' {
            closes += 1;
        }
        i += 1;
    }

    (opens, closes, header_foreign)
}

fn brace_delta_in_foreign(line: &str) -> isize {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut delta = 0isize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'#' || (i + 1 < bytes.len() && b == b'/' && bytes[i + 1] == b'/') {
            break;
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if b == b'{' {
            delta += 1;
        } else if b == b'}' {
            delta -= 1;
        }
        i += 1;
    }
    delta
}
