use super::*;

pub(crate) fn restructure_control_flow(
    offset_stmts: Vec<(usize, Statement)>,
    if_targets: &HashMap<usize, usize>,
    switches: &[SwitchStub],
) -> Vec<(usize, Statement)> {
    let mut result = offset_stmts;

    // 0. Reconstruct switch statements (before loops/ifs so arm bodies
    //    still carry raw offsets; recursion structures nested content).
    fold_switches(&mut result, if_targets, switches);

    // 1. Reconstruct while loops (backward gotos)
    let mut i = 0;
    while i < result.len() {
        if let Statement::Expression(Expression::Unknown(ref text)) = result[i].1
            && let Some(target_str) = text.strip_prefix("@goto ")
            && let Ok(target_offset) = target_str.parse::<usize>()
        {
            let current_offset = result[i].0;
            if target_offset < current_offset {
                // Backward goto found! This is the end of a loop.
                // Find the start of the loop: the statement with the largest offset <= target_offset
                let start_idx = result
                    .iter()
                    .rposition(|(off, _)| *off <= target_offset)
                    .unwrap_or(0);

                // The If condition might be at start_idx or start_idx+1
                // Pattern 1: If is at start_idx (while loop)
                // Pattern 2: Setup stmts, then If at start_idx+1 (iterator pattern)
                let if_idx = if matches!(
                    &result[start_idx].1,
                    Statement::If { then_body, else_body, .. }
                    if then_body.is_empty() && else_body.is_none()
                ) {
                    Some(start_idx)
                } else if start_idx + 1 < result.len()
                    && matches!(
                        &result[start_idx + 1].1,
                        Statement::If { then_body, else_body, .. }
                        if then_body.is_empty() && else_body.is_none()
                    )
                {
                    Some(start_idx + 1)
                } else {
                    None
                };

                if let Some(if_idx) = if_idx {
                    // Extract condition (its jump target is unused here).
                    let cond = if let Statement::If { ref condition, .. } = result[if_idx].1 {
                        condition.clone()
                    } else {
                        unreachable!()
                    };

                    // Keep (offset, statement) pairs so nested control flow
                    // can be structured recursively with offset lookups intact.
                    // The body spans if_idx + 1 .. i (the backward goto).
                    let body: Vec<(usize, Statement)> = result[if_idx + 1..i].to_vec();

                    // Structure the loop body (nested ifs, switches, loops)
                    // before wrapping it into the While statement. The trailing
                    // backward goto itself is dropped by the recursion.
                    let body: Vec<Statement> = restructure_control_flow(body, if_targets, switches)
                        .into_iter()
                        .map(|(_, s)| s)
                        .collect();

                    // Replace the If with a While
                    // The If condition jumps OUT of the loop when true.
                    // So the while condition is the negation of the If condition.
                    // But if the If condition is already a Not, we can unwrap it.
                    let while_cond = if let Expression::Unary {
                        op: UnaryOp::Not,
                        operand,
                    } = cond
                    {
                        *operand
                    } else {
                        Expression::Unary {
                            op: UnaryOp::Not,
                            operand: Box::new(cond),
                        }
                    };

                    result[if_idx].1 = Statement::While {
                        condition: while_cond,
                        body,
                    };

                    // Remove the consumed statements (from if_idx + 1 to i inclusive)
                    result.drain(if_idx + 1..=i);

                    // Reset i to process the new structure
                    i = start_idx;
                    continue;
                }
            }
        }
        i += 1;
    }

    // 2. Reconstruct if/else and guard clauses.
    // `if_targets` is already offset-keyed, so it stays valid across drains.
    let current_targets: &HashMap<usize, usize> = if_targets;

    let mut i = 0;
    while i < result.len() {
        let stmt_offset = result[i].0;
        let is_empty_if = matches!(
            &result[i].1,
            Statement::If { then_body, else_body, .. }
            if then_body.is_empty() && else_body.is_none()
        );
        let has_target = current_targets.contains_key(&stmt_offset);

        if is_empty_if && has_target {
            let target_offset = current_targets[&stmt_offset];
            let cond = if let Statement::If { ref condition, .. } = result[i].1 {
                condition.clone()
            } else {
                unreachable!()
            };

            let target_idx = result
                .iter()
                .position(|(off, _)| *off >= target_offset)
                .unwrap_or(result.len());

            if target_idx <= i + 1 {
                i += 1;
                continue;
            }

            // Look for @goto marker between i+1 and target_idx
            let goto_pos = (i + 1..target_idx).find(|&j| {
                matches!(
                    &result[j].1,
                    Statement::Expression(Expression::Unknown(text))
                    if text.starts_with("@goto ")
                )
            });

            if let Some(g) = goto_pos {
                // if/else pattern — the goto is the early exit from the then-body
                let goto_target =
                    if let Statement::Expression(Expression::Unknown(ref text)) = result[g].1 {
                        text.strip_prefix("@goto ")
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(0)
                    } else {
                        0
                    };

                // Bytecode pattern: `if CONDITION goto TARGET; code_A; goto END; TARGET: code_B`
                // `if CONDITION goto TARGET` jumps when TRUE — code_A runs when FALSE.
                // So code_A = else body, code_B = then body.
                // The then body spans g+1 .. else_end (the join point of the
                // early-exit goto), NOT .. target_idx: statements are keyed by
                // their *last* instruction offset, so the first then-statement
                // can carry an offset >= TARGET (its load sequence starts
                // before TARGET but its statement offset lands after).
                let else_end = result
                    .iter()
                    .position(|(off, _)| *off >= goto_target)
                    .unwrap_or(result.len());

                // Degenerate ranges (empty else arm, join before branch start,
                // or a goto landing inside the else sequence) mean this does
                // not match the expected if/else shape: bail out safely.
                if else_end <= g + 1 || else_end > result.len() {
                    i += 1;
                    continue;
                }

                let else_raw: Vec<(usize, Statement)> = result[i + 1..g].to_vec();
                let then_raw: Vec<(usize, Statement)> = result[g + 1..else_end].to_vec();

                // Structure both arms recursively (nested ifs/switches/loops).
                let then_body: Vec<Statement> =
                    restructure_control_flow(then_raw, if_targets, switches)
                        .into_iter()
                        .map(|(_, s)| s)
                        .collect();
                let else_body_stmts: Vec<Statement> =
                    restructure_control_flow(else_raw, if_targets, switches)
                        .into_iter()
                        .map(|(_, s)| s)
                        .collect();

                result[i].1 = Statement::If {
                    condition: cond,
                    then_body,
                    else_body: if else_body_stmts.is_empty() {
                        None
                    } else {
                        Some(else_body_stmts)
                    },
                };

                let remove_end = target_idx.max(else_end);
                let drain_start = i + 1;
                if drain_start < result.len() && drain_start < remove_end {
                    let drain_end = remove_end.min(result.len());
                    result.drain(drain_start..drain_end);
                }
            } else {
                // Guard clause pattern — check for nested guards
                // Guard condition: when TRUE, skip body. Negate for "when to run" logic.
                let mut combined_cond = negate_guard_cond(cond);
                let mut body_start = i + 1;

                while body_start < target_idx {
                    let body_offset = result[body_start].0;
                    let bt = current_targets.get(&body_offset).copied();
                    if let Statement::If {
                        condition: ref inner_cond,
                        then_body: ref inner_then,
                        else_body: ref inner_else,
                    } = result[body_start].1
                        && inner_then.is_empty()
                        && inner_else.is_none()
                        && bt.is_some()
                    {
                        // Merge: combined_cond = (combined_cond && negated_inner)
                        combined_cond = Expression::Binary {
                            left: Box::new(combined_cond),
                            op: BinaryOp::BoolAnd,
                            right: Box::new(negate_guard_cond(inner_cond.clone())),
                        };
                        body_start += 1;
                    } else {
                        break;
                    }
                }

                // Build then_body from the merged guard
                let then_body: Vec<Statement> = result[body_start..target_idx]
                    .iter()
                    .map(|(_, s)| s.clone())
                    .collect();

                result[i].1 = Statement::If {
                    condition: combined_cond,
                    then_body,
                    else_body: None,
                };

                if i + 1 < result.len() && i + 1 < target_idx {
                    let drain_end = target_idx.min(result.len());
                    result.drain(i + 1..drain_end);
                }
            }
        }

        // Remove surviving @goto markers
        if let Statement::Expression(Expression::Unknown(ref text)) = result[i].1
            && text.starts_with("@goto ")
        {
            result.remove(i);
            continue;
        }

        i += 1;
    }

    result
}

