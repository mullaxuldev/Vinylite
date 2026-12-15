use super::*;

/// Remove statements after the first statement that always terminates
/// control flow (Return or Throw) on the same nesting level.
pub(crate) fn truncate_after_terminator(stmts: &mut Vec<Statement>) {
    for idx in 0..stmts.len() {
        if matches!(stmts[idx], Statement::Return(_)) {
            // A trailing Return terminates the straight-line flow. Everything
            // after it on this level is dead unless it is a catch-all any
            // region (handled elsewhere).
            stmts.truncate(idx + 1);
            return;
        }
    }
}

pub(crate) fn truncate_after_terminator_recursive(stmts: &mut Vec<Statement>) {
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                truncate_after_terminator_recursive(then_body);
                if let Some(eb) = else_body {
                    truncate_after_terminator_recursive(eb);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                finally_body,
                ..
            } => {
                truncate_after_terminator_recursive(try_body);
                truncate_after_terminator_recursive(catch_body);
                if let Some(fin) = finally_body {
                    truncate_after_terminator_recursive(fin);
                }
            }
            Statement::Synchronized { body, .. } => {
                truncate_after_terminator_recursive(body);
            }
            _ => {}
        }
    }
    truncate_after_terminator(stmts);
}

/// True when the statement is a simple self-update of `var` suitable for a
/// for-loop update clause: `var = var + n` and friends.
pub(crate) fn is_self_update(stmt: &Statement, var: &str) -> bool {
    match stmt {
        Statement::Assign { target, value } => {
            target == var
                && match value {
                    Expression::Binary { left, .. } => matches!(
                        left.as_ref(),
                        Expression::Local(name) if name == var
                    ),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Rewrite `init; while (i < n) { ...; i = i + 1; }` into
/// `for (init; i < n; i = i + 1) { ... }` when the loop is counted: one
/// leading init binding the loop var, exactly one trailing self-update, and
/// the variable not assigned anywhere else in the body.
pub(crate) fn desugar_counted_loops(stmts: &mut Vec<Statement>) {
    let mut i = 0;
    while i + 1 < stmts.len() {
        let is_while = matches!(stmts[i + 1], Statement::While { .. });
        let is_init = matches!(
            stmts[i],
            Statement::Assign { .. } | Statement::VarDecl { .. }
        );
        if is_while && is_init {
            let loop_var = {
                let Statement::While { condition, .. } = &stmts[i + 1] else {
                    unreachable!()
                };
                match condition {
                    Expression::Binary { left, .. } => match left.as_ref() {
                        Expression::Local(name) => name.clone(),
                        _ => {
                            i += 1;
                            continue;
                        }
                    },
                    _ => {
                        i += 1;
                        continue;
                    }
                }
            };

            // Init must bind the same variable.
            let init_binds_var = match &stmts[i] {
                Statement::Assign { target, .. } => target == &loop_var,
                Statement::VarDecl { target, .. } => target == &loop_var,
                _ => false,
            };
            if !init_binds_var {
                i += 1;
                continue;
            }

            let Statement::While { body, .. } = &mut stmts[i + 1] else {
                unreachable!()
            };
            // Update must be the LAST statement of the body and self-update.
            let update_is_last = body
                .last()
                .is_some_and(|last| is_self_update(last, &loop_var));
            if !update_is_last {
                i += 1;
                continue;
            }

            // The variable must not be assigned anywhere else in the body.
            let var_reassigned_in_body = body[..body.len() - 1].iter().any(|s| {
                let mut found = false;
                count_direct_assigns(s, &loop_var, &mut found);
                found
            });
            if var_reassigned_in_body {
                i += 1;
                continue;
            }

            let (condition, update, body) = match std::mem::replace(
                &mut stmts[i + 1],
                Statement::Unknown("/* slot */".to_string()),
            ) {
                Statement::While {
                    condition,
                    mut body,
                } => {
                    let update = body.pop().expect("last checked");
                    (condition, update, body)
                }
                _ => unreachable!(),
            };
            let init_stmt =
                std::mem::replace(&mut stmts[i], Statement::Unknown("/* slot */".to_string()));
            stmts[i] = Statement::For {
                init: vec![init_stmt],
                condition: Some(condition),
                update: vec![update],
                body,
            };
            stmts.remove(i + 1);
            i += 1;
            continue;
        }
        i += 1;
    }
}

/// Count direct assignments to `var` in `stmt` (immediate Assign/VarDecl
/// targets, descending into all nested bodies and For clauses).
pub(crate) fn count_direct_assigns(stmt: &Statement, var: &str, found: &mut bool) {
    if *found {
        return;
    }
    match stmt {
        Statement::Assign { target, .. } if target == var => *found = true,
        Statement::VarDecl { target, .. } if target == var => *found = true,
        Statement::If {
            then_body,
            else_body,
            ..
        } => {
            for s in then_body {
                count_direct_assigns(s, var, found);
            }
            if let Some(eb) = else_body {
                for s in eb {
                    count_direct_assigns(s, var, found);
                }
            }
        }
        Statement::While { body, .. }
        | Statement::Synchronized { body, .. }
        | Statement::ForEach { body, .. } => {
            for s in body {
                count_direct_assigns(s, var, found);
            }
        }
        Statement::For {
            init, update, body, ..
        } => {
            for s in init.iter().chain(update.iter()).chain(body.iter()) {
                count_direct_assigns(s, var, found);
            }
        }
        Statement::Switch { arms, .. } => {
            for arm in arms {
                for s in &arm.body {
                    count_direct_assigns(s, var, found);
                }
            }
        }
        Statement::TryCatch {
            try_body,
            catch_body,
            ..
        } => {
            for s in try_body.iter().chain(catch_body.iter()) {
                count_direct_assigns(s, var, found);
            }
        }
        _ => {}
    }
}

pub(crate) fn desugar_counted_loops_recursive(stmts: &mut Vec<Statement>) {
    desugar_counted_loops(stmts);
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                desugar_counted_loops_recursive(then_body);
                if let Some(eb) = else_body {
                    desugar_counted_loops_recursive(eb);
                }
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                desugar_counted_loops_recursive(body)
            }
            Statement::For { body, .. } => desugar_counted_loops_recursive(body),
            Statement::ForEach { body, .. } => desugar_counted_loops_recursive(body),
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    desugar_counted_loops_recursive(&mut arm.body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                desugar_counted_loops_recursive(try_body);
                desugar_counted_loops_recursive(catch_body);
            }
            _ => {}
        }
    }
}

/// Remove `if (cond) { }` blocks with empty bodies (decompilation artifacts)
pub(crate) fn remove_empty_if_blocks(stmts: &mut Vec<Statement>) {
    stmts.retain(|s| {
        !matches!(s, Statement::If { then_body, else_body, .. }
        if then_body.is_empty() && else_body.is_none())
    });
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                remove_empty_if_blocks(then_body);
                if let Some(body) = else_body {
                    remove_empty_if_blocks(body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                remove_empty_if_blocks(try_body);
                remove_empty_if_blocks(catch_body);
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                remove_empty_if_blocks(body);
            }
            Statement::For {
                init, update, body, ..
            } => {
                for s in init.iter_mut().chain(update.iter_mut()) {
                    let mut one = vec![std::mem::replace(s, Statement::Unknown(String::new()))];
                    remove_empty_if_blocks(&mut one);
                    *s = one
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| Statement::Unknown(String::new()));
                }
                remove_empty_if_blocks(body);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    remove_empty_if_blocks(&mut arm.body);
                }
            }
            _ => {}
        }
    }
}

