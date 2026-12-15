use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum LocalEventKind {
    Decl,
    Write,
    Read,
}

pub(crate) struct LocalEvent {
    name: String,
    kind: LocalEventKind,
    scope: usize,
    ty: Option<String>,
}

pub(crate) struct ScopeWalk {
    parent: Vec<Option<usize>>,
    in_lambda: Vec<bool>,
    events: Vec<LocalEvent>,
}

impl ScopeWalk {
    fn new() -> Self {
        Self {
            parent: vec![None],
            in_lambda: vec![false],
            events: Vec::new(),
        }
    }

    fn child(&mut self, parent: usize, lambda: bool) -> usize {
        let id = self.parent.len();
        self.parent.push(Some(parent));
        self.in_lambda.push(lambda || self.in_lambda[parent]);
        id
    }

    fn in_subtree(&self, scope: usize, root: usize) -> bool {
        let mut cur = Some(scope);
        while let Some(c) = cur {
            if c == root {
                return true;
            }
            cur = self.parent[c];
        }
        false
    }
}

pub(crate) fn walk_reads_scoped(expr: &Expression, scope: usize, walk: &mut ScopeWalk) {
    match expr {
        Expression::Local(name) if name != "this" => {
            walk.events.push(LocalEvent {
                name: name.clone(),
                kind: LocalEventKind::Read,
                scope,
                ty: None,
            });
        }
        Expression::Local(_) => {}
        Expression::FieldAccess { object, .. } => walk_reads_scoped(object, scope, walk),
        Expression::Binary { left, right, .. } => {
            walk_reads_scoped(left, scope, walk);
            walk_reads_scoped(right, scope, walk);
        }
        Expression::Unary { operand, .. } => walk_reads_scoped(operand, scope, walk),
        Expression::Cast { expr, .. } => walk_reads_scoped(expr, scope, walk),
        Expression::InstanceOf { expr, .. } => walk_reads_scoped(expr, scope, walk),
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            walk_reads_scoped(condition, scope, walk);
            walk_reads_scoped(then_expr, scope, walk);
            walk_reads_scoped(else_expr, scope, walk);
        }
        Expression::New { args, .. } => {
            for a in args {
                walk_reads_scoped(a, scope, walk);
            }
        }
        Expression::NewArray { size, .. } => walk_reads_scoped(size, scope, walk),
        Expression::ArrayAccess { array, index } => {
            walk_reads_scoped(array, scope, walk);
            walk_reads_scoped(index, scope, walk);
        }
        Expression::Invoke { target, args } => {
            // The receiver is baked into `target` ("recv.method"); it is not
            // an Expression::Local read, so nothing to record for it here.
            let _ = target;
            for a in args {
                walk_reads_scoped(a, scope, walk);
            }
        }
        Expression::Concat { parts, .. } => {
            for p in parts {
                walk_reads_scoped(p, scope, walk);
            }
        }
        Expression::Lambda { params, body } => {
            let lam = walk.child(scope, true);
            for (_, pname) in params {
                walk.events.push(LocalEvent {
                    name: pname.clone(),
                    kind: LocalEventKind::Decl,
                    scope: lam,
                    ty: None,
                });
            }
            walk_scopes(body, lam, walk);
        }
        _ => {}
    }
}

