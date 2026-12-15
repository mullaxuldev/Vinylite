use super::*;

/// Fold recorded tableswitch/lookupswitch stubs into `Statement::Switch`
/// nodes. Runs before loop/if structuring so arm bodies still carry raw
/// bytecode offsets; each arm slice is structured recursively.
pub(crate) fn fold_switches(
    result: &mut Vec<(usize, Statement)>,
    if_targets: &HashMap<usize, usize>,
    switches: &[SwitchStub],
) {
    // Reverse offset order: drains never disturb pending positions.
    let mut ordered: Vec<&SwitchStub> = switches.iter().collect();
    ordered.sort_by_key(|s| std::cmp::Reverse(s.offset));

    for stub in ordered {
        let Some(pos) = result.iter().position(|(off, stmt)| {
            *off == stub.offset
                && matches!(stmt,
                    Statement::Expression(Expression::Unknown(t))
                    if t.strip_prefix("@switch ").and_then(|s| s.parse::<usize>().ok()) == Some(stub.offset))
        }) else {
            continue;
        };
        // Unresolvable discriminant (stack noise) — leave the stub as a comment.
        if contains_empty_stack(&stub.discriminant) {
            continue;
        }
        if let Some(built) = build_switch_node(result, pos, stub, if_targets, switches) {
            if std::env::var("VINYLITE_DEBUG_SWITCH").is_ok() {
                eprintln!(
                    "[switch] stub@{} pos={} arms={} consumed_through={} len={}",
                    stub.offset,
                    pos,
                    match &built.stmt {
                        Statement::Switch { arms, .. } => arms.len(),
                        _ => 999,
                    },
                    built.consumed_through,
                    result.len(),
                );
            }
            // Splice: switch node, then relocated join-rest, replacing the
            // consumed range. (Insertions sit after `pos`, so pending
            // earlier-offset stubs keep valid positions in reverse order.)
            let drain_end = built.consumed_through.min(result.len());
            let mut replacement: Vec<(usize, Statement)> = Vec::with_capacity(built.post.len() + 1);
            // Placeholder offset for the node itself.
            replacement.push((stub.offset, built.stmt));
            replacement.extend(built.post);
            result.splice(pos..drain_end.max(pos + 1), replacement);
        }
    }
}

pub(crate) struct BuiltSwitch {
    stmt: Statement,
    /// Exclusive statement index through which the switch consumed input.
    consumed_through: usize,
    /// Join-rest statements relocated right after the switch node.
    post: Vec<(usize, Statement)>,
}

/// Slice one arm body starting at statement `start_idx`.
/// `next_bound` is the next case boundary offset (exclusive upper fence):
/// reaching it means falling into the next arm.
pub(crate) struct ArmSlice {
    body: Vec<(usize, Statement)>,
    breaks: bool,
    /// Target of the breaking forward-goto, if the arm ends with one.
    broke_to: Option<usize>,
    /// True when a backward (loop) edge was kept inside the arm.
    has_loop: bool,
    /// Exclusive stop index.
    stop: usize,
}