// Try/catch reconstruction from exception table

/// Pair monitorenter/monitorexit markers into `Synchronized` blocks.
///
/// Runs on structured statements: within one statement list, enters and
/// exits nest like parens (javac emits one normal-path exit per enter).
/// An exit with no matching enter at its level is the exceptional-path
/// release living in a catch handler — dropped, the `Synchronized` node
/// subsumes it. Unmatched enters (broken input) degrade the same way:
/// the marker goes, the body stays.
///
/// Pairing runs before recursing into children: an exit buried inside a
/// following child (`enter, try { .. exit .. }`) must be claimed by the
/// outer enter here, otherwise the recursion below would drop it as a
/// stray. Inner balanced pairs are protected by depth counting during
/// the descent, then folded by the recursion afterwards.
pub(crate) fn fold_synchronized_recursive(stmts: &mut Vec<Statement>) {
    let mut stack: Vec<(usize, Expression)> = Vec::new();
    let mut out: Vec<Statement> = Vec::with_capacity(stmts.len());
    for stmt in stmts.drain(..) {
        match stmt {
            Statement::Monitor { enter: true, lock } => {
                stack.push((out.len(), *lock));
            }
            Statement::Monitor { enter: false, .. } if !stack.is_empty() => {
                let (start, lock) = stack.pop().expect("checked above");
                let body: Vec<Statement> = out.drain(start..).collect();
                out.push(Statement::Synchronized {
                    lock: Box::new(lock),
                    body,
                });
            }
            Statement::Monitor { enter: false, .. } => {
                // Exceptional-path release with no enter at this level.
            }
            mut other => {
                // Optimized shapes (and synchronized-try nesting) bury the
                // normal-path release inside a following child body instead
                // of leaving it as a sibling: `enter, try { .. exit .. }`.
                // If an enter is open, pull that exit up and close the
                // region at this statement.
                if !stack.is_empty() && take_nested_exit(&mut other) {
                    let (start, lock) = stack.pop().expect("checked above");
                    out.push(other);
                    let body: Vec<Statement> = out.drain(start..).collect();
                    out.push(Statement::Synchronized {
                        lock: Box::new(lock),
                        body,
                    });
                } else {
                    out.push(other);
                }
            }
        }
    }
    // Unmatched enters were never pushed to `out` — only their markers are
    // gone, bodies stay exactly as before.
    *stmts = out;

    // Now fold inner levels (including the bodies of freshly built
    // `Synchronized` nodes).
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                fold_synchronized_recursive(then_body);
                if let Some(eb) = else_body {
                    fold_synchronized_recursive(eb);
                }
            }
            Statement::While { body, .. }
            | Statement::Synchronized { body, .. }
            | Statement::ForEach { body, .. } => fold_synchronized_recursive(body),
            Statement::For { body, .. } => fold_synchronized_recursive(body),
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    fold_synchronized_recursive(&mut arm.body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                fold_synchronized_recursive(try_body);
                fold_synchronized_recursive(catch_body);
            }
            _ => {}
        }
    }
}

