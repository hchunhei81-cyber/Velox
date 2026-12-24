//! Memory-safe, Clang-free register VM for executing `IrProgram` directly.

use crate::ir::{IrBinOp, IrFn, IrInst, IrProgram};
use std::collections::HashMap;
use std::io::{self, Write};
use std::rc::Rc;

#[derive(Debug, Clone)]
pub enum Val {
    I64(i64),
    F64(f64),
    Bool(bool),
    Str(Rc<str>),
    Void,
}

impl Val {
    fn as_bool(&self) -> Result<bool, String> {
        match self {
            Val::Bool(b) => Ok(*b),
            other => Err(format!("VM runtime error: expected bool, got {other:?}")),
        }
    }

    fn display(&self) -> String {
        match self {
            Val::I64(v) => v.to_string(),
            Val::F64(v) => {
                if v.fract() == 0.0 && v.is_finite() {
                    format!("{}", *v as i64)
                } else {
                    format!("{v}")
                }
            }
            Val::Bool(b) => b.to_string(),
            Val::Str(s) => s.to_string(),
            Val::Void => String::new(),
        }
    }
}

pub fn run_program(program: &IrProgram) -> Result<(), String> {
    let mut stdout = io::stdout();
    run_program_with_writer(program, &mut stdout)
}

pub fn run_program_with_writer<W: Write>(program: &IrProgram, out: &mut W) -> Result<(), String> {
    let mut fn_map: HashMap<&str, &IrFn> = HashMap::new();
    for f in &program.fns {
        fn_map.insert(f.name.as_str(), f);
    }
    let main_fn = fn_map
        .get("main")
        .copied()
        .ok_or_else(|| "VM error: missing `main` function".to_string())?;
    exec_fn(main_fn, &[], &fn_map, out)?;
    Ok(())
}

fn exec_fn<W: Write>(
    f: &IrFn,
    args: &[Val],
    fn_map: &HashMap<&str, &IrFn>,
    out: &mut W,
) -> Result<Val, String> {
    let mut regs = vec![Val::Void; f.num_regs as usize];
    for ((_, _, reg), val) in f.params.iter().zip(args.iter()) {
        regs[*reg as usize] = val.clone();
    }

    let mut labels: HashMap<u32, usize> = HashMap::new();
    for (idx, inst) in f.insts.iter().enumerate() {
        if let IrInst::Label { id } = inst {
            labels.insert(*id, idx);
        }
    }

    let mut pc = 0usize;
    while pc < f.insts.len() {
        let inst = &f.insts[pc];
        pc += 1;
        match inst {
            IrInst::Label { .. } => {}
            IrInst::ConstInt { dst, val } => regs[*dst as usize] = Val::I64(*val),
            IrInst::ConstFloat { dst, val } => regs[*dst as usize] = Val::F64(*val),
            IrInst::ConstBool { dst, val } => regs[*dst as usize] = Val::Bool(*val),
            IrInst::ConstStr { dst, val } => regs[*dst as usize] = Val::Str(Rc::from(val.as_str())),
            IrInst::Move { dst, src } => regs[*dst as usize] = regs[*src as usize].clone(),
            IrInst::Neg { dst, src } => {
                regs[*dst as usize] = match &regs[*src as usize] {
                    Val::I64(v) => Val::I64(v.checked_neg().ok_or("VM panic: integer overflow")?),
                    Val::F64(v) => Val::F64(-v),
                    other => return Err(format!("VM runtime error: cannot negate {other:?}")),
                };
            }
            IrInst::Not { dst, src } => {
                regs[*dst as usize] = Val::Bool(!regs[*src as usize].as_bool()?);
            }
            IrInst::Bin { dst, op, lhs, rhs } => {
                regs[*dst as usize] = eval_bin(*op, &regs[*lhs as usize], &regs[*rhs as usize])?;
            }
            IrInst::Call { dst, name, args } => {
                let mut vals = Vec::with_capacity(args.len());
                for r in args {
                    vals.push(regs[*r as usize].clone());
                }
                let res = if let Some(callee) = fn_map.get(name.as_str()) {
                    exec_fn(callee, &vals, fn_map, out)?
                } else {
                    call_builtin(name, &vals, out)?
                };
                if let Some(d) = dst {
                    regs[*d as usize] = res;
                }
            }
            IrInst::Jump { target } => {
                pc = *labels
                    .get(target)
                    .ok_or_else(|| format!("VM error: unknown label L{target}"))?;
            }
            IrInst::JumpIfFalse { cond, target } => {
                if !regs[*cond as usize].as_bool()? {
                    pc = *labels
                        .get(target)
                        .ok_or_else(|| format!("VM error: unknown label L{target}"))?;
                }
            }
            IrInst::Return { val } => {
                return Ok(match val {
                    Some(r) => regs[*r as usize].clone(),
                    None => Val::Void,
                });
            }
        }
    }
    Ok(Val::Void)
}