pub(crate) fn walk_scopes(stmts: &[Statement], scope: usize, walk: &mut ScopeWalk) {
    for stmt in stmts {
        match stmt {
            Statement::Assign { target, value } => {
                walk_reads_scoped(value, scope, walk);
                if is_plain_local_target(target) {
                    walk.events.push(LocalEvent {
                        name: target.clone(),
                        kind: LocalEventKind::Write,
                        scope,
                        ty: infer_expr_type(value),
                    });
                }
            }
            Statement::VarDecl {
                target,
                var_type,
                value,
            } => {
                if is_plain_local_target(target) {
                    walk.events.push(LocalEvent {
                        name: target.clone(),
                        kind: LocalEventKind::Decl,
                        scope,
                        ty: var_type.clone(),
                    });
                }
                if let Some(v) = value {
                    walk_reads_scoped(v, scope, walk);
                }
            }
            Statement::Expression(e) => walk_reads_scoped(e, scope, walk),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                walk_reads_scoped(condition, scope, walk);
                let t = walk.child(scope, false);
                walk_scopes(then_body, t, walk);
                if let Some(e) = else_body {
                    let s = walk.child(scope, false);
                    walk_scopes(e, s, walk);
                }
            }
            Statement::While { condition, body } => {
                walk_reads_scoped(condition, scope, walk);
                let b = walk.child(scope, false);
                walk_scopes(body, b, walk);
            }
            Statement::For {
                init,
                condition,
                update,
                body,
            } => {
                // init/update/condition share the for-statement's own scope.
                walk_scopes(init, scope, walk);
                if let Some(c) = condition {
                    walk_reads_scoped(c, scope, walk);
                }
                walk_scopes(update, scope, walk);
                let b = walk.child(scope, false);
                walk_scopes(body, b, walk);
            }
            Statement::ForEach {
                var_type,
                var_name,
                collection,
                body,
            } => {
                walk_reads_scoped(collection, scope, walk);
                walk.events.push(LocalEvent {
                    name: var_name.clone(),
                    kind: LocalEventKind::Decl,
                    scope,
                    ty: var_type.clone(),
                });
                let b = walk.child(scope, false);
                walk_scopes(body, b, walk);
            }
            Statement::Return(e) => {
                if let Some(x) = e {
                    walk_reads_scoped(x, scope, walk);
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
                walk_scopes(resources, scope, walk);
                let t = walk.child(scope, false);
                walk_scopes(try_body, t, walk);
                let c = walk.child(scope, false);
                walk.events.push(LocalEvent {
                    name: catch_var.clone(),
                    kind: LocalEventKind::Decl,
                    scope: c,
                    ty: None,
                });
                walk_scopes(catch_body, c, walk);
                if let Some(f) = finally_body {
                    let s = walk.child(scope, false);
                    walk_scopes(f, s, walk);
                }
            }
            Statement::Synchronized { lock, body } => {
                walk_reads_scoped(lock, scope, walk);
                let b = walk.child(scope, false);
                walk_scopes(body, b, walk);
            }
            Statement::Monitor { lock, .. } => walk_reads_scoped(lock, scope, walk),
            Statement::Switch { discriminant, arms } => {
                walk_reads_scoped(discriminant, scope, walk);
                for arm in arms {
                    let a = walk.child(scope, false);
                    walk_scopes(&arm.body, a, walk);
                }
            }
            Statement::Unknown(_) => {}
        }
    }
}

