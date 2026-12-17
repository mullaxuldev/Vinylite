#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Assign {
        target: String,
        value: Expression,
    },
    VarDecl {
        target: String,
        var_type: Option<String>,
        value: Option<Expression>,
    },
    Expression(Expression),
    If {
        condition: Expression,
        then_body: Vec<Statement>,
        else_body: Option<Vec<Statement>>,
    },
    While {
        condition: Expression,
        body: Vec<Statement>,
    },
    /// Canonical for-loop: `for (init; condition; update) { body }`.
    For {
        init: Vec<Statement>,
        condition: Option<Expression>,
        update: Vec<Statement>,
        body: Vec<Statement>,
    },
    ForEach {
        var_type: Option<String>,
        var_name: String,
        collection: Expression,
        body: Vec<Statement>,
    },
    Return(Option<Expression>),
    TryCatch {
        try_body: Vec<Statement>,
        catch_type: String,
        catch_var: String,
        catch_body: Vec<Statement>,
        /// try-with-resources declarations rendered into the header.
        resources: Vec<Statement>,
        /// finally block, if the method had one.
        finally_body: Option<Vec<Statement>>,
    },
    Synchronized {
        lock: Box<Expression>,
        body: Vec<Statement>,
    },
    /// Internal monitorenter/monitorexit marker. The fold pass
    /// (`fold_synchronized`) pairs them into `Synchronized` nodes and drops
    /// leftovers; a surviving marker renders as a comment so output stays
    /// valid Java even on adversarial input.
    Monitor {
        enter: bool,
        lock: Box<Expression>,
    },
    Switch {
        discriminant: Expression,
        arms: Vec<SwitchArm>,
    },
    Unknown(String),
}

