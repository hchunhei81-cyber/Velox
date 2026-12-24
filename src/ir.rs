//! Compact typed three-address IR for Velox (shared by VM, Cranelift, and inspection tools).

use crate::ast::{BinOp, Expr, FnDef, Program, Stmt, Ty};
use std::collections::HashMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrTy {
    I64,
    F64,
    Bool,
    Str,
    Void,
    Any,
}

impl From<&Ty> for IrTy {
    fn from(ty: &Ty) -> Self {
        match ty {
            Ty::I64 => IrTy::I64,
            Ty::F64 => IrTy::F64,
            Ty::Bool => IrTy::Bool,
            Ty::Str => IrTy::Str,
            Ty::Void => IrTy::Void,
            _ => IrTy::Any,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

impl From<&BinOp> for IrBinOp {
    fn from(op: &BinOp) -> Self {
        match op {
            BinOp::Add => IrBinOp::Add,
            BinOp::Sub => IrBinOp::Sub,
            BinOp::Mul => IrBinOp::Mul,
            BinOp::Div => IrBinOp::Div,
            BinOp::Mod => IrBinOp::Mod,
            BinOp::Eq => IrBinOp::Eq,
            BinOp::Ne => IrBinOp::Ne,
            BinOp::Lt => IrBinOp::Lt,
            BinOp::Le => IrBinOp::Le,
            BinOp::Gt => IrBinOp::Gt,
            BinOp::Ge => IrBinOp::Ge,
            BinOp::And => IrBinOp::And,
            BinOp::Or => IrBinOp::Or,
            BinOp::BitAnd => IrBinOp::BitAnd,
            BinOp::BitOr => IrBinOp::BitOr,
            BinOp::BitXor => IrBinOp::BitXor,
            BinOp::Shl => IrBinOp::Shl,
            BinOp::Shr => IrBinOp::Shr,
        }
    }
}

pub type Reg = u32;

#[derive(Debug, Clone)]
pub enum IrInst {
    ConstInt {
        dst: Reg,
        val: i64,
    },
    ConstFloat {
        dst: Reg,
        val: f64,
    },
    ConstBool {
        dst: Reg,
        val: bool,
    },
    ConstStr {
        dst: Reg,
        val: String,
    },
    Move {
        dst: Reg,
        src: Reg,
    },
    Bin {
        dst: Reg,
        op: IrBinOp,
        lhs: Reg,
        rhs: Reg,
    },
    Neg {
        dst: Reg,
        src: Reg,
    },
    Not {
        dst: Reg,
        src: Reg,
    },
    Call {
        dst: Option<Reg>,
        name: String,
        args: Vec<Reg>,
    },
    Label {
        id: u32,
    },
    Jump {
        target: u32,
    },
    JumpIfFalse {
        cond: Reg,
        target: u32,
    },
    Return {
        val: Option<Reg>,
    },
}

#[derive(Debug, Clone)]
pub struct IrFn {
    pub name: String,
    pub params: Vec<(String, IrTy, Reg)>,
    pub ret: IrTy,
    pub num_regs: u32,
    pub insts: Vec<IrInst>,
}

#[derive(Debug, Clone)]
pub struct IrProgram {
    pub fns: Vec<IrFn>,
}

impl IrProgram {
    pub fn format(&self) -> String {
        let mut out = String::new();
        for f in &self.fns {
            let ps: Vec<String> = f
                .params
                .iter()
                .map(|(n, t, r)| format!("%{r} {n}: {t:?}"))
                .collect();
            let _ = writeln!(out, "fn {}({}) -> {:?} {{", f.name, ps.join(", "), f.ret);
            for inst in &f.insts {
                match inst {
                    IrInst::Label { id } => {
                        let _ = writeln!(out, "  L{id}:");
                    }
                    IrInst::ConstInt { dst, val } => {
                        let _ = writeln!(out, "    %{dst} = const.i64 {val}");
                    }
                    IrInst::ConstFloat { dst, val } => {
                        let _ = writeln!(out, "    %{dst} = const.f64 {val}");
                    }
                    IrInst::ConstBool { dst, val } => {
                        let _ = writeln!(out, "    %{dst} = const.bool {val}");
                    }
                    IrInst::ConstStr { dst, val } => {
                        let _ = writeln!(out, "    %{dst} = const.str {:?}", val);
                    }
                    IrInst::Move { dst, src } => {
                        let _ = writeln!(out, "    %{dst} = move %{src}");
                    }
                    IrInst::Bin { dst, op, lhs, rhs } => {
                        let _ = writeln!(out, "    %{dst} = {op:?} %{lhs}, %{rhs}");
                    }
                    IrInst::Neg { dst, src } => {
                        let _ = writeln!(out, "    %{dst} = neg %{src}");
                    }
                    IrInst::Not { dst, src } => {
                        let _ = writeln!(out, "    %{dst} = not %{src}");
                    }
                    IrInst::Call { dst, name, args } => {
                        let al: Vec<String> = args.iter().map(|r| format!("%{r}")).collect();
                        match dst {
                            Some(d) => {
                                let _ = writeln!(out, "    %{d} = call {name}({})", al.join(", "));
                            }
                            None => {
                                let _ = writeln!(out, "    call {name}({})", al.join(", "));
                            }
                        }
                    }
                    IrInst::Jump { target } => {
                        let _ = writeln!(out, "    jmp L{target}");
                    }
                    IrInst::JumpIfFalse { cond, target } => {
                        let _ = writeln!(out, "    jmp_if_false %{cond}, L{target}");
                    }
                    IrInst::Return { val } => match val {
                        Some(r) => {
                            let _ = writeln!(out, "    ret %{r}");
                        }
                        None => {
                            let _ = writeln!(out, "    ret");
                        }
                    },
                }
            }
            out.push_str("}\n");
        }
        out
    }
}

struct Lowerer {
    next_reg: Reg,
    next_label: u32,
    vars: HashMap<String, Reg>,
    insts: Vec<IrInst>,
    break_stack: Vec<u32>,
    cont_stack: Vec<u32>,
}

impl Lowerer {
    fn new() -> Self {
        Self {
            next_reg: 0,
            next_label: 0,
            vars: HashMap::new(),
            insts: Vec::new(),
            break_stack: Vec::new(),
            cont_stack: Vec::new(),
        }
    }

    fn alloc_reg(&mut self) -> Reg {
        let r = self.next_reg;
        self.next_reg += 1;
        r
    }

    fn alloc_label(&mut self) -> u32 {
        let l = self.next_label;
        self.next_label += 1;
        l
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::Let { name, init, .. } => {
                let src = self.lower_expr(init)?;
                let dst = self.alloc_reg();
                self.insts.push(IrInst::Move { dst, src });
                self.vars.insert(name.clone(), dst);
                Ok(())
            }
            Stmt::Assign(name, expr) => {
                let src = self.lower_expr(expr)?;
                if let Some(&dst) = self.vars.get(name) {
                    self.insts.push(IrInst::Move { dst, src });
                    Ok(())
                } else {
                    Err(format!("IR lowering error: undefined variable `{name}`"))
                }
            }
            Stmt::Expr(expr) => {
                let _ = self.lower_expr(expr)?;
                Ok(())
            }
            Stmt::Return(opt) => {
                let val = match opt {
                    Some(e) => Some(self.lower_expr(e)?),
                    None => None,
                };
                self.insts.push(IrInst::Return { val });
                Ok(())
            }
            Stmt::If(cond, then_body, else_body) => {
                let c = self.lower_expr(cond)?;
                let else_lbl = self.alloc_label();
                let end_lbl = self.alloc_label();
                self.insts.push(IrInst::JumpIfFalse {
                    cond: c,
                    target: if else_body.is_empty() {
                        end_lbl
                    } else {
                        else_lbl
                    },
                });
                let saved = self.vars.clone();
                for s in then_body {
                    self.lower_stmt(s)?;
                }
                self.vars = saved.clone();
                if !else_body.is_empty() {
                    self.insts.push(IrInst::Jump { target: end_lbl });
                    self.insts.push(IrInst::Label { id: else_lbl });
                    for s in else_body {
                        self.lower_stmt(s)?;
                    }
                    self.vars = saved;
                }
                self.insts.push(IrInst::Label { id: end_lbl });
                Ok(())
            }
            Stmt::While(cond, body) => {
                let start_lbl = self.alloc_label();
                let end_lbl = self.alloc_label();
                self.insts.push(IrInst::Label { id: start_lbl });
                let c = self.lower_expr(cond)?;
                self.insts.push(IrInst::JumpIfFalse {
                    cond: c,
                    target: end_lbl,
                });
                self.break_stack.push(end_lbl);
                self.cont_stack.push(start_lbl);
                let saved = self.vars.clone();
                for s in body {
                    self.lower_stmt(s)?;
                }
                self.vars = saved;
                self.break_stack.pop();
                self.cont_stack.pop();
                self.insts.push(IrInst::Jump { target: start_lbl });
                self.insts.push(IrInst::Label { id: end_lbl });
                Ok(())
            }
            Stmt::For {
                var,
                start,
                end,
                inclusive,
                body,
            } => {
                let s_reg = self.lower_expr(start)?;
                let e_reg = self.lower_expr(end)?;
                let i_reg = self.alloc_reg();
                self.insts.push(IrInst::Move {
                    dst: i_reg,
                    src: s_reg,
                });
                let start_lbl = self.alloc_label();
                let step_lbl = self.alloc_label();
                let end_lbl = self.alloc_label();
                self.insts.push(IrInst::Label { id: start_lbl });
                let cmp = self.alloc_reg();
                self.insts.push(IrInst::Bin {
                    dst: cmp,
                    op: if *inclusive { IrBinOp::Le } else { IrBinOp::Lt },
                    lhs: i_reg,
                    rhs: e_reg,
                });
                self.insts.push(IrInst::JumpIfFalse {
                    cond: cmp,
                    target: end_lbl,
                });
                let saved = self.vars.clone();
                self.vars.insert(var.clone(), i_reg);
                self.break_stack.push(end_lbl);
                self.cont_stack.push(step_lbl);
                for s in body {
                    self.lower_stmt(s)?;
                }
                self.break_stack.pop();
                self.cont_stack.pop();
                self.vars = saved;
                self.insts.push(IrInst::Label { id: step_lbl });
                let one = self.alloc_reg();
                self.insts.push(IrInst::ConstInt { dst: one, val: 1 });
                self.insts.push(IrInst::Bin {
                    dst: i_reg,
                    op: IrBinOp::Add,
                    lhs: i_reg,
                    rhs: one,
                });
                self.insts.push(IrInst::Jump { target: start_lbl });
                self.insts.push(IrInst::Label { id: end_lbl });
                Ok(())
            }
            Stmt::Break { .. } => {
                if let Some(&target) = self.break_stack.last() {
                    self.insts.push(IrInst::Jump { target });
                    Ok(())
                } else {
                    Err("IR lowering error: break outside loop".into())
                }
            }
            Stmt::Continue { .. } => {
                if let Some(&target) = self.cont_stack.last() {
                    self.insts.push(IrInst::Jump { target });
                    Ok(())
                } else {
                    Err("IR lowering error: continue outside loop".into())
                }
            }
            other => Err(format!(
                "IR backend does not yet support statement `{other:?}`; use --backend=c"
            )),
        }
    }

    fn lower_expr(&mut self, expr: &Expr) -> Result<Reg, String> {
        match expr {
            Expr::Located(inner, _) => self.lower_expr(inner),
            Expr::Int(v) => {
                let dst = self.alloc_reg();
                self.insts.push(IrInst::ConstInt { dst, val: *v });
                Ok(dst)
            }
            Expr::Float(v) => {
                let dst = self.alloc_reg();
                self.insts.push(IrInst::ConstFloat { dst, val: *v });
                Ok(dst)
            }
            Expr::Bool(v) => {
                let dst = self.alloc_reg();
                self.insts.push(IrInst::ConstBool { dst, val: *v });
                Ok(dst)
            }
            Expr::Str(v) => {
                let dst = self.alloc_reg();
                self.insts.push(IrInst::ConstStr {
                    dst,
                    val: v.clone(),
                });
                Ok(dst)
            }
            Expr::Var(name) => self
                .vars
                .get(name)
                .copied()
                .ok_or_else(|| format!("IR lowering error: undefined variable `{name}`")),
            Expr::Neg(inner) => {
                let src = self.lower_expr(inner)?;
                let dst = self.alloc_reg();
                self.insts.push(IrInst::Neg { dst, src });
                Ok(dst)
            }
            Expr::Not(inner) => {
                let src = self.lower_expr(inner)?;
                let dst = self.alloc_reg();
                self.insts.push(IrInst::Not { dst, src });
                Ok(dst)
            }
            Expr::Bin(lhs, op, rhs) => {
                if matches!(op, crate::ast::BinOp::And) {
                    let l = self.lower_expr(lhs)?;
                    let dst = self.alloc_reg();
                    let false_lbl = self.alloc_label();
                    let end_lbl = self.alloc_label();
                    self.insts.push(IrInst::JumpIfFalse {
                        cond: l,
                        target: false_lbl,
                    });
                    let r = self.lower_expr(rhs)?;
                    self.insts.push(IrInst::Move { dst, src: r });
                    self.insts.push(IrInst::Jump { target: end_lbl });
                    self.insts.push(IrInst::Label { id: false_lbl });
                    self.insts.push(IrInst::ConstBool { dst, val: false });
                    self.insts.push(IrInst::Label { id: end_lbl });
                    return Ok(dst);
                }
                if matches!(op, crate::ast::BinOp::Or) {
                    let l = self.lower_expr(lhs)?;
                    let dst = self.alloc_reg();
                    let rhs_lbl = self.alloc_label();
                    let end_lbl = self.alloc_label();
                    self.insts.push(IrInst::JumpIfFalse {
                        cond: l,
                        target: rhs_lbl,
                    });
                    self.insts.push(IrInst::ConstBool { dst, val: true });
                    self.insts.push(IrInst::Jump { target: end_lbl });
                    self.insts.push(IrInst::Label { id: rhs_lbl });
                    let r = self.lower_expr(rhs)?;
                    self.insts.push(IrInst::Move { dst, src: r });
                    self.insts.push(IrInst::Label { id: end_lbl });
                    return Ok(dst);
                }
                let l = self.lower_expr(lhs)?;
                let r = self.lower_expr(rhs)?;
                let dst = self.alloc_reg();
                self.insts.push(IrInst::Bin {
                    dst,
                    op: IrBinOp::from(op),
                    lhs: l,
                    rhs: r,
                });
                Ok(dst)
            }
            Expr::Call(name, args) => {
                let mut reg_args = Vec::with_capacity(args.len());
                for a in args {
                    reg_args.push(self.lower_expr(&a.value)?);
                }
                let dst = self.alloc_reg();
                self.insts.push(IrInst::Call {
                    dst: Some(dst),
                    name: name.clone(),
                    args: reg_args,
                });
                Ok(dst)
            }
            other => Err(format!(
                "IR backend does not yet support expression `{other:?}`; use --backend=c"
            )),
        }
    }
}

fn lower_fn(f: &FnDef) -> Result<IrFn, String> {
    let mut lower = Lowerer::new();
    let mut params = Vec::with_capacity(f.params.len());
    for (name, ty) in &f.params {
        let r = lower.alloc_reg();
        lower.vars.insert(name.clone(), r);
        params.push((name.clone(), IrTy::from(ty), r));
    }
    for s in &f.body {
        lower.lower_stmt(s)?;
    }
    if !matches!(lower.insts.last(), Some(IrInst::Return { .. })) {
        lower.insts.push(IrInst::Return { val: None });
    }
    Ok(IrFn {
        name: f.name.clone(),
        params,
        ret: IrTy::from(&f.ret),
        num_regs: lower.next_reg,
        insts: lower.insts,
    })
}

pub fn lower_program(program: &Program) -> Result<IrProgram, String> {
    let mut fns = Vec::new();
    for f in &program.fns {
        if f.is_extern {
            continue;
        }
        fns.push(lower_fn(f)?);
    }
    Ok(IrProgram { fns })
}
