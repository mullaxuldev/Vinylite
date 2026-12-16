use super::*;

pub(crate) fn is_int_const(expr: &Expression, value: i32) -> bool {
    matches!(expr, Expression::ConstInt(v) if *v == value)
}

pub(crate) fn is_null_const(expr: &Expression) -> bool {
    matches!(expr, Expression::ConstNull)
}

/// Simplify a boolean condition in place. Returns true if it changed.
///
/// `numeric_locals` are locals the forward analysis positively identified as
/// integral (`I`, `J`, `C`, `B`, `S`). For those, `x == 0`/`x != 1` are real
/// integer comparisons and must NOT be collapsed into `!x`/`x` — doing so
/// yields `!p` over an `int` (invalid Java) and then poisons the boolean
/// re-typing heuristic downstream.
pub(crate) fn simplify_condition(
    expr: &mut Expression,
    numeric_locals: &std::collections::HashSet<String>,
) -> bool {
    // Post-order: simplify children first so `!(1 != 0)` folds bottom-up.
    let mut changed = match expr {
        Expression::Unary { operand, .. } => simplify_condition(operand, numeric_locals),
        Expression::Binary { left, right, .. } => {
            simplify_condition(left, numeric_locals) | simplify_condition(right, numeric_locals)
        }
        _ => false,
    };
    // Constant-fold `1 != 0`-style residue.
    if fold_const_condition(expr) {
        return true;
    }
    changed |= match expr {
        Expression::Unary {
            op: UnaryOp::Not,
            operand,
        } => {
            // !!x → x
            if let Expression::Unary {
                op: UnaryOp::Not,
                operand: inner,
            } = operand.as_mut()
            {
                let inner = std::mem::replace(inner.as_mut(), Expression::ConstNull);
                *expr = inner;
                return true;
            }
            // !(x == null) → x != null, !(x != null) → x == null
            if let Expression::Binary { left, op, right } = operand.as_mut() {
                if is_null_const(left) || is_null_const(right) {
                    let flipped = match op {
                        BinaryOp::Eq => BinaryOp::Ne,
                        BinaryOp::Ne => BinaryOp::Eq,
                        _ => return false,
                    };
                    *expr = Expression::Binary {
                        left: std::mem::replace(left, Box::new(Expression::ConstNull)),
                        op: flipped,
                        right: std::mem::replace(right, Box::new(Expression::ConstNull)),
                    };
                    return true;
                }
                // !(a < b) → a >= b (and Lt/Le/Gt/Ge/Eq/Ne flips). Covers
                // `while (!(i >= n))` → `while (i < n)`.
                // (Null comparisons handled above; float NaN edge semantics
                // differ in theory but javac emits these shapes for plain
                // negated conditions, matching CFR/Vineflower behavior.)
                let flipped = match op {
                    BinaryOp::Eq => BinaryOp::Ne,
                    BinaryOp::Ne => BinaryOp::Eq,
                    BinaryOp::Lt => BinaryOp::Ge,
                    BinaryOp::Le => BinaryOp::Gt,
                    BinaryOp::Gt => BinaryOp::Le,
                    BinaryOp::Ge => BinaryOp::Lt,
                    _ => return false,
                };
                *expr = Expression::Binary {
                    left: std::mem::replace(left, Box::new(Expression::ConstNull)),
                    op: flipped,
                    right: std::mem::replace(right, Box::new(Expression::ConstNull)),
                };
                return true;
            }
            false
        }
        Expression::Binary { left, op, right } => {
            // x == 0 → !x, x != 0 → x (int sensu boolean, never null)
            if (*op == BinaryOp::Eq || *op == BinaryOp::Ne)
                && !is_null_const(left)
                && !is_null_const(right)
            {
                let (other, is_zero, is_one) = if is_int_const(left, 0) || is_int_const(left, 1) {
                    let zero = is_int_const(left, 0);
                    (
                        std::mem::replace(right, Box::new(Expression::ConstNull)),
                        zero,
                        !zero,
                    )
                } else if is_int_const(right, 0) || is_int_const(right, 1) {
                    let zero = is_int_const(right, 0);
                    (
                        std::mem::replace(left, Box::new(Expression::ConstNull)),
                        zero,
                        !zero,
                    )
                } else {
                    return false;
                };
                // Don't rewrite genuine integer arithmetic like `(a - b) != 0`.
                if matches!(other.as_ref(), Expression::Binary { .. })
                    // A local the forward analysis typed as integral: `p == 0`
                    // / `p != 1` are real comparisons (JsonReader's `peeked`
                    // token cache), not boolean residue.
                    || matches!(
                        other.as_ref(),
                        Expression::Local(n) if numeric_locals.contains(n)
                    )
                    // A numeric own-class field (`this.stackSize == 0` must
                    // not become `!this.stackSize` over an int field).
                    || matches!(
                        other.as_ref(),
                        Expression::FieldAccess { field, .. }
                            if numeric_locals.contains(&format!("fld:{field}"))
                    )
                    // An invoke with a known non-boolean return type
                    // (`obj.size() == 0` is a real int comparison).
                    || matches!(
                        other.as_ref(),
                        Expression::Invoke {
                            ret: Some(ret), ..
                        } if ret != "boolean" && ret != "java.lang.Boolean"
                    )
                {
                    // restore
                    if is_int_const(left, 0) || is_int_const(left, 1) {
                        *right = other;
                    } else {
                        *left = other;
                    }
                    return false;
                }
                let positive = (*op == BinaryOp::Ne) == is_zero || (*op == BinaryOp::Eq) == is_one;
                *expr = if positive {
                    *other
                } else {
                    Expression::Unary {
                        op: UnaryOp::Not,
                        operand: other,
                    }
                };
                return true;
            }
            false
        }
        _ => false,
    };
    changed
}

