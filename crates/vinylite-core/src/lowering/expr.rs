use super::*;

/// True when evaluating `expr` can have side effects (method calls,
/// allocations, assignments), so a discarded value must still be
/// rendered as a statement. Pure loads/constants are safe to drop.
pub(crate) fn expr_has_side_effects(expr: &Expression) -> bool {
    match expr {
        Expression::Invoke { .. } => true,
        Expression::New { .. } => true,
        Expression::NewArray { .. } => true,
        Expression::Concat { .. } | Expression::Lambda { .. } => true,
        Expression::Binary { left, right, .. } => {
            expr_has_side_effects(left) || expr_has_side_effects(right)
        }
        Expression::Unary { operand, .. } => expr_has_side_effects(operand),
        Expression::Cast { expr, .. } => expr_has_side_effects(expr),
        Expression::InstanceOf { expr, .. } => expr_has_side_effects(expr),
        Expression::Ternary { .. } => true,
        _ => false,
    }
}

pub(crate) fn contains_empty_stack(expr: &Expression) -> bool {
    match expr {
        Expression::Unknown(text) => text.contains("empty_stack"),
        Expression::FieldAccess { object, .. } => contains_empty_stack(object),
        Expression::Invoke { args, .. } => args.iter().any(contains_empty_stack),
        Expression::Concat { parts, .. } => parts.iter().any(contains_empty_stack),
        _ => false,
    }
}

pub(crate) fn is_noise(expr: &Expression) -> bool {
    match expr {
        Expression::This
        | Expression::Super
        | Expression::ConstNull
        | Expression::ConstInt(_)
        | Expression::ConstLong(_)
        | Expression::ConstFloat(_)
        | Expression::ConstDouble(_)
        | Expression::ConstString(_) => true,
        Expression::New { args, .. } if args.is_empty() => true,
        Expression::Unknown(text) if text.contains("empty_stack") => true,
        Expression::FieldAccess { object, .. } if contains_empty_stack(object) => true,
        _ => false,
    }
}

pub(crate) fn is_unary_arith(opcode: u8) -> bool {
    (0x74..=0x77).contains(&opcode)
}

pub(crate) fn arith_binary_op(opcode: u8) -> BinaryOp {
    match opcode {
        0x60..=0x63 => BinaryOp::Add,
        0x64..=0x67 => BinaryOp::Sub,
        0x68..=0x6b => BinaryOp::Mul,
        0x6c..=0x6f => BinaryOp::Div,
        0x70..=0x73 => BinaryOp::Rem,
        0x78..=0x79 => BinaryOp::Shl,
        0x7a..=0x7b => BinaryOp::Shr,
        0x7c..=0x7d => BinaryOp::Ushr,
        0x7e..=0x7f => BinaryOp::And,
        0x80..=0x81 => BinaryOp::Or,
        0x82..=0x83 => BinaryOp::Xor,
        _ => BinaryOp::Add,
    }
}

pub(crate) fn convert_type(opcode: u8) -> &'static str {
    match opcode {
        0x85 => "long",
        0x86 => "float",
        0x87 => "double",
        0x88 => "int",
        0x89 => "float",
        0x8a => "double",
        0x8b => "int",
        0x8c => "long",
        0x8d => "double",
        0x8e => "int",
        0x8f => "long",
        0x90 => "float",
        0x91 => "byte",
        0x92 => "char",
        0x93 => "short",
        _ => "int",
    }
}

/// Normalize a type name for checkcast-redundancy comparison: field
/// descriptors, slashes and dotted forms unify (`Ljava/io/File;`,
/// `java/io/File`, `java.io.File` → `java.io.File`); short names stay
/// short and compare short.
pub(crate) fn normalize_cast_type(raw: &str) -> String {
    let raw = raw.trim();
    if raw.starts_with('[') {
        let dims = raw.bytes().take_while(|&b| b == b'[').count();
        let mut inner = &raw[dims..];
        if inner.starts_with('L') && inner.ends_with(';') && inner.len() >= 2 {
            inner = &inner[1..inner.len() - 1];
        }
        let mut dotted = inner.replace('/', ".");
        for _ in 0..dims {
            dotted.push_str("[]");
        }
        return dotted;
    }
    let mut s = raw.to_string();
    if s.starts_with('L') && s.ends_with(';') && s.contains('/') {
        s = s[1..s.len() - 1].to_string();
    }
    s.replace('/', ".")
}

