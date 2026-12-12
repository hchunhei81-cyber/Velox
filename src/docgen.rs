use crate::ast::{Program, Ty};
use crate::lexer;
use crate::parser;

fn ty_name(t: &Ty) -> String {
    match t {
        Ty::I64 => "i64".into(),
        Ty::F64 => "f64".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Void => "void".into(),
        Ty::Struct(n) | Ty::Enum(n) | Ty::TypeParam(n) => n.clone(),
        Ty::List(inner) => format!("[{}]", ty_name(inner)),
        Ty::Result(ok, err) => format!("Result<{}, {}>", ty_name(ok), ty_name(err)),
        Ty::HashMap => "HashMap".into(),
        Ty::HashSet => "HashSet".into(),
        other => format!("{:?}", other),
    }
}

pub fn generate_markdown(src: &str, title: &str) -> Result<String, String> {
    let toks = lexer::Lexer::new(src).tokenize()?;
    let prog: Program = parser::Parser::new(toks).program()?;

    let mut md = format!("# {} API Documentation\n\n", title);

    if !prog.type_aliases.is_empty() {
        md.push_str("## Type Aliases\n\n");
        for ta in &prog.type_aliases {
            md.push_str(&format!("- `type {} = {}`\n", ta.name, ty_name(&ta.ty)));
        }
        md.push('\n');
    }

    if !prog.structs.is_empty() {
        md.push_str("## Structs\n\n");
        for s in &prog.structs {
            md.push_str(&format!("### `struct {}`\n\n", s.name));
            for f in &s.fields {
                md.push_str(&format!("- `{}: {}`\n", f.0, ty_name(&f.1)));
            }
            md.push('\n');
        }
    }

    if !prog.enums.is_empty() {
        md.push_str("## Enums\n\n");
        for e in &prog.enums {
            md.push_str(&format!("### `enum {}`\n\n", e.name));
            for v in &e.variants {
                if v.fields.is_empty() {
                    md.push_str(&format!("- `{}`\n", v.name));
                } else {
                    let fs: Vec<String> = v.fields.iter().map(ty_name).collect();
                    md.push_str(&format!("- `{}({})`\n", v.name, fs.join(", ")));
                }
            }
            md.push('\n');
        }
    }

    if !prog.traits.is_empty() {
        md.push_str("## Traits\n\n");
        for t in &prog.traits {
            md.push_str(&format!("### `trait {}`\n\n", t.name));
            for m in &t.methods {
                let ps: Vec<String> = m
                    .params
                    .iter()
                    .map(|p| format!("{}: {}", p.0, ty_name(&p.1)))
                    .collect();
                md.push_str(&format!(
                    "- `fn {}({}) -> {}`\n",
                    m.name,
                    ps.join(", "),
                    ty_name(&m.ret)
                ));
            }
            md.push('\n');
        }
    }

    if !prog.fns.is_empty() {
        md.push_str("## Functions\n\n");
        for f in &prog.fns {
            let ps: Vec<String> = f
                .params
                .iter()
                .map(|p| format!("{}: {}", p.0, ty_name(&p.1)))
                .collect();
            let prefix = if f.cached { "cache fn" } else { "fn" };
            md.push_str(&format!(
                "### `{} {}({}) -> {}`\n\n",
                prefix,
                f.name,
                ps.join(", "),
                ty_name(&f.ret)
            ));
        }
    }

    Ok(md)
}
