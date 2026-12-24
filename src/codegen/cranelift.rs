//! Direct Cranelift JIT native backend: compiles `IrProgram` to host machine code
//! in memory with zero C file generation and zero Clang invocation.

use crate::ir::{IrBinOp, IrFn, IrInst, IrProgram, IrTy, Reg};
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{I64, I8};
use cranelift_codegen::ir::{AbiParam, InstBuilder, Type, Value};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module};
use std::collections::HashMap;

extern "C" fn velox_jit_println_i64(val: i64) {
    println!("{val}");
}

extern "C" fn velox_jit_println_bool(val: i8) {
    println!("{}", val != 0);
}

extern "C" fn velox_jit_println_empty() {
    println!();
}

fn ir_ty_to_cl(ty: IrTy) -> Type {
    match ty {
        IrTy::Bool => I8,
        _ => I64,
    }
}

fn check_cl_ty(ty: IrTy) -> Result<(), String> {
    match ty {
        IrTy::I64 | IrTy::Bool | IrTy::Void => Ok(()),
        other => Err(format!(
            "cranelift backend does not yet support type `{other:?}`; use --backend=vm or --backend=c"
        )),
    }
}

/// Compile `program` directly to host machine code with Cranelift JIT and execute `main()`.
pub fn run_jit(program: &IrProgram) -> Result<(), String> {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("use_colocated_libcalls", "false")
        .map_err(|e| format!("cranelift flag error: {e}"))?;
    flag_builder
        .set("is_pic", "false")
        .map_err(|e| format!("cranelift flag error: {e}"))?;
    let isa_builder =
        cranelift_native::builder().map_err(|e| format!("cranelift native target error: {e}"))?;
    let isa = isa_builder
        .finish(settings::Flags::new(flag_builder))
        .map_err(|e| format!("cranelift isa error: {e}"))?;

    let mut builder = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    builder.symbol("velox_jit_println_i64", velox_jit_println_i64 as *const u8);
    builder.symbol(
        "velox_jit_println_bool",
        velox_jit_println_bool as *const u8,
    );
    builder.symbol(
        "velox_jit_println_empty",
        velox_jit_println_empty as *const u8,
    );

    let mut module = JITModule::new(builder);
    let mut ctx = module.make_context();
    let mut fn_ctx = FunctionBuilderContext::new();

    // Declare host println helpers
    let mut sig_print_i64 = module.make_signature();
    sig_print_i64.params.push(AbiParam::new(I64));
    let print_i64_id = module
        .declare_function("velox_jit_println_i64", Linkage::Import, &sig_print_i64)
        .map_err(|e| format!("cranelift declare error: {e}"))?;

    let mut sig_print_bool = module.make_signature();
    sig_print_bool.params.push(AbiParam::new(I8));
    let print_bool_id = module
        .declare_function("velox_jit_println_bool", Linkage::Import, &sig_print_bool)
        .map_err(|e| format!("cranelift declare error: {e}"))?;

    let sig_print_empty = module.make_signature();
    let print_empty_id = module
        .declare_function("velox_jit_println_empty", Linkage::Import, &sig_print_empty)
        .map_err(|e| format!("cranelift declare error: {e}"))?;

    // Pass 1: declare all user functions
    let mut func_ids: HashMap<String, (FuncId, IrTy)> = HashMap::new();
    for f in &program.fns {
        let mut sig = module.make_signature();
        for (_, ty, _) in &f.params {
            check_cl_ty(*ty)?;
            sig.params.push(AbiParam::new(ir_ty_to_cl(*ty)));
        }
        check_cl_ty(f.ret)?;
        if f.ret != IrTy::Void {
            sig.returns.push(AbiParam::new(ir_ty_to_cl(f.ret)));
        }
        let id = module
            .declare_function(&f.name, Linkage::Local, &sig)
            .map_err(|e| format!("cranelift declare `{}` error: {e}", f.name))?;
        func_ids.insert(f.name.clone(), (id, f.ret));
    }

    // Pass 2: compile each function body to machine code
    for f in &program.fns {
        compile_fn(
            f,
            &mut module,
            &mut ctx,
            &mut fn_ctx,
            &func_ids,
            print_i64_id,
            print_bool_id,
            print_empty_id,
        )?;
    }

    module
        .finalize_definitions()
        .map_err(|e| format!("cranelift finalize error: {e}"))?;

    let (main_id, _) = func_ids
        .get("main")
        .copied()
        .ok_or_else(|| "cranelift error: missing `main` function".to_string())?;
    let code_ptr = module.get_finalized_function(main_id);
    let main_fn: extern "C" fn() = unsafe { std::mem::transmute(code_ptr) };
    main_fn();
    Ok(())
}