pub(crate) fn short_cast_name(normalized: &str) -> &str {
    normalized.rsplit('.').next().unwrap_or(normalized)
}

/// Concrete return type (normalized) for `ClassShort.method` when the
/// constant pool resolves it to exactly one distinct return descriptor.
/// Overloads with different returns, generics (`TT;`, `Object`) and
/// unknown shapes decline by yielding `None`.
pub(crate) fn unique_method_return(pool: &Pool, class_short: &str, method: &str) -> Option<String> {
    use std::collections::HashSet;
    let mut returns = HashSet::new();
    for (index, entry) in pool.iter().enumerate() {
        let is_method = matches!(
            entry,
            Recoverable::Present(ConstantPoolEntry::MethodRef { .. })
                | Recoverable::Present(ConstantPoolEntry::InterfaceMethodRef { .. })
        );
        if !is_method {
            continue;
        }
        let (class, name, descriptor) = cp_method_ref(pool, index as u16);
        if short_name(&class) != class_short || name != method {
            continue;
        }
        let ret = descriptor.split(')').nth(1).unwrap_or("");
        if ret.is_empty() {
            continue;
        }
        returns.insert(normalize_cast_type(ret));
    }
    if returns.len() == 1 {
        returns.into_iter().next()
    } else {
        None
    }
}

/// Prove a `checkcast` redundant without full dataflow, or return `None`.
/// Sound for loadable input: stacked identical casts collapse, `new`
/// needs no cast to its own type, and a call whose uniquely-resolved
/// concrete return already matches needs none either. Anything else
/// (subtype relations need a hierarchy, generics need inference) is kept.
pub(crate) fn elide_redundant_cast(
    pool: &Pool,
    operand: &Expression,
    cast_raw_name: &str,
) -> Option<Expression> {
    let want = normalize_cast_type(cast_raw_name);
    let want_short = short_cast_name(&want).to_string();
    match operand {
        Expression::Cast { target_type, expr } => {
            if short_cast_name(&normalize_cast_type(target_type)) == want_short {
                return Some((**expr).clone());
            }
            None
        }
        Expression::New { class, .. } => {
            if short_cast_name(&normalize_cast_type(class)) == want_short {
                return Some(operand.clone());
            }
            None
        }
        Expression::Invoke { target, .. } => {
            let (class_short, method) = match target.rsplit_once('.') {
                Some((c, m)) => (c, m),
                None => return None,
            };
            if class_short.is_empty() || method.is_empty() {
                return None;
            }
            match unique_method_return(pool, class_short, method) {
                Some(ret) if short_cast_name(&ret) == want_short => Some(operand.clone()),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(crate) fn make_if_cond(opcode: u8, stack: &mut Vec<StackValue>) -> Expression {
    let pop = |stack: &mut Vec<StackValue>| -> Expression {
        match stack.pop() {
            Some(StackValue::Expr(e)) => e,
            Some(StackValue::UninitNew { class }) => Expression::New {
                class: short_name(&class),
                args: vec![],
            },
            None => Expression::Unknown("/* empty_stack */".to_string()),
        }
    };

    match opcode {
        0x99 => {
            // ifeq: jump if == 0 → if (!expr)
            let v = pop(stack);
            Expression::Unary {
                op: UnaryOp::Not,
                operand: Box::new(v),
            }
        }
        0x9a => {
            // ifne: jump if != 0 → if (expr)
            pop(stack)
        }
        0x9b => {
            let v = pop(stack);
            Expression::Binary {
                left: Box::new(v),
                op: BinaryOp::Lt,
                right: Box::new(Expression::ConstInt(0)),
            }
        }
        0x9c => {
            let v = pop(stack);
            Expression::Binary {
                left: Box::new(v),
                op: BinaryOp::Ge,
                right: Box::new(Expression::ConstInt(0)),
            }
        }
        0x9d => {
            let v = pop(stack);
            Expression::Binary {
                left: Box::new(v),
                op: BinaryOp::Gt,
                right: Box::new(Expression::ConstInt(0)),
            }
        }
        0x9e => {
            let v = pop(stack);
            Expression::Binary {
                left: Box::new(v),
                op: BinaryOp::Le,
                right: Box::new(Expression::ConstInt(0)),
            }
        }
        0x9f => {
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Eq,
                right: Box::new(r),
            }
        }
        0xa0 => {
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Ne,
                right: Box::new(r),
            }
        }
        0xa1 => {
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Lt,
                right: Box::new(r),
            }
        }
        0xa2 => {
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Ge,
                right: Box::new(r),
            }
        }
        0xa3 => {
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Gt,
                right: Box::new(r),
            }
        }
        0xa4 => {
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Le,
                right: Box::new(r),
            }
        }
        0xc6 => {
            // ifnull → if (expr == null)
            let v = pop(stack);
            Expression::Binary {
                left: Box::new(v),
                op: BinaryOp::Eq,
                right: Box::new(Expression::ConstNull),
            }
        }
        0xc7 => {
            // ifnonnull → if (expr != null)
            let v = pop(stack);
            Expression::Binary {
                left: Box::new(v),
                op: BinaryOp::Ne,
                right: Box::new(Expression::ConstNull),
            }
        }
        0xa5 => {
            // if_acmpeq: reference equality (enums, `==` on objects)
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Eq,
                right: Box::new(r),
            }
        }
        0xa6 => {
            // if_acmpne: reference inequality
            let r = pop(stack);
            let l = pop(stack);
            Expression::Binary {
                left: Box::new(l),
                op: BinaryOp::Ne,
                right: Box::new(r),
            }
        }
        _ => Expression::Unknown("/* cond */".to_string()),
    }
}