/// Hoist declarations that are scoped too narrowly: a `VarDecl` inside a
/// nested scope whose name is also read/written outside that scope's subtree
/// is moved to the method top (`T x;`) and all same-name (compatible-type)
/// declarations become plain assignments. Fixes "cannot find symbol" for
/// loop-scoped temporaries reused later (javac slot reuse).
pub(crate) fn hoist_out_of_scope_decls(
    stmts: &mut Vec<Statement>,
    reserved: &std::collections::HashSet<String>,
    lvt_types: &std::collections::HashMap<String, String>,
) {
    let mut walk = ScopeWalk::new();
    walk_scopes(stmts, 0, &mut walk);

    // Group declaration events by name.
    let mut decls_by_name: std::collections::HashMap<String, Vec<usize>> =
        std::collections::HashMap::new();
    for (i, ev) in walk.events.iter().enumerate() {
        if ev.kind == LocalEventKind::Decl && ev.scope != 0 && !walk.in_lambda[ev.scope] {
            decls_by_name.entry(ev.name.clone()).or_default().push(i);
        }
    }

    // Names already declared at root scope must not gain a second root decl.
    let mut root_declared: std::collections::HashSet<String> = std::collections::HashSet::new();
    for ev in &walk.events {
        if ev.kind == LocalEventKind::Decl && ev.scope == 0 {
            root_declared.insert(ev.name.clone());
        }
    }

    let mut hoisted: Vec<(String, Option<String>)> = Vec::new();
    let mut converted: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (name, decl_idxs) in &decls_by_name {
        if reserved.contains(name) {
            continue;
        }
        // All declarations of this name must agree on type (unknown matches all).
        let mut merged_ty: Option<String> = None;
        let mut compatible = true;
        for &di in decl_idxs {
            let ty = walk.events[di].ty.clone();
            match (&merged_ty, ty) {
                (None, t) => merged_ty = t,
                (Some(m), Some(t)) if !local_types_compatible(Some(m), Some(&t)) => {
                    compatible = false;
                    break;
                }
                _ => {}
            }
        }
        if !compatible {
            continue;
        }
        // Hoist only if some decl has a use outside its own subtree.
        let mut needs_hoist = false;
        'outer: for &di in decl_idxs {
            let ds = walk.events[di].scope;
            for ev in &walk.events {
                if ev.name == *name
                    && (ev.kind == LocalEventKind::Read || ev.kind == LocalEventKind::Write)
                    && !walk.in_subtree(ev.scope, ds)
                {
                    needs_hoist = true;
                    break 'outer;
                }
            }
        }
        if !needs_hoist {
            continue;
        }
        if merged_ty.is_none() {
            // Fall back to the unambiguous LVT-declared type, if any.
            // (`var x;` without initializer is illegal Java — skip otherwise.)
            merged_ty = lvt_types.get(name).cloned();
        }
        if merged_ty.is_none() {
            continue;
        }
        if !root_declared.contains(name) {
            hoisted.push((name.clone(), merged_ty));
            root_declared.insert(name.clone());
        }
        converted.insert(name.clone());
    }

    if hoisted.is_empty() && converted.is_empty() {
        return;
    }

    // Convert same-name declarations to plain assignments, recursing
    // everywhere (no re-conversion of other Assigns). Bare duplicate
    // declarations (`T x;`) are dropped outright.
    fn convert_matching(stmts: &mut Vec<Statement>, names: &std::collections::HashSet<String>) {
        let mut i = 0;
        while i < stmts.len() {
            let stmt = &mut stmts[i];
            if let Statement::VarDecl { target, value, .. } = stmt
                && names.contains(target.as_str())
            {
                if let Some(v) = value.take() {
                    *stmt = Statement::Assign {
                        target: std::mem::take(target),
                        value: v,
                    };
                } else {
                    stmts.remove(i);
                    continue;
                }
            }
            match stmt {
                Statement::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    convert_matching(then_body, names);
                    if let Some(e) = else_body {
                        convert_matching(e, names);
                    }
                }
                Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                    convert_matching(body, names);
                }
                Statement::For {
                    init, update, body, ..
                } => {
                    convert_matching(init, names);
                    convert_matching(update, names);
                    convert_matching(body, names);
                }
                Statement::ForEach { body, .. } => convert_matching(body, names),
                Statement::Switch { arms, .. } => {
                    for arm in arms {
                        convert_matching(&mut arm.body, names);
                    }
                }
                Statement::TryCatch {
                    try_body,
                    catch_body,
                    finally_body,
                    resources,
                    ..
                } => {
                    convert_matching(resources, names);
                    convert_matching(try_body, names);
                    convert_matching(catch_body, names);
                    if let Some(f) = finally_body {
                        convert_matching(f, names);
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
    convert_matching(stmts, &converted);

    // ...and insert the hoisted declarations at the top (after leading
    // super()/this() constructor calls, which must stay first).
    if !hoisted.is_empty() {
        let mut insert_at = 0;
        while insert_at < stmts.len() {
            match &stmts[insert_at] {
                Statement::Expression(Expression::Invoke { target, .. })
                    if target == "super" || target.starts_with("this(") =>
                {
                    insert_at += 1;
                }
                _ => break,
            }
        }
        hoisted.sort_by(|a, b| a.0.cmp(&b.0));
        for (i, (name, ty)) in hoisted.into_iter().enumerate() {
            stmts.insert(
                insert_at + i,
                Statement::VarDecl {
                    target: name,
                    var_type: ty,
                    value: None,
                },
            );
        }
    }
}

/// Best-effort value type for a store right-hand side: structural
/// inference plus local/type lookups. Unknown when unknowable (conservative
/// = compatible with everything, so no spurious renames).
pub(crate) fn store_value_type(
    value: &Expression,
    active: &std::collections::HashMap<String, String>,
    declared: &std::collections::HashMap<String, Option<String>>,
) -> Option<String> {
    match value {
        Expression::Local(name) => {
            let cur = active.get(name).map(|s| s.as_str()).unwrap_or(name);
            declared.get(cur).cloned().flatten()
        }
        Expression::NewArray { element_type, .. } => Some(format!("{element_type}[]")),
        _ => infer_expr_type(value),
    }
}

/// Rewrite `Local` reads (including receivers baked into `Invoke` targets)
/// through the active rename map.
pub(crate) fn apply_active_map(
    expr: &mut Expression,
    active: &std::collections::HashMap<String, String>,
) {
    if active.is_empty() {
        return;
    }
    match expr {
        Expression::Local(name) if name != "this" => {
            if let Some(cur) = active.get(name)
                && cur != name
            {
                *name = cur.clone();
            }
        }
        Expression::Local(_) => {}
        Expression::FieldAccess { object, .. } => apply_active_map(object, active),
        Expression::Binary { left, right, .. } => {
            apply_active_map(left, active);
            apply_active_map(right, active);
        }
        Expression::Unary { operand, .. } => apply_active_map(operand, active),
        Expression::Cast { expr, .. } => apply_active_map(expr, active),
        Expression::InstanceOf { expr, .. } => apply_active_map(expr, active),
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            apply_active_map(condition, active);
            apply_active_map(then_expr, active);
            apply_active_map(else_expr, active);
        }
        Expression::New { args, .. } => {
            for a in args {
                apply_active_map(a, active);
            }
        }
        Expression::NewArray { size, .. } => apply_active_map(size, active),
        Expression::ArrayAccess { array, index } => {
            apply_active_map(array, active);
            apply_active_map(index, active);
        }
        Expression::Invoke { target, args } => {
            for (base, cur) in active.iter() {
                if target == base {
                    *target = cur.clone();
                    break;
                } else if target.starts_with(&format!("{base}.")) {
                    *target = format!("{cur}{}", &target[base.len()..]);
                    break;
                }
            }
            for a in args {
                apply_active_map(a, active);
            }
        }
        Expression::Concat { parts, .. } => {
            for p in parts {
                apply_active_map(p, active);
            }
        }
        // Lambda bodies get their own cloned rename maps (see split_walk);
        // do not rewrite captures here.
        Expression::Lambda { .. } => {}
        _ => {}
    }
}

pub(crate) fn fresh_split_name(
    base: &str,
    declared: &std::collections::HashMap<String, Option<String>>,
    reserved: &std::collections::HashSet<String>,
    used: &std::collections::HashSet<String>,
    counters: &mut std::collections::HashMap<String, usize>,
) -> String {
    let mut n = counters.get(base).copied().unwrap_or(2);
    loop {
        let cand = format!("{base}_{n}");
        if !declared.contains_key(&cand) && !reserved.contains(&cand) && !used.contains(&cand) {
            counters.insert(base.to_string(), n + 1);
            return cand;
        }
        n += 1;
    }
}

/// Split locals reused for incompatible types (javac slot reuse): when a
/// store's value type conflicts with the already-declared type of that name,
/// continue under a fresh `name_N` from that point on. Straight-line and
/// loop-carried flows are handled; divergent sibling branches (if/else arms,
/// catch blocks, switch arms) are processed with isolated copies so one
/// arm can never corrupt another.
#[allow(clippy::too_many_arguments)]
pub(crate) fn split_walk_list(
    stmts: &mut [Statement],
    declared: &mut std::collections::HashMap<String, Option<String>>,
    active: &mut std::collections::HashMap<String, String>,
    counters: &mut std::collections::HashMap<String, usize>,
    reserved: &std::collections::HashSet<String>,
    used: &std::collections::HashSet<String>,
) {
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::Assign { target, value } => {
                apply_active_map(value, active);
                if !is_plain_local_target(target) {
                    continue;
                }
                let base = target.clone();
                let cur = active.get(&base).cloned().unwrap_or_else(|| base.clone());
                let vty = store_value_type(value, active, declared);
                let dty = declared.get(&cur).cloned().flatten();
                if !local_types_compatible(dty.as_deref(), vty.as_deref()) {
                    let fresh = fresh_split_name(&base, declared, reserved, used, counters);
                    declared.insert(fresh.clone(), vty.clone());
                    active.insert(base, fresh.clone());
                    // A renamed store must declare its fresh name.
                    let v = std::mem::replace(value, Expression::ConstNull);
                    *stmt = Statement::VarDecl {
                        target: fresh,
                        var_type: vty,
                        value: Some(v),
                    };
                } else {
                    if declared.get(&cur).cloned().flatten().is_none() {
                        declared.insert(cur.clone(), vty.clone());
                    }
                    // Adopt the base name if this store re-establishes the
                    // original declared type after a detour (slot recycled).
                    if cur != base
                        && let Some(orig) = declared.get(&base).cloned().flatten()
                        && local_types_compatible(Some(&orig), vty.as_deref())
                    {
                        active.insert(base.clone(), base.clone());
                    }
                }
            }
            Statement::VarDecl {
                target,
                var_type,
                value,
            } => {
                if let Some(v) = value {
                    apply_active_map(v, active);
                }
                if !is_plain_local_target(target) {
                    continue;
                }
                let base = target.clone();
                let cur = active.get(&base).cloned().unwrap_or_else(|| base.clone());
                let vty = value
                    .as_ref()
                    .map(|v| store_value_type(v, active, declared))
                    .unwrap_or(None);
                // Declared type wins when known; otherwise adopt the value type.
                let eff_ty = var_type.clone().or(vty.clone());
                let dty = declared.get(&cur).cloned().flatten();
                if cur != base || !local_types_compatible(dty.as_deref(), eff_ty.as_deref()) {
                    // A VarDecl for an already-active other name, or a type
                    // conflict: start a fresh name.
                    if declared.contains_key(&cur)
                        || !local_types_compatible(dty.as_deref(), eff_ty.as_deref())
                    {
                        let fresh = fresh_split_name(&base, declared, reserved, used, counters);
                        declared.insert(fresh.clone(), eff_ty.clone());
                        active.insert(base, fresh.clone());
                        *target = fresh;
                        if var_type.is_none() {
                            *var_type = eff_ty;
                        }
                    } else {
                        declared.insert(cur.clone(), eff_ty.clone());
                        if var_type.is_none() {
                            *var_type = eff_ty;
                        }
                    }
                } else {
                    declared.insert(cur, eff_ty.clone());
                    if var_type.is_none() {
                        *var_type = eff_ty;
                    }
                }
            }
            Statement::Expression(e) => apply_active_map(e, active),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                apply_active_map(condition, active);
                let (mut d1, mut a1) = (declared.clone(), active.clone());
                split_walk_list(then_body, &mut d1, &mut a1, counters, reserved, used);
                if let Some(e) = else_body {
                    let (mut d2, mut a2) = (declared.clone(), active.clone());
                    split_walk_list(e, &mut d2, &mut a2, counters, reserved, used);
                }
            }
            Statement::While { condition, body } => {
                apply_active_map(condition, active);
                // Loop-carried: renames inside the body stay visible after.
                let (mut d1, mut a1) = (declared.clone(), active.clone());
                split_walk_list(body, &mut d1, &mut a1, counters, reserved, used);
                *declared = d1;
                *active = a1;
            }
            Statement::For {
                init,
                condition,
                update,
                body,
            } => {
                split_walk_list(init, declared, active, counters, reserved, used);
                if let Some(c) = condition {
                    apply_active_map(c, active);
                }
                // For-init declarations are scoped to the loop: remember and restore.
                let saved_declared = declared.clone();
                let saved_active = active.clone();
                split_walk_list(body, declared, active, counters, reserved, used);
                split_walk_list(update, declared, active, counters, reserved, used);
                // Restore names declared by the init clause itself.
                for s in init.iter() {
                    if let Statement::VarDecl { target, .. } = s {
                        if let Some(v) = saved_declared.get(target) {
                            declared.insert(target.clone(), v.clone());
                        } else {
                            declared.remove(target);
                        }
                        if let Some(v) = saved_active.get(target) {
                            active.insert(target.clone(), v.clone());
                        } else {
                            active.remove(target);
                        }
                    }
                }
            }
            Statement::ForEach {
                var_type,
                var_name,
                collection,
                body,
            } => {
                apply_active_map(collection, active);
                let mut d1 = declared.clone();
                let mut a1 = active.clone();
                let saved_d = d1.get(var_name).cloned();
                let saved_a = a1.get(var_name).cloned();
                d1.insert(var_name.clone(), var_type.clone());
                a1.remove(var_name);
                split_walk_list(body, &mut d1, &mut a1, counters, reserved, used);
                d1.remove(var_name);
                a1.remove(var_name);
                if let Some(v) = saved_d {
                    d1.insert(var_name.clone(), v);
                }
                if let Some(v) = saved_a {
                    a1.insert(var_name.clone(), v);
                }
                // Loop-carried stores to outer vars stay visible after.
                *declared = d1;
                *active = a1;
            }
            Statement::Return(e) => {
                if let Some(x) = e {
                    apply_active_map(x, active);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_var,
                catch_body,
                resources,
                ..
            } => {
                split_walk_list(resources, declared, active, counters, reserved, used);
                let (mut d1, mut a1) = (declared.clone(), active.clone());
                split_walk_list(try_body, &mut d1, &mut a1, counters, reserved, used);
                *declared = d1;
                *active = a1;
                let (mut d2, mut a2) = (declared.clone(), active.clone());
                let saved_d = d2.get(catch_var).cloned();
                let saved_a = a2.get(catch_var).cloned();
                d2.insert(catch_var.clone(), None);
                a2.remove(catch_var);
                split_walk_list(catch_body, &mut d2, &mut a2, counters, reserved, used);
                let _ = (saved_d, saved_a);
            }
            Statement::Synchronized { lock, body } => {
                apply_active_map(lock, active);
                let (mut d1, mut a1) = (declared.clone(), active.clone());
                split_walk_list(body, &mut d1, &mut a1, counters, reserved, used);
                *declared = d1;
                *active = a1;
            }
            Statement::Monitor { lock, .. } => apply_active_map(lock, active),
            Statement::Switch { discriminant, arms } => {
                apply_active_map(discriminant, active);
                for arm in arms {
                    let (mut d1, mut a1) = (declared.clone(), active.clone());
                    split_walk_list(&mut arm.body, &mut d1, &mut a1, counters, reserved, used);
                }
            }
            Statement::Unknown(_) => {}
        }
    }
}