pub(crate) fn slice_switch_arm(
    result: &[(usize, Statement)],
    start_idx: usize,
    next_bound: Option<usize>,
    case_bounds: &std::collections::HashSet<usize>,
    stub_offset: usize,
    is_last: bool,
    if_targets: &HashMap<usize, usize>,
) -> ArmSlice {
    let mut body = Vec::new();
    let mut breaks = false;
    let mut broke_to = None;
    let mut has_loop = false;
    let mut j = start_idx;
    while j < result.len() {
        let (off, stmt) = &result[j];
        // Crossing into the next arm's offset range — fallthrough.
        if j > start_idx
            && let Some(nb) = next_bound
            && *off >= nb
        {
            break;
        }
        // Next arm starts here — fallthrough from the previous arm.
        if j > start_idx && case_bounds.contains(off) {
            break;
        }
        // Last arm only: a join point (target of an outer if, but not of
        // any if nested inside this arm) ends the switch.
        if is_last && j > start_idx && is_join_offset(*off, result[start_idx].0, if_targets) {
            break;
        }
        match stmt {
            Statement::Return(_) => {
                body.push(result[j].clone());
                breaks = true;
                j += 1;
                break;
            }
            Statement::Expression(Expression::Unknown(text)) => {
                if text.trim_start().starts_with("throw ") {
                    body.push(result[j].clone());
                    breaks = true;
                    j += 1;
                    break;
                }
                if let Some(target_str) = text.strip_prefix("@goto ")
                    && let Ok(target) = target_str.parse::<usize>()
                {
                    if case_bounds.contains(&target) {
                        // Jump to another arm — intentional fallthrough.
                        j += 1;
                    } else if target > stub_offset {
                        // Forward jump out of the switch — `break`.
                        breaks = true;
                        broke_to = Some(target);
                        j += 1;
                    } else {
                        // Backward jump — a loop back-edge inside this arm;
                        // keep the marker so loop folding sees it.
                        has_loop = true;
                        body.push(result[j].clone());
                        j += 1;
                    }
                    break;
                }
                if text.strip_prefix("@switch ").is_some() {
                    // Nested switch — leave it for the recursive pass.
                    body.push(result[j].clone());
                    j += 1;
                    continue;
                }
                body.push(result[j].clone());
                j += 1;
            }
            _ => {
                body.push(result[j].clone());
                j += 1;
            }
        }
    }
    ArmSlice {
        body,
        breaks,
        broke_to,
        has_loop,
        stop: j,
    }
}

/// True when `off` is the target of an `if` whose source is *outside*
/// `[arm_start, off)` — i.e. control reconverges here from outside the arm.
pub(crate) fn is_join_offset(
    off: usize,
    arm_start: usize,
    if_targets: &HashMap<usize, usize>,
) -> bool {
    if_targets
        .iter()
        .any(|(src, tgt)| *tgt == off && (*src < arm_start || *src >= off))
}