pub(crate) fn render_expr(expr: &Expression) -> String {
    crate::ast::render_expression_pub(expr)
}

pub(crate) fn render_expr_at(expr: &Expression, indent: usize) -> String {
    crate::ast::render_expression_at_pub(expr, indent)
}

pub(crate) fn cast_boolean_args(args: &mut [Expression], param_types: &[String]) {
    for (arg, ty) in args.iter_mut().zip(param_types.iter()) {
        if ty == "boolean" {
            coerce_bool_literal_in_place(arg);
        }
    }
}

/// Rewrite `0`/`1` integer constants as `false`/`true` when the target
/// type is boolean (javac encodes booleans as ints in bytecode).
pub(crate) fn coerce_bool_literal(val: Expression, field_desc: &str) -> Expression {
    if field_desc == "Z"
        && let Expression::ConstInt(v) = val
    {
        return Expression::Unknown(if v == 0 {
            "false".to_string()
        } else {
            "true".to_string()
        });
    }
    val
}

pub(crate) fn coerce_bool_literal_in_place(arg: &mut Expression) {
    if let Expression::ConstInt(v) = arg {
        let v = *v;
        *arg = Expression::Unknown(if v == 0 {
            "false".to_string()
        } else {
            "true".to_string()
        });
    }
}

/// True when a raw method descriptor declares a boolean return (`()Z` and
/// friends). Malformed descriptors simply don't match.
pub(crate) fn method_returns_boolean(method_descriptor: &str) -> bool {
    method_descriptor.split(')').nth(1) == Some("Z")
}

/// Rewrite `return 0;`/`return 1;` to `return false;`/`return true;` in a
/// boolean-returning method, descending into ternary arms (`c ? 0 : 1`).
/// Anything else (arithmetic, calls, lambda bodies) is left alone:
/// only literals in return position have a provable mapping.
pub(crate) fn coerce_bool_return_expr(expr: &mut Expression) {
    match expr {
        Expression::ConstInt(0) => *expr = Expression::Unknown("false".to_string()),
        Expression::ConstInt(1) => *expr = Expression::Unknown("true".to_string()),
        Expression::Ternary {
            then_expr,
            else_expr,
            ..
        } => {
            coerce_bool_return_expr(then_expr);
            coerce_bool_return_expr(else_expr);
        }
        _ => {}
    }
}

