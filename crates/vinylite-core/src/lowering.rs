//! Bytecode lowering: a linear stack-machine pass (`stack`) followed by a
//! pipeline of structure-recovery passes over the statement list. The
//! submodules group those passes by shape (pool access, expression helpers,
//! switches, control flow, try/catch folding, loops, conditions, naming,
//! locals); `lower_method_to_ast` below orchestrates them.

use crate::ast::{BinaryOp, Expression, MethodDecl, Statement, SwitchArm, UnaryOp};
use crate::bytecode::{Instruction, InstructionKind};
use crate::cfg::ControlFlowGraph;
use crate::classfile::ConstantPoolEntry;
use crate::descriptor::{count_params, parse_descriptor};
use crate::recovery::Recoverable;
use std::collections::HashMap;

type Pool = [Recoverable<ConstantPoolEntry>];

/// One synthetic lambda: impl parameters `(type, name)` (captures
/// first, then SAM parameters) plus the lowered statements.
pub type LambdaBody = (Vec<(String, String)>, Vec<Statement>);

/// Synthetic lambda bodies keyed by method name.
pub type LambdaBodies = HashMap<String, LambdaBody>;

mod conditions;
mod control;
mod expr;
mod locals;
mod loops;
mod naming;
mod pool;
mod post;
mod stack;
mod switches;
mod tryfold;
mod wraptry;

pub(crate) use conditions::*;
pub(crate) use control::*;
pub(crate) use expr::*;
pub(crate) use locals::*;
pub(crate) use loops::*;
pub(crate) use naming::*;
pub(crate) use pool::*;
pub(crate) use post::*;
pub(crate) use stack::*;
pub(crate) use switches::*;
pub(crate) use tryfold::*;
pub(crate) use wraptry::*;