pub(crate) fn collect_all_local_names(
    stmts: &[Statement],
    out: &mut std::collections::HashSet<String>,
) {
    for stmt in stmts {
        match stmt {
            Statement::Assign { target, value } => {
                out.insert(target.clone());
                collect_expr_locals(value, out);
            }
            Statement::VarDecl { target, value, .. } => {
                out.insert(target.clone());
                if let Some(v) = value {
                    collect_expr_locals(v, out);
                }
            }
            Statement::Expression(e) => collect_expr_locals(e, out),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                collect_expr_locals(condition, out);
                collect_all_local_names(then_body, out);
                if let Some(e) = else_body {
                    collect_all_local_names(e, out);
                }
            }
            Statement::While { condition, body } => {
                collect_expr_locals(condition, out);
                collect_all_local_names(body, out);
            }
            Statement::For {
                init,
                condition,
                update,
                body,
            } => {
                collect_all_local_names(init, out);
                if let Some(c) = condition {
                    collect_expr_locals(c, out);
                }
                collect_all_local_names(update, out);
                collect_all_local_names(body, out);
            }
            Statement::ForEach {
                var_name,
                collection,
                body,
                ..
            } => {
                out.insert(var_name.clone());
                collect_expr_locals(collection, out);
                collect_all_local_names(body, out);
            }
            Statement::Return(e) => {
                if let Some(x) = e {
                    collect_expr_locals(x, out);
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
                collect_all_local_names(resources, out);
                collect_all_local_names(try_body, out);
                out.insert(catch_var.clone());
                collect_all_local_names(catch_body, out);
                if let Some(f) = finally_body {
                    collect_all_local_names(f, out);
                }
            }
            Statement::Synchronized { lock, body } => {
                collect_expr_locals(lock, out);
                collect_all_local_names(body, out);
            }
            Statement::Monitor { lock, .. } => collect_expr_locals(lock, out),
            Statement::Switch { discriminant, arms } => {
                collect_expr_locals(discriminant, out);
                for arm in arms {
                    collect_all_local_names(&arm.body, out);
                }
            }
            Statement::Unknown(_) => {}
        }
    }
}

