use crate::ast::*;
use crate::lexer::Span;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
struct FnInfo {
    params: Vec<Ty>,
    defaults: Vec<Option<Expr>>,
    ret: Ty,
    vis: Vis,
    origin: String,
}

#[derive(Clone)]
struct VarInfo {
    ty: Ty,
    mutable: bool,
}

#[derive(Clone)]
struct StructInfo {
    fields: HashMap<String, Ty>,
    vis: Vis,
    origin: String,
}

#[derive(Clone)]
struct EnumInfo {
    variants: HashMap<String, i64>,
    vis: Vis,
    origin: String,
}

fn validate_struct_cycles(structs: &[StructDef]) -> Result<(), String> {
    let graph: HashMap<String, Vec<String>> = structs
        .iter()
        .map(|st| {
            let deps = st
                .fields
                .iter()
                .filter_map(|(_, ty)| {
                    if let Ty::Struct(name) = ty {
                        Some(name.clone())
                    } else {
                        None
                    }
                })
                .collect();
            (st.name.clone(), deps)
        })
        .collect();

    fn visit(
        name: &str,
        graph: &HashMap<String, Vec<String>>,
        state: &mut HashMap<String, u8>,
    ) -> Result<(), String> {
        match state.get(name).copied().unwrap_or(0) {
            1 => {
                return Err(format!(
                    "E0308: struct `{}` has a recursive value type and cannot contain itself directly or indirectly",
                    name
                ))
            }
            2 => return Ok(()),
            _ => {}
        }

        state.insert(name.to_string(), 1);

        if let Some(deps) = graph.get(name) {
            for dep in deps {
                visit(dep, graph, state)?;
            }
        }

        state.insert(name.to_string(), 2);
        Ok(())
    }

    let mut state = HashMap::new();
    for name in graph.keys() {
        visit(name, &graph, &mut state)?;
    }
    Ok(())
}

pub struct Checker {
    fns: HashMap<String, FnInfo>,
    structs: HashMap<String, StructInfo>,
    enums: HashMap<String, EnumInfo>,
    python_imports: HashSet<String>,
    error_span: Cell<Option<Span>>,
    loop_depth: Cell<usize>,
    parallel_depth: Cell<usize>,
}

fn strip_located(mut expr: &Expr) -> &Expr {
    while let Expr::Located(inner, _) = expr {
        expr = inner;
    }
    expr
}

fn expr_span(expr: &Expr) -> Option<Span> {
    match expr {
        Expr::Located(_, span) => Some(*span),
        _ => None,
    }
}

fn field_root_var(expr: &Expr) -> Option<&str> {
    match strip_located(expr) {
        Expr::Var(name) => Some(name),
        Expr::Field(base, _) | Expr::Index(base, _) => field_root_var(base),
        _ => None,
    }
}

impl Checker {
    pub fn new() -> Self {
        let mut fns = HashMap::new();
        fns.insert(
            "print".into(),
            FnInfo {
                params: vec![],
                defaults: vec![],
                ret: Ty::Void,
                vis: Vis::Public,
                origin: "<builtin>".into(),
            },
        );
        fns.insert(
            "println".into(),
            FnInfo {
                params: vec![Ty::Str],
                defaults: vec![None],
                ret: Ty::Void,
                vis: Vis::Public,
                origin: "<builtin>".into(),
            },
        );
        for (name, params, ret) in [
            ("read_file", vec![Ty::Str], Ty::Str),
            ("write_file", vec![Ty::Str, Ty::Str], Ty::Bool),
            ("str_len", vec![Ty::Str], Ty::I64),
            ("str_byte_at", vec![Ty::Str, Ty::I64], Ty::I64),
            ("str_byte_at_fast", vec![Ty::Str, Ty::I64, Ty::I64], Ty::I64),
            ("str_slice", vec![Ty::Str, Ty::I64, Ty::I64], Ty::Str),
            ("str_concat", vec![Ty::Str, Ty::Str], Ty::Str),
            ("str_eq", vec![Ty::Str, Ty::Str], Ty::Bool),
            ("list_i64_new", vec![], Ty::I64),
            ("list_i64_push", vec![Ty::I64, Ty::I64], Ty::Void),
            ("list_i64_get", vec![Ty::I64, Ty::I64], Ty::I64),
            ("list_i64_set", vec![Ty::I64, Ty::I64, Ty::I64], Ty::Void),
            ("list_i64_len", vec![Ty::I64], Ty::I64),
        ] {
            fns.insert(
                name.into(),
                FnInfo {
                    defaults: vec![None; params.len()],
                    params,
                    ret,
                    vis: Vis::Public,
                    origin: "<builtin>".into(),
                },
            );
        }

        Self {
            fns,
            structs: HashMap::new(),
            enums: HashMap::new(),
            python_imports: HashSet::new(),
            error_span: Cell::new(None),
            loop_depth: Cell::new(0),
            parallel_depth: Cell::new(0),
        }
    }

    pub fn last_error_span(&self) -> Option<Span> {
        self.error_span.get()
    }