/// One `switch` arm: a (possibly multi-label) `case` plus optionally the
/// `default` label jumping to the same body.
#[derive(Debug, Clone, PartialEq)]
pub struct SwitchArm {
    pub keys: Vec<i32>,
    pub is_default: bool,
    pub body: Vec<Statement>,
    /// True when control leaves the switch after this arm (a forward jump
    /// out in bytecode). False means intentional fallthrough into the next
    /// arm — no `break` is emitted.
    pub breaks: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    ConstInt(i32),
    ConstLong(i64),
    ConstFloat(f32),
    ConstDouble(f64),
    ConstString(String),
    ConstNull,
    Local(String),
    FieldAccess {
        object: Box<Expression>,
        field: String,
    },
    Binary {
        left: Box<Expression>,
        op: BinaryOp,
        right: Box<Expression>,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expression>,
    },
    New {
        class: String,
        args: Vec<Expression>,
    },
    NewArray {
        element_type: String,
        size: Box<Expression>,
    },
    ArrayAccess {
        array: Box<Expression>,
        index: Box<Expression>,
    },
    Cast {
        target_type: String,
        expr: Box<Expression>,
    },
    InstanceOf {
        expr: Box<Expression>,
        target_type: String,
    },
    Ternary {
        condition: Box<Expression>,
        then_expr: Box<Expression>,
        else_expr: Box<Expression>,
    },
    This,
    Super,
    Invoke {
        target: String,
        args: Vec<Expression>,
        /// Descriptor return type (dotted) when the lowering stack machine
        /// knew it; feeds type inference for store splitting. Not rendered.
        ret: Option<String>,
    },
    /// An in-progress `StringBuilder`/`StringBuffer` append chain:
    /// `new StringBuilder().append(a).append(b)`. Folded to `a + b` when
    /// `.toString()` terminates it; rendered back as builder code if it
    /// escapes unfolded (rare).
    Concat {
        builder: String,
        parts: Vec<Expression>,
    },
    Lambda {
        params: Vec<(String, String)>,
        body: Vec<Statement>,
    },
    MethodRef(String, String),
    Unknown(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Ushr,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    BoolAnd,
    BoolOr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
    BitNot,
}
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: String,
    pub field_type: String,
    pub access_flags: u16,
    pub initial_value: Option<Expression>,
    /// Short-rendered annotations, e.g. `Deprecated`, `SerializedName("x")`.
    pub annotations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MethodDecl {
    pub name: String,
    pub statements: Vec<Statement>,
    pub access_flags: u16,
    pub return_type: String,
    pub param_types: Vec<String>,
    pub param_names: Vec<String>,
    pub class_name: String,
    pub type_params: String,
    /// Short-rendered annotations, e.g. `Override`, `Deprecated`.
    pub annotations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClassDecl {
    pub name: String,
    pub package: Option<String>,
    pub imports: Vec<String>,
    pub fields: Vec<FieldDecl>,
    pub methods: Vec<MethodDecl>,
    pub access_flags: u16,
    pub super_name: Option<String>,
    pub interfaces: Vec<String>,
    pub type_params: String,
    pub is_enum: bool,
    pub is_interface: bool,
    pub is_annotation: bool,
    pub enum_constants: Vec<String>,
    /// Short-rendered annotations, e.g. `Deprecated`, `FunctionalInterface`.
    pub annotations: Vec<String>,
    /// Inner class stubs for merging: (kind, simple_name) e.g. ("class", "Inner")
    pub inner_class_stubs: Vec<(String, String)>,
}

impl ClassDecl {
    pub fn render(&self) -> String {
        let mut out = String::new();

        out.push_str(&crate::watermark());
        out.push('\n');

        // Package
        if let Some(pkg) = &self.package {
            out.push_str("package ");
            out.push_str(pkg);
            out.push_str(";\n\n");
        }

        // Render body first (to filter imports by actual usage).
        // Annotations render into the body so their short names take part
        // in import filtering.
        let mut body = String::new();
        for annotation in &self.annotations {
            body.push('@');
            body.push_str(annotation);
            body.push('\n');
        }

        // Class header
        if self.is_enum {
            if self.access_flags & 0x0001 != 0 {
                body.push_str("public ");
            }
            body.push_str("enum ");
            body.push_str(&self.name);
            body.push_str(" {\n");
            for (i, constant) in self.enum_constants.iter().enumerate() {
                body.push_str("    ");
                body.push_str(constant);
                if i + 1 < self.enum_constants.len() {
                    body.push_str(",\n");
                } else {
                    body.push_str(";\n");
                }
            }
        } else {
            let mut header = String::new();
            if self.access_flags & 0x0001 != 0 {
                header.push_str("public ");
            }
            if self.access_flags & 0x0400 != 0 && !self.is_interface && !self.is_annotation {
                header.push_str("abstract ");
            }
            if self.access_flags & 0x0010 != 0 {
                header.push_str("final ");
            }
            if self.is_annotation {
                header.push_str("@interface ");
            } else if self.is_interface {
                header.push_str("interface ");
            } else {
                header.push_str("class ");
            }
            header.push_str(&self.name);
            if !self.type_params.is_empty() {
                header.push_str(&self.type_params);
            }
            if let Some(super_name) = &self.super_name
                && super_name.split('<').next().unwrap_or(super_name) != "java.lang.Object"
            {
                header.push_str(" extends ");
                header.push_str(&short_type(super_name));
            }
            // Annotation types implicitly extend
            // java.lang.annotation.Annotation; javac rejects it spelled out
            // ("'extends' not allowed for @interfaces").
            let listed: Vec<String> = self
                .interfaces
                .iter()
                .filter(|i| {
                    !self.is_annotation
                        || i.split('<').next().unwrap_or(i) != "java.lang.annotation.Annotation"
                })
                .map(|i| i.to_string())
                .collect();
            if !listed.is_empty() {
                header.push_str(if self.is_interface {
                    " extends "
                } else {
                    " implements "
                });
                header.push_str(&listed.join(", "));
            }
            header.push_str(" {\n");
            body.push_str(&header);
        }

        // Render fields
        let mut rendered_field_count = 0;
        for field in &self.fields {
            if self.is_enum
                && (field.name.starts_with('$')
                    || field.name == "ENUM$VALUES"
                    || field.name == "INSTANCE"
                    || self
                        .enum_constants
                        .iter()
                        .any(|c| c.split('(').next() == Some(field.name.as_str())))
            {
                continue;
            }
            for annotation in &field.annotations {
                body.push_str("    @");
                body.push_str(annotation);
                body.push('\n');
            }
            body.push_str("    ");
            if field.access_flags & 0x0001 != 0 {
                body.push_str("public ");
            } else if field.access_flags & 0x0002 != 0 {
                body.push_str("private ");
            } else if field.access_flags & 0x0004 != 0 {
                body.push_str("protected ");
            }
            if field.access_flags & 0x0008 != 0 {
                body.push_str("static ");
            }
            if field.access_flags & 0x0010 != 0 {
                body.push_str("final ");
            }
            if field.access_flags & 0x0040 != 0 {
                body.push_str("volatile ");
            }
            if field.access_flags & 0x0080 != 0 {
                body.push_str("transient ");
            }
            body.push_str(&short_type(&field.field_type));
            body.push(' ');
            body.push_str(&field.name);
            if let Some(init) = &field.initial_value {
                body.push_str(" = ");
                body.push_str(&render_expression(init));
            }
            body.push_str(";\n");
            rendered_field_count += 1;
        }
        if rendered_field_count > 0 {
            body.push('\n');
        }

        for (kind, name) in &self.inner_class_stubs {
            body.push_str("    ");
            body.push_str(kind);
            body.push(' ');
            body.push_str(name);
            body.push_str(" {}\n");
        }
        if !self.inner_class_stubs.is_empty() {
            body.push('\n');
        }

        for method in &self.methods {
            if self.is_enum && is_enum_synthetic_method(&method.name) {
                continue;
            }
            body.push('\n');
            body.push_str(&render_method(method, self.is_interface));
        }

        body.push_str("}\n");

        // Filter imports: only keep those whose short name appears in the body
        if !self.imports.is_empty() {
            let mut sorted: Vec<&str> = self.imports.iter().map(|s| s.as_str()).collect();
            sorted.sort();
            sorted.dedup();
            for imp in &sorted {
                let short = imp.rsplit('.').next().unwrap_or(imp);
                // Check if short name appears as a discrete identifier/token in the body
                let is_used = body
                    .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
                    .any(|tok| tok == short);
                if is_used {
                    out.push_str("import ");
                    out.push_str(imp);
                    out.push_str(";\n");
                }
            }
            out.push('\n');
        }

        out.push_str(&body);
        out
    }
}

fn render_method(method: &MethodDecl, is_interface: bool) -> String {
    let mut out = String::new();
    let pad = "    ";

    // Annotations first, then access modifiers, all on the method indent.
    for annotation in &method.annotations {
        out.push_str(pad);
        out.push('@');
        out.push_str(annotation);
        out.push('\n');
    }
    out.push_str(pad);
    let is_clinit = method.name == "<clinit>";
    let is_init = method.name == "<init>";

    if !is_clinit {
        if method.access_flags & 0x0001 != 0 {
            out.push_str("public ");
        } else if method.access_flags & 0x0002 != 0 {
            out.push_str("private ");
        } else if method.access_flags & 0x0004 != 0 {
            out.push_str("protected ");
        }
    }

    if method.access_flags & 0x0008 != 0 && !is_clinit {
        out.push_str("static ");
    }
    // JVMS method flags (NOT field flags: 0x0040 is bridge here, not
    // volatile; 0x1000 is synthetic, not final; abstract is 0x0400).
    let is_abstract = method.access_flags & 0x0400 != 0;
    let is_native = method.access_flags & 0x0100 != 0;
    if method.access_flags & 0x0010 != 0 && !is_init && !is_clinit {
        out.push_str("final ");
    }
    if method.access_flags & 0x0020 != 0 && !is_init && !is_clinit {
        out.push_str("synchronized ");
    }
    if is_native {
        out.push_str("native ");
    }
    if is_abstract {
        out.push_str("abstract ");
    }
    // Interface methods with bodies are `default` (or static/private).
    if is_interface
        && !is_init
        && !is_clinit
        && !is_abstract
        && !is_native
        && method.access_flags & 0x0008 == 0
        && method.access_flags & 0x0002 == 0
        && !method.statements.is_empty()
    {
        out.push_str("default ");
    }
    if method.access_flags & 0x0800 != 0 {
        out.push_str("strictfp ");
    }

    // Constructor or normal method
    if is_init {
        let class_norm = normalize_nested(&method.class_name);
        out.push_str(class_norm.rsplit('.').next().unwrap_or(&class_norm));
        out.push('(');
        let params: Vec<String> = method
            .param_types
            .iter()
            .zip(method.param_names.iter())
            .map(|(ty, name)| format!("{} {}", short_type(ty), name))
            .collect();
        out.push_str(&params.join(", "));
        out.push_str(") {\n");
    } else if is_clinit {
        out.push_str("static {\n");
    } else {
        // Return type and name (with generic method type parameters if present)
        if !method.type_params.is_empty() {
            out.push_str(&method.type_params);
            out.push(' ');
        }
        out.push_str(&short_type(&method.return_type));
        out.push(' ');
        out.push_str(&method.name);
        out.push('(');
        // Params
        let params: Vec<String> = method
            .param_types
            .iter()
            .zip(method.param_names.iter())
            .map(|(ty, name)| format!("{} {}", short_type(ty), name))
            .collect();
        out.push_str(&params.join(", "));
        // Abstract and native methods have no body in valid Java.
        // In interfaces, non-static, non-private methods are implicitly abstract
        // unless they have a body (default methods).
        let is_interface_method = is_interface
            && (method.access_flags & 0x0008 == 0) // not static
            && (method.access_flags & 0x0002 == 0); // not private
        if is_abstract || is_native || (is_interface_method && method.statements.is_empty()) {
            out.push_str(");\n");
            return out;
        }
        out.push_str(") {\n");
    }

    // Body
    for stmt in &method.statements {
        out.push_str(&render_statement(stmt, 2));
    }
    out.push_str(pad);
    out.push_str("}\n");

    out
}

/// Render just the "head" text of a statement (no pad, no trailing `;`)
/// for use inside `for (...)` headers.
fn render_statement_head(stmt: &Statement) -> String {
    let text = render_statement(stmt, 0);
    let trimmed = text.trim();
    trimmed.strip_suffix(';').unwrap_or(trimmed).to_string()
}

/// Render `x = x + 1` as `x++`, `x = x - 1` as `x--`, and
/// `x = x <op> y` as `x <op>= y` (CFR-style compound assignment).
/// Returns `None` when the statement is not a self-assignment pattern.
fn compound_assignment(target: &str, value: &Expression) -> Option<String> {
    let Expression::Binary { left, op, right } = value else {
        return None;
    };
    let is_self = matches!(left.as_ref(), Expression::Local(name) if name == target)
        || (target.contains('.') && matches!(left.as_ref(), Expression::FieldAccess { .. }));
    if !is_self {
        return None;
    }
    match op {
        BinaryOp::Add
        | BinaryOp::Sub
        | BinaryOp::Mul
        | BinaryOp::Div
        | BinaryOp::Rem
        | BinaryOp::And
        | BinaryOp::Or
        | BinaryOp::Xor
        | BinaryOp::Shl
        | BinaryOp::Shr
        | BinaryOp::Ushr => {
            let op_str = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Rem => "%",
                BinaryOp::And => "&",
                BinaryOp::Or => "|",
                BinaryOp::Xor => "^",
                BinaryOp::Shl => "<<",
                BinaryOp::Shr => ">>",
                BinaryOp::Ushr => ">>>",
                _ => unreachable!(),
            };
            let re = |e: &Expression| render_expression_pub(e);
            if matches!(op, BinaryOp::Add | BinaryOp::Sub)
                && matches!(right.as_ref(), Expression::ConstInt(1))
            {
                let inc = if matches!(op, BinaryOp::Add) {
                    "++"
                } else {
                    "--"
                };
                Some(format!("{target}{inc}"))
            } else {
                Some(format!("{target} {op_str}= {}", re(right)))
            }
        }
        _ => None,
    }
}

fn render_statement(stmt: &Statement, indent: usize) -> String {
    let mut out = String::new();
    let pad = "    ".repeat(indent);

    match stmt {
        Statement::Assign { target, value } => {
            // Skip synthetic enum assignments like $VALUES = ...
            if target.starts_with('$') {
                return out;
            }
            out.push_str(&pad);
            if let Some(compound) = compound_assignment(target, value) {
                out.push_str(&compound);
            } else {
                out.push_str(target);
                out.push_str(" = ");
                out.push_str(&render_expression_at(value, indent));
            }
            out.push_str(";\n");
        }
        Statement::VarDecl {
            target,
            var_type,
            value,
        } => {
            if target.starts_with('$') {
                return out;
            }
            out.push_str(&pad);
            if let Some(ty) = var_type {
                out.push_str(&short_type(ty));
                out.push(' ');
            } else {
                out.push_str("var ");
            }
            out.push_str(target);
            if let Some(val) = value {
                out.push_str(" = ");
                out.push_str(&render_expression_at(val, indent));
            }
            out.push_str(";\n");
        }
        Statement::Expression(expr) => {
            // A bare cast expression `(T) expr;` is not a valid Java statement.
            // Unwrap down to the underlying expression (typically an invoke).
            let mut inner = expr;
            while let Expression::Cast { expr: sub, .. } = inner {
                inner = sub;
            }
            out.push_str(&pad);
            out.push_str(&render_expression_at(inner, indent));
            out.push_str(";\n");
        }
        Statement::If {
            condition,
            then_body,
            else_body,
        } => {
            out.push_str(&pad);
            out.push_str("if (");
            out.push_str(&render_expression_at(condition, indent));
            out.push_str(") {\n");
            for s in then_body {
                out.push_str(&render_statement(s, indent + 1));
            }
            if let Some(else_body) = else_body {
                // CFR shape: `} else {` on one line; an else whose body is a
                // single If renders as an `else if` chain.
                out.push_str(&pad);
                if else_body.len() == 1 && matches!(else_body[0], Statement::If { .. }) {
                    out.push_str("} else ");
                    // The nested if emits its own leading pad; strip it since
                    // "} else " already ends this line's prefix.
                    let nested = render_statement(&else_body[0], indent);
                    out.push_str(nested.trim_start());
                } else {
                    out.push_str("} else {\n");
                    for s in else_body {
                        out.push_str(&render_statement(s, indent + 1));
                    }
                    out.push_str(&pad);
                    out.push_str("}\n");
                }
            } else {
                out.push_str(&pad);
                out.push_str("}\n");
            }
        }
        Statement::While { condition, body } => {
            out.push_str(&pad);
            out.push_str("while (");
            out.push_str(&render_expression_at(condition, indent));
            out.push_str(") {\n");
            for s in body {
                out.push_str(&render_statement(s, indent + 1));
            }
            out.push_str(&pad);
            out.push_str("}\n");
        }
        Statement::Synchronized { lock, body } => {
            out.push_str(&pad);
            out.push_str("synchronized (");
            out.push_str(&render_expression_at(lock, indent));
            out.push_str(") {\n");
            for s in body {
                out.push_str(&render_statement(s, indent + 1));
            }
            out.push_str(&pad);
            out.push_str("}\n");
        }
        Statement::Monitor { .. } => {
            out.push_str(&pad);
            out.push_str("/* monitor */\n");
        }
        Statement::For {
            init,
            condition,
            update,
            body,
        } => {
            out.push_str(&pad);
            out.push_str("for (");
            for (n, s) in init.iter().enumerate() {
                if n > 0 {
                    out.push_str(", ");
                }
                out.push_str(&render_statement_head(s));
            }
            out.push_str("; ");
            if let Some(cond) = condition {
                out.push_str(&render_expression_at(cond, indent));
            }
            out.push_str("; ");
            for (n, s) in update.iter().enumerate() {
                if n > 0 {
                    out.push_str(", ");
                }
                out.push_str(&render_statement_head(s));
            }
            out.push_str(") {\n");
            for s in body {
                out.push_str(&render_statement(s, indent + 1));
            }
            out.push_str(&pad);
            out.push_str("}\n");
        }
        Statement::ForEach {
            var_type,
            var_name,
            collection,
            body,
        } => {
            out.push_str(&pad);
            out.push_str("for (");
            if let Some(ty) = var_type {
                out.push_str(&short_type(ty));
                out.push(' ');
            } else {
                out.push_str("var ");
            }
            out.push_str(var_name);
            out.push_str(" : ");
            out.push_str(&render_expression_at(collection, indent));
            out.push_str(") {\n");
            for s in body {
                out.push_str(&render_statement(s, indent + 1));
            }
            out.push_str(&pad);
            out.push_str("}\n");
        }
        Statement::Return(expr) => {
            out.push_str(&pad);
            out.push_str("return");
            if let Some(e) = expr {
                out.push(' ');
                out.push_str(&render_expression_at(e, indent));
            }
            out.push(';');
            out.push('\n');
        }
        Statement::TryCatch {
            try_body,
            catch_type,
            catch_var,
            catch_body,
            resources,
            finally_body,
        } => {
            out.push_str(&pad);
            if resources.is_empty() {
                out.push_str("try {\n");
            } else {
                out.push_str("try (");
                for (n, r) in resources.iter().enumerate() {
                    if n > 0 {
                        out.push_str("; ");
                    }
                    out.push_str(render_statement_head(r).trim());
                }
                out.push_str(") {\n");
            }
            for s in try_body {
                out.push_str(&render_statement(s, indent + 1));
            }
            let is_twr_catch =
                !resources.is_empty() && catch_type == "Throwable" && catch_body.is_empty();
            let skip_catch = is_twr_catch
                || (resources.is_empty() && (catch_type == "any" || catch_body.is_empty()));
            if !skip_catch {
                out.push_str(&pad);
                out.push_str("} catch (");
                out.push_str(catch_type);
                out.push(' ');
                out.push_str(catch_var);
                out.push_str(") {\n");
                for s in catch_body {
                    out.push_str(&render_statement(s, indent + 1));
                }
            }
            if let Some(fin) = finally_body {
                out.push_str(&pad);
                out.push_str("} finally {\n");
                for s in fin {
                    out.push_str(&render_statement(s, indent + 1));
                }
            }
            out.push_str(&pad);
            out.push_str("}\n");
        }
        Statement::Switch { discriminant, arms } => {
            out.push_str(&pad);
            out.push_str("switch (");
            out.push_str(&render_expression_at(discriminant, indent));
            out.push_str(") {\n");
            for (n, arm) in arms.iter().enumerate() {
                let is_last = n + 1 == arms.len();
                if !arm.keys.is_empty() {
                    let keys: Vec<String> = arm.keys.iter().map(|k| k.to_string()).collect();
                    // Java 14+ multi-label case; stacked with `default:`
                    // when both jump to this body.
                    out.push_str(&pad);
                    out.push_str("case ");
                    out.push_str(&keys.join(", "));
                    out.push_str(":\n");
                }
                if arm.is_default {
                    out.push_str(&pad);
                    out.push_str("default:\n");
                }
                for s in &arm.body {
                    out.push_str(&render_statement(s, indent + 1));
                }
                // Close the arm unless it already diverges. An arm that
                // falls through into the next one carries no `break`
                // (fallthrough is intentional and preserved); the trailing
                // arm needs none either — it falls off the end.
                if needs_break(arm, is_last) {
                    out.push_str(&pad);
                    out.push_str("    break;\n");
                }
            }
            out.push_str(&pad);
            out.push_str("}\n");
        }
        Statement::Unknown(text) => {
            out.push_str(&pad);
            out.push_str("// ");
            out.push_str(text);
            out.push('\n');
        }
    }
    out
}

/// Normalize JVM internal nested-type separator `$` to Java source `.`.
/// `com.foo.Outer$Inner` → `com.foo.Outer.Inner`
/// Does NOT normalize `$<digits>` (anonymous classes).
///
/// Segments starting with `$` are atomic: gson's `$Gson$Types` is a real
/// (top-level) class name, not a nested path. Splitting `.$Gson$Types`
/// into `..Gson` used to emit invalid double-dot names.
pub fn normalize_nested(ty: &str) -> String {
    // Type names ending in `$<digits>` are anonymous classes emitted as flat
    // top-level files; their binary name IS the source name there, so
    // partial normalization would produce unresolvable `Outer.Inner$1`
    // references and imports. (Method names like `access$000` must NOT be
    // treated as types — those go through normalize_nested_expr.)
    let base_end = ty.find('<').unwrap_or(ty.len());
    let base = &ty[..base_end];
    if let Some(dollar) = base.rfind('$')
        && dollar + 1 < base.len()
        && base[dollar + 1..].chars().all(|c| c.is_ascii_digit())
    {
        return ty.to_string();
    }
    normalize_nested_expr(ty)
}

/// Normalization for expression-ish strings (invoke targets such as
/// `LocaleUtils$SyncAvoid.access$000()`), where a trailing `$<digits>`
/// marks a synthetic method name, not an anonymous class.
pub fn normalize_nested_expr(ty: &str) -> String {
    let mut result = String::with_capacity(ty.len());
    let mut chars = ty.chars().peekable();
    let mut at_segment_start = true;
    let mut atomic_segment = false;
    while let Some(c) = chars.next() {
        match c {
            '$' => {
                let next_is_letter = chars
                    .peek()
                    .is_some_and(|&next| next.is_ascii_alphabetic() || next == '_');
                let named_nested = !at_segment_start && !atomic_segment && next_is_letter;
                if named_nested {
                    result.push('.');
                } else {
                    result.push('$');
                    if at_segment_start && next_is_letter {
                        // `$Gson`-style segment: the whole segment is one
                        // identifier; later `$`s stay literal until the
                        // next `.` / `/` or non-identifier boundary.
                        atomic_segment = true;
                    }
                }
                at_segment_start = false;
            }
            '.' | '/' => {
                result.push(c);
                at_segment_start = true;
                atomic_segment = false;
            }
            _ => {
                result.push(c);
                at_segment_start = !c.is_ascii_alphanumeric() && c != '_';
                if at_segment_start {
                    atomic_segment = false;
                }
            }
        }
    }
    result
}

/// Normalize a type name for rendering, without package stripping.
/// Casts/instanceof/method refs/class literals carry real type names,
/// so they use the atomic-aware `normalize_nested`.
fn normalize_type_name(ty: &str) -> String {
    normalize_nested(ty).trim_start_matches('.').to_string()
}

#[test]
fn normalizes_named_nested_to_dot() {
    assert_eq!(
        normalize_nested("com.foo.Outer$Inner"),
        "com.foo.Outer.Inner"
    );
    assert_eq!(normalize_nested("Outer$A$B"), "Outer.A.B");
}

#[test]
fn keeps_anonymous_and_led_dollar_segments_atomic() {
    // Anonymous classes keep `$<digits>`.
    assert_eq!(normalize_nested("Outer$1"), "Outer$1");
    assert_eq!(
        normalize_nested("com.google.gson.internal.$Gson$Types"),
        "com.google.gson.internal.$Gson$Types"
    );
    // `$`-led segments never split, even when hosting inner names.
    assert_eq!(
        normalize_nested("com.google.gson.internal.$Gson$Types$WildcardTypeImpl"),
        "com.google.gson.internal.$Gson$Types$WildcardTypeImpl"
    );
    assert_eq!(normalize_nested("$A$B"), "$A$B");
    // Trailing `$<digits>` marks an anonymous class emitted as a flat
    // top-level file: its binary name IS its source name.
    assert_eq!(
        normalize_nested("com.foo.Outer$Inner$1"),
        "com.foo.Outer$Inner$1"
    );
    // ...but a trailing `$<digits>` in an *expression* string is a
    // synthetic accessor method name, not a type.
    assert_eq!(
        normalize_nested_expr("LocaleUtils$SyncAvoid.access$000"),
        "LocaleUtils.SyncAvoid.access$000"
    );
}

#[test]
fn parenthesizes_cast_operands_below_unary_precedence() {
    // `(byte) (a & b)` must keep the parentheses: without them the `&`
    // would bind to the cast result.
    let expr = Expression::Cast {
        target_type: "byte".to_string(),
        expr: Box::new(Expression::Binary {
            left: Box::new(Expression::Local("a".to_string())),
            op: BinaryOp::And,
            right: Box::new(Expression::Local("b".to_string())),
        }),
    };
    assert_eq!(render_expression_pub(&expr), "(byte) (a & b)");
    // Atomic operands need no extra parens.
    let expr = Expression::Cast {
        target_type: "short".to_string(),
        expr: Box::new(Expression::Invoke {
            ret: None,
            target: "read".to_string(),
            args: vec![],
        }),
    };
    assert_eq!(render_expression_pub(&expr), "(short) read()");
}

#[test]
fn invoke_targets_normalize_expressions_only() {
    let expr = Expression::Invoke {
        ret: None,
        target: "LocaleUtils$SyncAvoid.access$000".to_string(),
        args: vec![],
    };
    assert_eq!(
        render_expression_pub(&expr),
        "LocaleUtils.SyncAvoid.access$000()"
    );
}

#[test]
fn invoke_target_keeps_dollar_in_field_receivers() {
    // Synthetic capture fields (`val$longAdapter`) must not be rewritten
    // to `val.longAdapter` by type-name normalization of the invoke target.
    let expr = Expression::Invoke {
        ret: None,
        target: "this.val$longAdapter.write".to_string(),
        args: vec![],
    };
    assert_eq!(render_expression_pub(&expr), "this.val$longAdapter.write()");
    // Capitalized (static-call) receivers still normalize nested types.
    let expr = Expression::Invoke {
        ret: None,
        target: "Outer$Inner.run".to_string(),
        args: vec![],
    };
    assert_eq!(render_expression_pub(&expr), "Outer.Inner.run()");
}

/// Strip package prefixes from a type name: "moscow.xenon.Xenon" → "Xenon".
/// Generic-aware: each qualified segment inside `<...>`, after `&`/`, `/`?` etc.
/// is shortened too, so `java.util.List<java.lang.String>` → `List<String>`
/// (CFR/Vineflower print generics with short names + imports).
/// Also decodes raw JVM array descriptors (e.g. `[Field;` → `Field[]`).
fn short_type(ty: &str) -> String {
    let ty = normalize_nested(ty);
    let trimmed = ty.trim();
    if trimmed.starts_with('[') {
        let mut dims = 0;
        let mut rest = trimmed;
        while let Some(sub) = rest.strip_prefix('[') {
            dims += 1;
            rest = sub;
        }
        let base = match rest {
            "Z" => "boolean",
            "B" => "byte",
            "C" => "char",
            "S" => "short",
            "I" => "int",
            "J" => "long",
            "F" => "float",
            "D" => "double",
            _ if rest.starts_with('L') && rest.ends_with(';') => {
                let inner = &rest[1..rest.len() - 1];
                let dotted = inner.replace('/', ".");
                return format!("{}{}", short_type(&dotted), "[]".repeat(dims));
            }
            _ => {
                let stripped = rest.strip_suffix(';').unwrap_or(rest);
                let dotted = stripped.replace('/', ".");
                return format!("{}{}", short_type(&dotted), "[]".repeat(dims));
            }
        };
        return format!("{base}{}", "[]".repeat(dims));
    }

    let mut out = String::with_capacity(ty.len());
    let mut run_start: Option<usize> = None;

    let bytes_len = ty.len();
    let flush = |out: &mut String, run: &str| {
        // If `run` is part of a nested type after generic arguments, e.g. `>EntrySet`,
        // preserve the `.` separator so it renders as `>.EntrySet`.
        if out.ends_with('>') {
            out.push('.');
        }
        match run.rsplit('.').next() {
            Some(short) => out.push_str(short),
            None => out.push_str(run),
        }
    };

    let mut i = 0;
    while i < bytes_len {
        let c = ty[i..].chars().next().unwrap();
        let is_word = c.is_alphanumeric() || c == '_' || c == '.' || c == '$';
        if is_word {
            if run_start.is_none() {
                run_start = Some(i);
            }
        } else if let Some(start) = run_start.take() {
            flush(&mut out, &ty[start..i]);
            out.push(c);
        } else {
            out.push(c);
        }
        i += c.len_utf8();
    }
    if let Some(start) = run_start {
        flush(&mut out, &ty[start..]);
    }
    out
}

fn render_expression(expr: &Expression) -> String {
    render_expression_at(expr, 0)
}

/// Escape a string for a Java string literal: backslashes, quotes and every
/// control character (a raw newline would terminate the literal and break
/// compilation — the top recomp-bench failure on gson).
fn escape_java_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Format a float/double constant as a valid Java literal. Rust prints
/// non-finite values as `inf`/`NaN`, which do not compile.
fn format_float_literal<T>(value: T, single: bool) -> String
where
    T: Into<f64> + Copy,
{
    let v: f64 = value.into();
    let prefix = if single { "Float" } else { "Double" };
    if v.is_nan() {
        return format!("{prefix}.NaN");
    }
    if v.is_infinite() {
        return format!(
            "{prefix}.{}INFINITY",
            if v.is_sign_positive() {
                "POSITIVE_"
            } else {
                "NEGATIVE_"
            }
        );
    }
    if single {
        format!("{v:?}f")
    } else {
        format!("{v:?}")
    }
}

fn render_expression_at(expr: &Expression, indent: usize) -> String {
    let re = |e: &Expression| render_expression_at(e, indent);
    match expr {
        Expression::ConstInt(v) => v.to_string(),
        Expression::ConstLong(v) => format!("{v}L"),
        Expression::ConstFloat(v) => format_float_literal(*v, true),
        Expression::ConstDouble(v) => format_float_literal(*v, false),
        Expression::ConstString(s) => {
            format!("\"{}\"", escape_java_string(s))
        }
        Expression::ConstNull => "null".to_string(),
        Expression::This => "this".to_string(),
        Expression::Super => "super".to_string(),
        Expression::Local(name) => name.clone(),
        Expression::FieldAccess { object, field } => {
            format!("{}.{}", re(object), field)
        }
        Expression::Binary { left, op, right } => {
            let op_str = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Rem => "%",
                BinaryOp::And => "&",
                BinaryOp::Or => "|",
                BinaryOp::Xor => "^",
                BinaryOp::Shl => "<<",
                BinaryOp::Shr => ">>",
                BinaryOp::Ushr => ">>>",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::BoolAnd => "&&",
                BinaryOp::BoolOr => "||",
            };
            let left_str = re(left);
            let right_str = re(right);
            // Parenthesize nested binaries (precedence safety) as well as
            // ternary/lambda operands; unary operands (`!x`, `-y`) never
            // need parens of their own.
            let needs_parens = |e: &Expression| {
                matches!(
                    e,
                    Expression::Binary { .. }
                        | Expression::Ternary { .. }
                        | Expression::Lambda { .. }
                )
            };
            let left_str = if needs_parens(left) {
                format!("({left_str})")
            } else {
                left_str
            };
            let right_str = if needs_parens(right) {
                format!("({right_str})")
            } else {
                right_str
            };
            format!("{left_str} {op_str} {right_str}")
        }
        Expression::Unary { op, operand } => {
            let op_str = match op {
                UnaryOp::Neg => "-",
                UnaryOp::Not => "!",
                UnaryOp::BitNot => "~",
            };
            let rendered = re(operand);
            let rendered = if *op == UnaryOp::Not {
                match operand.as_ref() {
                    Expression::Binary {
                        left,
                        op: BinaryOp::Ne,
                        right,
                    } if matches!(right.as_ref(), Expression::ConstNull) => {
                        return format!("{} == null", re(left));
                    }
                    Expression::InstanceOf { .. } => {
                        format!("({rendered})")
                    }
                    Expression::Binary { .. } => format!("({rendered})"),
                    _ => rendered,
                }
            } else {
                if matches!(operand.as_ref(), Expression::Binary { .. }) {
                    format!("({rendered})")
                } else {
                    rendered
                }
            };
            format!("{op_str}{rendered}")
        }
        Expression::New { class, args } => {
            let rendered_args: Vec<String> = args.iter().map(&re).collect();
            format!(
                "new {}({})",
                normalize_type_name(class),
                rendered_args.join(", ")
            )
        }
        Expression::NewArray { element_type, size } => {
            // Multi-dim element (`float[]` from `[[F`) renders size-first:
            // `new float[n][]`, not `new float[][n]`.
            let mut brackets = 0usize;
            let mut base = element_type.as_str();
            while let Some(stripped) = base.strip_suffix("[]") {
                brackets += 1;
                base = stripped;
            }
            format!("new {base}[{}]{}", re(size), "[]".repeat(brackets))
        }
        Expression::Concat { builder, parts } => {
            // Unfolded escape hatch (normally consumed by `.toString()`).
            if parts.is_empty() {
                format!("new {builder}()")
            } else {
                let mut acc = re(&parts[0]);
                for part in &parts[1..] {
                    acc = format!("({acc} + {})", re(part));
                }
                format!("new {builder}({acc})")
            }
        }
        Expression::ArrayAccess { array, index } => {
            format!("{}[{}]", re(array), re(index))
        }
        Expression::Cast { target_type, expr } => {
            // Parenthesize the operand unless it is an atomic term: `(byte)
            // a & b` binds the `&` to the cast result, which changes the
            // meaning and breaks narrowing-conversion checks.
            let inner = match expr.as_ref() {
                Expression::Cast { .. }
                | Expression::New { .. }
                | Expression::Local(_)
                | Expression::This
                | Expression::Super
                | Expression::ConstInt(_)
                | Expression::ConstLong(_)
                | Expression::ConstFloat(_)
                | Expression::ConstDouble(_)
                | Expression::ConstString(_)
                | Expression::ConstNull
                | Expression::Invoke { .. }
                | Expression::FieldAccess { .. }
                | Expression::ArrayAccess { .. }
                | Expression::InstanceOf { .. }
                | Expression::MethodRef(_, _)
                | Expression::Unknown(_) => re(expr),
                _ => format!("({})", re(expr)),
            };
            format!("({}) {}", normalize_type_name(target_type), inner)
        }
        Expression::InstanceOf { expr, target_type } => {
            format!(
                "({} instanceof {})",
                re(expr),
                normalize_type_name(target_type)
            )
        }
        Expression::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            format!(
                "({} ? {} : {})",
                re(condition),
                re(then_expr),
                re(else_expr)
            )
        }
        Expression::Invoke { target, args, .. } => {
            let rendered_args: Vec<String> = args.iter().map(&re).collect();
            // Targets are receiver expressions, not type names: only a
            // leading capitalized (static-call) receiver is a type whose
            // `$` nesting normalizes, and even then the expression form
            // (so `access$000` method names survive).
            let display = if target.starts_with(|c: char| c.is_ascii_uppercase()) {
                normalize_nested_expr(target)
            } else {
                target.trim_start_matches('.').to_string()
            };
            format!("{}({})", display, rendered_args.join(", "))
        }
        Expression::Lambda { params, body } => {
            // Untyped parameters: javac infers them from the target SAM
            // type. Explicit types reconstructed from erased descriptors
            // routinely mismatch the SAM's parameterized types
            // ("incompatible parameter types in lambda expression").
            let param_strs: Vec<String> = params.iter().map(|(_, name)| name.clone()).collect();
            let param_list = param_strs.join(", ");
            let inner_indent = indent + 1;
            let pad = "    ".repeat(indent);
            if body.len() == 1 {
                if let Statement::Return(Some(expr)) = &body[0] {
                    format!("({param_list}) -> {}", re(expr))
                } else {
                    let body_strs: Vec<String> = body
                        .iter()
                        .map(|s| render_statement(s, inner_indent))
                        .collect();
                    format!("({param_list}) -> {{\n{}{}}}", body_strs.join(""), pad)
                }
            } else {
                let body_strs: Vec<String> = body
                    .iter()
                    .map(|s| render_statement(s, inner_indent))
                    .collect();
                format!("({param_list}) -> {{\n{}{}}}", body_strs.join(""), pad)
            }
        }
        Expression::MethodRef(class, method) => {
            if class.is_empty() {
                format!("this::{}", method)
            } else {
                format!("{}::{}", normalize_type_name(class), method)
            }
        }
        Expression::Unknown(text) => text.clone(),
    }
}

