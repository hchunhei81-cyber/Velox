pub fn format_source(src: &str) -> String {
    let mut out = String::new();
    let mut indent: usize = 0;

    for raw_line in src.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !out.ends_with("\n\n") && !out.is_empty() {
                out.push('\n');
            }
            continue;
        }

        if trimmed.starts_with('}') && indent > 0 {
            indent -= 1;
        }

        for _ in 0..indent {
            out.push_str("    ");
        }
        out.push_str(trimmed);
        out.push('\n');

        if trimmed.ends_with('{') && !trimmed.starts_with("//") {
            indent += 1;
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