pub(crate) fn build_switch_node(
    result: &[(usize, Statement)],
    pos: usize,
    stub: &SwitchStub,
    if_targets: &HashMap<usize, usize>,
    switches: &[SwitchStub],
) -> Option<BuiltSwitch> {
    // Group case keys by target; drop non-forward (degenerate) targets.
    let mut by_target: HashMap<usize, Vec<i32>> = HashMap::new();
    for (key, target) in &stub.cases {
        if *target >= 0 && (*target as usize) > stub.offset {
            by_target.entry(*target as usize).or_default().push(*key);
        }
    }
    if by_target.is_empty() {
        return None;
    }
    let default_off: Option<usize> =
        if stub.default_target >= 0 && (stub.default_target as usize) > stub.offset {
            Some(stub.default_target as usize)
        } else {
            None
        };

    // Arm order = target offset order (source order); default spliced in.
    let mut bounds: Vec<usize> = by_target.keys().copied().collect();
    if let Some(d) = default_off
        && !bounds.contains(&d)
    {
        bounds.push(d);
    }
    bounds.sort();
    let case_bounds: std::collections::HashSet<usize> = bounds.iter().copied().collect();

    // Every boundary must resolve to a statement after the switch.
    // Case targets usually point at stack pushes (no statement of their
    // own), so resolve to the first statement at or after the target.
    let mut bound_idx: Vec<usize> = Vec::with_capacity(bounds.len());
    for b in &bounds {
        let idx = result
            .iter()
            .position(|(off, _)| *off >= *b && *off > stub.offset)?;
        bound_idx.push(idx);
    }

    let mut arms: Vec<SwitchArm> = Vec::new();
    let mut arm_bounds: Vec<usize> = Vec::new();
    // Raw slices + per-arm control facts, parallel to `arms`.
    let mut raw_bodies: Vec<Vec<(usize, Statement)>> = Vec::new();
    let mut arm_broke_to: Vec<Option<usize>> = Vec::new();
    let mut arm_has_loop: Vec<bool> = Vec::new();
    let mut consumed_through = pos + 1;
    let debug = std::env::var("VINYLITE_DEBUG_SWITCH").is_ok();
    for (n, b) in bounds.iter().enumerate() {
        let is_last = n + 1 == bounds.len();
        let is_default = default_off == Some(*b);
        // No statement between this boundary and the next: empty arm that
        // falls through (e.g. `case 1:` immediately followed by `case 2:`).
        if n + 1 < bounds.len() && bound_idx[n] >= bound_idx[n + 1] {
            let mut keys = by_target.get(b).cloned().unwrap_or_default();
            keys.sort();
            // An empty default arm (default == join) carries no code — skip it.
            if !(keys.is_empty() && is_default) {
                arms.push(SwitchArm {
                    keys,
                    is_default,
                    body: Vec::new(),
                    breaks: false,
                });
                arm_bounds.push(*b);
                raw_bodies.push(Vec::new());
                arm_broke_to.push(None);
                arm_has_loop.push(false);
            }
            continue;
        }
        let slice = slice_switch_arm(
            result,
            bound_idx[n],
            bounds.get(n + 1).copied(),
            &case_bounds,
            stub.offset,
            is_last,
            if_targets,
        );
        // An empty default arm (default == join) carries no code — skip it.
        if slice.body.is_empty() && is_default {
            consumed_through = consumed_through.max(slice.stop);
            continue;
        }
        // Recursively structure the arm body (nested loops/ifs/switches).
        let structured: Vec<Statement> =
            restructure_control_flow(slice.body.clone(), if_targets, switches)
                .into_iter()
                .map(|(_, s)| s)
                .collect();
        let mut keys = by_target.get(b).cloned().unwrap_or_default();
        keys.sort();
        if debug {
            eprintln!(
                "[switch-arm] stub@{} bound={} keys={:?} default={} breaks={} stop={} start={}",
                stub.offset, b, keys, is_default, slice.breaks, slice.stop, bound_idx[n]
            );
        }
        arms.push(SwitchArm {
            keys,
            is_default,
            body: structured,
            breaks: slice.breaks,
        });
        arm_bounds.push(*b);
        raw_bodies.push(slice.body);
        arm_broke_to.push(slice.broke_to);
        arm_has_loop.push(slice.has_loop);
        consumed_through = consumed_through.max(slice.stop);
    }

    if arms.is_empty() {
        return None;
    }
    // CFR-style break-to-push resolution (see try_distribute_join_values).
    // May relocate trailing join-rest after the switch (`post`).
    let mut post: Vec<(usize, Statement)> = Vec::new();
    if let Some(outcome) = try_distribute_join_values(
        result,
        consumed_through,
        &mut arms,
        &arm_bounds,
        &raw_bodies,
        &mut arm_broke_to,
        &arm_has_loop,
        stub,
        if_targets,
        switches,
    ) {
        consumed_through = outcome.consumed_through;
        post = outcome.post;
    }
    Some(BuiltSwitch {
        stmt: Statement::Switch {
            discriminant: stub.discriminant.clone(),
            arms,
        },
        consumed_through,
        post,
    })
}

/// An arm diverges when its body ends with return/throw.
pub(crate) fn arm_diverges(body: &[Statement]) -> bool {
    match body.last() {
        Some(Statement::Return(_)) => true,
        Some(Statement::Expression(Expression::Unknown(text))) => {
            text.trim_start().starts_with("throw ")
        }
        _ => false,
    }
}