    fn mark_error_span(&self, span: Option<Span>) {
        if self.error_span.get().is_none() {
            self.error_span.set(span);
        }
    }

    pub fn register_extern(&mut self, name: &str, params: Vec<Ty>, ret: Ty) -> Result<(), String> {
        if self.fns.contains_key(name) {
            return Err(format!("E0102: duplicate extern function `{}`", name));
        }
        self.fns.insert(
            name.into(),
            FnInfo {
                defaults: vec![None; params.len()],
                params,
                ret,
                vis: Vis::Public,
                origin: "<extern>".into(),
            },
        );
        Ok(())
    }

    pub fn check(&mut self, p: &Program) -> Result<(), String> {
        self.error_span.set(None);
        self.python_imports.clear();
        for module in &p.python_imports {
            if module != "math" {
                return Err(format!(
                    "E0500: unsupported Python module `{}`; currently supported module is `math`",
                    module
                ));
            }
            self.python_imports.insert(module.clone());
        }
        for en in &p.enums {
            if self.enums.contains_key(&en.name) || self.structs.contains_key(&en.name) {
                return Err(format!("E0105: duplicate type name `{}`", en.name));
            }
            let variants = en
                .variants
                .iter()
                .enumerate()
                .map(|(tag, name)| (name.clone(), tag as i64))
                .collect();
            self.enums.insert(
                en.name.clone(),
                EnumInfo {
                    variants,
                    vis: en.vis,
                    origin: en.origin.clone(),
                },
            );
        }
        for st in &p.structs {
            if self.structs.contains_key(&st.name) || self.enums.contains_key(&st.name) {
                return Err(format!("E0105: duplicate struct `{}`", st.name));
            }
            let mut fields = HashMap::new();
            for (name, ty) in &st.fields {
                if *ty == Ty::Void {
                    return Err(format!(
                        "E0308: struct field `{}` cannot have type void",
                        name
                    ));
                }
                if fields.insert(name.clone(), ty.clone()).is_some() {
                    return Err(format!("E0106: duplicate struct field `{}`", name));
                }
            }
            self.structs.insert(
                st.name.clone(),
                StructInfo {
                    fields,
                    vis: st.vis,
                    origin: st.origin.clone(),
                },
            );
        }
        validate_struct_cycles(&p.structs)?;

        for st in &p.structs {
            for (_, ty) in &st.fields {
                self.validate_type(ty, &st.origin, false)?;
            }
        }
        for f in &p.fns {
            if f.is_extern
                && (f.params.iter().any(|(_, ty)| matches!(ty, Ty::Option(_)))
                    || matches!(f.ret, Ty::Option(_)))
            {
                return Err(format!(
                    "E0308: Python FFI function '{}' cannot expose Option types",
                    f.name
                ));
            }
            if f.defaults.len() != f.params.len() {
                return Err(format!(
                    "E0308: invalid default parameter metadata for `{}`",
                    f.name
                ));
            }
            if f.is_extern && f.defaults.iter().any(Option::is_some) {
                return Err(format!(
                    "E0308: extern function `{}` cannot have default parameters",
                    f.name
                ));
            }
            let mut saw_default = false;
            for ((name, ty), default) in f.params.iter().zip(&f.defaults) {
                self.validate_type(ty, &f.origin, false)?;
                if default.is_some() {
                    saw_default = true;
                } else if saw_default {
                    return Err(format!(
                        "E0308: required parameter `{}` follows a default parameter",
                        name
                    ));
                }
            }
            self.validate_type(&f.ret, &f.origin, true)?;
        }
        for f in &p.fns {
            if f.is_extern {
                continue;
            }
            if let Some(prev) = self.fns.get(&f.name) {
                return Err(format!(
                    "E0102: function `{}` is defined more than once in `{}` and `{}`",
                    f.name, prev.origin, f.origin
                ));
            }
            if f.name == "main" && (!f.params.is_empty() || f.ret != Ty::Void) {
                return Err("E0404: `main` must have the signature `fn main() -> void`".into());
            }
            self.fns.insert(
                f.name.clone(),
                FnInfo {
                    params: f.params.iter().map(|(_, t)| t.clone()).collect(),
                    defaults: f.defaults.clone(),
                    ret: f.ret.clone(),
                    vis: f.vis,
                    origin: f.origin.clone(),
                },
            );
        }

        for f in &p.fns {
            if f.is_extern {
                continue;
            }
            let default_env = HashMap::new();
            for ((name, param_ty), default) in f.params.iter().zip(&f.defaults) {
                if let Some(value) = default {
                    let actual = self.check_expr(value, &default_env, &f.origin)?;
                    if !types_compatible(param_ty, &actual) {
                        return Err(format!(
                            "E0308: default value for parameter `{}` has type {:?}, but {:?} was expected",
                            name, actual, param_ty
                        ));
                    }
                }
            }
            let mut env = HashMap::new();
            for (name, ty) in &f.params {
                if *ty == Ty::Void {
                    return Err(format!("E0308: parameter `{}` cannot have type void", name));
                }
                if env.contains_key(name) {
                    return Err(format!("E0103: duplicate parameter `{}`", name));
                }
                env.insert(
                    name.clone(),
                    VarInfo {
                        ty: ty.clone(),
                        mutable: false,
                    },
                );
            }
            let returns = self.check_block(&f.body, &mut env, &f.ret, &f.origin, false)?;
            if f.ret != Ty::Void && !returns {
                return Err(format!(
                    "E0400: function `{}` does not return a value on every reachable path",
                    f.name
                ));
            }
        }
        Ok(())
    }

