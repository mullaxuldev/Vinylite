use super::*;

pub(crate) fn wrap_try_catch(
    offset_stmts: Vec<(usize, Statement)>,
    exception_table: &[crate::classfile::ExceptionEntry],
    pool: &Pool,
    seen_ranges: &mut std::collections::HashSet<(usize, usize, u16)>,
) -> Vec<Statement> {
    // Build try ranges: (start_pc, end_pc, handler_pc, catch types).
    // Multi-catch (`catch (A | B e)`) emits one table entry per type with
    // identical start/end/handler; merge them so the region is handled once.
    let mut try_ranges: Vec<(usize, usize, u16, Vec<u16>)> = Vec::new();
    for entry in exception_table {
        let key = (
            entry.start_pc as usize,
            entry.end_pc as usize,
            entry.handler_pc,
        );
        if let Some(existing) = try_ranges.iter_mut().find(|r| (r.0, r.1, r.2) == key) {
            existing.3.push(entry.catch_type);
        } else {
            try_ranges.push((key.0, key.1, key.2, vec![entry.catch_type]));
        }
    }
    try_ranges.sort_by_key(|r| r.0);

    let handler_pcs: std::collections::HashSet<usize> = exception_table
        .iter()
        .map(|e| e.handler_pc as usize)
        .collect();

    let mut consumed_handler_pcs: std::collections::HashSet<usize> =
        std::collections::HashSet::new();

    let mut result: Vec<Statement> = Vec::new();
    let mut i = 0;

    while i < offset_stmts.len() {
        let (offset, ref stmt) = offset_stmts[i];

        // Check if this offset was consumed by a try/catch handler
        if consumed_handler_pcs.contains(&offset) {
            i += 1;
            continue;
        }

        // Check if this offset starts a try range (within first 25 bytes of start_pc).
        // Cycle guard: corrupt tables can re-match the identical
        // (start, end, handler) triple forever down the recursion
        // (e.g. handler_pc < start_pc with overlapping spans). The table
        // is finite, so skipping repeats guarantees termination; the
        // statements fall through to the plain path below.
        let try_match = try_ranges
            .iter()
            .position(|r| r.0 <= offset && offset < r.0 + 25 && offset <= r.1)
            .filter(|&pos| {
                let r = &try_ranges[pos];
                seen_ranges.insert((r.0, r.1, r.2))
            });
        if let Some(pos) = try_match {
            let (try_start, try_end, _handler_pc, catch_type_idxs) = try_ranges.remove(pos);
            // Collect try body: statements overlapping [try_start, try_end).
            // Statements carry their LAST instruction's offset, so a statement
            // ending exactly at try_end (e.g. `ireturn` at end_pc - the
            // bytecode range is exclusive only for the *next* handler's
            // start) still belongs to this try. Include any statement whose
            // recorded offset is < try_end, plus one statement whose offset
            // equals try_end when the previous statement's span reaches it
            // (single-statement ranges). Simplest sound rule: include
            // off < try_end, and if nothing was collected, include the first
            // statement at or after try_start.
            let mut try_body: Vec<(usize, Statement)> = Vec::new();
            while i < offset_stmts.len() && offset_stmts[i].0 < try_end {
                try_body.push((offset_stmts[i].0, offset_stmts[i].1.clone()));
                i += 1;
            }
            if try_body.is_empty() && i < offset_stmts.len() {
                // The whole range collapsed into a single statement keyed at
                // its end (composed statements carry their last
                // instruction's offset, e.g. `return f(x)` inside [a, b)).
                try_body.push((offset_stmts[i].0, offset_stmts[i].1.clone()));
                i += 1;
            }

            // Collect catch body starting at the first statement at or after
            // handler_pc (the astore of the exception itself emits no
            // statement, so an exact match rarely exists).
            let mut catch_body: Vec<(usize, Statement)> = Vec::new();
            let handler_offset = _handler_pc as usize;
            let handler_pos = offset_stmts
                .iter()
                .position(|(off, _)| *off >= handler_offset);
            if let Some(h_pos) = handler_pos {
                let mut h_idx = h_pos;
                while h_idx < offset_stmts.len() {
                    let (off, ref s) = offset_stmts[h_idx];
                    if h_idx != h_pos {
                        // Another (not-yet-consumed) try region or handler
                        // begins here: the current catch body ends.
                        if try_ranges.iter().any(|r| r.0 <= off && off < r.1)
                            || handler_pcs.contains(&off)
                        {
                            break;
                        }
                    }
                    if matches!(s, Statement::Unknown(txt) if txt.contains("@goto")) {
                        break;
                    }
                    catch_body.push((off, s.clone()));
                    consumed_handler_pcs.insert(off);
                    h_idx += 1;
                    if matches!(s, Statement::Return(_)) {
                        break;
                    }
                }
            }

            // Determine catch type name(s); multi-catch renders as "A | B"
            let mut names: Vec<String> = catch_type_idxs
                .iter()
                .map(|&idx| {
                    if idx == 0 {
                        "Exception".to_string()
                    } else {
                        short_name(&cp_class_name(pool, idx))
                    }
                })
                .collect();
            names.sort();
            names.dedup();
            let catch_type_name = names.join(" | ");

            let inner_table_try: Vec<_> = exception_table
                .iter()
                .filter(|&e| e.start_pc as usize > try_start && (e.end_pc as usize) < try_end)
                .cloned()
                .collect();

            let inner_table_catch: Vec<_> = exception_table
                .iter()
                .filter(|&e| e.start_pc as usize > handler_offset)
                .cloned()
                .collect();

            let try_body_lowered = if !inner_table_try.is_empty() {
                wrap_try_catch(try_body, &inner_table_try, pool, seen_ranges)
            } else {
                try_body.into_iter().map(|(_, s)| s).collect()
            };

            let catch_body_lowered = if !inner_table_catch.is_empty() {
                wrap_try_catch(catch_body, &inner_table_catch, pool, seen_ranges)
            } else {
                catch_body.into_iter().map(|(_, s)| s).collect()
            };

            // Remove trailing void return
            let mut catch_body_final = catch_body_lowered;
            if let Some(Statement::Return(None)) = catch_body_final.last() {
                catch_body_final.pop();
            }

            // Only emit TryCatch if catch_body actually handles an exception
            let has_catch_handler = !catch_body_final.is_empty();

            if has_catch_handler {
                result.push(Statement::TryCatch {
                    try_body: try_body_lowered,
                    catch_type: catch_type_name,
                    catch_var: "e".to_string(),
                    catch_body: catch_body_final,
                    resources: vec![],
                    finally_body: None,
                });
            } else {
                result.extend(try_body_lowered);
            }
        } else {
            let mut s = stmt.clone();
            match &mut s {
                Statement::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    *then_body = wrap_try_catch_stmts(then_body.clone(), exception_table, pool);
                    if let Some(eb) = else_body {
                        *eb = wrap_try_catch_stmts(eb.clone(), exception_table, pool);
                    }
                }
                Statement::While { body, .. } => {
                    *body = wrap_try_catch_stmts(body.clone(), exception_table, pool);
                }
                Statement::Switch { arms, .. } => {
                    for arm in arms {
                        arm.body = wrap_try_catch_stmts(
                            std::mem::take(&mut arm.body),
                            exception_table,
                            pool,
                        );
                    }
                }
                _ => {}
            }
            result.push(s);
            i += 1;
        }
    }

    result
}

