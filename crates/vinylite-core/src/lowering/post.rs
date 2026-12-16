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

/// Restructuring can place handler-tail code that reads the exception
/// local after the try/catch binding it (`throw e;` in a merged tail,
/// finally duplication artifacts). Java scopes the catch variable to
/// the handler, so those references are unresolved. When a catch
/// variable escapes into the statements following its try/catch,
/// hoist it: declare `<type> e = null;` before the try, rename the
/// handler variable, and assign it as the handler's first statement.
/// This matches the bytecode, where the exception local lives across
/// the whole region.
pub(crate) fn hoist_escaping_catch_vars(stmts: &mut Vec<Statement>, params: &[String]) {
    let mut used: std::collections::HashSet<String> = params.iter().cloned().collect();
    collect_declared_names(stmts, &mut used);
    hoist_catch_walk_list(stmts, &mut used);
}

fn hoist_catch_walk_list(stmts: &mut Vec<Statement>, used: &mut std::collections::HashSet<String>) {
    let mut i = 0;
    while i < stmts.len() {
        let mut hoisted = false;
        if let Statement::TryCatch {
            catch_type,
            catch_var,
            finally_body,
            ..
        } = &stmts[i]
        {
            let name = catch_var.clone();
            let escapes = finally_body
                .as_ref()
                .is_some_and(|f| stmts_reference_free(f, &name))
                || stmts_reference_free(&stmts[i + 1..], &name);
            if escapes && !stmts_declare_name(&stmts[i + 1..], &name) {
                let mut fresh = format!("{name}Caught");
                let mut counter = 2usize;
                while used.contains(&fresh) {
                    fresh = format!("{name}Caught{counter}");
                    counter += 1;
                }
                used.insert(fresh.clone());
                let hoisted_type = if catch_type.contains('|') {
                    "Exception".to_string()
                } else {
                    catch_type.clone()
                };
                if let Statement::TryCatch {
                    catch_var,
                    catch_body,
                    ..
                } = &mut stmts[i]
                {
                    catch_body.insert(
                        0,
                        Statement::Assign {
                            target: name.clone(),
                            value: Expression::Local(fresh.clone()),
                        },
                    );
                    *catch_var = fresh;
                }
                stmts.insert(
                    i,
                    Statement::VarDecl {
                        target: name,
                        var_type: Some(hoisted_type),
                        value: Some(Expression::ConstNull),
                    },
                );
                hoisted = true;
            }
        }
        i += if hoisted { 2 } else { 1 };
    }

    for stmt in stmts.iter_mut() {
        hoist_catch_walk_stmt(stmt, used);
    }
}

fn hoist_catch_walk_stmt(stmt: &mut Statement, used: &mut std::collections::HashSet<String>) {
    match stmt {
        Statement::Assign { value, .. } => hoist_catch_walk_expr(value, used),
        Statement::VarDecl { value: Some(v), .. } => hoist_catch_walk_expr(v, used),
        Statement::Expression(expr) => hoist_catch_walk_expr(expr, used),
        Statement::Return(Some(expr)) => hoist_catch_walk_expr(expr, used),
        Statement::If {
            condition,
            then_body,
            else_body,
        } => {
            hoist_catch_walk_expr(condition, used);
            hoist_catch_walk_list(then_body, used);
            if let Some(eb) = else_body {
                hoist_catch_walk_list(eb, used);
            }
        }
        Statement::While { condition, body } => {
            hoist_catch_walk_expr(condition, used);
            hoist_catch_walk_list(body, used);
        }
        Statement::For {
            init,
            condition,
            update,
            body,
        } => {
            hoist_catch_walk_list(init, used);
            if let Some(c) = condition {
                hoist_catch_walk_expr(c, used);
            }
            hoist_catch_walk_list(update, used);
            hoist_catch_walk_list(body, used);
        }
        Statement::ForEach {
            collection, body, ..
        } => {
            hoist_catch_walk_expr(collection, used);
            hoist_catch_walk_list(body, used);
        }
        Statement::Synchronized { lock, body } => {
            hoist_catch_walk_expr(lock, used);
            hoist_catch_walk_list(body, used);
        }
        Statement::Switch { discriminant, arms } => {
            hoist_catch_walk_expr(discriminant, used);
            for arm in arms {
                hoist_catch_walk_list(&mut arm.body, used);
            }
        }
        Statement::TryCatch {
            try_body,
            catch_body,
            resources,
            finally_body,
            ..
        } => {
            hoist_catch_walk_list(resources, used);
            hoist_catch_walk_list(try_body, used);
            hoist_catch_walk_list(catch_body, used);
            if let Some(f) = finally_body {
                hoist_catch_walk_list(f, used);
            }
        }
        _ => {}
    }
}

