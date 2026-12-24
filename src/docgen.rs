use crate::ast::{GenericParam, Program, Ty};
use crate::lexer;
use crate::parser;

fn ty_name(t: &Ty) -> String {
    match t {
        Ty::I64 => "i64".into(),
        Ty::F64 => "f64".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Void => "void".into(),
        Ty::Any => "any".into(),
        Ty::Range => "Range".into(),
        Ty::Struct(n) | Ty::Enum(n) | Ty::TypeParam(n) => n.clone(),
        Ty::GenericStruct(n, args) => {
            let inner: Vec<String> = args.iter().map(ty_name).collect();
            format!("{}<{}>", n, inner.join(", "))
        }
        Ty::List(inner) => format!("[{}]", ty_name(inner)),
        Ty::Option(inner) => format!("{}?", ty_name(inner)),
        Ty::Result(ok, err) => format!("Result<{}, {}>", ty_name(ok), ty_name(err)),
        Ty::Union(items) => items.iter().map(ty_name).collect::<Vec<_>>().join(" | "),
        Ty::Tuple(items) => {
            let inner: Vec<String> = items.iter().map(ty_name).collect();
            format!("({})", inner.join(", "))
        }
        Ty::Ref(inner) => format!("&{}", ty_name(inner)),
        Ty::MutRef(inner) => format!("&mut {}", ty_name(inner)),
        Ty::Task(inner) => format!("Task<{}>", ty_name(inner)),
        Ty::HashMap => "HashMap".into(),
        Ty::HashSet => "HashSet".into(),
    }
}

fn fmt_generics(params: &[GenericParam]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = params
        .iter()
        .map(|gp| {
            if gp.bounds.is_empty() {
                gp.name.clone()
            } else {
                format!("{}: {}", gp.name, gp.bounds.join(" + "))
            }
        })
        .collect();
    format!("<{}>", parts.join(", "))
}

pub fn generate_markdown(src: &str, title: &str) -> Result<String, String> {
    let masked: String = src
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("import \"") {
                ""
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let toks = lexer::Lexer::new(&masked).tokenize()?;
    let prog: Program = parser::Parser::new(toks).program()?;

    let mut md = format!("# {} API Documentation\n\n", title);

    if !prog.type_aliases.is_empty() {
        md.push_str("## Type Aliases\n\n");
        for ta in &prog.type_aliases {
            md.push_str(&format!("- `type {} = {}`\n", ta.name, ty_name(&ta.ty)));
        }
        md.push('\n');
    }

    if !prog.statics.is_empty() {
        md.push_str("## Statics\n\n");
        for st in &prog.statics {
            let kw = if st.mut_ { "static mut" } else { "static" };
            if let Some(ref ty) = st.ty {
                md.push_str(&format!("- `{} {}: {}`\n", kw, st.name, ty_name(ty)));
            } else {
                md.push_str(&format!("- `{} {}`\n", kw, st.name));
            }
        }
        md.push('\n');
    }

    if !prog.structs.is_empty() {
        md.push_str("## Structs\n\n");
        for s in &prog.structs {
            md.push_str(&format!(
                "### `struct {}{}`\n\n",
                s.name,
                fmt_generics(&s.type_params)
            ));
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

    if !prog.impls.is_empty() {
        md.push_str("## Implementations\n\n");
        for im in &prog.impls {
            let header = match &im.trait_name {
                Some(tr) => format!("impl {} for {}", tr, im.target_name),
                None => format!("impl {}", im.target_name),
            };
            md.push_str(&format!("### `{}`\n\n", header));
            for m in &im.methods {
                let ps: Vec<String> = m
                    .params
                    .iter()
                    .map(|p| format!("{}: {}", p.0, ty_name(&p.1)))
                    .collect();
                md.push_str(&format!(
                    "- `fn {}{}({}) -> {}`\n",
                    m.name,
                    fmt_generics(&m.type_params),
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
            let prefix = match (f.is_pure, f.cached) {
                (true, true) => "pure cache fn",
                (true, false) => "pure fn",
                (false, true) => "cache fn",
                (false, false) => "fn",
            };
            md.push_str(&format!(
                "### `{} {}{}({}) -> {}`\n\n",
                prefix,
                f.name,
                fmt_generics(&f.type_params),
                ps.join(", "),
                ty_name(&f.ret)
            ));
            if !f.requires.is_empty() || !f.ensures.is_empty() {
                md.push_str(&format!(
                    "- Contracts: {} `require`, {} `ensure`\n\n",
                    f.requires.len(),
                    f.ensures.len()
                ));
            }
        }
    }

    Ok(md)
}