/// A join value must be a pure, non-compound move of the arm's pushed value
/// (local, constant, field/array read). Invokes, allocations and arithmetic
/// may mix arm state with join computation or repeat side effects — bail.
pub(crate) fn is_plain_join_value(expr: &Expression) -> bool {
    match expr {
        Expression::Local(_)
        | Expression::ConstInt(_)
        | Expression::ConstLong(_)
        | Expression::ConstFloat(_)
        | Expression::ConstDouble(_)
        | Expression::ConstString(_)
        | Expression::ConstNull
        | Expression::This
        | Expression::Super => true,
        Expression::FieldAccess { object, .. } => is_plain_join_value(object),
        Expression::ArrayAccess { array, index } => {
            is_plain_join_value(array) && is_plain_join_value(index)
        }
        _ => false,
    }
}

/// Outcome of join distribution: possibly extended consumption plus
/// join-rest statements relocated after the switch node.
pub(crate) struct DistributeOutcome {
    consumed_through: usize,
    post: Vec<(usize, Statement)>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn try_distribute_join_values(
    result: &[(usize, Statement)],
    consumed_through: usize,
    arms: &mut [SwitchArm],
    arm_bounds: &[usize],
    raw_bodies: &[Vec<(usize, Statement)>],
    arm_broke_to: &mut [Option<usize>],
    arm_has_loop: &[bool],
    stub: &SwitchStub,
    if_targets: &HashMap<usize, usize>,
    switches: &[SwitchStub],
) -> Option<DistributeOutcome> {
    // No loops inside contributing arms: loop-carried stack flow can't be
    // reasoned about locally.
    if arm_has_loop.iter().any(|l| *l) {
        return None;
    }

    // Locate the join store: either trailing the switch (After mode) or
    // absorbed at the end of the last arm's raw slice (Absorbed mode).
    enum JoinSite {
        After { index: usize },
        Absorbed { arm: usize, stmt_index: usize },
    }
    let dist_debug = std::env::var("VINYLITE_DEBUG_SWITCH").is_ok();
    let mut join_site: Option<JoinSite> = None;
    if let Some((_, join_stmt)) = result.get(consumed_through)
        && matches!(
            join_stmt,
            Statement::Assign { .. }
                | Statement::VarDecl { value: Some(_), .. }
                | Statement::Return(Some(_))
        )
    {
        join_site = Some(JoinSite::After {
            index: consumed_through,
        });
    }
    if join_site.is_none() && !arms.is_empty() {
        // Absorbed: the last arm falls through into the join store.
        // Unanimous convergence anchor: at least one arm must break to
        // the join, and all breaking arms must agree on its offset.
        let last = arms.len() - 1;
        let mut targets_set: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for broke in arm_broke_to.iter().flatten() {
            targets_set.insert(*broke);
        }
        if targets_set.len() == 1
            && let Some(raw) = raw_bodies.get(last)
        {
            let join_off = *targets_set.iter().next()?;
            // First store/return-value at or after the join offset.
            for (k, (off, stmt)) in raw.iter().enumerate() {
                if *off < join_off {
                    continue;
                }
                if matches!(
                    stmt,
                    Statement::Assign { .. }
                        | Statement::VarDecl { value: Some(_), .. }
                        | Statement::Return(Some(_))
                ) {
                    join_site = Some(JoinSite::Absorbed {
                        arm: last,
                        stmt_index: k,
                    });
                    break;
                }
                // A divergent or control statement before any store:
                // the join is not cleanly separable.
                if matches!(
                    stmt,
                    Statement::Return(_)
                        | Statement::If { .. }
                        | Statement::While { .. }
                        | Statement::Switch { .. }
                ) {
                    break;
                }
            }
        }
    }
    let join_site = join_site?;
    if dist_debug {
        eprintln!(
            "[dist] site stub@{} disc={} join_off={} arms={} results={}",
            stub.offset,
            crate::ast::render_expression_pub(&stub.discriminant),
            match &join_site {
                JoinSite::After { index } =>
                    result.get(*index).map(|(o, _)| *o as i64).unwrap_or(-1),
                JoinSite::Absorbed { arm, stmt_index } => raw_bodies
                    .get(*arm)
                    .and_then(|r| r.get(*stmt_index))
                    .map(|(o, _)| *o as i64)
                    .unwrap_or(-1),
            },
            arms.len(),
            stub.results.len()
        );
        for (n, arm) in arms.iter().enumerate() {
            eprintln!(
                "[dist]   arm={n} keys={:?} body_len={} breaks={} broke_to={:?}",
                arm.keys,
                arm.body.len(),
                arm.breaks,
                arm_broke_to.get(n).copied().flatten()
            );
        }
    }

    // Extract (target, value, is_return, join_off) from the join statement.
    let (join_off, target, value, is_return) = match &join_site {
        JoinSite::After { index } => {
            let (off, stmt) = result.get(*index)?;
            let (target, value, is_return) = match stmt {
                Statement::Assign { target, value } => (Some(target.clone()), value.clone(), false),
                Statement::VarDecl {
                    target,
                    value: Some(value),
                    ..
                } => (Some(target.clone()), value.clone(), false),
                Statement::Return(Some(value)) => (None, value.clone(), true),
                _ => return None,
            };
            (*off, target, value, is_return)
        }
        JoinSite::Absorbed { arm, stmt_index } => {
            let (off, stmt) = raw_bodies.get(*arm)?.get(*stmt_index)?.clone();
            let (target, value, is_return) = match stmt {
                Statement::Assign { target, value } => (Some(target), value, false),
                Statement::VarDecl {
                    target,
                    value: Some(value),
                    ..
                } => (Some(target), value, false),
                Statement::Return(Some(value)) => (None, value, true),
                _ => return None,
            };
            (off, target, value, is_return)
        }
    };
    // Only plain locals can be re-targeted soundly.
    if dist_debug {
        eprintln!(
            "[dist] extracted target={:?} value={} ret={is_return}",
            target,
            crate::ast::render_expression_pub(&value)
        );
    }
    if let Some(ref t) = target
        && (t.contains('.') || t.contains('[') || t.starts_with('$') || t == "this")
    {
        if dist_debug {
            eprintln!("[dist] abort bad target {t}");
        }
        return None;
    }
    if contains_empty_stack(&value) || !is_plain_join_value(&value) {
        if dist_debug {
            eprintln!(
                "[dist] abort bad value {}",
                crate::ast::render_expression_pub(&value)
            );
        }
        return None;
    }

    // Absorbed mode: the last arm textually contains the join store and
    // reaches it by construction (straight-line pre-store region guaranteed
    // by the search above), so it is always covered.
    let absorbed_arm: Option<usize> = match &join_site {
        JoinSite::Absorbed { arm, .. } => Some(*arm),
        JoinSite::After { .. } => None,
    };

    // Unanimity: every non-diverging arm either breaks to the join offset
    // or falls through toward it. Arms exiting elsewhere keep the join alive.
    for (n, arm) in arms.iter().enumerate() {
        if Some(n) == absorbed_arm {
            continue;
        }
        if arm_diverges(&arm.body) {
            continue;
        }
        if arm.body.is_empty() && !arm.breaks {
            continue; // pure fallthrough — inherits textually
        }
        match arm_broke_to.get(n).copied().flatten() {
            Some(t) if t == join_off => {}
            None if !arm.breaks => {}
            _ => {
                if dist_debug {
                    eprintln!(
                        "[dist] abort unanimity arm={n} breaks={} broke_to={:?} join={join_off}",
                        arm.breaks,
                        arm_broke_to.get(n).copied().flatten()
                    );
                }
                return None;
            }
        }
    }

    // Collect one value per contributing arm. Arm k's value is captured at
    // the next boundary; the last arm's value is the join's own (it was
    // consumed by the store during simulation).
    let mut values: Vec<Option<Expression>> = vec![None; arms.len()];
    for (n, arm) in arms.iter().enumerate() {
        if Some(n) == absorbed_arm {
            values[n] = Some(value.clone());
            continue;
        }
        if arm_diverges(&arm.body) {
            continue;
        }
        if arm.body.is_empty() && !arm.breaks {
            continue; // pure fallthrough — inherits the next arm's store
        }
        if arm.body.is_empty() && arm.breaks {
            // `case 0: <push v>; break;` — the pushed value (captured at the
            // next boundary) still needs its store. Without a value the join
            // store must stay.
            if n + 1 < arm_bounds.len() {
                let captured = stub.results.get(&arm_bounds[n + 1]);
                match captured {
                    Some(v) if v.len() == 1 && !contains_empty_stack(&v[0]) => {
                        values[n] = Some(v[0].clone());
                        continue;
                    }
                    _ => return None,
                }
            }
            return None;
        }
        if !arm.breaks && n + 1 < arms.len() {
            continue; // fallthrough with code — inherits the next arm's store
        }
        // The last arm's value is the join's own (consumed by the store).
        if n + 1 < arms.len() {
            let captured = stub.results.get(&arm_bounds[n + 1]);
            match captured {
                Some(v) if v.len() == 1 && !contains_empty_stack(&v[0]) => {
                    values[n] = Some(v[0].clone());
                }
                _ => {
                    if dist_debug {
                        eprintln!(
                            "[dist] abort novalue arm={n} bound={} captured={:?}",
                            arm_bounds[n + 1],
                            captured.map(|v| v.len())
                        );
                    }
                    return None;
                }
            }
        } else {
            values[n] = Some(value.clone());
        }
    }

    // Absorbed mode: split the store out of the last arm now that all
    // checks passed (infallible from here). The last arm is rebuilt from
    // pure pre-store code; join-rest relocates past the switch.
    let mut post: Vec<(usize, Statement)> = Vec::new();
    if let JoinSite::Absorbed { arm, stmt_index } = &join_site {
        let raw = raw_bodies.get(*arm).cloned().unwrap_or_default();
        let rest_raw: Vec<(usize, Statement)> = if *stmt_index + 1 < raw.len() {
            raw[*stmt_index + 1..].to_vec()
        } else {
            Vec::new()
        };
        let pre: Vec<(usize, Statement)> = raw[..(*stmt_index).min(raw.len())].to_vec();
        let structured: Vec<Statement> = restructure_control_flow(pre, if_targets, switches)
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        if let Some(last_arm) = arms.get_mut(*arm) {
            last_arm.body = structured;
            // Falls into the join position (relocated past the switch).
            last_arm.breaks = false;
        }
        if let Some(broke) = arm_broke_to.get_mut(*arm) {
            *broke = None;
        }
        post = restructure_control_flow(rest_raw, if_targets, switches);
    }

    // Rewrite: append the store/return to each contributing arm.
    if dist_debug {
        let have = values.iter().filter(|v| v.is_some()).count();
        eprintln!(
            "[dist] stub@{} values={}/{}",
            stub.offset,
            have,
            values.len()
        );
    }
    for (arm, val) in arms.iter_mut().zip(values.iter()) {
        if dist_debug && val.is_some() {
            eprintln!(
                "[dist] stub@{} arm keys={:?} gets store",
                stub.offset, arm.keys
            );
        }
    }
    for (arm, val) in arms.iter_mut().zip(values) {
        let Some(val) = val else { continue };
        if is_return {
            arm.body.push(Statement::Return(Some(val)));
        } else if let Some(ref t) = target {
            arm.body.push(Statement::Assign {
                target: t.clone(),
                value: val,
            });
        }
    }

    match join_site {
        JoinSite::After { .. } => {
            // Drop the join statement itself.
            Some(DistributeOutcome {
                consumed_through: consumed_through + 1,
                post: Vec::new(),
            })
        }
        JoinSite::Absorbed { .. } => Some(DistributeOutcome {
            consumed_through,
            post,
        }),
    }
}