fn compile_fn(
    f: &IrFn,
    module: &mut JITModule,
    ctx: &mut cranelift_codegen::Context,
    fn_ctx: &mut FunctionBuilderContext,
    func_ids: &HashMap<String, (FuncId, IrTy)>,
    print_i64_id: FuncId,
    print_bool_id: FuncId,
    print_empty_id: FuncId,
) -> Result<(), String> {
    ctx.func.signature.params.clear();
    ctx.func.signature.returns.clear();
    for (_, ty, _) in &f.params {
        ctx.func
            .signature
            .params
            .push(AbiParam::new(ir_ty_to_cl(*ty)));
    }
    if f.ret != IrTy::Void {
        ctx.func
            .signature
            .returns
            .push(AbiParam::new(ir_ty_to_cl(f.ret)));
    }

    let mut fb = FunctionBuilder::new(&mut ctx.func, fn_ctx);

    // Pre-infer register types
    let mut reg_ty: HashMap<Reg, Type> = HashMap::new();
    for (_, ty, r) in &f.params {
        reg_ty.insert(*r, ir_ty_to_cl(*ty));
    }
    for inst in &f.insts {
        match inst {
            IrInst::ConstInt { dst, .. } => {
                reg_ty.insert(*dst, I64);
            }
            IrInst::ConstBool { dst, .. } => {
                reg_ty.insert(*dst, I8);
            }
            IrInst::Move { dst, src } => {
                let t = *reg_ty.get(src).unwrap_or(&I64);
                reg_ty.insert(*dst, t);
            }
            IrInst::Bin { dst, op, .. } => {
                let t = match op {
                    IrBinOp::Eq
                    | IrBinOp::Ne
                    | IrBinOp::Lt
                    | IrBinOp::Le
                    | IrBinOp::Gt
                    | IrBinOp::Ge
                    | IrBinOp::And
                    | IrBinOp::Or => I8,
                    _ => I64,
                };
                reg_ty.insert(*dst, t);
            }
            IrInst::Neg { dst, .. } => {
                reg_ty.insert(*dst, I64);
            }
            IrInst::Not { dst, .. } => {
                reg_ty.insert(*dst, I8);
            }
            IrInst::Call {
                dst: Some(dst),
                name,
                ..
            } => {
                let t = func_ids
                    .get(name)
                    .map(|(_, rt)| ir_ty_to_cl(*rt))
                    .unwrap_or(I64);
                reg_ty.insert(*dst, t);
            }
            _ => {}
        }
    }

    let mut vars: HashMap<Reg, Variable> = HashMap::new();
    for r in 0..f.num_regs {
        let ty = *reg_ty.get(&r).unwrap_or(&I64);
        let v = fb.declare_var(ty);
        vars.insert(r, v);
    }

    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    for (idx, (_, _, r)) in f.params.iter().enumerate() {
        let pv = fb.block_params(entry)[idx];
        fb.def_var(vars[r], pv);
    }

    // Create Cranelift blocks for all IR labels
    let mut blocks: HashMap<u32, cranelift_codegen::ir::Block> = HashMap::new();
    for inst in &f.insts {
        if let IrInst::Label { id } = inst {
            blocks.insert(*id, fb.create_block());
        }
    }

    let mut terminated = false;
    for inst in &f.insts {
        if let IrInst::Label { id } = inst {
            let blk = blocks[id];
            if !terminated {
                fb.ins().jump(blk, &[]);
            }
            fb.switch_to_block(blk);
            terminated = false;
            continue;
        }
        if terminated {
            continue;
        }
        match inst {
            IrInst::ConstInt { dst, val } => {
                let v = fb.ins().iconst(I64, *val);
                fb.def_var(vars[dst], v);
            }
            IrInst::ConstBool { dst, val } => {
                let v = fb.ins().iconst(I8, if *val { 1 } else { 0 });
                fb.def_var(vars[dst], v);
            }
            IrInst::Move { dst, src } => {
                let v = fb.use_var(vars[src]);
                fb.def_var(vars[dst], v);
            }
            IrInst::Neg { dst, src } => {
                let v = fb.use_var(vars[src]);
                let out = fb.ins().ineg(v);
                fb.def_var(vars[dst], out);
            }
            IrInst::Not { dst, src } => {
                let v = fb.use_var(vars[src]);
                let one = fb.ins().iconst(I8, 1);
                let out = fb.ins().bxor(v, one);
                fb.def_var(vars[dst], out);
            }
            IrInst::Bin { dst, op, lhs, rhs } => {
                let l = fb.use_var(vars[lhs]);
                let r = fb.use_var(vars[rhs]);
                let out: Value = match op {
                    IrBinOp::Add => fb.ins().iadd(l, r),
                    IrBinOp::Sub => fb.ins().isub(l, r),
                    IrBinOp::Mul => fb.ins().imul(l, r),
                    IrBinOp::Div => {
                        fb.ins()
                            .trapz(r, cranelift_codegen::ir::TrapCode::INTEGER_DIVISION_BY_ZERO);
                        let min_v = fb.ins().iconst(I64, i64::MIN);
                        let neg1 = fb.ins().iconst(I64, -1);
                        let is_min = fb.ins().icmp(IntCC::Equal, l, min_v);
                        let is_neg1 = fb.ins().icmp(IntCC::Equal, r, neg1);
                        let is_ovf = fb.ins().band(is_min, is_neg1);
                        fb.ins()
                            .trapnz(is_ovf, cranelift_codegen::ir::TrapCode::INTEGER_OVERFLOW);
                        fb.ins().sdiv(l, r)
                    }
                    IrBinOp::Mod => {
                        fb.ins()
                            .trapz(r, cranelift_codegen::ir::TrapCode::INTEGER_DIVISION_BY_ZERO);
                        let min_v = fb.ins().iconst(I64, i64::MIN);
                        let neg1 = fb.ins().iconst(I64, -1);
                        let one = fb.ins().iconst(I64, 1);
                        let zero = fb.ins().iconst(I64, 0);
                        let is_min = fb.ins().icmp(IntCC::Equal, l, min_v);
                        let is_neg1 = fb.ins().icmp(IntCC::Equal, r, neg1);
                        let is_ovf = fb.ins().band(is_min, is_neg1);
                        let safe_r = fb.ins().select(is_ovf, one, r);
                        let rem = fb.ins().srem(l, safe_r);
                        fb.ins().select(is_ovf, zero, rem)
                    }
                    IrBinOp::BitAnd | IrBinOp::And => fb.ins().band(l, r),
                    IrBinOp::BitOr | IrBinOp::Or => fb.ins().bor(l, r),
                    IrBinOp::BitXor => fb.ins().bxor(l, r),
                    IrBinOp::Shl => fb.ins().ishl(l, r),
                    IrBinOp::Shr => fb.ins().sshr(l, r),
                    IrBinOp::Eq => fb.ins().icmp(IntCC::Equal, l, r),
                    IrBinOp::Ne => fb.ins().icmp(IntCC::NotEqual, l, r),
                    IrBinOp::Lt => fb.ins().icmp(IntCC::SignedLessThan, l, r),
                    IrBinOp::Le => fb.ins().icmp(IntCC::SignedLessThanOrEqual, l, r),
                    IrBinOp::Gt => fb.ins().icmp(IntCC::SignedGreaterThan, l, r),
                    IrBinOp::Ge => fb.ins().icmp(IntCC::SignedGreaterThanOrEqual, l, r),
                };
                fb.def_var(vars[dst], out);
            }
            IrInst::Call { dst, name, args } => {
                if name == "println" && args.is_empty() {
                    let fref = module.declare_func_in_func(print_empty_id, fb.func);
                    fb.ins().call(fref, &[]);
                } else if name == "println" && args.len() == 1 {
                    let arg_reg = args[0];
                    let v = fb.use_var(vars[&arg_reg]);
                    let ty = *reg_ty.get(&arg_reg).unwrap_or(&I64);
                    let fref = if ty == I8 {
                        module.declare_func_in_func(print_bool_id, fb.func)
                    } else {
                        module.declare_func_in_func(print_i64_id, fb.func)
                    };
                    fb.ins().call(fref, &[v]);
                } else if let Some((callee_id, ret_ty)) = func_ids.get(name).copied() {
                    let fref = module.declare_func_in_func(callee_id, fb.func);
                    let mut vals = Vec::with_capacity(args.len());
                    for r in args {
                        vals.push(fb.use_var(vars[r]));
                    }
                    let call = fb.ins().call(fref, &vals);
                    if let Some(d) = dst {
                        if ret_ty != IrTy::Void {
                            let rv = fb.inst_results(call)[0];
                            fb.def_var(vars[d], rv);
                        }
                    }
                } else {
                    return Err(format!(
                        "cranelift backend does not yet support call `{name}`; use --backend=vm or --backend=c"
                    ));
                }
            }
            IrInst::Jump { target } => {
                fb.ins().jump(blocks[target], &[]);
                terminated = true;
            }
            IrInst::JumpIfFalse { cond, target } => {
                let c = fb.use_var(vars[cond]);
                let cont = fb.create_block();
                fb.ins().brif(c, cont, &[], blocks[target], &[]);
                fb.switch_to_block(cont);
                terminated = false;
            }
            IrInst::Return { val } => {
                match (val, f.ret) {
                    (Some(r), rt) if rt != IrTy::Void => {
                        let v = fb.use_var(vars[r]);
                        fb.ins().return_(&[v]);
                    }
                    (None, rt) if rt != IrTy::Void => {
                        let zero = fb.ins().iconst(ir_ty_to_cl(rt), 0);
                        fb.ins().return_(&[zero]);
                    }
                    _ => {
                        fb.ins().return_(&[]);
                    }
                }
                terminated = true;
            }
            other => {
                return Err(format!(
                    "cranelift backend does not yet support `{other:?}`; use --backend=vm or --backend=c"
                ));
            }
        }
    }

    if !terminated {
        if f.ret != IrTy::Void {
            let zero = fb.ins().iconst(ir_ty_to_cl(f.ret), 0);
            fb.ins().return_(&[zero]);
        } else {
            fb.ins().return_(&[]);
        }
    }

    fb.seal_all_blocks();
    fb.finalize(module.target_config());

    let (fid, _) = func_ids[&f.name];
    module
        .define_function(fid, ctx)
        .map_err(|e| format!("cranelift define `{}` error: {e}", f.name))?;
    module.clear_context(ctx);
    Ok(())
}
