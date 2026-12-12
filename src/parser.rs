use crate::ast::*;
use crate::lexer::{Span, SpannedToken, Tok};
use std::collections::HashSet;

pub struct Parser {
    toks: Vec<SpannedToken>,
    pos: usize,
    last_span: Option<Span>,
    error_span: Option<Span>,
    condition_depth: usize,
    struct_names: HashSet<String>,
    mod_names: HashSet<String>,
    current_mod_prefix: Vec<String>,
}

impl Parser {
    pub fn new(toks: Vec<Tok>) -> Self {
        let tokens = toks
            .into_iter()
            .map(|kind| SpannedToken {
                kind,
                span: Span::default(),
            })
            .collect();
        Self::new_spanned(tokens)
    }

    pub fn new_spanned(mut toks: Vec<SpannedToken>) -> Self {
        if !matches!(toks.last().map(|t| &t.kind), Some(Tok::Eof)) {
            toks.push(SpannedToken {
                kind: Tok::Eof,
                span: Span::default(),
            });
        }
        let mut struct_names = HashSet::new();
        let mut mod_names = HashSet::new();
        for w in toks.windows(2) {
            if w[0].kind == Tok::Struct {
                if let Tok::Ident(ref name) = w[1].kind {
                    struct_names.insert(name.clone());
                }
            } else if w[0].kind == Tok::Mod {
                if let Tok::Ident(ref name) = w[1].kind {
                    mod_names.insert(name.clone());
                }
            }
        }
        Self {
            toks,
            pos: 0,
            last_span: None,
            error_span: None,
            condition_depth: 0,
            struct_names,
            mod_names,
            current_mod_prefix: Vec::new(),
        }
    }

    fn qualify_name(&self, name: &str) -> String {
        if self.current_mod_prefix.is_empty() {
            name.to_string()
        } else {
            format!("{}::{}", self.current_mod_prefix.join("::"), name)
        }
    }

    fn current_span(&self) -> Span {
        self.toks
            .get(self.pos)
            .map(|t| t.span)
            .or(self.last_span)
            .unwrap_or_default()
    }

    pub fn program_with_span(mut self) -> Result<Program, (String, Span)> {
        match self.program() {
            Ok(program) => Ok(program),
            Err(message) => {
                let span = self.error_span.unwrap_or_else(|| self.current_span());
                Err((message, span))
            }
        }
    }
    fn peek(&self) -> &Tok {
        self.toks
            .get(self.pos)
            .or_else(|| self.toks.last())
            .map(|t| &t.kind)
            .unwrap_or(&Tok::Eof)
    }

    fn bump(&mut self) -> Tok {
        let token = self.toks.get(self.pos).cloned().unwrap_or(SpannedToken {
            kind: Tok::Eof,
            span: Span::default(),
        });

        if token.kind != Tok::Eof {
            self.pos += 1;
            self.last_span = Some(token.span);
        }
        token.kind
    }
    fn eat(&mut self, t: &Tok) -> Result<(), String> {
        if self.peek() == t {
            self.bump();
            Ok(())
        } else {
            self.error_span = Some(self.current_span());
            Err(format!(
                "E0103: expected `{}`, got `{}`",
                tok_desc(t),
                tok_desc(self.peek())
            ))
        }
    }
    fn ident(&mut self) -> Result<String, String> {
        match self.bump() {
            Tok::Ident(s) => Ok(s),
            t => {
                self.error_span = self.last_span;
                Err(format!("expected ident, got {:?}", t))
            }
        }
    }

    fn fresh_internal_name(&self, prefix: &str) -> String {
        let mut suffix = self.pos;
        loop {
            let candidate = format!("__velox_{}_{}", prefix, suffix);
            if !self
                .toks
                .iter()
                .any(|token| matches!(&token.kind, Tok::Ident(name) if name.as_str() == candidate))
            {
                return candidate;
            }
            suffix += 1;
        }
    }
    fn ty(&mut self) -> Result<Ty, String> {
        let first = self.opt_ty()?;
        if *self.peek() != Tok::Pipe {
            return Ok(first);
        }
        let mut variants = vec![first];
        while *self.peek() == Tok::Pipe {
            self.bump();
            variants.push(self.opt_ty()?);
        }
        Ok(Ty::Union(variants))
    }

    fn opt_ty(&mut self) -> Result<Ty, String> {
        let mut base = self.base_ty()?;
        while *self.peek() == Tok::Question {
            self.bump();
            base = Ty::Option(Box::new(base));
        }
        Ok(base)
    }

