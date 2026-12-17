use super::*;

#[derive(Debug, Clone)]
pub(crate) enum StackValue {
    Expr(Expression),
    UninitNew { class: String },
}

/// A recorded `tableswitch`/`lookupswitch`: bytecode offsets are kept so
/// the structuring pass can slice arm bodies by position (CFR-style).
/// `bounds`/`depth` isolate the operand stack at arm entries (each arm
/// starts with a clean stack in verifiable code); `results` captures each
/// arm's net pushes so a trailing join store can be distributed per-arm.
#[derive(Debug, Clone)]
pub(crate) struct SwitchStub {
    pub(crate) offset: usize,
    pub(crate) discriminant: Expression,
    pub(crate) default_target: i32,
    /// (case key, target bytecode offset) pairs.
    pub(crate) cases: Vec<(i32, i32)>,
    /// Arm entry offsets (case + default targets).
    pub(crate) bounds: std::collections::HashSet<usize>,
    /// Operand-stack depth right after popping the discriminant.
    pub(crate) depth: usize,
    /// boundary offset -> net pushed values of the preceding arm.
    pub(crate) results: HashMap<usize, Vec<Expression>>,
}

pub(crate) struct StackMachine<'a> {
    pub(crate) pool: &'a Pool,
    pub(crate) this_class: String,
    pub(crate) stack: Vec<StackValue>,
    pub(crate) statements: Vec<(usize, Statement)>, // (bytecode_offset, statement)
    pub(crate) locals: Vec<Expression>,
    pub(crate) is_static: bool,
    pub(crate) current_offset: usize,
    pub(crate) if_targets: HashMap<usize, usize>, // bytecode_offset -> target_offset
    pub(crate) target_stacks: HashMap<usize, Vec<StackValue>>, // branch target -> stack snapshot
    pub(crate) switch_stubs: Vec<SwitchStub>,
    pub(crate) temp_counter: usize,
    /// Spilled fresh arrays (structural value -> temp name) for dup-sharing.
    pub(crate) array_temps: Vec<(Expression, String)>,
    /// Dead-code sandboxing: stack snapshots saved on entry, restored on exit.
    pub(crate) dead_start: std::collections::HashSet<usize>,
    pub(crate) dead_end: std::collections::HashSet<usize>,
    pub(crate) sandbox: Vec<Vec<StackValue>>,
    pub(crate) bootstrap_methods: Vec<crate::classfile::BootstrapMethodInfo>,
    pub(crate) lambda_bodies: LambdaBodies,
    /// Offsets of exception handler entries. A store there is the handler's
    /// implicit `astore` of the caught exception: it takes the catch
    /// variable's name and emits no statement.
    pub(crate) handler_pcs: std::collections::HashSet<usize>,
}