fn hoist_catch_walk_expr(expr: &mut Expression, used: &mut std::collections::HashSet<String>) {
    match expr {
        Expression::Lambda { body, .. } => hoist_catch_walk_list(body, used),
        Expression::FieldAccess { object, .. } => hoist_catch_walk_expr(object, used),
        Expression::Binary { left, right, .. } => {
            hoist_catch_walk_expr(left, used);
            hoist_catch_walk_expr(right, used);
        }
        Expression::Unary { operand, .. } => hoist_catch_walk_expr(operand, used),
        Expression::Cast { expr, .. } => hoist_catch_walk_expr(expr, used),
        Expression::InstanceOf { expr, .. } => hoist_catch_walk_expr(expr, used),
        Expression::New { args, .. } => {
            for a in args {
                hoist_catch_walk_expr(a, used);
            }
        }
        Expression::NewArray { size, .. } => hoist_catch_walk_expr(size, used),
        Expression::ArrayAccess { array, index } => {
            hoist_catch_walk_expr(array, used);
            hoist_catch_walk_expr(index, used);
        }
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            hoist_catch_walk_expr(condition, used);
            hoist_catch_walk_expr(then_expr, used);
            hoist_catch_walk_expr(else_expr, used);
        }
        Expression::Invoke { args, .. } => {
            for a in args {
                hoist_catch_walk_expr(a, used);
            }
        }
        Expression::Concat { parts, .. } => {
            for part in parts {
                hoist_catch_walk_expr(part, used);
            }
        }
        _ => {}
    }
}

/// True when `stmts` read `name` without an intervening binding of it
/// (nested catch/for-each/lambda parameters shadow for their bodies).
fn stmts_reference_free(stmts: &[Statement], name: &str) -> bool {
    stmts.iter().any(|s| stmt_references_free(s, name))
}

fn stmt_references_free(stmt: &Statement, name: &str) -> bool {
    match stmt {
        Statement::Assign { target, value } => target == name || expr_references_free(value, name),
        Statement::VarDecl { value, .. } => value
            .as_ref()
            .is_some_and(|v| expr_references_free(v, name)),
        Statement::Expression(expr) => expr_references_free(expr, name),
        Statement::If {
            condition,
            then_body,
            else_body,
        } => {
            expr_references_free(condition, name)
                || stmts_reference_free(then_body, name)
                || else_body
                    .as_ref()
                    .is_some_and(|eb| stmts_reference_free(eb, name))
        }
        Statement::While { condition, body } => {
            expr_references_free(condition, name) || stmts_reference_free(body, name)
        }
        Statement::For {
            init,
            condition,
            update,
            body,
        } => {
            stmts_reference_free(init, name)
                || condition
                    .as_ref()
                    .is_some_and(|c| expr_references_free(c, name))
                || stmts_reference_free(update, name)
                || stmts_reference_free(body, name)
        }
        Statement::ForEach {
            var_name,
            collection,
            body,
            ..
        } => {
            expr_references_free(collection, name)
                || (var_name != name && stmts_reference_free(body, name))
        }
        Statement::Return(Some(expr)) => expr_references_free(expr, name),
        Statement::TryCatch {
            try_body,
            catch_var,
            catch_body,
            resources,
            finally_body,
            ..
        } => {
            stmts_reference_free(resources, name)
                || stmts_reference_free(try_body, name)
                || (catch_var != name && stmts_reference_free(catch_body, name))
                || finally_body
                    .as_ref()
                    .is_some_and(|f| stmts_reference_free(f, name))
        }
        Statement::Synchronized { lock, body } => {
            expr_references_free(lock, name) || stmts_reference_free(body, name)
        }
        Statement::Switch { discriminant, arms } => {
            expr_references_free(discriminant, name)
                || arms.iter().any(|a| stmts_reference_free(&a.body, name))
        }
        Statement::Unknown(text) => contains_identifier(text, name),
        _ => false,
    }
}

