#[derive(Debug, Clone, PartialEq)]
pub struct GenericParam {
    pub name: String,
    pub bounds: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    I64,
    F64,
    Bool,
    Str,
    Void,
    Any,
    Struct(String),
<<<<<<< HEAD
    Enum(String),
    ArrayI64,
    Option(Box<Ty>),
=======
    GenericStruct(String, Vec<Ty>),
    Enum(String),
    List(Box<Ty>),
    Range,
    Option(Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    Union(Vec<Ty>),
    Tuple(Vec<Ty>),
    Ref(Box<Ty>),
    MutRef(Box<Ty>),
    TypeParam(String),
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Vis {
    Public,
    Private,
    Export,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchPattern {
    Int(i64),
    EnumVariant {
        enum_name: String,
        variant: String,
        tag: i64,
    },
    Wildcard,
}

#[derive(Debug, Clone)]
pub enum MatchPattern {
    Int(i64),
    Bool(bool),
    Str(String),
    Ok(String),
    Err(String),
    Variant {
        enum_name: Option<String>,
        variant: String,
        bindings: Vec<String>,
    },
    Struct {
        name: String,
        fields: Vec<(String, String)>,
    },
    Bind(String),
    Wildcard,
}

#[derive(Debug, Clone)]
pub struct SwitchArm {
    pub patterns: Vec<Expr>,
    pub is_default: bool,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: MatchPattern,
    pub guard: Option<Expr>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct CallArg {
    pub name: Option<String>,
    pub value: Expr,
    pub spread: bool,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
    Str(String),
    Some(Box<Expr>),
    None,
    Array(Vec<Expr>),
    Spread(Box<Expr>),
    Tuple(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Slice(Box<Expr>, Box<Expr>, Box<Expr>, bool),
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
    },
    MethodCall(Box<Expr>, String, Vec<Expr>),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Var(String),
    Bin(Box<Expr>, BinOp, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
<<<<<<< HEAD
    Match(Box<Expr>, Vec<(MatchPattern, Expr)>),
    EnumVariant {
        enum_name: String,
        variant: String,
        tag: i64,
    },
    Call(String, Vec<Expr>),
=======
    Match(Box<Expr>, Vec<MatchArm>),
    Call(String, Vec<CallArg>),
    GenericCall(String, Vec<Ty>, Vec<CallArg>),
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
    PythonCall {
        module: String,
        function: String,
        args: Vec<Expr>,
    },
    StructInit(String, Vec<(String, Expr)>),
    GenericStructInit(String, Vec<Ty>, Vec<(String, Expr)>),
    Field(Box<Expr>, String),
    OptField(Box<Expr>, String),
    NullCoalesce(Box<Expr>, Box<Expr>),
    Ok(Box<Expr>),
    Err(Box<Expr>),
    Ref(Box<Expr>),
    MutRef(Box<Expr>),
    Deref(Box<Expr>),
    Switch(Box<Expr>, Vec<SwitchArm>),
    Loop {
        label: Option<String>,
        body: Vec<Stmt>,
    },
    Try(Box<Expr>),
    EnumInit {
        enum_name: Option<String>,
        variant: String,
        args: Vec<Expr>,
    },
    Located(Box<Expr>, crate::lexer::Span),
}

#[derive(Debug, Clone, Copy)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        name: String,
        mut_: bool,
        ty: Option<Ty>,
        init: Expr,
    },
    LetTuple {
        bindings: Vec<(String, bool)>,
        ty: Option<Ty>,
        init: Expr,
    },
    LetStruct {
        struct_name: String,
        fields: Vec<(String, String, bool)>,
        init: Expr,
    },
    Assign(String, Expr),
    FieldAssign(Expr, Expr),
    IndexAssign(Box<Expr>, Box<Expr>, Expr),
    DerefAssign(Expr, Expr),
    Return(Option<Expr>),
    Break {
        label: Option<String>,
        value: Option<Expr>,
    },
    Continue {
        label: Option<String>,
    },
    Labeled(String, Box<Stmt>),
    Defer(Vec<Stmt>),
    Guard {
        cond: Expr,
        else_body: Vec<Stmt>,
    },
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Expr(Expr),
    For {
        var: String,
        start: Expr,
        end: Expr,
        inclusive: bool,
        body: Vec<Stmt>,
    },
    ForEach {
        var: String,
        iter: Expr,
        body: Vec<Stmt>,
    },
    ParallelFor {
        var: String,
        start: Expr,
        end: Expr,
        inclusive: bool,
        body: Vec<Stmt>,
    },
}

#[derive(Debug, Clone)]
pub struct FnDef {
    pub name: String,
    pub vis: Vis,
    pub origin: String,
    pub is_extern: bool, // Marks an FFI function
    pub type_params: Vec<GenericParam>,
    pub params: Vec<(String, Ty)>,
<<<<<<< HEAD
    pub defaults: Vec<Option<Expr>>,
=======
    pub default_params: Vec<Option<Expr>>,
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
    pub ret: Ty,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub struct StructDef {
    pub name: String,
    pub vis: Vis,
    pub origin: String,
    pub type_params: Vec<GenericParam>,
    pub fields: Vec<(String, Ty)>,
}

#[derive(Debug, Clone)]
<<<<<<< HEAD
=======
pub struct TypeAliasDef {
    pub name: String,
    pub vis: Vis,
    pub origin: String,
    pub ty: Ty,
}

#[derive(Debug, Clone)]
pub struct TraitMethodSig {
    pub name: String,
    pub params: Vec<(String, Ty)>,
    pub ret: Ty,
}

#[derive(Debug, Clone)]
pub struct TraitDef {
    pub name: String,
    pub vis: Vis,
    pub origin: String,
    pub methods: Vec<TraitMethodSig>,
}

#[derive(Debug, Clone)]
pub struct ImplDef {
    pub trait_name: Option<String>,
    pub target_name: String,
    pub origin: String,
    pub methods: Vec<FnDef>,
}

#[derive(Debug, Clone)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Vec<Ty>,
}

#[derive(Debug, Clone)]
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
pub struct EnumDef {
    pub name: String,
    pub vis: Vis,
    pub origin: String,
<<<<<<< HEAD
    pub variants: Vec<String>,
=======
    pub variants: Vec<EnumVariant>,
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
}

#[derive(Debug, Clone)]
pub struct Program {
    pub fns: Vec<FnDef>,
    pub structs: Vec<StructDef>,
<<<<<<< HEAD
=======
    pub type_aliases: Vec<TypeAliasDef>,
    pub traits: Vec<TraitDef>,
    pub impls: Vec<ImplDef>,
>>>>>>> abb4f27 (Add support for ternary expressions with comprehensive tests)
    pub enums: Vec<EnumDef>,
    pub python_imports: Vec<String>,
}