    fn validate_type(&self, ty: &Ty, origin: &str, allow_void: bool) -> Result<(), String> {
        match ty {
            Ty::Void if !allow_void => {
                Err("E0308: void is not allowed in this type position".into())
            }
            Ty::Struct(name) => {
                let info = self
                    .structs
                    .get(name)
                    .ok_or_else(|| format!("E0308: unknown struct type `{}`", name))?;
                if info.vis == Vis::Private && info.origin != origin {
                    return Err(format!("E0301: struct `{}` is private", name));
                }
                Ok(())
            }
            Ty::Enum(name) => {
                let info = self
                    .enums
                    .get(name)
                    .ok_or_else(|| format!("E0308: unknown enum type `{}`", name))?;
                if info.vis == Vis::Private && info.origin != origin {
                    return Err(format!("E0301: enum `{}` is private", name));
                }
                Ok(())
            }
            Ty::Option(inner) => {
                if !matches!(
                    inner.as_ref(),
                    Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Enum(_)
                ) {
                    return Err(
                        "E0308: Option supports i64, f64, bool, str, and enum payloads".into(),
                    );
                }
                self.validate_type(inner, origin, false)
            }
            _ => Ok(()),
        }
    }

    fn check_block(
        &self,
        b: &[Stmt],
        env: &mut HashMap<String, VarInfo>,
        ret: &Ty,
        origin: &str,
        parallel: bool,
    ) -> Result<bool, String> {
        let mut returns = false;
        for stmt in b {
            let r = self.check_stmt(stmt, env, ret, origin, parallel)?;
            if !returns && r {
                returns = true;
            }
        }
        Ok(returns)
    }