fn eval_bin(op: IrBinOp, lhs: &Val, rhs: &Val) -> Result<Val, String> {
    match (lhs, rhs) {
        (Val::I64(a), Val::I64(b)) => Ok(match op {
            IrBinOp::Add => Val::I64(a.checked_add(*b).ok_or("VM panic: integer overflow")?),
            IrBinOp::Sub => Val::I64(a.checked_sub(*b).ok_or("VM panic: integer overflow")?),
            IrBinOp::Mul => Val::I64(a.checked_mul(*b).ok_or("VM panic: integer overflow")?),
            IrBinOp::Div => {
                if *b == 0 {
                    return Err("VM panic: division by zero".into());
                }
                Val::I64(a.checked_div(*b).ok_or("VM panic: integer overflow")?)
            }
            IrBinOp::Mod => {
                if *b == 0 {
                    return Err("VM panic: modulo by zero".into());
                }
                Val::I64(a.checked_rem(*b).ok_or("VM panic: integer overflow")?)
            }
            IrBinOp::Eq => Val::Bool(a == b),
            IrBinOp::Ne => Val::Bool(a != b),
            IrBinOp::Lt => Val::Bool(a < b),
            IrBinOp::Le => Val::Bool(a <= b),
            IrBinOp::Gt => Val::Bool(a > b),
            IrBinOp::Ge => Val::Bool(a >= b),
            IrBinOp::BitAnd => Val::I64(a & b),
            IrBinOp::BitOr => Val::I64(a | b),
            IrBinOp::BitXor => Val::I64(a ^ b),
            IrBinOp::Shl => {
                if *b < 0 || *b >= 64 {
                    return Err("VM panic: invalid i64 shift count".into());
                }
                Val::I64((*a as u64).wrapping_shl(*b as u32) as i64)
            }
            IrBinOp::Shr => {
                if *b < 0 || *b >= 64 {
                    return Err("VM panic: invalid i64 shift count".into());
                }
                Val::I64(a.wrapping_shr(*b as u32))
            }
            _ => return Err(format!("VM runtime error: invalid i64 op {op:?}")),
        }),
        (Val::F64(a), Val::F64(b)) => Ok(match op {
            IrBinOp::Add => Val::F64(a + b),
            IrBinOp::Sub => Val::F64(a - b),
            IrBinOp::Mul => Val::F64(a * b),
            IrBinOp::Div => Val::F64(a / b),
            IrBinOp::Eq => Val::Bool(a == b),
            IrBinOp::Ne => Val::Bool(a != b),
            IrBinOp::Lt => Val::Bool(a < b),
            IrBinOp::Le => Val::Bool(a <= b),
            IrBinOp::Gt => Val::Bool(a > b),
            IrBinOp::Ge => Val::Bool(a >= b),
            _ => return Err(format!("VM runtime error: invalid f64 op {op:?}")),
        }),
        (Val::Bool(a), Val::Bool(b)) => Ok(match op {
            IrBinOp::Eq => Val::Bool(a == b),
            IrBinOp::Ne => Val::Bool(a != b),
            IrBinOp::And => Val::Bool(*a && *b),
            IrBinOp::Or => Val::Bool(*a || *b),
            _ => return Err(format!("VM runtime error: invalid bool op {op:?}")),
        }),
        (Val::Str(a), Val::Str(b)) => Ok(match op {
            IrBinOp::Eq => Val::Bool(a == b),
            IrBinOp::Ne => Val::Bool(a != b),
            IrBinOp::Add => Val::Str(Rc::from(format!("{a}{b}"))),
            _ => return Err(format!("VM runtime error: invalid str op {op:?}")),
        }),
        _ => Err(format!(
            "VM runtime error: incompatible operands for {op:?}: {lhs:?}, {rhs:?}"
        )),
    }
}

fn call_builtin<W: Write>(name: &str, args: &[Val], out: &mut W) -> Result<Val, String> {
    match name {
        "println" => {
            if let Some(v) = args.first() {
                writeln!(out, "{}", v.display()).map_err(|e| e.to_string())?;
            } else {
                writeln!(out).map_err(|e| e.to_string())?;
            }
            Ok(Val::Void)
        }
        "print" | "write" => {
            if let Some(v) = args.first() {
                write!(out, "{}", v.display()).map_err(|e| e.to_string())?;
            }
            Ok(Val::Void)
        }
        "assert" => {
            let cond = args.first().ok_or("VM error: assert requires 1 argument")?;
            if !cond.as_bool()? {
                let msg = args
                    .get(1)
                    .map(Val::display)
                    .unwrap_or_else(|| "assertion failed".into());
                return Err(format!("VM panic: {msg}"));
            }
            Ok(Val::Void)
        }
        "str_len" => match args.first() {
            Some(Val::Str(s)) => Ok(Val::I64(s.len() as i64)),
            _ => Err("VM error: str_len expects str".into()),
        },
        "str_eq" => match (args.first(), args.get(1)) {
            (Some(Val::Str(a)), Some(Val::Str(b))) => Ok(Val::Bool(a == b)),
            _ => Err("VM error: str_eq expects (str, str)".into()),
        },
        "str_trim" => match args.first() {
            Some(Val::Str(s)) => Ok(Val::Str(Rc::from(s.trim()))),
            _ => Err("VM error: str_trim expects str".into()),
        },
        "str_upper" => match args.first() {
            Some(Val::Str(s)) => Ok(Val::Str(Rc::from(s.to_uppercase()))),
            _ => Err("VM error: str_upper expects str".into()),
        },
        "str_lower" => match args.first() {
            Some(Val::Str(s)) => Ok(Val::Str(Rc::from(s.to_lowercase()))),
            _ => Err("VM error: str_lower expects str".into()),
        },
        "str_contains" => match (args.first(), args.get(1)) {
            (Some(Val::Str(s)), Some(Val::Str(sub))) => Ok(Val::Bool(s.contains(sub.as_ref()))),
            _ => Err("VM error: str_contains expects (str, str)".into()),
        },
        "dbg" => {
            let v = args.first().ok_or("VM error: dbg expects 1 argument")?;
            writeln!(out, "[dbg] {}", v.display()).map_err(|e| e.to_string())?;
            Ok(v.clone())
        }
        _ => Err(format!(
            "VM error: builtin `{name}` is not yet implemented in --backend=vm; use --backend=c"
        )),
    }
}