impl<'a> StackMachine<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        pool: &'a Pool,
        this_class: &str,
        max_locals: usize,
        is_static: bool,
        bootstrap_methods: Vec<crate::classfile::BootstrapMethodInfo>,
        lambda_bodies: LambdaBodies,
        dead_start: std::collections::HashSet<usize>,
        dead_end: std::collections::HashSet<usize>,
        handler_pcs: std::collections::HashSet<usize>,
    ) -> Self {
        let locals = (0..max_locals)
            .map(|i| Expression::Local(format!("var_{i}")))
            .collect();
        Self {
            pool,
            this_class: this_class.replace('/', "."),
            stack: Vec::new(),
            statements: Vec::new(),
            locals,
            is_static,
            current_offset: 0,
            if_targets: HashMap::new(),
            target_stacks: HashMap::new(),
            switch_stubs: Vec::new(),
            temp_counter: 0,
            array_temps: Vec::new(),
            dead_start,
            dead_end,
            sandbox: Vec::new(),
            bootstrap_methods,
            lambda_bodies,
            handler_pcs,
        }
    }

    /// Allocate a fresh synthetic local (`arr_tmp0`, ...) for spilling
    /// intermediate values that are not valid involuntary targets.
    fn fresh_temp(&mut self, prefix: &str) -> String {
        let name = format!("{prefix}{}", self.temp_counter);
        self.temp_counter += 1;
        name
    }

    /// Find a local variable of the given class name (for fixing putfield receivers).
    fn find_local_of_class(&self, _class_name: &str) -> Option<Expression> {
        for local in &self.locals {
            if let Expression::Local(name) = local {
                // Heuristic: if the local name suggests it's the right type (e.g., "pivot", "root", "node")
                // or if we can infer from context, use it.
                // For now, prefer known reference names over "this"/"var_N".
                if !name.starts_with("var_") && name != "this" {
                    return Some(Expression::Local(name.clone()));
                }
            }
        }
        // Fallback to `this` if no better candidate
        if !self.is_static {
            Some(Expression::This)
        } else {
            None
        }
    }

    fn push(&mut self, expr: Expression) {
        self.stack.push(StackValue::Expr(expr));
    }

    fn push_uninit(&mut self, class: String) {
        self.stack.push(StackValue::UninitNew { class });
    }

    fn pop(&mut self) -> Expression {
        match self.stack.pop() {
            Some(StackValue::Expr(e)) => e,
            Some(StackValue::UninitNew { class }) => Expression::New {
                class: short_name(&class),
                args: vec![],
            },
            None => Expression::Unknown("/* empty_stack */".to_string()),
        }
    }

    fn pop_n(&mut self, n: usize) -> Vec<Expression> {
        let mut args = Vec::with_capacity(n);
        for _ in 0..n {
            args.push(self.pop());
        }
        args.reverse();
        args
    }

    fn emit(&mut self, stmt: Statement) {
        self.statements.push((self.current_offset, stmt));
    }

    pub(crate) fn run(&mut self, instructions: &[Instruction]) {
        for instr in instructions {
            self.current_offset = instr.offset;
            // Restore stack snapshot at branch target if available
            if let Some(saved) = self.target_stacks.get(&instr.offset) {
                self.stack = saved.clone();
            }
            let entering_dead = self.dead_start.contains(&instr.offset);
            if entering_dead {
                self.sandbox.push(self.stack.clone());
            }
            self.check_switch_boundaries(instr.offset);
            self.execute(instr);
            if self.dead_end.contains(&instr.offset)
                && let Some(saved) = self.sandbox.pop()
            {
                self.stack = saved;
            }
        }
        // Flush remaining stack values as expression statements
        while !self.stack.is_empty() {
            let val = self.pop();
            let noise = is_noise(&val);
            if !noise {
                self.emit(Statement::Expression(val));
            }
        }
    }

    /// Check if a MethodHandle CP entry points to LambdaMetafactory.metafactory
    fn is_lambda_metafactory(&self, handle_index: u16) -> bool {
        if let Some(Recoverable::Present(ConstantPoolEntry::MethodHandle {
            reference_kind: _,
            reference_index,
        })) = self.pool.get(handle_index as usize)
        {
            let (class, method, _desc) = cp_method_ref(self.pool, *reference_index);
            class == "java.lang.invoke.LambdaMetafactory"
                && (method == "metafactory" || method == "altMetafactory")
        } else {
            false
        }
    }

    /// Resolve a MethodHandle CP entry to (class, method_name, descriptor)
    fn resolve_method_handle(&self, handle_index: u16) -> Option<(String, String, String)> {
        if let Some(Recoverable::Present(ConstantPoolEntry::MethodHandle {
            reference_index, ..
        })) = self.pool.get(handle_index as usize)
        {
            let (class, method, desc) = cp_method_ref(self.pool, *reference_index);
            Some((class, method, desc))
        } else {
            None
        }
    }

    /// Find a synthetic lambda method body by class and method name
    fn find_lambda_body(&self, _class: &str, method_name: &str) -> Option<LambdaBody> {
        self.lambda_bodies.get(method_name).cloned()
    }

    /// SAM parameter types from the LambdaMetafactory bootstrap argument
    /// (`bm_args[0]`, a MethodType handle), when resolvable.
    fn sam_param_types(&self, bm_args: &[u16]) -> Option<Vec<String>> {
        let mt_idx = *bm_args.first()?;
        match self.pool.get(mt_idx as usize) {
            Some(Recoverable::Present(ConstantPoolEntry::MethodType { descriptor_index })) => {
                let desc = cp_utf8(self.pool, *descriptor_index);
                Some(parse_descriptor(&desc).0)
            }
            _ => None,
        }
    }

    /// Handle invokedynamic instruction — detect LambdaMetafactory and create Lambda expression
    fn handle_invokedynamic(&mut self, cp_index: u16, desc: &str, param_count: usize) {
        let (class, method, _) = cp_method_ref(self.pool, cp_index);
        let short = short_name(&class);

        // Look up the InvokeDynamic CP entry
        if let Some(Recoverable::Present(ConstantPoolEntry::InvokeDynamic {
            bootstrap_method_attr_index,
            ..
        })) = self.pool.get(cp_index as usize)
        {
            let bm_idx = *bootstrap_method_attr_index as usize;
            if bm_idx < self.bootstrap_methods.len() {
                let (bm_handle, bm_args) = {
                    let bm = &self.bootstrap_methods[bm_idx];
                    (bm.method_handle_index, bm.arguments.clone())
                };
                if let Some((bm_class, bm_method, _)) = self.resolve_method_handle(bm_handle) {
                    // `String s = a + b;` compiles to StringConcatFactory
                    // invokedynamic — fold it back to `+` like CFR does.
                    if bm_class == "java.lang.invoke.StringConcatFactory"
                        && (bm_method == "makeConcat" || bm_method == "makeConcatWithConstants")
                    {
                        let bm_view = crate::classfile::BootstrapMethodInfo {
                            method_handle_index: bm_handle,
                            arguments: bm_args.clone(),
                        };
                        if let Some(concat) =
                            self.try_string_concat(&bm_view, &bm_method, desc, param_count)
                        {
                            if desc.ends_with(")V") {
                                self.emit(Statement::Expression(concat));
                            } else {
                                self.push(concat);
                            }
                            return;
                        }
                    }
                }
                if self.is_lambda_metafactory(bm_handle) {
                    // The second argument to metafactory is usually the implementation method handle
                    if bm_args.len() >= 2 {
                        let impl_handle_idx = bm_args[1];
                        if let Some(impl_method) = self.resolve_method_handle(impl_handle_idx) {
                            let lambda_body = self.find_lambda_body(&impl_method.0, &impl_method.1);
                            if let Some((impl_params, body)) = lambda_body {
                                let _captures = self.pop_n(param_count);
                                // Impl params are (captures..., SAM params...);
                                // the indy descriptor lists only captures.
                                // SAM arity comes from the bootstrap
                                // samMethodType when resolvable.
                                let sam_types = self.sam_param_types(&bm_args);
                                let sam_count = sam_types.as_ref().map_or_else(
                                    || impl_params.len().saturating_sub(param_count),
                                    Vec::len,
                                );
                                let mut params: Vec<(String, String)> =
                                    impl_params.into_iter().skip(param_count).collect();
                                if params.len() > sam_count {
                                    params.drain(..params.len() - sam_count);
                                }
                                while params.len() < sam_count {
                                    let i = params.len();
                                    let ty = sam_types
                                        .as_ref()
                                        .and_then(|t| t.get(i).cloned())
                                        .unwrap_or_else(|| "java.lang.Object".to_string());
                                    params.push((ty, format!("arg{i}")));
                                }
                                if let Some(types) = &sam_types {
                                    for (i, p) in params.iter_mut().enumerate() {
                                        if let Some(ty) = types.get(i) {
                                            p.0 = ty.clone();
                                        }
                                    }
                                }
                                self.push(Expression::Lambda { params, body });
                                return;
                            } else {
                                // Can't find the synthetic body — emit a lambda that calls the method directly
                                let args = self.pop_n(param_count);
                                let class_display = short_name(&impl_method.0);
                                let target =
                                    if !args.is_empty() && matches!(args[0], Expression::This) {
                                        "this".to_string()
                                    } else {
                                        class_display.clone()
                                    };
                                // SAM params are the lambda's own parameters;
                                // captures precede them in the impl call.
                                let sam_types = self.sam_param_types(&bm_args).unwrap_or_default();
                                let params: Vec<(String, String)> = sam_types
                                    .iter()
                                    .enumerate()
                                    .map(|(i, ty)| (ty.clone(), format!("arg{i}")))
                                    .collect();
                                let param_locals: Vec<Expression> = params
                                    .iter()
                                    .map(|(_, n)| Expression::Local(n.clone()))
                                    .collect();
                                let stmt = if impl_method.1 == "<init>" {
                                    Statement::Return(Some(Expression::New {
                                        class: class_display,
                                        args: param_locals,
                                    }))
                                } else {
                                    let mut call_args: Vec<Expression> = args
                                        .into_iter()
                                        .skip(if target == "this" { 1 } else { 0 })
                                        .collect();
                                    call_args.extend(param_locals);
                                    let invoke = Expression::Invoke {
                                        ret: descriptor_ret(&impl_method.2),
                                        target: if target == "this" || target.is_empty() {
                                            impl_method.1.clone()
                                        } else {
                                            format!("{}.{}", target, impl_method.1)
                                        },
                                        args: call_args,
                                    };
                                    Statement::Expression(invoke)
                                };
                                self.push(Expression::Lambda {
                                    params,
                                    body: vec![stmt],
                                });
                                return;
                            }
                        }
                    }
                }
            }
        }

        // Fallback: treat as regular invoke
        let mut args = self.pop_n(param_count);
        let (params, _) = parse_descriptor(desc);
        coerce_literal_args(&mut args, &params);
        if desc.ends_with(")V") {
            let invoke = Expression::Invoke {
                ret: None,
                target: if short.is_empty() {
                    method.clone()
                } else {
                    format!("{short}.{method}")
                },
                args,
            };
            self.emit(Statement::Expression(invoke));
        } else {
            let invoke = Expression::Invoke {
                ret: descriptor_ret(desc),
                target: if short.is_empty() {
                    method.clone()
                } else {
                    format!("{short}.{method}")
                },
                args,
            };
            self.push(invoke);
        }
    }

    /// If `array` is a freshly-created array expression (not a variable),
    /// spill it into a synthetic temp so element stores stay valid Java.
    /// Structurally identical arrays reuse the same temp — bytecode shares
    /// one array via `dup` (`anewarray; dup; ...; aastore; dup; ...`), so
    /// this keeps N stores against one temp instead of N dead arrays.
    fn spill_fresh_array(&mut self, array: Expression) -> Expression {
        let is_fresh = match &array {
            Expression::NewArray { .. } => true,
            Expression::Unknown(text) => text.trim_start().starts_with("new "),
            _ => false,
        };
        if !is_fresh {
            return array;
        }
        if let Some((_, temp)) = self.array_temps.iter().find(|(e, _)| *e == array) {
            return Expression::Local(temp.clone());
        }
        let temp = self.fresh_temp("arr_tmp");
        self.emit(Statement::Assign {
            target: temp.clone(),
            value: array.clone(),
        });
        self.array_temps.push((array, temp.clone()));
        Expression::Local(temp)
    }

    /// Record a switch for the structuring pass and leave a placeholder
    /// statement marking its exact position in the statement stream.
    fn record_switch_stub(
        &mut self,
        discriminant: Expression,
        default_target: i32,
        cases: Vec<(i32, i32)>,
    ) {
        let offset = self.current_offset;
        let mut bounds = std::collections::HashSet::new();
        for (_, target) in &cases {
            if *target >= 0 {
                bounds.insert(*target as usize);
            }
        }
        if default_target >= 0 {
            bounds.insert(default_target as usize);
        }
        self.switch_stubs.push(SwitchStub {
            offset,
            discriminant,
            default_target,
            cases,
            bounds,
            depth: self.stack.len(),
            results: HashMap::new(),
        });
        self.emit(Statement::Expression(Expression::Unknown(format!(
            "@switch {offset}"
        ))));
    }

    /// Enforce the stack discipline at switch arm entries: each arm starts
    /// with the stack as it was right after the discriminant was popped.
    /// Leftovers are the previous arm's net pushes — captured for join
    /// resolution, then discarded (dead on every path that doesn't take
    /// the join store).
    fn check_switch_boundaries(&mut self, offset: usize) {
        let hits: Vec<usize> = self
            .switch_stubs
            .iter()
            .enumerate()
            .filter(|(_, stub)| stub.bounds.contains(&offset))
            .map(|(i, _)| i)
            .collect();
        for i in hits {
            let depth = self.switch_stubs[i].depth;
            if self.stack.len() <= depth {
                continue;
            }
            let mut net: Vec<Expression> = Vec::new();
            while self.stack.len() > depth {
                net.push(self.pop());
            }
            net.reverse();
            self.switch_stubs[i].results.insert(offset, net);
        }
    }

    /// Try to fold a StringConcatFactory invokedynamic into an `a + b` chain.
    /// Returns `None` when any piece is unresolvable (caller falls back).
    fn try_string_concat(
        &mut self,
        bm: &crate::classfile::BootstrapMethodInfo,
        bm_method: &str,
        desc: &str,
        param_count: usize,
    ) -> Option<Expression> {
        let mut args = self.pop_n(param_count);
        let (params, _) = parse_descriptor(desc);
        coerce_literal_args(&mut args, &params);

        let mut parts: Vec<Expression> = Vec::new();
        if bm_method == "makeConcatWithConstants" {
            // Recipe tags: \u{1} = next dynamic argument, \u{2} = next
            // static bootstrap constant (javac layout).
            let recipe_idx = *bm.arguments.first()?;
            let recipe = self.cp_constant_string(recipe_idx)?;
            let mut dyn_args = args.into_iter();
            let mut const_idx = 1usize;
            let mut literal = String::new();
            let flush = |literal: &mut String, parts: &mut Vec<Expression>| {
                if !literal.is_empty() {
                    parts.push(Expression::ConstString(std::mem::take(literal)));
                }
            };
            for ch in recipe.chars() {
                if ch == '\u{1}' {
                    flush(&mut literal, &mut parts);
                    parts.push(dyn_args.next()?);
                } else if ch == '\u{2}' {
                    flush(&mut literal, &mut parts);
                    let idx = *bm.arguments.get(const_idx)?;
                    const_idx += 1;
                    parts.push(self.cp_constant_to_expr(idx)?);
                } else {
                    literal.push(ch);
                }
            }
            flush(&mut literal, &mut parts);
        } else {
            parts = args;
        }

        if parts.is_empty() {
            return Some(Expression::ConstString(String::new()));
        }
        let mut iter = parts.into_iter();
        let mut acc = iter.next()?;
        for part in iter {
            acc = Expression::Binary {
                left: Box::new(acc),
                op: BinaryOp::Add,
                right: Box::new(part),
            };
        }
        Some(acc)
    }

    /// Resolve a bootstrap constant-pool index to a string (for recipes).
    fn cp_constant_string(&self, cp_index: u16) -> Option<String> {
        match self.pool.get(cp_index as usize) {
            Some(Recoverable::Present(ConstantPoolEntry::String { string_index })) => {
                match self.pool.get(*string_index as usize) {
                    Some(Recoverable::Present(ConstantPoolEntry::Utf8(s))) => Some(s.clone()),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Render a bootstrap static constant as an expression for concatenation.
    fn cp_constant_to_expr(&self, cp_index: u16) -> Option<Expression> {
        match self.pool.get(cp_index as usize) {
            Some(Recoverable::Present(ConstantPoolEntry::Integer(v))) => {
                Some(Expression::ConstInt(*v))
            }
            Some(Recoverable::Present(ConstantPoolEntry::Float(v))) => {
                Some(Expression::ConstFloat(f32::from_bits(*v)))
            }
            Some(Recoverable::Present(ConstantPoolEntry::Long(v))) => {
                Some(Expression::ConstLong(*v))
            }
            Some(Recoverable::Present(ConstantPoolEntry::Double(v))) => {
                Some(Expression::ConstDouble(f64::from_bits(*v)))
            }
            Some(Recoverable::Present(ConstantPoolEntry::String { .. })) => self
                .cp_constant_string(cp_index)
                .map(Expression::ConstString),
            Some(Recoverable::Present(ConstantPoolEntry::Class { name_index })) => {
                match self.pool.get(*name_index as usize) {
                    Some(Recoverable::Present(ConstantPoolEntry::Utf8(name))) => {
                        let display = if name.starts_with('[') {
                            decode_type_descriptor(name)
                        } else {
                            name.replace('/', ".")
                        };
                        Some(Expression::Unknown(format!("{display}.class")))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn execute(&mut self, instr: &Instruction) {
        match &instr.kind {
            // â”€â”€ Constants â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Nop => {}
            InstructionKind::AconstNull => self.push(Expression::ConstNull),
            InstructionKind::Iconst(v) => self.push(Expression::ConstInt(*v)),
            InstructionKind::Lconst(v) => self.push(Expression::ConstLong(*v)),
            InstructionKind::Fconst(v) => {
                self.push(Expression::ConstFloat(f32::from_bits(*v as u32)));
            }
            InstructionKind::Dconst(v) => {
                self.push(Expression::ConstDouble(f64::from_bits(*v as u64)));
            }
            InstructionKind::Bipush(v) => self.push(Expression::ConstInt(*v as i32)),
            InstructionKind::Sipush(v) => self.push(Expression::ConstInt(*v as i32)),
            InstructionKind::Ldc(index) => self.push(cp_ldc(self.pool, *index)),

            // â”€â”€ Locals â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Load { index, .. } => {
                let expr = if *index == 0 && !self.is_static {
                    Expression::This
                } else {
                    self.locals
                        .get(*index as usize)
                        .cloned()
                        .unwrap_or_else(|| Expression::Local(format!("var_{index}")))
                };
                self.push(expr);
            }
            InstructionKind::Store { index, .. } => {
                let val = self.pop();
                // Exception handler entry: this store is the handler's
                // implicit `astore` of the caught exception. Take the catch
                // variable's name and emit nothing (the header declares it).
                if self.handler_pcs.contains(&self.current_offset)
                    && !matches!(
                        self.locals.get(*index as usize),
                        Some(Expression::Local(name)) if name == "e"
                    )
                {
                    if (*index as usize) < self.locals.len() {
                        self.locals[*index as usize] = Expression::Local("e".to_string());
                    }
                    return;
                }
                // Reuse the established name for this slot (LVT / parameter names).
                // Emitting a fresh `var_N` here would split one slot into two
                // variables and orphan the LVT name — a classic CFR-level bug.
                let slot_name = match self.locals.get(*index as usize) {
                    Some(Expression::Local(existing)) => existing.clone(),
                    _ => format!("var_{index}"),
                };
                // A store whose slot name matches a final own-class field is
                // javac's local alias for it (`x = this.x`); renaming is the
                // convert_assigns pass' job (it has the field set), so the
                // machine just records the alias with the plain slot name.
                let _ = &slot_name;
                // Don't emit store if the value is empty stack noise
                if !matches!(&val, Expression::Unknown(text) if text.contains("empty_stack")) {
                    if (*index as usize) < self.locals.len() {
                        self.locals[*index as usize] = Expression::Local(slot_name.clone());
                    }
                    self.emit(Statement::Assign {
                        target: slot_name,
                        value: val,
                    });
                }
            }
            InstructionKind::Iinc { index, amount } => {
                let name = match self.locals.get(*index as usize) {
                    Some(Expression::Local(existing)) => existing.clone(),
                    _ => format!("var_{index}"),
                };
                self.emit(Statement::Assign {
                    target: name.clone(),
                    value: Expression::Binary {
                        left: Box::new(Expression::Local(name)),
                        op: BinaryOp::Add,
                        right: Box::new(Expression::ConstInt(*amount as i32)),
                    },
                });
            }

            // â”€â”€ Stack manipulation â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Stack(op) => match op {
                crate::bytecode::StackOp::Dup => {
                    let is_fresh_array = match self.stack.last() {
                        Some(StackValue::Expr(Expression::NewArray { .. })) => true,
                        Some(StackValue::Expr(Expression::Unknown(text))) => {
                            text.trim_start().starts_with("new ")
                        }
                        _ => false,
                    };
                    if is_fresh_array {
                        // `anewarray; dup; ...` shares one array across stores:
                        // spill immediately so every user names the same temp.
                        if let Some(StackValue::Expr(array)) = self.stack.pop() {
                            let local = self.spill_fresh_array(array);
                            self.stack.push(StackValue::Expr(local.clone()));
                            self.stack.push(StackValue::Expr(local));
                        }
                    } else if let Some(top) = self.stack.last().cloned() {
                        self.stack.push(top);
                    }
                }
                crate::bytecode::StackOp::DupX1 if self.stack.len() >= 2 => {
                    let top = self.stack.pop().unwrap();
                    let below = self.stack.pop().unwrap();
                    self.stack.push(top.clone());
                    self.stack.push(below);
                    self.stack.push(top);
                }
                crate::bytecode::StackOp::DupX2 if self.stack.len() >= 3 => {
                    let v1 = self.stack.pop().unwrap();
                    let v2 = self.stack.pop().unwrap();
                    let v3 = self.stack.pop().unwrap();
                    self.stack.push(v1.clone());
                    self.stack.push(v3);
                    self.stack.push(v2);
                    self.stack.push(v1);
                }
                crate::bytecode::StackOp::Dup2 if self.stack.len() >= 2 => {
                    let v1 = self.stack.pop().unwrap();
                    let v2 = self.stack.pop().unwrap();
                    self.stack.push(v2.clone());
                    self.stack.push(v1.clone());
                    self.stack.push(v2);
                    self.stack.push(v1);
                }
                crate::bytecode::StackOp::Pop | crate::bytecode::StackOp::Pop2 => {
                    // A discard is not a no-op: `sb.append("x"); pop` must keep
                    // the call. Emit the popped expression as a statement when
                    // it has side effects; pure values are dropped silently.
                    let count = if matches!(op, crate::bytecode::StackOp::Pop2) {
                        2
                    } else {
                        1
                    };
                    let mut popped = Vec::with_capacity(count);
                    for _ in 0..count {
                        if let Some(StackValue::Expr(expr)) = self.stack.pop() {
                            popped.push(expr);
                        }
                    }
                    for expr in popped.into_iter().rev() {
                        // Cast expressions are not valid Java statements by themselves.
                        // If the inner expression has side effects, emit the inner expression instead.
                        let expr_to_emit = match &expr {
                            Expression::Cast { expr, .. } => expr.as_ref().clone(),
                            _ => expr.clone(),
                        };
                        if expr_has_side_effects(&expr_to_emit) {
                            self.emit(Statement::Expression(expr_to_emit));
                        }
                    }
                }
                crate::bytecode::StackOp::Swap if self.stack.len() >= 2 => {
                    let a = self.pop();
                    let b = self.pop();
                    self.push(a);
                    self.push(b);
                }
                _ => {}
            },

            // â”€â”€ Array operations â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::ArrayLoad(_) => {
                let index = self.pop();
                let array = self.pop();
                self.push(Expression::ArrayAccess {
                    array: Box::new(array),
                    index: Box::new(index),
                });
            }
            InstructionKind::ArrayStore(_) => {
                let value = self.pop();
                let index = self.pop();
                let array = self.pop();
                // A store into a freshly-created array (`new X[n][i] = v`)
                // is not valid Java — spill the array into a temp first,
                // exactly like CFR/Vineflower do.
                let array = self.spill_fresh_array(array);
                self.emit(Statement::Assign {
                    target: render_expr(&Expression::ArrayAccess {
                        array: Box::new(array),
                        index: Box::new(index),
                    }),
                    value,
                });
            }

            // â”€â”€ Arithmetic â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Arithmetic { opcode } => {
                if is_unary_arith(*opcode) {
                    let val = self.pop();
                    self.push(Expression::Unary {
                        op: UnaryOp::Neg,
                        operand: Box::new(val),
                    });
                } else {
                    let right = self.pop();
                    let left = self.pop();
                    let op = arith_binary_op(*opcode);
                    self.push(Expression::Binary {
                        left: Box::new(left),
                        op,
                        right: Box::new(right),
                    });
                }
            }

            InstructionKind::Convert { opcode } => {
                let val = self.pop();
                let ty = convert_type(*opcode);
                self.push(Expression::Cast {
                    target_type: ty.to_string(),
                    expr: Box::new(val),
                });
            }

            InstructionKind::Compare { .. } => {
                let right = self.pop();
                let left = self.pop();
                self.push(Expression::Binary {
                    left: Box::new(left),
                    op: BinaryOp::Sub,
                    right: Box::new(right),
                });
            }

            // â”€â”€ Control flow â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::If { opcode, target } => {
                let cond = make_if_cond(*opcode, &mut self.stack);
                // Only save branch target snapshot if target hasn't been visited yet
                if (*target as usize) > self.current_offset {
                    self.target_stacks
                        .entry(*target as usize)
                        .or_insert_with(|| self.stack.clone());
                }
                self.emit(Statement::If {
                    condition: cond,
                    then_body: vec![],
                    else_body: None,
                });
                self.if_targets
                    .insert(self.current_offset, *target as usize);
            }
            InstructionKind::Goto(target) => {
                if (*target as usize) > self.current_offset {
                    self.target_stacks
                        .entry(*target as usize)
                        .or_insert_with(|| self.stack.clone());
                }
                self.emit(Statement::Expression(Expression::Unknown(format!(
                    "@goto {target}"
                ))));
            }
            InstructionKind::Jsr(target) => {
                self.emit(Statement::Expression(Expression::Unknown(format!(
                    "jsr {target}"
                ))));
            }
            InstructionKind::Ret(index) => {
                self.emit(Statement::Expression(Expression::Unknown(format!(
                    "ret var_{index}"
                ))));
            }
            InstructionKind::TableSwitch {
                default,
                low,
                high: _,
                targets,
            } => {
                let discriminant = self.pop();
                let cases: Vec<(i32, i32)> = targets
                    .iter()
                    .enumerate()
                    .map(|(i, t)| (low + i as i32, *t))
                    .collect();
                self.record_switch_stub(discriminant, *default, cases);
            }
            InstructionKind::LookupSwitch { default, pairs } => {
                let discriminant = self.pop();
                self.record_switch_stub(discriminant, *default, pairs.clone());
            }

            // â”€â”€ Return â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Return(crate::bytecode::ReturnType::Void) => {
                self.emit(Statement::Return(None));
            }
            InstructionKind::Return(_) => {
                let val = self.pop();
                self.emit(Statement::Return(Some(val)));
            }

            // â”€â”€ Invoke â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Invoke { opcode, cp_index } => {
                let (class, method, desc) = cp_method_ref(self.pool, *cp_index);
                let param_count = count_params(&desc);
                let short = short_name(&class);

                // Check for invokedynamic (0xba) — potential lambda
                if *opcode == 0xba {
                    self.handle_invokedynamic(*cp_index, &desc, param_count);
                } else {
                    match opcode {
                        0xb7 if method == "<init>" => {
                            // Check if this is a `new Foo()` pattern or `super()`/`this()`
                            // Pop args first, then check the receiver
                            let mut args = self.pop_n(param_count);
                            let mut receiver = self.pop();

                            // Fix for MethodRef or Lambda being popped as receiver instead of argument
                            // e.g. new Thread(this::run) — the captured ref is misaligned on stack
                            while matches!(
                                receiver,
                                Expression::MethodRef(_, _) | Expression::Lambda { .. }
                            ) {
                                let mut new_args = vec![receiver];
                                new_args.extend(args);
                                args = new_args;
                                receiver = self.pop();
                            }

                            // Literal args to boolean/char constructor params
                            // arrive as ints (`new FormattingStyle("", "", 0)`).
                            let (params, _) = parse_descriptor(&desc);
                            coerce_literal_args(&mut args, &params);

                            match &receiver {
                                Expression::This => {
                                    // A `<init>` on this very class is the
                                    // delegated constructor call (`this(...)`),
                                    // not `super(...)`: same bytecode shape, but
                                    // rendering it as super() makes javac look
                                    // for an Object constructor.
                                    let target = if class == self.this_class {
                                        "this".to_string()
                                    } else {
                                        "super".to_string()
                                    };
                                    self.emit(Statement::Expression(Expression::Invoke {
                                        ret: None,
                                        target,
                                        args,
                                    }));
                                }
                                _ => {
                                    // `new Foo(); dup; <args>; invokespecial <init>` pattern
                                    // After <init>, remove dup'd UninitNew copies of this class.
                                    let init_class = short.to_string();
                                    self.stack.retain(|sv| {
                                        !matches!(sv, StackValue::UninitNew { class }
                                            if short_name(class) == init_class)
                                    });
                                    self.push(Expression::New {
                                        class: init_class,
                                        args,
                                    });
                                }
                            }
                        }
                        0xb8 => {
                            // invokestatic
                            let mut args = self.pop_n(param_count);
                            let (params, _) = parse_descriptor(&desc);
                            coerce_literal_args(&mut args, &params);
                            let invoke = Expression::Invoke {
                                ret: descriptor_ret(&desc),
                                target: format!("{short}.{method}"),
                                args,
                            };
                            if desc.ends_with(")V") {
                                self.emit(Statement::Expression(invoke));
                            } else {
                                self.push(invoke);
                            }
                        }
                        _ => {
                            // invokevirtual / invokeinterface / invokespecial (non-init)
                            let mut args = self.pop_n(param_count);
                            let (params, _) = parse_descriptor(&desc);
                            coerce_literal_args(&mut args, &params);
                            let mut receiver = self.pop();

                            // Fix for MethodRef or Lambda being popped as receiver instead of argument
                            while matches!(
                                receiver,
                                Expression::MethodRef(_, _) | Expression::Lambda { .. }
                            ) {
                                let mut new_args = vec![receiver];
                                new_args.extend(args);
                                args = new_args;
                                receiver = self.pop();
                            }

                            // Pre-indy string concatenation:
                            // `new StringBuilder().append(a).append(b).toString()`
                            // folds back to `a + b` (CFR/Vineflower behavior).
                            if let Some(folded) =
                                try_fold_builder_call(&class, &method, &desc, &receiver, &mut args)
                            {
                                if desc.ends_with(")V") {
                                    self.emit(Statement::Expression(folded));
                                } else {
                                    self.push(folded);
                                }
                            } else if !contains_empty_stack(&receiver) {
                                // Skip if receiver contains empty_stack noise
                                let receiver_str = match &receiver {
                                    Expression::Cast { .. } => {
                                        format!("({})", render_expr_at(&receiver, 2))
                                    }
                                    _ => render_expr_at(&receiver, 2),
                                };
                                let target = if receiver_str.is_empty() {
                                    method
                                } else {
                                    format!("{receiver_str}.{method}")
                                };
                                let invoke = Expression::Invoke {
                                    target,
                                    args,
                                    ret: descriptor_ret(&desc),
                                };
                                if desc.ends_with(")V") {
                                    self.emit(Statement::Expression(invoke));
                                } else {
                                    self.push(invoke);
                                }
                            }
                        }
                    }
                }
            }

            // â”€â”€ Fields â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Field { opcode, cp_index } => {
                let (class, field, desc) = cp_field_ref(self.pool, *cp_index);
                // Nested holder classes render canonically
                // (`ReflectionAccessFilter.FilterResult.ALLOW`), not in
                // binary `$` form.
                let short = crate::ast::normalize_nested(&short_name(&class));

                match opcode {
                    0xb2 => {
                        // getstatic
                        let full = if class == self.this_class || class.is_empty() {
                            field
                        } else {
                            format!("{short}.{field}")
                        };
                        self.push(Expression::Local(full));
                    }
                    0xb3 => {
                        // putstatic
                        let val = self.pop();
                        let val = coerce_bool_literal(val, &desc);
                        let full = if class == self.this_class || class.is_empty() {
                            field
                        } else {
                            format!("{short}.{field}")
                        };
                        if contains_empty_stack(&val) {
                            self.emit(Statement::Expression(Expression::Unknown(format!(
                                "/* unreconstructable putstatic {full} */"
                            ))));
                        } else {
                            self.emit(Statement::Assign {
                                target: full,
                                value: val,
                            });
                        }
                    }
                    0xb4 => {
                        // getfield
                        let object = self.pop();
                        self.push(Expression::FieldAccess {
                            object: Box::new(object),
                            field,
                        });
                    }
                    0xb5 => {
                        // putfield
                        let val = self.pop();
                        let val = coerce_bool_literal(val, &desc);
                        let mut object = self.pop();
                        // Fix: if receiver is not a valid reference (e.g., ConstInt from stack pollution),
                        // try to find the correct receiver from local variables based on field's class.
                        #[allow(clippy::collapsible_if)]
                        if matches!(
                            object,
                            Expression::ConstInt(_)
                                | Expression::ConstLong(_)
                                | Expression::ConstFloat(_)
                                | Expression::ConstDouble(_)
                        ) {
                            if let Some(local_expr) = self.find_local_of_class(&class) {
                                object = local_expr;
                            }
                        }
                        if contains_empty_stack(&val) || contains_empty_stack(&object) {
                            self.emit(Statement::Expression(Expression::Unknown(format!(
                                "/* unreconstructable putfield {field} */"
                            ))));
                        } else {
                            self.emit(Statement::Assign {
                                target: format!("{}.{}", render_expr(&object), field),
                                value: val,
                            });
                        }
                    }
                    _ => self.push(Expression::Unknown(format!("field#{cp_index}"))),
                }
            }

            // â”€â”€ Types â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Type { opcode, cp_index } => {
                let class = cp_class_name(self.pool, *cp_index);
                let short = short_name(&class);
                // Array descriptors (`[F`, `[[Ljava/lang/String;`) need full
                // decoding; plain refs just shorten.
                let raw = cp_raw_class(self.pool, *cp_index);
                let display = if raw.trim_start().starts_with('[') {
                    decode_type_descriptor(&raw)
                } else {
                    short.clone()
                };

                match opcode {
                    0xbb => self.push_uninit(class),
                    0xbd => {
                        let size = self.pop();
                        self.push(Expression::NewArray {
                            element_type: display,
                            size: Box::new(size),
                        });
                    }
                    0xc0 => {
                        let val = self.pop();
                        // Elide provably redundant checkcasts the way
                        // CFR/Vineflower do via dataflow (subset we can prove
                        // locally): stacked identical casts collapse, `new`
                        // needs no cast to its own type, and a call whose
                        // uniquely-resolved concrete return already matches
                        // needs none either. Anything else is kept.
                        match elide_redundant_cast(self.pool, &val, &class) {
                            Some(replacement) => self.push(replacement),
                            None => self.push(Expression::Cast {
                                target_type: display,
                                expr: Box::new(val),
                            }),
                        }
                    }
                    0xc1 => {
                        let val = self.pop();
                        self.push(Expression::InstanceOf {
                            expr: Box::new(val),
                            target_type: display,
                        });
                    }
                    _ => self.push(Expression::Unknown(format!("type#{cp_index}"))),
                }
            }

            InstructionKind::NewArray(kind) => {
                let type_name = match kind {
                    4 => "boolean",
                    5 => "char",
                    6 => "float",
                    7 => "double",
                    8 => "byte",
                    9 => "short",
                    10 => "int",
                    11 => "long",
                    _ => "?",
                };
                let size = self.pop();
                self.push(Expression::NewArray {
                    element_type: type_name.to_string(),
                    size: Box::new(size),
                });
            }
            InstructionKind::MultiANewArray {
                cp_index,
                dimensions,
            } => {
                let raw = cp_raw_class(self.pool, *cp_index);
                let (base, _) = split_array_descriptor(&raw);
                let mut sizes = Vec::new();
                for _ in 0..*dimensions {
                    sizes.push(render_expr(&self.pop()));
                }
                sizes.reverse();
                let size_str = sizes.join("][");
                self.push(Expression::Unknown(format!("new {base}[{size_str}]")));
            }

            // â”€â”€ Misc â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
            InstructionKind::Wide => {}
            InstructionKind::Throw => {
                let val = self.pop();
                self.emit(Statement::Expression(Expression::Unknown(format!(
                    "throw {}",
                    render_expr(&val)
                ))));
            }
            InstructionKind::MonitorEnter => {
                let lock = self.pop();
                self.emit(Statement::Monitor {
                    enter: true,
                    lock: Box::new(lock),
                });
            }
            InstructionKind::MonitorExit => {
                let lock = self.pop();
                self.emit(Statement::Monitor {
                    enter: false,
                    lock: Box::new(lock),
                });
            }
            InstructionKind::ArrayLength => {
                let arr = self.pop();
                self.push(Expression::FieldAccess {
                    object: Box::new(arr),
                    field: "length".to_string(),
                });
            }
            InstructionKind::Unknown(opcode) => {
                self.emit(Statement::Expression(Expression::Unknown(format!(
                    "/* unknown opcode 0x{opcode:02x} */"
                ))));
            }
            InstructionKind::Malformed { opcode, reason, .. } => {
                self.emit(Statement::Expression(Expression::Unknown(format!(
                    "/* malformed 0x{:02x}: {} */",
                    opcode.unwrap_or(0),
                    reason
                ))));
            }
        }
    }
}

// â”€â”€â”€ Helpers â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