    fn check_stmt(
        &self,
        s: &Stmt,
        env: &mut HashMap<String, VarInfo>,
        ret: &Ty,
        origin: &str,
        parallel: bool,
    ) -> Result<bool, String> {
        match s {
            Stmt::Let {
                name,
                mut_,
                ty,
                init,
            } => {
                if env.contains_key(name) {
                    return Err(format!(
                        "E0104: variable `{}` is declared more than once in this scope",
                        name
                    ));
                }
                let it = self.check_expr(init, env, origin)?;
                let t = ty.clone().unwrap_or(it.clone());
                if ty.is_none() && matches!(&it, Ty::Option(inner) if **inner == Ty::Void) {
                    return Err(
                        "E0308: cannot infer the type of None; add an Option<T> annotation".into(),
                    );
                }
                if t == Ty::Void {
                    return Err(format!(
                        "E0308: `{}` cannot be declared with type void",
                        name
                    ));
                }
                if !types_compatible(&t, &it) {
                    self.mark_error_span(expr_span(init));
                    return Err(format!(
                        "E0308: `{}` is declared as {:?}, but its initializer has type {:?}",
                        name, t, it
                    ));
                }
                env.insert(
                    name.clone(),
                    VarInfo {
                        ty: t,
                        mutable: *mut_,
                    },
                );
                Ok(false)
            }
            Stmt::Assign(n, e) => {
                let v = env
                    .get(n)
                    .cloned()
                    .ok_or_else(|| format!("E0100: undefined variable `{}`", n))?;
                if !v.mutable {
                    return Err(format!(
                        "E0500: cannot modify immutable variable `{}`，use `let mut` instead",
                        n
                    ));
                }
                let t = self.check_expr(e, env, origin)?;
                if v.ty != t {
                    self.mark_error_span(expr_span(e));
                    return Err(format!(
                        "E0308: `{}` must have type {:?}, but the expression has type {:?}",
                        n, v.ty, t
                    ));
                }
                Ok(false)
            }
            Stmt::FieldAssign(target, value) => {
                let root = match field_root_var(target) {
                    Some(root) => root,
                    None => {
                        self.mark_error_span(expr_span(target));
                        return Err(
                            "E0500: field assignment target must be rooted in a local variable"
                                .into(),
                        );
                    }
                };

                let var = match env.get(root) {
                    Some(var) => var,
                    None => {
                        self.mark_error_span(expr_span(target));
                        return Err(format!("E0100: undefined variable `{}`", root));
                    }
                };

                if !var.mutable {
                    self.mark_error_span(expr_span(target));
                    return Err(format!(
                        "E0500: cannot modify a field of immutable variable `{}`; declare it with `let mut`",
                        root
                    ));
                }

                if !matches!(strip_located(target), Expr::Field(_, _)) {
                    self.mark_error_span(expr_span(target));
                    return Err("E0500: invalid field assignment target".into());
                }

                let expected = self.check_expr(target, env, origin)?;
                let actual = self.check_expr(value, env, origin)?;

                if expected != actual {
                    self.mark_error_span(expr_span(value));
                    return Err(format!(
                        "E0308: field assignment type mismatch: expected {:?}, found {:?}",
                        expected, actual
                    ));
                }
                Ok(false)
            }
            Stmt::IndexAssign(base, index, value) => {
                if parallel {
                    return Err("E0403: array mutation is not allowed inside parallel for".into());
                }
                let root = field_root_var(base).ok_or_else(|| {
                    "E0500: array assignment target must be rooted in a local variable".to_string()
                })?;
                let var = env
                    .get(root)
                    .ok_or_else(|| format!("E0100: undefined variable `{}`", root))?;
                if !var.mutable {
                    return Err(format!(
                        "E0500: cannot modify array `{}` because it is immutable; declare it with `let mut`",
                        root
                    ));
                }
                if var.ty != Ty::ArrayI64 || self.check_expr(base, env, origin)? != Ty::ArrayI64 {
                    return Err("E0308: indexed assignment requires an [i64] array".into());
                }
                if self.check_expr(index, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(index));
                    return Err("E0308: array index must have type i64".into());
                }
                if self.check_expr(value, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(value));
                    return Err("E0308: [i64] array elements must have type i64".into());
                }
                Ok(false)
            }
            Stmt::Break | Stmt::Continue => {
                if parallel {
                    return Err(
                        "E0403: break and continue are not allowed inside parallel for".into(),
                    );
                }
                if self.loop_depth.get() == 0 {
                    return Err("E0405: break and continue are only valid inside loops".into());
                }
                Ok(false)
            }
            Stmt::Return(e) => {
                if parallel {
                    if let Some(expr) = e {
                        self.mark_error_span(expr_span(expr));
                    }
                    return Err("E0403: `return` is not allowed inside `parallel for`".into());
                }
                match e {
                    Some(expr) => {
                        let t = self.check_expr(expr, env, origin)?;
                        if !types_compatible(ret, &t) {
                            self.mark_error_span(expr_span(expr));
                            return Err(format!(
                                "E0309: return type is {:?}, but {:?} was expected",
                                t, ret
                            ));
                        }
                    }
                    None if *ret != Ty::Void => {
                        return Err("E0309: missing return value".into());
                    }
                    None => {}
                }
                Ok(true)
            }
            Stmt::If(c, then_body, else_body) => {
                if self.check_expr(c, env, origin)? != Ty::Bool {
                    self.mark_error_span(expr_span(c));
                    return Err("E0401: `if` condition must have type `bool`".into());
                }
                let mut a = env.clone();
                let mut b = env.clone();
                let ar = self.check_block(then_body, &mut a, ret, origin, parallel)?;
                let br = self.check_block(else_body, &mut b, ret, origin, parallel)?;
                Ok(ar && br)
            }
            Stmt::While(c, body) => {
                if self.check_expr(c, env, origin)? != Ty::Bool {
                    self.mark_error_span(expr_span(c));
                    return Err("E0401: `while` condition must have type `bool`".into());
                }
                let mut inner = env.clone();
                self.loop_depth.set(self.loop_depth.get() + 1);
                let result = self.check_block(body, &mut inner, ret, origin, parallel);
                self.loop_depth.set(self.loop_depth.get() - 1);
                result?;
                Ok(false)
            }
            Stmt::Expr(e) => {
                self.check_expr(e, env, origin)?;
                Ok(false)
            }
            Stmt::For {
                var,
                start,
                end,
                body,
            } => {
                if env.contains_key(var) {
                    return Err(format!(
                        "E0104: loop variable `{}` is declared more than once in this scope",
                        var
                    ));
                }
                let start_ty = self.check_expr(start, env, origin)?;
                if start_ty != Ty::I64 {
                    self.mark_error_span(expr_span(start));
                    return Err("E0401: `for` bounds must have type `i64`".into());
                }
                if self.check_expr(end, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(end));
                    return Err("E0401: `for` bounds must have type `i64`".into());
                }
                let mut inner = env.clone();
                inner.insert(
                    var.clone(),
                    VarInfo {
                        ty: Ty::I64,
                        mutable: false,
                    },
                );
                self.loop_depth.set(self.loop_depth.get() + 1);
                let result = self.check_block(body, &mut inner, ret, origin, parallel);
                self.loop_depth.set(self.loop_depth.get() - 1);
                result?;
                Ok(false)
            }
            Stmt::ForEach { var, iter, body } => {
                if env.contains_key(var) {
                    return Err(format!(
                        "E0104: loop variable `{}` is declared more than once in this scope",
                        var
                    ));
                }
                if self.check_expr(iter, env, origin)? != Ty::ArrayI64 {
                    self.mark_error_span(expr_span(iter));
                    return Err("E0308: for-in iteration requires an [i64] array".into());
                }
                let mut inner = env.clone();
                inner.insert(
                    var.clone(),
                    VarInfo {
                        ty: Ty::I64,
                        mutable: false,
                    },
                );
                self.loop_depth.set(self.loop_depth.get() + 1);
                let result = self.check_block(body, &mut inner, ret, origin, parallel);
                self.loop_depth.set(self.loop_depth.get() - 1);
                result?;
                Ok(false)
            }
            Stmt::ParallelFor {
                var,
                start,
                end,
                body,
            } => {
                if parallel {
                    return Err("E0402: nested `parallel for` loops are not supported".into());
                }
                if env.contains_key(var) {
                    return Err(format!(
                        "E0104: loop variable `{}` is declared more than once in this scope",
                        var
                    ));
                }
                let start_ty = self.check_expr(start, env, origin)?;
                if start_ty != Ty::I64 {
                    self.mark_error_span(expr_span(start));
                    return Err("E0401: `parallel for` bounds must have type `i64`".into());
                }
                if self.check_expr(end, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(end));
                    return Err("E0401: `parallel for` bounds must have type `i64`".into());
                }
                let mut inner = env.clone();
                inner.insert(
                    var.clone(),
                    VarInfo {
                        ty: Ty::I64,
                        mutable: false,
                    },
                );
                self.loop_depth.set(self.loop_depth.get() + 1);
                self.parallel_depth.set(self.parallel_depth.get() + 1);
                let result = self.check_block(body, &mut inner, ret, origin, true);
                self.parallel_depth.set(self.parallel_depth.get() - 1);
                self.loop_depth.set(self.loop_depth.get() - 1);
                result?;
                Ok(false)
            }
        }
    }

    fn check_expr(
        &self,
        e: &Expr,
        env: &HashMap<String, VarInfo>,
        origin: &str,
    ) -> Result<Ty, String> {
        let result = self.check_expr_inner(e, env, origin);
        if result.is_err() {
            self.mark_error_span(expr_span(e));
        }
        result
    }

    fn check_expr_inner(
        &self,
        e: &Expr,
        env: &HashMap<String, VarInfo>,
        origin: &str,
    ) -> Result<Ty, String> {
        match e {
            Expr::Located(inner, _) => self.check_expr(inner, env, origin),
            Expr::Ternary(cond, yes, no) => {
                if self.check_expr(cond, env, origin)? != Ty::Bool {
                    self.mark_error_span(expr_span(cond));
                    return Err("E0308: ternary condition must be bool".into());
                }
                let yt = self.check_expr(yes, env, origin)?;
                let nt = self.check_expr(no, env, origin)?;
                if yt != nt {
                    self.mark_error_span(expr_span(no));
                    return Err("E0308: ternary branches must have the same type".into());
                }
                Ok(yt)
            }
            Expr::Match(scrutinee, arms) => {
                let scrutinee_ty = self.check_expr(scrutinee, env, origin)?;
                if !matches!(scrutinee_ty, Ty::I64 | Ty::Enum(_)) {
                    self.mark_error_span(expr_span(scrutinee));
                    return Err("E0308: match scrutinee must be an integer or enum".into());
                }
                if arms.is_empty() {
                    return Err("E0308: match must contain at least one arm".into());
                }
                let enum_name = match &scrutinee_ty {
                    Ty::Enum(name) => Some(name.as_str()),
                    _ => None,
                };
                let mut seen_int = HashSet::new();
                let mut seen_enum = HashSet::new();
                let mut has_wildcard = false;
                let mut result_ty: Option<Ty> = None;
                for (index, (pattern, value)) in arms.iter().enumerate() {
                    match pattern {
                        MatchPattern::Int(n) if enum_name.is_none() => {
                            if has_wildcard {
                                return Err("E0308: wildcard pattern must be final".into());
                            }
                            if !seen_int.insert(*n) {
                                return Err(format!("E0308: duplicate match pattern `{}`", n));
                            }
                        }
                        MatchPattern::EnumVariant {
                            enum_name: pn,
                            variant,
                            tag,
                        } if enum_name == Some(pn.as_str()) => {
                            if has_wildcard {
                                return Err("E0308: wildcard pattern must be final".into());
                            }
                            let info = self
                                .enums
                                .get(pn)
                                .ok_or_else(|| format!("E0308: unknown enum `{}`", pn))?;
                            if info.variants.get(variant) != Some(tag) {
                                return Err(format!(
                                    "E0308: unknown enum variant `{}::{}`",
                                    pn, variant
                                ));
                            }
                            if !seen_enum.insert(*tag) {
                                return Err(format!(
                                    "E0308: duplicate enum variant `{}::{}`",
                                    pn, variant
                                ));
                            }
                        }
                        MatchPattern::Wildcard => {
                            if has_wildcard {
                                return Err("E0308: duplicate wildcard".into());
                            }
                            has_wildcard = true;
                            if index + 1 != arms.len() {
                                return Err("E0308: wildcard pattern must be final".into());
                            }
                        }
                        MatchPattern::Int(_) => {
                            return Err("E0308: integer pattern cannot match enum".into())
                        }
                        MatchPattern::EnumVariant { enum_name: pn, .. } => {
                            return Err(format!(
                                "E0308: enum `{}` does not match scrutinee type",
                                pn
                            ))
                        }
                    }
                    let branch_ty = self.check_expr(value, env, origin)?;
                    if let Some(expected) = &result_ty {
                        if *expected != branch_ty {
                            self.mark_error_span(expr_span(value));
                            return Err("E0308: match branches must have same type".into());
                        }
                    } else {
                        result_ty = Some(branch_ty);
                    }
                }
                if let Some(name) = enum_name {
                    let info = self
                        .enums
                        .get(name)
                        .ok_or_else(|| format!("E0308: unknown enum `{}`", name))?;
                    if !has_wildcard && seen_enum.len() != info.variants.len() {
                        return Err(format!("E0308: match on enum `{}` is not exhaustive", name));
                    }
                } else if !has_wildcard {
                    return Err("E0308: integer match requires `_`".into());
                }
                Ok(result_ty.unwrap())
            }
            Expr::EnumVariant {
                enum_name,
                variant,
                tag,
            } => {
                let info = self
                    .enums
                    .get(enum_name)
                    .ok_or_else(|| format!("E0308: unknown enum `{}`", enum_name))?;
                if info.vis == Vis::Private && info.origin != origin {
                    return Err(format!("E0301: enum `{}` is private", enum_name));
                }
                if info.variants.get(variant) != Some(tag) {
                    return Err(format!(
                        "E0308: unknown enum variant `{}::{}`",
                        enum_name, variant
                    ));
                }
                Ok(Ty::Enum(enum_name.clone()))
            }
            Expr::Int(_) => Ok(Ty::I64),
            Expr::Float(_) => Ok(Ty::F64),
            Expr::Bool(_) => Ok(Ty::Bool),
            Expr::Str(_) => Ok(Ty::Str),
            Expr::Some(inner) => {
                let inner_ty = self.check_expr(inner, env, origin)?;
                if !matches!(
                    inner_ty,
                    Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Enum(_)
                ) {
                    return Err(format!(
                        "E0308: Option does not support payload type {:?}",
                        inner_ty
                    ));
                }
                Ok(Ty::Option(Box::new(inner_ty)))
            }
            Expr::None => Ok(Ty::Option(Box::new(Ty::Void))),
            Expr::Array(items) => {
                for item in items {
                    if self.check_expr(item, env, origin)? != Ty::I64 {
                        self.mark_error_span(expr_span(item));
                        return Err("E0308: [i64] array elements must all have type i64".into());
                    }
                }
                Ok(Ty::ArrayI64)
            }
            Expr::Index(base, index) => {
                let base_ty = self.check_expr(base, env, origin)?;
                if base_ty != Ty::ArrayI64 && base_ty != Ty::Str {
                    self.mark_error_span(expr_span(base));
                    return Err("E0308: indexing requires an [i64] array or str".into());
                }
                if self.check_expr(index, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(index));
                    return Err("E0308: index must have type i64".into());
                }
                Ok(Ty::I64)
            }
            Expr::Slice(base, start, end) => {
                if self.check_expr(base, env, origin)? != Ty::Str {
                    self.mark_error_span(expr_span(base));
                    return Err("E0308: slicing requires a str".into());
                }
                if self.check_expr(start, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(start));
                    return Err("E0308: slice start must have type i64".into());
                }
                if self.check_expr(end, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(end));
                    return Err("E0308: slice end must have type i64".into());
                }
                Ok(Ty::Str)
            }
            Expr::StructInit(name, values) => {
                let info = self
                    .structs
                    .get(name)
                    .ok_or_else(|| format!("E0308: unknown struct `{}`", name))?;
                if info.vis == Vis::Private && info.origin != origin {
                    return Err(format!("E0301: struct `{}` is private", name));
                }
                let mut seen = HashMap::new();
                for (field, expr) in values {
                    let expected = match info.fields.get(field) {
                        Some(expected) => expected,
                        None => {
                            self.mark_error_span(expr_span(expr));
                            return Err(format!(
                                "E0308: struct `{}` has no field `{}`",
                                name, field
                            ));
                        }
                    };
                    let actual = self.check_expr(expr, env, origin)?;
                    if &actual != expected {
                        self.mark_error_span(expr_span(expr));
                        return Err(format!(
                            "E0308: type mismatch for field `{}.{}`",
                            name, field
                        ));
                    }
                    if seen.insert(field, ()).is_some() {
                        self.mark_error_span(expr_span(expr));
                        return Err(format!(
                            "E0308: field `{}` is initialized more than once",
                            field
                        ));
                    }
                }
                if seen.len() != info.fields.len() {
                    return Err(format!(
                        "E0308: struct `{}` initialization is missing required fields",
                        name
                    ));
                }
                Ok(Ty::Struct(name.clone()))
            }
            Expr::Field(base, field) => {
                let bt = self.check_expr(base, env, origin)?;
                if let Ty::Struct(name) = bt {
                    let info = self
                        .structs
                        .get(&name)
                        .ok_or_else(|| format!("E0308: unknown struct `{}`", name))?;
                    if info.vis == Vis::Private && info.origin != origin {
                        return Err(format!("E0301: struct `{}` is private", name));
                    }
                    info.fields
                        .get(field)
                        .cloned()
                        .ok_or_else(|| format!("E0308: struct `{}` has no field `{}`", name, field))
                } else {
                    Err("E0308: field access is only valid on struct values".into())
                }
            }
            Expr::Var(n) => env
                .get(n)
                .map(|v| v.ty.clone())
                .ok_or_else(|| format!("E0100: undefined variable `{}`", n)),
            Expr::Bin(l, op, r) => {
                let a = self.check_expr(l, env, origin)?;
                let b = self.check_expr(r, env, origin)?;

                let invalid_left = match op {
                    BinOp::And | BinOp::Or => a != Ty::Bool,
                    BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                        a != Ty::I64
                    }
                    BinOp::Eq | BinOp::Ne => false,
                    BinOp::Lt
                    | BinOp::Gt
                    | BinOp::Le
                    | BinOp::Ge
                    | BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Mod => !matches!(a, Ty::I64 | Ty::F64),
                };
                let invalid_right = match op {
                    BinOp::And | BinOp::Or => b != Ty::Bool,
                    BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                        a != Ty::I64 || b != Ty::I64
                    }
                    BinOp::Eq | BinOp::Ne => a != b,
                    BinOp::Lt
                    | BinOp::Gt
                    | BinOp::Le
                    | BinOp::Ge
                    | BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Mod => !matches!(b, Ty::I64 | Ty::F64) || a != b,
                };
                if invalid_right {
                    self.mark_error_span(expr_span(r));
                } else if invalid_left {
                    self.mark_error_span(expr_span(l));
                }

                match op {
                    BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                        if a == Ty::I64 && b == Ty::I64 {
                            Ok(Ty::I64)
                        } else {
                            Err("E0308: bitwise operators require two i64 operands".into())
                        }
                    }
                    BinOp::And | BinOp::Or => {
                        if a == Ty::Bool && b == Ty::Bool {
                            Ok(Ty::Bool)
                        } else {
                            Err("E0308: `&&` and `||` operands must both have type `bool`".into())
                        }
                    }
                    BinOp::Eq | BinOp::Ne => {
                        if a == b && matches!(a, Ty::I64 | Ty::F64 | Ty::Bool) {
                            Ok(Ty::Bool)
                        } else {
                            Err("E0308: both operands of equality comparison must have the same comparable type".into())
                        }
                    }
                    BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => match (a, b) {
                        (Ty::I64, Ty::I64) | (Ty::F64, Ty::F64) => Ok(Ty::Bool),
                        (Ty::I64, Ty::F64) | (Ty::F64, Ty::I64) => {
                            Err("E0308: mixed `i64` and `f64` operations require an explicit conversion".into())
                        }
                        _ => Err("E0308: comparison operands must have the same numeric type".into()),
                    },
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                        match (a, b) {
                            (Ty::I64, Ty::I64) => Ok(Ty::I64),
                            (Ty::F64, Ty::F64) if !matches!(op, BinOp::Mod) => Ok(Ty::F64),
                            (Ty::F64, Ty::F64) => Err("E0308: `%` is only supported for `i64` operands".into()),
                            (Ty::I64, Ty::F64) | (Ty::F64, Ty::I64) => {
                                Err("E0308: mixed `i64` and `f64` operations require an explicit conversion".into())
                            }
                            _ => Err("E0308: arithmetic operators require numeric operands".into()),
                        }
                    }
                }
            }
            Expr::Neg(inner) => {
                let t = self.check_expr(inner, env, origin)?;
                if matches!(t, Ty::I64 | Ty::F64) {
                    Ok(t)
                } else {
                    self.mark_error_span(expr_span(inner));
                    Err("E0308: unary `-` requires a numeric operand".into())
                }
            }
            Expr::Not(inner) => {
                let t = self.check_expr(inner, env, origin)?;
                if t == Ty::Bool {
                    Ok(Ty::Bool)
                } else {
                    self.mark_error_span(expr_span(inner));
                    Err("E0308: the `!` operator requires a `bool` operand".into())
                }
            }
            Expr::PythonCall {
                module,
                function,
                args,
            } => {
                if !self.python_imports.contains(module) {
                    return Err(format!(
                        "E0501: Python module `{}` must be imported with `import python {};`",
                        module, module
                    ));
                }
                if module != "math" {
                    return Err(format!("E0500: unsupported Python module `{}`", module));
                }
                let arity = match function.as_str() {
                    "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "exp" | "log"
                    | "log10" | "floor" | "ceil" | "fabs" => 1,
                    "pow" | "atan2" => 2,
                    _ => {
                        return Err(format!(
                            "E0502: unsupported function `{}.{}()`",
                            module, function
                        ))
                    }
                };
                if args.len() != arity {
                    return Err(format!(
                        "E0308: `{}.{}()` expects {} argument(s), but {} were provided",
                        module,
                        function,
                        arity,
                        args.len()
                    ));
                }
                for arg in args {
                    let ty = self.check_expr(arg, env, origin)?;
                    if !matches!(ty, Ty::I64 | Ty::F64) {
                        self.mark_error_span(expr_span(arg));
                        return Err(format!(
                            "E0308: `{}.{}()` arguments must be numeric, found {:?}",
                            module, function, ty
                        ));
                    }
                }
                Ok(Ty::F64)
            }
            Expr::MethodCall(receiver, method, args) => {
                let receiver_ty = self.check_expr(receiver, env, origin)?;
                if let Ty::Option(inner) = receiver_ty {
                    if method != "unwrap" {
                        return Err(format!("E0502: unsupported Option method `{}()`", method));
                    }
                    if !args.is_empty() {
                        return Err("E0308: Option.unwrap() expects no arguments".into());
                    }
                    if *inner == Ty::Void {
                        return Err(
                            "E0308: cannot unwrap None without a concrete Option<T> type".into(),
                        );
                    }
                    return Ok(*inner);
                }
                if receiver_ty != Ty::ArrayI64 {
                    self.mark_error_span(expr_span(receiver));
                    return Err(format!(
                        "E0308: method `{}()` requires an [i64] array receiver",
                        method
                    ));
                }

                let (arity, ret, mutating) = match method.as_str() {
                    "push" => (1, Ty::Void, true),
                    "pop" => (0, Ty::I64, true),
                    "contains" => (1, Ty::Bool, false),
                    "len" => (0, Ty::I64, false),
                    _ => {
                        return Err(format!("E0502: unsupported array method `{}()`", method));
                    }
                };

                if args.len() != arity {
                    return Err(format!(
                        "E0308: array method `{}()` expects {} argument(s), but {} were provided",
                        method,
                        arity,
                        args.len()
                    ));
                }

                if mutating {
                    if self.parallel_depth.get() > 0 {
                        return Err(
                            "E0403: array mutation is not allowed inside parallel for".into()
                        );
                    }
                    let root = field_root_var(receiver).ok_or_else(|| {
                        format!(
                            "E0500: array method `{}()` requires a mutable local array",
                            method
                        )
                    })?;
                    let var = env
                        .get(root)
                        .ok_or_else(|| format!("E0100: undefined variable `{}`", root))?;
                    if !var.mutable {
                        return Err(format!(
                            "E0500: cannot call mutating method on immutable array `{}`; declare it with `let mut`",
                            root
                        ));
                    }
                }

                if let Some(arg) = args.first() {
                    if self.check_expr(arg, env, origin)? != Ty::I64 {
                        self.mark_error_span(expr_span(arg));
                        return Err(format!(
                            "E0308: argument to array method `{}()` must have type i64",
                            method
                        ));
                    }
                }
                Ok(ret)
            }
            Expr::Call(n, args) => {
                if n == "print" || n == "println" || n == "write" {
                    if args.len() != 1 {
                        return Err(format!("E0308: `{}` expects exactly one argument", n));
                    }
                    let t = self.check_expr(&args[0], env, origin)?;
                    if !matches!(t, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str) {
                        self.mark_error_span(expr_span(&args[0]));
                        return Err(format!(
                            "E0308: `{}` does not support values of type {:?}",
                            n, t
                        ));
                    }
                    return Ok(Ty::Void);
                }
                let info = self
                    .fns
                    .get(n)
                    .cloned()
                    .ok_or_else(|| format!("E0101: undefined function `{}`", n))?;
                if info.vis == Vis::Private
                    && info.origin != origin
                    && info.origin != "<builtin>"
                    && info.origin != "<extern>"
                {
                    return Err(format!(
                        "E0301: `{}` is private to `{}` and cannot be called from `{}`",
                        n, info.origin, origin
                    ));
                }
                let optional = info
                    .defaults
                    .iter()
                    .rev()
                    .take_while(|d| d.is_some())
                    .count();
                let required = info.params.len() - optional;
                if args.len() < required || args.len() > info.params.len() {
                    return Err(format!(
                        "E0308: `{}` expects {} to {} arguments, but {} were provided",
                        n,
                        required,
                        info.params.len(),
                        args.len()
                    ));
                }
                for (arg, param) in args.iter().zip(&info.params) {
                    let t = self.check_expr(arg, env, origin)?;
                    if !types_compatible(param, &t) {
                        self.mark_error_span(expr_span(arg));
                        return Err(format!(
                            "E0308: argument to `{}` has type {:?}, but {:?} was expected",
                            n, t, param
                        ));
                    }
                }
                Ok(info.ret)
            }
        }
    }
}

fn types_compatible(expected: &Ty, actual: &Ty) -> bool {
    expected == actual
        || matches!(
            (expected, actual),
            (Ty::Option(_), Ty::Option(inner)) if **inner == Ty::Void
        )
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}