/// Recursively merge empty guard clauses inside all statement bodies (while, if, etc.)
pub(crate) fn merge_guards_recursive(stmts: &mut Vec<Statement>) {
    // First merge guards in this level
    merge_guard_clauses(stmts);
    // Then recurse into nested bodies
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                merge_guards_recursive(then_body);
                if let Some(body) = else_body {
                    merge_guards_recursive(body);
                }
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                merge_guards_recursive(body);
            }
            Statement::For {
                init, update, body, ..
            } => {
                for s in init.iter_mut().chain(update.iter_mut()) {
                    let mut one = vec![std::mem::replace(s, Statement::Unknown(String::new()))];
                    merge_guards_recursive(&mut one);
                    *s = one
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| Statement::Unknown(String::new()));
                }
                merge_guards_recursive(body);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    merge_guards_recursive(&mut arm.body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                merge_guards_recursive(try_body);
                merge_guards_recursive(catch_body);
            }
            _ => {}
        }
    }
}

/// Merge consecutive empty guard clauses into a single if with combined condition
pub(crate) fn merge_guard_clauses(stmts: &mut Vec<Statement>) {
    let mut i = 0;
    while i < stmts.len() {
        if let Statement::If {
            condition,
            then_body,
            else_body,
        } = &stmts[i]
            && then_body.is_empty()
            && else_body.is_none()
        {
            // This is an empty guard — merge with next guards
            let mut combined_cond = negate_guard_cond(condition.clone());
            let mut j = i + 1;
            while j < stmts.len() {
                if let Statement::If {
                    condition: inner_cond,
                    then_body: inner_then,
                    else_body: inner_else,
                } = &stmts[j]
                {
                    if inner_then.is_empty() && inner_else.is_none() {
                        combined_cond = Expression::Binary {
                            left: Box::new(combined_cond),
                            op: BinaryOp::BoolAnd,
                            right: Box::new(negate_guard_cond(inner_cond.clone())),
                        };
                        j += 1;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            if j > i + 1 {
                let body: Vec<Statement> = stmts.drain(i + 1..j).collect();
                stmts[i] = Statement::If {
                    condition: combined_cond,
                    then_body: body,
                    else_body: None,
                };
            }
        }
        i += 1;
    }
}

/// Recursively remove @goto markers from all statement bodies.
/// Leftover `@switch N` placeholders (bailed-out switches) become comments
/// so they never render as invalid Java.
pub(crate) fn remove_goto_markers(stmts: &mut Vec<Statement>) {
    stmts.retain(|s| !matches!(s, Statement::Expression(Expression::Unknown(text)) if text.starts_with("@goto ")));
    for stmt in stmts.iter_mut() {
        if let Statement::Expression(Expression::Unknown(text)) = stmt
            && let Some(off) = text.strip_prefix("@switch ")
        {
            *text = format!("/* unreconstructed switch at {off} */");
        }
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                remove_goto_markers(then_body);
                if let Some(body) = else_body {
                    remove_goto_markers(body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                remove_goto_markers(try_body);
                remove_goto_markers(catch_body);
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                remove_goto_markers(body);
            }
            Statement::For {
                init, update, body, ..
            } => {
                for s in init.iter_mut().chain(update.iter_mut()) {
                    let mut one = vec![std::mem::replace(s, Statement::Unknown(String::new()))];
                    remove_goto_markers(&mut one);
                    *s = one
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| Statement::Unknown(String::new()));
                }
                remove_goto_markers(body);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    remove_goto_markers(&mut arm.body);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn is_const_true(expr: &Expression) -> bool {
    matches!(expr, Expression::ConstInt(v) if *v != 0)
        || matches!(expr, Expression::Unknown(s) if s == "true")
}

pub(crate) fn is_const_false(expr: &Expression) -> bool {
    matches!(expr, Expression::ConstInt(0))
        || matches!(expr, Expression::Unknown(s) if s == "false")
}

/// Drop unreachable code under constant conditions: `if (0)` keeps only the
/// else-branch, `if (1)` keeps only the then-branch, `while (0)` vanishes,
/// `while (1)` becomes `while (true)`. Cleans up opaque predicates and
/// folding residue the way CFR does.
pub(crate) fn remove_dead_branches(stmts: &mut Vec<Statement>) {
    let mut out: Vec<Statement> = Vec::with_capacity(stmts.len());
    for stmt in stmts.drain(..) {
        match stmt {
            Statement::If {
                condition,
                mut then_body,
                mut else_body,
            } => {
                remove_dead_branches(&mut then_body);
                if let Some(eb) = else_body.as_mut() {
                    remove_dead_branches(eb);
                }
                if is_const_false(&condition) {
                    out.extend(else_body.unwrap_or_default());
                } else if is_const_true(&condition) {
                    out.extend(then_body);
                } else {
                    out.push(Statement::If {
                        condition,
                        then_body,
                        else_body,
                    });
                }
            }
            Statement::For {
                mut init,
                condition,
                mut update,
                mut body,
            } => {
                remove_dead_branches(&mut init);
                remove_dead_branches(&mut update);
                remove_dead_branches(&mut body);
                out.push(Statement::For {
                    init,
                    condition,
                    update,
                    body,
                });
            }
            Statement::While {
                condition,
                mut body,
            } => {
                remove_dead_branches(&mut body);
                if is_const_false(&condition) {
                    // Dead loop — drop it entirely.
                } else if is_const_true(&condition) {
                    out.push(Statement::While {
                        condition: Expression::Unknown("true".to_string()),
                        body,
                    });
                } else {
                    out.push(Statement::While { condition, body });
                }
            }
            Statement::Synchronized { lock, mut body } => {
                remove_dead_branches(&mut body);
                out.push(Statement::Synchronized { lock, body });
            }
            Statement::Switch {
                discriminant,
                mut arms,
            } => {
                for arm in arms.iter_mut() {
                    remove_dead_branches(&mut arm.body);
                }
                out.push(Statement::Switch { discriminant, arms });
            }
            Statement::ForEach {
                var_type,
                var_name,
                collection,
                mut body,
            } => {
                remove_dead_branches(&mut body);
                out.push(Statement::ForEach {
                    var_type,
                    var_name,
                    collection,
                    body,
                });
            }
            Statement::TryCatch {
                mut try_body,
                catch_type,
                catch_var,
                mut catch_body,
                ..
            } => {
                remove_dead_branches(&mut try_body);
                remove_dead_branches(&mut catch_body);
                out.push(Statement::TryCatch {
                    try_body,
                    catch_type,
                    catch_var,
                    catch_body,
                    resources: vec![],
                    finally_body: None,
                });
            }
            other => out.push(other),
        }
    }
    *stmts = out;
}

/// True when `expr` can stand bare as a Java `if` condition: comparisons,
/// boolean logic, boolean-assumed locals/invokes/field reads.
///
/// `numeric_locals` names the locals the forward analysis positively typed as
/// integral; those can never stand bare (`if (p)` over an `int` is invalid
/// Java) and must be wrapped in an explicit `!= 0`.
pub(crate) fn is_boolean_shaped(
    expr: &Expression,
    numeric_locals: &std::collections::HashSet<String>,
) -> bool {
    match expr {
        Expression::Binary { op, .. } => matches!(
            op,
            BinaryOp::Lt
                | BinaryOp::Gt
                | BinaryOp::Le
                | BinaryOp::Ge
                | BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::BoolAnd
                | BinaryOp::BoolOr
        ),
        Expression::Unary {
            op: UnaryOp::Not,
            operand,
        } => is_boolean_shaped(operand, numeric_locals),
        Expression::InstanceOf { .. } => true,
        Expression::Local(name) => !numeric_locals.contains(name),
        // Known non-boolean invoke returns and `.length()`/`.size()` calls
        // are int-valued: `x != 0` against them is a real comparison.
        Expression::Invoke { target, ret, .. } => match ret {
            Some(ret) => ret == "boolean" || ret == "java.lang.Boolean",
            None => !matches!(target.rsplit('.').next(), Some("length" | "size")),
        },
        // Array `.length` and numeric own-class fields are int-valued:
        // `!this.stackSize` (from ifeq) must become `this.stackSize == 0`.
        Expression::FieldAccess { field, .. } => {
            field != "length" && !numeric_locals.contains(&format!("fld:{field}"))
        }
        _ => false,
    }
}

/// Recurse through `&&`/`||` and rewrite only `!(arithmetic)` leaves
/// via the full ensure logic.
fn ensure_not_arith_leaf(
    expr: &mut Expression,
    numeric_locals: &std::collections::HashSet<String>,
) {
    match expr {
        Expression::Binary {
            op: BinaryOp::BoolAnd | BinaryOp::BoolOr,
            left,
            right,
        } => {
            ensure_not_arith_leaf(left, numeric_locals);
            ensure_not_arith_leaf(right, numeric_locals);
        }
        Expression::Unary {
            op: UnaryOp::Not,
            operand,
        } if matches!(
            operand.as_ref(),
            Expression::Binary {
                op: BinaryOp::Add
                    | BinaryOp::Sub
                    | BinaryOp::Mul
                    | BinaryOp::Div
                    | BinaryOp::Rem
                    | BinaryOp::And
                    | BinaryOp::Or
                    | BinaryOp::Xor
                    | BinaryOp::Shl
                    | BinaryOp::Shr
                    | BinaryOp::Ushr,
                ..
            }
        ) =>
        {
            ensure_boolean_condition(expr, numeric_locals);
        }
        _ => {}
    }
}

/// Wrap a non-boolean condition into an explicit `!= 0` (or `== 0` when it
/// is a negation), so the rendered source is valid Java.
pub(crate) fn ensure_boolean_condition(
    expr: &mut Expression,
    numeric_locals: &std::collections::HashSet<String>,
) {
    // Descend into conjunctions/disjunctions ONLY as far as
    // `!`-over-arithmetic leaves (`!(value - MIN_VALUE)`, from
    // lcmp+ifeq): they hide below boolean-shaped `&&`/`||` nodes.
    // Other leaves keep the historical no-touch behavior (numeric
    // attribution for locals can be slot-stale).
    if matches!(
        expr,
        Expression::Binary {
            op: BinaryOp::BoolAnd | BinaryOp::BoolOr,
            ..
        }
    ) {
        let Expression::Binary { left, right, .. } = expr else {
            return;
        };
        ensure_not_arith_leaf(left, numeric_locals);
        ensure_not_arith_leaf(right, numeric_locals);
        return;
    }
    if is_boolean_shaped(expr, numeric_locals) {
        return;
    }
    if let Expression::Unary {
        op: UnaryOp::Not,
        operand,
    } = expr
    {
        // `!X` over a non-boolean X is also invalid Java: rewrite to `X == 0`.
        let inner = std::mem::replace(operand.as_mut(), Expression::ConstNull);
        *expr = Expression::Binary {
            left: Box::new(inner),
            op: BinaryOp::Eq,
            right: Box::new(Expression::ConstInt(0)),
        };
        return;
    }
    let inner = std::mem::replace(expr, Expression::ConstNull);
    *expr = Expression::Binary {
        left: Box::new(inner),
        op: BinaryOp::Ne,
        right: Box::new(Expression::ConstInt(0)),
    };
}

/// Apply `ensure_boolean_condition` to every If/While condition, recursing
/// into nested bodies.
pub(crate) fn ensure_boolean_conditions_recursive(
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
                ensure_boolean_condition(condition, numeric_locals);
                ensure_boolean_conditions_recursive(then_body, numeric_locals);
                if let Some(eb) = else_body {
                    ensure_boolean_conditions_recursive(eb, numeric_locals);
                }
            }
            Statement::While { condition, body } => {
                ensure_boolean_condition(condition, numeric_locals);
                ensure_boolean_conditions_recursive(body, numeric_locals);
            }
            Statement::Synchronized { body, .. } => {
                ensure_boolean_conditions_recursive(body, numeric_locals);
            }
            Statement::For {
                init,
                update,
                condition,
                body,
                ..
            } => {
                ensure_boolean_conditions_recursive(init, numeric_locals);
                ensure_boolean_conditions_recursive(update, numeric_locals);
                if let Some(cond) = condition {
                    ensure_boolean_condition(cond, numeric_locals);
                }
                ensure_boolean_conditions_recursive(body, numeric_locals);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    ensure_boolean_conditions_recursive(&mut arm.body, numeric_locals);
                }
            }
            Statement::ForEach { body, .. } => {
                ensure_boolean_conditions_recursive(body, numeric_locals);
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                ensure_boolean_conditions_recursive(try_body, numeric_locals);
                ensure_boolean_conditions_recursive(catch_body, numeric_locals);
            }
            _ => {}
        }
    }
}

/// Extract a candidate ternary join value from an if/else pair body.
/// Returns Some((target, then_value, else_value, is_return)) when the body
/// consists solely of one assignment/decl/return of a single plain value.
pub(crate) fn ternary_join(stmts: &[Statement]) -> Option<(String, Expression, bool)> {
    let as_join = |s: &Statement| match s {
        Statement::Assign { target, value } => {
            if matches!(value, Expression::Unknown(_)) {
                None
            } else {
                Some((target.clone(), value.clone(), false))
            }
        }
        Statement::VarDecl {
            target,
            value: Some(value),
            ..
        } => Some((target.clone(), value.clone(), false)),
        Statement::Return(Some(value)) => Some((String::new(), value.clone(), true)),
        _ => None,
    };
    if stmts.len() != 1 {
        return None;
    }
    as_join(&stmts[0])
}

/// True when the expression is safe to duplicate into both ternary arms:
/// plain values, field/array reads, and invocations of whitelisted pure
///-looking shapes. Side-effecting calls are allowed only if they are the
/// sole content of the arm (they are, by ternary_join).
pub(crate) fn ternary_value_ok(expr: &Expression) -> bool {
    !matches!(expr, Expression::Unknown(_))
}

/// Deep check: does this expression already contain a ternary anywhere?
/// Deliberate readability cap — we only ever fold into a *single-level*
/// ternary (`c ? a : b` with plain arms). Anything that would nest
/// (`c ? (d ? e : f) : g`, chains, ternaries inside call args) is left as
/// explicit if/else. Lambda bodies are a separate scope and don't count:
/// they render as blocks, so a ternary inside one adds no visual nesting.
pub(crate) fn contains_ternary(expr: &Expression) -> bool {
    match expr {
        Expression::Ternary { .. } => true,
        Expression::FieldAccess { object, .. } => contains_ternary(object),
        Expression::Binary { left, right, .. } => contains_ternary(left) || contains_ternary(right),
        Expression::Unary { operand, .. } => contains_ternary(operand),
        Expression::New { args, .. } | Expression::Invoke { args, .. } => {
            args.iter().any(contains_ternary)
        }
        Expression::NewArray { size, .. } => contains_ternary(size),
        Expression::ArrayAccess { array, index } => {
            contains_ternary(array) || contains_ternary(index)
        }
        Expression::Cast { expr, .. } | Expression::InstanceOf { expr, .. } => {
            contains_ternary(expr)
        }
        Expression::Concat { parts, .. } => parts.iter().any(contains_ternary),
        Expression::Lambda { .. } => false,
        _ => false,
    }
}

/// A fold is allowed only when the resulting ternary stays single-level:
/// no ternary in the condition or either arm.
pub(crate) fn ternary_fold_ok(
    cond: &Expression,
    then_value: &Expression,
    else_value: &Expression,
) -> bool {
    !contains_ternary(cond) && !contains_ternary(then_value) && !contains_ternary(else_value)
}

/// Collapse `if (c) { x = a; } else { x = b; }` into `x = c ? a : b;`
/// (plus the implicit-else `if (c) { return a; } return b;` variant below)
/// recursively across all statement bodies.
///
/// Runs to a fixpoint: rule 1 can produce the `return` that rule 2 needs
/// (`if (a) { return n; } if (b) { return x; } else { return y; }`).
/// Folds that would nest (`a ? 1 : (b ? 2 : 3)`) are deliberately skipped
/// by `ternary_fold_ok` — chains stay as explicit if/else for readability.
/// Terminates: rule 1 never creates an `If`, rule 2 shrinks the list.
pub(crate) fn reconstruct_ternaries(stmts: &mut Vec<Statement>) {
    loop {
        let mut changed = false;
        let mut i = 0;
        while i < stmts.len() {
            // Rule 2 first: implicit else via fall-through return.
            // `if (c) { return a; } return b;` -> `return c ? a : b;`
            // Sound because the then-arm diverges (returns), so reaching the
            // second return means `c` was false — an implicit else.
            let fallthrough = match (&stmts[i], stmts.get(i + 1)) {
                (
                    Statement::If {
                        condition,
                        then_body,
                        else_body: None,
                    },
                    Some(Statement::Return(Some(b))),
                ) => match then_body.as_slice() {
                    [Statement::Return(Some(a))]
                        if a != b
                            && ternary_fold_ok(condition, a, b)
                            && ternary_value_ok(a)
                            && ternary_value_ok(b) =>
                    {
                        Some((condition.clone(), a.clone(), b.clone()))
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some((cond, a, b)) = fallthrough {
                stmts[i] = Statement::Return(Some(Expression::Ternary {
                    condition: Box::new(cond),
                    then_expr: Box::new(a),
                    else_expr: Box::new(b),
                }));
                stmts.remove(i + 1);
                changed = true;
                i += 1;
                continue;
            }

            let (then_join, else_join, cond) = {
                let Statement::If {
                    condition,
                    then_body,
                    else_body: Some(else_body),
                } = &stmts[i]
                else {
                    i += 1;
                    continue;
                };
                match (ternary_join(then_body), ternary_join(else_body)) {
                    (Some(t), Some(e)) => (t, e, condition.clone()),
                    _ => {
                        i += 1;
                        continue;
                    }
                }
            };

            let (t_target, t_value, t_ret) = then_join;
            let (e_target, e_value, e_ret) = else_join;

            // Both arms must agree on the join kind (both return or both assign
            // the same target), the values must differ (`c ? x : x` is noise
            // a human would never write) and be duplication-safe.
            if t_ret != e_ret
                || t_target != e_target
                || t_value == e_value
                || !ternary_fold_ok(&cond, &t_value, &e_value)
                || !ternary_value_ok(&t_value)
                || !ternary_value_ok(&e_value)
            {
                i += 1;
                continue;
            }

            let ternary = Expression::Ternary {
                condition: Box::new(cond),
                then_expr: Box::new(t_value),
                else_expr: Box::new(e_value),
            };
            stmts[i] = if t_ret {
                changed = true;
                Statement::Return(Some(ternary))
            } else if t_target.is_empty() {
                i += 1;
                continue;
            } else {
                changed = true;
                Statement::Assign {
                    target: t_target,
                    value: ternary,
                }
            };
            i += 1;
        }
        if !changed {
            break;
        }
    }
}

pub(crate) fn reconstruct_ternaries_recursive(stmts: &mut Vec<Statement>) {
    reconstruct_ternaries(stmts);
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                reconstruct_ternaries_recursive(then_body);
                if let Some(eb) = else_body {
                    reconstruct_ternaries_recursive(eb);
                }
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                reconstruct_ternaries_recursive(body)
            }
            Statement::For {
                init, update, body, ..
            } => {
                reconstruct_ternaries_recursive(init);
                reconstruct_ternaries_recursive(update);
                reconstruct_ternaries_recursive(body);
            }
            Statement::ForEach { body, .. } => reconstruct_ternaries_recursive(body),
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    reconstruct_ternaries_recursive(&mut arm.body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                reconstruct_ternaries_recursive(try_body);
                reconstruct_ternaries_recursive(catch_body);
            }
            _ => {}
        }
    }
}
