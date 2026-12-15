use super::*;

/// Java requires `super(...)`/`this(...)` to be the first statement of a
/// constructor. Inner-class bytecode assigns the synthetic `this$0` field
/// before calling `super()`, so move the constructor call to the front.
pub(crate) fn hoist_constructor_call(statements: &mut Vec<Statement>) {
    let pos = statements.iter().position(|s| {
        matches!(
            s,
            Statement::Expression(Expression::Invoke { target, .. })
                if target == "super" || target.starts_with("this(")
        )
    });
    if let Some(pos) = pos
        && pos > 0
    {
        let stmt = statements.remove(pos);
        statements.insert(0, stmt);
    }
}

/// Java forbids a `catch` variable from shadowing a local that is already
/// in scope. The lowerer always names catch variables `e`, so nested handlers
/// and handlers sharing a method with a local named `e` collide ("variable e
/// is already defined"). Rename colliding handlers to fresh names.
pub(crate) fn dedupe_catch_vars(stmts: &mut [Statement], params: &[String]) {
    let mut used: std::collections::HashSet<String> = params.iter().cloned().collect();
    collect_declared_names(stmts, &mut used);
    let mut next = 2usize;
    dedupe_catch_walk(stmts, &mut used, &mut next);
}

/// Collect every declared identifier (params are passed separately) so the
/// rename target does not collide with an unrelated local.
pub(crate) fn collect_declared_names(
    stmts: &[Statement],
    used: &mut std::collections::HashSet<String>,
) {
    for stmt in stmts {
        match stmt {
            Statement::Assign { target, value } => {
                if is_plain_local(target) {
                    used.insert(target.clone());
                }
                collect_declared_names_expr(value, used);
            }
            Statement::VarDecl { target, value, .. } => {
                if is_plain_local(target) {
                    used.insert(target.clone());
                }
                if let Some(v) = value {
                    collect_declared_names_expr(v, used);
                }
            }
            Statement::Expression(expr) => collect_declared_names_expr(expr, used),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                collect_declared_names_expr(condition, used);
                collect_declared_names(then_body, used);
                if let Some(eb) = else_body {
                    collect_declared_names(eb, used);
                }
            }
            Statement::While { condition, body } => {
                collect_declared_names_expr(condition, used);
                collect_declared_names(body, used);
            }
            Statement::For {
                init,
                condition,
                update,
                body,
            } => {
                collect_declared_names(init, used);
                if let Some(c) = condition {
                    collect_declared_names_expr(c, used);
                }
                collect_declared_names(update, used);
                collect_declared_names(body, used);
            }
            Statement::ForEach {
                var_name,
                collection,
                body,
                ..
            } => {
                used.insert(var_name.clone());
                collect_declared_names_expr(collection, used);
                collect_declared_names(body, used);
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                resources,
                finally_body,
                ..
            } => {
                collect_declared_names(resources, used);
                collect_declared_names(try_body, used);
                collect_declared_names(catch_body, used);
                if let Some(f) = finally_body {
                    collect_declared_names(f, used);
                }
            }
            Statement::Synchronized { lock, body } => {
                collect_declared_names_expr(lock, used);
                collect_declared_names(body, used);
            }
            Statement::Switch { discriminant, arms } => {
                collect_declared_names_expr(discriminant, used);
                for arm in arms {
                    collect_declared_names(&arm.body, used);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn collect_declared_names_expr(
    expr: &Expression,
    used: &mut std::collections::HashSet<String>,
) {
    match expr {
        Expression::FieldAccess { object, .. } => collect_declared_names_expr(object, used),
        Expression::Binary { left, right, .. } => {
            collect_declared_names_expr(left, used);
            collect_declared_names_expr(right, used);
        }
        Expression::Unary { operand, .. } => collect_declared_names_expr(operand, used),
        Expression::Cast { expr, .. } => collect_declared_names_expr(expr, used),
        Expression::InstanceOf { expr, .. } => collect_declared_names_expr(expr, used),
        Expression::New { args, .. } => {
            for a in args {
                collect_declared_names_expr(a, used);
            }
        }
        Expression::NewArray { size, .. } => collect_declared_names_expr(size, used),
        Expression::ArrayAccess { array, index } => {
            collect_declared_names_expr(array, used);
            collect_declared_names_expr(index, used);
        }
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            collect_declared_names_expr(condition, used);
            collect_declared_names_expr(then_expr, used);
            collect_declared_names_expr(else_expr, used);
        }
        Expression::Invoke { args, .. } => {
            for a in args {
                collect_declared_names_expr(a, used);
            }
        }
        Expression::Concat { parts, .. } => {
            for part in parts {
                collect_declared_names_expr(part, used);
            }
        }
        Expression::Lambda { params, body } => {
            for (_, name) in params {
                used.insert(name.clone());
            }
            collect_declared_names(body, used);
        }
        _ => {}
    }
}

pub(crate) fn dedupe_catch_walk(
    stmts: &mut [Statement],
    used: &mut std::collections::HashSet<String>,
    next: &mut usize,
) {
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::Assign { value, .. } => dedupe_catch_walk_expr(value, used, next),
            Statement::VarDecl { value: Some(v), .. } => dedupe_catch_walk_expr(v, used, next),
            Statement::Expression(expr) => dedupe_catch_walk_expr(expr, used, next),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                dedupe_catch_walk_expr(condition, used, next);
                dedupe_catch_walk(then_body, used, next);
                if let Some(eb) = else_body {
                    dedupe_catch_walk(eb, used, next);
                }
            }
            Statement::While { condition, body } => {
                dedupe_catch_walk_expr(condition, used, next);
                dedupe_catch_walk(body, used, next);
            }
            Statement::For {
                init,
                condition,
                update,
                body,
            } => {
                dedupe_catch_walk(init, used, next);
                if let Some(c) = condition {
                    dedupe_catch_walk_expr(c, used, next);
                }
                dedupe_catch_walk(update, used, next);
                dedupe_catch_walk(body, used, next);
            }
            Statement::ForEach {
                collection, body, ..
            } => {
                dedupe_catch_walk_expr(collection, used, next);
                dedupe_catch_walk(body, used, next);
            }
            Statement::Synchronized { lock, body } => {
                dedupe_catch_walk_expr(lock, used, next);
                dedupe_catch_walk(body, used, next);
            }
            Statement::Switch { discriminant, arms } => {
                dedupe_catch_walk_expr(discriminant, used, next);
                for arm in arms {
                    dedupe_catch_walk(&mut arm.body, used, next);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_var,
                catch_body,
                resources,
                finally_body,
                ..
            } => {
                if used.contains(catch_var) {
                    let fresh = loop {
                        let candidate = format!("e{next}");
                        *next += 1;
                        if !used.contains(&candidate) {
                            break candidate;
                        }
                    };
                    let old = catch_var.clone();
                    // Also rewrites nested handler declarations so outer and
                    // inner blocks stay consistent.
                    rename_var_in_stmts(catch_body, &old, &fresh);
                    *catch_var = fresh.clone();
                    used.insert(fresh);
                } else {
                    used.insert(catch_var.clone());
                }
                dedupe_catch_walk(resources, used, next);
                dedupe_catch_walk(try_body, used, next);
                dedupe_catch_walk(catch_body, used, next);
                if let Some(f) = finally_body {
                    dedupe_catch_walk(f, used, next);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn dedupe_catch_walk_expr(
    expr: &mut Expression,
    used: &mut std::collections::HashSet<String>,
    next: &mut usize,
) {
    match expr {
        Expression::FieldAccess { object, .. } => dedupe_catch_walk_expr(object, used, next),
        Expression::Binary { left, right, .. } => {
            dedupe_catch_walk_expr(left, used, next);
            dedupe_catch_walk_expr(right, used, next);
        }
        Expression::Unary { operand, .. } => dedupe_catch_walk_expr(operand, used, next),
        Expression::Cast { expr, .. } => dedupe_catch_walk_expr(expr, used, next),
        Expression::InstanceOf { expr, .. } => dedupe_catch_walk_expr(expr, used, next),
        Expression::New { args, .. } => {
            for a in args {
                dedupe_catch_walk_expr(a, used, next);
            }
        }
        Expression::NewArray { size, .. } => dedupe_catch_walk_expr(size, used, next),
        Expression::ArrayAccess { array, index } => {
            dedupe_catch_walk_expr(array, used, next);
            dedupe_catch_walk_expr(index, used, next);
        }
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            dedupe_catch_walk_expr(condition, used, next);
            dedupe_catch_walk_expr(then_expr, used, next);
            dedupe_catch_walk_expr(else_expr, used, next);
        }
        Expression::Invoke { args, .. } => {
            for a in args {
                dedupe_catch_walk_expr(a, used, next);
            }
        }
        Expression::Concat { parts, .. } => {
            for part in parts {
                dedupe_catch_walk_expr(part, used, next);
            }
        }
        Expression::Lambda { body, .. } => dedupe_catch_walk(body, used, next),
        _ => {}
    }
}

/// True for a bare local-variable identifier (`e`, not `this.e`, `e.f`,
/// `e[0]`).
pub(crate) fn is_plain_local(name: &str) -> bool {
    !name.is_empty()
        && name != "this"
        && !name.contains('.')
        && !name.contains('[')
        && !name.contains('(')
        && !name.starts_with('$')
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

pub(crate) fn local_display_name(expr: &Expression) -> String {
    match expr {
        Expression::Local(name) => name.clone(),
        Expression::This => "this".to_string(),
        _ => String::new(),
    }
}

/// True for dead statements safe to drop: divergent statements (their
/// control effect is already represented by the live divergent statement
/// that precedes them) and anything built on empty-stack noise. Structural
/// statements (if/while/switch/try) and informative stores are kept even
/// when dead.
pub(crate) fn dead_stmt_is_droppable(stmt: &Statement) -> bool {
    match stmt {
        Statement::Return(_) => true,
        Statement::VarDecl { value: None, .. } => true,
        Statement::Expression(expr) | Statement::Assign { value: expr, .. } => {
            dead_expr_is_noise(expr)
        }
        Statement::VarDecl {
            value: Some(value), ..
        } => dead_expr_is_noise(value),
        _ => false,
    }
}

pub(crate) fn dead_expr_is_noise(expr: &Expression) -> bool {
    if contains_empty_stack(expr) {
        return true;
    }
    if let Expression::Unknown(text) = expr {
        let t = text.trim_start();
        return t.starts_with("@goto ")
            || t.starts_with("@switch ")
            || t.starts_with("throw ")
            || t.starts_with("jsr ")
            || t.starts_with("ret ");
    }
    false
}

// â”€â”€â”€ Tests â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