pub(crate) fn collect_expr_locals(expr: &Expression, out: &mut std::collections::HashSet<String>) {
    match expr {
        Expression::Local(name) => {
            out.insert(name.clone());
        }
        Expression::FieldAccess { object, .. } => collect_expr_locals(object, out),
        Expression::Binary { left, right, .. } => {
            collect_expr_locals(left, out);
            collect_expr_locals(right, out);
        }
        Expression::Unary { operand, .. } => collect_expr_locals(operand, out),
        Expression::Cast { expr, .. } => collect_expr_locals(expr, out),
        Expression::InstanceOf { expr, .. } => collect_expr_locals(expr, out),
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            collect_expr_locals(condition, out);
            collect_expr_locals(then_expr, out);
            collect_expr_locals(else_expr, out);
        }
        Expression::New { args, .. } => {
            for a in args {
                collect_expr_locals(a, out);
            }
        }
        Expression::NewArray { size, .. } => collect_expr_locals(size, out),
        Expression::ArrayAccess { array, index } => {
            collect_expr_locals(array, out);
            collect_expr_locals(index, out);
        }
        Expression::Invoke { args, .. } => {
            for a in args {
                collect_expr_locals(a, out);
            }
        }
        Expression::Concat { parts, .. } => {
            for p in parts {
                collect_expr_locals(p, out);
            }
        }
        Expression::Lambda { params, body } => {
            for (_, n) in params {
                out.insert(n.clone());
            }
            collect_all_local_names(body, out);
        }
        _ => {}
    }
}