pub(crate) fn wrap_try_catch_stmts(
    stmts: Vec<Statement>,
    exception_table: &[crate::classfile::ExceptionEntry],
    pool: &Pool,
) -> Vec<Statement> {
    if exception_table.is_empty() || stmts.is_empty() {
        return stmts;
    }
    let offset_stmts: Vec<(usize, Statement)> = stmts.into_iter().enumerate().collect();
    wrap_try_catch(offset_stmts, exception_table, pool, &mut Default::default())
}

pub(crate) fn expr_references_var(expr: &Expression, var: &str) -> bool {
    match expr {
        Expression::Local(name) => name == var,
        Expression::FieldAccess { object, .. } => expr_references_var(object, var),
        Expression::Binary { left, right, .. } => {
            expr_references_var(left, var) || expr_references_var(right, var)
        }
        Expression::Unary { operand, .. } => expr_references_var(operand, var),
        Expression::Cast { expr, .. } => expr_references_var(expr, var),
        Expression::InstanceOf { expr, .. } => expr_references_var(expr, var),
        Expression::New { args, .. } => args.iter().any(|a| expr_references_var(a, var)),
        Expression::Invoke { target, args, .. } => {
            target == var
                || target.starts_with(&format!("{var}."))
                || args.iter().any(|a| expr_references_var(a, var))
        }
        Expression::Concat { parts, .. } => parts.iter().any(|p| expr_references_var(p, var)),
        _ => false,
    }
}

pub(crate) fn stmt_references_exception(stmt: &Statement) -> bool {
    match stmt {
        Statement::Expression(expr) => expr_references_var(expr, "e"),
        Statement::Assign { value, .. } => expr_references_var(value, "e"),
        _ => false,
    }
}

pub(crate) fn wrap_unwrapped_catch_statements(stmts: &mut Vec<Statement>) {
    let mut i = 0;
    while i < stmts.len() {
        match &mut stmts[i] {
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                wrap_unwrapped_catch_statements(then_body);
                if let Some(eb) = else_body {
                    wrap_unwrapped_catch_statements(eb);
                }
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                wrap_unwrapped_catch_statements(body);
            }
            Statement::For {
                init, update, body, ..
            } => {
                for s in init.iter_mut().chain(update.iter_mut()) {
                    let mut one = vec![std::mem::replace(s, Statement::Unknown(String::new()))];
                    wrap_unwrapped_catch_statements(&mut one);
                    *s = one
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| Statement::Unknown(String::new()));
                }
                wrap_unwrapped_catch_statements(body);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    wrap_unwrapped_catch_statements(&mut arm.body);
                }
            }
            Statement::ForEach { body, .. } => {
                wrap_unwrapped_catch_statements(body);
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                wrap_unwrapped_catch_statements(try_body);
                wrap_unwrapped_catch_statements(catch_body);
            }
            _ => {}
        }

        if i + 1 < stmts.len()
            && stmt_references_exception(&stmts[i + 1])
            && !matches!(stmts[i], Statement::TryCatch { .. })
        {
            let target_stmt = stmts[i].clone();
            let handler_stmt = stmts.remove(i + 1);
            stmts[i] = Statement::TryCatch {
                try_body: vec![target_stmt],
                catch_type: "Exception".to_string(),
                catch_var: "e".to_string(),
                catch_body: vec![handler_stmt],
                resources: vec![],
                finally_body: None,
            };
        }
        i += 1;
    }
}

// ─── CFR-style boolean condition simplification ───
// javac encodes `if (flag)` over a boolean as `ifeq/ifne` (already bare),
// but `if_icmp*` against 0/1 and negated guards leave `flag != 0`,
// `flag == 0`, `!!flag` residue. Normalize it like CFR/Vineflower do.