fn expr_references_free(expr: &Expression, name: &str) -> bool {
    match expr {
        Expression::Local(n) => n == name,
        Expression::FieldAccess { object, .. } => expr_references_free(object, name),
        Expression::Binary { left, right, .. } => {
            expr_references_free(left, name) || expr_references_free(right, name)
        }
        Expression::Unary { operand, .. } => expr_references_free(operand, name),
        Expression::Cast { expr, .. } => expr_references_free(expr, name),
        Expression::InstanceOf { expr, .. } => expr_references_free(expr, name),
        Expression::New { args, .. } => args.iter().any(|a| expr_references_free(a, name)),
        Expression::NewArray { size, .. } => expr_references_free(size, name),
        Expression::ArrayAccess { array, index } => {
            expr_references_free(array, name) || expr_references_free(index, name)
        }
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            expr_references_free(condition, name)
                || expr_references_free(then_expr, name)
                || expr_references_free(else_expr, name)
        }
        Expression::Invoke { target, args, .. } => {
            target == name
                || target.starts_with(&format!("{name}."))
                || args.iter().any(|a| expr_references_free(a, name))
        }
        Expression::Concat { parts, .. } => parts.iter().any(|p| expr_references_free(p, name)),
        Expression::Lambda { params, body } => {
            !params.iter().any(|(_, p)| p == name) && stmts_reference_free(body, name)
        }
        Expression::Unknown(text) => contains_identifier(text, name),
        _ => false,
    }
}

fn contains_identifier(text: &str, name: &str) -> bool {
    replace_identifier(text, name, "\u{1}") != text
}

/// True when `stmts` declare `name` as a local anywhere (hoisting would
/// collide with that declaration).
fn stmts_declare_name(stmts: &[Statement], name: &str) -> bool {
    stmts.iter().any(|s| stmt_declares_name(s, name))
}

fn stmt_declares_name(stmt: &Statement, name: &str) -> bool {
    match stmt {
        Statement::VarDecl { target, value, .. } => {
            target == name || value.as_ref().is_some_and(|v| expr_declares_name(v, name))
        }
        Statement::Assign { value, .. } => expr_declares_name(value, name),
        Statement::Expression(expr) => expr_declares_name(expr, name),
        Statement::If {
            condition,
            then_body,
            else_body,
        } => {
            expr_declares_name(condition, name)
                || stmts_declare_name(then_body, name)
                || else_body
                    .as_ref()
                    .is_some_and(|eb| stmts_declare_name(eb, name))
        }
        Statement::While { condition, body } => {
            expr_declares_name(condition, name) || stmts_declare_name(body, name)
        }
        Statement::For {
            init,
            condition,
            update,
            body,
        } => {
            stmts_declare_name(init, name)
                || condition
                    .as_ref()
                    .is_some_and(|c| expr_declares_name(c, name))
                || stmts_declare_name(update, name)
                || stmts_declare_name(body, name)
        }
        Statement::ForEach {
            var_name,
            collection,
            body,
            ..
        } => {
            var_name == name
                || expr_declares_name(collection, name)
                || stmts_declare_name(body, name)
        }
        Statement::Return(Some(expr)) => expr_declares_name(expr, name),
        Statement::TryCatch {
            try_body,
            catch_body,
            resources,
            finally_body,
            ..
        } => {
            stmts_declare_name(resources, name)
                || stmts_declare_name(try_body, name)
                || stmts_declare_name(catch_body, name)
                || finally_body
                    .as_ref()
                    .is_some_and(|f| stmts_declare_name(f, name))
        }
        Statement::Synchronized { lock, body } => {
            expr_declares_name(lock, name) || stmts_declare_name(body, name)
        }
        Statement::Switch { discriminant, arms } => {
            expr_declares_name(discriminant, name)
                || arms.iter().any(|a| stmts_declare_name(&a.body, name))
        }
        _ => false,
    }
}

fn expr_declares_name(expr: &Expression, name: &str) -> bool {
    match expr {
        Expression::Lambda { params, body } => {
            params.iter().any(|(_, p)| p == name) || stmts_declare_name(body, name)
        }
        Expression::FieldAccess { object, .. } => expr_declares_name(object, name),
        Expression::Binary { left, right, .. } => {
            expr_declares_name(left, name) || expr_declares_name(right, name)
        }
        Expression::Unary { operand, .. } => expr_declares_name(operand, name),
        Expression::Cast { expr, .. } => expr_declares_name(expr, name),
        Expression::InstanceOf { expr, .. } => expr_declares_name(expr, name),
        Expression::New { args, .. } => args.iter().any(|a| expr_declares_name(a, name)),
        Expression::NewArray { size, .. } => expr_declares_name(size, name),
        Expression::ArrayAccess { array, index } => {
            expr_declares_name(array, name) || expr_declares_name(index, name)
        }
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            expr_declares_name(condition, name)
                || expr_declares_name(then_expr, name)
                || expr_declares_name(else_expr, name)
        }
        Expression::Invoke { args, .. } => args.iter().any(|a| expr_declares_name(a, name)),
        Expression::Concat { parts, .. } => parts.iter().any(|p| expr_declares_name(p, name)),
        _ => false,
    }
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