pub(crate) fn coerce_boolean_returns(stmts: &mut [Statement]) {
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::Return(Some(value)) => coerce_bool_return_expr(value),
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                coerce_boolean_returns(then_body);
                if let Some(eb) = else_body {
                    coerce_boolean_returns(eb);
                }
            }
            Statement::While { body, .. }
            | Statement::Synchronized { body, .. }
            | Statement::ForEach { body, .. } => coerce_boolean_returns(body),
            Statement::For {
                init, update, body, ..
            } => {
                coerce_boolean_returns(init);
                coerce_boolean_returns(update);
                coerce_boolean_returns(body);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    coerce_boolean_returns(&mut arm.body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                finally_body,
                ..
            } => {
                coerce_boolean_returns(try_body);
                coerce_boolean_returns(catch_body);
                if let Some(fin) = finally_body {
                    coerce_boolean_returns(fin);
                }
            }
            _ => {}
        }
    }
}

/// Fold pre-indy string concatenation: `new StringBuilder().append(a)`
/// accumulates into `Concat`, and a terminating `.toString()` folds the
/// parts into an `a + b` chain. Returns `None` for anything else (normal
/// invoke handling applies). `appendCodePoint` and multi-arg appends are
/// deliberately excluded (different semantics than `+`).
pub(crate) fn try_fold_builder_call(
    class: &str,
    method: &str,
    desc: &str,
    receiver: &Expression,
    args: &mut [Expression],
) -> Option<Expression> {
    if method == "append" && args.len() == 1 {
        let (builder, mut parts) = match receiver {
            Expression::New {
                class: new_class,
                args: new_args,
            } => {
                if new_class != "StringBuilder" && new_class != "StringBuffer" {
                    return None;
                }
                // `class` here is the dotted owner from the constant pool;
                // require java.lang to avoid user classes with the same name.
                if class != "java.lang.StringBuilder" && class != "java.lang.StringBuffer" {
                    return None;
                }
                let init = match new_args.as_slice() {
                    [] => None,
                    [Expression::ConstString(s)] => Some(Expression::ConstString(s.clone())),
                    [Expression::ConstInt(_)] => None, // capacity hint
                    _ => return None,
                };
                (short_name(class), init.into_iter().collect())
            }
            Expression::Concat { builder, parts } => (builder.clone(), parts.clone()),
            _ => return None,
        };
        // `append(boolean)` arrives as `iconst_0/1`: coerce via descriptor.
        let (params, _) = parse_descriptor(desc);
        cast_boolean_args(args, &params);
        parts.push(args[0].clone());
        Some(Expression::Concat { builder, parts })
    } else if method == "toString" && args.is_empty() {
        if let Expression::Concat { parts, .. } = receiver {
            if parts.is_empty() {
                return Some(Expression::ConstString(String::new()));
            }
            let mut iter = parts.iter().cloned();
            let mut acc = iter.next()?;
            for part in iter {
                acc = Expression::Binary {
                    left: Box::new(acc),
                    op: BinaryOp::Add,
                    right: Box::new(part),
                };
            }
            Some(acc)
        } else {
            None
        }
    } else {
        None
    }
}

// Structured control flow reconstruction

/// Negate a guard condition: when guard is TRUE, skip body.
/// So we negate to get "when to run" logic.
pub(crate) fn negate_guard_cond(cond: Expression) -> Expression {
    match cond {
        // !expr → expr (unwrap double negation)
        Expression::Unary {
            op: UnaryOp::Not,
            operand,
        } => *operand,
        // expr == null → expr != null
        Expression::Binary {
            left,
            op: BinaryOp::Eq,
            right,
        } if matches!(right.as_ref(), Expression::ConstNull) => Expression::Binary {
            left,
            op: BinaryOp::Ne,
            right,
        },
        // anything else → !(anything)
        other => Expression::Unary {
            op: UnaryOp::Not,
            operand: Box::new(other),
        },
    }
}