    fn type_args_list(&mut self) -> Result<Vec<Ty>, String> {
        self.eat(&Tok::Lt)?;
        let mut args = Vec::new();
        if *self.peek() != Tok::Gt {
            loop {
                args.push(self.ty()?);
                if *self.peek() == Tok::Comma {
                    self.bump();
                    if *self.peek() == Tok::Gt {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.eat(&Tok::Gt)?;
        Ok(args)
    }

    fn type_params_decl(&mut self) -> Result<Vec<GenericParam>, String> {
        if *self.peek() != Tok::Lt {
            return Ok(Vec::new());
        }
        self.bump();
        let mut params = Vec::new();
        if *self.peek() != Tok::Gt {
            loop {
                let name = self.ident()?;
                let mut bounds = Vec::new();
                if *self.peek() == Tok::Colon {
                    self.bump();
                    loop {
                        bounds.push(self.ident()?);
                        if *self.peek() == Tok::Plus {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                }
                params.push(GenericParam { name, bounds });
                if *self.peek() == Tok::Comma {
                    self.bump();
                    if *self.peek() == Tok::Gt {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.eat(&Tok::Gt)?;
        Ok(params)
    }

    fn base_ty(&mut self) -> Result<Ty, String> {
        if *self.peek() == Tok::Amp {
            self.bump();
            if *self.peek() == Tok::Mut {
                self.bump();
                return Ok(Ty::MutRef(Box::new(self.opt_ty()?)));
            }
            return Ok(Ty::Ref(Box::new(self.opt_ty()?)));
        }
        if *self.peek() == Tok::LParen {
            self.bump();
            if *self.peek() == Tok::RParen {
                self.bump();
                return Ok(Ty::Void);
            }
            let mut tys = vec![self.ty()?];
            while *self.peek() == Tok::Comma {
                self.bump();
                if *self.peek() == Tok::RParen {
                    break;
                }
                tys.push(self.ty()?);
            }
            self.eat(&Tok::RParen)?;
            return if tys.len() == 1 {
                Ok(tys.into_iter().next().unwrap())
            } else {
                Ok(Ty::Tuple(tys))
            };
        }
        if *self.peek() == Tok::LBracket {
            self.bump();
            let inner = self.ty()?;
            self.eat(&Tok::RBracket)?;
            return Ok(Ty::List(Box::new(inner)));
        }
        match self.bump() {
            Tok::Ident(mut s) => {
                while *self.peek() == Tok::ColonColon {
                    self.bump();
                    let seg = self.ident()?;
                    s = format!("{}::{}", s, seg);
                }
                match s.as_str() {
                    "i64" => Ok(Ty::I64),
                    "f64" => Ok(Ty::F64),
                    "bool" => Ok(Ty::Bool),
                    "str" => Ok(Ty::Str),
                    "void" => Ok(Ty::Void),
                    "any" => Ok(Ty::Any),
                    "Range" => Ok(Ty::Range),
                    "Task" => {
                        let args = self.type_args_list()?;
                        if args.len() != 1 {
                            return Err(format!(
                                "Task expects 1 type argument, got {}",
                                args.len()
                            ));
                        }
                        Ok(Ty::Task(Box::new(args.into_iter().next().unwrap())))
                    }
                    "Result" => {
                        let args = self.type_args_list()?;
                        if args.len() != 2 {
                            return Err(format!(
                                "Result expects 2 type arguments, got {}",
                                args.len()
                            ));
                        }
                        let mut it = args.into_iter();
                        Ok(Ty::Result(
                            Box::new(it.next().unwrap()),
                            Box::new(it.next().unwrap()),
                        ))
                    }
                    _ => {
                        if *self.peek() == Tok::Lt {
                            let args = self.type_args_list()?;
                            Ok(Ty::GenericStruct(s, args))
                        } else {
                            Ok(Ty::Struct(s))
                        }
                    }
                }
            }
            t => {
                self.error_span = self.last_span;
                Err(format!("expected type, got {:?}", t))
            }
        }
    }

    pub fn program(&mut self) -> Result<Program, String> {
        let mut prog = Program {
            fns: Vec::new(),
            structs: Vec::new(),
            type_aliases: Vec::new(),
            traits: Vec::new(),
            impls: Vec::new(),
            enums: Vec::new(),
            statics: Vec::new(),
            tests: Vec::new(),
            python_imports: Vec::new(),
        };
        self.parse_items_until(&Tok::Eof, &mut prog)?;
        Ok(prog)
    }

    fn parse_items_until(&mut self, end_tok: &Tok, prog: &mut Program) -> Result<(), String> {
        while self.peek() != end_tok {
            if *self.peek() == Tok::Eof {
                return Err("unexpected EOF: missing `}`".into());
            }
            if matches!(self.peek(), Tok::Ident(s) if s == "import") {
                self.bump();
                let module = self.ident()?;
                if prog.python_imports.contains(&module) {
                    return Err(format!(
                        "E0500: Python module `{}` is imported more than once",
                        module
                    ));
                }
                prog.python_imports.push(module);
                self.eat(&Tok::Semi)?;
                continue;
            }

            let mut pre_async = false;
            let mut pre_trace = false;
            while matches!(self.peek(), Tok::Async | Tok::Trace) {
                match self.bump() {
                    Tok::Async => pre_async = true,
                    Tok::Trace => pre_trace = true,
                    _ => unreachable!(),
                }
            }

            let pre_cached = if *self.peek() == Tok::Cache {
                self.bump();
                true
            } else {
                false
            };

            let vis = match self.peek() {
                Tok::Public => {
                    self.bump();
                    Vis::Public
                }
                Tok::Export => {
                    self.bump();
                    Vis::Export
                }
                _ => Vis::Private,
            };

            while matches!(self.peek(), Tok::Async | Tok::Trace) {
                match self.bump() {
                    Tok::Async => pre_async = true,
                    Tok::Trace => pre_trace = true,
                    _ => unreachable!(),
                }
            }

            if pre_cached && !matches!(self.peek(), Tok::Fn | Tok::Cache) {
                self.error_span = Some(self.current_span());
                return Err("E0103: `cache` modifier is only valid on functions".into());
            }
            if (pre_async || pre_trace) && !matches!(self.peek(), Tok::Fn | Tok::Cache) {
                self.error_span = Some(self.current_span());
                return Err(
                    "E0103: `async` and `trace` modifiers are only valid on functions".into(),
                );
            }

            match self.peek() {
                Tok::Mod => {
                    self.bump();
                    let mod_name = self.ident()?;
                    self.mod_names.insert(mod_name.clone());
                    self.eat(&Tok::LBrace)?;
                    self.current_mod_prefix.push(mod_name);
                    self.parse_items_until(&Tok::RBrace, prog)?;
                    self.current_mod_prefix.pop();
                    self.eat(&Tok::RBrace)?;
                }
                Tok::Static => {
                    self.bump();
                    let mut_ = if *self.peek() == Tok::Mut {
                        self.bump();
                        true
                    } else {
                        false
                    };
                    let raw_name = self.ident()?;
                    let name = self.qualify_name(&raw_name);
                    let ty = if *self.peek() == Tok::Colon {
                        self.bump();
                        Some(self.ty()?)
                    } else {
                        None
                    };
                    self.eat(&Tok::Eq)?;
                    let init = self.expr()?;
                    self.eat(&Tok::Semi)?;
                    prog.statics.push(StaticDef {
                        name,
                        vis,
                        origin: String::new(),
                        mut_,
                        ty,
                        init,
                    });
                }
                Tok::Test => {
                    if vis != Vis::Private {
                        self.error_span = Some(self.current_span());
                        return Err("E0103: `test` blocks cannot have visibility modifiers".into());
                    }
                    self.bump();
                    let name = match self.bump() {
                        Tok::Str(s) => s,
                        other => {
                            self.error_span = self.last_span;
                            return Err(format!(
                                "E0103: expected test name string after `test`, got `{}`",
                                tok_desc(&other)
                            ));
                        }
                    };
                    let body = self.block()?;
                    let full_name = if self.current_mod_prefix.is_empty() {
                        name
                    } else {
                        format!("{}::{}", self.current_mod_prefix.join("::"), name)
                    };
                    prog.tests.push(TestDef {
                        name: full_name,
                        origin: String::new(),
                        body,
                    });
                }
                Tok::Struct => {
                    self.bump();
                    let raw_name = self.ident()?;
                    let name = self.qualify_name(&raw_name);
                    self.struct_names.insert(name.clone());
                    let type_params = self.type_params_decl()?;
                    self.eat(&Tok::LBrace)?;
                    let mut fields = Vec::new();
                    while *self.peek() != Tok::RBrace {
                        let field = self.ident()?;
                        self.eat(&Tok::Colon)?;
                        let ty = self.ty()?;
                        fields.push((field, ty));
                        if *self.peek() == Tok::Comma || *self.peek() == Tok::Semi {
                            self.bump();
                        } else if *self.peek() != Tok::RBrace {
                            return Err("expected `,` or `}` in struct".into());
                        }
                    }
                    self.eat(&Tok::RBrace)?;
                    prog.structs.push(StructDef {
                        name,
                        vis,
                        origin: String::new(),
                        type_params,
                        fields,
                    });
                }
                Tok::Type => {
                    self.bump();
                    let raw_name = self.ident()?;
                    let name = self.qualify_name(&raw_name);
                    self.eat(&Tok::Eq)?;
                    let ty = self.ty()?;
                    self.eat(&Tok::Semi)?;
                    prog.type_aliases.push(TypeAliasDef {
                        name,
                        vis,
                        origin: String::new(),
                        ty,
                    });
                }
                Tok::Enum => {
                    self.bump();
                    let raw_name = self.ident()?;
                    let name = self.qualify_name(&raw_name);
                    self.eat(&Tok::LBrace)?;
                    let mut variants = Vec::new();
                    while *self.peek() != Tok::RBrace {
                        let vname = self.ident()?;
                        let mut fields = Vec::new();
                        if *self.peek() == Tok::LParen {
                            self.bump();
                            if *self.peek() != Tok::RParen {
                                loop {
                                    fields.push(self.ty()?);
                                    if *self.peek() == Tok::Comma {
                                        self.bump();
                                        if *self.peek() == Tok::RParen {
                                            break;
                                        }
                                    } else {
                                        break;
                                    }
                                }
                            }
                            self.eat(&Tok::RParen)?;
                        }
                        variants.push(EnumVariant {
                            name: vname,
                            fields,
                        });
                        if *self.peek() == Tok::Comma || *self.peek() == Tok::Semi {
                            self.bump();
                        } else if *self.peek() != Tok::RBrace {
                            return Err("expected `,` or `}` in enum".into());
                        }
                    }
                    self.eat(&Tok::RBrace)?;
                    prog.enums.push(EnumDef {
                        name,
                        vis,
                        origin: String::new(),
                        variants,
                    });
                }
                Tok::Trait => {
                    self.bump();
                    let raw_name = self.ident()?;
                    let name = self.qualify_name(&raw_name);
                    self.eat(&Tok::LBrace)?;
                    let mut methods = Vec::new();
                    while *self.peek() != Tok::RBrace {
                        self.eat(&Tok::Fn)?;
                        let mname = self.ident()?;
                        self.eat(&Tok::LParen)?;
                        let mut params = Vec::new();
                        if *self.peek() != Tok::RParen {
                            loop {
                                if matches!(self.peek(), Tok::Ident(s) if s == "self") {
                                    self.bump();
                                    params.push(("self".into(), Ty::TypeParam("Self".into())));
                                } else {
                                    let p = self.ident()?;
                                    self.eat(&Tok::Colon)?;
                                    let t = self.ty()?;
                                    params.push((p, t));
                                }
                                if *self.peek() == Tok::Comma {
                                    self.bump();
                                    if *self.peek() == Tok::RParen {
                                        break;
                                    }
                                } else {
                                    break;
                                }
                            }
                        }
                        self.eat(&Tok::RParen)?;
                        let ret = if *self.peek() == Tok::Arrow {
                            self.bump();
                            self.ty()?
                        } else {
                            Ty::Void
                        };
                        self.eat(&Tok::Semi)?;
                        methods.push(TraitMethodSig {
                            name: mname,
                            params,
                            ret,
                        });
                    }
                    self.eat(&Tok::RBrace)?;
                    prog.traits.push(TraitDef {
                        name,
                        vis,
                        origin: String::new(),
                        methods,
                    });
                }
                Tok::Impl => {
                    self.bump();
                    let first = self.ident()?;
                    let (trait_name, target_name) = if *self.peek() == Tok::For {
                        self.bump();
                        let target = self.ident()?;
                        (Some(first), self.qualify_name(&target))
                    } else {
                        (None, self.qualify_name(&first))
                    };
                    self.eat(&Tok::LBrace)?;
                    let mut methods = Vec::new();
                    while *self.peek() != Tok::RBrace {
                        let mvis = match self.peek() {
                            Tok::Public => {
                                self.bump();
                                Vis::Public
                            }
                            _ => Vis::Private,
                        };
                        methods.push(self.method_def(mvis, &target_name)?);
                    }
                    self.eat(&Tok::RBrace)?;
                    prog.impls.push(ImplDef {
                        trait_name,
                        target_name,
                        origin: String::new(),
                        methods,
                    });
                }
                _ => {
                    let mut f = self.fn_def(vis)?;
                    f.name = self.qualify_name(&f.name);
                    if pre_cached {
                        f.cached = true;
                    }
                    if pre_trace {
                        let body = std::mem::take(&mut f.body);
                        f.body = vec![Stmt::Trace(body)];
                    }
                    prog.fns.push(f);
                }
            }
        }
        Ok(())
    }

    fn method_def(&mut self, vis: Vis, target_name: &str) -> Result<FnDef, String> {
        self.eat(&Tok::Fn)?;
        let name = self.ident()?;
        let mut type_params = self.type_params_decl()?;
        self.eat(&Tok::LParen)?;
        let mut params = Vec::new();
        let mut default_params = Vec::new();
        let mut seen_default = false;
        if *self.peek() != Tok::RParen {
            loop {
                if matches!(self.peek(), Tok::Ident(s) if s == "self") {
                    self.bump();
                    let self_ty = match target_name {
                        "i64" => Ty::I64,
                        "f64" => Ty::F64,
                        "bool" => Ty::Bool,
                        "str" => Ty::Str,
                        _ => Ty::Struct(target_name.to_string()),
                    };
                    params.push(("self".into(), self_ty));
                    default_params.push(None);
                } else {
                    let p = self.ident()?;
                    self.eat(&Tok::Colon)?;
                    let t = self.ty()?;
                    let def = if *self.peek() == Tok::Eq {
                        self.bump();
                        seen_default = true;
                        Some(self.expr()?)
                    } else {
                        if seen_default {
                            self.error_span = self.last_span;
                            return Err(format!(
                                "E0308: non-default parameter `{}` cannot follow a default parameter",
                                p
                            ));
                        }
                        None
                    };
                    params.push((p, t));
                    default_params.push(def);
                }
                if *self.peek() == Tok::Comma {
                    self.bump();
                    if *self.peek() == Tok::RParen {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.eat(&Tok::RParen)?;
        self.where_clause(&mut type_params)?;
        let ret = if *self.peek() == Tok::Arrow {
            self.bump();
            self.ty()?
        } else {
            Ty::Void
        };
        let body = self.block()?;
        Ok(FnDef {
            name,
            vis,
            origin: String::new(),
            is_extern: false,
            cached: false,
            type_params,
            params,
            default_params,
            ret,
            body,
        })
    }

    fn where_clause(&mut self, type_params: &mut [GenericParam]) -> Result<(), String> {
        if *self.peek() != Tok::Where {
            return Ok(());
        }
        self.bump();
        loop {
            let name = self.ident()?;
            let param = type_params
                .iter_mut()
                .find(|param| param.name == name)
                .ok_or_else(|| {
                    format!(
                        "E0308: `where` constraint refers to unknown type parameter `{}`",
                        name
                    )
                })?;
            self.eat(&Tok::Colon)?;
            loop {
                let bound = self.ident()?;
                if !param.bounds.contains(&bound) {
                    param.bounds.push(bound);
                }
                if *self.peek() != Tok::Plus {
                    break;
                }
                self.bump();
            }
            if *self.peek() != Tok::Comma {
                break;
            }
            self.bump();
        }
        Ok(())
    }

    fn fn_def(&mut self, vis: Vis) -> Result<FnDef, String> {
        let cached = if *self.peek() == Tok::Cache {
            self.bump();
            true
        } else {
            false
        };
        self.eat(&Tok::Fn)?;
        let name = self.ident()?;
        let mut type_params = self.type_params_decl()?;
        self.eat(&Tok::LParen)?;
        let mut params = Vec::new();
        let mut default_params = Vec::new();
        let mut seen_default = false;
        if *self.peek() != Tok::RParen {
            loop {
                let p = self.ident()?;
                self.eat(&Tok::Colon)?;
                let t = self.ty()?;
                let def = if *self.peek() == Tok::Eq {
                    self.bump();
                    seen_default = true;
                    Some(self.expr()?)
                } else {
                    if seen_default {
                        self.error_span = self.last_span;
                        return Err(format!(
                            "E0308: non-default parameter `{}` cannot follow a default parameter",
                            p
                        ));
                    }
                    None
                };
                params.push((p, t));
                default_params.push(def);
                if *self.peek() == Tok::Comma {
                    self.bump();
                    if *self.peek() == Tok::RParen {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.eat(&Tok::RParen)?;
        self.where_clause(&mut type_params)?;
        let ret = if *self.peek() == Tok::Arrow {
            self.bump();
            self.ty()?
        } else {
            Ty::Void
        };
        let body = self.block()?;
        Ok(FnDef {
            name,
            vis,
            origin: String::new(),
            is_extern: false,
            cached,
            type_params,
            params,
            default_params,
            ret,
            body,
        })
    }

    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.eat(&Tok::LBrace)?;
        let mut stmts = Vec::new();
        while *self.peek() != Tok::RBrace {
            if *self.peek() == Tok::Eof {
                return Err("unexpected EOF: missing `}`".into());
            }
            stmts.push(self.stmt()?);
        }
        self.eat(&Tok::RBrace)?;
        Ok(stmts)
    }

    fn stmt(&mut self) -> Result<Stmt, String> {
        match self.peek() {
            Tok::Seal => {
                self.bump();
                let name = self.ident()?;
                let ty = if *self.peek() == Tok::Colon {
                    self.bump();
                    Some(self.ty()?)
                } else {
                    None
                };
                self.eat(&Tok::Eq)?;
                let init = self.expr()?;
                self.eat(&Tok::Semi)?;
                Ok(Stmt::Let {
                    name,
                    mut_: false,
                    ty,
                    init,
                })
            }
            Tok::Let => {
                self.bump();
                let mut_ = if *self.peek() == Tok::Mut {
                    self.bump();
                    true
                } else {
                    false
                };
                if *self.peek() == Tok::LParen {
                    self.bump();
                    let mut bindings = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            let inner_mut = if *self.peek() == Tok::Mut {
                                self.bump();
                                true
                            } else {
                                false
                            };
                            let name = self.ident()?;
                            bindings.push((name, mut_ || inner_mut));
                            if *self.peek() == Tok::Comma {
                                self.bump();
                                if *self.peek() == Tok::RParen {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    self.eat(&Tok::RParen)?;
                    if bindings.len() < 2 {
                        self.error_span = self.last_span;
                        return Err("tuple destructuring requires at least two bindings".into());
                    }
                    let ty = if *self.peek() == Tok::Colon {
                        self.bump();
                        Some(self.ty()?)
                    } else {
                        None
                    };
                    self.eat(&Tok::Eq)?;
                    let init = self.expr()?;
                    self.eat(&Tok::Semi)?;
                    return Ok(Stmt::LetTuple { bindings, ty, init });
                }
                let name = self.ident()?;
                if *self.peek() == Tok::LBrace && !mut_ {
                    self.bump();
                    let mut fields = Vec::new();
                    while *self.peek() != Tok::RBrace {
                        let mut field_mut = false;
                        if *self.peek() == Tok::Mut {
                            self.bump();
                            field_mut = true;
                        }
                        let fname = self.ident()?;
                        let bind_name = if *self.peek() == Tok::Colon {
                            self.bump();
                            if *self.peek() == Tok::Mut {
                                self.bump();
                                field_mut = true;
                            }
                            self.ident()?
                        } else {
                            fname.clone()
                        };
                        fields.push((fname, bind_name, field_mut));
                        if *self.peek() == Tok::Comma {
                            self.bump();
                            if *self.peek() == Tok::RBrace {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    self.eat(&Tok::RBrace)?;
                    self.eat(&Tok::Eq)?;
                    let init = self.expr()?;
                    self.eat(&Tok::Semi)?;
                    return Ok(Stmt::LetStruct {
                        struct_name: name,
                        fields,
                        init,
                    });
                }
                let ty = if *self.peek() == Tok::Colon {
                    self.bump();
                    Some(self.ty()?)
                } else {
                    None
                };
                self.eat(&Tok::Eq)?;
                let init = self.expr()?;
                self.eat(&Tok::Semi)?;
                Ok(Stmt::Let {
                    name,
                    mut_,
                    ty,
                    init,
                })
            }
            Tok::Break => {
                self.bump();
                let label = if let Tok::Label(l) = self.peek().clone() {
                    self.bump();
                    Some(l)
                } else {
                    None
                };
                let value = if *self.peek() != Tok::Semi {
                    Some(self.expr()?)
                } else {
                    None
                };
                self.eat(&Tok::Semi)?;
                Ok(Stmt::Break { label, value })
            }
            Tok::Continue => {
                self.bump();
                let label = if let Tok::Label(l) = self.peek().clone() {
                    self.bump();
                    Some(l)
                } else {
                    None
                };
                self.eat(&Tok::Semi)?;
                Ok(Stmt::Continue { label })
            }
            Tok::Label(label) => {
                let label = label.clone();
                self.bump();
                self.eat(&Tok::Colon)?;
                match self.peek() {
                    Tok::While
                    | Tok::For
                    | Tok::Parallel
                    | Tok::Until
                    | Tok::Repeat
                    | Tok::Retry
                    | Tok::Batch => {
                        let inner = self.stmt()?;
                        Ok(Stmt::Labeled(label, Box::new(inner)))
                    }
                    Tok::Loop => {
                        self.bump();
                        let body = self.block()?;
                        if *self.peek() == Tok::Semi {
                            self.bump();
                        }
                        Ok(Stmt::Expr(Expr::Loop {
                            label: Some(label),
                            body,
                        }))
                    }
                    other => {
                        let other = other.clone();
                        self.error_span = Some(self.current_span());
                        Err(format!(
                            "expected `loop`, `while`, or `for` after label `'{}` , got {:?}",
                            label, other
                        ))
                    }
                }
            }
            Tok::Defer => {
                self.bump();
                if *self.peek() == Tok::LBrace {
                    let stmts = self.block()?;
                    Ok(Stmt::Defer(stmts))
                } else {
                    let e = self.expr()?;
                    self.eat(&Tok::Semi)?;
                    Ok(Stmt::Defer(vec![Stmt::Expr(e)]))
                }
            }
            Tok::Unless => {
                self.bump();
                let cond = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::Unless { cond, body })
            }
            Tok::Until => {
                self.bump();
                let cond = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::Until { cond, body })
            }
            Tok::Pulse => {
                self.bump();
                let every = self.ident()?;
                if every != "every" {
                    self.error_span = self.last_span;
                    return Err(format!("E0103: expected `every`, got `{}`", every));
                }
                let interval = self.expr()?;
                if matches!(self.peek(), Tok::Ident(unit) if unit == "ms") {
                    self.bump();
                }
                let first_name = self.fresh_internal_name("pulse_first");
                let sleep = Stmt::Expr(Expr::Call(
                    "sleep_ms".into(),
                    vec![CallArg {
                        name: None,
                        value: interval,
                        spread: false,
                    }],
                ));
                let mut body = vec![
                    Stmt::If(
                        Expr::Not(Box::new(Expr::Var(first_name.clone()))),
                        vec![sleep],
                        Vec::new(),
                    ),
                    Stmt::Assign(first_name.clone(), Expr::Bool(false)),
                ];
                body.extend(self.block()?);
                Ok(Stmt::If(
                    Expr::Bool(true),
                    vec![
                        Stmt::Let {
                            name: first_name,
                            mut_: true,
                            ty: Some(Ty::Bool),
                            init: Expr::Bool(true),
                        },
                        Stmt::While(Expr::Bool(true), body),
                    ],
                    Vec::new(),
                ))
            }
            Tok::Repeat => {
                self.bump();
                let count = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::Repeat { count, body })
            }
            Tok::Bench => {
                self.bump();
                let label = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::Bench { label, body })
            }
            Tok::Retry => {
                self.bump();
                let count = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::Retry { count, body })
            }
            Tok::Batch => {
                self.bump();
                let var = self.ident()?;
                self.eat(&Tok::In)?;
                let source = self.expr()?;
                let kw = self.ident()?;
                if kw != "size" {
                    self.error_span = self.last_span;
                    return Err(format!("E0103: expected `size`, got `{}`", kw));
                }
                let size = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::Batch {
                    var,
                    source,
                    size,
                    body,
                })
            }
            Tok::Shard => {
                self.bump();
                let var = self.ident()?;
                self.eat(&Tok::In)?;
                let source = self.expr()?;
                let size_kw = self.ident()?;
                if size_kw != "size" {
                    self.error_span = self.last_span;
                    return Err(format!("E0103: expected `size`, got `{}`", size_kw));
                }
                let size = self.expr()?;
                let body = self.block()?;

                let source_name = self.fresh_internal_name("shard_source");
                let size_name = self.fresh_internal_name("shard_size");
                let index_name = self.fresh_internal_name("shard_index");
                let length = Expr::MethodCall(
                    Box::new(Expr::Var(source_name.clone())),
                    "len".into(),
                    Vec::new(),
                );
                let size_var = Expr::Var(size_name.clone());
                let count = Expr::Bin(
                    Box::new(Expr::Bin(
                        Box::new(length.clone()),
                        BinOp::Add,
                        Box::new(Expr::Bin(
                            Box::new(size_var.clone()),
                            BinOp::Sub,
                            Box::new(Expr::Int(1)),
                        )),
                    )),
                    BinOp::Div,
                    Box::new(size_var.clone()),
                );
                let chunk_start = Expr::Bin(
                    Box::new(Expr::Var(index_name.clone())),
                    BinOp::Mul,
                    Box::new(size_var.clone()),
                );
                let chunk_end_candidate = Expr::Bin(
                    Box::new(chunk_start.clone()),
                    BinOp::Add,
                    Box::new(size_var),
                );
                let chunk_end = Expr::Ternary(
                    Box::new(Expr::Bin(
                        Box::new(chunk_end_candidate.clone()),
                        BinOp::Gt,
                        Box::new(length.clone()),
                    )),
                    Box::new(length),
                    Box::new(chunk_end_candidate),
                );
                let mut shard_body = vec![Stmt::Let {
                    name: var,
                    mut_: false,
                    ty: None,
                    init: Expr::Slice(
                        Box::new(Expr::Var(source_name.clone())),
                        Box::new(chunk_start),
                        Box::new(chunk_end),
                        false,
                    ),
                }];
                shard_body.extend(body);

                let assert_size = Stmt::Expr(Expr::Call(
                    "assert".into(),
                    vec![
                        CallArg {
                            name: None,
                            value: Expr::Bin(
                                Box::new(Expr::Var(size_name.clone())),
                                BinOp::Gt,
                                Box::new(Expr::Int(0)),
                            ),
                            spread: false,
                        },
                        CallArg {
                            name: None,
                            value: Expr::Str("shard size must be > 0".into()),
                            spread: false,
                        },
                    ],
                ));
                Ok(Stmt::If(
                    Expr::Bool(true),
                    vec![
                        Stmt::Let {
                            name: source_name.clone(),
                            mut_: false,
                            ty: None,
                            init: source,
                        },
                        Stmt::Let {
                            name: size_name,
                            mut_: false,
                            ty: None,
                            init: size,
                        },
                        assert_size,
                        Stmt::ParallelFor {
                            var: index_name,
                            start: Expr::Int(0),
                            end: count,
                            inclusive: false,
                            body: shard_body,
                        },
                    ],
                    Vec::new(),
                ))
            }
            Tok::Tensor => {
                self.bump();
                let mutable = if *self.peek() == Tok::Mut {
                    self.bump();
                    true
                } else {
                    false
                };
                let name = self.ident()?;
                self.eat(&Tok::Eq)?;
                let values = self.expr()?;
                self.eat(&Tok::Semi)?;
                Ok(Stmt::TensorDecl {
                    name,
                    mutable,
                    values,
                })
            }
            Tok::Python | Tok::Rust | Tok::Java | Tok::Sh => {
                let lang = match self.bump() {
                    Tok::Python => "python",
                    Tok::Rust => "rust",
                    Tok::Java => "java",
                    Tok::Sh => "sh",
                    _ => unreachable!(),
                }
                .to_string();
                self.eat(&Tok::LBrace)?;
                if let Tok::ForeignCode(code) = self.peek().clone() {
                    self.bump();
                    self.eat(&Tok::RBrace)?;
                    return Ok(Stmt::ForeignBlock { lang, code });
                }
                let mut depth = 1usize;
                let mut parts: Vec<String> = Vec::new();
                while depth > 0 {
                    let tok = self.bump();
                    match tok {
                        Tok::Eof => {
                            return Err(format!("E0101: unterminated `{} {{ ... }}` block", lang))
                        }
                        Tok::LBrace => {
                            depth += 1;
                            parts.push("{".into());
                        }
                        Tok::RBrace => {
                            depth -= 1;
                            if depth > 0 {
                                parts.push("}".into());
                            }
                        }
                        Tok::Ident(s) => parts.push(s),
                        Tok::Int(n) => parts.push(n.to_string()),
                        Tok::Float(f) => parts.push(f.to_string()),
                        Tok::Str(s) => parts.push(format!("\"{}\"", s.replace('"', "\\\""))),
                        Tok::LParen => parts.push("(".into()),
                        Tok::RParen => parts.push(")".into()),
                        Tok::Semi => parts.push(";".into()),
                        Tok::Comma => parts.push(",".into()),
                        Tok::Dot => parts.push(".".into()),
                        Tok::Eq => parts.push("=".into()),
                        Tok::Plus => parts.push("+".into()),
                        Tok::Minus => parts.push("-".into()),
                        Tok::Star => parts.push("*".into()),
                        Tok::Slash => parts.push("/".into()),
                        Tok::Colon => parts.push(":".into()),
                        _ => parts.push(" ".into()),
                    }
                }
                Ok(Stmt::ForeignBlock {
                    lang,
                    code: parts.join(" "),
                })
            }
            Tok::Lock => {
                self.bump();
                let name = if let Tok::Str(s) = self.peek().clone() {
                    self.bump();
                    Some(s)
                } else {
                    None
                };
                let body = self.block()?;
                Ok(Stmt::Lock { name, body })
            }
            Tok::Once => {
                self.bump();
                let body = self.block()?;
                Ok(Stmt::Once(body))
            }
            Tok::Timeout => {
                self.bump();
                self.condition_depth += 1;
                let ms_res = self.expr();
                self.condition_depth -= 1;
                let ms = ms_res?;
                if matches!(self.peek(), Tok::Ident(u) if u == "ms") {
                    self.bump();
                }
                let body = self.block()?;
                let else_body = if *self.peek() == Tok::Else {
                    self.bump();
                    self.block()?
                } else {
                    Vec::new()
                };
                Ok(Stmt::Timeout {
                    ms,
                    body,
                    else_body,
                })
            }
            Tok::Transaction => {
                self.bump();
                let body = self.block()?;
                let else_body = if *self.peek() == Tok::Else {
                    self.bump();
                    self.block()?
                } else {
                    Vec::new()
                };
                Ok(Stmt::Transaction { body, else_body })
            }
            Tok::Rollback => {
                self.bump();
                self.eat(&Tok::Semi)?;
                Ok(Stmt::Rollback)
            }
            Tok::Guard => {
                self.bump();
                let cond = self.condition_expr()?;
                self.eat(&Tok::Else)?;
                let else_body = self.block()?;
                Ok(Stmt::Guard { cond, else_body })
            }
            Tok::Return => {
                self.bump();
                if *self.peek() == Tok::Semi {
                    self.bump();
                    return Ok(Stmt::Return(None));
                }
                let e = self.expr()?;
                self.eat(&Tok::Semi)?;
                Ok(Stmt::Return(Some(e)))
            }
            Tok::If => {
                self.bump();
                let cond = self.condition_expr()?;
                let then = self.block()?;
                let els = if *self.peek() == Tok::Else {
                    self.bump();
                    if *self.peek() == Tok::If {
                        vec![self.stmt()?]
                    } else {
                        self.block()?
                    }
                } else {
                    Vec::new()
                };
                Ok(Stmt::If(cond, then, els))
            }
            Tok::While => {
                self.bump();
                let cond = self.condition_expr()?;
                let body = self.block()?;
                Ok(Stmt::While(cond, body))
            }
            Tok::For => {
                self.bump();
                let var = self.ident()?;
                self.eat(&Tok::In)?;
                self.condition_depth += 1;
                let iter_expr = self.expr()?;
                self.condition_depth -= 1;
                let body = self.block()?;
                match strip_located_expr(iter_expr) {
                    Expr::Range {
                        start,
                        end,
                        inclusive,
                    } => Ok(Stmt::For {
                        var,
                        start: *start,
                        end: *end,
                        inclusive,
                        body,
                    }),
                    iter => Ok(Stmt::ForEach { var, iter, body }),
                }
            }
            Tok::Parallel => {
                self.bump();
                self.eat(&Tok::For)?;
                let var = self.ident()?;
                self.eat(&Tok::In)?;
                self.condition_depth += 1;
                let range_expr = self.expr()?;
                self.condition_depth -= 1;
                let body = self.block()?;
                match strip_located_expr(range_expr) {
                    Expr::Range {
                        start,
                        end,
                        inclusive,
                    } => Ok(Stmt::ParallelFor {
                        var,
                        start: *start,
                        end: *end,
                        inclusive,
                        body,
                    }),
                    _ => Err("expected range `start..end` or `start..=end` in parallel for".into()),
                }
            }
            _ => {
                let e = self.expr()?;
                let compound = match self.peek() {
                    Tok::PlusEq => Some(BinOp::Add),
                    Tok::MinusEq => Some(BinOp::Sub),
                    Tok::StarEq => Some(BinOp::Mul),
                    Tok::SlashEq => Some(BinOp::Div),
                    _ => None,
                };
                if *self.peek() == Tok::Eq || compound.is_some() {
                    let op = compound;
                    self.bump();
                    let rhs = self.expr()?;
                    self.eat(&Tok::Semi)?;
                    let value = match op {
                        Some(op) => combine_expr(e.clone(), op, rhs),
                        None => rhs,
                    };
                    match strip_located(&e) {
                        Expr::Var(name) => Ok(Stmt::Assign(name.clone(), value)),
                        Expr::Field(_, _) => Ok(Stmt::FieldAssign(e, value)),
                        Expr::Deref(inner) => {
                            if op.is_some() {
                                Err("compound assignment through dereference is not supported"
                                    .into())
                            } else {
                                Ok(Stmt::DerefAssign((**inner).clone(), value))
                            }
                        }
                        Expr::Index(base, index) => {
                            if op.is_some() {
                                Err("compound assignment to array elements is not supported".into())
                            } else {
                                Ok(Stmt::IndexAssign(base.clone(), index.clone(), value))
                            }
                        }
                        _ => Err("invalid assign target".into()),
                    }
                } else if *self.peek() == Tok::PlusPlus || *self.peek() == Tok::MinusMinus {
                    let op = if *self.peek() == Tok::PlusPlus {
                        BinOp::Add
                    } else {
                        BinOp::Sub
                    };
                    self.bump();
                    self.eat(&Tok::Semi)?;
                    let value = combine_expr(e.clone(), op, Expr::Int(1));
                    match strip_located(&e) {
                        Expr::Var(name) => Ok(Stmt::Assign(name.clone(), value)),
                        Expr::Field(_, _) => Ok(Stmt::FieldAssign(e, value)),
                        _ => Err("invalid increment/decrement target".into()),
                    }
                } else {
                    let is_block_expr = matches!(
                        strip_located(&e),
                        Expr::Loop { .. } | Expr::Switch(_, _) | Expr::Match(_, _)
                    );
                    if is_block_expr {
                        if *self.peek() == Tok::Semi {
                            self.bump();
                        }
                    } else {
                        self.eat(&Tok::Semi)?;
                    }
                    Ok(Stmt::Expr(e))
                }
            }
        }
    }

    fn condition_expr(&mut self) -> Result<Expr, String> {
        // A bare identifier immediately followed by the block opener is a condition variable,
        // not a struct literal (e.g. `if ready { ... }`).
        if let Tok::Ident(name) = self.peek().clone() {
            if self.toks.get(self.pos + 1).map(|t| &t.kind) == Some(&Tok::LBrace) {
                self.bump();
                let span = self.last_span.unwrap_or_default();
                return Ok(located(Expr::Var(name), span));
            }
        }
        self.condition_depth += 1;
        let result = self.expr();
        self.condition_depth -= 1;
        result
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let cond = self.null_coalesce_expr()?;
        if *self.peek() != Tok::Question {
            return Ok(cond);
        }
        self.bump();
        let yes = self.expr()?;
        self.eat(&Tok::Colon)?;
        let no = self.expr()?;
        let start = expr_span(&cond).map(|s| s.start);
        let end = expr_span(&no).map(|s| s.end);
        let node = Expr::Ternary(Box::new(cond), Box::new(yes), Box::new(no));
        Ok(match (start, end) {
            (Some(start), Some(end)) => located(node, Span { start, end }),
            _ => node,
        })
    }

    fn null_coalesce_expr(&mut self) -> Result<Expr, String> {
        let mut left = self.range_expr()?;
        while *self.peek() == Tok::QuestionQuestion {
            self.bump();
            let right = self.range_expr()?;
            let start = expr_span(&left).map(|s| s.start);
            let end = expr_span(&right).map(|s| s.end);
            let node = Expr::NullCoalesce(Box::new(left), Box::new(right));
            left = match (start, end) {
                (Some(start), Some(end)) => located(node, Span { start, end }),
                _ => node,
            };
        }
        Ok(left)
    }

    fn range_expr(&mut self) -> Result<Expr, String> {
        let start = self.logical_or()?;
        let inclusive = match self.peek() {
            Tok::DotDot => false,
            Tok::DotDotEq => true,
            _ => return Ok(start),
        };
        self.bump();
        let end = self.logical_or()?;
        let s = expr_span(&start).map(|sp| sp.start);
        let e = expr_span(&end).map(|sp| sp.end);
        let node = Expr::Range {
            start: Box::new(start),
            end: Box::new(end),
            inclusive,
        };
        Ok(match (s, e) {
            (Some(s), Some(e)) => located(node, Span { start: s, end: e }),
            _ => node,
        })
    }

    fn logical_or(&mut self) -> Result<Expr, String> {
        let mut left = self.logical_and()?;
        while *self.peek() == Tok::OrOr {
            self.bump();
            let right = self.logical_and()?;
            left = combine_expr(left, BinOp::Or, right);
        }
        Ok(left)
    }

    fn logical_and(&mut self) -> Result<Expr, String> {
        let mut left = self.bit_or()?;
        while *self.peek() == Tok::AndAnd {
            self.bump();
            let right = self.bit_or()?;
            left = combine_expr(left, BinOp::And, right);
        }
        Ok(left)
    }

    fn bit_or(&mut self) -> Result<Expr, String> {
        let mut left = self.bit_xor()?;
        while *self.peek() == Tok::Pipe {
            self.bump();
            let right = self.bit_xor()?;
            left = combine_expr(left, BinOp::BitOr, right);
        }
        Ok(left)
    }

    fn bit_xor(&mut self) -> Result<Expr, String> {
        let mut left = self.bit_and()?;
        while *self.peek() == Tok::Caret {
            self.bump();
            let right = self.bit_and()?;
            left = combine_expr(left, BinOp::BitXor, right);
        }
        Ok(left)
    }

    fn bit_and(&mut self) -> Result<Expr, String> {
        let mut left = self.cmp()?;
        while *self.peek() == Tok::Amp {
            self.bump();
            let right = self.cmp()?;
            left = combine_expr(left, BinOp::BitAnd, right);
        }
        Ok(left)
    }

    fn cmp(&mut self) -> Result<Expr, String> {
        let mut l = self.shift()?;
        loop {
            let op = match self.peek() {
                Tok::EqEq => BinOp::Eq,
                Tok::NotEq => BinOp::Ne,
                Tok::Lt => BinOp::Lt,
                Tok::Gt => BinOp::Gt,
                Tok::Le => BinOp::Le,
                Tok::Ge => BinOp::Ge,
                _ => break,
            };
            self.bump();
            let r = self.shift()?;
            l = combine_expr(l, op, r);
        }
        Ok(l)
    }

    fn shift(&mut self) -> Result<Expr, String> {
        let mut left = self.add()?;
        loop {
            let op = match self.peek() {
                Tok::Shl => BinOp::Shl,
                Tok::Shr => BinOp::Shr,
                _ => break,
            };
            self.bump();
            let right = self.add()?;
            left = combine_expr(left, op, right);
        }
        Ok(left)
    }

    fn add(&mut self) -> Result<Expr, String> {
        let mut l = self.mul()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.bump();
            let r = self.mul()?;
            l = combine_expr(l, op, r);
        }
        Ok(l)
    }

    fn mul(&mut self) -> Result<Expr, String> {
        let mut l = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Mod,
                _ => break,
            };
            self.bump();
            let r = self.unary()?;
            l = combine_expr(l, op, r);
        }
        Ok(l)
    }

    fn is_postfix_try(&self) -> bool {
        if *self.peek() != Tok::Question {
            return false;
        }
        matches!(
            self.toks.get(self.pos + 1).map(|t| &t.kind),
            Some(
                Tok::Semi
                    | Tok::Comma
                    | Tok::RParen
                    | Tok::RBracket
                    | Tok::RBrace
                    | Tok::Dot
                    | Tok::QuestionDot
                    | Tok::QuestionQuestion
                    | Tok::Question
                    | Tok::Plus
                    | Tok::Star
                    | Tok::Slash
                    | Tok::Percent
                    | Tok::EqEq
                    | Tok::NotEq
                    | Tok::Lt
                    | Tok::Gt
                    | Tok::Le
                    | Tok::Ge
                    | Tok::AndAnd
                    | Tok::OrOr
                    | Tok::Pipe
                    | Tok::Caret
                    | Tok::Shl
                    | Tok::Shr
                    | Tok::FatArrow
                    | Tok::Eq
                    | Tok::PlusEq
                    | Tok::MinusEq
                    | Tok::StarEq
                    | Tok::SlashEq
                    | Tok::Eof
            )
        )
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if *self.peek() == Tok::Join {
            self.bump();
            let start = self.last_span.unwrap_or_default().start;
            let inner = self.unary()?;
            let end = expr_span(&inner).map(|s| s.end).unwrap_or(start);
            return Ok(located(Expr::Join(Box::new(inner)), Span { start, end }));
        }
        if *self.peek() == Tok::Await {
            self.bump();
            let start = self.last_span.unwrap_or_default().start;
            let inner = self.unary()?;
            let end = expr_span(&inner).map(|s| s.end).unwrap_or(start);
            return Ok(located(inner, Span { start, end }));
        }
        if *self.peek() == Tok::Minus {
            self.bump();
            let start = self.last_span.unwrap_or_default().start;
            let inner = self.unary()?;
            let end = expr_span(&inner).map(|s| s.end).unwrap_or(start);
            return Ok(located(Expr::Neg(Box::new(inner)), Span { start, end }));
        }
        if *self.peek() == Tok::Bang {
            self.bump();
            let start = self.last_span.unwrap_or_default().start;
            let inner = self.unary()?;
            let end = expr_span(&inner).map(|s| s.end).unwrap_or(start);
            return Ok(located(Expr::Not(Box::new(inner)), Span { start, end }));
        }
        if *self.peek() == Tok::Amp {
            self.bump();
            let start = self.last_span.unwrap_or_default().start;
            let is_mut = if *self.peek() == Tok::Mut {
                self.bump();
                true
            } else {
                false
            };
            let inner = self.unary()?;
            let end = expr_span(&inner).map(|s| s.end).unwrap_or(start);
            let node = if is_mut {
                Expr::MutRef(Box::new(inner))
            } else {
                Expr::Ref(Box::new(inner))
            };
            return Ok(located(node, Span { start, end }));
        }
        if *self.peek() == Tok::Star {
            self.bump();
            let start = self.last_span.unwrap_or_default().start;
            let inner = self.unary()?;
            let end = expr_span(&inner).map(|s| s.end).unwrap_or(start);
            return Ok(located(Expr::Deref(Box::new(inner)), Span { start, end }));
        }
        let mut e = self.atom()?;
        loop {
            if self.is_postfix_try() {
                self.bump();
                let start = expr_span(&e).map(|s| s.start);
                let end = self.last_span.map(|s| s.end);
                let node = Expr::Try(Box::new(e));
                e = match (start, end) {
                    (Some(start), Some(end)) => located(node, Span { start, end }),
                    _ => node,
                };
            } else if *self.peek() == Tok::Dot {
                self.bump();
                let field = self.ident()?;
                let start = expr_span(&e).map(|s| s.start);
                let field_end = self.last_span.map(|s| s.end);
                let node = if *self.peek() == Tok::LParen {
                    self.bump();
                    let mut args = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            args.push(self.expr()?);
                            if *self.peek() == Tok::Comma {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    self.eat(&Tok::RParen)?;
                    Expr::MethodCall(Box::new(e), field, args)
                } else {
                    Expr::Field(Box::new(e), field)
                };
                let end = self.last_span.map(|s| s.end).or(field_end);
                e = match (start, end) {
                    (Some(start), Some(end)) => located(node, Span { start, end }),
                    _ => node,
                };
            } else if *self.peek() == Tok::QuestionDot {
                self.bump();
                let start = expr_span(&e).map(|s| s.start);
                let field = self.ident()?;
                let end = self.last_span.map(|s| s.end);
                let node = Expr::OptField(Box::new(e), field);
                e = match (start, end) {
                    (Some(start), Some(end)) => located(node, Span { start, end }),
                    _ => node,
                };
            } else if *self.peek() == Tok::LBracket {
                self.bump();
                let base_start = expr_span(&e).map(|s| s.start);
                let first = self.expr()?;
                let node = match strip_located_expr(first) {
                    Expr::Range {
                        start,
                        end,
                        inclusive,
                    } => Expr::Slice(Box::new(e), start, end, inclusive),
                    other => Expr::Index(Box::new(e), Box::new(other)),
                };
                self.eat(&Tok::RBracket)?;
                let start = base_start;
                let end = self.last_span.map(|s| s.end);
                e = match (start, end) {
                    (Some(start), Some(end)) => located(node, Span { start, end }),
                    _ => node,
                };
            } else if *self.peek() == Tok::As {
                self.bump();
                let ty = self.ty()?;
                let start = expr_span(&e).map(|s| s.start);
                let end = self.last_span.map(|s| s.end);
                let node = Expr::Cast(Box::new(e), ty);
                e = match (start, end) {
                    (Some(start), Some(end)) => located(node, Span { start, end }),
                    _ => node,
                };
            } else {
                break;
            }
        }
        Ok(e)
    }

    fn named_fields(&mut self, close: Tok) -> Result<Vec<(String, Expr)>, String> {
        let mut fields = Vec::new();
        if *self.peek() != close {
            loop {
                let field = self.ident()?;
                self.eat(&Tok::Colon)?;
                let value = self.expr()?;
                fields.push((field, value));
                if *self.peek() == Tok::Comma {
                    self.bump();
                    if *self.peek() == close {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.eat(&close)?;
        Ok(fields)
    }

    /// Parse comma-separated positional call arguments up to `)`.
    fn parse_positional_call_args(&mut self) -> Result<Vec<CallArg>, String> {
        let mut args = Vec::new();
        while *self.peek() != Tok::RParen {
            args.push(CallArg {
                name: None,
                value: self.expr()?,
                spread: false,
            });
            if *self.peek() != Tok::Comma {
                break;
            }
            self.bump();
        }
        self.eat(&Tok::RParen)?;
        Ok(args)
    }

    /// Parse a parenthesized comma-separated identifier list: `(a, b, ...)`.
    fn parse_ident_list_parens(&mut self) -> Result<Vec<String>, String> {
        let mut items = Vec::new();
        if *self.peek() != Tok::LParen {
            return Ok(items);
        }
        self.bump();
        while *self.peek() != Tok::RParen {
            items.push(self.ident()?);
            if *self.peek() != Tok::Comma {
                break;
            }
            self.bump();
        }
        self.eat(&Tok::RParen)?;
        Ok(items)
    }

    /// Parse a single `match` arm pattern.
    fn parse_match_pattern(&mut self) -> Result<MatchPattern, String> {
        match self.bump() {
            Tok::Int(n) => Ok(MatchPattern::Int(n)),
            Tok::True => Ok(MatchPattern::Bool(true)),
            Tok::False => Ok(MatchPattern::Bool(false)),
            Tok::Str(s) => Ok(MatchPattern::Str(s)),
            Tok::Minus => match self.bump() {
                Tok::Int(n) => Ok(MatchPattern::Int(-n)),
                other => {
                    self.error_span = self.last_span;
                    Err(format!(
                        "expected integer after `-` in match pattern, got {:?}",
                        other
                    ))
                }
            },
            Tok::Ident(ref name) if name == "_" => Ok(MatchPattern::Wildcard),
            Tok::Ident(pname) if pname == "Ok" && *self.peek() == Tok::LParen => {
                self.bump();
                let bind = self.ident()?;
                self.eat(&Tok::RParen)?;
                Ok(MatchPattern::Ok(bind))
            }
            Tok::Ident(pname) if pname == "Err" && *self.peek() == Tok::LParen => {
                self.bump();
                let bind = self.ident()?;
                self.eat(&Tok::RParen)?;
                Ok(MatchPattern::Err(bind))
            }
            Tok::Ident(pname) if *self.peek() == Tok::ColonColon => {
                self.bump();
                let variant = self.ident()?;
                let bindings = self.parse_ident_list_parens()?;
                Ok(MatchPattern::Variant {
                    enum_name: Some(pname),
                    variant,
                    bindings,
                })
            }
            Tok::Ident(pname) if *self.peek() == Tok::LParen => {
                let bindings = self.parse_ident_list_parens()?;
                Ok(MatchPattern::Variant {
                    enum_name: None,
                    variant: pname,
                    bindings,
                })
            }
            Tok::Ident(pname) if *self.peek() == Tok::LBrace => {
                self.bump();
                let mut fields = Vec::new();
                while *self.peek() != Tok::RBrace {
                    let f = self.ident()?;
                    let b = if *self.peek() == Tok::Colon {
                        self.bump();
                        self.ident()?
                    } else {
                        f.clone()
                    };
                    fields.push((f, b));
                    if *self.peek() != Tok::Comma {
                        break;
                    }
                    self.bump();
                }
                self.eat(&Tok::RBrace)?;
                Ok(MatchPattern::Struct {
                    name: pname,
                    fields,
                })
            }
            Tok::Ident(pname) => Ok(MatchPattern::Bind(pname)),
            other => {
                self.error_span = self.last_span;
                Err(format!("expected pattern in match, got {:?}", other))
            }
        }
    }

    /// Parse a `match <expr> { <pattern> [if <guard>] => <expr>, ... }` expression.
    fn parse_match_expr(&mut self, token_span: Span) -> Result<Expr, String> {
        // Prevent `x { ... }` from being parsed as a struct initializer.
        self.condition_depth += 1;
        let scrutinee_result = self.expr();
        self.condition_depth -= 1;
        let scrutinee = scrutinee_result?;

        self.eat(&Tok::LBrace)?;
        let mut arms: Vec<MatchArm> = Vec::new();

        while *self.peek() != Tok::RBrace {
            let pattern = self.parse_match_pattern()?;
            let guard = if *self.peek() == Tok::If {
                self.bump();
                Some(self.expr()?)
            } else {
                None
            };
            self.eat(&Tok::FatArrow)?;
            let value = self.expr()?;
            arms.push(MatchArm {
                pattern,
                guard,
                value,
            });
            if *self.peek() != Tok::Comma {
                break;
            }
            self.bump();
        }

        self.eat(&Tok::RBrace)?;
        let end = self.last_span.unwrap_or(token_span).end;
        Ok(located(
            Expr::Match(Box::new(scrutinee), arms),
            Span {
                start: token_span.start,
                end,
            },
        ))
    }

    fn atom(&mut self) -> Result<Expr, String> {
        let token = self.bump();
        let token_span = self.last_span.unwrap_or_default();
        match token {
            Tok::Int(n) => Ok(located(Expr::Int(n), token_span)),
            Tok::Float(f) => Ok(located(Expr::Float(f), token_span)),
            Tok::True => Ok(located(Expr::Bool(true), token_span)),
            Tok::False => Ok(located(Expr::Bool(false), token_span)),
            Tok::Str(s) => Ok(located(Expr::Str(s), token_span)),
            Tok::Loop => {
                let body = self.block()?;
                let end = self.last_span.unwrap_or(token_span).end;
                Ok(located(
                    Expr::Loop { label: None, body },
                    Span {
                        start: token_span.start,
                        end,
                    },
                ))
            }
            Tok::Spawn => {
                if *self.peek() == Tok::LBrace {
                    let body = self.block()?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    Ok(located(
                        Expr::Spawn { body, expr: None },
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ))
                } else {
                    let e = self.expr()?;
                    let end = expr_span(&e).unwrap_or(token_span).end;
                    Ok(located(
                        Expr::Spawn {
                            body: Vec::new(),
                            expr: Some(Box::new(e)),
                        },
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ))
                }
            }
            Tok::Fuse => {
                self.condition_depth += 1;
                let source = self.expr();
                self.condition_depth -= 1;
                let source = source?;
                self.eat(&Tok::LBrace)?;
                let mut stages = Vec::new();
                let mut reduced = false;
                while *self.peek() != Tok::RBrace {
                    let stage = self.ident()?;
                    match stage.as_str() {
                        "map" if !reduced => stages.push(FuseStage::Map(self.expr()?)),
                        "filter" if !reduced => stages.push(FuseStage::Filter(self.expr()?)),
                        "reduce" if !reduced => {
                            let operation = self.ident()?;
                            if operation != "sum" {
                                return Err(format!(
                                    "E0308: unsupported fuse reduction `{}`; use `reduce sum`",
                                    operation
                                ));
                            }
                            stages.push(FuseStage::ReduceSum);
                            reduced = true;
                        }
                        _ => {
                            return Err(format!(
                                "E0103: invalid fuse stage `{}` or stage after reduce",
                                stage
                            ))
                        }
                    }
                    self.eat(&Tok::Semi)?;
                }
                self.eat(&Tok::RBrace)?;
                if !reduced {
                    return Err("E0308: fuse pipeline must end with `reduce sum`".into());
                }
                let end = self.last_span.unwrap_or(token_span).end;
                Ok(located(
                    Expr::Fuse {
                        source: Box::new(source),
                        stages,
                    },
                    Span {
                        start: token_span.start,
                        end,
                    },
                ))
            }
            Tok::Label(label) => {
                self.eat(&Tok::Colon)?;
                self.eat(&Tok::Loop)?;
                let body = self.block()?;
                let end = self.last_span.unwrap_or(token_span).end;
                Ok(located(
                    Expr::Loop {
                        label: Some(label),
                        body,
                    },
                    Span {
                        start: token_span.start,
                        end,
                    },
                ))
            }
            Tok::Ident(name) => {
                if name == "null" {
                    return Ok(located(Expr::Null, token_span));
                }
                if name == "Ok" && *self.peek() == Tok::LParen {
                    self.bump();
                    let val = self.expr()?;
                    self.eat(&Tok::RParen)?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    return Ok(located(
                        Expr::Ok(Box::new(val)),
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ));
                }
                if name == "Err" && *self.peek() == Tok::LParen {
                    self.bump();
                    let val = self.expr()?;
                    self.eat(&Tok::RParen)?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    return Ok(located(
                        Expr::Err(Box::new(val)),
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ));
                }
                if name == "switch"
                    && !self.struct_names.contains("switch")
                    && *self.peek() != Tok::LParen
                {
                    self.condition_depth += 1;
                    let scrutinee_res = self.expr();
                    self.condition_depth -= 1;
                    let scrutinee = scrutinee_res?;
                    self.eat(&Tok::LBrace)?;
                    let mut arms = Vec::new();
                    while *self.peek() != Tok::RBrace {
                        let mut patterns = Vec::new();
                        let mut is_default = false;
                        if matches!(self.peek(), Tok::Ident(s) if s == "_")
                            || *self.peek() == Tok::Else
                        {
                            self.bump();
                            is_default = true;
                        } else {
                            loop {
                                patterns.push(self.expr()?);
                                if *self.peek() == Tok::Comma {
                                    self.bump();
                                } else {
                                    break;
                                }
                            }
                        }
                        self.eat(&Tok::FatArrow)?;
                        let value = self.expr()?;
                        arms.push(SwitchArm {
                            patterns,
                            is_default,
                            value,
                        });
                        if *self.peek() == Tok::Comma {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    self.eat(&Tok::RBrace)?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    return Ok(located(
                        Expr::Switch(Box::new(scrutinee), arms),
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ));
                }
                if name == "match" {
                    return self.parse_match_expr(token_span);
                }

                if *self.peek() == Tok::ColonColon {
                    let mut segments = vec![name];
                    while *self.peek() == Tok::ColonColon {
                        self.bump();
                        segments.push(self.ident()?);
                    }
                    if self.mod_names.contains(&segments[0]) {
                        let qualified = segments.join("::");
                        if *self.peek() == Tok::LParen {
                            self.bump();
                            let is_named_init = matches!(self.peek(), Tok::Ident(_))
                                && self
                                    .toks
                                    .get(self.pos + 1)
                                    .is_some_and(|token| token.kind == Tok::Colon)
                                && self.struct_names.contains(&qualified);
                            if is_named_init {
                                let fields = self.named_fields(Tok::RParen)?;
                                let end = self.last_span.unwrap_or(token_span).end;
                                return Ok(located(
                                    Expr::StructInit(qualified, fields),
                                    Span {
                                        start: token_span.start,
                                        end,
                                    },
                                ));
                            }
                            let mut args = Vec::new();
                            if *self.peek() != Tok::RParen {
                                loop {
                                    if *self.peek() == Tok::Ellipsis {
                                        self.bump();
                                        let value = self.expr()?;
                                        args.push(CallArg {
                                            name: None,
                                            value,
                                            spread: true,
                                        });
                                    } else if let Tok::Ident(arg_name) = self.peek().clone() {
                                        if self.toks.get(self.pos + 1).map(|t| &t.kind)
                                            == Some(&Tok::Colon)
                                        {
                                            self.bump();
                                            self.bump();
                                            let value = self.expr()?;
                                            args.push(CallArg {
                                                name: Some(arg_name),
                                                value,
                                                spread: false,
                                            });
                                        } else {
                                            args.push(CallArg {
                                                name: None,
                                                value: self.expr()?,
                                                spread: false,
                                            });
                                        }
                                    } else {
                                        args.push(CallArg {
                                            name: None,
                                            value: self.expr()?,
                                            spread: false,
                                        });
                                    }
                                    if *self.peek() == Tok::Comma {
                                        self.bump();
                                        if *self.peek() == Tok::RParen {
                                            break;
                                        }
                                    } else {
                                        break;
                                    }
                                }
                            }
                            self.eat(&Tok::RParen)?;
                            let end = self.last_span.unwrap_or(token_span).end;
                            return Ok(located(
                                Expr::Call(qualified, args),
                                Span {
                                    start: token_span.start,
                                    end,
                                },
                            ));
                        } else if *self.peek() == Tok::LBrace && self.condition_depth == 0 {
                            self.bump();
                            let fields = self.named_fields(Tok::RBrace)?;
                            let end = self.last_span.unwrap_or(token_span).end;
                            return Ok(located(
                                Expr::StructInit(qualified, fields),
                                Span {
                                    start: token_span.start,
                                    end,
                                },
                            ));
                        } else {
                            let end = self.last_span.unwrap_or(token_span).end;
                            return Ok(located(
                                Expr::Var(qualified),
                                Span {
                                    start: token_span.start,
                                    end,
                                },
                            ));
                        }
                    }
                    let variant = segments.pop().unwrap();
                    let enum_name = segments.join("::");
                    let mut args = Vec::new();
                    if *self.peek() == Tok::LParen {
                        self.bump();
                        if *self.peek() != Tok::RParen {
                            loop {
                                args.push(self.expr()?);
                                if *self.peek() == Tok::Comma {
                                    self.bump();
                                    if *self.peek() == Tok::RParen {
                                        break;
                                    }
                                } else {
                                    break;
                                }
                            }
                        }
                        self.eat(&Tok::RParen)?;
                    }
                    let end = self.last_span.unwrap_or(token_span).end;
                    return Ok(located(
                        Expr::EnumInit {
                            enum_name: Some(enum_name),
                            variant,
                            args,
                        },
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ));
                }

                if *self.peek() == Tok::Lt {
                    let saved_pos = self.pos;
                    let saved_last = self.last_span;
                    let saved_err = self.error_span;
                    if let Ok(type_args) = self.type_args_list() {
                        if *self.peek() == Tok::LParen {
                            self.bump();
                            let is_named_init = self.struct_names.contains(&name)
                                && matches!(self.peek(), Tok::Ident(_))
                                && self
                                    .toks
                                    .get(self.pos + 1)
                                    .is_some_and(|token| token.kind == Tok::Colon);
                            if is_named_init {
                                let fields = self.named_fields(Tok::RParen)?;
                                let end = self.last_span.unwrap_or(token_span).end;
                                return Ok(located(
                                    Expr::GenericStructInit(name, type_args, fields),
                                    Span {
                                        start: token_span.start,
                                        end,
                                    },
                                ));
                            }
                            let args = self.parse_positional_call_args()?;
                            let end = self.last_span.unwrap_or(token_span).end;
                            return Ok(located(
                                Expr::GenericCall(name, type_args, args),
                                Span {
                                    start: token_span.start,
                                    end,
                                },
                            ));
                        } else if *self.peek() == Tok::LBrace && self.condition_depth == 0 {
                            self.bump();
                            let fields = self.named_fields(Tok::RBrace)?;
                            let end = self.last_span.unwrap_or(token_span).end;
                            return Ok(located(
                                Expr::GenericStructInit(name, type_args, fields),
                                Span {
                                    start: token_span.start,
                                    end,
                                },
                            ));
                        }
                    }
                    self.pos = saved_pos;
                    self.last_span = saved_last;
                    self.error_span = saved_err;
                }

                if name == "py" && *self.peek() == Tok::Dot {
                    self.eat(&Tok::Dot)?;
                    let module = self.ident()?;
                    self.eat(&Tok::Dot)?;
                    let function = self.ident()?;
                    self.eat(&Tok::LParen)?;
                    let mut args = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            args.push(self.expr()?);
                            if *self.peek() == Tok::Comma {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    self.eat(&Tok::RParen)?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    return Ok(located(
                        Expr::PythonCall {
                            module,
                            function,
                            args,
                        },
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ));
                }
                if *self.peek() == Tok::LParen {
                    self.bump();
                    let is_named_init = self.struct_names.contains(&name)
                        && matches!(self.peek(), Tok::Ident(_))
                        && self
                            .toks
                            .get(self.pos + 1)
                            .is_some_and(|token| token.kind == Tok::Colon);
                    if is_named_init {
                        let fields = self.named_fields(Tok::RParen)?;
                        let end = self.last_span.unwrap_or(token_span).end;
                        let init = Expr::StructInit(name, fields);
                        return Ok(located(
                            located(init, token_span),
                            Span {
                                start: token_span.start,
                                end,
                            },
                        ));
                    }

                    let mut args = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            if *self.peek() == Tok::Ellipsis {
                                self.bump();
                                let value = self.expr()?;
                                args.push(CallArg {
                                    name: None,
                                    value,
                                    spread: true,
                                });
                            } else if let Tok::Ident(arg_name) = self.peek().clone() {
                                if self.toks.get(self.pos + 1).map(|t| &t.kind) == Some(&Tok::Colon)
                                {
                                    self.bump();
                                    self.bump();
                                    let value = self.expr()?;
                                    args.push(CallArg {
                                        name: Some(arg_name),
                                        value,
                                        spread: false,
                                    });
                                } else {
                                    args.push(CallArg {
                                        name: None,
                                        value: self.expr()?,
                                        spread: false,
                                    });
                                }
                            } else {
                                args.push(CallArg {
                                    name: None,
                                    value: self.expr()?,
                                    spread: false,
                                });
                            }
                            if *self.peek() == Tok::Comma {
                                self.bump();
                                if *self.peek() == Tok::RParen {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    self.eat(&Tok::RParen)?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    let call = Expr::Call(name, args);
                    Ok(located(
                        located(call, token_span),
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ))
                } else if *self.peek() == Tok::LBrace && self.condition_depth == 0 {
                    self.bump();
                    let fields = self.named_fields(Tok::RBrace)?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    let init = Expr::StructInit(name, fields);
                    Ok(located(
                        located(init, token_span),
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ))
                } else {
                    Ok(located(Expr::Var(name), token_span))
                }
            }
            Tok::LBracket => {
                let mut items = Vec::new();
                if *self.peek() != Tok::RBracket {
                    loop {
                        if *self.peek() == Tok::Ellipsis {
                            self.bump();
                            let sp = self.last_span.unwrap_or(token_span);
                            let inner = self.expr()?;
                            let end = expr_span(&inner).map(|s| s.end).unwrap_or(sp.end);
                            items.push(located(
                                Expr::Spread(Box::new(inner)),
                                Span {
                                    start: sp.start,
                                    end,
                                },
                            ));
                        } else {
                            items.push(self.expr()?);
                        }
                        if *self.peek() == Tok::Comma {
                            self.bump();
                            if *self.peek() == Tok::RBracket {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                self.eat(&Tok::RBracket)?;
                let end = self.last_span.unwrap_or(token_span).end;
                Ok(located(
                    Expr::Array(items),
                    Span {
                        start: token_span.start,
                        end,
                    },
                ))
            }
            Tok::LParen => {
                if *self.peek() == Tok::RParen {
                    self.error_span = Some(self.current_span());
                    return Err("empty tuple `()` is not a valid expression".into());
                }
                let first = self.expr()?;
                if *self.peek() == Tok::Comma {
                    let mut items = vec![first];
                    while *self.peek() == Tok::Comma {
                        self.bump();
                        if *self.peek() == Tok::RParen {
                            break;
                        }
                        items.push(self.expr()?);
                    }
                    self.eat(&Tok::RParen)?;
                    let end = self.last_span.unwrap_or(token_span).end;
                    Ok(located(
                        Expr::Tuple(items),
                        Span {
                            start: token_span.start,
                            end,
                        },
                    ))
                } else {
                    self.eat(&Tok::RParen)?;
                    Ok(first)
                }
            }
            t => {
                self.error_span = self.last_span;
                Err(format!("E0103: unexpected token `{}`", tok_desc(&t)))
            }
        }
    }
}

fn strip_located_expr(expr: Expr) -> Expr {
    match expr {
        Expr::Located(inner, _) => strip_located_expr(*inner),
        other => other,
    }
}

fn tok_desc(t: &Tok) -> String {
    match t {
        Tok::Semi => ";".into(),
        Tok::Colon => ":".into(),
        Tok::Comma => ",".into(),
        Tok::Dot => ".".into(),
        Tok::LParen => "(".into(),
        Tok::RParen => ")".into(),
        Tok::LBrace => "{".into(),
        Tok::RBrace => "}".into(),
        Tok::LBracket => "[".into(),
        Tok::RBracket => "]".into(),
        Tok::Eq => "=".into(),
        Tok::Bang => "!".into(),
        Tok::Arrow => "->".into(),
        Tok::FatArrow => "=>".into(),
        Tok::Eof => "EOF".into(),
        Tok::Bench => "bench".into(),
        Tok::Retry => "retry".into(),
        Tok::Batch => "batch".into(),
        Tok::Pulse => "pulse".into(),
        Tok::Shard => "shard".into(),
        Tok::Fuse => "fuse".into(),
        Tok::Seal => "seal".into(),
        Tok::Trace => "trace".into(),
        Tok::Where => "where".into(),
        Tok::As => "as".into(),
        Tok::Async => "async".into(),
        Tok::Await => "await".into(),
        Tok::Spawn => "spawn".into(),
        Tok::Join => "join".into(),
        Tok::Lock => "lock".into(),
        Tok::Timeout => "timeout".into(),
        Tok::Once => "once".into(),
        Tok::Transaction => "transaction".into(),
        Tok::Rollback => "rollback".into(),
        Tok::Test => "test".into(),
        Tok::Static => "static".into(),
        Tok::Mod => "mod".into(),
        Tok::Cache => "cache".into(),
        Tok::Tensor => "tensor".into(),
        Tok::Sh => "sh".into(),
        Tok::Python => "python".into(),
        Tok::Rust => "rust".into(),
        Tok::Java => "java".into(),
        Tok::Unless => "unless".into(),
        Tok::Until => "until".into(),
        Tok::Repeat => "repeat".into(),
        Tok::Fn => "fn".into(),
        Tok::Let => "let".into(),
        Tok::Mut => "mut".into(),
        Tok::In => "in".into(),
        Tok::Ident(s) => format!("identifier `{}`", s),
        other => format!("{:?}", other),
    }
}

fn expr_span(expr: &Expr) -> Option<Span> {
    match expr {
        Expr::Located(_, span) => Some(*span),
        _ => None,
    }
}

fn located(expr: Expr, span: Span) -> Expr {
    Expr::Located(Box::new(expr), span)
}

fn combine_expr(left: Expr, op: BinOp, right: Expr) -> Expr {
    let start = expr_span(&left).map(|s| s.start);
    let end = expr_span(&right).map(|s| s.end);
    let expr = Expr::Bin(Box::new(left), op, Box::new(right));

    match (start, end) {
        (Some(start), Some(end)) => located(expr, Span { start, end }),
        _ => expr,
    }
}

fn strip_located(mut expr: &Expr) -> &Expr {
    while let Expr::Located(inner, _) = expr {
        expr = inner;
    }
    expr
}

#[cfg(test)]
mod syntax_round_one_tests {
    use super::*;
    use crate::lexer::Lexer;

    fn parse(source: &str) -> Program {
        let tokens = Lexer::new(source).tokenize_spanned().unwrap();
        Parser::new_spanned(tokens).program().unwrap()
    }

    #[test]
    fn supports_short_python_imports() {
        let program = parse("import math; import time; fn main() {}");
        assert_eq!(program.python_imports, vec!["math", "time"]);
    }

    #[test]
    fn rejects_legacy_python_import_spelling() {
        let tokens = Lexer::new("import python math; fn main() {}")
            .tokenize_spanned()
            .unwrap();
        let result = Parser::new_spanned(tokens).program();
        assert!(result.is_err());
    }

    #[test]
    fn supports_pub_and_default_private_visibility() {
        let program = parse(
            r#"pub struct PublicType { value: i64 }
               struct LocalType { value: i64 }
               pub fn exposed() {}
               fn internal() {}"#,
        );
        assert_eq!(program.structs[0].vis, Vis::Public);
        assert_eq!(program.structs[1].vis, Vis::Private);
        assert_eq!(program.fns[0].vis, Vis::Public);
        assert_eq!(program.fns[1].vis, Vis::Private);
    }

    #[test]
    fn omitted_function_return_type_means_void() {
        let program = parse("fn simple() {} fn explicit() -> void {}");
        assert_eq!(program.fns[0].ret, Ty::Void);
        assert_eq!(program.fns[1].ret, Ty::Void);
    }

    #[test]
    fn supports_call_and_brace_struct_initializers() {
        let program = parse(
            r#"struct User { name: str, age: i64 }
               fn main() {
                   let first = User(name: "Alice", age: 20);
                   let second = User { name: "Bob", age: 30 };
               }"#,
        );

        let body = &program.fns[0].body;
        let Stmt::Let { init: first, .. } = &body[0] else {
            panic!("expected first let");
        };
        let Stmt::Let { init: second, .. } = &body[1] else {
            panic!("expected second let");
        };

        assert!(matches!(
            strip_located(first),
            Expr::StructInit(name, _) if name == "User"
        ));
        assert!(matches!(
            strip_located(second),
            Expr::StructInit(name, _) if name == "User"
        ));
    }
}
