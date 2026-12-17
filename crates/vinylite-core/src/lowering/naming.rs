use super::*;

/// Convert a `JavaType` to a display string usable in a `VarDecl`.
/// `Unknown`/`Null` map to `None` so the renderer falls back to `var`
/// instead of emitting `Object`/`null` as a type (the `null local2` bug).
pub(crate) fn java_type_display(ty: &crate::inference::JavaType) -> Option<String> {
    match ty {
        crate::inference::JavaType::Unknown | crate::inference::JavaType::Null => None,
        other => Some(other.to_string()),
    }
}

/// Patch `VarDecl` types using the forward inference environment plus
/// boolean usage: a local used as a bare `if`/`while` condition is boolean.
pub(crate) fn apply_inferred_types(
    stmts: &mut [Statement],
    env: &crate::inference::TypeEnvironment,
    slot_names: &[String],
) {
    let mut name_types: HashMap<String, String> = HashMap::new();
    for (slot, name) in slot_names.iter().enumerate() {
        if name.is_empty() || name == "this" {
            continue;
        }
        if let Some(ty) = env.locals.get(slot)
            && let Some(display) = java_type_display(ty)
        {
            name_types.entry(name.clone()).or_insert(display);
        }
    }

    let mut bare_conditions = std::collections::HashSet::new();
    collect_bare_condition_names(stmts, &mut bare_conditions);

    apply_types_recursive(stmts, &name_types, &bare_conditions);
}

pub(crate) fn collect_bare_condition_names(
    stmts: &[Statement],
    out: &mut std::collections::HashSet<String>,
) {
    for stmt in stmts {
        match stmt {
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                collect_bare_names_in_expr(condition, out);
                collect_bare_condition_names(then_body, out);
                if let Some(eb) = else_body {
                    collect_bare_condition_names(eb, out);
                }
            }
            Statement::While { condition, body } => {
                collect_bare_names_in_expr(condition, out);
                collect_bare_condition_names(body, out);
            }
            Statement::Synchronized { body, .. } => {
                collect_bare_condition_names(body, out);
            }
            Statement::For {
                init,
                update,
                condition,
                body,
                ..
            } => {
                collect_bare_condition_names(init, out);
                collect_bare_condition_names(update, out);
                if let Some(cond) = condition {
                    collect_bare_names_in_expr(cond, out);
                }
                collect_bare_condition_names(body, out);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    collect_bare_condition_names(&arm.body, out);
                }
            }
            Statement::ForEach { body, .. } => collect_bare_condition_names(body, out),
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                collect_bare_condition_names(try_body, out);
                collect_bare_condition_names(catch_body, out);
            }
            _ => {}
        }
    }
}