pub(crate) fn split_incompatible_local_reuse(
    stmts: &mut [Statement],
    reserved: &std::collections::HashSet<String>,
) {
    let mut declared: std::collections::HashMap<String, Option<String>> =
        std::collections::HashMap::new();
    for r in reserved {
        declared.insert(r.clone(), None);
    }
    let mut used: std::collections::HashSet<String> = reserved.clone();
    collect_all_local_names(stmts, &mut used);
    let mut active: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut counters: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    split_walk_list(
        stmts,
        &mut declared,
        &mut active,
        &mut counters,
        reserved,
        &used,
    );
}

pub(crate) fn collect_locals_in_stmts(stmts: &[Statement], locals: &mut Vec<String>) {
    for stmt in stmts {
        match stmt {
            Statement::Assign { target, value } => {
                if !locals.contains(target) && !target.contains('.') && target != "this" {
                    locals.push(target.clone());
                }
                collect_locals_in_expr(value, locals);
            }
            Statement::VarDecl { target, value, .. } => {
                if !locals.contains(target) && !target.contains('.') && target != "this" {
                    locals.push(target.clone());
                }
                if let Some(v) = value {
                    collect_locals_in_expr(v, locals);
                }
            }
            Statement::Expression(expr) => collect_locals_in_expr(expr, locals),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                collect_locals_in_expr(condition, locals);
                collect_locals_in_stmts(then_body, locals);
                if let Some(eb) = else_body {
                    collect_locals_in_stmts(eb, locals);
                }
            }
            Statement::While { condition, body } => {
                collect_locals_in_expr(condition, locals);
                collect_locals_in_stmts(body, locals);
            }
            Statement::Synchronized { body, .. } => {
                collect_locals_in_stmts(body, locals);
            }
            Statement::For {
                init,
                update,
                condition,
                body,
                ..
            } => {
                collect_locals_in_stmts(init, locals);
                collect_locals_in_stmts(update, locals);
                if let Some(cond) = condition {
                    collect_locals_in_expr(cond, locals);
                }
                collect_locals_in_stmts(body, locals);
            }
            Statement::Switch { discriminant, arms } => {
                collect_locals_in_expr(discriminant, locals);
                for arm in arms {
                    collect_locals_in_stmts(&arm.body, locals);
                }
            }
            Statement::ForEach {
                collection, body, ..
            } => {
                collect_locals_in_expr(collection, locals);
                collect_locals_in_stmts(body, locals);
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                collect_locals_in_stmts(try_body, locals);
                collect_locals_in_stmts(catch_body, locals);
            }
            Statement::Return(Some(expr)) => collect_locals_in_expr(expr, locals),
            _ => {}
        }
    }
}