/// Search nested bodies for a surplus exit marker, removing it in place.
/// Inner balanced enter/exit pairs are skipped via depth counting so only
/// an exit belonging to an outer enter is taken.
pub(crate) fn take_nested_exit(stmt: &mut Statement) -> bool {
    match stmt {
        Statement::If {
            then_body,
            else_body,
            ..
        } => {
            take_nested_exit_list(then_body, &mut 0)
                || else_body.as_mut().is_some_and(|eb| {
                    let mut depth = 0;
                    take_nested_exit_list(eb, &mut depth)
                })
        }
        Statement::While { body, .. }
        | Statement::Synchronized { body, .. }
        | Statement::ForEach { body, .. } => {
            let mut depth = 0;
            take_nested_exit_list(body, &mut depth)
        }
        Statement::For {
            init, update, body, ..
        } => {
            let mut depth = 0;
            take_nested_exit_list(init, &mut depth)
                || take_nested_exit_list(update, &mut depth)
                || take_nested_exit_list(body, &mut depth)
        }
        Statement::Switch { arms, .. } => arms.iter_mut().any(|arm| {
            let mut depth = 0;
            take_nested_exit_list(&mut arm.body, &mut depth)
        }),
        Statement::TryCatch {
            try_body,
            catch_body,
            finally_body,
            ..
        } => {
            let mut depth = 0;
            take_nested_exit_list(try_body, &mut depth)
                || take_nested_exit_list(catch_body, &mut depth)
                || finally_body.as_mut().is_some_and(|fin| {
                    let mut depth = 0;
                    take_nested_exit_list(fin, &mut depth)
                })
        }
        _ => false,
    }
}

pub(crate) fn take_nested_exit_list(stmts: &mut Vec<Statement>, depth: &mut usize) -> bool {
    let mut i = 0;
    while i < stmts.len() {
        match &mut stmts[i] {
            Statement::Monitor { enter: true, .. } => {
                *depth += 1;
            }
            Statement::Monitor { enter: false, .. } if *depth > 0 => {
                *depth -= 1;
            }
            Statement::Monitor { enter: false, .. } => {
                stmts.remove(i);
                return true;
            }
            other => {
                if take_nested_exit(other) {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}