/// Fold constant integer comparisons (`1 != 0` → true as `1`, `1 == 0` → `0`)
/// and constant negations so guards like `if (!(1 != 0))` collapse.
pub(crate) fn fold_const_condition(expr: &mut Expression) -> bool {
    match expr {
        Expression::Binary { left, op, right } => {
            if let (Expression::ConstInt(a), Expression::ConstInt(b)) =
                (left.as_ref(), right.as_ref())
            {
                let result = match op {
                    BinaryOp::Eq => a == b,
                    BinaryOp::Ne => a != b,
                    BinaryOp::Lt => a < b,
                    BinaryOp::Le => a <= b,
                    BinaryOp::Gt => a > b,
                    BinaryOp::Ge => a >= b,
                    _ => return false,
                };
                *expr = Expression::ConstInt(i32::from(result));
                return true;
            }
            false
        }
        Expression::Unary {
            op: UnaryOp::Not,
            operand,
        } => {
            if let Expression::ConstInt(v) = operand.as_ref() {
                let v = *v;
                *expr = Expression::ConstInt(if v == 0 { 1 } else { 0 });
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Apply `simplify_condition` to a fixpoint (bounded): one rewrite often
/// unlocks another (`!(flag == 0)` → `flag != 0` → `flag`). Each rule
/// strictly reduces negations/comparisons, so this terminates; the cap is
/// belt-and-braces.
pub(crate) fn simplify_condition_fixpoint(
    expr: &mut Expression,
    numeric_locals: &std::collections::HashSet<String>,
) {
    for _ in 0..8 {
        if !simplify_condition(expr, numeric_locals) {
            break;
        }
    }
}

pub(crate) fn simplify_conditions_recursive(
    stmts: &mut [Statement],
    numeric_locals: &std::collections::HashSet<String>,
) {
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                simplify_condition_fixpoint(condition, numeric_locals);
                simplify_conditions_recursive(then_body, numeric_locals);
                if let Some(eb) = else_body {
                    simplify_conditions_recursive(eb, numeric_locals);
                }
            }
            Statement::While { condition, body } => {
                simplify_condition_fixpoint(condition, numeric_locals);
                simplify_conditions_recursive(body, numeric_locals);
            }
            Statement::Synchronized { body, .. } => {
                simplify_conditions_recursive(body, numeric_locals);
            }
            Statement::For {
                init,
                update,
                condition,
                body,
                ..
            } => {
                simplify_conditions_recursive(init, numeric_locals);
                simplify_conditions_recursive(update, numeric_locals);
                if let Some(cond) = condition {
                    simplify_condition_fixpoint(cond, numeric_locals);
                }
                simplify_conditions_recursive(body, numeric_locals);
            }
            Statement::Switch { discriminant, arms } => {
                simplify_condition_fixpoint(discriminant, numeric_locals);
                for arm in arms {
                    simplify_conditions_recursive(&mut arm.body, numeric_locals);
                }
            }
            Statement::ForEach { body, .. } => simplify_conditions_recursive(body, numeric_locals),
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                simplify_conditions_recursive(try_body, numeric_locals);
                simplify_conditions_recursive(catch_body, numeric_locals);
            }
            _ => {}
        }
    }
}
