use crate::ast::*;
use crate::lexer::Span;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default)]
pub struct SafetyPolicy {
    pub deny_exec: bool,
    pub deny_fs_write: bool,
    pub safe_mode: bool,
    pub allowed_foreign_langs: Option<HashSet<String>>,
    pub foreign_inherit_env: bool,
}

impl SafetyPolicy {
    pub fn safe() -> Self {
        Self {
            deny_exec: true,
            deny_fs_write: true,
            safe_mode: true,
            allowed_foreign_langs: None,
            foreign_inherit_env: false,
        }
    }

    pub fn is_foreign_lang_allowed(&self, lang: &str) -> bool {
        match &self.allowed_foreign_langs {
            Some(allowed) => allowed.contains(lang),
            None => true,
        }
    }
}

#[derive(Clone)]
struct FnInfo {
    param_names: Vec<String>,
    params: Vec<Ty>,
    has_default: Vec<bool>,
    ret: Ty,
    vis: Vis,
    origin: String,
    is_pure: bool,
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

fn collect_struct_deps(ty: &Ty, deps: &mut Vec<String>) {
    match ty {
        Ty::Struct(name) => deps.push(name.clone()),
        Ty::Option(inner) | Ty::List(inner) => collect_struct_deps(inner, deps),
        Ty::Result(ok, err) => {
            collect_struct_deps(ok, deps);
            collect_struct_deps(err, deps);
        }
        Ty::Union(variants) | Ty::Tuple(variants) => {
            for elem in variants {
                collect_struct_deps(elem, deps);
            }
        }
        _ => {}
    }
}

fn is_null_ty(t: &Ty) -> bool {
    matches!(t, Ty::Option(inner) if **inner == Ty::Void)
}

fn is_result_sentinel(t: &Ty) -> bool {
    matches!(t, Ty::Result(ok, err) if **ok == Ty::Void || **err == Ty::Void)
}

fn ty_assignable(expected: &Ty, actual: &Ty) -> bool {
    if expected == actual {
        return true;
    }
    if *expected == Ty::Any && matches!(actual, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Any) {
        return true;
    }
    if let (Ty::List(exp_inner), Ty::List(act_inner)) = (expected, actual) {
        if **exp_inner == Ty::Any
            && matches!(
                **act_inner,
                Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Any
            )
        {
            return true;
        }
    }
    if let Ty::Option(exp_inner) = expected {
        if **exp_inner == Ty::Void {
            return false;
        }
        if is_null_ty(actual) {
            return true;
        }
        return ty_assignable(exp_inner, actual);
    }
    if let (Ty::Result(exp_ok, exp_err), Ty::Result(act_ok, act_err)) = (expected, actual) {
        let ok_ok = **act_ok == Ty::Void || ty_assignable(exp_ok, act_ok);
        let err_ok = **act_err == Ty::Void || ty_assignable(exp_err, act_err);
        return ok_ok && err_ok;
    }
    if let Ty::Union(exp_variants) = expected {
        if let Ty::Union(act_variants) = actual {
            return act_variants
                .iter()
                .all(|av| exp_variants.iter().any(|ev| ty_assignable(ev, av)));
        }
        return exp_variants.iter().any(|ev| ty_assignable(ev, actual));
    }
    if let (Ty::Ref(exp_inner), Ty::MutRef(act_inner)) = (expected, actual) {
        return exp_inner == act_inner;
    }
    false
}

fn ty_mangle(ty: &Ty) -> String {
    match ty {
        Ty::I64 => "i64".into(),
        Ty::F64 => "f64".into(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Void => "void".into(),
        Ty::Any => "any".into(),
        Ty::Range => "Range".into(),
        Ty::Struct(n) | Ty::Enum(n) | Ty::TypeParam(n) => n.clone(),
        Ty::HashMap => "HashMap".into(),
        Ty::HashSet => "HashSet".into(),
        Ty::GenericStruct(n, args) => {
            let parts: Vec<String> = args.iter().map(ty_mangle).collect();
            format!("{}__{}", n, parts.join("_"))
        }
        Ty::List(inner) => format!("list_{}", ty_mangle(inner)),
        Ty::Option(inner) => format!("opt_{}", ty_mangle(inner)),
        Ty::Result(ok, err) => format!("res_{}_{}", ty_mangle(ok), ty_mangle(err)),
        Ty::Union(vs) => {
            let parts: Vec<String> = vs.iter().map(ty_mangle).collect();
            format!("uni_{}", parts.join("_"))
        }
        Ty::Tuple(ts) => {
            let parts: Vec<String> = ts.iter().map(ty_mangle).collect();
            format!("tup_{}", parts.join("_"))
        }
        Ty::Ref(inner) => format!("ref_{}", ty_mangle(inner)),
        Ty::MutRef(inner) => format!("mref_{}", ty_mangle(inner)),
        Ty::Task(inner) => format!("task_{}", ty_mangle(inner)),
    }
}

fn subst_ty(ty: &Ty, map: &HashMap<String, Ty>) -> Ty {
    match ty {
        Ty::TypeParam(name) => map.get(name).cloned().unwrap_or_else(|| ty.clone()),
        Ty::Struct(name) => map.get(name).cloned().unwrap_or_else(|| ty.clone()),
        Ty::GenericStruct(name, args) => Ty::GenericStruct(
            name.clone(),
            args.iter().map(|a| subst_ty(a, map)).collect(),
        ),
        Ty::List(inner) => Ty::List(Box::new(subst_ty(inner, map))),
        Ty::Option(inner) => Ty::Option(Box::new(subst_ty(inner, map))),
        Ty::Result(ok, err) => {
            Ty::Result(Box::new(subst_ty(ok, map)), Box::new(subst_ty(err, map)))
        }
        Ty::Union(vs) => Ty::Union(vs.iter().map(|v| subst_ty(v, map)).collect()),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| subst_ty(t, map)).collect()),
        Ty::Ref(inner) => Ty::Ref(Box::new(subst_ty(inner, map))),
        Ty::MutRef(inner) => Ty::MutRef(Box::new(subst_ty(inner, map))),
        Ty::Task(inner) => Ty::Task(Box::new(subst_ty(inner, map))),
        other => other.clone(),
    }
}

fn infer_type_param(pattern: &Ty, actual: &Ty, map: &mut HashMap<String, Ty>) {
    match (pattern, actual) {
        (Ty::TypeParam(name), _) => {
            map.entry(name.clone()).or_insert_with(|| actual.clone());
        }
        (Ty::List(p), Ty::List(a))
        | (Ty::Option(p), Ty::Option(a))
        | (Ty::Ref(p), Ty::Ref(a))
        | (Ty::MutRef(p), Ty::MutRef(a))
        | (Ty::Task(p), Ty::Task(a)) => infer_type_param(p, a, map),
        (Ty::Result(po, pe), Ty::Result(ao, ae)) => {
            if **ao != Ty::Void {
                infer_type_param(po, ao, map);
            }
            if **ae != Ty::Void {
                infer_type_param(pe, ae, map);
            }
        }
        (Ty::Tuple(ps), Ty::Tuple(as_)) if ps.len() == as_.len() => {
            for (p, a) in ps.iter().zip(as_.iter()) {
                infer_type_param(p, a, map);
            }
        }
        _ => {}
    }
}