/// Public wrapper for render_expression, used by the lowering module.
pub fn render_expression_pub(expr: &Expression) -> String {
    render_expression(expr)
}

/// Public wrapper with indent control.
pub fn render_expression_at_pub(expr: &Expression, indent: usize) -> String {
    render_expression_at(expr, indent)
}

/// An arm needs an explicit `break` unless it falls through, diverges
/// (return/throw), is empty (shares the next arm's body), or is trailing.
fn needs_break(arm: &SwitchArm, is_last: bool) -> bool {
    if is_last || !arm.breaks {
        return false;
    }
    match arm.body.last() {
        None => false,
        Some(Statement::Return(_)) => false,
        Some(Statement::Expression(Expression::Unknown(text)))
            if text.trim_start().starts_with("throw ") =>
        {
            false
        }
        _ => true,
    }
}

/// Check if a method is a synthetic enum method that should be hidden
fn is_enum_synthetic_method(name: &str) -> bool {
    matches!(name, "$values" | "values" | "valueOf")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_starts_with_watermark() {
        let class = ClassDecl {
            name: "Example".to_string(),
            package: None,
            imports: vec![],
            fields: vec![],
            methods: vec![],
            access_flags: 0x0001,
            super_name: None,
            interfaces: vec![],
            type_params: String::new(),
            is_enum: false,
            is_interface: false,
            is_annotation: false,
            enum_constants: vec![],
            annotations: vec![],
            inner_class_stubs: vec![],
        };
        let rendered = class.render();
        let first = rendered.lines().next().unwrap_or_default();
        assert!(
            first.starts_with("// Decompiled by Vinylite v"),
            "watermark missing: {first:?}"
        );
        assert!(first.contains("github.com/oaniggggga/vinylite"));
    }

    fn method_with_flags(name: &str, access_flags: u16) -> MethodDecl {
        MethodDecl {
            name: name.to_string(),
            statements: vec![],
            access_flags,
            return_type: "void".to_string(),
            param_types: vec![],
            param_names: vec![],
            class_name: "Example".to_string(),
            type_params: String::new(),
            annotations: vec![],
        }
    }

    fn render_single_method(method: MethodDecl) -> String {
        ClassDecl {
            name: "Example".to_string(),
            package: None,
            imports: vec![],
            fields: vec![],
            methods: vec![method],
            access_flags: 0x0001,
            super_name: None,
            interfaces: vec![],
            type_params: String::new(),
            is_enum: false,
            is_interface: false,
            is_annotation: false,
            enum_constants: vec![],
            annotations: vec![],
            inner_class_stubs: vec![],
        }
        .render()
    }

    #[test]
    fn renders_method_access_flags() {
        // synchronized + final use their real bits (0x0020 / 0x0010).
        let out = render_single_method(method_with_flags("work", 0x0001 | 0x0010 | 0x0020));
        assert!(
            out.contains("public final synchronized void work()"),
            "{out}"
        );
        // Bridge (0x0040) and synthetic (0x1000) must never leak modifiers.
        let out = render_single_method(method_with_flags("get", 0x0001 | 0x0040 | 0x1000));
        assert!(!out.contains("native"), "bridge leaked: {out}");
        assert!(!out.contains("final"), "synthetic leaked: {out}");
        // Native and abstract methods are bodiless in valid Java.
        let out = render_single_method(method_with_flags("wait0", 0x0001 | 0x0100));
        assert!(out.contains("public native void wait0();"), "{out}");
        let out = render_single_method(method_with_flags("run", 0x0400));
        assert!(out.contains("abstract void run();"), "{out}");
    }

    #[test]
    fn escapes_string_literals_and_float_edge_cases() {
        let lit = render_expression(&Expression::ConstString(
            "a\nb\rc\td\"e\\f\u{1}g".to_string(),
        ));
        assert_eq!(lit, "\"a\\nb\\rc\\td\\\"e\\\\f\\u0001g\"", "{lit}");
        assert_eq!(
            render_expression(&Expression::ConstFloat(f32::NAN)),
            "Float.NaN"
        );
        assert_eq!(
            render_expression(&Expression::ConstFloat(f32::NEG_INFINITY)),
            "Float.NEGATIVE_INFINITY"
        );
        assert_eq!(render_expression(&Expression::ConstFloat(1.0)), "1.0f");
        assert_eq!(
            render_expression(&Expression::ConstDouble(f64::NAN)),
            "Double.NaN"
        );
    }

    #[test]
    fn renders_annotations_above_members() {
        let mut method = method_with_flags("get", 0x0001);
        method.annotations = vec!["Override".to_string(), "Deprecated".to_string()];
        let out = render_single_method(method);
        let lines: Vec<&str> = out.lines().collect();
        let at = lines
            .iter()
            .position(|l| l.trim() == "@Override")
            .expect("missing @Override");
        assert_eq!(lines[at + 1].trim(), "@Deprecated");
        assert!(
            lines[at + 2].starts_with("    public "),
            "member follows annotations: {out}"
        );
    }

    #[test]
    fn renders_simple_class() {
        let class = ClassDecl {
            name: "Example".to_string(),
            package: Some("com.example".to_string()),
            imports: vec!["java.util.List".to_string(), "unused.Import".to_string()],
            fields: vec![],
            methods: vec![MethodDecl {
                name: "getItems".to_string(),
                statements: vec![Statement::Return(Some(Expression::New {
                    class: "List".to_string(),
                    args: vec![],
                }))],
                access_flags: 0x0001,
                return_type: "int".to_string(),
                param_types: vec![],
                param_names: vec![],
                class_name: "Example".to_string(),
                type_params: String::new(),
                annotations: vec![],
            }],
            access_flags: 0x0001,
            super_name: Some("java.lang.Object".to_string()),
            interfaces: vec![],
            type_params: String::new(),
            is_enum: false,
            is_interface: false,
            is_annotation: false,
            enum_constants: vec![],
            annotations: vec![],
            inner_class_stubs: vec![],
        };

        let rendered = class.render();
        assert!(rendered.contains("package com.example;"));
        // List is used in body → import kept; unused.Import not used → filtered
        assert!(rendered.contains("import java.util.List;"));
        assert!(!rendered.contains("unused.Import"));
        assert!(rendered.contains("public class Example"));
        assert!(rendered.contains("new List()"));
    }

    #[test]
    fn shortens_generic_types_in_fields_and_extends() {
        let class = ClassDecl {
            name: "Repo".to_string(),
            package: None,
            imports: vec!["java.util.List".to_string(), "java.lang.Enum".to_string()],
            fields: vec![FieldDecl {
                name: "items".to_string(),
                field_type: "java.util.List<java.lang.String>".to_string(),
                access_flags: 0x0002,
                initial_value: None,
                annotations: vec![],
            }],
            methods: vec![],
            access_flags: 0x0001,
            super_name: Some("java.lang.Enum<com.example.Repo>".to_string()),
            interfaces: vec![],
            type_params: String::new(),
            is_enum: false,
            is_interface: false,
            is_annotation: false,
            enum_constants: vec![],
            annotations: vec![],
            inner_class_stubs: vec![],
        };

        let rendered = class.render();
        assert!(rendered.contains("private List<String> items;"));
        assert!(rendered.contains("extends Enum<Repo>"));
        // No fully-qualified names leak into the body (imports carry them).
        assert!(!rendered.contains("java.lang.String"));
        assert!(!rendered.contains("com.example.Repo"));
    }

    #[test]
    fn renders_switch_with_breaks_and_default() {
        let switch = Statement::Switch {
            discriminant: Expression::Local("mode".to_string()),
            arms: vec![
                SwitchArm {
                    keys: vec![1, 2],
                    is_default: false,
                    body: vec![Statement::Expression(Expression::Invoke {
                        ret: None,
                        target: "run".to_string(),
                        args: vec![],
                    })],
                    breaks: true,
                },
                SwitchArm {
                    keys: vec![],
                    is_default: true,
                    body: vec![Statement::Return(None)],
                    breaks: true,
                },
            ],
        };
        let class = ClassDecl {
            name: "S".to_string(),
            package: None,
            imports: vec![],
            fields: vec![],
            methods: vec![MethodDecl {
                name: "go".to_string(),
                statements: vec![switch],
                access_flags: 0x0001,
                return_type: "void".to_string(),
                param_types: vec![],
                param_names: vec![],
                class_name: "S".to_string(),
                type_params: String::new(),
                annotations: vec![],
            }],
            access_flags: 0x0001,
            super_name: None,
            interfaces: vec![],
            type_params: String::new(),
            is_enum: false,
            is_interface: false,
            is_annotation: false,
            enum_constants: vec![],
            annotations: vec![],
            inner_class_stubs: vec![],
        };
        let rendered = class.render();
        assert!(rendered.contains("switch (mode) {"));
        assert!(rendered.contains("case 1, 2:"));
        assert!(rendered.contains("break;"));
        assert!(rendered.contains("default:"));
        assert!(rendered.contains("return;"));
    }
}
