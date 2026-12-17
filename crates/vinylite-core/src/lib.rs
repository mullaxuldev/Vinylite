pub mod ast;
pub mod bytecode;
pub mod cfg;
pub mod classfile;
pub mod classpath;
pub mod descriptor;
pub mod diagnostic;
pub mod generics;
pub mod inference;
pub mod jar;
pub mod loop_detect;
pub mod lowering;
pub mod recovery;
pub mod zipmini;

pub use ast::{
    BinaryOp, ClassDecl, Expression, MethodDecl, Statement, SwitchArm, normalize_nested,
};
pub use classfile::{
    BootstrapMethodInfo, ClassFile, ClassFileParser, ConstantPoolEntry, StackMapFrame,
    VerificationType,
};
pub use classpath::Classpath;
pub use descriptor::parse_descriptor;
pub use diagnostic::{Diagnostic, Severity};
pub use jar::{JarEntry, deobfuscate_name, parse_jar};
pub use recovery::Recoverable;

/// First line emitted at the top of every decompiled file.
pub fn watermark() -> String {
    format!(
        "// Decompiled by Vinylite v{} (https://github.com/oaniggggga/vinylite)",
        env!("CARGO_PKG_VERSION")
    )
}

#[derive(Debug, Clone)]
pub struct DecompileReport {
    pub class: Option<ClassFile>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn inspect_class(bytes: &[u8]) -> DecompileReport {
    let mut parser = ClassFileParser::new(bytes);
    let class = parser.parse().ok();