fn validate_struct_cycles(structs: &[StructDef]) -> Result<(), String> {
    let graph: HashMap<String, Vec<String>> = structs
        .iter()
        .map(|st| {
            let mut deps = Vec::new();
            for (_, ty) in &st.fields {
                collect_struct_deps(ty, &mut deps);
            }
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

#[derive(Clone)]
struct LoopFrame {
    label: Option<String>,
    break_ty: Option<Ty>,
    is_loop_expr: bool,
}

#[derive(Clone)]
struct StaticInfo {
    var: VarInfo,
    vis: Vis,
    origin: String,
}

fn mod_prefix_of(name: &str) -> &str {
    match name.rfind("::") {
        Some(idx) => &name[..idx],
        None => "",
    }
}

pub struct Checker {
    fns: HashMap<String, FnInfo>,
    structs: HashMap<String, StructInfo>,
    statics: HashMap<String, StaticInfo>,
    enums: HashMap<String, EnumDef>,
    traits: HashMap<String, TraitDef>,
    methods: HashMap<(String, String), String>,
    trait_impls: HashMap<String, HashSet<String>>,
    generic_fns: HashMap<String, FnDef>,
    generic_structs: HashMap<String, StructDef>,
    instantiated_structs: RefCell<HashMap<String, StructDef>>,
    instantiated_fns: RefCell<Vec<FnDef>>,
    instantiated_fn_names: RefCell<HashSet<String>>,
    instantiated_fn_infos: RefCell<HashMap<String, FnInfo>>,
    python_imports: HashSet<String>,
    std_imports: HashSet<String>,
    error_span: Cell<Option<Span>>,
    error_origin: RefCell<Option<String>>,
    loop_depth: Cell<usize>,
    loop_stack: RefCell<Vec<LoopFrame>>,
    in_defer: Cell<bool>,
    in_timeout: Cell<bool>,
    in_spawn: Cell<bool>,
    in_pure: Cell<bool>,
    policy: SafetyPolicy,
    parallel_depth: Cell<usize>,
    tx_depth: Cell<usize>,
    current_mod: RefCell<String>,
    spawn_ret_stack: RefCell<Vec<Option<Ty>>>,
    moved_tasks: RefCell<HashSet<String>>,
}

fn strip_located(mut expr: &Expr) -> &Expr {
    while let Expr::Located(inner, _) = expr {
        expr = inner;
    }
    expr
}

fn strip_located_mut(mut expr: &mut Expr) -> &mut Expr {
    while matches!(expr, Expr::Located(_, _)) {
        if let Expr::Located(inner, _) = expr {
            expr = inner;
        }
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
        Expr::Field(base, _) | Expr::Index(base, _) | Expr::Deref(base) => field_root_var(base),
        _ => None,
    }
}

impl Checker {
    pub fn new() -> Self {
        let mut fns = HashMap::new();
        fns.insert(
            "print".into(),
            FnInfo {
                param_names: vec![],
                params: vec![],
                has_default: vec![],
                ret: Ty::Void,
                vis: Vis::Public,
                origin: "<builtin>".into(),
                is_pure: false,
            },
        );
        fns.insert(
            "println".into(),
            FnInfo {
                param_names: vec!["value".into()],
                params: vec![Ty::Str],
                has_default: vec![false],
                ret: Ty::Void,
                vis: Vis::Public,
                origin: "<builtin>".into(),
                is_pure: false,
            },
        );
        for (name, params, ret, is_pure) in [
            ("read_file", vec![Ty::Str], Ty::Str, false),
            ("write_file", vec![Ty::Str, Ty::Str], Ty::Bool, false),
            ("str_len", vec![Ty::Str], Ty::I64, true),
            ("str_byte_at", vec![Ty::Str, Ty::I64], Ty::I64, true),
            (
                "str_byte_at_fast",
                vec![Ty::Str, Ty::I64, Ty::I64],
                Ty::I64,
                true,
            ),
            ("str_slice", vec![Ty::Str, Ty::I64, Ty::I64], Ty::Str, true),
            ("str_concat", vec![Ty::Str, Ty::Str], Ty::Str, true),
            ("str_eq", vec![Ty::Str, Ty::Str], Ty::Bool, true),
            ("list_i64_new", vec![], Ty::I64, true),
            ("list_i64_push", vec![Ty::I64, Ty::I64], Ty::Void, true),
            ("list_i64_get", vec![Ty::I64, Ty::I64], Ty::I64, true),
            (
                "list_i64_set",
                vec![Ty::I64, Ty::I64, Ty::I64],
                Ty::Void,
                true,
            ),
            ("list_i64_len", vec![Ty::I64], Ty::I64, true),
            ("sleep_ms", vec![Ty::I64], Ty::Void, false),
        ] {
            let param_names = (0..params.len()).map(|i| format!("a{}", i)).collect();
            let has_default = vec![false; params.len()];
            fns.insert(
                name.into(),
                FnInfo {
                    param_names,
                    params,
                    has_default,
                    ret,
                    vis: Vis::Public,
                    origin: "<builtin>".into(),
                    is_pure,
                },
            );
        }

        Self {
            fns,
            structs: HashMap::new(),
            statics: HashMap::new(),
            enums: HashMap::new(),
            traits: HashMap::new(),
            methods: HashMap::new(),
            trait_impls: HashMap::new(),
            generic_fns: HashMap::new(),
            generic_structs: HashMap::new(),
            instantiated_structs: RefCell::new(HashMap::new()),
            instantiated_fns: RefCell::new(Vec::new()),
            instantiated_fn_names: RefCell::new(HashSet::new()),
            instantiated_fn_infos: RefCell::new(HashMap::new()),
            python_imports: HashSet::new(),
            std_imports: HashSet::new(),
            error_span: Cell::new(None),
            error_origin: RefCell::new(None),
            loop_depth: Cell::new(0),
            loop_stack: RefCell::new(Vec::new()),
            in_defer: Cell::new(false),
            in_timeout: Cell::new(false),
            in_spawn: Cell::new(false),
            in_pure: Cell::new(false),
            policy: SafetyPolicy::default(),
            parallel_depth: Cell::new(0),
            tx_depth: Cell::new(0),
            current_mod: RefCell::new(String::new()),
            spawn_ret_stack: RefCell::new(Vec::new()),
            moved_tasks: RefCell::new(HashSet::new()),
        }
    }

    pub fn with_policy(mut self, policy: SafetyPolicy) -> Self {
        self.policy = policy;
        self
    }

    fn is_mod_accessible(
        &self,
        sym_name: &str,
        vis: Vis,
        sym_origin: &str,
        caller_origin: &str,
    ) -> bool {
        if vis == Vis::Public || sym_origin == "<builtin>" || sym_origin == "<extern>" {
            return true;
        }
        if sym_origin != caller_origin {
            return false;
        }
        let sym_mod = mod_prefix_of(sym_name);
        if sym_mod.is_empty() {
            return true;
        }
        let cur = self.current_mod.borrow();
        *cur == sym_mod || cur.starts_with(&format!("{}::", sym_mod))
    }

    fn find_mod_candidate<F>(&self, name: &str, exists: F) -> Option<String>
    where
        F: Fn(&str) -> bool,
    {
        if exists(name) {
            return None;
        }
        let cur = self.current_mod.borrow().clone();
        if cur.is_empty() {
            return None;
        }
        let mut prefix: &str = &cur;
        loop {
            let cand = format!("{}::{}", prefix, name);
            if exists(&cand) {
                return Some(cand);
            }
            let idx = prefix.rfind("::")?;
            prefix = &prefix[..idx];
        }
    }

    fn lookup_var_mut_name(
        &self,
        name: &mut String,
        env: &HashMap<String, VarInfo>,
        origin: &str,
    ) -> Result<VarInfo, String> {
        if let Some(v) = env.get(name.as_str()) {
            return Ok(v.clone());
        }
        if let Some(cand) = self.find_mod_candidate(name, |c| self.statics.contains_key(c)) {
            *name = cand;
        }
        if let Some(st) = self.statics.get(name.as_str()) {
            if !self.is_mod_accessible(name, st.vis, &st.origin, origin) {
                return Err(format!("E0301: static `{}` is private", name));
            }
            return Ok(st.var.clone());
        }
        Err(format!("E0100: undefined variable `{}`", name))
    }

    fn lookup_var_ro(
        &self,
        name: &str,
        env: &HashMap<String, VarInfo>,
        origin: &str,
    ) -> Result<VarInfo, String> {
        let mut owned = name.to_string();
        self.lookup_var_mut_name(&mut owned, env, origin)
    }

    pub fn last_error_span(&self) -> Option<Span> {
        self.error_span.get()
    }

    pub fn last_error_origin(&self) -> Option<String> {
        self.error_origin.borrow().clone()
    }

    fn set_active_origin(&self, origin: &str) {
        if !origin.is_empty() {
            *self.error_origin.borrow_mut() = Some(origin.to_string());
        }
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
        let param_names = (0..params.len()).map(|i| format!("a{}", i)).collect();
        let has_default = vec![false; params.len()];
        self.fns.insert(
            name.into(),
            FnInfo {
                param_names,
                params,
                has_default,
                ret,
                vis: Vis::Public,
                origin: "<extern>".into(),
                is_pure: false,
            },
        );
        Ok(())
    }

    pub fn check(&mut self, p: &Program) -> Result<(), String> {
        let mut cloned = p.clone();
        self.check_program(&mut cloned)
    }

    fn require_std(&self, module: &str, feature: &str) -> Result<(), String> {
        if self.std_imports.contains(module) {
            return Ok(());
        }
        Err(format!(
            "E0504: `{}` requires `import std.{}`; add it at the top of the file",
            feature, module
        ))
    }

    fn is_json_serializable(&self, ty: &Ty, seen: &mut HashSet<String>) -> bool {
        match ty {
            Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str => true,
            Ty::List(elem) | Ty::Option(elem) => self.is_json_serializable(elem, seen),
            Ty::Tuple(elems) => elems.iter().all(|e| self.is_json_serializable(e, seen)),
            Ty::Struct(name) => {
                if !seen.insert(name.clone()) {
                    return true;
                }
                let ok = self.structs.get(name).is_some_and(|sd| {
                    sd.fields
                        .iter()
                        .all(|(_, ft)| self.is_json_serializable(ft, seen))
                });
                seen.remove(name);
                ok
            }
            _ => false,
        }
    }

    pub fn check_program(&mut self, p: &mut Program) -> Result<(), String> {
        self.error_span.set(None);
        self.python_imports.clear();
        self.std_imports.clear();
        self.error_span.set(None);
        *self.error_origin.borrow_mut() = None;
        self.in_timeout.set(false);
        self.in_spawn.set(false);
        self.in_pure.set(false);
        self.statics.clear();
        self.enums.clear();
        self.traits.clear();
        self.methods.clear();
        self.trait_impls.clear();
        self.generic_fns.clear();
        self.generic_structs.clear();
        self.instantiated_structs.borrow_mut().clear();
        self.instantiated_fns.borrow_mut().clear();
        self.instantiated_fn_names.borrow_mut().clear();
        self.instantiated_fn_infos.borrow_mut().clear();
        self.tx_depth.set(0);
        *self.current_mod.borrow_mut() = String::new();
        self.spawn_ret_stack.borrow_mut().clear();
        self.moved_tasks.borrow_mut().clear();

        for module in &p.python_imports {
            self.python_imports.insert(module.clone());
        }
        for module in &p.std_imports {
            self.std_imports.insert(module.clone());
        }

        // 1. Register enums & type aliases, detect alias cycles, resolve all types in Program.
        let mut alias_map: HashMap<String, Ty> = HashMap::new();
        for ta in &p.type_aliases {
            if alias_map.insert(ta.name.clone(), ta.ty.clone()).is_some() {
                return Err(format!("E0105: duplicate type alias `{}`", ta.name));
            }
        }
        let enum_names: HashSet<String> = p.enums.iter().map(|e| e.name.clone()).collect();
        self.resolve_program_types(p, &alias_map, &enum_names)?;

        for en in &p.enums {
            if self.enums.contains_key(&en.name) {
                return Err(format!("E0105: duplicate enum `{}`", en.name));
            }
            let mut vseen = HashSet::new();
            for v in &en.variants {
                if !vseen.insert(v.name.clone()) {
                    return Err(format!(
                        "E0106: duplicate variant `{}` in enum `{}`",
                        v.name, en.name
                    ));
                }
                for ft in &v.fields {
                    self.validate_type(ft, &en.origin, false)?;
                }
            }
            self.enums.insert(en.name.clone(), en.clone());
        }

        // 2. Register structs (generic vs concrete).
        for st in &p.structs {
            if !st.type_params.is_empty() {
                if self.generic_structs.contains_key(&st.name)
                    || self.structs.contains_key(&st.name)
                {
                    return Err(format!("E0105: duplicate struct `{}`", st.name));
                }
                self.generic_structs.insert(st.name.clone(), st.clone());
                continue;
            }
            if self.structs.contains_key(&st.name) {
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
        let concrete_structs: Vec<StructDef> = p
            .structs
            .iter()
            .filter(|s| s.type_params.is_empty())
            .cloned()
            .collect();
        validate_struct_cycles(&concrete_structs)?;

        // 3. Register traits and lower impls into functions.
        for tr in &p.traits {
            if self.traits.contains_key(&tr.name) {
                return Err(format!("E0105: duplicate trait `{}`", tr.name));
            }
            self.traits.insert(tr.name.clone(), tr.clone());
        }
        let mut lowered_impl_fns: Vec<FnDef> = Vec::new();
        for im in &p.impls {
            if let Some(ref tr_name) = im.trait_name {
                let tr = self
                    .traits
                    .get(tr_name)
                    .cloned()
                    .ok_or_else(|| format!("E0308: unknown trait `{}`", tr_name))?;
                let mut impl_map: HashMap<String, &FnDef> = HashMap::new();
                for m in &im.methods {
                    impl_map.insert(m.name.clone(), m);
                }
                for req in &tr.methods {
                    let Some(found) = impl_map.get(&req.name) else {
                        return Err(format!(
                            "E0308: `impl {} for {}` is missing method `{}`",
                            tr_name, im.target_name, req.name
                        ));
                    };
                    if found.params.len() != req.params.len() {
                        return Err(format!(
                            "E0308: method `{}` in `impl {} for {}` has {} params, expected {}",
                            req.name,
                            tr_name,
                            im.target_name,
                            found.params.len(),
                            req.params.len()
                        ));
                    }
                    let target_ty = match im.target_name.as_str() {
                        "i64" => Ty::I64,
                        "f64" => Ty::F64,
                        "bool" => Ty::Bool,
                        "str" => Ty::Str,
                        _ => Ty::Struct(im.target_name.clone()),
                    };
                    let mut self_map = HashMap::new();
                    self_map.insert("Self".to_string(), target_ty);
                    let expected_ret = subst_ty(&req.ret, &self_map);
                    if found.ret != expected_ret {
                        return Err(format!(
                            "E0308: method `{}` in `impl {} for {}` returns {:?}, expected {:?}",
                            req.name, tr_name, im.target_name, found.ret, expected_ret
                        ));
                    }
                }
                self.trait_impls
                    .entry(im.target_name.clone())
                    .or_default()
                    .insert(tr_name.clone());
            }
            for m in &im.methods {
                let mangled = format!("__impl_{}_{}", im.target_name, m.name);
                if self
                    .methods
                    .insert((im.target_name.clone(), m.name.clone()), mangled.clone())
                    .is_some()
                {
                    return Err(format!(
                        "E0102: duplicate method `{}` for `{}`",
                        m.name, im.target_name
                    ));
                }
                let mut f = m.clone();
                f.name = mangled;
                lowered_impl_fns.push(f);
            }
        }
        p.fns.extend(lowered_impl_fns);

        // 4. Validate concrete struct fields and register functions (generic vs concrete).
        for st in &p.structs {
            if !st.type_params.is_empty() {
                continue;
            }
            for (_, ty) in &st.fields {
                self.validate_type(ty, &st.origin, false)?;
            }
        }

        let mut concrete_fns = Vec::new();
        for f in p.fns.drain(..) {
            if !f.type_params.is_empty() {
                if self.generic_fns.contains_key(&f.name) || self.fns.contains_key(&f.name) {
                    return Err(format!("E0102: duplicate generic function `{}`", f.name));
                }
                self.generic_fns.insert(f.name.clone(), f);
                continue;
            }
            if !f.is_extern {
                for (_, ty) in &f.params {
                    self.validate_type(ty, &f.origin, false)?;
                }
                self.validate_type(&f.ret, &f.origin, true)?;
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
                        param_names: f.params.iter().map(|(n, _)| n.clone()).collect(),
                        params: f.params.iter().map(|(_, t)| t.clone()).collect(),
                        has_default: f.default_params.iter().map(|d| d.is_some()).collect(),
                        ret: f.ret.clone(),
                        vis: f.vis,
                        origin: f.origin.clone(),
                        is_pure: f.is_pure,
                    },
                );
            }
            concrete_fns.push(f);
        }

        // 4b. Register & type-check top-level statics.
        for st in &mut p.statics {
            self.set_active_origin(&st.origin);
            if self.statics.contains_key(&st.name) {
                return Err(format!("E0104: duplicate static `{}`", st.name));
            }
            *self.current_mod.borrow_mut() = mod_prefix_of(&st.name).to_string();
            if let Some(ref mut ann) = st.ty {
                self.resolve_ty_in_place(ann, &st.origin)?;
            }
            let empty_env = HashMap::new();
            let it = self.check_expr_expected(
                &mut st.init,
                &empty_env,
                &st.origin,
                st.ty.as_ref(),
                &Ty::Void,
            )?;
            let final_ty = st.ty.clone().unwrap_or(it.clone());
            if final_ty == Ty::Void {
                return Err(format!("E0308: static `{}` cannot have type void", st.name));
            }
            if !ty_assignable(&final_ty, &it) {
                self.mark_error_span(expr_span(&st.init));
                return Err(format!(
                    "E0308: static `{}` is declared as {:?}, but its initializer has type {:?}",
                    st.name, final_ty, it
                ));
            }
            st.ty = Some(final_ty.clone());
            self.statics.insert(
                st.name.clone(),
                StaticInfo {
                    var: VarInfo {
                        ty: final_ty,
                        mutable: st.mut_,
                    },
                    vis: st.vis,
                    origin: st.origin.clone(),
                },
            );
            *self.current_mod.borrow_mut() = String::new();
        }

        // 5. Type-check concrete functions & monomorphize generics on demand.
        let mut idx = 0usize;
        while idx < concrete_fns.len() {
            let mut f = concrete_fns[idx].clone();
            if !f.is_extern {
                self.check_fn_body(&mut f)?;
                concrete_fns[idx] = f;
            }
            let new_insts: Vec<FnDef> = self.instantiated_fns.borrow_mut().drain(..).collect();
            concrete_fns.extend(new_insts);
            idx += 1;
        }

        // 6. Type-check `test` blocks (always checked even in normal builds).
        for t in &mut p.tests {
            self.set_active_origin(&t.origin);
            *self.current_mod.borrow_mut() = mod_prefix_of(&t.name).to_string();
            let mut env = HashMap::new();
            let res = self.check_block(&mut t.body, &mut env, &Ty::Void, &t.origin, false);
            *self.current_mod.borrow_mut() = String::new();
            res?;
            let new_insts: Vec<FnDef> = self.instantiated_fns.borrow_mut().drain(..).collect();
            for mut nf in new_insts {
                self.check_fn_body(&mut nf)?;
                concrete_fns.push(nf);
            }
        }

        p.fns = concrete_fns;
        p.structs.retain(|s| s.type_params.is_empty());
        for st in self.instantiated_structs.borrow().values() {
            p.structs.push(st.clone());
        }
        Ok(())
    }

    fn check_fn_body(&self, f: &mut FnDef) -> Result<(), String> {
        self.set_active_origin(&f.origin);
        let prev_mod = self.current_mod.borrow().clone();
        *self.current_mod.borrow_mut() = mod_prefix_of(&f.name).to_string();
        let res = self.check_fn_body_inner(f);
        *self.current_mod.borrow_mut() = prev_mod;
        res
    }

    fn check_fn_body_inner(&self, f: &mut FnDef) -> Result<(), String> {
        if f.memo_disk {
            self.require_std("fs", "memo_disk")?;
        }
        if f.cached {
            if f.name == "main" {
                return Err("E0308: `cache` cannot be applied to `main`".into());
            }
            if f.ret == Ty::Void {
                return Err(format!(
                    "E0308: `cache fn {}` must return a non-void value",
                    f.name
                ));
            }
            if f.params.is_empty() || f.params.len() > 2 {
                return Err(format!(
                    "E0308: `cache fn {}` requires 1 or 2 parameters, got {}",
                    f.name,
                    f.params.len()
                ));
            }
            for (pname, pty) in &f.params {
                if !matches!(pty, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str) {
                    return Err(format!(
                        "E0308: `cache fn {}` parameter `{}` must have type i64, f64, bool, or str, got {:?}",
                        f.name, pname, pty
                    ));
                }
            }
        }
        let mut env = HashMap::new();
        for (idx, (name, ty)) in f.params.iter().enumerate() {
            if *ty == Ty::Void {
                return Err(format!("E0308: parameter `{}` cannot have type void", name));
            }
            if env.contains_key(name) {
                return Err(format!("E0103: duplicate parameter `{}`", name));
            }
            if let Some(Some(def_expr)) = f.default_params.get_mut(idx) {
                let def_ty =
                    self.check_expr_expected(def_expr, &env, &f.origin, Some(ty), &f.ret)?;
                if !ty_assignable(ty, &def_ty) {
                    self.mark_error_span(expr_span(def_expr));
                    return Err(format!(
                        "E0308: default value for parameter `{}` has type {:?}, expected {:?}",
                        name, def_ty, ty
                    ));
                }
            }
            env.insert(
                name.clone(),
                VarInfo {
                    ty: ty.clone(),
                    mutable: false,
                },
            );
        }
        for req in &mut f.requires {
            let rt = self.check_expr_expected(req, &env, &f.origin, Some(&Ty::Bool), &f.ret)?;
            if rt != Ty::Bool {
                self.mark_error_span(expr_span(req));
                return Err(format!(
                    "E0401: `require` contract on `{}` must have type `bool`",
                    f.name
                ));
            }
        }
        if !f.ensures.is_empty() {
            let mut ensure_env = env.clone();
            if f.ret != Ty::Void {
                ensure_env.insert(
                    "result".into(),
                    VarInfo {
                        ty: f.ret.clone(),
                        mutable: false,
                    },
                );
            }
            for ens in &mut f.ensures {
                let et =
                    self.check_expr_expected(ens, &ensure_env, &f.origin, Some(&Ty::Bool), &f.ret)?;
                if et != Ty::Bool {
                    self.mark_error_span(expr_span(ens));
                    return Err(format!(
                        "E0401: `ensure` contract on `{}` must have type `bool`",
                        f.name
                    ));
                }
            }
        }
        let prev_pure = self.in_pure.get();
        if f.is_pure {
            self.in_pure.set(true);
        }
        let body_res = self.check_block(&mut f.body, &mut env, &f.ret, &f.origin, false);
        self.in_pure.set(prev_pure);
        let returns = body_res?;
        if f.ret != Ty::Void && !returns {
            return Err(format!(
                "E0400: function `{}` does not return a value on every reachable path",
                f.name
            ));
        }
        Ok(())
    }

    fn resolve_ty_with_aliases(
        &self,
        ty: &Ty,
        alias_map: &HashMap<String, Ty>,
        enum_names: &HashSet<String>,
        visiting: &mut HashSet<String>,
    ) -> Result<Ty, String> {
        match ty {
            Ty::Struct(name) => {
                if let Some(target) = alias_map.get(name) {
                    if !visiting.insert(name.clone()) {
                        return Err(format!("E0308: cyclic type alias `{}`", name));
                    }
                    let res =
                        self.resolve_ty_with_aliases(target, alias_map, enum_names, visiting)?;
                    visiting.remove(name);
                    Ok(res)
                } else if enum_names.contains(name) {
                    Ok(Ty::Enum(name.clone()))
                } else {
                    Ok(Ty::Struct(name.clone()))
                }
            }
            Ty::GenericStruct(name, args) => {
                let mut resolved_args = Vec::with_capacity(args.len());
                for a in args {
                    resolved_args
                        .push(self.resolve_ty_with_aliases(a, alias_map, enum_names, visiting)?);
                }
                Ok(Ty::GenericStruct(name.clone(), resolved_args))
            }
            Ty::List(inner) => Ok(Ty::List(Box::new(
                self.resolve_ty_with_aliases(inner, alias_map, enum_names, visiting)?,
            ))),
            Ty::Option(inner) => Ok(Ty::Option(Box::new(
                self.resolve_ty_with_aliases(inner, alias_map, enum_names, visiting)?,
            ))),
            Ty::Result(ok, err) => Ok(Ty::Result(
                Box::new(self.resolve_ty_with_aliases(ok, alias_map, enum_names, visiting)?),
                Box::new(self.resolve_ty_with_aliases(err, alias_map, enum_names, visiting)?),
            )),
            Ty::Ref(inner) => Ok(Ty::Ref(Box::new(
                self.resolve_ty_with_aliases(inner, alias_map, enum_names, visiting)?,
            ))),
            Ty::MutRef(inner) => Ok(Ty::MutRef(Box::new(
                self.resolve_ty_with_aliases(inner, alias_map, enum_names, visiting)?,
            ))),
            Ty::Task(inner) => Ok(Ty::Task(Box::new(
                self.resolve_ty_with_aliases(inner, alias_map, enum_names, visiting)?,
            ))),
            Ty::Tuple(elems) => {
                let mut out = Vec::with_capacity(elems.len());
                for e in elems {
                    out.push(self.resolve_ty_with_aliases(e, alias_map, enum_names, visiting)?);
                }
                Ok(Ty::Tuple(out))
            }
            Ty::Union(variants) => {
                let mut flat = Vec::new();
                for v in variants {
                    let rv = self.resolve_ty_with_aliases(v, alias_map, enum_names, visiting)?;
                    if let Ty::Union(inner) = rv {
                        for iv in inner {
                            if !flat.contains(&iv) {
                                flat.push(iv);
                            }
                        }
                    } else if !flat.contains(&rv) {
                        flat.push(rv);
                    }
                }
                if flat.len() == 1 {
                    Ok(flat.into_iter().next().unwrap())
                } else {
                    Ok(Ty::Union(flat))
                }
            }
            other => Ok(other.clone()),
        }
    }

    fn resolve_stmt_types(
        &self,
        s: &mut Stmt,
        alias_map: &HashMap<String, Ty>,
        enum_names: &HashSet<String>,
        tp_names: &HashSet<String>,
    ) -> Result<(), String> {
        let rty = |t: &mut Ty| -> Result<(), String> {
            let mut visiting = HashSet::new();
            *t = self.resolve_ty_with_aliases(t, alias_map, enum_names, &mut visiting)?;
            Self::mark_type_params(t, tp_names);
            Ok(())
        };
        match s {
            Stmt::Let {
                ty: Some(t), init, ..
            }
            | Stmt::LetTuple {
                ty: Some(t), init, ..
            } => {
                rty(t)?;
                self.resolve_expr_types(init, alias_map, enum_names, tp_names)?;
            }
            Stmt::Let { init, .. } | Stmt::LetTuple { init, .. } | Stmt::LetStruct { init, .. } => {
                self.resolve_expr_types(init, alias_map, enum_names, tp_names)?;
            }
            Stmt::Assign(_, e) | Stmt::Expr(e) => {
                self.resolve_expr_types(e, alias_map, enum_names, tp_names)?;
            }
            Stmt::FieldAssign(a, b) | Stmt::DerefAssign(a, b) => {
                self.resolve_expr_types(a, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(b, alias_map, enum_names, tp_names)?;
            }
            Stmt::IndexAssign(a, b, c) => {
                self.resolve_expr_types(a, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(b, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(c, alias_map, enum_names, tp_names)?;
            }
            Stmt::Return(Some(e)) | Stmt::Break { value: Some(e), .. } => {
                self.resolve_expr_types(e, alias_map, enum_names, tp_names)?;
            }
            Stmt::If(c, t, e) => {
                self.resolve_expr_types(c, alias_map, enum_names, tp_names)?;
                for st in t {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
                for st in e {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::While(c, b)
            | Stmt::Guard {
                cond: c,
                else_body: b,
            } => {
                self.resolve_expr_types(c, alias_map, enum_names, tp_names)?;
                for st in b {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::For {
                start, end, body, ..
            }
            | Stmt::ParallelFor {
                start, end, body, ..
            } => {
                self.resolve_expr_types(start, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(end, alias_map, enum_names, tp_names)?;
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::ForEach { iter, body, .. } => {
                self.resolve_expr_types(iter, alias_map, enum_names, tp_names)?;
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Labeled(_, inner) => {
                self.resolve_stmt_types(inner, alias_map, enum_names, tp_names)?;
            }
            Stmt::Defer(body) => {
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Repeat { count: e, body } | Stmt::Bench { label: e, body } => {
                self.resolve_expr_types(e, alias_map, enum_names, tp_names)?;
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Trace(body) => {
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Batch {
                source, size, body, ..
            } => {
                self.resolve_expr_types(source, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(size, alias_map, enum_names, tp_names)?;
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::TensorDecl { values, .. } => {
                self.resolve_expr_types(values, alias_map, enum_names, tp_names)?;
            }
            Stmt::MatrixDecl { rows, .. } => {
                for row in rows {
                    for cell in row {
                        self.resolve_expr_types(cell, alias_map, enum_names, tp_names)?;
                    }
                }
            }
            Stmt::ForeignBlock {
                env_args,
                timeout_ms,
                ..
            } => {
                for (_, val) in env_args {
                    self.resolve_expr_types(val, alias_map, enum_names, tp_names)?;
                }
                if let Some(t) = timeout_ms {
                    self.resolve_expr_types(t, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Sandbox(body) => {
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Require(c) | Stmt::Ensure(c) | Stmt::Invariant(c) => {
                self.resolve_expr_types(c, alias_map, enum_names, tp_names)?;
            }
            Stmt::With {
                init,
                cleanup,
                body,
                ..
            } => {
                self.resolve_expr_types(init, alias_map, enum_names, tp_names)?;
                for st in cleanup {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Lock { body, .. } | Stmt::Once(body) => {
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Checkpoint { every, body, .. } => {
                if let Some(ev) = every {
                    self.resolve_expr_types(ev, alias_map, enum_names, tp_names)?;
                }
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                self.resolve_expr_types(time_ms, alias_map, enum_names, tp_names)?;
                if let Some(mm) = mem_mb {
                    self.resolve_expr_types(mm, alias_map, enum_names, tp_names)?;
                }
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
                for st in else_body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                self.resolve_expr_types(ms, alias_map, enum_names, tp_names)?;
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
                for st in else_body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Transaction { body, else_body } => {
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
                for st in else_body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Stmt::Rollback => {}
            _ => {}
        }
        Ok(())
    }

    fn resolve_expr_types(
        &self,
        e: &mut Expr,
        alias_map: &HashMap<String, Ty>,
        enum_names: &HashSet<String>,
        tp_names: &HashSet<String>,
    ) -> Result<(), String> {
        let rty = |t: &mut Ty| -> Result<(), String> {
            let mut visiting = HashSet::new();
            *t = self.resolve_ty_with_aliases(t, alias_map, enum_names, &mut visiting)?;
            Self::mark_type_params(t, tp_names);
            Ok(())
        };
        match e {
            Expr::Located(inner, _) => {
                self.resolve_expr_types(inner, alias_map, enum_names, tp_names)?
            }
            Expr::GenericCall(_, targs, args) => {
                for t in targs {
                    rty(t)?;
                }
                for a in args {
                    self.resolve_expr_types(&mut a.value, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::GenericStructInit(_, targs, fields) => {
                for t in targs {
                    rty(t)?;
                }
                for (_, v) in fields {
                    self.resolve_expr_types(v, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::Call(_, args) => {
                for a in args {
                    self.resolve_expr_types(&mut a.value, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::StructInit(_, fields) => {
                for (_, v) in fields {
                    self.resolve_expr_types(v, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::Array(xs)
            | Expr::Tuple(xs)
            | Expr::PythonCall { args: xs, .. }
            | Expr::EnumInit { args: xs, .. } => {
                for x in xs {
                    self.resolve_expr_types(x, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::MethodCall(recv, _, args) => {
                self.resolve_expr_types(recv, alias_map, enum_names, tp_names)?;
                for a in args {
                    self.resolve_expr_types(a, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::Cast(value, target) => {
                self.resolve_expr_types(value, alias_map, enum_names, tp_names)?;
                rty(target)?;
            }
            Expr::Spread(x)
            | Expr::Not(x)
            | Expr::Neg(x)
            | Expr::Field(x, _)
            | Expr::OptField(x, _)
            | Expr::Ok(x)
            | Expr::Err(x)
            | Expr::Ref(x)
            | Expr::MutRef(x)
            | Expr::Deref(x)
            | Expr::Try(x) => {
                self.resolve_expr_types(x, alias_map, enum_names, tp_names)?;
            }
            Expr::Index(a, b)
            | Expr::Bin(a, _, b)
            | Expr::NullCoalesce(a, b)
            | Expr::Range {
                start: a, end: b, ..
            } => {
                self.resolve_expr_types(a, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(b, alias_map, enum_names, tp_names)?;
            }
            Expr::Slice(a, b, c, _) | Expr::Ternary(a, b, c) => {
                self.resolve_expr_types(a, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(b, alias_map, enum_names, tp_names)?;
                self.resolve_expr_types(c, alias_map, enum_names, tp_names)?;
            }
            Expr::Match(scrut, arms) => {
                self.resolve_expr_types(scrut, alias_map, enum_names, tp_names)?;
                for arm in arms {
                    if let Some(g) = &mut arm.guard {
                        self.resolve_expr_types(g, alias_map, enum_names, tp_names)?;
                    }
                    self.resolve_expr_types(&mut arm.value, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::Loop { body, .. } => {
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::Spawn { body, expr } => {
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
                if let Some(ex) = expr {
                    self.resolve_expr_types(ex, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::Join(inner) => {
                self.resolve_expr_types(inner, alias_map, enum_names, tp_names)?;
            }
            Expr::Grad { at, body, .. } => {
                self.resolve_expr_types(at, alias_map, enum_names, tp_names)?;
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::ParMap { iter, body, .. } => {
                self.resolve_expr_types(iter, alias_map, enum_names, tp_names)?;
                for st in body {
                    self.resolve_stmt_types(st, alias_map, enum_names, tp_names)?;
                }
            }
            Expr::CaptureForeign {
                env_args,
                ret_ty,
                timeout_ms,
                ..
            } => {
                for (_, val) in env_args {
                    self.resolve_expr_types(val, alias_map, enum_names, tp_names)?;
                }
                if let Some(t) = ret_ty {
                    rty(t)?;
                }
                if let Some(t) = timeout_ms {
                    self.resolve_expr_types(t, alias_map, enum_names, tp_names)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn mark_type_params(ty: &mut Ty, tp_names: &HashSet<String>) {
        if tp_names.is_empty() {
            return;
        }
        match ty {
            Ty::Struct(name) if tp_names.contains(name) => {
                *ty = Ty::TypeParam(name.clone());
            }
            Ty::GenericStruct(_, args) => {
                for a in args {
                    Self::mark_type_params(a, tp_names);
                }
            }
            Ty::List(inner)
            | Ty::Option(inner)
            | Ty::Ref(inner)
            | Ty::MutRef(inner)
            | Ty::Task(inner) => {
                Self::mark_type_params(inner, tp_names);
            }
            Ty::Result(ok, err) => {
                Self::mark_type_params(ok, tp_names);
                Self::mark_type_params(err, tp_names);
            }
            Ty::Tuple(elems) | Ty::Union(elems) => {
                for e in elems {
                    Self::mark_type_params(e, tp_names);
                }
            }
            _ => {}
        }
    }

    fn resolve_program_types(
        &self,
        p: &mut Program,
        alias_map: &HashMap<String, Ty>,
        enum_names: &HashSet<String>,
    ) -> Result<(), String> {
        for st in &mut p.structs {
            let tp: HashSet<String> = st.type_params.iter().map(|g| g.name.clone()).collect();
            for (_, ty) in &mut st.fields {
                let mut visiting = HashSet::new();
                *ty = self.resolve_ty_with_aliases(ty, alias_map, enum_names, &mut visiting)?;
                Self::mark_type_params(ty, &tp);
            }
        }
        for en in &mut p.enums {
            for v in &mut en.variants {
                for ty in &mut v.fields {
                    let mut visiting = HashSet::new();
                    *ty = self.resolve_ty_with_aliases(ty, alias_map, enum_names, &mut visiting)?;
                }
            }
        }
        for tr in &mut p.traits {
            for m in &mut tr.methods {
                for (_, ty) in &mut m.params {
                    let mut visiting = HashSet::new();
                    *ty = self.resolve_ty_with_aliases(ty, alias_map, enum_names, &mut visiting)?;
                }
                let mut visiting = HashSet::new();
                m.ret =
                    self.resolve_ty_with_aliases(&m.ret, alias_map, enum_names, &mut visiting)?;
            }
        }
        for im in &mut p.impls {
            for m in &mut im.methods {
                let tp: HashSet<String> = m.type_params.iter().map(|g| g.name.clone()).collect();
                for (_, ty) in &mut m.params {
                    let mut visiting = HashSet::new();
                    *ty = self.resolve_ty_with_aliases(ty, alias_map, enum_names, &mut visiting)?;
                    Self::mark_type_params(ty, &tp);
                }
                let mut visiting = HashSet::new();
                m.ret =
                    self.resolve_ty_with_aliases(&m.ret, alias_map, enum_names, &mut visiting)?;
                Self::mark_type_params(&mut m.ret, &tp);
                for req in &mut m.requires {
                    self.resolve_expr_types(req, alias_map, enum_names, &tp)?;
                }
                for ens in &mut m.ensures {
                    self.resolve_expr_types(ens, alias_map, enum_names, &tp)?;
                }
                for st in &mut m.body {
                    self.resolve_stmt_types(st, alias_map, enum_names, &tp)?;
                }
            }
        }
        for f in &mut p.fns {
            let tp: HashSet<String> = f.type_params.iter().map(|g| g.name.clone()).collect();
            for (_, ty) in &mut f.params {
                let mut visiting = HashSet::new();
                *ty = self.resolve_ty_with_aliases(ty, alias_map, enum_names, &mut visiting)?;
                Self::mark_type_params(ty, &tp);
            }
            for d in f.default_params.iter_mut().flatten() {
                self.resolve_expr_types(d, alias_map, enum_names, &tp)?;
            }
            let mut visiting = HashSet::new();
            f.ret = self.resolve_ty_with_aliases(&f.ret, alias_map, enum_names, &mut visiting)?;
            Self::mark_type_params(&mut f.ret, &tp);
            for req in &mut f.requires {
                self.resolve_expr_types(req, alias_map, enum_names, &tp)?;
            }
            for ens in &mut f.ensures {
                self.resolve_expr_types(ens, alias_map, enum_names, &tp)?;
            }
            for st in &mut f.body {
                self.resolve_stmt_types(st, alias_map, enum_names, &tp)?;
            }
        }
        let empty_tp = HashSet::new();
        for st in &mut p.statics {
            if let Some(ref mut ty) = st.ty {
                let mut visiting = HashSet::new();
                *ty = self.resolve_ty_with_aliases(ty, alias_map, enum_names, &mut visiting)?;
            }
            self.resolve_expr_types(&mut st.init, alias_map, enum_names, &empty_tp)?;
        }
        for t in &mut p.tests {
            for st in &mut t.body {
                self.resolve_stmt_types(st, alias_map, enum_names, &empty_tp)?;
            }
        }
        Ok(())
    }

    fn check_trait_bounds(&self, param: &GenericParam, concrete: &Ty) -> Result<(), String> {
        for bound in &param.bounds {
            let satisfied = match bound.as_str() {
                "Numeric" => matches!(concrete, Ty::I64 | Ty::F64),
                "Equatable" => matches!(concrete, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str),
                "Printable" => {
                    matches!(concrete, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Any)
                        || match concrete {
                            Ty::Struct(n) | Ty::Enum(n) => self
                                .trait_impls
                                .get(n)
                                .is_some_and(|s| s.contains("Printable")),
                            _ => false,
                        }
                }
                other => {
                    let tname = match concrete {
                        Ty::I64 => "i64",
                        Ty::F64 => "f64",
                        Ty::Bool => "bool",
                        Ty::Str => "str",
                        Ty::Struct(n) | Ty::Enum(n) => n.as_str(),
                        _ => "",
                    };
                    self.trait_impls
                        .get(tname)
                        .is_some_and(|s| s.contains(other))
                }
            };
            if !satisfied {
                return Err(format!(
                    "E0308: type `{:?}` does not satisfy constraint `{}` for type parameter `{}`",
                    concrete, bound, param.name
                ));
            }
        }
        Ok(())
    }

    fn instantiate_struct(&self, name: &str, type_args: &[Ty]) -> Result<String, String> {
        let gdef = self
            .generic_structs
            .get(name)
            .ok_or_else(|| format!("E0308: unknown generic struct `{}`", name))?;
        if gdef.type_params.len() != type_args.len() {
            return Err(format!(
                "E0308: generic struct `{}` expects {} type arguments, got {}",
                name,
                gdef.type_params.len(),
                type_args.len()
            ));
        }
        let mut map = HashMap::new();
        for (gp, concrete) in gdef.type_params.iter().zip(type_args.iter()) {
            self.check_trait_bounds(gp, concrete)?;
            map.insert(gp.name.clone(), concrete.clone());
        }
        let parts: Vec<String> = type_args
            .iter()
            .map(|t| {
                let m = ty_mangle(t);
                format!("{}_{}", m.len(), m)
            })
            .collect();
        let mangled = format!("{}__{}", name, parts.join("__"));
        if !self.instantiated_structs.borrow().contains_key(&mangled) {
            let fields: Vec<(String, Ty)> = gdef
                .fields
                .iter()
                .map(|(fnm, ft)| (fnm.clone(), subst_ty(ft, &map)))
                .collect();
            let st_def = StructDef {
                name: mangled.clone(),
                vis: gdef.vis,
                origin: gdef.origin.clone(),
                type_params: Vec::new(),
                fields,
            };
            self.instantiated_structs
                .borrow_mut()
                .insert(mangled.clone(), st_def);
        }
        Ok(mangled)
    }

    fn subst_stmt(&self, s: &mut Stmt, map: &HashMap<String, Ty>) {
        match s {
            Stmt::Let {
                ty: Some(t), init, ..
            }
            | Stmt::LetTuple {
                ty: Some(t), init, ..
            } => {
                *t = subst_ty(t, map);
                self.subst_expr(init, map);
            }
            Stmt::Let { init, .. } | Stmt::LetTuple { init, .. } | Stmt::LetStruct { init, .. } => {
                self.subst_expr(init, map);
            }
            Stmt::Assign(_, e) | Stmt::Expr(e) => self.subst_expr(e, map),
            Stmt::FieldAssign(a, b) | Stmt::DerefAssign(a, b) => {
                self.subst_expr(a, map);
                self.subst_expr(b, map);
            }
            Stmt::IndexAssign(a, b, c) => {
                self.subst_expr(a, map);
                self.subst_expr(b, map);
                self.subst_expr(c, map);
            }
            Stmt::Return(Some(e)) | Stmt::Break { value: Some(e), .. } => self.subst_expr(e, map),
            Stmt::If(c, t, e) => {
                self.subst_expr(c, map);
                for st in t {
                    self.subst_stmt(st, map);
                }
                for st in e {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::While(c, b)
            | Stmt::Guard {
                cond: c,
                else_body: b,
            } => {
                self.subst_expr(c, map);
                for st in b {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::For {
                start, end, body, ..
            }
            | Stmt::ParallelFor {
                start, end, body, ..
            } => {
                self.subst_expr(start, map);
                self.subst_expr(end, map);
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::ForEach { iter, body, .. } => {
                self.subst_expr(iter, map);
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Labeled(_, inner) => self.subst_stmt(inner, map),
            Stmt::Defer(body) => {
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Repeat { count: e, body } | Stmt::Bench { label: e, body } => {
                self.subst_expr(e, map);
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Trace(body) => {
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Batch {
                source, size, body, ..
            } => {
                self.subst_expr(source, map);
                self.subst_expr(size, map);
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::TensorDecl { values, .. } => {
                self.subst_expr(values, map);
            }
            Stmt::MatrixDecl { rows, .. } => {
                for row in rows {
                    for cell in row {
                        self.subst_expr(cell, map);
                    }
                }
            }
            Stmt::ForeignBlock {
                env_args,
                timeout_ms,
                ..
            } => {
                for (_, val) in env_args {
                    self.subst_expr(val, map);
                }
                if let Some(t) = timeout_ms {
                    self.subst_expr(t, map);
                }
            }
            Stmt::Sandbox(body) => {
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Require(c) | Stmt::Ensure(c) | Stmt::Invariant(c) => {
                self.subst_expr(c, map);
            }
            Stmt::With {
                init,
                cleanup,
                body,
                ..
            } => {
                self.subst_expr(init, map);
                for st in cleanup {
                    self.subst_stmt(st, map);
                }
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Lock { body, .. } | Stmt::Once(body) => {
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Checkpoint { every, body, .. } => {
                if let Some(ev) = every {
                    self.subst_expr(ev, map);
                }
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                self.subst_expr(time_ms, map);
                if let Some(mm) = mem_mb {
                    self.subst_expr(mm, map);
                }
                for st in body {
                    self.subst_stmt(st, map);
                }
                for st in else_body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                self.subst_expr(ms, map);
                for st in body {
                    self.subst_stmt(st, map);
                }
                for st in else_body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Transaction { body, else_body } => {
                for st in body {
                    self.subst_stmt(st, map);
                }
                for st in else_body {
                    self.subst_stmt(st, map);
                }
            }
            Stmt::Rollback => {}
            _ => {}
        }
    }

    fn subst_expr(&self, e: &mut Expr, map: &HashMap<String, Ty>) {
        match e {
            Expr::Located(inner, _) => self.subst_expr(inner, map),
            Expr::GenericCall(_, targs, args) => {
                for t in targs {
                    *t = subst_ty(t, map);
                }
                for a in args {
                    self.subst_expr(&mut a.value, map);
                }
            }
            Expr::GenericStructInit(_, targs, fields) => {
                for t in targs {
                    *t = subst_ty(t, map);
                }
                for (_, v) in fields {
                    self.subst_expr(v, map);
                }
            }
            Expr::Call(_, args) => {
                for a in args {
                    self.subst_expr(&mut a.value, map);
                }
            }
            Expr::StructInit(_, fields) => {
                for (_, v) in fields {
                    self.subst_expr(v, map);
                }
            }
            Expr::Array(xs)
            | Expr::Tuple(xs)
            | Expr::PythonCall { args: xs, .. }
            | Expr::EnumInit { args: xs, .. } => {
                for x in xs {
                    self.subst_expr(x, map);
                }
            }
            Expr::MethodCall(recv, _, args) => {
                self.subst_expr(recv, map);
                for a in args {
                    self.subst_expr(a, map);
                }
            }
            Expr::Cast(value, target) => {
                self.subst_expr(value, map);
                *target = subst_ty(target, map);
            }
            Expr::Spread(x)
            | Expr::Not(x)
            | Expr::Neg(x)
            | Expr::Field(x, _)
            | Expr::OptField(x, _)
            | Expr::Ok(x)
            | Expr::Err(x)
            | Expr::Ref(x)
            | Expr::MutRef(x)
            | Expr::Deref(x)
            | Expr::Try(x) => self.subst_expr(x, map),
            Expr::Index(a, b)
            | Expr::Bin(a, _, b)
            | Expr::NullCoalesce(a, b)
            | Expr::Range {
                start: a, end: b, ..
            } => {
                self.subst_expr(a, map);
                self.subst_expr(b, map);
            }
            Expr::Slice(a, b, c, _) | Expr::Ternary(a, b, c) => {
                self.subst_expr(a, map);
                self.subst_expr(b, map);
                self.subst_expr(c, map);
            }
            Expr::Match(scrut, arms) => {
                self.subst_expr(scrut, map);
                for arm in arms {
                    if let Some(g) = &mut arm.guard {
                        self.subst_expr(g, map);
                    }
                    self.subst_expr(&mut arm.value, map);
                }
            }
            Expr::Loop { body, .. } => {
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Expr::Spawn { body, expr } => {
                for st in body {
                    self.subst_stmt(st, map);
                }
                if let Some(ex) = expr {
                    self.subst_expr(ex, map);
                }
            }
            Expr::Join(inner) => self.subst_expr(inner, map),
            Expr::Grad { at, body, .. } => {
                self.subst_expr(at, map);
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Expr::ParMap { iter, body, .. } => {
                self.subst_expr(iter, map);
                for st in body {
                    self.subst_stmt(st, map);
                }
            }
            Expr::CaptureForeign {
                env_args,
                ret_ty,
                timeout_ms,
                ..
            } => {
                for (_, val) in env_args {
                    self.subst_expr(val, map);
                }
                if let Some(t) = ret_ty {
                    *t = subst_ty(t, map);
                }
                if let Some(t) = timeout_ms {
                    self.subst_expr(t, map);
                }
            }
            _ => {}
        }
    }

    fn instantiate_fn(&self, name: &str, type_args: &[Ty]) -> Result<(String, FnInfo), String> {
        let gdef = self
            .generic_fns
            .get(name)
            .ok_or_else(|| format!("E0101: undefined generic function `{}`", name))?;
        if gdef.type_params.len() != type_args.len() {
            return Err(format!(
                "E0308: generic function `{}` expects {} type arguments, got {}",
                name,
                gdef.type_params.len(),
                type_args.len()
            ));
        }
        let mut map = HashMap::new();
        for (gp, concrete) in gdef.type_params.iter().zip(type_args.iter()) {
            self.check_trait_bounds(gp, concrete)?;
            map.insert(gp.name.clone(), concrete.clone());
        }
        let parts: Vec<String> = type_args
            .iter()
            .map(|t| {
                let m = ty_mangle(t);
                format!("{}_{}", m.len(), m)
            })
            .collect();
        let mangled = format!("{}__{}", name, parts.join("__"));
        let mut new_fn = gdef.clone();
        new_fn.name = mangled.clone();
        new_fn.type_params.clear();
        for (_, pt) in &mut new_fn.params {
            *pt = subst_ty(pt, &map);
        }
        new_fn.ret = subst_ty(&new_fn.ret, &map);
        for d in new_fn.default_params.iter_mut().flatten() {
            self.subst_expr(d, &map);
        }
        for req in &mut new_fn.requires {
            self.subst_expr(req, &map);
        }
        for ens in &mut new_fn.ensures {
            self.subst_expr(ens, &map);
        }
        for st in &mut new_fn.body {
            self.subst_stmt(st, &map);
        }
        let info = FnInfo {
            param_names: new_fn.params.iter().map(|(n, _)| n.clone()).collect(),
            params: new_fn.params.iter().map(|(_, t)| t.clone()).collect(),
            has_default: new_fn.default_params.iter().map(|d| d.is_some()).collect(),
            ret: new_fn.ret.clone(),
            vis: new_fn.vis,
            origin: new_fn.origin.clone(),
            is_pure: new_fn.is_pure,
        };
        if self
            .instantiated_fn_names
            .borrow_mut()
            .insert(mangled.clone())
        {
            self.instantiated_fn_infos
                .borrow_mut()
                .insert(mangled.clone(), info.clone());
            self.instantiated_fns.borrow_mut().push(new_fn);
        }
        Ok((mangled, info))
    }

    fn validate_type(&self, ty: &Ty, origin: &str, allow_void: bool) -> Result<(), String> {
        match ty {
            Ty::Void if !allow_void => {
                Err("E0308: void is not allowed in this type position".into())
            }
            Ty::Struct(name) => {
                if self.generic_structs.contains_key(name) {
                    return Err(format!(
                        "E0308: generic struct `{}` requires type arguments",
                        name
                    ));
                }
                let info = self
                    .structs
                    .get(name)
                    .ok_or_else(|| format!("E0308: unknown struct type `{}`", name))?;
                if info.vis == Vis::Private && info.origin != origin {
                    return Err(format!("E0301: struct `{}` is private", name));
                }
                Ok(())
            }
            Ty::GenericStruct(name, args) => {
                let gdef = self
                    .generic_structs
                    .get(name)
                    .ok_or_else(|| format!("E0308: unknown generic struct `{}`", name))?;
                if gdef.type_params.len() != args.len() {
                    return Err(format!(
                        "E0308: generic struct `{}` expects {} type arguments, got {}",
                        name,
                        gdef.type_params.len(),
                        args.len()
                    ));
                }
                for a in args {
                    self.validate_type(a, origin, false)?;
                }
                Ok(())
            }
            Ty::Enum(name) => {
                let en = self
                    .enums
                    .get(name)
                    .ok_or_else(|| format!("E0308: unknown enum `{}`", name))?;
                if en.vis == Vis::Private && en.origin != origin {
                    return Err(format!("E0301: enum `{}` is private", name));
                }
                Ok(())
            }
            Ty::Option(inner) | Ty::List(inner) | Ty::Ref(inner) | Ty::MutRef(inner) => {
                self.validate_type(inner, origin, false)
            }
            Ty::Task(inner) => self.validate_type(inner, origin, true),
            Ty::Result(ok, err) => {
                self.validate_type(ok, origin, false)?;
                self.validate_type(err, origin, false)
            }
            Ty::Tuple(elems) | Ty::Union(elems) => {
                for elem in elems {
                    self.validate_type(elem, origin, false)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn check_block(
        &self,
        b: &mut [Stmt],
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

    fn stmt_diverges(s: &Stmt) -> bool {
        match s {
            Stmt::Return(_) | Stmt::Break { .. } | Stmt::Continue { .. } => true,
            Stmt::Expr(e) => {
                matches!(strip_located(e), Expr::Call(name, _) if name == "panic")
            }
            Stmt::If(_, then_b, else_b) => {
                !else_b.is_empty()
                    && then_b.iter().any(Self::stmt_diverges)
                    && else_b.iter().any(Self::stmt_diverges)
            }
            Stmt::Bench { body, .. } | Stmt::Trace(body) => body.iter().any(Self::stmt_diverges),
            _ => false,
        }
    }

    fn resolve_ty_in_place(&self, ty: &mut Ty, origin: &str) -> Result<(), String> {
        if let Ty::Struct(name) = ty {
            if let Some(cand) = self.find_mod_candidate(name, |c| {
                self.structs.contains_key(c) || self.generic_structs.contains_key(c)
            }) {
                *name = cand;
            }
        }
        if let Ty::Task(inner) = ty {
            if **inner != Ty::Void {
                self.resolve_ty_in_place(inner, origin)?;
            }
            return Ok(());
        }
        if let Ty::GenericStruct(name, args) = ty.clone() {
            let mut resolved_args = Vec::with_capacity(args.len());
            for mut a in args {
                self.resolve_ty_in_place(&mut a, origin)?;
                resolved_args.push(a);
            }
            let mangled = self.instantiate_struct(&name, &resolved_args)?;
            *ty = Ty::Struct(mangled);
            return Ok(());
        }
        self.validate_type(ty, origin, false)
    }

    fn check_stmt(
        &self,
        s: &mut Stmt,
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
                if let Some(ann) = ty.as_mut() {
                    self.resolve_ty_in_place(ann, origin)?;
                }
                let mut it = self.check_expr_expected(init, env, origin, ty.as_ref(), ret)?;
                if let Some(Ty::List(_)) = ty {
                    if let Expr::Array(items) = strip_located(init) {
                        if items.is_empty() {
                            it = ty.clone().unwrap();
                        }
                    }
                }
                if ty.is_none() && is_null_ty(&it) {
                    self.mark_error_span(expr_span(init));
                    return Err(format!(
                        "E0308: `{}` cannot infer type from `null` without an explicit type annotation",
                        name
                    ));
                }
                if ty.is_none() && is_result_sentinel(&it) {
                    self.mark_error_span(expr_span(init));
                    return Err(format!(
                        "E0308: `{}` cannot infer full `Result<T, E>` type without an explicit type annotation",
                        name
                    ));
                }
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
                if !ty_assignable(&t, &it) {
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
            Stmt::LetTuple { bindings, ty, init } => {
                if let Some(ann) = ty.as_mut() {
                    self.resolve_ty_in_place(ann, origin)?;
                }
                let it = self.check_expr_expected(init, env, origin, ty.as_ref(), ret)?;
                let elem_tys = match &it {
                    Ty::Tuple(elems) => elems,
                    other => {
                        self.mark_error_span(expr_span(init));
                        return Err(format!(
                            "E0308: tuple destructuring requires a tuple initializer, found {:?}",
                            other
                        ));
                    }
                };
                if elem_tys.len() != bindings.len() {
                    self.mark_error_span(expr_span(init));
                    return Err(format!(
                        "E0308: tuple destructuring arity mismatch: expected {}, found {}",
                        bindings.len(),
                        elem_tys.len()
                    ));
                }
                if let Some(ann) = ty {
                    self.validate_type(ann, origin, false)?;
                    if ann != &it {
                        self.mark_error_span(expr_span(init));
                        return Err(format!(
                            "E0308: tuple destructuring is declared as {:?}, but its initializer has type {:?}",
                            ann, it
                        ));
                    }
                }
                let mut seen_names = std::collections::HashSet::new();
                for ((name, mut_), elem_ty) in bindings.iter().zip(elem_tys.iter()) {
                    if !seen_names.insert(name.as_str()) || env.contains_key(name) {
                        return Err(format!(
                            "E0104: variable `{}` is declared more than once in this scope",
                            name
                        ));
                    }
                    env.insert(
                        name.clone(),
                        VarInfo {
                            ty: elem_ty.clone(),
                            mutable: *mut_,
                        },
                    );
                }
                Ok(false)
            }
            Stmt::LetStruct {
                struct_name,
                fields,
                init,
            } => {
                let it = self.check_expr_expected(init, env, origin, None, ret)?;
                let actual_name = match &it {
                    Ty::Struct(n) => n.clone(),
                    other => {
                        self.mark_error_span(expr_span(init));
                        return Err(format!(
                            "E0308: struct destructuring requires a struct value, found {:?}",
                            other
                        ));
                    }
                };
                if actual_name != *struct_name {
                    self.mark_error_span(expr_span(init));
                    return Err(format!(
                        "E0308: struct destructuring expected `{}`, found `{}`",
                        struct_name, actual_name
                    ));
                }
                let info = self
                    .structs
                    .get(struct_name)
                    .cloned()
                    .ok_or_else(|| format!("E0308: unknown struct `{}`", struct_name))?;
                for (fname, bind_name, mut_) in fields {
                    let fty = info.fields.get(fname).cloned().ok_or_else(|| {
                        format!("E0308: struct `{}` has no field `{}`", struct_name, fname)
                    })?;
                    if env.contains_key(bind_name) {
                        return Err(format!(
                            "E0104: variable `{}` is declared more than once in this scope",
                            bind_name
                        ));
                    }
                    env.insert(
                        bind_name.clone(),
                        VarInfo {
                            ty: fty,
                            mutable: *mut_,
                        },
                    );
                }
                Ok(false)
            }
            Stmt::Assign(n, e) => {
                if self.in_pure.get() && !env.contains_key(n.as_str()) {
                    return Err(format!(
                        "E0500: cannot mutate global static `{}` inside a `pure` function or `sandbox` block",
                        n
                    ));
                }
                let v = self.lookup_var_mut_name(n, env, origin)?;
                if !v.mutable {
                    return Err(format!(
                        "E0500: cannot modify immutable variable `{}`，use `let mut` instead",
                        n
                    ));
                }
                let t = self.check_expr_expected(e, env, origin, Some(&v.ty), ret)?;
                if !ty_assignable(&v.ty, &t) {
                    self.mark_error_span(expr_span(e));
                    return Err(format!(
                        "E0308: `{}` must have type {:?}, but the expression has type {:?}",
                        n, v.ty, t
                    ));
                }
                self.moved_tasks.borrow_mut().remove(n);
                Ok(false)
            }
            Stmt::DerefAssign(target, value) => {
                let tt = self.check_expr_expected(target, env, origin, None, ret)?;
                let inner_ty = match tt {
                    Ty::MutRef(inner) => *inner,
                    Ty::Ref(_) => {
                        self.mark_error_span(expr_span(target));
                        return Err("E0500: cannot assign through immutable reference `&T`".into());
                    }
                    other => {
                        self.mark_error_span(expr_span(target));
                        return Err(format!(
                            "E0308: dereference assignment requires `&mut T`, found {:?}",
                            other
                        ));
                    }
                };
                let vt = self.check_expr_expected(value, env, origin, Some(&inner_ty), ret)?;
                if !ty_assignable(&inner_ty, &vt) {
                    self.mark_error_span(expr_span(value));
                    return Err(format!(
                        "E0308: dereference assignment expected {:?}, found {:?}",
                        inner_ty, vt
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
                if self.in_pure.get() && !env.contains_key(root) {
                    self.mark_error_span(expr_span(target));
                    return Err(format!(
                        "E0500: cannot mutate global static `{}` inside a `pure` function or `sandbox` block",
                        root
                    ));
                }

                let var = match self.lookup_var_ro(root, env, origin) {
                    Ok(var) => var,
                    Err(err) => {
                        self.mark_error_span(expr_span(target));
                        return Err(err);
                    }
                };

                let mut is_mut_ref_root = false;
                if let Expr::Field(base, _) = strip_located(target) {
                    let bt = self.check_expr_expected(&mut base.clone(), env, origin, None, ret)?;
                    match bt {
                        Ty::MutRef(_) => is_mut_ref_root = true,
                        Ty::Ref(_) => {
                            self.mark_error_span(expr_span(target));
                            return Err(
                                "E0500: cannot modify field through immutable reference `&T`"
                                    .into(),
                            );
                        }
                        _ => {}
                    }
                }

                if !is_mut_ref_root && !var.mutable {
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

                let expected = self.check_expr_expected(target, env, origin, None, ret)?;
                let actual = self.check_expr_expected(value, env, origin, Some(&expected), ret)?;

                if !ty_assignable(&expected, &actual) {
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
                if self.in_pure.get() && !env.contains_key(root) {
                    self.mark_error_span(expr_span(base));
                    return Err(format!(
                        "E0500: cannot mutate global static `{}` inside a `pure` function or `sandbox` block",
                        root
                    ));
                }
                let var = self.lookup_var_ro(root, env, origin)?;
                if !var.mutable {
                    return Err(format!(
                        "E0500: cannot modify array `{}` because it is immutable; declare it with `let mut`",
                        root
                    ));
                }
                let elem_ty = match (
                    &var.ty,
                    self.check_expr_expected(base, env, origin, None, ret)?,
                ) {
                    (Ty::List(a), Ty::List(b)) if **a == *b => (**a).clone(),
                    _ => return Err("E0308: indexed assignment requires a list".into()),
                };
                if self.check_expr_expected(index, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                    self.mark_error_span(expr_span(index));
                    return Err("E0308: array index must have type i64".into());
                }
                let val_ty = self.check_expr_expected(value, env, origin, Some(&elem_ty), ret)?;
                if !ty_assignable(&elem_ty, &val_ty) {
                    self.mark_error_span(expr_span(value));
                    return Err(format!(
                        "E0308: list element assignment mismatch: expected {:?}, found {:?}",
                        elem_ty, val_ty
                    ));
                }
                Ok(false)
            }
            Stmt::Break { label, value } => {
                if parallel {
                    return Err(
                        "E0403: break and continue are not allowed inside parallel for".into(),
                    );
                }
                if self.loop_depth.get() == 0 && self.loop_stack.borrow().is_empty() {
                    return Err("E0405: break and continue are only valid inside loops".into());
                }
                let target_idx = {
                    let stack = self.loop_stack.borrow();
                    if let Some(lbl) = label {
                        stack
                            .iter()
                            .rposition(|f| f.label.as_ref() == Some(lbl))
                            .ok_or_else(|| format!("E0405: undefined loop label `'{}`", lbl))?
                    } else {
                        stack
                            .len()
                            .checked_sub(1)
                            .ok_or_else(|| "E0405: break is only valid inside loops".to_string())?
                    }
                };
                if let Some(val_expr) = value {
                    let is_expr_loop = self.loop_stack.borrow()[target_idx].is_loop_expr;
                    if !is_expr_loop {
                        self.mark_error_span(expr_span(val_expr));
                        return Err(
                            "E0308: `break` with a value is only allowed inside `loop` expressions"
                                .into(),
                        );
                    }
                    let existing_ty = self.loop_stack.borrow()[target_idx].break_ty.clone();
                    let vt =
                        self.check_expr_expected(val_expr, env, origin, existing_ty.as_ref(), ret)?;
                    let mut stack = self.loop_stack.borrow_mut();
                    if let Some(ref prev) = stack[target_idx].break_ty {
                        if !ty_assignable(prev, &vt) {
                            return Err(format!(
                                "E0308: `break` value has type {:?}, expected {:?}",
                                vt, prev
                            ));
                        }
                    } else {
                        stack[target_idx].break_ty = Some(vt);
                    }
                }
                Ok(false)
            }
            Stmt::Continue { label } => {
                if parallel {
                    return Err(
                        "E0403: break and continue are not allowed inside parallel for".into(),
                    );
                }
                if self.loop_depth.get() == 0 && self.loop_stack.borrow().is_empty() {
                    return Err("E0405: break and continue are only valid inside loops".into());
                }
                if let Some(lbl) = label {
                    let stack = self.loop_stack.borrow();
                    if !stack.iter().any(|f| f.label.as_ref() == Some(lbl)) {
                        return Err(format!("E0405: undefined loop label `'{}`", lbl));
                    }
                }
                Ok(false)
            }
            Stmt::Labeled(label, inner) => match &mut **inner {
                Stmt::While(c, body) => {
                    if self.check_expr_expected(c, env, origin, Some(&Ty::Bool), ret)? != Ty::Bool {
                        self.mark_error_span(expr_span(c));
                        return Err("E0401: `while` condition must have type `bool`".into());
                    }
                    let mut inner_env = env.clone();
                    self.loop_depth.set(self.loop_depth.get() + 1);
                    self.loop_stack.borrow_mut().push(LoopFrame {
                        label: Some(label.clone()),
                        break_ty: None,
                        is_loop_expr: false,
                    });
                    let result = self.check_block(body, &mut inner_env, ret, origin, parallel);
                    self.loop_stack.borrow_mut().pop();
                    self.loop_depth.set(self.loop_depth.get() - 1);
                    result?;
                    Ok(false)
                }
                Stmt::For {
                    var,
                    start,
                    end,
                    body,
                    ..
                } => {
                    if env.contains_key(var) {
                        return Err(format!(
                            "E0104: loop variable `{}` is declared more than once in this scope",
                            var
                        ));
                    }
                    if self.check_expr_expected(start, env, origin, Some(&Ty::I64), ret)? != Ty::I64
                    {
                        self.mark_error_span(expr_span(start));
                        return Err("E0401: `for` bounds must have type `i64`".into());
                    }
                    if self.check_expr_expected(end, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                        self.mark_error_span(expr_span(end));
                        return Err("E0401: `for` bounds must have type `i64`".into());
                    }
                    let mut inner_env = env.clone();
                    inner_env.insert(
                        var.clone(),
                        VarInfo {
                            ty: Ty::I64,
                            mutable: false,
                        },
                    );
                    self.loop_depth.set(self.loop_depth.get() + 1);
                    self.loop_stack.borrow_mut().push(LoopFrame {
                        label: Some(label.clone()),
                        break_ty: None,
                        is_loop_expr: false,
                    });
                    let result = self.check_block(body, &mut inner_env, ret, origin, parallel);
                    self.loop_stack.borrow_mut().pop();
                    self.loop_depth.set(self.loop_depth.get() - 1);
                    result?;
                    Ok(false)
                }
                Stmt::Repeat { count, body } => {
                    if self.check_expr_expected(count, env, origin, Some(&Ty::I64), ret)? != Ty::I64
                    {
                        self.mark_error_span(expr_span(count));
                        return Err("E0308: loop count must have type i64".into());
                    }
                    let mut child = env.clone();
                    self.loop_depth.set(self.loop_depth.get() + 1);
                    self.loop_stack.borrow_mut().push(LoopFrame {
                        label: Some(label.clone()),
                        is_loop_expr: false,
                        break_ty: None,
                    });
                    let res = self.check_block(body, &mut child, ret, origin, parallel);
                    self.loop_stack.borrow_mut().pop();
                    self.loop_depth.set(self.loop_depth.get() - 1);
                    res?;
                    Ok(false)
                }
                Stmt::Batch {
                    var,
                    source,
                    size,
                    body,
                } => {
                    if env.contains_key(var) {
                        return Err(format!(
                            "E0104: loop variable `{}` is declared more than once in this scope",
                            var
                        ));
                    }
                    let src_ty = self.check_expr(source, env, origin)?;
                    let elem_ty = match src_ty {
                        Ty::List(elem) => elem,
                        other => {
                            self.mark_error_span(expr_span(source));
                            return Err(format!(
                                "E0308: `batch` source must be a list, got {:?}",
                                other
                            ));
                        }
                    };
                    if self.check_expr_expected(size, env, origin, Some(&Ty::I64), ret)? != Ty::I64
                    {
                        self.mark_error_span(expr_span(size));
                        return Err("E0308: `batch` size must have type i64".into());
                    }
                    if matches!(strip_located(size), Expr::Int(n) if *n <= 0)
                        || matches!(strip_located(size), Expr::Neg(inner) if matches!(strip_located(inner), Expr::Int(n) if *n >= 0))
                    {
                        self.mark_error_span(expr_span(size));
                        return Err("E0308: `batch` size must be > 0".into());
                    }
                    let mut child = env.clone();
                    child.insert(
                        var.clone(),
                        VarInfo {
                            ty: Ty::List(elem_ty),
                            mutable: false,
                        },
                    );
                    self.loop_depth.set(self.loop_depth.get() + 1);
                    self.loop_stack.borrow_mut().push(LoopFrame {
                        label: Some(label.clone()),
                        is_loop_expr: false,
                        break_ty: None,
                    });
                    let res = self.check_block(body, &mut child, ret, origin, parallel);
                    self.loop_stack.borrow_mut().pop();
                    self.loop_depth.set(self.loop_depth.get() - 1);
                    res?;
                    Ok(false)
                }
                _ => self.check_stmt(inner, env, ret, origin, parallel),
            },
            Stmt::Defer(stmts) => {
                let prev_defer = self.in_defer.get();
                let prev_loop = self.loop_depth.get();
                let prev_tx = self.tx_depth.get();
                let prev_stack = std::mem::take(&mut *self.loop_stack.borrow_mut());
                self.in_defer.set(true);
                self.loop_depth.set(0);
                self.tx_depth.set(0);
                let mut inner = env.clone();
                let res = self.check_block(stmts, &mut inner, ret, origin, parallel);
                *self.loop_stack.borrow_mut() = prev_stack;
                self.loop_depth.set(prev_loop);
                self.tx_depth.set(prev_tx);
                self.in_defer.set(prev_defer);
                res?;
                Ok(false)
            }
            Stmt::Repeat { count, body } => {
                if self.check_expr_expected(count, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                    self.mark_error_span(expr_span(count));
                    return Err("E0308: `repeat` count must have type i64".into());
                }
                let mut child = env.clone();
                self.loop_depth.set(self.loop_depth.get() + 1);
                self.loop_stack.borrow_mut().push(LoopFrame {
                    label: None,
                    is_loop_expr: false,
                    break_ty: None,
                });
                let res = self.check_block(body, &mut child, ret, origin, parallel);
                self.loop_stack.borrow_mut().pop();
                self.loop_depth.set(self.loop_depth.get() - 1);
                res?;
                Ok(false)
            }
            Stmt::Bench { label, body } => {
                self.require_std("bench", "bench")?;
                if self.check_expr_expected(label, env, origin, Some(&Ty::Str), ret)? != Ty::Str {
                    self.mark_error_span(expr_span(label));
                    return Err("E0308: `bench` label must have type str".into());
                }
                let mut child = env.clone();
                self.check_block(body, &mut child, ret, origin, parallel)
            }
            Stmt::Trace(body) => {
                self.require_std("bench", "trace")?;
                let mut child = env.clone();
                self.check_block(body, &mut child, ret, origin, parallel)
            }
            Stmt::Batch {
                var,
                source,
                size,
                body,
            } => {
                self.require_std("ml", "batch")?;
                if env.contains_key(var) {
                    return Err(format!(
                        "E0104: loop variable `{}` is declared more than once in this scope",
                        var
                    ));
                }
                let src_ty = self.check_expr(source, env, origin)?;
                let elem_ty = match src_ty {
                    Ty::List(elem) => elem,
                    other => {
                        self.mark_error_span(expr_span(source));
                        return Err(format!(
                            "E0308: `batch` source must be a list, got {:?}",
                            other
                        ));
                    }
                };
                if self.check_expr_expected(size, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                    self.mark_error_span(expr_span(size));
                    return Err("E0308: `batch` size must have type i64".into());
                }
                if matches!(strip_located(size), Expr::Int(n) if *n <= 0)
                    || matches!(strip_located(size), Expr::Neg(inner) if matches!(strip_located(inner), Expr::Int(n) if *n >= 0))
                {
                    self.mark_error_span(expr_span(size));
                    return Err("E0308: `batch` size must be > 0".into());
                }
                let mut child = env.clone();
                child.insert(
                    var.clone(),
                    VarInfo {
                        ty: Ty::List(elem_ty),
                        mutable: false,
                    },
                );
                self.loop_depth.set(self.loop_depth.get() + 1);
                self.loop_stack.borrow_mut().push(LoopFrame {
                    label: None,
                    is_loop_expr: false,
                    break_ty: None,
                });
                let res = self.check_block(body, &mut child, ret, origin, parallel);
                self.loop_stack.borrow_mut().pop();
                self.loop_depth.set(self.loop_depth.get() - 1);
                res?;
                Ok(false)
            }
            Stmt::TensorDecl {
                name,
                mutable,
                values,
            } => {
                self.require_std("ml", "tensor")?;
                if env.contains_key(name) {
                    return Err(format!(
                        "E0104: variable `{}` is declared more than once in this scope",
                        name
                    ));
                }
                let f64_list = Ty::List(Box::new(Ty::F64));
                let val_ty = self.check_expr_expected(values, env, origin, Some(&f64_list), ret)?;
                if val_ty != f64_list {
                    self.mark_error_span(expr_span(values));
                    return Err(format!(
                        "E0308: `tensor` initializer must have type [f64], got {:?}",
                        val_ty
                    ));
                }
                env.insert(
                    name.clone(),
                    VarInfo {
                        ty: f64_list,
                        mutable: *mutable,
                    },
                );
                Ok(false)
            }
            Stmt::MatrixDecl {
                name,
                mutable,
                rows,
            } => {
                self.require_std("ml", "matrix")?;
                if env.contains_key(name) {
                    return Err(format!(
                        "E0104: variable `{}` is declared more than once in this scope",
                        name
                    ));
                }
                if rows.is_empty() {
                    return Err("E0308: `matrix` literal must have at least one row".into());
                }
                let expected_cols = rows[0].len();
                if expected_cols == 0 {
                    return Err("E0308: `matrix` rows cannot be empty".into());
                }
                for row in rows.iter_mut() {
                    if row.len() != expected_cols {
                        return Err(format!(
                            "E0308: `matrix` rows must have equal length (expected {}, got {})",
                            expected_cols,
                            row.len()
                        ));
                    }
                    for cell in row.iter_mut() {
                        let ct =
                            self.check_expr_expected(cell, env, origin, Some(&Ty::F64), ret)?;
                        if ct != Ty::F64 {
                            self.mark_error_span(expr_span(cell));
                            return Err(format!(
                                "E0308: `matrix` elements must have type f64, got {:?}",
                                ct
                            ));
                        }
                    }
                }
                env.insert(
                    name.clone(),
                    VarInfo {
                        ty: Ty::List(Box::new(Ty::F64)),
                        mutable: *mutable,
                    },
                );
                Ok(false)
            }
            Stmt::ForeignBlock {
                lang,
                env_args,
                timeout_ms,
                ..
            } => {
                self.require_std("foreign", lang)?;
                if self.tx_depth.get() > 0 {
                    return Err(format!(
                        "E0505: foreign `{} {{ ... }}` block is not allowed inside `transaction` (cannot be rolled back)",
                        lang
                    ));
                }
                if self.in_pure.get() || self.policy.deny_exec || self.policy.safe_mode {
                    return Err(format!(
                        "E0500: foreign `{} {{ ... }}` block is forbidden in `pure`/`sandbox` or `--deny-exec`/`--safe-mode`",
                        lang
                    ));
                }
                if !self.policy.is_foreign_lang_allowed(lang) {
                    return Err(format!(
                        "E0500: foreign language `{}` is not permitted by `--allow-foreign`",
                        lang
                    ));
                }
                if let Some(t) = timeout_ms {
                    if self.check_expr_expected(t, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                        self.mark_error_span(expr_span(t));
                        return Err("E0308: foreign block timeout must have type `i64` (ms)".into());
                    }
                }
                for (_, val) in env_args.iter_mut() {
                    let vt = self.check_expr_expected(val, env, origin, None, ret)?;
                    let mut seen = HashSet::new();
                    if !self.is_json_serializable(&vt, &mut seen) {
                        self.mark_error_span(expr_span(val));
                        return Err(format!(
                            "E0308: foreign input value type `{:?}` is not JSON-serializable",
                            vt
                        ));
                    }
                }
                Ok(false)
            }
            Stmt::Sandbox(body) => {
                self.require_std("safety", "sandbox")?;
                let prev_pure = self.in_pure.get();
                self.in_pure.set(true);
                let mut child = env.clone();
                let res = self.check_block(body, &mut child, ret, origin, parallel);
                self.in_pure.set(prev_pure);
                res
            }
            Stmt::Require(cond) | Stmt::Ensure(cond) | Stmt::Invariant(cond) => {
                self.require_std("safety", "require/ensure/invariant")?;
                if self.check_expr_expected(cond, env, origin, Some(&Ty::Bool), ret)? != Ty::Bool {
                    self.mark_error_span(expr_span(cond));
                    return Err("E0401: contract condition must have type `bool`".into());
                }
                Ok(false)
            }
            Stmt::With {
                name,
                mutable,
                init,
                cleanup,
                body,
            } => {
                if env.contains_key(name) {
                    return Err(format!(
                        "E0104: variable `{}` is declared more than once in this scope",
                        name
                    ));
                }
                let it = self.check_expr_expected(init, env, origin, None, ret)?;
                if it == Ty::Void {
                    self.mark_error_span(expr_span(init));
                    return Err("E0308: `with` initializer cannot have type void".into());
                }
                let mut child = env.clone();
                child.insert(
                    name.clone(),
                    VarInfo {
                        ty: it,
                        mutable: *mutable,
                    },
                );
                let prev_defer = self.in_defer.get();
                let prev_loop = self.loop_depth.get();
                let prev_tx = self.tx_depth.get();
                let prev_stack = std::mem::take(&mut *self.loop_stack.borrow_mut());
                self.in_defer.set(true);
                self.loop_depth.set(0);
                self.tx_depth.set(0);
                let mut cleanup_env = child.clone();
                let cl_res = self.check_block(cleanup, &mut cleanup_env, ret, origin, parallel);
                *self.loop_stack.borrow_mut() = prev_stack;
                self.loop_depth.set(prev_loop);
                self.tx_depth.set(prev_tx);
                self.in_defer.set(prev_defer);
                cl_res?;
                self.check_block(body, &mut child, ret, origin, parallel)
            }
            Stmt::Guard { cond, else_body } => {
                if self.check_expr_expected(cond, env, origin, Some(&Ty::Bool), ret)? != Ty::Bool {
                    self.mark_error_span(expr_span(cond));
                    return Err("E0401: `guard` condition must have type `bool`".into());
                }
                let mut inner = env.clone();
                self.check_block(else_body, &mut inner, ret, origin, parallel)?;
                if !else_body.iter().any(Self::stmt_diverges) {
                    return Err(
                        "E0400: `guard` else block must exit the current scope (`return`, `break`, `continue`, or `panic`)"
                            .into(),
                    );
                }
                Ok(false)
            }
            Stmt::Return(e) => {
                if self.in_defer.get() {
                    return Err("E0403: `return` is not allowed inside `defer`".into());
                }
                if self.in_timeout.get() {
                    if let Some(expr) = e {
                        self.mark_error_span(expr_span(expr));
                    }
                    return Err("E0403: `return` is not allowed inside a `timeout` body".into());
                }
                if parallel {
                    if let Some(expr) = e {
                        self.mark_error_span(expr_span(expr));
                    }
                    return Err("E0403: `return` is not allowed inside `parallel for`".into());
                }
                let inferring_spawn = matches!(ret, Ty::TypeParam(n) if n == "__spawn_infer__");
                match e {
                    Some(expr) => {
                        if let Expr::Ref(inner) | Expr::MutRef(inner) = strip_located(expr) {
                            if let Expr::Var(vname) = strip_located(inner) {
                                if env.contains_key(vname) && !self.statics.contains_key(vname) {
                                    self.mark_error_span(expr_span(expr));
                                    return Err(format!(
                                        "E0311: cannot return reference to local variable `{}` (would dangle after function return)",
                                        vname
                                    ));
                                }
                            }
                        }
                        if inferring_spawn {
                            let prev = self.spawn_ret_stack.borrow().last().cloned().flatten();
                            let t =
                                self.check_expr_expected(expr, env, origin, prev.as_ref(), ret)?;
                            if let Some(ref p) = prev {
                                if !ty_assignable(p, &t) {
                                    self.mark_error_span(expr_span(expr));
                                    return Err(format!(
                                        "E0309: `spawn` return type is {:?}, but {:?} was expected",
                                        t, p
                                    ));
                                }
                            } else if let Some(slot) = self.spawn_ret_stack.borrow_mut().last_mut()
                            {
                                *slot = Some(t);
                            }
                        } else {
                            let t = self.check_expr_expected(expr, env, origin, Some(ret), ret)?;
                            if !ty_assignable(ret, &t) {
                                self.mark_error_span(expr_span(expr));
                                return Err(format!(
                                    "E0309: return type is {:?}, but {:?} was expected",
                                    t, ret
                                ));
                            }
                        }
                    }
                    None if !inferring_spawn && *ret != Ty::Void => {
                        return Err("E0309: missing return value".into());
                    }
                    None => {}
                }
                Ok(true)
            }
            Stmt::If(c, then_body, else_body) => {
                if self.check_expr_expected(c, env, origin, Some(&Ty::Bool), ret)? != Ty::Bool {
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
                if self.check_expr_expected(c, env, origin, Some(&Ty::Bool), ret)? != Ty::Bool {
                    self.mark_error_span(expr_span(c));
                    return Err("E0401: `while` condition must have type `bool`".into());
                }
                let mut inner = env.clone();
                self.loop_depth.set(self.loop_depth.get() + 1);
                self.loop_stack.borrow_mut().push(LoopFrame {
                    label: None,
                    break_ty: None,
                    is_loop_expr: false,
                });
                let result = self.check_block(body, &mut inner, ret, origin, parallel);
                self.loop_stack.borrow_mut().pop();
                self.loop_depth.set(self.loop_depth.get() - 1);
                result?;
                Ok(false)
            }
            Stmt::Expr(e) => {
                self.check_expr_expected(e, env, origin, None, ret)?;
                Ok(false)
            }
            Stmt::For {
                var,
                start,
                end,
                body,
                ..
            } => {
                if env.contains_key(var) {
                    return Err(format!(
                        "E0104: loop variable `{}` is declared more than once in this scope",
                        var
                    ));
                }
                let start_ty = self.check_expr_expected(start, env, origin, Some(&Ty::I64), ret)?;
                if start_ty != Ty::I64 {
                    self.mark_error_span(expr_span(start));
                    return Err("E0401: `for` bounds must have type `i64`".into());
                }
                if self.check_expr_expected(end, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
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
                self.loop_stack.borrow_mut().push(LoopFrame {
                    label: None,
                    break_ty: None,
                    is_loop_expr: false,
                });
                let result = self.check_block(body, &mut inner, ret, origin, parallel);
                self.loop_stack.borrow_mut().pop();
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
                let iter_ty = self.check_expr_expected(iter, env, origin, None, ret)?;
                let item_ty = match iter_ty {
                    Ty::List(inner) => *inner,
                    Ty::Range => Ty::I64,
                    _ => {
                        self.mark_error_span(expr_span(iter));
                        return Err("E0308: for-in iteration requires a list or Range".into());
                    }
                };
                let mut inner = env.clone();
                inner.insert(
                    var.clone(),
                    VarInfo {
                        ty: item_ty,
                        mutable: false,
                    },
                );
                self.loop_depth.set(self.loop_depth.get() + 1);
                self.loop_stack.borrow_mut().push(LoopFrame {
                    label: None,
                    break_ty: None,
                    is_loop_expr: false,
                });
                let result = self.check_block(body, &mut inner, ret, origin, parallel);
                self.loop_stack.borrow_mut().pop();
                self.loop_depth.set(self.loop_depth.get() - 1);
                result?;
                Ok(false)
            }
            Stmt::ParallelFor {
                var,
                start,
                end,
                body,
                ..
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
                let start_ty = self.check_expr_expected(start, env, origin, Some(&Ty::I64), ret)?;
                if start_ty != Ty::I64 {
                    self.mark_error_span(expr_span(start));
                    return Err("E0401: `parallel for` bounds must have type `i64`".into());
                }
                if self.check_expr_expected(end, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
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
            Stmt::Lock { body, .. } => {
                self.require_std("async", "lock")?;
                let mut child = env.clone();
                self.check_block(body, &mut child, ret, origin, parallel)
            }
            Stmt::Once(body) => {
                let mut child = env.clone();
                self.check_block(body, &mut child, ret, origin, parallel)?;
                Ok(false)
            }
            Stmt::Checkpoint { every, body, .. } => {
                self.require_std("fs", "checkpoint")?;
                if let Some(ev) = every {
                    if self.check_expr_expected(ev, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                        self.mark_error_span(expr_span(ev));
                        return Err("E0308: `checkpoint ... every` interval must be i64".into());
                    }
                }
                let mut child = env.clone();
                self.check_block(body, &mut child, ret, origin, parallel)?;
                Ok(false)
            }
            Stmt::Budget {
                time_ms,
                mem_mb,
                body,
                else_body,
            } => {
                self.require_std("async", "budget")?;
                if self.check_expr_expected(time_ms, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                    self.mark_error_span(expr_span(time_ms));
                    return Err("E0308: `budget(time: ...)` must be i64".into());
                }
                if let Some(mm) = mem_mb {
                    if self.check_expr_expected(mm, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                        self.mark_error_span(expr_span(mm));
                        return Err("E0308: `budget(mem_mb: ...)` must be i64".into());
                    }
                }
                let prev_timeout = self.in_timeout.get();
                let prev_loop = self.loop_depth.get();
                let prev_tx = self.tx_depth.get();
                let prev_stack = std::mem::take(&mut *self.loop_stack.borrow_mut());
                self.in_timeout.set(true);
                self.loop_depth.set(0);
                self.tx_depth.set(0);
                let mut child_body = env.clone();
                let body_res = self.check_block(body, &mut child_body, ret, origin, parallel);
                *self.loop_stack.borrow_mut() = prev_stack;
                self.loop_depth.set(prev_loop);
                self.tx_depth.set(prev_tx);
                self.in_timeout.set(prev_timeout);
                body_res?;
                if !else_body.is_empty() {
                    let mut child_else = env.clone();
                    self.check_block(else_body, &mut child_else, ret, origin, parallel)?;
                }
                Ok(false)
            }
            Stmt::Timeout {
                ms,
                body,
                else_body,
            } => {
                self.require_std("async", "timeout")?;
                if self.check_expr_expected(ms, env, origin, Some(&Ty::I64), ret)? != Ty::I64 {
                    self.mark_error_span(expr_span(ms));
                    return Err("E0308: `timeout` duration must have type i64".into());
                }
                let prev_timeout = self.in_timeout.get();
                let prev_loop = self.loop_depth.get();
                let prev_tx = self.tx_depth.get();
                let prev_stack = std::mem::take(&mut *self.loop_stack.borrow_mut());
                self.in_timeout.set(true);
                self.loop_depth.set(0);
                self.tx_depth.set(0);
                let mut child_body = env.clone();
                let body_res = self.check_block(body, &mut child_body, ret, origin, parallel);
                *self.loop_stack.borrow_mut() = prev_stack;
                self.loop_depth.set(prev_loop);
                self.tx_depth.set(prev_tx);
                self.in_timeout.set(prev_timeout);
                let body_ret = body_res?;
                let mut child_else = env.clone();
                let else_ret =
                    self.check_block(else_body, &mut child_else, ret, origin, parallel)?;
                Ok(body_ret && else_ret && !else_body.is_empty())
            }
            Stmt::Transaction { body, else_body } => {
                self.require_std("async", "transaction")?;
                let mut child_body = env.clone();
                self.tx_depth.set(self.tx_depth.get() + 1);
                let body_res = self.check_block(body, &mut child_body, ret, origin, parallel);
                self.tx_depth.set(self.tx_depth.get() - 1);
                let body_ret = body_res?;
                let mut child_else = env.clone();
                let else_ret =
                    self.check_block(else_body, &mut child_else, ret, origin, parallel)?;
                Ok(body_ret && else_ret && !else_body.is_empty())
            }
            Stmt::Rollback => {
                self.require_std("async", "rollback")?;
                if self.tx_depth.get() == 0 {
                    return Err(
                        "E0405: `rollback` is only valid inside a `transaction` block".into(),
                    );
                }
                Ok(false)
            }
        }
    }

    fn check_expr(
        &self,
        e: &mut Expr,
        env: &HashMap<String, VarInfo>,
        origin: &str,
    ) -> Result<Ty, String> {
        self.check_expr_expected(e, env, origin, None, &Ty::Void)
    }

    fn check_expr_expected(
        &self,
        e: &mut Expr,
        env: &HashMap<String, VarInfo>,
        origin: &str,
        expected: Option<&Ty>,
        fn_ret: &Ty,
    ) -> Result<Ty, String> {
        let span = expr_span(e);
        let result = self.check_expr_inner(e, env, origin, expected, fn_ret);
        if result.is_err() {
            self.mark_error_span(span);
        }
        result
    }

    fn check_expr_inner(
        &self,
        e: &mut Expr,
        env: &HashMap<String, VarInfo>,
        origin: &str,
        expected: Option<&Ty>,
        fn_ret: &Ty,
    ) -> Result<Ty, String> {
        match e {
            Expr::Located(inner, _) => {
                self.check_expr_expected(inner, env, origin, expected, fn_ret)
            }
            Expr::Ok(inner) => {
                let exp_ok = match expected {
                    Some(Ty::Result(ok_t, _)) => Some(ok_t.as_ref()),
                    _ => None,
                };
                let ok_ty = self.check_expr_expected(inner, env, origin, exp_ok, fn_ret)?;
                if let Some(Ty::Result(ok_t, err_t)) = expected {
                    if ty_assignable(ok_t, &ok_ty) {
                        return Ok(Ty::Result(ok_t.clone(), err_t.clone()));
                    }
                }
                Ok(Ty::Result(Box::new(ok_ty), Box::new(Ty::Void)))
            }
            Expr::Err(inner) => {
                let exp_err = match expected {
                    Some(Ty::Result(_, err_t)) => Some(err_t.as_ref()),
                    _ => None,
                };
                let err_ty = self.check_expr_expected(inner, env, origin, exp_err, fn_ret)?;
                if let Some(Ty::Result(ok_t, err_t)) = expected {
                    if ty_assignable(err_t, &err_ty) {
                        return Ok(Ty::Result(ok_t.clone(), err_t.clone()));
                    }
                }
                Ok(Ty::Result(Box::new(Ty::Void), Box::new(err_ty)))
            }
            Expr::Ref(inner) => {
                if !matches!(
                    strip_located(inner),
                    Expr::Var(_) | Expr::Field(_, _) | Expr::Index(_, _) | Expr::Deref(_)
                ) {
                    return Err("E0308: `&` requires a variable or place expression".into());
                }
                let t = self.check_expr_expected(inner, env, origin, None, fn_ret)?;
                Ok(Ty::Ref(Box::new(t)))
            }
            Expr::MutRef(inner) => {
                let root = field_root_var(inner).ok_or_else(|| {
                    "E0308: `&mut` requires a mutable variable or place expression".to_string()
                })?;
                if self.in_spawn.get() {
                    self.mark_error_span(expr_span(inner));
                    return Err(format!(
                        "E0312: cannot take mutable reference `&mut {}` inside `spawn` (potential data race)",
                        root
                    ));
                }
                if self.in_pure.get() && !env.contains_key(root) {
                    self.mark_error_span(expr_span(inner));
                    return Err(format!(
                        "E0500: cannot take `&mut` to global static `{}` inside a `pure` function or `sandbox` block",
                        root
                    ));
                }
                let var = self.lookup_var_ro(root, env, origin)?;
                if !var.mutable && !matches!(var.ty, Ty::MutRef(_)) {
                    return Err(format!(
                        "E0500: cannot take mutable reference `&mut` to immutable variable `{}`",
                        root
                    ));
                }
                let t = self.check_expr_expected(inner, env, origin, None, fn_ret)?;
                Ok(Ty::MutRef(Box::new(t)))
            }
            Expr::Deref(inner) => {
                let t = self.check_expr_expected(inner, env, origin, None, fn_ret)?;
                match t {
                    Ty::Ref(inner_t) | Ty::MutRef(inner_t) => Ok(*inner_t),
                    other => Err(format!(
                        "E0308: cannot dereference value of type {:?}",
                        other
                    )),
                }
            }
            Expr::Cast(value, target) => {
                let source = self.check_expr_expected(value, env, origin, None, fn_ret)?;
                let numeric = |ty: &Ty| matches!(ty, Ty::I64 | Ty::F64);
                if !numeric(&source) || !numeric(target) {
                    self.mark_error_span(expr_span(value));
                    return Err(format!(
                        "E0308: `as` casts only support numeric types, found {:?} as {:?}",
                        source, target
                    ));
                }
                Ok(target.clone())
            }
            Expr::Try(inner) => {
                if self.in_spawn.get() || self.in_timeout.get() || self.in_defer.get() {
                    return Err(
                        "E0403: `?` operator cannot propagate out of `spawn`, `timeout`, or `defer`"
                            .into(),
                    );
                }
                let it = self.check_expr_expected(inner, env, origin, None, fn_ret)?;
                match it {
                    Ty::Result(ok_t, err_t) => {
                        let Ty::Result(_, fn_err_t) = fn_ret else {
                            return Err(
                                "E0308: `?` on `Result` can only be used inside a function returning `Result`"
                                    .into(),
                            );
                        };
                        if *err_t != Ty::Void && !ty_assignable(fn_err_t, &err_t) {
                            return Err(format!(
                                "E0308: `?` error type {:?} is not compatible with function return error type {:?}",
                                err_t, fn_err_t
                            ));
                        }
                        Ok(*ok_t)
                    }
                    Ty::Option(inner_t) => {
                        if !matches!(fn_ret, Ty::Option(_)) {
                            return Err(
                                "E0308: `?` on `Option` can only be used inside a function returning `Option`"
                                    .into(),
                            );
                        }
                        Ok(*inner_t)
                    }
                    other => Err(format!(
                        "E0308: `?` operator requires `Result` or `Option`, found {:?}",
                        other
                    )),
                }
            }
            Expr::Loop { label, body } => {
                let mut inner_env = env.clone();
                self.loop_depth.set(self.loop_depth.get() + 1);
                self.loop_stack.borrow_mut().push(LoopFrame {
                    label: label.clone(),
                    break_ty: expected.cloned(),
                    is_loop_expr: true,
                });
                let res = self.check_block(body, &mut inner_env, fn_ret, origin, false);
                let frame = self.loop_stack.borrow_mut().pop().unwrap();
                self.loop_depth.set(self.loop_depth.get() - 1);
                res?;
                Ok(frame.break_ty.unwrap_or(Ty::Void))
            }
            Expr::EnumInit {
                enum_name,
                variant,
                args,
            } => {
                let ename = enum_name
                    .as_ref()
                    .ok_or_else(|| format!("E0308: enum qualifier required for `{}`", variant))?
                    .clone();
                let en = self
                    .enums
                    .get(&ename)
                    .cloned()
                    .ok_or_else(|| format!("E0308: unknown enum `{}`", ename))?;
                if en.vis == Vis::Private && en.origin != origin {
                    return Err(format!("E0301: enum `{}` is private", ename));
                }
                let var_def = en
                    .variants
                    .iter()
                    .find(|v| v.name == *variant)
                    .ok_or_else(|| {
                        format!("E0308: enum `{}` has no variant `{}`", ename, variant)
                    })?;
                if args.len() != var_def.fields.len() {
                    return Err(format!(
                        "E0308: variant `{}::{}` expects {} argument(s), got {}",
                        ename,
                        variant,
                        var_def.fields.len(),
                        args.len()
                    ));
                }
                for (arg, fty) in args.iter_mut().zip(var_def.fields.iter()) {
                    let at = self.check_expr_expected(arg, env, origin, Some(fty), fn_ret)?;
                    if !ty_assignable(fty, &at) {
                        return Err(format!(
                            "E0308: variant `{}::{}` argument has type {:?}, expected {:?}",
                            ename, variant, at, fty
                        ));
                    }
                }
                Ok(Ty::Enum(ename))
            }
            Expr::Ternary(cond, yes, no) => {
                if self.check_expr_expected(cond, env, origin, Some(&Ty::Bool), fn_ret)? != Ty::Bool
                {
                    self.mark_error_span(expr_span(cond));
                    return Err("E0308: ternary condition must be bool".into());
                }
                let yt = self.check_expr_expected(yes, env, origin, expected, fn_ret)?;
                let nt = self.check_expr_expected(no, env, origin, expected, fn_ret)?;
                if yt == nt || ty_assignable(&yt, &nt) {
                    Ok(yt)
                } else if ty_assignable(&nt, &yt) {
                    Ok(nt)
                } else if is_null_ty(&yt) && !is_null_ty(&nt) {
                    Ok(Ty::Option(Box::new(nt)))
                } else if is_null_ty(&nt) && !is_null_ty(&yt) {
                    Ok(Ty::Option(Box::new(yt)))
                } else {
                    self.mark_error_span(expr_span(no));
                    Err("E0308: ternary branches must have the same type".into())
                }
            }
            Expr::Match(scrutinee, arms) => {
                let st = self.check_expr_expected(scrutinee, env, origin, None, fn_ret)?;
                if arms.is_empty() {
                    return Err("E0308: match must contain at least one arm".into());
                }

                let mut seen_ints = std::collections::HashSet::new();
                let mut has_catchall = false;
                let mut result_ty: Option<Ty> = expected.cloned();

                let arms_len = arms.len();
                for (index, arm) in arms.iter_mut().enumerate() {
                    if has_catchall {
                        return Err("E0308: wildcard pattern must be the final match arm".into());
                    }
                    let mut arm_env = env.clone();
                    match &arm.pattern {
                        MatchPattern::Int(n) => {
                            if st != Ty::I64 {
                                return Err("E0308: integer pattern requires i64 scrutinee".into());
                            }
                            if arm.guard.is_none() && !seen_ints.insert(*n) {
                                return Err(format!("E0308: duplicate match pattern `{}`", n));
                            }
                        }
                        MatchPattern::Bool(_) => {
                            if st != Ty::Bool {
                                return Err("E0308: bool pattern requires bool scrutinee".into());
                            }
                        }
                        MatchPattern::Str(_) => {
                            if st != Ty::Str {
                                return Err("E0308: string pattern requires str scrutinee".into());
                            }
                        }
                        MatchPattern::Ok(bind) => {
                            let Ty::Result(ok_t, _) = &st else {
                                return Err(
                                    "E0308: `Ok(...)` pattern requires `Result` scrutinee".into()
                                );
                            };
                            arm_env.insert(
                                bind.clone(),
                                VarInfo {
                                    ty: (**ok_t).clone(),
                                    mutable: false,
                                },
                            );
                        }
                        MatchPattern::Err(bind) => {
                            let Ty::Result(_, err_t) = &st else {
                                return Err(
                                    "E0308: `Err(...)` pattern requires `Result` scrutinee".into(),
                                );
                            };
                            arm_env.insert(
                                bind.clone(),
                                VarInfo {
                                    ty: (**err_t).clone(),
                                    mutable: false,
                                },
                            );
                        }
                        MatchPattern::Variant {
                            enum_name,
                            variant,
                            bindings,
                        } => {
                            let Ty::Enum(scrut_enum) = &st else {
                                return Err(
                                    "E0308: enum variant pattern requires an enum scrutinee".into(),
                                );
                            };
                            if let Some(en_n) = enum_name {
                                if en_n != scrut_enum {
                                    return Err(format!(
                                        "E0308: pattern enum `{}` does not match scrutinee `{}`",
                                        en_n, scrut_enum
                                    ));
                                }
                            }
                            let en = self.enums.get(scrut_enum).unwrap();
                            let vdef = en.variants.iter().find(|v| v.name == *variant).ok_or_else(
                                || {
                                    format!(
                                        "E0308: enum `{}` has no variant `{}`",
                                        scrut_enum, variant
                                    )
                                },
                            )?;
                            if bindings.len() != vdef.fields.len() {
                                return Err(format!(
                                    "E0308: variant `{}` pattern expects {} bindings, got {}",
                                    variant,
                                    vdef.fields.len(),
                                    bindings.len()
                                ));
                            }
                            for (b, ft) in bindings.iter().zip(vdef.fields.iter()) {
                                arm_env.insert(
                                    b.clone(),
                                    VarInfo {
                                        ty: ft.clone(),
                                        mutable: false,
                                    },
                                );
                            }
                        }
                        MatchPattern::Struct { name, fields } => {
                            let Ty::Struct(scrut_st) = &st else {
                                return Err(
                                    "E0308: struct pattern requires a struct scrutinee".into()
                                );
                            };
                            if name != scrut_st {
                                return Err(format!(
                                    "E0308: struct pattern `{}` does not match `{}`",
                                    name, scrut_st
                                ));
                            }
                            let sinfo = self.structs.get(scrut_st).unwrap();
                            for (fname, bname) in fields {
                                let fty = sinfo.fields.get(fname).cloned().ok_or_else(|| {
                                    format!("E0308: struct `{}` has no field `{}`", scrut_st, fname)
                                })?;
                                arm_env.insert(
                                    bname.clone(),
                                    VarInfo {
                                        ty: fty,
                                        mutable: false,
                                    },
                                );
                            }
                            if arm.guard.is_none() {
                                has_catchall = true;
                            }
                        }
                        MatchPattern::Bind(name) => {
                            if arm_env.contains_key(name) {
                                return Err(format!(
                                    "E0104: variable `{}` is declared more than once in this scope",
                                    name
                                ));
                            }
                            arm_env.insert(
                                name.clone(),
                                VarInfo {
                                    ty: st.clone(),
                                    mutable: false,
                                },
                            );
                            if arm.guard.is_none() {
                                has_catchall = true;
                            }
                            if arm.guard.is_none() && index + 1 != arms_len {
                                return Err(
                                    "E0308: catch-all pattern must be the final match arm".into()
                                );
                            }
                        }
                        MatchPattern::Wildcard => {
                            if arm.guard.is_none() {
                                has_catchall = true;
                            }
                            if arm.guard.is_none() && index + 1 != arms_len {
                                return Err(
                                    "E0308: wildcard pattern must be the final match arm".into()
                                );
                            }
                        }
                    }

                    if let Some(guard) = &mut arm.guard {
                        if self.check_expr_expected(
                            guard,
                            &arm_env,
                            origin,
                            Some(&Ty::Bool),
                            fn_ret,
                        )? != Ty::Bool
                        {
                            self.mark_error_span(expr_span(guard));
                            return Err("E0308: match guard must have type bool".into());
                        }
                    }

                    let branch_ty = self.check_expr_expected(
                        &mut arm.value,
                        &arm_env,
                        origin,
                        result_ty.as_ref(),
                        fn_ret,
                    )?;
                    if let Some(expected_r) = &result_ty {
                        if !ty_assignable(expected_r, &branch_ty)
                            && !ty_assignable(&branch_ty, expected_r)
                        {
                            self.mark_error_span(expr_span(&arm.value));
                            return Err("E0308: match branches must have the same type".into());
                        }
                    } else {
                        result_ty = Some(branch_ty);
                    }
                }

                let is_bool_exhaustive = st == Ty::Bool
                    && arms.iter().any(|a| {
                        matches!(a.pattern, MatchPattern::Bool(true)) && a.guard.is_none()
                    })
                    && arms.iter().any(|a| {
                        matches!(a.pattern, MatchPattern::Bool(false)) && a.guard.is_none()
                    });
                let is_result_exhaustive = matches!(st, Ty::Result(_, _))
                    && arms
                        .iter()
                        .any(|a| matches!(a.pattern, MatchPattern::Ok(_)) && a.guard.is_none())
                    && arms
                        .iter()
                        .any(|a| matches!(a.pattern, MatchPattern::Err(_)) && a.guard.is_none());
                let is_enum_exhaustive = if let Ty::Enum(ref ename) = st {
                    let en = self.enums.get(ename).unwrap();
                    en.variants.iter().all(|v| {
                        arms.iter().any(|a| {
                            a.guard.is_none()
                                && matches!(&a.pattern, MatchPattern::Variant { variant, .. } if variant == &v.name)
                        })
                    })
                } else {
                    false
                };

                if !has_catchall
                    && !is_bool_exhaustive
                    && !is_result_exhaustive
                    && !is_enum_exhaustive
                {
                    if let Ty::Enum(ref ename) = st {
                        let en = self.enums.get(ename).unwrap();
                        let missing: Vec<&str> = en
                            .variants
                            .iter()
                            .filter(|v| {
                                !arms.iter().any(|a| {
                                    a.guard.is_none()
                                        && matches!(&a.pattern, MatchPattern::Variant { variant, .. } if variant == &v.name)
                                })
                            })
                            .map(|v| v.name.as_str())
                            .collect();
                        return Err(format!(
                            "E0406: non-exhaustive `match` on enum `{}`; missing variant(s): {}",
                            ename,
                            missing.join(", ")
                        ));
                    }
                    if st == Ty::Bool {
                        return Err(
                            "E0406: non-exhaustive `match` on `bool`; handle both `true` and `false` or add `_`"
                                .into(),
                        );
                    }
                    if matches!(st, Ty::Result(_, _)) {
                        return Err(
                            "E0406: non-exhaustive `match` on `Result`; handle both `Ok` and `Err` or add `_`"
                                .into(),
                        );
                    }
                    return Err(
                        "E0406: match requires a final unguarded `_` or exhaustive arms".into(),
                    );
                }
                Ok(result_ty.unwrap())
            }
            Expr::Int(_) => Ok(Ty::I64),
            Expr::Float(_) => Ok(Ty::F64),
            Expr::Bool(_) => Ok(Ty::Bool),
            Expr::Null => Ok(Ty::Option(Box::new(Ty::Void))),
            Expr::Str(_) => Ok(Ty::Str),
            Expr::Array(items) => {
                if items.is_empty() {
                    if let Some(Ty::List(inner)) = expected {
                        return Ok(Ty::List(inner.clone()));
                    }
                    return Ok(Ty::List(Box::new(Ty::I64)));
                }
                let mut elem_ty: Option<Ty> = None;
                let mut mixed = false;
                for item in items {
                    match strip_located_mut(item) {
                        Expr::Spread(inner) => {
                            let st = self.check_expr(inner, env, origin)?;
                            let inner_elem = match st {
                                Ty::List(t) => *t,
                                _ => {
                                    self.mark_error_span(expr_span(inner));
                                    return Err(
                                        "E0308: spread element in list literal must be a list"
                                            .into(),
                                    );
                                }
                            };
                            if let Some(ref cur) = elem_ty {
                                if *cur != inner_elem {
                                    mixed = true;
                                }
                            } else {
                                elem_ty = Some(inner_elem);
                            }
                        }
                        other_item => {
                            let t = self.check_expr(other_item, env, origin)?;
                            if t == Ty::Void {
                                self.mark_error_span(expr_span(item));
                                return Err("E0308: list elements cannot have type void".into());
                            }
                            if let Some(ref cur) = elem_ty {
                                if *cur != t {
                                    mixed = true;
                                }
                            } else {
                                elem_ty = Some(t);
                            }
                        }
                    }
                }
                if mixed {
                    Ok(Ty::List(Box::new(Ty::Any)))
                } else {
                    Ok(Ty::List(Box::new(elem_ty.unwrap_or(Ty::I64))))
                }
            }
            Expr::Spread(inner) => {
                self.mark_error_span(expr_span(inner));
                Err(
                    "E0308: spread operator `...` is only allowed in array literals and function calls"
                        .into(),
                )
            }
            Expr::Tuple(items) => {
                let mut tys = Vec::with_capacity(items.len());
                for item in items {
                    let t = self.check_expr(item, env, origin)?;
                    if t == Ty::Void {
                        self.mark_error_span(expr_span(item));
                        return Err("E0308: tuple elements cannot have type void".into());
                    }
                    tys.push(t);
                }
                Ok(Ty::Tuple(tys))
            }
            Expr::Index(base, index) => {
                let base_ty = self.check_expr(base, env, origin)?;
                let elem_ty = match base_ty {
                    Ty::List(inner) => *inner,
                    Ty::Str => Ty::I64,
                    _ => {
                        self.mark_error_span(expr_span(base));
                        return Err("E0308: indexing requires a list or str".into());
                    }
                };
                if self.check_expr(index, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(index));
                    return Err("E0308: index must have type i64".into());
                }
                Ok(elem_ty)
            }
            Expr::Slice(base, start, end, _) => {
                let base_ty = self.check_expr(base, env, origin)?;
                let ret_ty = match base_ty {
                    Ty::Str => Ty::Str,
                    Ty::List(inner) => Ty::List(inner),
                    _ => {
                        self.mark_error_span(expr_span(base));
                        return Err("E0308: slicing requires a list or str".into());
                    }
                };
                if self.check_expr(start, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(start));
                    return Err("E0308: slice start must have type i64".into());
                }
                if self.check_expr(end, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(end));
                    return Err("E0308: slice end must have type i64".into());
                }
                Ok(ret_ty)
            }
            Expr::Range { start, end, .. } => {
                if self.check_expr(start, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(start));
                    return Err("E0308: range start must have type i64".into());
                }
                if self.check_expr(end, env, origin)? != Ty::I64 {
                    self.mark_error_span(expr_span(end));
                    return Err("E0308: range end must have type i64".into());
                }
                Ok(Ty::Range)
            }
            Expr::GenericStructInit(name, type_args, values) => {
                let mut resolved_args = Vec::with_capacity(type_args.len());
                for ta in type_args.iter() {
                    let mut c = ta.clone();
                    self.resolve_ty_in_place(&mut c, origin)?;
                    resolved_args.push(c);
                }
                let mangled = self.instantiate_struct(name, &resolved_args)?;
                let info = self
                    .instantiated_structs
                    .borrow()
                    .get(&mangled)
                    .cloned()
                    .unwrap();
                let mut field_map = HashMap::new();
                for (fnm, fty) in &info.fields {
                    field_map.insert(fnm.clone(), fty.clone());
                }
                let mut seen = HashMap::new();
                for (field, expr) in values.iter_mut() {
                    let expected_f = field_map.get(field).ok_or_else(|| {
                        format!("E0308: struct `{}` has no field `{}`", name, field)
                    })?;
                    let actual =
                        self.check_expr_expected(expr, env, origin, Some(expected_f), fn_ret)?;
                    if !ty_assignable(expected_f, &actual) {
                        self.mark_error_span(expr_span(expr));
                        return Err(format!(
                            "E0308: type mismatch for field `{}.{}`",
                            name, field
                        ));
                    }
                    if seen.insert(field.clone(), ()).is_some() {
                        return Err(format!(
                            "E0308: field `{}` is initialized more than once",
                            field
                        ));
                    }
                }
                if seen.len() != field_map.len() {
                    return Err(format!(
                        "E0308: struct `{}` initialization is missing required fields",
                        name
                    ));
                }
                let moved_values = std::mem::take(values);
                *e = Expr::StructInit(mangled.clone(), moved_values);
                Ok(Ty::Struct(mangled))
            }
            Expr::StructInit(name, values) => {
                if let Some(cand) = self.find_mod_candidate(name, |c| {
                    self.structs.contains_key(c) || self.generic_structs.contains_key(c)
                }) {
                    *name = cand;
                }
                if let Some(gdef) = self.generic_structs.get(name).cloned() {
                    let mut inf_map = HashMap::new();
                    for (field, expr) in values.iter_mut() {
                        let actual = self.check_expr_expected(expr, env, origin, None, fn_ret)?;
                        if let Some((_, ft)) = gdef.fields.iter().find(|(fnm, _)| fnm == field) {
                            infer_type_param(ft, &actual, &mut inf_map);
                        }
                    }
                    let mut type_args = Vec::with_capacity(gdef.type_params.len());
                    for gp in &gdef.type_params {
                        let concrete = inf_map.get(&gp.name).cloned().ok_or_else(|| {
                            format!(
                                "E0308: cannot infer type parameter `{}` for generic struct `{}`",
                                gp.name, name
                            )
                        })?;
                        type_args.push(concrete);
                    }
                    let mangled = self.instantiate_struct(name, &type_args)?;
                    let info = self
                        .instantiated_structs
                        .borrow()
                        .get(&mangled)
                        .cloned()
                        .unwrap();
                    if values.len() != info.fields.len() {
                        return Err(format!(
                            "E0308: struct `{}` initialization is missing required fields",
                            name
                        ));
                    }
                    let moved_values = std::mem::take(values);
                    *e = Expr::StructInit(mangled.clone(), moved_values);
                    return Ok(Ty::Struct(mangled));
                }
                let info = self
                    .structs
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("E0308: unknown struct `{}`", name))?;
                if !self.is_mod_accessible(name, info.vis, &info.origin, origin) {
                    return Err(format!("E0301: struct `{}` is private", name));
                }
                let mut seen = HashMap::new();
                for (field, expr) in values.iter_mut() {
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
                    let actual =
                        self.check_expr_expected(expr, env, origin, Some(expected), fn_ret)?;
                    if !ty_assignable(expected, &actual) {
                        self.mark_error_span(expr_span(expr));
                        return Err(format!(
                            "E0308: type mismatch for field `{}.{}`",
                            name, field
                        ));
                    }
                    if seen.insert(field.clone(), ()).is_some() {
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
                let mut bt = self.check_expr(base, env, origin)?;
                while let Ty::Ref(inner) | Ty::MutRef(inner) = bt {
                    bt = *inner;
                }
                if let Ty::Struct(name) = bt {
                    let info = self.structs.get(&name).cloned();
                    let fields_map = if let Some(info) = info {
                        if info.vis == Vis::Private && info.origin != origin {
                            return Err(format!("E0301: struct `{}` is private", name));
                        }
                        info.fields
                    } else if let Some(ginst) = self.instantiated_structs.borrow().get(&name) {
                        ginst.fields.iter().cloned().collect()
                    } else {
                        return Err(format!("E0308: unknown struct `{}`", name));
                    };
                    fields_map
                        .get(field)
                        .cloned()
                        .ok_or_else(|| format!("E0308: struct `{}` has no field `{}`", name, field))
                } else {
                    Err("E0308: field access is only valid on struct values".into())
                }
            }
            Expr::OptField(base, field) => {
                let bt = self.check_expr(base, env, origin)?;
                let inner = match bt {
                    Ty::Option(inner) if *inner != Ty::Void => *inner,
                    _ => {
                        self.mark_error_span(expr_span(base));
                        return Err(
                            "E0308: optional chaining `?.` requires an optional struct `Struct?`"
                                .into(),
                        );
                    }
                };
                if let Ty::Struct(name) = inner {
                    let info = self
                        .structs
                        .get(&name)
                        .ok_or_else(|| format!("E0308: unknown struct `{}`", name))?;
                    if info.vis == Vis::Private && info.origin != origin {
                        return Err(format!("E0301: struct `{}` is private", name));
                    }
                    let fty = info.fields.get(field).cloned().ok_or_else(|| {
                        format!("E0308: struct `{}` has no field `{}`", name, field)
                    })?;
                    if matches!(fty, Ty::Option(_)) {
                        Ok(fty)
                    } else {
                        Ok(Ty::Option(Box::new(fty)))
                    }
                } else {
                    self.mark_error_span(expr_span(base));
                    Err(
                        "E0308: optional chaining `?.` requires an optional struct `Struct?`"
                            .into(),
                    )
                }
            }
            Expr::NullCoalesce(lhs, rhs) => {
                let lt = self.check_expr(lhs, env, origin)?;
                let rt = self.check_expr(rhs, env, origin)?;
                let inner = match lt {
                    Ty::Option(inner) if *inner != Ty::Void => *inner,
                    _ if is_null_ty(&lt) => return Ok(rt),
                    _ => {
                        self.mark_error_span(expr_span(lhs));
                        return Err(
                            "E0308: null coalescing `??` left operand must be an optional type `T?`"
                                .into(),
                        );
                    }
                };
                if rt == inner {
                    Ok(inner)
                } else if is_null_ty(&rt) || rt == Ty::Option(Box::new(inner.clone())) {
                    Ok(Ty::Option(Box::new(inner)))
                } else {
                    self.mark_error_span(expr_span(rhs));
                    Err(format!(
                        "E0308: null coalescing fallback has type {:?}, expected {:?}",
                        rt, inner
                    ))
                }
            }
            Expr::Spawn { body, expr } => {
                self.require_std("async", "spawn")?;
                if let Some(ex) = expr {
                    let exp_inner = match expected {
                        Some(Ty::Task(t)) => Some(t.as_ref()),
                        _ => None,
                    };
                    let prev_spawn = self.in_spawn.get();
                    self.in_spawn.set(true);
                    let inner_res = self.check_expr_expected(ex, env, origin, exp_inner, &Ty::Void);
                    self.in_spawn.set(prev_spawn);
                    let inner_ty = inner_res?;
                    return Ok(Ty::Task(Box::new(inner_ty)));
                }
                let prev_spawn = self.in_spawn.get();
                let prev_timeout = self.in_timeout.get();
                let prev_loop = self.loop_depth.get();
                let prev_tx = self.tx_depth.get();
                let prev_stack = std::mem::take(&mut *self.loop_stack.borrow_mut());
                self.in_spawn.set(true);
                self.in_timeout.set(false);
                self.loop_depth.set(0);
                self.tx_depth.set(0);

                let expected_ret = match expected {
                    Some(Ty::Task(t)) => Some((**t).clone()),
                    _ => None,
                };
                let ret_target = expected_ret
                    .clone()
                    .unwrap_or_else(|| Ty::TypeParam("__spawn_infer__".into()));
                self.spawn_ret_stack.borrow_mut().push(expected_ret.clone());

                let mut child_env = env.clone();
                let res = self.check_block(body, &mut child_env, &ret_target, origin, false);

                let inferred = self.spawn_ret_stack.borrow_mut().pop().flatten();
                *self.loop_stack.borrow_mut() = prev_stack;
                self.loop_depth.set(prev_loop);
                self.tx_depth.set(prev_tx);
                self.in_timeout.set(prev_timeout);
                self.in_spawn.set(prev_spawn);

                let returns = res?;
                let actual_ret = expected_ret.or(inferred).unwrap_or(Ty::Void);
                if actual_ret != Ty::Void && !returns {
                    return Err(
                        "E0400: `spawn` block does not return a value on every reachable path"
                            .into(),
                    );
                }
                Ok(Ty::Task(Box::new(actual_ret)))
            }
            Expr::Join(inner) => {
                self.require_std("async", "join")?;
                let t = self.check_expr_expected(inner, env, origin, None, fn_ret)?;
                match t {
                    Ty::Task(res) => {
                        if let Expr::Var(vname) = strip_located(inner) {
                            if !self.moved_tasks.borrow_mut().insert(vname.clone()) {
                                self.mark_error_span(expr_span(inner));
                                return Err(format!(
                                    "E0314: use of moved `Task` value `{}` (already joined)",
                                    vname
                                ));
                            }
                        }
                        Ok(*res)
                    }
                    other => {
                        self.mark_error_span(expr_span(inner));
                        Err(format!(
                            "E0308: `join` requires a `Task<T>` value, found {:?}",
                            other
                        ))
                    }
                }
            }
            Expr::Grad { var, at, body } => {
                self.require_std("ml", "grad")?;
                let at_ty = self.check_expr_expected(at, env, origin, Some(&Ty::F64), fn_ret)?;
                if at_ty != Ty::F64 {
                    self.mark_error_span(expr_span(at));
                    return Err(format!(
                        "E0308: `grad` point must have type f64, got {:?}",
                        at_ty
                    ));
                }
                let mut child = env.clone();
                child.insert(
                    var.clone(),
                    VarInfo {
                        ty: Ty::F64,
                        mutable: false,
                    },
                );
                let prev_loop = self.loop_depth.get();
                let prev_tx = self.tx_depth.get();
                let prev_spawn = self.in_spawn.get();
                let prev_timeout = self.in_timeout.get();
                let prev_stack = std::mem::take(&mut *self.loop_stack.borrow_mut());
                self.in_spawn.set(true);
                self.in_timeout.set(false);
                self.loop_depth.set(0);
                self.tx_depth.set(0);
                let res = self.check_block(body, &mut child, &Ty::F64, origin, false);
                *self.loop_stack.borrow_mut() = prev_stack;
                self.loop_depth.set(prev_loop);
                self.tx_depth.set(prev_tx);
                self.in_timeout.set(prev_timeout);
                self.in_spawn.set(prev_spawn);
                let returns = res?;
                if !returns {
                    return Err(
                        "E0400: `grad` block must return an `f64` value on every path".into(),
                    );
                }
                Ok(Ty::F64)
            }
            Expr::ParMap { var, iter, body } => {
                self.require_std("ml", "par_map")?;
                let it_ty = self.check_expr_expected(iter, env, origin, None, fn_ret)?;
                let elem_ty = match it_ty {
                    Ty::List(inner) => *inner,
                    other => {
                        self.mark_error_span(expr_span(iter));
                        return Err(format!(
                            "E0308: `par_map` source must be a list, got {:?}",
                            other
                        ));
                    }
                };
                let exp_elem = match expected {
                    Some(Ty::List(inner)) => Some((**inner).clone()),
                    _ => None,
                };
                let ret_target = exp_elem
                    .clone()
                    .unwrap_or_else(|| Ty::TypeParam("__spawn_infer__".into()));
                self.spawn_ret_stack.borrow_mut().push(exp_elem.clone());
                let prev_loop = self.loop_depth.get();
                let prev_tx = self.tx_depth.get();
                let prev_spawn = self.in_spawn.get();
                let prev_timeout = self.in_timeout.get();
                let prev_stack = std::mem::take(&mut *self.loop_stack.borrow_mut());
                self.in_spawn.set(true);
                self.in_timeout.set(false);
                self.loop_depth.set(0);
                self.tx_depth.set(0);
                let mut child = env.clone();
                child.insert(
                    var.clone(),
                    VarInfo {
                        ty: elem_ty,
                        mutable: false,
                    },
                );
                let res = self.check_block(body, &mut child, &ret_target, origin, false);
                let inferred = self.spawn_ret_stack.borrow_mut().pop().flatten();
                *self.loop_stack.borrow_mut() = prev_stack;
                self.loop_depth.set(prev_loop);
                self.tx_depth.set(prev_tx);
                self.in_timeout.set(prev_timeout);
                self.in_spawn.set(prev_spawn);
                let returns = res?;
                let out_elem = exp_elem.or(inferred).ok_or_else(|| {
                    "E0400: `par_map` body must return a value on every path".to_string()
                })?;
                if !returns || out_elem == Ty::Void {
                    return Err(
                        "E0400: `par_map` body must return a non-void value on every path".into(),
                    );
                }
                Ok(Ty::List(Box::new(out_elem)))
            }
            Expr::CaptureForeign {
                lang,
                env_args,
                ret_ty,
                timeout_ms,
                ..
            } => {
                self.require_std("foreign", &format!("capture {}", lang))?;
                if self.tx_depth.get() > 0 {
                    return Err(format!(
                        "E0505: `capture {} {{ ... }}` is not allowed inside `transaction` (cannot be rolled back)",
                        lang
                    ));
                }
                if self.in_pure.get() || self.policy.deny_exec || self.policy.safe_mode {
                    return Err(format!(
                        "E0500: `capture {} {{ ... }}` is forbidden in `pure`/`sandbox` or `--deny-exec`/`--safe-mode`",
                        lang
                    ));
                }
                if !self.policy.is_foreign_lang_allowed(lang) {
                    return Err(format!(
                        "E0500: foreign language `{}` is not permitted by `--allow-foreign`",
                        lang
                    ));
                }
                if let Some(t) = timeout_ms {
                    if self.check_expr_expected(t, env, origin, Some(&Ty::I64), fn_ret)? != Ty::I64
                    {
                        self.mark_error_span(expr_span(t));
                        return Err("E0308: foreign block timeout must have type `i64` (ms)".into());
                    }
                }
                for (_, val) in env_args.iter_mut() {
                    let vt = self.check_expr_expected(val, env, origin, None, fn_ret)?;
                    let mut seen = HashSet::new();
                    if !self.is_json_serializable(&vt, &mut seen) {
                        self.mark_error_span(expr_span(val));
                        return Err(format!(
                            "E0308: foreign input value type `{:?}` is not JSON-serializable",
                            vt
                        ));
                    }
                }
                if let Some(rt) = ret_ty {
                    let mut seen = HashSet::new();
                    if !self.is_json_serializable(rt, &mut seen) {
                        return Err(format!(
                            "E0308: foreign return type `{:?}` is not JSON-deserializable",
                            rt
                        ));
                    }
                    Ok(Ty::Result(Box::new(rt.clone()), Box::new(Ty::Str)))
                } else {
                    Ok(Ty::Result(Box::new(Ty::Str), Box::new(Ty::Str)))
                }
            }
            Expr::Var(n) => self.lookup_var_mut_name(n, env, origin).map(|v| v.ty),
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
                        let rhs_inner = match &**r {
                            Expr::Located(inner, _) => &**inner,
                            other => other,
                        };
                        if matches!(op, BinOp::Div | BinOp::Mod)
                            && matches!(rhs_inner, Expr::Int(0))
                        {
                            self.mark_error_span(expr_span(r));
                            return Err("E0310: division or modulo by zero".into());
                        }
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
                if self.in_pure.get() || self.policy.deny_exec || self.policy.safe_mode {
                    return Err(format!(
                        "E0500: Python FFI call `{}.{}()` is forbidden in `pure`/`sandbox` or `--deny-exec`/`--safe-mode`",
                        module, function
                    ));
                }
                if !self.python_imports.contains(module) {
                    return Err(format!(
                        "E0501: Python module `{}` must be imported with `import py.{};`",
                        module, module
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
                if module == "cmath" {
                    Ok(Ty::Str)
                } else {
                    Ok(Ty::F64)
                }
            }
            Expr::MethodCall(receiver, method, args) => {
                // E0313: Check receiver root against explicit `&mut` / `&` borrows in method args.
                if let Some(recv_root) = extract_root_var(receiver) {
                    let mut mut_b = Vec::new();
                    let mut imm_b = Vec::new();
                    for a in args.iter() {
                        collect_arg_borrows(a, &mut mut_b, &mut imm_b);
                    }
                    for (name, sp) in &mut_b {
                        if *name == recv_root {
                            self.mark_error_span(*sp);
                            return Err(format!(
                                "E0313: cannot borrow `{name}` as mutable while it is also used as method receiver `{method}`"
                            ));
                        }
                    }
                    if matches!(strip_located(receiver), Expr::MutRef(_)) {
                        for (name, sp) in &imm_b {
                            if *name == recv_root {
                                self.mark_error_span(*sp);
                                return Err(format!(
                                    "E0313: cannot borrow `{name}` as immutable while it is also mutably borrowed as method receiver `{method}`"
                                ));
                            }
                        }
                    }
                }
                let recv_ty = self.check_expr(receiver, env, origin)?;
                let target_key = match &recv_ty {
                    Ty::Struct(n) | Ty::Enum(n) => Some(n.clone()),
                    Ty::I64 => Some("i64".into()),
                    Ty::F64 => Some("f64".into()),
                    Ty::Bool => Some("bool".into()),
                    Ty::Str => Some("str".into()),
                    _ => None,
                };
                if let Some(tkey) = target_key {
                    if let Some(mangled) = self.methods.get(&(tkey, method.clone())).cloned() {
                        let mut call_args = Vec::with_capacity(args.len() + 1);
                        call_args.push(CallArg {
                            name: None,
                            value: (*receiver.clone()),
                            spread: false,
                        });
                        for a in args.iter() {
                            call_args.push(CallArg {
                                name: None,
                                value: a.clone(),
                                spread: false,
                            });
                        }
                        *e = Expr::Call(mangled, call_args);
                        return self.check_expr_expected(e, env, origin, expected, fn_ret);
                    }
                }
                if let Ty::Result(ok_t, err_t) = recv_ty {
                    match method.as_str() {
                        "is_ok" | "is_err" => {
                            if !args.is_empty() {
                                return Err(format!(
                                    "E0308: `Result.{}()` expects 0 arguments, got {}",
                                    method,
                                    args.len()
                                ));
                            }
                            return Ok(Ty::Bool);
                        }
                        "unwrap" => {
                            if !args.is_empty() {
                                return Err(format!(
                                    "E0308: `Result.unwrap()` expects 0 arguments, got {}",
                                    args.len()
                                ));
                            }
                            return Ok(*ok_t);
                        }
                        "unwrap_err" => {
                            if !args.is_empty() {
                                return Err(format!(
                                    "E0308: `Result.unwrap_err()` expects 0 arguments, got {}",
                                    args.len()
                                ));
                            }
                            return Ok(*err_t);
                        }
                        "unwrap_or" => {
                            if args.len() != 1 {
                                return Err(format!(
                                    "E0308: `Result.unwrap_or()` expects 1 argument, got {}",
                                    args.len()
                                ));
                            }
                            let dt = self.check_expr_expected(
                                &mut args[0],
                                env,
                                origin,
                                Some(&ok_t),
                                fn_ret,
                            )?;
                            if !ty_assignable(&ok_t, &dt) {
                                return Err(format!(
                                    "E0308: `Result.unwrap_or()` fallback has type {:?}, expected {:?}",
                                    dt, ok_t
                                ));
                            }
                            return Ok(*ok_t);
                        }
                        _ => {
                            return Err(format!("E0502: unsupported Result method `{}()`", method));
                        }
                    }
                }
                if recv_ty == Ty::Range {
                    let (arity, ret) = match method.as_str() {
                        "contains" => (1, Ty::Bool),
                        "len" | "start" | "end" => (0, Ty::I64),
                        _ => {
                            return Err(format!("E0502: unsupported Range method `{}()`", method));
                        }
                    };
                    if args.len() != arity {
                        return Err(format!(
                            "E0308: Range method `{}()` expects {} argument(s), but {} were provided",
                            method, arity, args.len()
                        ));
                    }
                    for arg in args {
                        if self.check_expr(arg, env, origin)? != Ty::I64 {
                            self.mark_error_span(expr_span(arg));
                            return Err("E0308: Range method argument must have type i64".into());
                        }
                    }
                    return Ok(ret);
                }
                let elem_ty = match recv_ty {
                    Ty::List(inner) => *inner,
                    _ => {
                        self.mark_error_span(expr_span(receiver));
                        return Err(format!(
                            "E0308: method `{}()` requires a list or Range receiver",
                            method
                        ));
                    }
                };

                let (arity, ret, mutating) = match method.as_str() {
                    "push" => (1, Ty::Void, true),
                    "pop" => (0, elem_ty.clone(), true),
                    "contains" => (1, Ty::Bool, false),
                    "len" => (0, Ty::I64, false),
                    "remove" => (1, elem_ty.clone(), true),
                    "clear" => (0, Ty::Void, true),
                    "sort" => {
                        if !matches!(elem_ty, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str) {
                            return Err(format!(
                                "E0308: `sort()` is not supported on lists of type {:?}",
                                elem_ty
                            ));
                        }
                        (0, Ty::Void, true)
                    }
                    "reverse" => (0, Ty::Void, true),
                    "insert" => (2, Ty::Void, true),
                    _ => {
                        return Err(format!("E0502: unsupported list method `{}()`", method));
                    }
                };

                if args.len() != arity {
                    return Err(format!(
                        "E0308: list method `{}()` expects {} argument(s), but {} were provided",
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
                            "E0500: list method `{}()` requires a mutable local list",
                            method
                        )
                    })?;
                    if self.in_pure.get() && !env.contains_key(root) {
                        self.mark_error_span(expr_span(receiver));
                        return Err(format!(
                            "E0500: cannot mutate global static list `{}` inside a `pure` function or `sandbox` block",
                            root
                        ));
                    }
                    let var = self.lookup_var_ro(root, env, origin)?;
                    if !var.mutable {
                        return Err(format!(
                            "E0500: cannot call mutating method on immutable list `{}`; declare it with `let mut`",
                            root
                        ));
                    }
                }

                match method.as_str() {
                    "push" | "contains" => {
                        let arg_ty = self.check_expr(&mut args[0], env, origin)?;
                        if !ty_assignable(&elem_ty, &arg_ty) {
                            self.mark_error_span(expr_span(&args[0]));
                            return Err(format!(
                                "E0308: argument to list method `{}()` has type {:?}, expected {:?}",
                                method, arg_ty, elem_ty
                            ));
                        }
                    }
                    "remove" => {
                        if self.check_expr(&mut args[0], env, origin)? != Ty::I64 {
                            self.mark_error_span(expr_span(&args[0]));
                            return Err("E0308: `remove()` index must have type i64".into());
                        }
                    }
                    "insert" => {
                        if self.check_expr(&mut args[0], env, origin)? != Ty::I64 {
                            self.mark_error_span(expr_span(&args[0]));
                            return Err("E0308: `insert()` index must have type i64".into());
                        }
                        let val_ty = self.check_expr(&mut args[1], env, origin)?;
                        if !ty_assignable(&elem_ty, &val_ty) {
                            self.mark_error_span(expr_span(&args[1]));
                            return Err(format!(
                                "E0308: `insert()` value has type {:?}, expected {:?}",
                                val_ty, elem_ty
                            ));
                        }
                    }
                    _ => {}
                }
                Ok(ret)
            }
            Expr::GenericCall(name, type_args, args) => {
                let mut resolved_args = Vec::with_capacity(type_args.len());
                for ta in type_args.iter() {
                    let mut c = ta.clone();
                    self.resolve_ty_in_place(&mut c, origin)?;
                    resolved_args.push(c);
                }
                let (mangled, _info) = self.instantiate_fn(name, &resolved_args)?;
                let moved_args = std::mem::take(args);
                *e = Expr::Call(mangled, moved_args);
                self.check_expr_expected(e, env, origin, expected, fn_ret)
            }
            Expr::Call(n, args) => {
                // E0313: Simplified Rust-style exclusive borrow check with root-var projection
                // stripping (Field/OptField/Index) and shallow recursive walk (Ternary/Tuple/etc.).
                {
                    let mut mut_borrows = std::collections::HashSet::new();
                    let mut imm_borrows = std::collections::HashSet::new();
                    for a in args.iter() {
                        let mut mut_b = Vec::new();
                        let mut imm_b = Vec::new();
                        collect_arg_borrows(&a.value, &mut mut_b, &mut imm_b);
                        for (vname, sp) in mut_b {
                            if !mut_borrows.insert(vname) {
                                self.mark_error_span(sp);
                                return Err(format!(
                                    "E0313: cannot borrow `{vname}` as mutable more than once in the same call"
                                ));
                            }
                            if imm_borrows.contains(vname) {
                                self.mark_error_span(sp);
                                return Err(format!(
                                    "E0313: cannot borrow `{vname}` as mutable because it is also borrowed as immutable in the same call"
                                ));
                            }
                        }
                        for (vname, sp) in imm_b {
                            if mut_borrows.contains(vname) {
                                self.mark_error_span(sp);
                                return Err(format!(
                                    "E0313: cannot borrow `{vname}` as immutable because it is also borrowed as mutable in the same call"
                                ));
                            }
                            imm_borrows.insert(vname);
                        }
                    }
                }
                if self.in_pure.get()
                    && matches!(
                        n.as_str(),
                        "print"
                            | "println"
                            | "write"
                            | "rand_seed"
                            | "rand_int"
                            | "rand_float"
                            | "tensor_randn"
                            | "fs_read"
                            | "fs_exists"
                            | "map_set"
                            | "map_remove"
                            | "set_insert"
                            | "set_remove"
                    )
                {
                    return Err(format!(
                        "E0500: cannot call impure builtin `{}` inside a `pure` function or `sandbox` block",
                        n
                    ));
                }
                if n == "assert" {
                    if args.is_empty()
                        || args.len() > 2
                        || args.iter().any(|a| a.name.is_some() || a.spread)
                    {
                        return Err("E0308: `assert` expects 1 or 2 positional arguments: `assert(cond)` or `assert(cond, msg)`".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Bool),
                        fn_ret,
                    )? != Ty::Bool
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `assert` condition must have type bool".into());
                    }
                    if args.len() == 2
                        && self.check_expr_expected(
                            &mut args[1].value,
                            env,
                            origin,
                            Some(&Ty::Str),
                            fn_ret,
                        )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[1].value));
                        return Err("E0308: `assert` message must have type str".into());
                    }
                    return Ok(Ty::Void);
                }
                if n == "panic" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0308: `panic` expects 1 positional string argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `panic` message must have type str".into());
                    }
                    return Ok(Ty::Void);
                }
                // AI/ML Tensor builtins
                if matches!(n.as_str(), "tensor_sum" | "tensor_mean") {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(format!(
                            "E0402: `{}` expects 1 positional [f64] argument",
                            n
                        ));
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    let at = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&f64_list),
                        fn_ret,
                    )?;
                    if at != f64_list {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `{}` expects [f64], got {:?}", n, at));
                    }
                    return Ok(Ty::F64);
                }
                if n == "tensor_dot" {
                    if args.len() != 2
                        || args[0].name.is_some()
                        || args[1].name.is_some()
                        || args[0].spread
                        || args[1].spread
                    {
                        return Err(
                            "E0402: `tensor_dot` expects 2 positional [f64] arguments".into()
                        );
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    for arg in args.iter_mut() {
                        let at = self.check_expr_expected(
                            &mut arg.value,
                            env,
                            origin,
                            Some(&f64_list),
                            fn_ret,
                        )?;
                        if at != f64_list {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!("E0308: `tensor_dot` expects [f64], got {:?}", at));
                        }
                    }
                    return Ok(Ty::F64);
                }
                if n == "tensor_scale" {
                    if args.len() != 2
                        || args[0].name.is_some()
                        || args[1].name.is_some()
                        || args[0].spread
                        || args[1].spread
                    {
                        return Err("E0402: `tensor_scale` expects ([f64], f64)".into());
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    let at0 = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&f64_list),
                        fn_ret,
                    )?;
                    if at0 != f64_list {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!(
                            "E0308: `tensor_scale` expects [f64], got {:?}",
                            at0
                        ));
                    }
                    let at1 = self.check_expr_expected(
                        &mut args[1].value,
                        env,
                        origin,
                        Some(&Ty::F64),
                        fn_ret,
                    )?;
                    if at1 != Ty::F64 {
                        self.mark_error_span(expr_span(&args[1].value));
                        return Err(format!(
                            "E0308: `tensor_scale` factor expects f64, got {:?}",
                            at1
                        ));
                    }
                    return Ok(f64_list);
                }
                if matches!(n.as_str(), "tensor_add" | "tensor_sub" | "tensor_mul") {
                    if args.len() != 2
                        || args[0].name.is_some()
                        || args[1].name.is_some()
                        || args[0].spread
                        || args[1].spread
                    {
                        return Err(format!(
                            "E0402: `{}` expects 2 positional [f64] arguments",
                            n
                        ));
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    for arg in args.iter_mut() {
                        let at = self.check_expr_expected(
                            &mut arg.value,
                            env,
                            origin,
                            Some(&f64_list),
                            fn_ret,
                        )?;
                        if at != f64_list {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!("E0308: `{}` expects [f64], got {:?}", n, at));
                        }
                    }
                    return Ok(f64_list);
                }
                if matches!(n.as_str(), "tensor_relu" | "tensor_sigmoid") {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(format!(
                            "E0402: `{}` expects 1 positional [f64] argument",
                            n
                        ));
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    let at = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&f64_list),
                        fn_ret,
                    )?;
                    if at != f64_list {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `{}` expects [f64], got {:?}", n, at));
                    }
                    return Ok(f64_list);
                }
                if n == "tensor_argmax" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(
                            "E0402: `tensor_argmax` expects 1 positional [f64] argument".into()
                        );
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    let at = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&f64_list),
                        fn_ret,
                    )?;
                    if at != f64_list {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!(
                            "E0308: `tensor_argmax` expects [f64], got {:?}",
                            at
                        ));
                    }
                    return Ok(Ty::I64);
                }
                if n == "tensor_zeros" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(
                            "E0402: `tensor_zeros` expects 1 positional i64 argument".into()
                        );
                    }
                    let at = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::I64),
                        fn_ret,
                    )?;
                    if at != Ty::I64 {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `tensor_zeros` expects i64, got {:?}", at));
                    }
                    return Ok(Ty::List(Box::new(Ty::F64)));
                }
                if matches!(n.as_str(), "tensor_softmax" | "tensor_norm") {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(format!(
                            "E0402: `{}` expects 1 positional [f64] argument",
                            n
                        ));
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    let at = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&f64_list),
                        fn_ret,
                    )?;
                    if at != f64_list {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `{}` expects [f64], got {:?}", n, at));
                    }
                    return Ok(f64_list);
                }
                if matches!(
                    n.as_str(),
                    "tensor_cosine_sim" | "mse_loss" | "cross_entropy"
                ) {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(format!(
                            "E0402: `{}` expects 2 positional [f64] arguments",
                            n
                        ));
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    for arg in args.iter_mut() {
                        let at = self.check_expr_expected(
                            &mut arg.value,
                            env,
                            origin,
                            Some(&f64_list),
                            fn_ret,
                        )?;
                        if at != f64_list {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!("E0308: `{}` expects [f64], got {:?}", n, at));
                        }
                    }
                    return Ok(Ty::F64);
                }
                if n == "tensor_clip" {
                    if args.len() != 3 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0402: `tensor_clip` expects 3 positional arguments ([f64], f64, f64)"
                                .into(),
                        );
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    let at0 = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&f64_list),
                        fn_ret,
                    )?;
                    if at0 != f64_list {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `tensor_clip` expects [f64], got {:?}", at0));
                    }
                    for i in 1..3 {
                        let ati = self.check_expr_expected(
                            &mut args[i].value,
                            env,
                            origin,
                            Some(&Ty::F64),
                            fn_ret,
                        )?;
                        if ati != Ty::F64 {
                            self.mark_error_span(expr_span(&args[i].value));
                            return Err(format!(
                                "E0308: `tensor_clip` bound expects f64, got {:?}",
                                ati
                            ));
                        }
                    }
                    return Ok(f64_list);
                }
                if n == "tensor_randn" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(
                            "E0402: `tensor_randn` expects 1 positional i64 argument".into()
                        );
                    }
                    let at = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::I64),
                        fn_ret,
                    )?;
                    if at != Ty::I64 {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `tensor_randn` expects i64, got {:?}", at));
                    }
                    return Ok(Ty::List(Box::new(Ty::F64)));
                }
                if n == "matmul" {
                    if args.len() != 5 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0402: `matmul` expects 5 positional arguments ([f64], [f64], m: i64, k: i64, n: i64)"
                                .into(),
                        );
                    }
                    let f64_list = Ty::List(Box::new(Ty::F64));
                    for i in 0..2 {
                        let ati = self.check_expr_expected(
                            &mut args[i].value,
                            env,
                            origin,
                            Some(&f64_list),
                            fn_ret,
                        )?;
                        if ati != f64_list {
                            self.mark_error_span(expr_span(&args[i].value));
                            return Err(format!("E0308: `matmul` expects [f64], got {:?}", ati));
                        }
                    }
                    for i in 2..5 {
                        let ati = self.check_expr_expected(
                            &mut args[i].value,
                            env,
                            origin,
                            Some(&Ty::I64),
                            fn_ret,
                        )?;
                        if ati != Ty::I64 {
                            self.mark_error_span(expr_span(&args[i].value));
                            return Err(format!(
                                "E0308: `matmul` dimension expects i64, got {:?}",
                                ati
                            ));
                        }
                    }
                    return Ok(f64_list);
                }
                // Project 41: Math Library
                if matches!(
                    n.as_str(),
                    "sqrt" | "sin" | "cos" | "tan" | "floor" | "ceil" | "fabs"
                ) {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(format!(
                            "E0402: `{}` expects 1 positional numeric argument",
                            n
                        ));
                    }
                    let at = self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::F64),
                        fn_ret,
                    )?;
                    if !matches!(at, Ty::F64 | Ty::I64) {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `{}` expects f64 or i64, got {:?}", n, at));
                    }
                    return Ok(Ty::F64);
                }
                if n == "pow" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err("E0402: `pow` expects 2 positional numeric arguments".into());
                    }
                    for a in args.iter_mut() {
                        let at = self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::F64),
                            fn_ret,
                        )?;
                        if !matches!(at, Ty::F64 | Ty::I64) {
                            self.mark_error_span(expr_span(&a.value));
                            return Err(format!("E0308: `pow` expects f64 or i64, got {:?}", at));
                        }
                    }
                    return Ok(Ty::F64);
                }
                // Project 42: Random Library
                if n == "rand_seed" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0308: `rand_seed` expects 1 positional i64 argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::I64),
                        fn_ret,
                    )? != Ty::I64
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `rand_seed` expects i64".into());
                    }
                    return Ok(Ty::Void);
                }
                if n == "rand_int" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0308: `rand_int` expects 2 positional i64 arguments (min, max)"
                                .into(),
                        );
                    }
                    for a in args.iter_mut() {
                        if self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::I64),
                            fn_ret,
                        )? != Ty::I64
                        {
                            self.mark_error_span(expr_span(&a.value));
                            return Err("E0308: `rand_int` arguments must be i64".into());
                        }
                    }
                    return Ok(Ty::I64);
                }
                if n == "rand_float" {
                    if !args.is_empty() {
                        return Err("E0308: `rand_float` expects 0 arguments".into());
                    }
                    return Ok(Ty::F64);
                }
                // Velox 2.2 table-driven standard library (10 modules x 10 functions)
                if let Some((module, param_tys, ret_ty)) = lookup_stdlib_builtin(n) {
                    self.require_std(module, n)?;
                    if args.len() != param_tys.len()
                        || args.iter().any(|a| a.name.is_some() || a.spread)
                    {
                        return Err(format!(
                            "E0402: `{n}` expects {} positional arguments",
                            param_tys.len()
                        ));
                    }
                    for (a, exp) in args.iter_mut().zip(param_tys.iter()) {
                        let got =
                            self.check_expr_expected(&mut a.value, env, origin, Some(exp), fn_ret)?;
                        if got != *exp {
                            self.mark_error_span(expr_span(&a.value));
                            return Err(format!(
                                "E0308: `{n}` argument expected {:?}, got {:?}",
                                exp, got
                            ));
                        }
                    }
                    return Ok(ret_ty);
                }
                // Velox 2.1+ standard library builtins: std.time, std.str, std.path, std.regex, std.uuid, std.base64, std.os, dbg
                if n == "time_unix_ms" {
                    self.require_std("time", "time_unix_ms")?;
                    if !args.is_empty() {
                        return Err("E0402: `time_unix_ms` expects 0 arguments".into());
                    }
                    return Ok(Ty::I64);
                }
                if n == "str_trim" {
                    self.require_std("str", "str_trim")?;
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0402: `str_trim` expects 1 positional str argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `str_trim` input must be str".into());
                    }
                    return Ok(Ty::Str);
                }
                if n == "path_basename" {
                    self.require_std("path", "path_basename")?;
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(
                            "E0402: `path_basename` expects 1 positional str argument".into()
                        );
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `path_basename` input must be str".into());
                    }
                    return Ok(Ty::Str);
                }
                if n == "regex_match" {
                    self.require_std("regex", "regex_match")?;
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0402: `regex_match` expects 2 positional str arguments (pattern, text)"
                                .into(),
                        );
                    }
                    for a in args.iter_mut() {
                        if self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::Str),
                            fn_ret,
                        )? != Ty::Str
                        {
                            self.mark_error_span(expr_span(&a.value));
                            return Err("E0308: `regex_match` arguments must be str".into());
                        }
                    }
                    return Ok(Ty::Bool);
                }
                if n == "uuid_v4" {
                    self.require_std("uuid", "uuid_v4")?;
                    if !args.is_empty() {
                        return Err("E0402: `uuid_v4` expects 0 arguments".into());
                    }
                    return Ok(Ty::Str);
                }
                if n == "base64_encode" {
                    self.require_std("base64", "base64_encode")?;
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(
                            "E0402: `base64_encode` expects 1 positional str argument".into()
                        );
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `base64_encode` input must be str".into());
                    }
                    return Ok(Ty::Str);
                }
                if n == "os_name" {
                    self.require_std("os", "os_name")?;
                    if !args.is_empty() {
                        return Err("E0402: `os_name` expects 0 arguments".into());
                    }
                    return Ok(Ty::Str);
                }
                if n == "dbg" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0402: `dbg` expects 1 positional argument".into());
                    }
                    let t = self.check_expr(&mut args[0].value, env, origin)?;
                    return Ok(t);
                }
                // Velox 2.1+ standard library builtins: std.env, std.crypto, std.net
                if n == "env_get" {
                    self.require_std("env", "env_get")?;
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0402: `env_get` expects 1 positional str argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `env_get` key must be str".into());
                    }
                    return Ok(Ty::Str);
                }
                if n == "hash_fnv1a" {
                    self.require_std("crypto", "hash_fnv1a")?;
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0402: `hash_fnv1a` expects 1 positional str argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `hash_fnv1a` input must be str".into());
                    }
                    return Ok(Ty::I64);
                }
                if n == "url_encode" {
                    self.require_std("net", "url_encode")?;
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0402: `url_encode` expects 1 positional str argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `url_encode` input must be str".into());
                    }
                    return Ok(Ty::Str);
                }
                // Project 43: File System Library
                if n == "fs_read" {
                    self.require_std("fs", "fs_read")?;
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0308: `fs_read` expects 1 positional str argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `fs_read` path must be str".into());
                    }
                    return Ok(Ty::Result(Box::new(Ty::Str), Box::new(Ty::Str)));
                }
                if n == "fs_write" {
                    self.require_std("fs", "fs_write")?;
                    if self.tx_depth.get() > 0 {
                        return Err(
                            "E0505: `fs_write` is not allowed inside `transaction` (cannot be rolled back)"
                                .into(),
                        );
                    }
                    if self.in_pure.get() || self.policy.deny_fs_write || self.policy.safe_mode {
                        return Err(
                            "E0500: `fs_write` is forbidden in `pure`/`sandbox` or `--deny-fs-write`/`--safe-mode`"
                                .into(),
                        );
                    }
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0308: `fs_write` expects 2 positional str arguments (path, content)"
                                .into(),
                        );
                    }
                    for a in args.iter_mut() {
                        if self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::Str),
                            fn_ret,
                        )? != Ty::Str
                        {
                            self.mark_error_span(expr_span(&a.value));
                            return Err("E0308: `fs_write` arguments must be str".into());
                        }
                    }
                    return Ok(Ty::Result(Box::new(Ty::I64), Box::new(Ty::Str)));
                }
                if matches!(n.as_str(), "fs_exists" | "fs_remove" | "fs_mkdir") {
                    self.require_std("fs", n)?;
                    if matches!(n.as_str(), "fs_remove" | "fs_mkdir")
                        && (self.in_pure.get()
                            || self.policy.deny_fs_write
                            || self.policy.safe_mode)
                    {
                        return Err(format!(
                            "E0500: `{}` is forbidden in `pure`/`sandbox` or `--deny-fs-write`/`--safe-mode`",
                            n
                        ));
                    }
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(format!("E0308: `{}` expects 1 positional str argument", n));
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!("E0308: `{}` path must be str", n));
                    }
                    return Ok(Ty::Bool);
                }
                // Project 44: JSON Library
                if n == "json_get_str" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0308: `json_get_str` expects 2 positional str arguments (json, key)"
                                .into(),
                        );
                    }
                    for a in args.iter_mut() {
                        if self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::Str),
                            fn_ret,
                        )? != Ty::Str
                        {
                            return Err("E0308: `json_get_str` arguments must be str".into());
                        }
                    }
                    return Ok(Ty::Result(Box::new(Ty::Str), Box::new(Ty::Str)));
                }
                if n == "json_get_int" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0308: `json_get_int` expects 2 positional str arguments (json, key)"
                                .into(),
                        );
                    }
                    for a in args.iter_mut() {
                        if self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::Str),
                            fn_ret,
                        )? != Ty::Str
                        {
                            return Err("E0308: `json_get_int` arguments must be str".into());
                        }
                    }
                    return Ok(Ty::Result(Box::new(Ty::I64), Box::new(Ty::Str)));
                }
                if n == "json_get_bool" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0308: `json_get_bool` expects 2 positional str arguments (json, key)"
                                .into(),
                        );
                    }
                    for a in args.iter_mut() {
                        if self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::Str),
                            fn_ret,
                        )? != Ty::Str
                        {
                            return Err("E0308: `json_get_bool` arguments must be str".into());
                        }
                    }
                    return Ok(Ty::Result(Box::new(Ty::Bool), Box::new(Ty::Str)));
                }
                if n == "json_stringify_kv" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err("E0308: `json_stringify_kv` expects 2 positional str arguments (key, val)".into());
                    }
                    for a in args.iter_mut() {
                        if self.check_expr_expected(
                            &mut a.value,
                            env,
                            origin,
                            Some(&Ty::Str),
                            fn_ret,
                        )? != Ty::Str
                        {
                            return Err("E0308: `json_stringify_kv` arguments must be str".into());
                        }
                    }
                    return Ok(Ty::Str);
                }
                // Project 45: String Formatting
                if n == "format" {
                    if args.is_empty() || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0308: `format` expects at least 1 positional format string argument"
                                .into(),
                        );
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err("E0308: `format` first argument must be str".into());
                    }
                    let fmt_lit = match &args[0].value {
                        Expr::Str(s) => Some(s.as_str()),
                        Expr::Located(inner, _) => match &**inner {
                            Expr::Str(s) => Some(s.as_str()),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(fmt_s) = fmt_lit {
                        let expected_args = fmt_s.matches("{}").count();
                        let actual_args = args.len() - 1;
                        if expected_args != actual_args {
                            self.mark_error_span(expr_span(&args[0].value));
                            return Err(format!(
                                "E0402: `format` expects {} argument(s) for `{{}}` placeholders, got {}",
                                expected_args, actual_args
                            ));
                        }
                    }
                    for a in args.iter_mut().skip(1) {
                        let at =
                            self.check_expr_expected(&mut a.value, env, origin, None, fn_ret)?;
                        if !matches!(at, Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str) {
                            self.mark_error_span(expr_span(&a.value));
                            return Err(format!(
                                "E0308: `format` argument must be i64, f64, bool, or str, got {:?}",
                                at
                            ));
                        }
                    }
                    return Ok(Ty::Str);
                }
                // Project 46: HashMap
                if n == "map_new" {
                    if !args.is_empty() {
                        return Err("E0308: `map_new` expects 0 arguments".into());
                    }
                    return Ok(Ty::HashMap);
                }
                if n == "map_set" {
                    if args.len() != 3 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0402: `map_set` expects 3 positional arguments (map, key, value)"
                                .into(),
                        );
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::HashMap),
                        fn_ret,
                    )? != Ty::HashMap
                    {
                        return Err("E0308: `map_set` first argument must be HashMap".into());
                    }
                    if self.check_expr_expected(
                        &mut args[1].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        return Err("E0308: `map_set` key must be str".into());
                    }
                    if self.check_expr_expected(
                        &mut args[2].value,
                        env,
                        origin,
                        Some(&Ty::I64),
                        fn_ret,
                    )? != Ty::I64
                    {
                        return Err("E0308: `map_set` value must be i64".into());
                    }
                    return Ok(Ty::Void);
                }
                if n == "map_get" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(
                            "E0402: `map_get` expects 2 positional arguments (map, key)".into()
                        );
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::HashMap),
                        fn_ret,
                    )? != Ty::HashMap
                    {
                        return Err("E0308: `map_get` first argument must be HashMap".into());
                    }
                    if self.check_expr_expected(
                        &mut args[1].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        return Err("E0308: `map_get` key must be str".into());
                    }
                    return Ok(Ty::Result(Box::new(Ty::I64), Box::new(Ty::Str)));
                }
                if n == "map_has" || n == "map_remove" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(format!(
                            "E0308: `{}` expects 2 positional arguments (map, key)",
                            n
                        ));
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::HashMap),
                        fn_ret,
                    )? != Ty::HashMap
                    {
                        return Err(format!("E0308: `{}` first argument must be HashMap", n));
                    }
                    if self.check_expr_expected(
                        &mut args[1].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        return Err(format!("E0308: `{}` key must be str", n));
                    }
                    return Ok(Ty::Bool);
                }
                if n == "map_len" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0308: `map_len` expects 1 positional HashMap argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::HashMap),
                        fn_ret,
                    )? != Ty::HashMap
                    {
                        return Err("E0308: `map_len` argument must be HashMap".into());
                    }
                    return Ok(Ty::I64);
                }
                // Project 47: HashSet
                if n == "set_new" {
                    if !args.is_empty() {
                        return Err("E0308: `set_new` expects 0 arguments".into());
                    }
                    return Ok(Ty::HashSet);
                }
                if n == "set_insert" || n == "set_contains" || n == "set_remove" {
                    if args.len() != 2 || args.iter().any(|a| a.name.is_some() || a.spread) {
                        return Err(format!(
                            "E0308: `{}` expects 2 positional arguments (set, value)",
                            n
                        ));
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::HashSet),
                        fn_ret,
                    )? != Ty::HashSet
                    {
                        return Err(format!("E0308: `{}` first argument must be HashSet", n));
                    }
                    if self.check_expr_expected(
                        &mut args[1].value,
                        env,
                        origin,
                        Some(&Ty::Str),
                        fn_ret,
                    )? != Ty::Str
                    {
                        return Err(format!("E0308: `{}` value must be str", n));
                    }
                    return Ok(Ty::Bool);
                }
                if n == "set_len" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err("E0308: `set_len` expects 1 positional HashSet argument".into());
                    }
                    if self.check_expr_expected(
                        &mut args[0].value,
                        env,
                        origin,
                        Some(&Ty::HashSet),
                        fn_ret,
                    )? != Ty::HashSet
                    {
                        return Err("E0308: `set_len` argument must be HashSet".into());
                    }
                    return Ok(Ty::I64);
                }
                if n == "print" || n == "println" || n == "write" {
                    if args.len() != 1 || args[0].name.is_some() || args[0].spread {
                        return Err(format!(
                            "E0308: `{}` expects exactly one positional argument",
                            n
                        ));
                    }
                    let t = self.check_expr(&mut args[0].value, env, origin)?;
                    if !matches!(
                        t,
                        Ty::I64 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Any | Ty::Union(_)
                    ) {
                        self.mark_error_span(expr_span(&args[0].value));
                        return Err(format!(
                            "E0308: `{}` does not support values of type {:?}",
                            n, t
                        ));
                    }
                    return Ok(Ty::Void);
                }
                if let Some(cand) = self.find_mod_candidate(n, |c| {
                    self.fns.contains_key(c)
                        || self.generic_fns.contains_key(c)
                        || self.instantiated_fn_infos.borrow().contains_key(c)
                }) {
                    *n = cand;
                }
                if let Some(gdef) = self.generic_fns.get(n).cloned() {
                    let mut inf_map = HashMap::new();
                    for (idx, arg) in args.iter_mut().enumerate() {
                        let at =
                            self.check_expr_expected(&mut arg.value, env, origin, None, fn_ret)?;
                        if let Some((_, pt)) = gdef.params.get(idx) {
                            infer_type_param(pt, &at, &mut inf_map);
                        }
                    }
                    if let Some(exp) = expected {
                        infer_type_param(&gdef.ret, exp, &mut inf_map);
                    }
                    let mut type_args = Vec::with_capacity(gdef.type_params.len());
                    for gp in &gdef.type_params {
                        let concrete = inf_map.get(&gp.name).cloned().ok_or_else(|| {
                            format!(
                                "E0308: cannot infer type parameter `{}` in call to `{}`",
                                gp.name, n
                            )
                        })?;
                        type_args.push(concrete);
                    }
                    let (mangled, _info) = self.instantiate_fn(n, &type_args)?;
                    let moved_args = std::mem::take(args);
                    *e = Expr::Call(mangled, moved_args);
                    return self.check_expr_expected(e, env, origin, expected, fn_ret);
                }
                let info = self
                    .fns
                    .get(n)
                    .cloned()
                    .or_else(|| self.instantiated_fn_infos.borrow().get(n).cloned())
                    .ok_or_else(|| format!("E0101: undefined function `{}`", n))?;
                if !self.is_mod_accessible(n, info.vis, &info.origin, origin) {
                    return Err(format!(
                        "E0301: `{}` is private and cannot be called here",
                        n
                    ));
                }
                if n == "write_file"
                    && (self.in_pure.get() || self.policy.deny_fs_write || self.policy.safe_mode)
                {
                    return Err(
                        "E0500: `write_file` is forbidden in `pure`/`sandbox` or `--deny-fs-write`/`--safe-mode`"
                            .into(),
                    );
                }
                if self.in_pure.get() && !info.is_pure {
                    return Err(format!(
                        "E0500: cannot call impure function `{}` inside a `pure` function or `sandbox` block",
                        n
                    ));
                }

                let has_spread = args.iter().any(|a| a.spread);
                if has_spread {
                    if args.iter().any(|a| a.name.is_some()) {
                        return Err(format!(
                            "E0308: call to `{}` cannot mix spread and named arguments",
                            n
                        ));
                    }
                    let spread_count = args.iter().filter(|a| a.spread).count();
                    if spread_count > 1 || !args.last().map(|a| a.spread).unwrap_or(false) {
                        return Err(format!(
                            "E0308: spread argument in call to `{}` must appear at most once at the end",
                            n
                        ));
                    }
                    let fixed_count = args.len() - 1;
                    if fixed_count > info.params.len() {
                        return Err(format!(
                            "E0308: `{}` expects at most {} arguments, but {} were provided",
                            n,
                            info.params.len(),
                            fixed_count
                        ));
                    }
                    for (arg, param) in args[..fixed_count].iter_mut().zip(&info.params) {
                        let t = self.check_expr_expected(
                            &mut arg.value,
                            env,
                            origin,
                            Some(param),
                            fn_ret,
                        )?;
                        if &t != param {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!(
                                "E0308: argument to `{}` has type {:?}, but {:?} was expected",
                                n, t, param
                            ));
                        }
                    }
                    let spread_arg = &mut args[fixed_count];
                    let spread_ty = self.check_expr(&mut spread_arg.value, env, origin)?;
                    let spread_elem = match spread_ty {
                        Ty::List(inner) => *inner,
                        _ => {
                            self.mark_error_span(expr_span(&spread_arg.value));
                            return Err(format!(
                                "E0308: spread argument to `{}` must be a list, found {:?}",
                                n, spread_ty
                            ));
                        }
                    };
                    for rem_ty in &info.params[fixed_count..] {
                        if *rem_ty != spread_elem {
                            return Err(format!(
                                "E0308: spread argument `[{:?}]` cannot bind to parameter of type {:?}",
                                spread_elem, rem_ty
                            ));
                        }
                    }
                    return Ok(info.ret);
                }

                let mut assigned = vec![false; info.params.len()];
                let mut seen_named = false;
                let mut pos_idx = 0usize;

                for arg in args.iter_mut() {
                    if let Some(ref arg_name) = arg.name {
                        seen_named = true;
                        let Some(idx) = info.param_names.iter().position(|p| p == arg_name) else {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!(
                                "E0308: unknown parameter `{}` in call to `{}`",
                                arg_name, n
                            ));
                        };
                        if assigned[idx] {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!(
                                "E0308: parameter `{}` in call to `{}` specified more than once",
                                arg_name, n
                            ));
                        }
                        let t = self.check_expr_expected(
                            &mut arg.value,
                            env,
                            origin,
                            Some(&info.params[idx]),
                            fn_ret,
                        )?;
                        if !ty_assignable(&info.params[idx], &t) {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!(
                                "E0308: argument `{}` to `{}` has type {:?}, but {:?} was expected",
                                arg_name, n, t, info.params[idx]
                            ));
                        }
                        assigned[idx] = true;
                    } else {
                        if seen_named {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!(
                                "E0308: positional argument cannot follow named argument in call to `{}`",
                                n
                            ));
                        }
                        if pos_idx >= info.params.len() {
                            return Err(format!(
                                "E0308: `{}` expects {} arguments, but {} were provided",
                                n,
                                info.params.len(),
                                args.len()
                            ));
                        }
                        let t = self.check_expr_expected(
                            &mut arg.value,
                            env,
                            origin,
                            Some(&info.params[pos_idx]),
                            fn_ret,
                        )?;
                        if !ty_assignable(&info.params[pos_idx], &t) {
                            self.mark_error_span(expr_span(&arg.value));
                            return Err(format!(
                                "E0308: argument to `{}` has type {:?}, but {:?} was expected",
                                n, t, info.params[pos_idx]
                            ));
                        }
                        assigned[pos_idx] = true;
                        pos_idx += 1;
                    }
                }

                for (idx, is_set) in assigned.iter().enumerate() {
                    if !is_set && !info.has_default.get(idx).copied().unwrap_or(false) {
                        return Err(format!(
                            "E0308: missing required argument `{}` in call to `{}`",
                            info.param_names[idx], n
                        ));
                    }
                }
                Ok(info.ret)
            }
        }
    }
}