pub(crate) fn collect_bare_names_in_expr(
    expr: &Expression,
    out: &mut std::collections::HashSet<String>,
) {
    // Only standalone/negated/conjuncted names imply `boolean`:
    // `if (x)`, `if (!x)`, `if (x && y)`. Operands of `==`/`!=`/relational
    // comparisons (including `x == null`, `x == 0` residue) say nothing.
    match expr {
        Expression::Local(name) => {
            out.insert(name.clone());
        }
        Expression::Unary { operand, .. } => collect_bare_names_in_expr(operand, out),
        Expression::Binary { left, right, op } => {
            if matches!(op, BinaryOp::BoolAnd | BinaryOp::BoolOr) {
                collect_bare_names_in_expr(left, out);
                collect_bare_names_in_expr(right, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn apply_types_recursive(
    stmts: &mut [Statement],
    name_types: &HashMap<String, String>,
    bare_conditions: &std::collections::HashSet<String>,
) {
    for stmt in stmts.iter_mut() {
        match stmt {
            Statement::VarDecl {
                target, var_type, ..
            } => {
                if bare_conditions.contains(target)
                    && matches!(var_type.as_deref(), None | Some("int"))
                {
                    *var_type = Some("boolean".to_string());
                } else if var_type.is_none()
                    && let Some(inferred) = name_types.get(target)
                {
                    *var_type = Some(inferred.clone());
                }
            }
            Statement::If {
                then_body,
                else_body,
                ..
            } => {
                apply_types_recursive(then_body, name_types, bare_conditions);
                if let Some(eb) = else_body {
                    apply_types_recursive(eb, name_types, bare_conditions);
                }
            }
            Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                apply_types_recursive(body, name_types, bare_conditions);
            }
            Statement::For {
                init, update, body, ..
            } => {
                apply_types_recursive(init, name_types, bare_conditions);
                apply_types_recursive(update, name_types, bare_conditions);
                apply_types_recursive(body, name_types, bare_conditions);
            }
            Statement::Switch { arms, .. } => {
                for arm in arms {
                    apply_types_recursive(&mut arm.body, name_types, bare_conditions);
                }
            }
            Statement::ForEach { body, .. } => {
                apply_types_recursive(body, name_types, bare_conditions);
            }
            Statement::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                apply_types_recursive(try_body, name_types, bare_conditions);
                apply_types_recursive(catch_body, name_types, bare_conditions);
            }
            _ => {}
        }
    }
}

/// Short display form of a dotted type (`java.lang.String` -> `String`,
/// `java.util.Map$Entry` -> `Entry`, arrays keep their brackets).
fn short_display_type(full: &str) -> String {
    let normalized = crate::ast::normalize_nested(full);
    normalized
        .rsplit('.')
        .next()
        .unwrap_or(&normalized)
        .to_string()
}

/// Confident numeric type of an expression known to be numeric, for
/// arithmetic result inference. None when not provably numeric.
fn confident_numeric_type(expr: &Expression) -> Option<&'static str> {
    match infer_expr_type(expr)?.as_str() {
        "byte" => Some("byte"),
        "short" => Some("short"),
        "int" => Some("int"),
        "long" => Some("long"),
        "float" => Some("float"),
        "double" => Some("double"),
        "char" => Some("char"),
        _ => None,
    }
}

fn numeric_promotion(a: &'static str, b: &'static str) -> &'static str {
    let rank = |t: &str| match t {
        "double" => 4,
        "float" => 3,
        "long" => 2,
        _ => 1,
    };
    if rank(a) >= rank(b) { a } else { b }
}

pub(crate) fn infer_expr_type(expr: &Expression) -> Option<String> {
    match expr {
        Expression::New { class, .. } => Some(class.clone()),
        Expression::Cast { target_type, .. } => Some(target_type.clone()),
        Expression::ConstString(_) => Some("String".to_string()),
        Expression::ConstInt(_) => Some("int".to_string()),
        Expression::ConstLong(_) => Some("long".to_string()),
        Expression::ConstFloat(_) => Some("float".to_string()),
        Expression::ConstDouble(_) => Some("double".to_string()),
        Expression::Concat { builder, .. } => Some(builder.clone()),
        Expression::NewArray { element_type, .. } => Some(format!("{element_type}[]")),
        Expression::Invoke { ret: Some(ret), .. } => Some(short_display_type(ret)),
        Expression::Binary { op, left, right } => match op {
            BinaryOp::Lt
            | BinaryOp::Gt
            | BinaryOp::Le
            | BinaryOp::Ge
            | BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::BoolAnd
            | BinaryOp::BoolOr => Some("boolean".to_string()),
            _ => {
                // String concatenation infers String when either side is.
                let left_str = matches!(left.as_ref(), Expression::ConstString(_))
                    || matches!(right.as_ref(), Expression::ConstString(_))
                    || matches!(left.as_ref(), Expression::Concat { .. })
                    || matches!(right.as_ref(), Expression::Concat { .. })
                    || infer_expr_type(left).as_deref() == Some("String")
                    || infer_expr_type(right).as_deref() == Some("String");
                if *op == BinaryOp::Add && left_str {
                    Some("String".to_string())
                } else {
                    match (confident_numeric_type(left), confident_numeric_type(right)) {
                        (Some(a), Some(b)) => Some(numeric_promotion(a, b).to_string()),
                        _ => None,
                    }
                }
            }
        },
        Expression::Unary {
            op: UnaryOp::Neg,
            operand,
        } => confident_numeric_type(operand).map(str::to_string),
        Expression::Ternary {
            then_expr,
            else_expr,
            ..
        } => {
            let a = infer_expr_type(then_expr);
            let b = infer_expr_type(else_expr);
            match (a, b) {
                (Some(x), Some(y)) if x == y => Some(x),
                (Some(x), None) => Some(x),
                (None, Some(y)) => Some(y),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(crate) fn infer_name_for_var(target: &str, value: &Expression) -> Option<String> {
    if !target.starts_with("var_") {
        return None;
    }
    match value {
        Expression::Invoke {
            ret: _,
            target: inv_target,
            ..
        } => {
            if inv_target.ends_with("ImageIO.read") || inv_target.ends_with(".read") {
                Some("bufferedImage".to_string())
            } else if inv_target.ends_with(".id") || inv_target == "id" {
                Some("id".to_string())
            } else if inv_target.ends_with(".iterator") {
                Some("iterator".to_string())
            } else {
                None
            }
        }
        Expression::Cast { target_type, .. } => {
            if target_type.ends_with("Module") {
                Some("module".to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn rename_var_in_stmts(stmts: &mut [Statement], old_name: &str, new_name: &str) {
    for stmt in stmts {
        match stmt {
            Statement::Assign { target, value } => {
                if target == old_name {
                    *target = new_name.to_string();
                }
                rename_var_in_expr(value, old_name, new_name);
            }
            Statement::VarDecl { target, value, .. } => {
                if target == old_name {
                    *target = new_name.to_string();
                }
                if let Some(v) = value {
                    rename_var_in_expr(v, old_name, new_name);
                }
            }
            Statement::Expression(expr) => rename_var_in_expr(expr, old_name, new_name),
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                rename_var_in_expr(condition, old_name, new_name);
                rename_var_in_stmts(then_body, old_name, new_name);
                if let Some(eb) = else_body {
                    rename_var_in_stmts(eb, old_name, new_name);
                }
            }
            Statement::While { condition, body } => {
                rename_var_in_expr(condition, old_name, new_name);
                rename_var_in_stmts(body, old_name, new_name);
            }
            Statement::Synchronized { body, .. } => {
                rename_var_in_stmts(body, old_name, new_name);
            }
            Statement::For {
                init,
                update,
                condition,
                body,
                ..
            } => {
                rename_var_in_stmts(init, old_name, new_name);
                rename_var_in_stmts(update, old_name, new_name);
                if let Some(cond) = condition {
                    rename_var_in_expr(cond, old_name, new_name);
                }
                rename_var_in_stmts(body, old_name, new_name);
            }
            Statement::Switch { discriminant, arms } => {
                rename_var_in_expr(discriminant, old_name, new_name);
                for arm in arms {
                    rename_var_in_stmts(&mut arm.body, old_name, new_name);
                }
            }
            Statement::ForEach {
                collection, body, ..
            } => {
                rename_var_in_expr(collection, old_name, new_name);
                rename_var_in_stmts(body, old_name, new_name);
            }
            Statement::TryCatch {
                try_body,
                catch_var,
                catch_body,
                resources,
                finally_body,
                ..
            } => {
                rename_var_in_stmts(resources, old_name, new_name);
                rename_var_in_stmts(try_body, old_name, new_name);
                if catch_var == old_name {
                    *catch_var = new_name.to_string();
                }
                rename_var_in_stmts(catch_body, old_name, new_name);
                if let Some(f) = finally_body {
                    rename_var_in_stmts(f, old_name, new_name);
                }
            }
            Statement::Return(Some(expr)) => rename_var_in_expr(expr, old_name, new_name),
            Statement::Unknown(text) => {
                *text = replace_identifier(text, old_name, new_name);
            }
            _ => {}
        }
    }
}

/// Replace whole-identifier occurrences of `old_name` in an opaque rendered
/// snippet (e.g. a `throw ...` that lowers to `Expression::Unknown`).
pub(crate) fn replace_identifier(text: &str, old_name: &str, new_name: &str) -> String {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let bytes: Vec<char> = text.chars().collect();
    let target: Vec<char> = old_name.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(&target) {
            let before_ok = i == 0 || !is_ident(bytes[i - 1]);
            let after = i + target.len();
            let after_ok = after >= bytes.len() || !is_ident(bytes[after]);
            if before_ok && after_ok {
                out.push_str(new_name);
                i = after;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

pub(crate) fn rename_var_in_expr(expr: &mut Expression, old_name: &str, new_name: &str) {
    match expr {
        Expression::Local(name) if name == old_name => {
            *name = new_name.to_string();
        }
        Expression::FieldAccess { object, .. } => rename_var_in_expr(object, old_name, new_name),
        Expression::Binary { left, right, .. } => {
            rename_var_in_expr(left, old_name, new_name);
            rename_var_in_expr(right, old_name, new_name);
        }
        Expression::Unary { operand, .. } => rename_var_in_expr(operand, old_name, new_name),
        Expression::Cast { expr, .. } => rename_var_in_expr(expr, old_name, new_name),
        Expression::InstanceOf { expr, .. } => rename_var_in_expr(expr, old_name, new_name),
        Expression::New { args, .. } => {
            for a in args {
                rename_var_in_expr(a, old_name, new_name);
            }
        }
        Expression::Invoke { target, args, .. } => {
            if target == old_name {
                *target = new_name.to_string();
            } else if target.starts_with(&format!("{old_name}.")) {
                *target = format!("{new_name}{}", &target[old_name.len()..]);
            }
            for a in args {
                rename_var_in_expr(a, old_name, new_name);
            }
        }
        Expression::Lambda { body, .. } => rename_var_in_stmts(body, old_name, new_name),
        Expression::Concat { parts, .. } => {
            for part in parts {
                rename_var_in_expr(part, old_name, new_name);
            }
        }
        Expression::Unknown(text) => {
            *text = replace_identifier(text, old_name, new_name);
        }
        _ => {}
    }
}

/// Local declarations keyed by name with their type. A leading `!` in the
/// type marks an own-class `final` field, whose name must not be reused as
/// a local (`x = this.x` needs its own declaration).
pub type VarScope = std::collections::HashMap<String, String>;

pub(crate) fn convert_assigns_to_var_decls_recursive(
    stmts: &mut [Statement],
    declared_vars: &mut VarScope,
) {
    let mut i = 0;
    while i < stmts.len() {
        if let Statement::Assign {
            ref target,
            ref value,
        } = stmts[i]
        {
            let final_alias = declared_vars
                .get(target)
                .is_some_and(|ty| ty.starts_with('!'));
            if !target.contains('.')
                && !target.contains('[')
                && !target.starts_with('$')
                && target != "this"
                && !declared_vars.contains_key(target)
                || final_alias
            {
                let name_to_use = if final_alias {
                    // Alias of a final field: give it a private name so the
                    // source has both `this.<field>` and a local copy.
                    let mut n = 2usize;
                    loop {
                        let cand = format!("{target}_{n}");
                        if !declared_vars.contains_key(&cand) {
                            break cand;
                        }
                        n += 1;
                    }
                } else if target.starts_with("var_") {
                    if let Some(better) = infer_name_for_var(target, value) {
                        if !declared_vars.contains_key(&better) {
                            better
                        } else {
                            target.clone()
                        }
                    } else {
                        target.clone()
                    }
                } else {
                    target.clone()
                };

                let old_target = target.clone();
                let val_clone = value.clone();
                declared_vars.insert(name_to_use.clone(), String::new());
                let var_type = infer_expr_type(&val_clone);
                stmts[i] = Statement::VarDecl {
                    target: name_to_use.clone(),
                    var_type,
                    value: Some(val_clone),
                };
                if name_to_use != old_target {
                    rename_var_in_stmts(&mut stmts[i + 1..], &old_target, &name_to_use);
                }
            }
        } else {
            let stmt = &mut stmts[i];
            match stmt {
                Statement::VarDecl {
                    target, var_type, ..
                } => {
                    declared_vars.insert(target.clone(), var_type.clone().unwrap_or_default());
                }
                Statement::Expression(expr) => {
                    convert_assigns_in_expr(expr, declared_vars);
                }
                Statement::ForEach { var_name, body, .. } => {
                    declared_vars.insert(var_name.clone(), var_type_dummy(declared_vars, var_name));
                    convert_assigns_to_var_decls_recursive(body, declared_vars);
                }
                Statement::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    convert_assigns_to_var_decls_recursive(then_body, declared_vars);
                    if let Some(else_b) = else_body {
                        convert_assigns_to_var_decls_recursive(else_b, declared_vars);
                    }
                }
                Statement::While { body, .. } | Statement::Synchronized { body, .. } => {
                    convert_assigns_to_var_decls_recursive(body, declared_vars);
                }
                Statement::For {
                    init, update, body, ..
                } => {
                    // Init may declare the loop variable; the body then sees
                    // it as declared. Update clauses cannot declare.
                    convert_assigns_to_var_decls_recursive(init, declared_vars);
                    convert_assigns_to_var_decls_recursive(body, declared_vars);
                    convert_assigns_to_var_decls_recursive(update, declared_vars);
                }
                Statement::Switch { arms, .. } => {
                    // Arms share the switch block scope (like straight-line
                    // code), so thread the same declaration set through.
                    for arm in arms {
                        convert_assigns_to_var_decls_recursive(&mut arm.body, declared_vars);
                    }
                }
                Statement::TryCatch {
                    try_body,
                    catch_body,
                    catch_var,
                    ..
                } => {
                    convert_assigns_to_var_decls_recursive(try_body, declared_vars);
                    declared_vars.insert(catch_var.clone(), String::new());
                    convert_assigns_to_var_decls_recursive(catch_body, declared_vars);
                }
                _ => {}
            }
        }
        i += 1;
    }
}

fn var_type_dummy(scope: &VarScope, name: &str) -> String {
    scope.get(name).cloned().unwrap_or_default()
}

pub(crate) fn convert_assigns_in_expr(expr: &mut Expression, declared_vars: &VarScope) {
    match expr {
        Expression::Lambda { body, params } => {
            let mut child_vars = declared_vars.clone();
            for (_, name) in params {
                child_vars.insert(name.clone(), String::new());
            }
            child_vars.insert("this".to_string(), String::new());
            convert_assigns_to_var_decls_recursive(body, &mut child_vars);
        }
        Expression::Binary { left, right, .. } => {
            convert_assigns_in_expr(left, declared_vars);
            convert_assigns_in_expr(right, declared_vars);
        }
        Expression::Unary { operand, .. } => convert_assigns_in_expr(operand, declared_vars),
        Expression::FieldAccess { object, .. } => convert_assigns_in_expr(object, declared_vars),
        Expression::Cast { expr, .. } => convert_assigns_in_expr(expr, declared_vars),
        Expression::InstanceOf { expr, .. } => convert_assigns_in_expr(expr, declared_vars),
        Expression::New { args, .. } => {
            for a in args {
                convert_assigns_in_expr(a, declared_vars);
            }
        }
        Expression::Invoke { args, .. } => {
            for a in args {
                convert_assigns_in_expr(a, declared_vars);
            }
        }
        Expression::Concat { parts, .. } => {
            for part in parts {
                convert_assigns_in_expr(part, declared_vars);
            }
        }
        _ => {}
    }
}

/// True for assignment targets that denote plain locals (not field/array/synthetic).
pub(crate) fn is_plain_local_target(target: &str) -> bool {
    !target.contains('.') && !target.contains('[') && !target.starts_with('$') && target != "this"
}

/// Normalize a type string for compatibility checks: trim + strip generics.
pub(crate) fn norm_local_ty(ty: &str) -> String {
    let t = ty.trim();
    match t.split_once('<') {
        Some((base, _)) => base.trim().to_string(),
        None => t.to_string(),
    }
}

pub(crate) fn is_boxing_pair(a: &str, b: &str) -> bool {
    matches!(
        (a, b),
        ("int", "Integer")
            | ("Integer", "int")
            | ("long", "Long")
            | ("Long", "long")
            | ("boolean", "Boolean")
            | ("Boolean", "boolean")
            | ("char", "Character")
            | ("Character", "char")
            | ("byte", "Byte")
            | ("Byte", "byte")
            | ("short", "Short")
            | ("Short", "short")
            | ("float", "Float")
            | ("Float", "float")
            | ("double", "Double")
            | ("Double", "double")
    )
}

/// Declared type `declared_ty` accepts a store of `value_ty` without a
/// javac "incompatible types" error (conservative approximation).
/// Unknown (None) on either side is compatible; `Object` accepts anything.
pub(crate) fn local_types_compatible(declared_ty: Option<&str>, value_ty: Option<&str>) -> bool {
    match (declared_ty, value_ty) {
        (Some(d), Some(v)) => {
            let (dn, vn) = (norm_local_ty(d), norm_local_ty(v));
            dn == vn || dn == "Object" || dn == "java.lang.Object" || is_boxing_pair(&dn, &vn)
        }
        _ => true,
    }
}