    DecompileReport {
        class,
        diagnostics: parser.into_diagnostics(),
    }
}

pub fn decompile_class(bytes: &[u8]) -> String {
    let report = inspect_class(bytes);
    match &report.class {
        Some(class) => {
            let class_decl = build_class_decl(class);
            class_decl.render()
        }
        None => "// class unrecoverable\n".to_string(),
    }
}

/// Like [`decompile_class`], but hierarchy queries (currently `@Override`
/// beyond `java.lang.Object`) resolve against `classpath`, which should
/// contain the archive being decompiled plus any `--classpath` entries.
pub fn decompile_class_with_classpath(bytes: &[u8], classpath: &mut Classpath) -> String {
    let report = inspect_class(bytes);
    match &report.class {
        Some(class) => {
            let class_decl = build_class_decl_with_classpath(class, Some(classpath));
            class_decl.render()
        }
        None => "// class unrecoverable\n".to_string(),
    }
}

/// True when an annotation type can be honored by a recompilation of the
/// rendered source: `java.lang` implicits and other `java.*` types come
/// from the JDK, same-package types resolve through the package, and
/// anything else must be present in the indexed classpath. Compile-only
/// annotations that were never shipped (e.g. Error Prone's
/// `@CanIgnoreReturnValue`) fail every check and are dropped instead of
/// rendering as unresolvable imports. With no classpath indexed, keep
/// everything (single-class mode has no evidence either way).
fn annotation_type_resolvable(
    type_name: &str,
    this_pkg: Option<&str>,
    classpath: Option<&mut Classpath>,
) -> bool {
    let dotted = normalize_nested(type_name);
    if is_java_lang_implicit(&dotted) || dotted.starts_with("java.") {
        return true;
    }
    if let Some(pkg) = this_pkg
        && dotted.len() > pkg.len()
        && dotted.starts_with(pkg)
        && dotted[pkg.len()..].starts_with('.')
    {
        return true;
    }
    let Some(cp) = classpath else {
        return true;
    };
    if cp.is_empty() {
        return true;
    }
    let segments: Vec<&str> = dotted.split('.').collect();
    if cp.contains(&segments.join("/")) {
        return true;
    }
    // Nested type: package segments slash-joined, class segments $-joined.
    for k in 1..segments.len() {
        let internal = format!("{}${}", segments[..k].join("/"), segments[k..].join("$"));
        if cp.contains(&internal) {
            return true;
        }
    }
    false
}

/// Short-rendered annotation strings for a method: bytecode annotations
/// first, then `@Deprecated` (flag or attribute), then `@Override` — for the
/// five `java.lang.Object` methods (provable without a hierarchy) or any
/// method the `classpath` hierarchy confirms as an override.
fn rendered_method_annotations(
    method: &crate::classfile::MethodInfo,
    method_name: &str,
    descriptor: &str,
    class_internal_name: &str,
    this_pkg: Option<&str>,
    classpath: Option<&mut Classpath>,
) -> Vec<String> {
    let mut classpath = classpath;
    let mut out: Vec<String> = method
        .annotations
        .iter()
        .filter(|a| annotation_type_resolvable(&a.type_name, this_pkg, classpath.as_deref_mut()))
        .map(|a| a.render_short())
        .collect();
    if method.deprecated
        && !method
            .annotations
            .iter()
            .any(|a| a.type_name == "java.lang.Deprecated")
    {
        out.push("Deprecated".to_string());
    }
    let hierarchy_override = classpath.is_some_and(|cp| {
        cp.is_override(
            class_internal_name,
            method_name,
            descriptor,
            method.access_flags,
        )
    });
    if (hierarchy_override
        || is_object_override(
            method_name,
            descriptor,
            method.access_flags,
            class_internal_name,
        ))
        && !out.iter().any(|a| a == "Override")
    {
        out.push("Override".to_string());
    }
    out
}

/// True for instance methods that provably override `java.lang.Object`:
/// `equals/hashCode/toString/clone/finalize` with exact descriptors.
/// No hierarchy needed — any instance method with these signatures (outside
/// `java.lang.Object` itself) overrides Object.
fn is_java_lang_implicit(dot_name: &str) -> bool {
    if let Some(rest) = dot_name.strip_prefix("java.lang.") {
        // Only top-level java.lang classes are implicit (Object, String, etc.)
        // Subpackages like java.lang.reflect.*, java.lang.annotation.* are NOT implicit!
        !rest.contains('.')
    } else {
        false
    }
}

/// True for instance methods that provably override `java.lang.Object`:
/// `equals/hashCode/toString/clone/finalize` with exact descriptors.
/// No hierarchy needed — any instance method with these signatures (outside
/// `java.lang.Object` itself) overrides Object.
fn is_object_override(
    method_name: &str,
    descriptor: &str,
    access_flags: u16,
    class_internal_name: &str,
) -> bool {
    if access_flags & 0x0008 != 0 || class_internal_name == "java/lang/Object" {
        return false;
    }
    matches!(
        (method_name, descriptor),
        ("equals", "(Ljava/lang/Object;)Z")
            | ("hashCode", "()I")
            | ("toString", "()Ljava/lang/String;")
            | ("clone", "()Ljava/lang/Object;")
            | ("finalize", "()V")
    )
}

/// Short-rendered annotation strings for a field or class.
fn rendered_member_annotations(
    annotations: &[crate::classfile::Annotation],
    deprecated: bool,
    this_pkg: Option<&str>,
    classpath: Option<&mut Classpath>,
) -> Vec<String> {
    let mut classpath = classpath;
    let mut out: Vec<String> = annotations
        .iter()
        .filter(|a| annotation_type_resolvable(&a.type_name, this_pkg, classpath.as_deref_mut()))
        .map(|a| a.render_short())
        .collect();
    if deprecated
        && !annotations
            .iter()
            .any(|a| a.type_name == "java.lang.Deprecated")
    {
        out.push("Deprecated".to_string());
    }
    out
}

pub fn build_class_decl(class: &ClassFile) -> ClassDecl {
    build_class_decl_with_classpath(class, None)
}

pub fn build_class_decl_with_classpath(
    class: &ClassFile,
    mut classpath: Option<&mut Classpath>,
) -> ClassDecl {
    let class_name = get_class_name(class).unwrap_or_else(|| "Unknown".to_string());
    let dot_name = internal_name_to_dot(&class_name);

    // Extract package from non-normalized name (using / as separator)
    let (package, _) = match dot_name.rfind('.') {
        Some(pos) => (
            Some(dot_name[..pos].to_string()),
            dot_name[pos + 1..].to_string(),
        ),
        None => (None, dot_name.clone()),
    };

    // Extract simple name from normalized name (converting $Inner to .Inner)
    let dot_name_normalized = normalize_nested(&dot_name);
    let simple_name = match dot_name_normalized.rfind('.') {
        Some(pos) => dot_name_normalized[pos + 1..].to_string(),
        None => dot_name_normalized,
    };

    // Resolve super class and interfaces using generic Signature when available
    let (type_params, super_name, interfaces) = if let Some(sig) = class.signature.as_deref()
        && let Some(parsed) = generics::parse_class_signature(sig)
    {
        let (tp, sup, ifaces) = generics::format_class_sig(&parsed);
        // Canonical nested form (`java.util.Map.Entry`), not binary `$`.
        let ifaces_dotted: Vec<String> = ifaces
            .iter()
            .map(|i| normalize_nested(&internal_name_to_dot(i)))
            .collect();
        (tp, Some(normalize_nested(&sup)), ifaces_dotted)
    } else {
        let sup = generics::generic_super_name(
            get_class_name_from_pool(&class.constant_pool, class.super_class)
                .map(|s| internal_name_to_dot(&s)),
            class.signature.as_deref(),
        );
        let ifaces_dotted: Vec<String> = class
            .interfaces
            .iter()
            .map(|i| normalize_nested(&internal_name_to_dot(i)))
            .collect();
        (
            String::new(),
            sup.map(|s| normalize_nested(&s)),
            ifaces_dotted,
        )
    };
    let type_params = with_undeclared_type_vars(class, type_params);

    let is_interface = class.access_flags & 0x0200 != 0;
    let is_annotation = is_interface && class.access_flags & 0x2000 != 0;

    // Detect enum: direct subclass of java.lang.Enum (possibly with type args).
    // NOTE: anonymous enum-constant subclasses (e.g. `Foo$1`) must NOT count
    // as enums even if they carry ACC_ENUM — their superclass is the enum
    // itself, not java.lang.Enum.
    let is_enum = super_name
        .as_ref()
        .map(|s| s.split('<').next().unwrap_or(s) == "java.lang.Enum")
        .unwrap_or(false);

    // Collect known field names with their descriptor types (field
    // accesses on numeric fields must not collapse `f == 0` to `!f`).
    let known_fields: std::collections::HashMap<String, String> = class
        .fields
        .iter()
        .filter_map(|f| {
            get_utf8_from_pool(&class.constant_pool, f.name_index).map(|name| {
                let ty = get_utf8_from_pool(&class.constant_pool, f.descriptor_index)
                    .map(|d| crate::descriptor::parse_field_descriptor(&d))
                    .unwrap_or_default();
                // `final` instance fields keep their type with a `!` marker so the
                // var-decl pass can tell a local alias (`x = this.x`) from a
                // real reassignment. Static finals are excluded: their
                // <clinit> initializers must stay `Assign` statements, or
                // field initializers vanish from the rendered source.
                let is_static = f.access_flags & 0x0008 != 0;
                let ty = if f.access_flags & 0x0010 != 0 && !is_static {
                    format!("!{ty}")
                } else {
                    ty
                };
                (name, ty)
            })
        })
        .collect();

    // Multi-pass: collect lambda bodies until stable (handles nested lambdas).
    // Params travel with the body: the invokedynamic site only knows capture
    // counts, so SAM parameter names/types must come from the impl method.
    let mut lambda_bodies: crate::lowering::LambdaBodies = std::collections::HashMap::new();
    let mut all_method_decls: Vec<crate::ast::MethodDecl> = Vec::new();

    // Repeatedly lower lambda methods until bodies stabilize (handles nested lambdas)
    loop {
        let mut changed = false;
        for method in &class.methods {
            let method_name = get_method_name(class, method);
            if !method_name.starts_with("lambda$") {
                continue;
            }
            let descriptor = get_utf8_from_pool(&class.constant_pool, method.descriptor_index)
                .unwrap_or_else(|| "()V".to_string());

            let method_decl = if let Some(code) = &method.code {
                lowering::lower_method_to_ast(
                    &class.constant_pool,
                    &method_name,
                    &descriptor,
                    method.signature.as_deref(),
                    code,
                    &class_name,
                    method.access_flags,
                    &class.bootstrap_methods,
                    &lambda_bodies,
                    &known_fields,
                )
            } else {
                let (type_params, params, return_type) =
                    generics::generic_method_types_full(&descriptor, method.signature.as_deref());
                let param_names: Vec<String> = params
                    .iter()
                    .enumerate()
                    .map(|(i, _p)| format!("arg{i}"))
                    .collect();
                MethodDecl {
                    name: method_name.clone(),
                    statements: vec![],
                    access_flags: method.access_flags,
                    return_type,
                    param_types: params,
                    param_names,
                    class_name: simple_name.clone(),
                    type_params,
                    annotations: Vec::new(),
                }
            };

            // Insert unconditionally: empty bodies are real lambdas
            // (`() -> {}` compiles to an empty synthetic method); skipping
            // them sent the indy handler down the call-the-synthetic path.
            let entry = (
                method_decl
                    .param_types
                    .iter()
                    .cloned()
                    .zip(method_decl.param_names.iter().cloned())
                    .collect::<Vec<_>>(),
                method_decl.statements.clone(),
            );
            let old = lambda_bodies.insert(method_name.clone(), entry.clone());
            if old.as_ref() != Some(&entry) {
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Pass 2a: lower <clinit> first to extract static field initializers
    let mut static_inits = std::collections::HashMap::new();
    for method in &class.methods {
        let method_name = get_method_name(class, method);
        if method_name != "<clinit>" {
            continue;
        }
        let descriptor = get_utf8_from_pool(&class.constant_pool, method.descriptor_index)
            .unwrap_or_else(|| "()V".to_string());

        let mut clinit_decl = if let Some(code) = &method.code {
            lowering::lower_method_to_ast(
                &class.constant_pool,
                &method_name,
                &descriptor,
                method.signature.as_deref(),
                code,
                &class_name,
                method.access_flags,
                &class.bootstrap_methods,
                &lambda_bodies,
                &known_fields,
            )
        } else {
            MethodDecl {
                name: method_name.clone(),
                statements: vec![],
                access_flags: method.access_flags,
                return_type: "void".to_string(),
                param_types: vec![],
                param_names: vec![],
                class_name: simple_name.clone(),
                type_params: String::new(),
                annotations: Vec::new(),
            }
        };

        // Extract static field initializers from <clinit> statements
        for stmt in &clinit_decl.statements {
            if let Statement::Assign { target, value } = stmt {
                static_inits.insert(target.clone(), value.clone());
            }
        }
        // Clear the <clinit> body since initializers are now in field declarations
        clinit_decl.statements.clear();
    }

    // Pass 2b: lower all other non-lambda methods with lambda bodies available
    for method in &class.methods {
        let method_name = get_method_name(class, method);
        if method_name.starts_with("lambda$") || method_name == "<clinit>" {
            continue;
        }
        let descriptor = get_utf8_from_pool(&class.constant_pool, method.descriptor_index)
            .unwrap_or_else(|| "()V".to_string());

        let mut method_decl = if let Some(code) = &method.code {
            lowering::lower_method_to_ast(
                &class.constant_pool,
                &method_name,
                &descriptor,
                method.signature.as_deref(),
                code,
                &class_name,
                method.access_flags,
                &class.bootstrap_methods,
                &lambda_bodies,
                &known_fields,
            )
        } else {
            let (type_params, params, return_type) =
                generics::generic_method_types_full(&descriptor, method.signature.as_deref());
            let param_names: Vec<String> = params
                .iter()
                .enumerate()
                .map(|(i, _p)| format!("arg{i}"))
                .collect();
            MethodDecl {
                name: method_name.clone(),
                statements: vec![],
                access_flags: method.access_flags,
                return_type,
                param_types: params,
                param_names,
                class_name: simple_name.clone(),
                type_params,
                annotations: rendered_method_annotations(
                    method,
                    &method_name,
                    &descriptor,
                    &class_name,
                    package.as_deref(),
                    classpath.as_deref_mut(),
                ),
            }
        };

        // Enum constructors carry the compiler-synthesized
        // `(String name, int ordinal)` prefix and an illegal
        // `super(name, ordinal)` call (enums cannot call `super`). Strip the
        // prefix and drop the constructor entirely when nothing declared
        // remains.
        if is_enum
            && method_name == "<init>"
            && method_decl.param_types.len() >= 2
            && method_decl.param_types[0] == "java.lang.String"
            && method_decl.param_types[1] == "int"
        {
            method_decl.param_types.drain(0..2);
            method_decl.param_names.drain(0..2);
            if matches!(
                method_decl.statements.first(),
                Some(Statement::Expression(Expression::Invoke { target, .. })) if target == "super"
            ) {
                method_decl.statements.remove(0);
            }
            if method_decl.param_types.is_empty() && method_decl.statements.is_empty() {
                continue;
            }
        }

        method_decl.name = method_name;
        method_decl.access_flags = method.access_flags;
        // Annotations render from pool-free short strings computed here,
        // where the descriptor and flags are still at hand.
        if method_decl.annotations.is_empty() {
            method_decl.annotations = rendered_method_annotations(
                method,
                &get_method_name(class, method),
                &descriptor,
                &class_name,
                package.as_deref(),
                classpath.as_deref_mut(),
            );
        }
        all_method_decls.push(method_decl);
    }

    // Filter out lambda methods — they've been inlined — plus bridge and
    // synthetic methods (real source never declares them; CFR/Vineflower
    // hide them too). Filtering happens here, not earlier, because lambda
    // bodies must still be lowered above for inlining.
    const HIDDEN_METHOD_FLAGS: u16 = 0x0040 | 0x1000; // BRIDGE | SYNTHETIC
    let methods: Vec<_> = all_method_decls
        .into_iter()
        .filter(|m| {
            !m.name.starts_with("lambda$")
                && (m.access_flags & HIDDEN_METHOD_FLAGS == 0
                    // Synthetic accessors (`access$000`) are called by name
                    // from nested classes; hiding them leaves dangling
                    // references. Their bodies are plain delegates and
                    // render like ordinary methods.
                    || (m.name.starts_with("access$")
                        && m.access_flags & 0x0040 == 0))
        })
        .collect();

    // Collect enum constants from static field initializers
    let enum_constants = if is_enum {
        collect_enum_constants(class, &static_inits)
    } else {
        vec![]
    };

    // Collect fields (prefer generic Signatures, e.g. `List<String>`)
    let mut fields = Vec::new();
    for f in &class.fields {
        let name = get_utf8_from_pool(&class.constant_pool, f.name_index)
            .unwrap_or_else(|| format!("field#{}", f.name_index));
        let descriptor = get_utf8_from_pool(&class.constant_pool, f.descriptor_index)
            .unwrap_or_else(|| "Ljava/lang/Object;".to_string());
        let field_type = generics::generic_field_type(&descriptor, f.signature.as_deref());
        // A synthetic `this$N` back-reference is typed by its descriptor,
        // which is erased (raw outer class). When the enclosing type chain
        // carries type arguments, the outer type IS the field's type, so
        // inherit them: `TypeAdapter.this$0` must stay `TypeAdapter<T>` or
        // every `this$0.read(...)` returns `Object` and cannot convert to T.
        let field_type = if name.starts_with("this$")
            && !field_type.contains('<')
            && let Some(super_ty) = super_name.as_ref()
            && let Some((base, _)) = super_ty.split_once('<')
            && base == field_type
        {
            super_ty.clone()
        } else {
            field_type
        };
        let initial_value = static_inits.get(&name).cloned();
        fields.push(ast::FieldDecl {
            name,
            field_type,
            access_flags: f.access_flags,
            initial_value,
            annotations: rendered_member_annotations(
                &f.annotations,
                f.deprecated,
                package.as_deref(),
                classpath.as_deref_mut(),
            ),
        });
    }

    // Re-collect referenced classes for imports now that fields/methods/classes are fully populated
    let imports = collect_imports(class, &class_name);

    let this_class_idx = class.this_class;
    let inner_class_stubs: Vec<(String, String)> = class
        .inner_classes
        .iter()
        .filter(|ic| ic.outer_class_index == this_class_idx)
        .filter_map(|ic| {
            let simple = get_utf8_from_pool(&class.constant_pool, ic.inner_name_index)?;
            let access = ic.inner_class_access_flags;
            let kind = if access & 0x2000 != 0 {
                "@interface"
            } else if access & 0x0200 != 0 {
                "interface"
            } else if access & 0x4000 != 0 {
                "enum"
            } else {
                "class"
            };
            Some((kind.to_string(), simple))
        })
        .collect();

    ClassDecl {
        name: simple_name,
        package: package.clone(),
        imports,
        fields,
        methods,
        access_flags: class.access_flags,
        super_name,
        interfaces,
        type_params,
        is_enum,
        is_interface,
        is_annotation,
        enum_constants,
        annotations: rendered_member_annotations(
            &class.annotations,
            class.deprecated,
            package.as_deref(),
            classpath,
        ),
        inner_class_stubs,
    }
}

fn collect_type_vars(sig: &generics::GenericSignature, out: &mut Vec<String>) {
    match sig {
        generics::GenericSignature::TypeVar(name) => {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        generics::GenericSignature::Class { args, .. } => {
            for arg in args {
                collect_type_vars(arg, out);
            }
        }
        generics::GenericSignature::Array(inner)
        | generics::GenericSignature::Extends(inner)
        | generics::GenericSignature::Super(inner) => collect_type_vars(inner, out),
        generics::GenericSignature::Wildcard | generics::GenericSignature::Primitive(_) => {}
    }
}

/// Anonymous subclasses of parameterized types (`TypeAdapter$1 extends
/// TypeAdapter<T>`) inherit the OUTER class's type variables without
/// declaring any, so every bare `T` in the rendered file is unresolved
/// ("cannot find symbol: class T"). Harvest every type variable the
/// class Signature and member signatures use but the class does not
/// declare (method-scoped variables excluded) and declare them bare.
fn with_undeclared_type_vars(class: &ClassFile, type_params: String) -> String {
    // Names already declared, from the formatted `<A, B extends X>` string.
    let mut declared: Vec<String> = Vec::new();
    if type_params.starts_with('<') && type_params.ends_with('>') {
        let inner = &type_params[1..type_params.len() - 1];
        let mut depth = 0i32;
        let mut current = String::new();
        let mut parts: Vec<String> = Vec::new();
        for ch in inner.chars() {
            match ch {
                '<' => depth += 1,
                '>' => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(std::mem::take(&mut current));
                    continue;
                }
                _ => {}
            }
            current.push(ch);
        }
        parts.push(current);
        for part in parts {
            let name = part.split_whitespace().next().unwrap_or("");
            if !name.is_empty() {
                declared.push(name.to_string());
            }
        }
    }

    let mut used: Vec<String> = Vec::new();
    if let Some(parsed) = class
        .signature
        .as_deref()
        .and_then(generics::parse_class_signature)
    {
        collect_type_vars(&parsed.super_class, &mut used);
        for iface in &parsed.interfaces {
            collect_type_vars(iface, &mut used);
        }
        for tp in &parsed.type_params {
            if let Some(bound) = &tp.bound {
                collect_type_vars(bound, &mut used);
            }
            for bound in &tp.interface_bounds {
                collect_type_vars(bound, &mut used);
            }
        }
    }
    for f in &class.fields {
        if let Some(sig) = f.signature.as_deref().and_then(generics::parse_signature) {
            collect_type_vars(&sig, &mut used);
        }
    }
    for m in &class.methods {
        let Some(sig) = m
            .signature
            .as_deref()
            .and_then(generics::parse_method_signature)
        else {
            continue;
        };
        let own: Vec<&str> = sig.type_params.iter().map(|tp| tp.name.as_str()).collect();
        let mut found: Vec<String> = Vec::new();
        for tp in &sig.type_params {
            if let Some(bound) = &tp.bound {
                collect_type_vars(bound, &mut found);
            }
            for bound in &tp.interface_bounds {
                collect_type_vars(bound, &mut found);
            }
        }
        for p in &sig.params {
            collect_type_vars(p, &mut found);
        }
        collect_type_vars(&sig.return_type, &mut found);
        for t in &sig.throws {
            collect_type_vars(t, &mut found);
        }
        for var in found {
            if !own.contains(&var.as_str()) && !used.contains(&var) {
                used.push(var);
            }
        }
    }

    let extras: Vec<String> = used.into_iter().filter(|v| !declared.contains(v)).collect();
    if extras.is_empty() {
        return type_params;
    }
    if type_params.is_empty() {
        format!("<{}>", extras.join(", "))
    } else {
        format!(
            "{}, {}>",
            type_params.trim_end_matches('>'),
            extras.join(", ")
        )
    }
}

/// Render one enum constant entry from its <clinit> initializer:
/// `NAME` when the constructor declares no user arguments, else
/// `NAME(arg, ...)` with the synthetic `(name, ordinal)` pair dropped.
fn render_enum_constant(
    field_name: &str,
    static_inits: &std::collections::HashMap<String, Expression>,
) -> String {
    let Some(Expression::New { args, .. }) = static_inits.get(field_name) else {
        return field_name.to_string();
    };
    let user_args: &[Expression] = match args.as_slice() {
        [
            Expression::ConstString(_),
            Expression::ConstInt(_),
            rest @ ..,
        ] => rest,
        _ => args.as_slice(),
    };
    if user_args.is_empty() {
        field_name.to_string()
    } else {
        let rendered: Vec<String> = user_args
            .iter()
            .map(crate::ast::render_expression_pub)
            .collect();
        format!("{}({})", field_name, rendered.join(", "))
    }
}

/// Collect enum constants by looking at static field assignments in <clinit>.
/// Enum constants are static fields whose type is the enum class itself.
/// Entries render as `NAME` or `NAME(args...)` with the synthetic
/// `(name, ordinal)` prefix dropped; constructor arguments are essential
/// for enums whose declared constructor takes parameters.
fn collect_enum_constants(
    class: &ClassFile,
    static_inits: &std::collections::HashMap<String, Expression>,
) -> Vec<String> {
    let class_name = get_class_name(class).unwrap_or_default();

    // Look through methods for <clinit> which assigns enum constants
    let mut constants = Vec::new();
    for method in &class.methods {
        let method_name = get_method_name(class, method);
        if method_name != "<clinit>" {
            continue;
        }
        if let Some(code) = &method.code {
            // Scan for getstatic + putstatic patterns that assign enum constants
            let mut i = 0;
            let instrs = &code.instructions;
            while i < instrs.len() {
                // Pattern: putstatic this_class.CONSTANT_NAME (opcode 0xb3)
                if let crate::bytecode::InstructionKind::Field {
                    opcode: 0xb3,
                    cp_index,
                } = instrs[i].kind
                    && let Some(Recoverable::Present(ConstantPoolEntry::FieldRef {
                        class_index,
                        name_and_type_index,
                    })) = class.constant_pool.get(cp_index as usize)
                    && let Some(Recoverable::Present(ConstantPoolEntry::Class { name_index })) =
                        class.constant_pool.get(*class_index as usize)
                    && let Some(field_class) = get_utf8_from_pool(&class.constant_pool, *name_index)
                    && field_class == class_name
                    && let Some(Recoverable::Present(ConstantPoolEntry::NameAndType {
                        name_index: field_name_idx,
                        descriptor_index: field_desc_idx,
                    })) = class.constant_pool.get(*name_and_type_index as usize)
                {
                    let field_desc = get_utf8_from_pool(&class.constant_pool, *field_desc_idx);
                    let expected_desc = format!("L{class_name};");
                    if field_desc.as_deref() == Some(&expected_desc)
                        && let Some(field_name) =
                            get_utf8_from_pool(&class.constant_pool, *field_name_idx)
                        && !field_name.starts_with('$')
                        && field_name != "<clinit>"
                    {
                        constants.push(render_enum_constant(&field_name, static_inits));
                    }
                }
                i += 1;
            }
        }
    }
    constants
}

fn collect_imports(class: &ClassFile, this_class: &str) -> Vec<String> {
    let this_dot = this_class.replace('/', ".");
    let this_pkg = this_dot.rfind('.').map(|i| &this_dot[..i]);

    let mut imports = Vec::new();

    let add_type = |raw: &str, imports: &mut Vec<String>| {
        let mut s = raw;
        while let Some(stripped) = s.strip_prefix('[') {
            s = stripped;
        }
        let inner = if let Some(stripped) = s.strip_prefix('L') {
            stripped.strip_suffix(';').unwrap_or(stripped)
        } else {
            s
        };
        let dot = normalize_nested(&inner.replace('/', "."));
        // Filter out raw generic signatures or illegal identifier characters that may appear in signatures
        if dot.contains('<')
            || dot.contains(';')
            || dot.contains(':')
            || dot.ends_with('.')
            || dot.starts_with('.')
            || dot.contains("..")
        {
            return;
        }
        if dot != this_dot
            && !is_java_lang_implicit(&dot)
            && Some(dot.as_str()) != this_pkg
            && dot.contains('.')
        {
            imports.push(dot);
        }
    };

    let scan_desc = |desc: &str, imports: &mut Vec<String>| {
        // Tokenize the descriptor/signature grammar instead of searching
        // for `L` anywhere: a bare `L` may be a type variable name
        // (`<L:Ljava/lang/Object;>`), and class types also follow
        // primitives and `;` (`(ILjava/lang/String;)V`), so predecessor
        // heuristics misfire both ways (`Ljava.lang.Object`).
        let bytes = desc.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'L' => {
                    let name_start = i + 1;
                    let mut j = name_start;
                    while j < bytes.len() && bytes[j].is_ascii_alphanumeric()
                        || matches!(bytes.get(j), Some(b'_' | b'/' | b'$'))
                    {
                        j += 1;
                    }
                    let obj_type = &desc[name_start..j];
                    let dot = normalize_nested(&obj_type.replace('/', "."));
                    if dot != this_dot
                        && !is_java_lang_implicit(&dot)
                        && Some(dot.as_str()) != this_pkg
                        && dot.contains('.')
                    {
                        imports.push(dot);
                    }
                    i = j;
                }
                b'T' => {
                    // Type variable: skip `T<name>;`.
                    i += 1;
                    while i < bytes.len() && bytes[i] != b';' {
                        i += 1;
                    }
                }
                _ => i += 1,
            }
        }
    };

    for entry in &class.constant_pool {
        match entry {
            Recoverable::Present(ConstantPoolEntry::Class { name_index }) => {
                if let Some(raw_name) = get_utf8_from_pool(&class.constant_pool, *name_index) {
                    add_type(&raw_name, &mut imports);
                }
            }
            Recoverable::Present(ConstantPoolEntry::MethodRef {
                class_index,
                name_and_type_index,
            })
            | Recoverable::Present(ConstantPoolEntry::FieldRef {
                class_index,
                name_and_type_index,
            })
            | Recoverable::Present(ConstantPoolEntry::InterfaceMethodRef {
                class_index,
                name_and_type_index,
            }) => {
                if let Some(name) = get_class_name_from_pool(&class.constant_pool, *class_index) {
                    add_type(&name, &mut imports);
                }
                if let Some(Recoverable::Present(ConstantPoolEntry::NameAndType {
                    descriptor_index,
                    ..
                })) = class.constant_pool.get(*name_and_type_index as usize)
                    && let Some(desc) = get_utf8_from_pool(&class.constant_pool, *descriptor_index)
                {
                    scan_desc(&desc, &mut imports);
                }
            }
            Recoverable::Present(ConstantPoolEntry::NameAndType {
                descriptor_index, ..
            }) => {
                if let Some(desc) = get_utf8_from_pool(&class.constant_pool, *descriptor_index) {
                    scan_desc(&desc, &mut imports);
                }
            }
            _ => {}
        }
    }

    // Also scan member descriptors (fields and methods) and signatures for imports
    for f in &class.fields {
        if let Some(desc) = get_utf8_from_pool(&class.constant_pool, f.descriptor_index) {
            add_type(&desc, &mut imports);
            scan_desc(&desc, &mut imports);
        }
        if let Some(ref sig) = f.signature {
            add_type(sig, &mut imports);
            scan_desc(sig, &mut imports);
        }
    }
    for m in &class.methods {
        if let Some(desc) = get_utf8_from_pool(&class.constant_pool, m.descriptor_index) {
            add_type(&desc, &mut imports);
            scan_desc(&desc, &mut imports);
        }
        if let Some(ref sig) = m.signature {
            add_type(sig, &mut imports);
            scan_desc(sig, &mut imports);
        }
    }

    // Annotation types (plus enum/class value types inside them) also need
    // imports; the render filter keeps only ones actually used in the body.
    // Nested types (`com.foo.Outer$Inner`) import via their outer class.
    let mut annotation_types = Vec::new();
    for annotation in class
        .annotations
        .iter()
        .chain(class.methods.iter().flat_map(|m| m.annotations.iter()))
        .chain(class.fields.iter().flat_map(|f| f.annotations.iter()))
    {
        annotation_types.extend(annotation.referenced_types());
    }
    for dotted in annotation_types {
        let dotted = normalize_nested(&dotted);
        if dotted != this_dot
            && !is_java_lang_implicit(&dotted)
            && Some(dotted.as_str()) != this_pkg
            && dotted.contains('.')
        {
            imports.push(dotted);
        }
    }

    // Nested types used through their outer class (`Map.Entry`) need the
    // outer class imported as well: `import java.util.Map.Entry` alone
    // leaves bare `Map` unresolved ("package Map does not exist"). Add
    // every $-prefix of every referenced nested class as its own import;
    // the render filter emits only ones whose name the body uses.
    for entry in &class.constant_pool {
        if let Recoverable::Present(ConstantPoolEntry::Class { name_index }) = entry
            && let Some(raw) = get_utf8_from_pool(&class.constant_pool, *name_index)
            && raw.contains('$')
        {
            for (pos, _) in raw.match_indices('$') {
                // A `$` at a segment start (`pkg/$Gson$Types`) is part of an
                // atomic flat class name; its prefix is a package, not a
                // type, and must not become an import candidate.
                if pos > 0 && !raw[..pos].ends_with('/') {
                    add_type(&raw[..pos], &mut imports);
                }
            }
        }
    }

    // Two single-type imports may share a simple name (java.sql.Date vs
    // java.util.Date): every bare use then becomes ambiguous. Keep one:
    // a same-package candidate needs no import at all (the short name
    // resolves through the package), otherwise prefer the type named by
    // the class Signature, then by this class's own member descriptors,
    // then alphabetically for determinism.
    let mut priority_types: Vec<String> = Vec::new();
    if let Some(sig) = class.signature.as_deref() {
        scan_desc(sig, &mut priority_types);
    }
    let sig_types: std::collections::HashSet<String> = priority_types.iter().cloned().collect();
    let mut member_types: Vec<String> = Vec::new();
    for f in &class.fields {
        if let Some(desc) = get_utf8_from_pool(&class.constant_pool, f.descriptor_index) {
            scan_desc(&desc, &mut member_types);
        }
        if let Some(sig) = f.signature.as_deref() {
            scan_desc(sig, &mut member_types);
        }
    }
    for m in &class.methods {
        if let Some(desc) = get_utf8_from_pool(&class.constant_pool, m.descriptor_index) {
            scan_desc(&desc, &mut member_types);
        }
        if let Some(sig) = m.signature.as_deref() {
            scan_desc(sig, &mut member_types);
        }
    }
    let member_types: std::collections::HashSet<String> = member_types.into_iter().collect();

    imports.sort();
    imports.dedup();
    let mut by_simple: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for imp in &imports {
        let simple = imp.rsplit('.').next().unwrap_or(imp).to_string();
        by_simple.entry(simple).or_default().push(imp.clone());
    }
    let mut disambiguated: Vec<String> = Vec::new();
    for (simple, candidates) in &by_simple {
        if candidates.len() == 1 {
            disambiguated.push(candidates[0].clone());
            continue;
        }
        let pkg_of = |dotted: &str| match dotted.rfind('.') {
            Some(pos) => dotted[..pos].to_string(),
            None => String::new(),
        };
        if candidates
            .iter()
            .any(|c| Some(pkg_of(c).as_str()) == this_pkg)
        {
            continue;
        }
        let pick = candidates
            .iter()
            .filter(|c| sig_types.contains(*c))
            .min()
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|c| member_types.contains(*c))
                    .min()
            })
            .or_else(|| candidates.iter().min());
        if let Some(chosen) = pick {
            disambiguated.push(chosen.clone());
        }
        let _ = simple;
    }
    disambiguated.sort();
    disambiguated
}

pub fn get_class_name(class: &ClassFile) -> Option<String> {
    get_class_name_from_pool(&class.constant_pool, class.this_class)
}

pub fn get_method_name(class: &ClassFile, method: &crate::classfile::MethodInfo) -> String {
    get_utf8_from_pool(&class.constant_pool, method.name_index)
        .unwrap_or_else(|| "unknown".to_string())
}

fn get_class_name_from_pool(
    pool: &[Recoverable<ConstantPoolEntry>],
    class_index: u16,
) -> Option<String> {
    match pool.get(class_index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::Class { name_index })) => {
            get_utf8_from_pool(pool, *name_index)
        }
        _ => None,
    }
}

fn internal_name_to_dot(name: &str) -> String {
    name.replace('/', ".")
}

fn get_utf8_from_pool(pool: &[Recoverable<ConstantPoolEntry>], index: u16) -> Option<String> {
    match pool.get(index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::Utf8(s))) => Some(s.clone()),
        _ => None,
    }
}