#[allow(dead_code)]
fn types_compatible(expected: &Ty, actual: &Ty) -> bool {
    expected == actual
        || matches!(
            (expected, actual),
            (Ty::Option(_), Ty::Option(inner)) if **inner == Ty::Void
        )
}

fn extract_root_var(expr: &Expr) -> Option<&str> {
    match strip_located(expr) {
        Expr::Var(name) => Some(name.as_str()),
        Expr::Field(base, _)
        | Expr::OptField(base, _)
        | Expr::Index(base, _)
        | Expr::Ref(base)
        | Expr::MutRef(base) => extract_root_var(base),
        _ => None,
    }
}

fn collect_arg_borrows<'a>(
    expr: &'a Expr,
    mut_b: &mut Vec<(&'a str, Option<Span>)>,
    imm_b: &mut Vec<(&'a str, Option<Span>)>,
) {
    match strip_located(expr) {
        Expr::MutRef(inner) => {
            if let Some(root) = extract_root_var(inner) {
                mut_b.push((root, expr_span(expr)));
            }
        }
        Expr::Ref(inner) => {
            if let Some(root) = extract_root_var(inner) {
                imm_b.push((root, expr_span(expr)));
            }
        }
        Expr::Ternary(c, y, n) => {
            collect_arg_borrows(c, mut_b, imm_b);
            collect_arg_borrows(y, mut_b, imm_b);
            collect_arg_borrows(n, mut_b, imm_b);
        }
        Expr::NullCoalesce(l, r) | Expr::Bin(l, _, r) => {
            collect_arg_borrows(l, mut_b, imm_b);
            collect_arg_borrows(r, mut_b, imm_b);
        }
        Expr::Neg(x) | Expr::Not(x) | Expr::Spread(x) => {
            collect_arg_borrows(x, mut_b, imm_b);
        }
        Expr::Tuple(items) | Expr::Array(items) => {
            for it in items {
                collect_arg_borrows(it, mut_b, imm_b);
            }
        }
        Expr::Match(scrut, arms) => {
            collect_arg_borrows(scrut, mut_b, imm_b);
            for arm in arms {
                collect_arg_borrows(&arm.value, mut_b, imm_b);
            }
        }
        _ => {}
    }
}

fn lookup_stdlib_builtin(name: &str) -> Option<(&'static str, &'static [Ty], Ty)> {
    use Ty::{Bool, Str, Void, F64, I64};
    const S1: &[Ty] = &[Str];
    const S2: &[Ty] = &[Str, Str];
    const S3: &[Ty] = &[Str, Str, Str];
    const SI: &[Ty] = &[Str, I64];
    const SII: &[Ty] = &[Str, I64, I64];
    const I1: &[Ty] = &[I64];
    const I2: &[Ty] = &[I64, I64];
    const F1: &[Ty] = &[F64];
    const E0: &[Ty] = &[];
    let row: (&'static str, &'static [Ty], Ty) = match name {
        // std.str (9 new + str_trim)
        "str_trim_start" | "str_trim_end" | "str_upper" | "str_lower" => ("str", S1, Str),
        "str_starts_with" | "str_ends_with" | "str_contains" => ("str", S2, Bool),
        "str_replace" => ("str", S3, Str),
        "str_repeat" => ("str", SI, Str),
        // std.path (9 new + path_basename)
        "path_dirname" | "path_ext" | "path_stem" | "path_normalize" => ("path", S1, Str),
        "path_join" | "path_with_ext" => ("path", S2, Str),
        "path_is_abs" | "path_is_rel" => ("path", S1, Bool),
        "path_has_ext" => ("path", S2, Bool),
        // std.base64 (9 new + base64_encode)
        "base64_decode"
        | "base64_url_encode"
        | "base64_url_decode"
        | "base64_encode_nopad"
        | "hex_encode"
        | "hex_decode" => ("base64", S1, Str),
        "base64_is_valid" => ("base64", S1, Bool),
        "base64_encoded_len" => ("base64", I1, I64),
        "base64_decoded_len" => ("base64", S1, I64),
        // std.net (9 new + url_encode)
        "url_decode" | "url_scheme" | "url_host" | "url_path" | "url_query" => ("net", S1, Str),
        "url_port" => ("net", S1, I64),
        "url_is_http" | "url_is_https" | "net_is_ipv4" => ("net", S1, Bool),
        // std.time (9 new + time_unix_ms)
        "time_unix_sec" | "time_unix_ns" | "time_mono_ms" | "time_mono_ns"
        | "time_current_year" => ("time", E0, I64),
        "time_sleep_ms" => ("time", I1, Void),
        "time_is_leap_year" => ("time", I1, Bool),
        "time_days_in_month" => ("time", I2, I64),
        "time_elapsed_ms" => ("time", I1, I64),
        // std.env (9 new + env_get)
        "env_get_or" => ("env", S2, Str),
        "env_has" | "env_unset" | "env_is_set_nonempty" => ("env", S1, Bool),
        "env_set" => ("env", S2, Bool),
        "env_home" | "env_tmp_dir" | "env_user" | "env_path" => ("env", E0, Str),
        // std.os (9 new + os_name)
        "os_arch" | "os_cwd" | "os_hostname" => ("os", E0, Str),
        "os_pid" | "os_ppid" | "os_uid" | "os_gid" | "os_cpu_count" => ("os", E0, I64),
        "os_is_unix" => ("os", E0, Bool),
        // std.crypto (9 new + hash_fnv1a)
        "hash_fnv1a_hex" | "hash_crc32_hex" => ("crypto", S1, Str),
        "hash_djb2" | "hash_sdbm" | "hash_crc32" => ("crypto", S1, I64),
        "crypto_const_eq" => ("crypto", S2, Bool),
        "crypto_xor" => ("crypto", SI, Str),
        "crypto_is_hex" => ("crypto", S1, Bool),
        "crypto_rand_u64" => ("crypto", E0, I64),
        // std.regex (9 new + regex_match)
        "regex_match_icase" => ("regex", S2, Bool),
        "regex_is_valid" | "regex_is_email" | "regex_is_digits" | "regex_is_alpha"
        | "regex_is_alnum" => ("regex", S1, Bool),
        "regex_find_pos" | "regex_find_end" | "regex_count" => ("regex", S2, I64),
        // std.uuid (9 new + uuid_v4)
        "uuid_nil" | "uuid_max" => ("uuid", E0, Str),
        "uuid_is_valid" | "uuid_is_nil" => ("uuid", S1, Bool),
        "uuid_version" | "uuid_variant" => ("uuid", S1, I64),
        "uuid_compact" | "uuid_upper" | "uuid_lower" => ("uuid", S1, Str),
        // std.csv (10 functions)
        "csv_row_count" | "csv_col_count" => ("csv", S1, I64),
        "csv_row" | "csv_field" => ("csv", SI, Str),
        "csv_cell" => ("csv", SII, Str),
        "csv_header" | "csv_escape" => ("csv", S1, Str),
        "csv_join2" => ("csv", S2, Str),
        "csv_join3" => ("csv", S3, Str),
        "csv_is_valid" => ("csv", S1, Bool),
        // std.log (10 functions)
        "log_info" | "log_warn" | "log_error" | "log_debug" | "log_trace" | "log_fatal_msg" => {
            ("log", S1, Void)
        }
        "log_set_level" => ("log", I1, Void),
        "log_get_level" => ("log", E0, I64),
        "log_is_enabled" => ("log", I1, Bool),
        "log_kv" => ("log", S2, Void),
        // std.bit (10 functions)
        "bit_popcount" | "bit_clz" | "bit_ctz" => ("bit", I1, I64),
        "bit_rotl" | "bit_rotr" | "bit_set" | "bit_clear" | "bit_toggle" => ("bit", I2, I64),
        "bit_get" => ("bit", I2, Bool),
        "bit_is_pow2" => ("bit", I1, Bool),
        // std.rand (10 functions)
        "rand_seed" => ("rand", I1, Void),
        "rand_u64" | "rand_sign" => ("rand", E0, I64),
        "rand_range" => ("rand", I2, I64),
        "rand_bool" => ("rand", E0, Bool),
        "rand_f64" | "rand_normal" => ("rand", E0, F64),
        "rand_chance" => ("rand", F1, Bool),
        "rand_dice" => ("rand", I1, I64),
        "rand_hex" => ("rand", I1, Str),
        // std.toml (10 functions)
        "toml_get_str" | "toml_kv_line" => ("toml", S2, Str),
        "toml_get_int" => ("toml", S2, I64),
        "toml_get_bool" | "toml_has_key" | "toml_has_section" => ("toml", S2, Bool),
        "toml_count_keys" | "toml_count_sections" => ("toml", S1, I64),
        "toml_is_valid" => ("toml", S1, Bool),
        "toml_section_header" => ("toml", S1, Str),
        // std.cli (10 functions)
        "cli_argc" | "cli_pos_count" => ("cli", E0, I64),
        "cli_arg" | "cli_pos_arg" => ("cli", I1, Str),
        "cli_program" => ("cli", E0, Str),
        "cli_has_flag" | "cli_has_opt" | "cli_is_flag" => ("cli", S1, Bool),
        "cli_opt" => ("cli", S2, Str),
        "cli_opt_int" => ("cli", SI, I64),
        // built-in input (io)
        "input" => ("io", S1, Str),
        "input_line" => ("io", E0, Str),
        _ => return None,
    };
    Some(row)
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}
