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
    HashMap,
    HashSet,
    Task(Box<Ty>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Vis {
    Public,
    Private,
    Export,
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
    Match(Box<Expr>, Vec<MatchArm>),
    Call(String, Vec<CallArg>),
    GenericCall(String, Vec<Ty>, Vec<CallArg>),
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
    Cast(Box<Expr>, Ty),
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
    Spawn {
        body: Vec<Stmt>,
        expr: Option<Box<Expr>>,
    },
    Join(Box<Expr>),
    Grad {
        var: String,
        at: Box<Expr>,
        body: Vec<Stmt>,
    },
    ParMap {
        var: String,
        iter: Box<Expr>,
        body: Vec<Stmt>,
    },
    CaptureForeign {
        lang: String,
        env_args: Vec<(String, Expr)>,
        ret_ty: Option<Ty>,
        timeout_ms: Option<Box<Expr>>,
        code: String,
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
    Repeat {
        count: Expr,
        body: Vec<Stmt>,
    },
    Bench {
        label: Expr,
        body: Vec<Stmt>,
    },
    Trace(Vec<Stmt>),
    Batch {
        var: String,
        source: Expr,
        size: Expr,
        body: Vec<Stmt>,
    },
    TensorDecl {
        name: String,
        mutable: bool,
        values: Expr,
    },
    MatrixDecl {
        name: String,
        mutable: bool,
        rows: Vec<Vec<Expr>>,
    },
    ForeignBlock {
        lang: String,
        env_args: Vec<(String, Expr)>,
        timeout_ms: Option<Box<Expr>>,
        code: String,
    },
    Sandbox(Vec<Stmt>),
    Require(Expr),
    Ensure(Expr),
    Invariant(Expr),
    With {
        name: String,
        mutable: bool,
        init: Expr,
        cleanup: Vec<Stmt>,
        body: Vec<Stmt>,
    },
    Lock {
        name: Option<String>,
        body: Vec<Stmt>,
    },
    Once(Vec<Stmt>),
    Checkpoint {
        path: String,
        every: Option<Expr>,
        body: Vec<Stmt>,
    },
    Budget {
        time_ms: Expr,
        mem_mb: Option<Expr>,
        body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    Timeout {
        ms: Expr,
        body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    Transaction {
        body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    Rollback,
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
    pub cached: bool,
    pub memo_disk: bool,
    pub is_pure: bool,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub type_params: Vec<GenericParam>,
    pub params: Vec<(String, Ty)>,
    pub default_params: Vec<Option<Expr>>,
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
pub struct EnumDef {
    pub name: String,
    pub vis: Vis,
    pub origin: String,
    pub variants: Vec<EnumVariant>,
}

#[derive(Debug, Clone)]
pub struct StaticDef {
    pub name: String,
    pub vis: Vis,
    pub origin: String,
    pub mut_: bool,
    pub ty: Option<Ty>,
    pub init: Expr,
}

#[derive(Debug, Clone)]
pub struct TestDef {
    pub name: String,
    pub origin: String,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub struct Program {
    pub fns: Vec<FnDef>,
    pub structs: Vec<StructDef>,
    pub type_aliases: Vec<TypeAliasDef>,
    pub traits: Vec<TraitDef>,
    pub impls: Vec<ImplDef>,
    pub enums: Vec<EnumDef>,
    pub statics: Vec<StaticDef>,
    pub tests: Vec<TestDef>,
    pub python_imports: Vec<String>,
    pub std_imports: Vec<String>,
}