pub(crate) fn collect_locals_in_expr(expr: &Expression, locals: &mut Vec<String>) {
    match expr {
        Expression::Local(name) if !locals.contains(name) && name != "this" => {
            locals.push(name.clone());
        }
        Expression::FieldAccess { object, .. } => collect_locals_in_expr(object, locals),
        Expression::Binary { left, right, .. } => {
            collect_locals_in_expr(left, locals);
            collect_locals_in_expr(right, locals);
        }
        Expression::Unary { operand, .. } => collect_locals_in_expr(operand, locals),
        Expression::New { args, .. } => {
            for a in args {
                collect_locals_in_expr(a, locals);
            }
        }
        Expression::Cast { expr, .. } => collect_locals_in_expr(expr, locals),
        Expression::InstanceOf { expr, .. } => collect_locals_in_expr(expr, locals),
        Expression::Invoke { args, .. } => {
            for a in args {
                collect_locals_in_expr(a, locals);
            }
        }
        Expression::Concat { parts, .. } => {
            for part in parts {
                collect_locals_in_expr(part, locals);
            }
        }
        Expression::Lambda { body, .. } => collect_locals_in_stmts(body, locals),
        _ => {}
    }
}

pub(crate) fn restructure_for_each_loops_recursive(stmts: &mut Vec<Statement>) {
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                restructure_for_each_loops_recursive(then_body);
                if let Some(eb) = else_body {
                    restructure_for_each_loops_recursive(eb);
                }
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                restructure_for_each_loops_recursive(body);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    restructure_for_each_loops_recursive(&mut arm.body);
                }
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                restructure_for_each_loops_recursive(try_body);
                restructure_for_each_loops_recursive(catch_body);
            }
            Statement::ForEach { body, .. } => {
                restructure_for_each_loops_recursive(body);
            }
            Statement::For {
                init, update, body, ..
            } => {
                restructure_for_each_loops_recursive(init);
                restructure_for_each_loops_recursive(update);
                restructure_for_each_loops_recursive(body);
            }
            _ => {}
        }
    }

    let mut i = 0;
    while i + 1 < stmts.len() {
        let (it_var, coll_expr) = match &stmts[i] {
            Statement::VarDecl {
                target,
                value: Some(val),
                ..
            }
            | Statement::Assign { target, value: val } => {
                if let Expression::Invoke {
                    target: inv_target,
                    args,
                } = val
                {
                    if (inv_target.ends_with(".iterator") || inv_target.ends_with(".iterator()"))
                        && args.is_empty()
                    {
                        let coll_str = if let Some(dot_idx) = inv_target.rfind(".iterator") {
                            &inv_target[..dot_idx]
                        } else {
                            ""
                        };
                        (target.clone(), Expression::Local(coll_str.to_string()))
                    } else {
                        i += 1;
                        continue;
                    }
                } else {
                    i += 1;
                    continue;
                }
            }
            _ => {
                i += 1;
                continue;
            }
        };

        let is_has_next = match &stmts[i + 1] {
            Statement::While {
                condition:
                    Expression::Invoke {
                        target: cond_target,
                        ..
                    },
                ..
            } => {
                cond_target == &format!("{it_var}.hasNext")
                    || cond_target == &format!("{it_var}.hasNext()")
            }
            _ => false,
        };

        if !is_has_next {
            i += 1;
            continue;
        }

        let (elem_var, elem_type, remaining_body) = match &stmts[i + 1] {
            Statement::While { body, .. } if !body.is_empty() => {
                let first = &body[0];
                let (e_var, e_type) = match first {
                    Statement::VarDecl {
                        target,
                        var_type,
                        value,
                    } => {
                        let inferred = var_type.clone().or_else(|| match value {
                            Some(Expression::Cast { target_type, .. }) => Some(target_type.clone()),
                            _ => None,
                        });
                        (target.clone(), inferred)
                    }
                    Statement::Assign { target, value } => {
                        let inferred = match value {
                            Expression::Cast { target_type, .. } => Some(target_type.clone()),
                            _ => None,
                        };
                        (target.clone(), inferred)
                    }
                    _ => (format!("{it_var}_item"), None),
                };
                let mut rem = body[1..].to_vec();
                let final_name = if e_var.starts_with("var_") || e_var.contains("_item") {
                    if let Some(ref t) = e_type {
                        let short = short_name(t);
                        if let Some(c) = short.chars().next() {
                            let lower = c.to_lowercase().to_string();
                            format!("{}{}", lower, &short[c.len_utf8()..])
                        } else {
                            e_var.clone()
                        }
                    } else {
                        e_var.clone()
                    }
                } else {
                    e_var.clone()
                };

                if final_name != e_var {
                    rename_var_in_stmts(&mut rem, &e_var, &final_name);
                }

                (final_name, e_type, rem)
            }
            _ => {
                i += 1;
                continue;
            }
        };

        stmts[i] = Statement::ForEach {
            var_type: elem_type,
            var_name: elem_var,
            collection: coll_expr,
            body: remaining_body,
        };
        stmts.remove(i + 1);
    }
}

// Public API