#[allow(clippy::too_many_arguments)]
pub fn lower_method_to_ast(
    pool: &Pool,
    method_name: &str,
    method_descriptor: &str,
    method_signature: Option<&str>,
    code: &crate::classfile::CodeAttribute,
    this_class: &str,
    access_flags: u16,
    bootstrap_methods: &[crate::classfile::BootstrapMethodInfo],
    lambda_bodies: &LambdaBodies,
    // Own-class field name -> descriptor type, for condition shaping.
    // final fields are marked with a leading `!` in their mapped type so
    // the var-decl pass can spot local aliases (`buffer = this.buffer`).
    known_fields: &std::collections::HashMap<String, String>,
) -> MethodDecl {
    let (type_params, params, return_type) =
        crate::generics::generic_method_types_full(method_descriptor, method_signature);
    let mut param_names: Vec<String> = params
        .iter()
        .enumerate()
        .map(|(i, _)| format!("arg{i}"))
        .collect();

    // For enum constructors, use meaningful names: (String name, int ordinal)
    if method_name == "<init>" && params == ["java.lang.String", "int"] {
        param_names = vec!["name".to_string(), "ordinal".to_string()];
    }

    let instructions = &code.instructions;
    let cfg = ControlFlowGraph::build_from_instructions(instructions);
    // Unreachable code (dead traps after unconditional transfers) must not
    // corrupt linear stack simulation — yet recovery-first means it stays
    // visible in the output. Solution: compute dead instruction runs; the
    // stack machine sandboxes its operand stack across them (save on entry,
    // restore on exit), so dead pushes/pops never leak into live flow.
    // Exception handlers are seeded as entry points so their bodies count
    // as live.
    let handler_pcs: Vec<usize> = code
        .exception_table
        .iter()
        .map(|entry| entry.handler_pc as usize)
        .collect();
    let reachable = cfg.reachable_offsets(&handler_pcs);
    let mut keep: std::collections::HashSet<usize> = std::collections::HashSet::new();
    if let Some(first) = instructions.first() {
        keep.insert(first.offset);
    }
    for entry in &code.exception_table {
        keep.insert(entry.handler_pc as usize);
    }
    for ins in instructions {
        for target in ins.kind.branch_targets() {
            if target >= 0 {
                keep.insert(target as usize);
            }
        }
    }
    let mut sorted: Vec<&Instruction> = instructions.iter().collect();
    sorted.sort_by_key(|ins| ins.offset);
    // live[off] = false  →  statically dead (unreachable block, or follows
    // an unconditional transfer with no incoming edge).
    let mut live: std::collections::HashMap<usize, bool> = std::collections::HashMap::new();
    let mut diverged = false;
    for ins in &sorted {
        let alive = reachable.contains(&ins.offset) && (!diverged || keep.contains(&ins.offset));
        live.insert(ins.offset, alive);
        if alive {
            diverged = !ins.kind.has_fallthrough();
        }
    }
    let mut dead_runs: Vec<(usize, usize)> = Vec::new();
    let mut run_start: Option<usize> = None;
    let mut prev_off: Option<usize> = None;
    for ins in &sorted {
        if live.get(&ins.offset).copied().unwrap_or(true) {
            if let (Some(start), Some(prev)) = (run_start.take(), prev_off) {
                dead_runs.push((start, prev));
            }
        } else if run_start.is_none() {
            run_start = Some(ins.offset);
        }
        prev_off = Some(ins.offset);
    }
    if let (Some(start), Some(prev)) = (run_start, prev_off) {
        dead_runs.push((start, prev));
    }
    let dead_start: std::collections::HashSet<usize> = dead_runs.iter().map(|(s, _)| *s).collect();
    let dead_end: std::collections::HashSet<usize> = dead_runs.iter().map(|(_, e)| *e).collect();
    let all_instructions: Vec<Instruction> = cfg
        .blocks
        .iter()
        .flat_map(|b| b.instructions.iter().cloned())
        .collect();

    let is_static = access_flags & 0x0008 != 0 || method_name == "<clinit>";

    // CFR-style forward type inference: seeds from the method descriptor,
    // LocalVariableTable / LocalVariableTypeTable and StackMapTable frames.
    let type_env =
        crate::inference::infer_types(instructions, code, method_descriptor, is_static, pool);

    let max_locals = code.max_locals as usize;
    let handler_pcs: std::collections::HashSet<usize> = code
        .exception_table
        .iter()
        .map(|entry| entry.handler_pc as usize)
        .collect();
    let mut machine = StackMachine::new(
        pool,
        this_class,
        max_locals.max(1),
        is_static,
        bootstrap_methods.to_vec(),
        lambda_bodies.clone(),
        dead_start,
        dead_end,
        handler_pcs,
    );

    // Apply LocalVariableTable names if available (takes precedence over arg0/var_N)
    if let Some(lvt) = code.local_variable_table.as_deref() {
        let start_local = if is_static { 0 } else { 1 };
        for entry in lvt {
            let name = cp_utf8(pool, entry.name_index);
            // Skip numeric-only names (synthetic/temp variables) to avoid "39.append()" etc.
            if name != "this"
                && !name.chars().all(|c| c.is_ascii_digit())
                && (entry.index as usize) < machine.locals.len()
            {
                machine.locals[entry.index as usize] = Expression::Local(name.clone());
                // Also update param_names if this entry is a parameter
                if (entry.index as usize) >= start_local {
                    let param_idx = entry.index as usize - start_local;
                    if param_idx < param_names.len() {
                        param_names[param_idx] = name;
                    }
                }
            }
        }
    }

    // For instance methods, slot 0 is always `this`
    if !is_static
        && !machine.locals.is_empty()
        && let Expression::Local(ref name) = machine.locals[0]
        && name.starts_with("var_")
    {
        machine.locals[0] = Expression::Local("this".to_string());
    }

    // Initialize parameter locals (local 0 = this for instance methods)
    let start_local = if is_static { 0 } else { 1 };
    for (i, param_name) in param_names.iter().enumerate() {
        let local_idx = start_local + i;
        if local_idx < machine.locals.len() {
            // Only overwrite if it's still the default var_N (LVT takes precedence)
            if let Expression::Local(ref name) = machine.locals[local_idx]
                && name.starts_with("var_")
            {
                machine.locals[local_idx] = Expression::Local(param_name.clone());
            }
        }
    }
    machine.run(&all_instructions);

    // Prune dead noise: statically dead statements that carry no information
    // (returns/throws/gotos after a divergent statement, empty-stack
    // residue) are dropped. Informative dead code (dead switches, stores,
    // real throws) stays visible for analysts.
    machine.statements.retain(|(off, stmt)| {
        live.get(off).copied().unwrap_or(true) || !dead_stmt_is_droppable(stmt)
    });

    // Snapshot slot names for type attribution (slot -> source name).
    let slot_names: Vec<String> = machine.locals.iter().map(local_display_name).collect();

    // Locals the forward analysis positively typed as integral. Used to keep
    // `x == 0` / `x != 1` as real comparisons instead of collapsing them to
    // `!x` / `x` (which assumes `x` is boolean).
    let mut numeric_locals: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (slot, name) in slot_names.iter().enumerate() {
        if name.is_empty() || name == "this" {
            continue;
        }
        if let Some(ty) = type_env.locals.get(slot)
            && matches!(
                ty,
                crate::inference::JavaType::Int
                    | crate::inference::JavaType::Long
                    | crate::inference::JavaType::Char
                    | crate::inference::JavaType::Byte
                    | crate::inference::JavaType::Short
            )
        {
            numeric_locals.insert(name.clone());
        }
    }
    // Numeric own-class fields get the same protection against boolean
    // collapsing, keyed `fld:<name>` (field accesses carry no type in
    // the AST, unlike locals).
    for (fname, fty) in known_fields {
        if matches!(
            fty.trim_start_matches('!'),
            "byte" | "short" | "int" | "long" | "char" | "float" | "double"
        ) {
            numeric_locals.insert(format!("fld:{fname}"));
        }
    }

    // Restructure control flow (if/else from goto patterns)
    let restructured = restructure_control_flow(
        machine.statements,
        &machine.if_targets,
        &machine.switch_stubs,
    );

    // Build try/catch structure from exception table, then clean up goto markers
    let mut statements = if !code.exception_table.is_empty() {
        wrap_try_catch(
            restructured,
            &code.exception_table,
            pool,
            &mut Default::default(),
        )
    } else {
        restructured.into_iter().map(|(_, s)| s).collect()
    };

    // Pair monitorenter/monitorexit into synchronized blocks before any
    // shape-matching pass sees the marker statements as body noise.
    fold_synchronized_recursive(&mut statements);

    // Merge guard clauses (including inside while/if/try-catch bodies)
    merge_guards_recursive(&mut statements);

    // Clean up surviving @goto markers recursively
    remove_goto_markers(&mut statements);

    // Remove empty if blocks (decompilation artifacts)
    remove_empty_if_blocks(&mut statements);

    // Remove dead branches from constant conditions (opaque predicates
    // left over by constant folding, e.g. `if (0) ... else ...`).
    remove_dead_branches(&mut statements);

    simplify_conditions_recursive(&mut statements, &numeric_locals);

    // Non-boolean conditions (`i % 2`, `!(i % 2)`) are invalid Java; restore
    // explicit `!= 0` / `== 0` comparisons where the operand is not
    // boolean-shaped. Locals/invokes/field accesses stay bare: they are the
    // boolean re-typing heuristic's domain.
    ensure_boolean_conditions_recursive(&mut statements, &numeric_locals);

    // CFR-style ternary reconstruction: an if/else whose both branches only
    // assign the same variable (or return) collapses to `x = cond ? a : b`.
    reconstruct_ternaries_recursive(&mut statements);

    // javac encodes try-with-resources as: resource decl, try, close-on-exit,
    // Throwable handler with addSuppressed. Fold that shape back into
    // `try (resource) { ... }` and hoist duplicated finally blocks.
    finalize_try_shapes_recursive(&mut statements);

    // After try shaping, straight-line code after an always-returning
    // try/catch is unreachable: drop it.
    truncate_after_terminator_recursive(&mut statements);

    // Restructure for-each loops
    restructure_for_each_loops_recursive(&mut statements);

    // Canonicalize counted loops: `init; while (i < n) { ...; i++ }` -> for
    desugar_counted_loops_recursive(&mut statements);

    // For-each restructuring can expose new empty guards — sweep again.
    remove_empty_if_blocks(&mut statements);

    // Wrap any remaining catch handlers referencing 'e' into try-catch blocks
    wrap_unwrapped_catch_statements(&mut statements);

    // Late structural passes (try shaping, terminator truncation, loop
    // canonicalization) can expose fresh if/return adjacencies that did not
    // exist during the first ternary sweep — run it once more. Idempotent.
    reconstruct_ternaries_recursive(&mut statements);

    // Track local variable declarations
    let mut declared_vars: crate::lowering::naming::VarScope = std::collections::HashMap::new();
    for p in &param_names {
        declared_vars.insert(p.clone(), String::new());
    }
    declared_vars.insert("this".to_string(), String::new());
    for (name, ty) in known_fields {
        declared_vars.insert(name.clone(), ty.clone());
    }
    convert_assigns_to_var_decls_recursive(&mut statements, &mut declared_vars);

    // Attribute inferred types (descriptor/LVT/StackMap) and boolean usage.
    apply_inferred_types(&mut statements, &type_env, &slot_names);

    // Fix slot-reuse artifacts: hoist declarations used outside their scope,
    // then split names reused for incompatible types.
    let mut reserved: std::collections::HashSet<String> = known_fields.keys().cloned().collect();
    reserved.extend(param_names.iter().cloned());
    reserved.insert("this".to_string());
    // LVT-declared types per name (unambiguous only): fallback when a
    // hoisted declaration's own type is unknown (`var x = ...` can't render
    // a bare `var x;` at method top).
    let mut lvt_types: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut lvt_ambiguous: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Some(lvt) = code.local_variable_table.as_deref() {
        for entry in lvt {
            let name = cp_utf8(pool, entry.name_index);
            if name == "this" || name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let desc = cp_utf8(pool, entry.descriptor_index);
            if desc.is_empty() {
                continue;
            }
            let ty = crate::descriptor::parse_field_descriptor(&desc);
            match lvt_types.get(&name) {
                None if !lvt_ambiguous.contains(&name) => {
                    lvt_types.insert(name, ty);
                }
                Some(prev) if prev != &ty => {
                    lvt_types.remove(&name);
                    lvt_ambiguous.insert(name);
                }
                _ => {}
            }
        }
    }
    hoist_out_of_scope_decls(&mut statements, &reserved, &lvt_types);
    split_incompatible_local_reuse(&mut statements, &reserved);

    // Type attribution may have typed a local boolean/char while its
    // initializer is still an int literal (`boolean found = 0;`).
    coerce_literal_assigns(&mut statements, &param_names, &params);

    // Protectors stub method bodies with raw int constants (`iconst_0;
    // ireturn` in a ()Z method verifies on JVM but is not valid Java).
    // Coerce 0/1 return literals — including ternary arms — to false/true
    // when the declared return type is boolean.
    if method_returns_boolean(method_descriptor) {
        coerce_boolean_returns(&mut statements);
    }

    // Remove trailing void return
    if let Some(Statement::Return(None)) = statements.last() {
        statements.pop();
    }

    // Inner-class constructors assign the synthetic `this$0` field before
    // invoking `super()` in bytecode; Java requires the constructor call to
    // be the first statement.
    if method_name == "<init>" {
        hoist_constructor_call(&mut statements);
    }

    // Every catch handler is lowered with the variable name `e`; nested
    // handlers and locals named `e` therefore collide ("variable e is
    // already defined"). Rename the offending handlers to fresh names.
    dedupe_catch_vars(&mut statements, &param_names);

    // Restructuring sometimes leaves handler-tail code (which reads the
    // exception local in bytecode) after the try/catch, where the catch
    // variable is out of scope ("cannot find symbol: variable e").
    // Hoist such variables: declare before the try, assign in the catch.
    hoist_escaping_catch_vars(&mut statements, &param_names);

    MethodDecl {
        name: method_name.to_string(),
        statements,
        access_flags,
        return_type,
        param_types: params,
        param_names,
        class_name: this_class.replace('/', "."),
        type_params,
        // Filled in by the caller (lib.rs), which owns the constant pool
        // view needed for annotation rendering.
        annotations: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
