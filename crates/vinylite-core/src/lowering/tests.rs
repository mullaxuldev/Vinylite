use super::*;
use crate::bytecode::{Instruction, InstructionKind};

fn test_code(instructions: Vec<Instruction>) -> crate::classfile::CodeAttribute {
    crate::classfile::CodeAttribute {
        max_stack: 16,
        max_locals: 16,
        raw_code: Vec::new(),
        instructions,
        exception_table: Vec::new(),
        local_variable_table: None,
        local_variable_type_table: None,
        stack_map_table: None,
        line_number_table: None,
    }
}

#[test]
fn for_loop_with_if_else_body_reconstructed() {
    // Mirrors SimpleTest.java:
    // for (int i = 0; i < 5; i++) {
    //     if (i % 2 == 0) { sb.append("even").append(i); }
    //     else { sb.append("odd").append(i); }
    // }
    let pool = vec![
        Recoverable::Missing, // 0
        Recoverable::Present(ConstantPoolEntry::Utf8(
            "java/lang/StringBuilder".to_string(),
        )), // 1
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 1 }), // 2
        Recoverable::Present(ConstantPoolEntry::Utf8("<init>".to_string())), // 3
        Recoverable::Present(ConstantPoolEntry::Utf8("()V".to_string())), // 4
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 3,
            descriptor_index: 4,
        }), // 5
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 2,
            name_and_type_index: 5,
        }), // 6
        Recoverable::Present(ConstantPoolEntry::Utf8("append".to_string())), // 7
        Recoverable::Present(ConstantPoolEntry::Utf8(
            "(Ljava/lang/String;)Ljava/lang/StringBuilder;".to_string(),
        )), // 8
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 7,
            descriptor_index: 8,
        }), // 9
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 2,
            name_and_type_index: 9,
        }), // 10
        Recoverable::Present(ConstantPoolEntry::Utf8(
            "(I)Ljava/lang/StringBuilder;".to_string(),
        )), // 11
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 7,
            descriptor_index: 11,
        }), // 12
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 2,
            name_and_type_index: 12,
        }), // 13
        Recoverable::Present(ConstantPoolEntry::Utf8("toString".to_string())), // 14
        Recoverable::Present(ConstantPoolEntry::Utf8("()Ljava/lang/String;".to_string())), // 15
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 14,
            descriptor_index: 15,
        }), // 16
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 2,
            name_and_type_index: 16,
        }), // 17
        Recoverable::Present(ConstantPoolEntry::Utf8("even".to_string())), // 18
        Recoverable::Present(ConstantPoolEntry::Utf8("odd".to_string())), // 19
        Recoverable::Present(ConstantPoolEntry::Utf8("test:".to_string())), // 20
        Recoverable::Present(ConstantPoolEntry::Utf8("java/lang/System".to_string())), // 21
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 21 }), // 22
        Recoverable::Present(ConstantPoolEntry::Utf8("out".to_string())), // 23
        Recoverable::Present(ConstantPoolEntry::Utf8("Ljava/io/PrintStream;".to_string())), // 24
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 23,
            descriptor_index: 24,
        }), // 25
        Recoverable::Present(ConstantPoolEntry::FieldRef {
            class_index: 22,
            name_and_type_index: 25,
        }), // 26
        Recoverable::Present(ConstantPoolEntry::Utf8("java/io/PrintStream".to_string())), // 27
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 27 }), // 28
        Recoverable::Present(ConstantPoolEntry::Utf8("println".to_string())), // 29
        Recoverable::Present(ConstantPoolEntry::Utf8("(Ljava/lang/String;)V".to_string())), // 30
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 29,
            descriptor_index: 30,
        }), // 31
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 28,
            name_and_type_index: 31,
        }), // 32
        Recoverable::Present(ConstantPoolEntry::String { string_index: 20 }), // 33 -> "test:"
        Recoverable::Present(ConstantPoolEntry::String { string_index: 18 }), // 34 -> "even"
        Recoverable::Present(ConstantPoolEntry::String { string_index: 19 }), // 35 -> "odd"
    ];
    let int = crate::bytecode::LoadStoreType::Int;
    let ref_ = crate::bytecode::LoadStoreType::Reference;
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 3,
            kind: InstructionKind::Type {
                opcode: 0xbb,
                cp_index: 2,
            },
        },
        Instruction {
            offset: 3,
            length: 1,
            kind: InstructionKind::Stack(crate::bytecode::StackOp::Dup),
        },
        Instruction {
            offset: 4,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb7,
                cp_index: 6,
            },
        },
        Instruction {
            offset: 7,
            length: 1,
            kind: InstructionKind::Store { ty: ref_, index: 1 },
        },
        Instruction {
            offset: 8,
            length: 1,
            kind: InstructionKind::Load { ty: ref_, index: 1 },
        },
        Instruction {
            offset: 9,
            length: 2,
            kind: InstructionKind::Ldc(33),
        },
        Instruction {
            offset: 11,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 10,
            },
        },
        Instruction {
            offset: 14,
            length: 1,
            kind: InstructionKind::Stack(crate::bytecode::StackOp::Pop),
        },
        Instruction {
            offset: 15,
            length: 1,
            kind: InstructionKind::Iconst(0),
        },
        Instruction {
            offset: 16,
            length: 1,
            kind: InstructionKind::Store { ty: int, index: 2 },
        },
        Instruction {
            offset: 17,
            length: 3,
            kind: InstructionKind::Load { ty: int, index: 2 },
        },
        Instruction {
            offset: 18,
            length: 1,
            kind: InstructionKind::Iconst(5),
        },
        Instruction {
            offset: 19,
            length: 3,
            kind: InstructionKind::If {
                opcode: 0xa2,
                target: 59,
            },
        },
        Instruction {
            offset: 22,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 2 },
        },
        Instruction {
            offset: 23,
            length: 1,
            kind: InstructionKind::Iconst(2),
        },
        Instruction {
            offset: 24,
            length: 1,
            kind: InstructionKind::Arithmetic { opcode: 0x70 },
        },
        Instruction {
            offset: 25,
            length: 3,
            kind: InstructionKind::If {
                opcode: 0x9a,
                target: 42,
            },
        },
        Instruction {
            offset: 28,
            length: 1,
            kind: InstructionKind::Load { ty: ref_, index: 1 },
        },
        Instruction {
            offset: 29,
            length: 2,
            kind: InstructionKind::Ldc(34),
        },
        Instruction {
            offset: 31,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 10,
            },
        },
        Instruction {
            offset: 34,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 2 },
        },
        Instruction {
            offset: 35,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 13,
            },
        },
        Instruction {
            offset: 38,
            length: 1,
            kind: InstructionKind::Stack(crate::bytecode::StackOp::Pop),
        },
        Instruction {
            offset: 39,
            length: 3,
            kind: InstructionKind::Goto(53),
        },
        Instruction {
            offset: 42,
            length: 1,
            kind: InstructionKind::Load { ty: ref_, index: 1 },
        },
        Instruction {
            offset: 43,
            length: 2,
            kind: InstructionKind::Ldc(35),
        },
        Instruction {
            offset: 45,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 10,
            },
        },
        Instruction {
            offset: 48,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 2 },
        },
        Instruction {
            offset: 49,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 13,
            },
        },
        Instruction {
            offset: 52,
            length: 1,
            kind: InstructionKind::Stack(crate::bytecode::StackOp::Pop),
        },
        Instruction {
            offset: 53,
            length: 3,
            kind: InstructionKind::Iinc {
                index: 2,
                amount: 1,
            },
        },
        Instruction {
            offset: 56,
            length: 3,
            kind: InstructionKind::Goto(17),
        },
        Instruction {
            offset: 59,
            length: 3,
            kind: InstructionKind::Field {
                opcode: 0xb2,
                cp_index: 26,
            },
        },
        Instruction {
            offset: 62,
            length: 1,
            kind: InstructionKind::Load { ty: ref_, index: 1 },
        },
        Instruction {
            offset: 63,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 17,
            },
        },
        Instruction {
            offset: 66,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 32,
            },
        },
        Instruction {
            offset: 69,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Void),
        },
    ];
    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "main",
        "([Ljava/lang/String;)V",
        None,
        &code,
        "SimpleTest",
        0x0009,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    // The counted loop must be canonicalized into a For whose body keeps
    // the if/else: For { init: [var_2 = 0], cond: var_2 < 5,
    // update: [var_2++], body: [If { then, else }] }.
    let for_debug = method
        .statements
        .iter()
        .find(|s| matches!(s, Statement::For { .. }))
        .map(|s| format!("{s:?}"))
        .expect("for loop missing");
    assert!(
        for_debug.contains("op: Lt"),
        "loop condition i < 5 missing: {for_debug}"
    );
    assert!(
        for_debug.contains("ConstInt(0)"),
        "loop init missing: {for_debug}"
    );
    assert!(
        for_debug.contains("even") && for_debug.contains("odd"),
        "if/else branches missing in loop body: {for_debug}"
    );
    assert!(
        for_debug.contains("then_body: ["),
        "then branch empty: {for_debug}"
    );
    assert!(
        for_debug.contains("else_body: Some(["),
        "else branch missing: {for_debug}"
    );
}

#[test]
fn ternary_reconstruction_from_if_else_assignment() {
    // Mirrors: int r; if (a > b) { r = 1; } else { r = 2; } -> r = a > b ? 1 : 2;
    let pool = vec![Recoverable::Missing]; // unused by these opcodes
    let int = crate::bytecode::LoadStoreType::Int;
    let instructions = vec![
        // a > b  (params: a=1, b=2)
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 1 },
        },
        Instruction {
            offset: 1,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 2 },
        },
        Instruction {
            offset: 2,
            length: 3,
            kind: InstructionKind::If {
                opcode: 0xa3,
                target: 10,
            },
        }, // if_icmple -> else
        // then: r = 1
        Instruction {
            offset: 5,
            length: 1,
            kind: InstructionKind::Iconst(1),
        },
        Instruction {
            offset: 6,
            length: 1,
            kind: InstructionKind::Store { ty: int, index: 3 },
        },
        Instruction {
            offset: 7,
            length: 3,
            kind: InstructionKind::Goto(13),
        },
        // else: r = 2
        Instruction {
            offset: 10,
            length: 1,
            kind: InstructionKind::Iconst(2),
        },
        Instruction {
            offset: 11,
            length: 1,
            kind: InstructionKind::Store { ty: int, index: 3 },
        },
        // join: return r
        Instruction {
            offset: 13,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 3 },
        },
        Instruction {
            offset: 14,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Int),
        },
    ];
    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "pick",
        "(II)I",
        None,
        &code,
        "TernaryTest",
        0x0009,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    let debug = format!("{:?}", method.statements);
    assert!(debug.contains("Ternary"), "ternary missing, got: {debug}");
    assert!(
        debug.contains("ConstInt(1)") && debug.contains("ConstInt(2)"),
        "ternary arms wrong: {debug}"
    );
}

#[test]
fn ternary_reconstruction_from_early_return_fallthrough() {
    // `if (c) { return -1; } return 1;` -> `return c ? -1 : 1;`
    // (implicit else: the then-arm diverges, so fall-through means !c).
    let mut stmts = vec![
        Statement::If {
            condition: Expression::Local("c".to_string()),
            then_body: vec![Statement::Return(Some(Expression::ConstInt(-1)))],
            else_body: None,
        },
        Statement::Return(Some(Expression::ConstInt(1))),
    ];
    reconstruct_ternaries_recursive(&mut stmts);
    assert_eq!(
        stmts,
        vec![Statement::Return(Some(Expression::Ternary {
            condition: Box::new(Expression::Local("c".to_string())),
            then_expr: Box::new(Expression::ConstInt(-1)),
            else_expr: Box::new(Expression::ConstInt(1)),
        }))],
    );
}

#[test]
fn ternary_does_not_nest_across_rules() {
    // `if (a) { return 1; } if (b) { return 2; } else { return 3; }`:
    // the inner if/else still fuses (flat), but the outer fall-through
    // must NOT fold onto it — `a ? 1 : (b ? 2 : 3)` is deliberately
    // left as explicit if/else for readability.
    let mut stmts = vec![
        Statement::If {
            condition: Expression::Local("a".to_string()),
            then_body: vec![Statement::Return(Some(Expression::ConstInt(1)))],
            else_body: None,
        },
        Statement::If {
            condition: Expression::Local("b".to_string()),
            then_body: vec![Statement::Return(Some(Expression::ConstInt(2)))],
            else_body: Some(vec![Statement::Return(Some(Expression::ConstInt(3)))]),
        },
    ];
    reconstruct_ternaries_recursive(&mut stmts);
    assert_eq!(
        stmts,
        vec![
            Statement::If {
                condition: Expression::Local("a".to_string()),
                then_body: vec![Statement::Return(Some(Expression::ConstInt(1)))],
                else_body: None,
            },
            Statement::Return(Some(Expression::Ternary {
                condition: Box::new(Expression::Local("b".to_string())),
                then_expr: Box::new(Expression::ConstInt(2)),
                else_expr: Box::new(Expression::ConstInt(3)),
            })),
        ],
    );
}

#[test]
fn ternary_does_not_nest_in_call_args() {
    // `if (c) { x = f(d ? 1 : 2); } else { x = 3; }` stays unfolded:
    // folding would bury a ternary inside call args.
    let nested = Expression::Ternary {
        condition: Box::new(Expression::Local("d".to_string())),
        then_expr: Box::new(Expression::ConstInt(1)),
        else_expr: Box::new(Expression::ConstInt(2)),
    };
    let mut stmts = vec![Statement::If {
        condition: Expression::Local("c".to_string()),
        then_body: vec![Statement::Assign {
            target: "x".to_string(),
            value: Expression::Invoke {
                ret: None,
                target: "f".to_string(),
                args: vec![nested],
            },
        }],
        else_body: Some(vec![Statement::Assign {
            target: "x".to_string(),
            value: Expression::ConstInt(3),
        }]),
    }];
    let before = stmts.clone();
    reconstruct_ternaries_recursive(&mut stmts);
    assert_eq!(stmts, before);
}

#[test]
fn ternary_does_not_fold_assignment_fallthrough() {
    // `if (c) { x = a; } x = b;` is NOT a ternary: when c holds,
    // x is assigned twice. Must be left alone.
    let mut stmts = vec![
        Statement::If {
            condition: Expression::Local("c".to_string()),
            then_body: vec![Statement::Assign {
                target: "x".to_string(),
                value: Expression::ConstInt(1),
            }],
            else_body: None,
        },
        Statement::Assign {
            target: "x".to_string(),
            value: Expression::ConstInt(2),
        },
    ];
    let before = stmts.clone();
    reconstruct_ternaries_recursive(&mut stmts);
    assert_eq!(stmts, before);
}

#[test]
fn stack_composes_load_and_getfield() {
    let pool = vec![
        Recoverable::Missing,
        Recoverable::Present(ConstantPoolEntry::Utf8("Foo".to_string())),
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 1 }),
        Recoverable::Present(ConstantPoolEntry::Utf8("name".to_string())),
        Recoverable::Present(ConstantPoolEntry::Utf8("Ljava/lang/String;".to_string())),
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 3,
            descriptor_index: 4,
        }),
        Recoverable::Present(ConstantPoolEntry::FieldRef {
            class_index: 2,
            name_and_type_index: 5,
        }),
    ];

    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Load {
                ty: crate::bytecode::LoadStoreType::Reference,
                index: 0,
            },
        },
        Instruction {
            offset: 1,
            length: 3,
            kind: InstructionKind::Field {
                opcode: 0xb4,
                cp_index: 6,
            },
        },
    ];

    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "$2",
        None,
        &code,
        "$4",
        0,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    assert_eq!(method.statements.len(), 1);
    match &method.statements[0] {
        Statement::Expression(Expression::FieldAccess { field, .. }) => {
            assert_eq!(field, "name");
        }
        other => panic!("expected FieldAccess, got {other:?}"),
    }
}

#[test]
fn stack_composes_invoke_with_args() {
    let pool = vec![
        Recoverable::Missing, // 0
        Recoverable::Present(ConstantPoolEntry::Utf8("java/lang/System".to_string())), // 1
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 1 }), // 2
        Recoverable::Present(ConstantPoolEntry::Utf8("out".to_string())), // 3
        Recoverable::Present(ConstantPoolEntry::Utf8("Ljava/io/PrintStream;".to_string())), // 4
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 3,
            descriptor_index: 4,
        }), // 5
        Recoverable::Present(ConstantPoolEntry::FieldRef {
            class_index: 2,
            name_and_type_index: 5,
        }), // 6
        Recoverable::Present(ConstantPoolEntry::Utf8("java/io/PrintStream".to_string())), // 7
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 7 }), // 8
        Recoverable::Present(ConstantPoolEntry::Utf8("println".to_string())), // 9
        Recoverable::Present(ConstantPoolEntry::Utf8("(Ljava/lang/String;)V".to_string())), // 10
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 9,
            descriptor_index: 10,
        }), // 11
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 8,
            name_and_type_index: 11,
        }), // 12
        Recoverable::Present(ConstantPoolEntry::Utf8("hello".to_string())), // 13
        Recoverable::Present(ConstantPoolEntry::String { string_index: 13 }), // 14
    ];

    let instructions = vec![
        Instruction {
            offset: 0,
            length: 3,
            kind: InstructionKind::Field {
                opcode: 0xb2,
                cp_index: 6,
            },
        },
        Instruction {
            offset: 3,
            length: 2,
            kind: InstructionKind::Ldc(14),
        },
        Instruction {
            offset: 5,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb6,
                cp_index: 12,
            },
        },
    ];

    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "$2",
        None,
        &code,
        "$4",
        0,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    assert_eq!(method.statements.len(), 1);
    match &method.statements[0] {
        Statement::Expression(Expression::Invoke { target, args, .. }) => {
            assert_eq!(target, "System.out.println");
            assert_eq!(args.len(), 1);
            assert_eq!(args[0], Expression::ConstString("hello".to_string()));
        }
        other => panic!("expected Invoke, got {other:?}"),
    }
}

#[test]
fn new_constructor_composes() {
    let pool = vec![
        Recoverable::Missing,
        Recoverable::Present(ConstantPoolEntry::Utf8("Foo".to_string())),
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 1 }),
        Recoverable::Present(ConstantPoolEntry::Utf8("<init>".to_string())),
        Recoverable::Present(ConstantPoolEntry::Utf8("()V".to_string())),
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 3,
            descriptor_index: 4,
        }),
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 2,
            name_and_type_index: 5,
        }),
    ];

    let instructions = vec![
        Instruction {
            offset: 0,
            length: 3,
            kind: InstructionKind::Type {
                opcode: 0xbb,
                cp_index: 2,
            },
        },
        Instruction {
            offset: 3,
            length: 1,
            kind: InstructionKind::Stack(crate::bytecode::StackOp::Dup),
        },
        Instruction {
            offset: 4,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb7,
                cp_index: 6,
            },
        },
        Instruction {
            offset: 7,
            length: 1,
            kind: InstructionKind::Store {
                ty: crate::bytecode::LoadStoreType::Reference,
                index: 1,
            },
        },
        Instruction {
            offset: 8,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Void),
        },
    ];

    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "$2",
        None,
        &code,
        "$4",
        0,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    // var_1 = new Foo(); (trailing void return removed)
    assert_eq!(method.statements.len(), 1);
    match &method.statements[0] {
        Statement::VarDecl { target, value, .. } => {
            assert_eq!(target, "var_1");
            assert!(matches!(value, Some(Expression::New { .. })));
        }
        Statement::Assign { target, value } => {
            assert_eq!(target, "var_1");
            assert!(matches!(value, Expression::New { .. }));
        }
        other => panic!("expected VarDecl/Assign(New), got {other:?}"),
    }
}

#[test]
fn return_composes_value() {
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Iconst(42),
        },
        Instruction {
            offset: 1,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Int),
        },
    ];

    let pool: Vec<Recoverable<ConstantPoolEntry>> = vec![];
    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "$2",
        None,
        &code,
        "$4",
        0,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    assert_eq!(method.statements.len(), 1);
    match &method.statements[0] {
        Statement::Return(Some(Expression::ConstInt(42))) => {}
        other => panic!("expected Return(ConstInt(42)), got {other:?}"),
    }
}

#[test]
fn putfield_composes_with_stack() {
    // aload_0 + new Foo() + putfield should produce this.x = new Foo()
    let pool = vec![
        Recoverable::Missing,                                               // 0
        Recoverable::Present(ConstantPoolEntry::Utf8("Bar".to_string())),   // 1
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 1 }),   // 2
        Recoverable::Present(ConstantPoolEntry::Utf8("Foo".to_string())),   // 3
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 3 }),   // 4
        Recoverable::Present(ConstantPoolEntry::Utf8("x".to_string())),     // 5
        Recoverable::Present(ConstantPoolEntry::Utf8("LFoo;".to_string())), // 6
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 5,
            descriptor_index: 6,
        }), // 7
        Recoverable::Present(ConstantPoolEntry::FieldRef {
            class_index: 2,
            name_and_type_index: 7,
        }), // 8
        Recoverable::Present(ConstantPoolEntry::Utf8("<init>".to_string())), // 9
        Recoverable::Present(ConstantPoolEntry::Utf8("()V".to_string())),   // 10
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 9,
            descriptor_index: 10,
        }), // 11
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 4,
            name_and_type_index: 11,
        }), // 12
    ];

    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Load {
                ty: crate::bytecode::LoadStoreType::Reference,
                index: 0,
            },
        },
        Instruction {
            offset: 1,
            length: 3,
            kind: InstructionKind::Type {
                opcode: 0xbb,
                cp_index: 4,
            },
        },
        Instruction {
            offset: 4,
            length: 1,
            kind: InstructionKind::Stack(crate::bytecode::StackOp::Dup),
        },
        Instruction {
            offset: 5,
            length: 3,
            kind: InstructionKind::Invoke {
                opcode: 0xb7,
                cp_index: 12,
            },
        },
        Instruction {
            offset: 8,
            length: 3,
            kind: InstructionKind::Field {
                opcode: 0xb5,
                cp_index: 8,
            },
        },
    ];

    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "$2",
        None,
        &code,
        "$4",
        0,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    assert_eq!(method.statements.len(), 1);
    match &method.statements[0] {
        Statement::Assign { target, value } => {
            assert!(
                target.contains("x"),
                "target should contain field name 'x', got: {target}"
            );
            assert!(
                matches!(value, Expression::New { .. }),
                "value should be New, got: {value:?}"
            );
        }
        other => panic!("expected Assign with New, got {other:?}"),
    }
}

#[test]
fn store_reuses_lvt_name_without_splitting() {
    // Slot 1 is named `count` in the LocalVariableTable: stores must
    // reuse it instead of emitting a parallel `var_1` variable.
    let pool = vec![
        Recoverable::Missing,
        Recoverable::Present(ConstantPoolEntry::Utf8("count".to_string())),
        Recoverable::Present(ConstantPoolEntry::Utf8("I".to_string())),
    ];
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Iconst(1),
        },
        Instruction {
            offset: 1,
            length: 1,
            kind: InstructionKind::Store {
                ty: crate::bytecode::LoadStoreType::Int,
                index: 1,
            },
        },
        Instruction {
            offset: 2,
            length: 1,
            kind: InstructionKind::Load {
                ty: crate::bytecode::LoadStoreType::Int,
                index: 1,
            },
        },
        Instruction {
            offset: 3,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Int),
        },
    ];
    let mut code = test_code(instructions);
    code.local_variable_table = Some(vec![crate::classfile::LocalVariableInfo {
        start_pc: 0,
        length: 10,
        name_index: 1,
        descriptor_index: 2,
        index: 1,
    }]);

    let method = lower_method_to_ast(
        &pool,
        "test",
        "()I",
        None,
        &code,
        "Test",
        0x0008,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    let rendered = method
        .statements
        .iter()
        .map(|s| format!("{s:?}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !rendered.contains("var_1"),
        "slot must not split into var_1, got:\n{rendered}"
    );
    assert!(
        rendered.contains("count"),
        "LVT name must survive, got:\n{rendered}"
    );
}

#[test]
fn hoists_loop_scoped_decl_used_after_loop() {
    // `int t = ...` inside a loop body but used after it: the declaration
    // must move to the method top, otherwise javac reports
    // "cannot find symbol".
    let mut stmts = vec![
        Statement::While {
            condition: Expression::ConstInt(1),
            body: vec![Statement::VarDecl {
                target: "t".to_string(),
                var_type: Some("int".to_string()),
                value: Some(Expression::ConstInt(0)),
            }],
        },
        Statement::Expression(Expression::Local("t".to_string())),
    ];
    hoist_out_of_scope_decls(
        &mut stmts,
        &std::collections::HashSet::new(),
        &std::collections::HashMap::new(),
    );
    assert!(
        matches!(
            &stmts[0],
            Statement::VarDecl { target, value: None, .. } if target == "t"
        ),
        "expected hoisted decl first, got: {stmts:?}"
    );
    match &stmts[1] {
        Statement::While { body, .. } => {
            assert!(
                matches!(
                    &body[0],
                    Statement::Assign { target, .. } if target == "t"
                ),
                "inner decl must become Assign, got: {body:?}"
            );
        }
        other => panic!("expected While, got {other:?}"),
    }
}

#[test]
fn splits_slot_reused_for_incompatible_type() {
    // Same name stored as int then as String: the second store must
    // continue under a fresh name or javac reports "incompatible types".
    let mut stmts = vec![
        Statement::VarDecl {
            target: "x".to_string(),
            var_type: Some("int".to_string()),
            value: Some(Expression::ConstInt(0)),
        },
        Statement::Assign {
            target: "x".to_string(),
            value: Expression::ConstString("s".to_string()),
        },
        Statement::Expression(Expression::Local("x".to_string())),
    ];
    split_incompatible_local_reuse(&mut stmts, &std::collections::HashSet::new());
    match &stmts[1] {
        Statement::VarDecl { target, .. } => assert_eq!(target, "x_2"),
        other => panic!("expected renamed VarDecl, got {other:?}"),
    }
    match &stmts[2] {
        Statement::Expression(Expression::Local(name)) => assert_eq!(name, "x_2"),
        other => panic!("expected renamed read, got {other:?}"),
    }
}

#[test]
fn simplifies_int_zero_comparison_to_bare_boolean() {
    let empty = std::collections::HashSet::new();
    let mut ne = Expression::Binary {
        left: Box::new(Expression::Local("flag".to_string())),
        op: BinaryOp::Ne,
        right: Box::new(Expression::ConstInt(0)),
    };
    assert!(simplify_condition(&mut ne, &empty));
    assert_eq!(ne, Expression::Local("flag".to_string()));

    let mut eq = Expression::Binary {
        left: Box::new(Expression::Local("flag".to_string())),
        op: BinaryOp::Eq,
        right: Box::new(Expression::ConstInt(0)),
    };
    assert!(simplify_condition(&mut eq, &empty));
    assert_eq!(
        eq,
        Expression::Unary {
            op: UnaryOp::Not,
            operand: Box::new(Expression::Local("flag".to_string())),
        }
    );
}

#[test]
fn keeps_zero_comparison_for_known_int_local() {
    // `p` is a positively-typed int (e.g. JsonReader's `peeked` cache):
    // `p == 0` / `p != 1` are real comparisons, not boolean residue.
    let mut numeric = std::collections::HashSet::new();
    numeric.insert("p".to_string());

    let mut eq = Expression::Binary {
        left: Box::new(Expression::Local("p".to_string())),
        op: BinaryOp::Eq,
        right: Box::new(Expression::ConstInt(0)),
    };
    assert!(!simplify_condition(&mut eq, &numeric));
    assert!(matches!(eq, Expression::Binary { .. }));

    let mut ne_one = Expression::Binary {
        left: Box::new(Expression::Local("p".to_string())),
        op: BinaryOp::Ne,
        right: Box::new(Expression::ConstInt(1)),
    };
    assert!(!simplify_condition(&mut ne_one, &numeric));
    assert!(matches!(ne_one, Expression::Binary { .. }));
}

#[test]
fn hoists_super_call_before_this_field_assignment() {
    // Inner-class bytecode stores `this$0` before `invokespecial <init>`;
    // the rendered constructor must still start with `super(...)`.
    let mut stmts = vec![
        Statement::Assign {
            target: "this.this$0".to_string(),
            value: Expression::Local("this$0".to_string()),
        },
        Statement::Expression(Expression::Invoke {
            ret: None,
            target: "super".to_string(),
            args: Vec::new(),
        }),
    ];
    hoist_constructor_call(&mut stmts);
    assert!(matches!(
        &stmts[0],
        Statement::Expression(Expression::Invoke { target, .. }) if target == "super"
    ));
    assert!(matches!(&stmts[1], Statement::Assign { .. }));
}

#[test]
fn renames_catch_var_that_collides_with_a_local() {
    // `JsonTreeWriter e;` plus `catch (IOException e)` is illegal Java:
    // the handler variable must be renamed and its references updated.
    let mut stmts = vec![
        Statement::VarDecl {
            target: "e".to_string(),
            var_type: Some("JsonTreeWriter".to_string()),
            value: Some(Expression::New {
                class: "JsonTreeWriter".to_string(),
                args: Vec::new(),
            }),
        },
        Statement::TryCatch {
            try_body: vec![Statement::Expression(Expression::Invoke {
                ret: None,
                target: "e".to_string(),
                args: Vec::new(),
            })],
            catch_type: "IOException".to_string(),
            catch_var: "e".to_string(),
            catch_body: vec![Statement::Expression(Expression::Invoke {
                ret: None,
                target: "e".to_string(),
                args: Vec::new(),
            })],
            resources: Vec::new(),
            finally_body: None,
        },
    ];
    dedupe_catch_vars(&mut stmts, &[]);
    let Statement::TryCatch {
        catch_var,
        catch_body,
        ..
    } = &stmts[1]
    else {
        panic!("expected TryCatch");
    };
    assert_eq!(catch_var, "e2");
    assert!(matches!(
        &catch_body[0],
        Statement::Expression(Expression::Invoke { target, .. }) if target == "e2"
    ));
}

#[test]
fn declares_final_field_aliases_instead_of_reassigning() {
    // javac compiles `char[] buffer = this.buffer` to a plain store into a
    // slot named like the field; rendering a bare assignment reads as an
    // illegal final-field reassignment, so the alias needs its own name.
    use crate::lowering::naming::VarScope;
    let mut stmts = vec![
        Statement::Assign {
            target: "buffer".to_string(),
            value: Expression::Local("this.buffer".to_string()),
        },
        Statement::Expression(Expression::Local("buffer".to_string())),
    ];
    let mut scope: VarScope = std::collections::HashMap::new();
    scope.insert("buffer".to_string(), "!char[]".to_string());
    convert_assigns_to_var_decls_recursive(&mut stmts, &mut scope);
    match &stmts[0] {
        Statement::VarDecl { target, value, .. } => {
            assert_eq!(target, "buffer_2");
            assert!(value.is_some());
        }
        other => panic!("expected VarDecl, got {other:?}"),
    }
    // The later read must reference the renamed local.
    let text = crate::ast::render_expression_pub(&Expression::Local("buffer_2".into()));
    assert_eq!(text, "buffer_2");
    match &stmts[1] {
        Statement::Expression(expr) => {
            assert_eq!(crate::ast::render_expression_pub(expr), "buffer_2");
        }
        other => panic!("expected Expression, got {other:?}"),
    }
}

#[test]
fn hoists_catch_var_that_escapes_its_handler() {
    // Restructuring leaves `throw e;` after the try/catch; in Java `e` is
    // out of scope there. The pass must hoist a declaration before the
    // try and assign it from the (renamed) handler variable.
    let mut stmts = vec![
        Statement::TryCatch {
            try_body: vec![Statement::Expression(Expression::Invoke {
                ret: None,
                target: "work".to_string(),
                args: Vec::new(),
            })],
            catch_type: "Exception".to_string(),
            catch_var: "e".to_string(),
            catch_body: vec![Statement::Return(None)],
            resources: Vec::new(),
            finally_body: None,
        },
        Statement::Expression(Expression::Unknown("throw e".to_string())),
    ];
    hoist_escaping_catch_vars(&mut stmts, &[]);
    assert!(matches!(
        &stmts[0],
        Statement::VarDecl { target, value: Some(Expression::ConstNull), .. } if target == "e"
    ));
    let Statement::TryCatch {
        catch_var,
        catch_body,
        ..
    } = &stmts[1]
    else {
        panic!("expected TryCatch");
    };
    assert_eq!(catch_var, "eCaught");
    assert!(matches!(
        &catch_body[0],
        Statement::Assign { target, value: Expression::Local(v) }
            if target == "e" && v == "eCaught"
    ));
}

#[test]
fn keeps_genuine_integer_comparison() {
    // `(a - b) != 0` is arithmetic, not a boolean flag.
    let mut cond = Expression::Binary {
        left: Box::new(Expression::Binary {
            left: Box::new(Expression::Local("a".to_string())),
            op: BinaryOp::Sub,
            right: Box::new(Expression::Local("b".to_string())),
        }),
        op: BinaryOp::Ne,
        right: Box::new(Expression::ConstInt(0)),
    };
    assert!(!simplify_condition(
        &mut cond,
        &std::collections::HashSet::new()
    ));
}

#[test]
fn folds_constant_comparison_in_condition() {
    // `if (!(1 != 0))` (obfuscator opaque predicate) folds bottom-up.
    let mut cond = Expression::Unary {
        op: UnaryOp::Not,
        operand: Box::new(Expression::Binary {
            left: Box::new(Expression::ConstInt(1)),
            op: BinaryOp::Ne,
            right: Box::new(Expression::ConstInt(0)),
        }),
    };
    assert!(simplify_condition(
        &mut cond,
        &std::collections::HashSet::new()
    ));
    assert_eq!(cond, Expression::ConstInt(0));
}

#[test]
fn simplifies_double_negation_and_null() {
    let mut not_not = Expression::Unary {
        op: UnaryOp::Not,
        operand: Box::new(Expression::Unary {
            op: UnaryOp::Not,
            operand: Box::new(Expression::Local("x".to_string())),
        }),
    };
    assert!(simplify_condition(
        &mut not_not,
        &std::collections::HashSet::new()
    ));
    assert_eq!(not_not, Expression::Local("x".to_string()));

    let mut not_null_eq = Expression::Unary {
        op: UnaryOp::Not,
        operand: Box::new(Expression::Binary {
            left: Box::new(Expression::Local("o".to_string())),
            op: BinaryOp::Eq,
            right: Box::new(Expression::ConstNull),
        }),
    };
    assert!(simplify_condition(
        &mut not_null_eq,
        &std::collections::HashSet::new()
    ));
    assert_eq!(
        not_null_eq,
        Expression::Binary {
            left: Box::new(Expression::Local("o".to_string())),
            op: BinaryOp::Ne,
            right: Box::new(Expression::ConstNull),
        }
    );
}

#[test]
fn reconstructs_tableswitch_with_default() {
    let pool = vec![Recoverable::Missing];
    let int = crate::bytecode::LoadStoreType::Int;
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 0 },
        },
        Instruction {
            offset: 1,
            length: 1,
            kind: InstructionKind::TableSwitch {
                default: 10,
                low: 1,
                high: 2,
                targets: vec![4, 7],
            },
        },
        Instruction {
            offset: 4,
            length: 1,
            kind: InstructionKind::Iconst(10),
        },
        Instruction {
            offset: 5,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Int),
        },
        Instruction {
            offset: 7,
            length: 1,
            kind: InstructionKind::Iconst(20),
        },
        Instruction {
            offset: 8,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Int),
        },
        Instruction {
            offset: 10,
            length: 1,
            kind: InstructionKind::Iconst(30),
        },
        Instruction {
            offset: 11,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Int),
        },
    ];
    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "(I)I",
        None,
        &code,
        "Test",
        0x0008,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    assert_eq!(method.statements.len(), 1);
    match &method.statements[0] {
        Statement::Switch { discriminant, arms } => {
            assert_eq!(discriminant, &Expression::Local("arg0".to_string()));
            assert_eq!(arms.len(), 3);
            assert_eq!(arms[0].keys, vec![1]);
            assert!(!arms[0].is_default);
            assert_eq!(arms[1].keys, vec![2]);
            assert!(arms[2].is_default);
            assert!(arms[2].keys.is_empty());
        }
        other => panic!("expected Switch, got {other:?}"),
    }
}

#[test]
fn distributes_switch_join_store_per_arm() {
    // switch (arg0) { case 1: push 10 → join; case 2: push 20 → join;
    //   default: push 30 → join } join: store var_1
    // becomes per-arm `var_1 = <const>` with no trailing store.
    let pool = vec![Recoverable::Missing];
    let int = crate::bytecode::LoadStoreType::Int;
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 0 },
        },
        Instruction {
            offset: 1,
            length: 1,
            kind: InstructionKind::TableSwitch {
                default: 12,
                low: 1,
                high: 2,
                targets: vec![4, 8],
            },
        },
        Instruction {
            offset: 4,
            length: 1,
            kind: InstructionKind::Iconst(10),
        },
        Instruction {
            offset: 6,
            length: 1,
            kind: InstructionKind::Goto(14),
        },
        Instruction {
            offset: 8,
            length: 1,
            kind: InstructionKind::Iconst(20),
        },
        Instruction {
            offset: 10,
            length: 1,
            kind: InstructionKind::Goto(14),
        },
        Instruction {
            offset: 12,
            length: 1,
            kind: InstructionKind::Iconst(30),
        },
        Instruction {
            offset: 14,
            length: 1,
            kind: InstructionKind::Store { ty: int, index: 1 },
        },
        Instruction {
            offset: 15,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Void),
        },
    ];
    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "(I)V",
        None,
        &code,
        "Test",
        0x0008,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    // The join variable may be hoisted to a top-level declaration
    // (slot-reuse fix); the switch itself carries per-arm stores.
    let switch_stmt = method
        .statements
        .iter()
        .find_map(|s| match s {
            Statement::Switch { arms, .. } => Some(arms),
            _ => None,
        })
        .expect("expected a Switch statement");
    assert_eq!(switch_stmt.len(), 3);
    // Each arm carries its own store; the join store is gone.
    for arm in switch_stmt {
        let last = arm.body.last().expect("arm must end with store");
        assert!(
            matches!(last, Statement::Assign { .. } | Statement::VarDecl { .. }),
            "expected distributed store, got {last:?}"
        );
    }
}

#[test]
fn unreachable_trap_between_arms_does_not_poison_join() {
    // Mirrors real obfuscated switches: an unreachable `athrow` trap
    // sits between two arms. Linear simulation must not execute it
    // (it would pop the previous arm's value off the stack).
    let pool = vec![Recoverable::Missing];
    let int = crate::bytecode::LoadStoreType::Int;
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Load { ty: int, index: 0 },
        },
        Instruction {
            offset: 1,
            length: 1,
            kind: InstructionKind::TableSwitch {
                default: 12,
                low: 1,
                high: 1,
                targets: vec![4],
            },
        },
        Instruction {
            offset: 4,
            length: 1,
            kind: InstructionKind::Iconst(10),
        },
        Instruction {
            offset: 6,
            length: 1,
            kind: InstructionKind::Goto(14),
        },
        // Unreachable trap: no predecessor jumps here.
        Instruction {
            offset: 8,
            length: 1,
            kind: InstructionKind::Throw,
        },
        Instruction {
            offset: 12,
            length: 1,
            kind: InstructionKind::Iconst(30),
        },
        Instruction {
            offset: 14,
            length: 1,
            kind: InstructionKind::Store { ty: int, index: 1 },
        },
        Instruction {
            offset: 15,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Void),
        },
    ];
    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "(I)V",
        None,
        &code,
        "Test",
        0x0008,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    let rendered = format!("{:?}", method.statements);
    // The trap must not leak into the output...
    assert!(
        !rendered.contains("throw"),
        "unreachable trap leaked: {rendered}"
    );
    // ...and the join value must resolve per-arm.
    let switch_stmt = method
        .statements
        .iter()
        .find_map(|s| match s {
            Statement::Switch { arms, .. } => Some(arms),
            _ => None,
        })
        .expect("expected a Switch statement");
    assert_eq!(switch_stmt.len(), 2);
    for arm in switch_stmt {
        let last = arm.body.last().expect("arm must end with store");
        assert!(
            matches!(last, Statement::Assign { .. } | Statement::VarDecl { .. }),
            "expected distributed store, got {last:?}"
        );
    }
}

#[test]
fn folds_string_concat_with_constants() {
    // invokedynamic makeConcatWithConstants("A\u{1}B\u{2}", dynamic, 42)
    let pool = vec![
        Recoverable::Missing, // 0
        Recoverable::Present(ConstantPoolEntry::Utf8(
            "java/lang/invoke/StringConcatFactory".to_string(),
        )), // 1
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 1 }), // 2
        Recoverable::Present(ConstantPoolEntry::Utf8(
            "makeConcatWithConstants".to_string(),
        )), // 3
        Recoverable::Present(ConstantPoolEntry::Utf8(
            "(Ljava/lang/String;I)Ljava/lang/String;".to_string(),
        )), // 4
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 3,
            descriptor_index: 4,
        }), // 5
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 2,
            name_and_type_index: 5,
        }), // 6
        Recoverable::Present(ConstantPoolEntry::MethodHandle {
            reference_kind: 6,
            reference_index: 6,
        }), // 7
        Recoverable::Present(ConstantPoolEntry::Utf8("A\u{1}B\u{2}".to_string())), // 8
        Recoverable::Present(ConstantPoolEntry::String { string_index: 8 }), // 9
        Recoverable::Present(ConstantPoolEntry::Integer(42)), // 10
        Recoverable::Present(ConstantPoolEntry::Utf8("run".to_string())), // 11
        Recoverable::Present(ConstantPoolEntry::Utf8(
            "(Ljava/lang/String;)Ljava/lang/String;".to_string(),
        )), // 12
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 11,
            descriptor_index: 12,
        }), // 13
        Recoverable::Present(ConstantPoolEntry::InvokeDynamic {
            bootstrap_method_attr_index: 0,
            name_and_type_index: 13,
        }), // 14
        Recoverable::Present(ConstantPoolEntry::Utf8("S".to_string())), // 15
        Recoverable::Present(ConstantPoolEntry::String { string_index: 15 }), // 16
    ];
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 2,
            kind: InstructionKind::Ldc(16),
        },
        Instruction {
            offset: 3,
            length: 5,
            kind: InstructionKind::Invoke {
                opcode: 0xba,
                cp_index: 14,
            },
        },
        Instruction {
            offset: 8,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Reference),
        },
    ];
    let code = test_code(instructions);
    let bootstrap = vec![crate::classfile::BootstrapMethodInfo {
        method_handle_index: 7,
        arguments: vec![9, 10],
    }];
    let method = lower_method_to_ast(
        &pool,
        "run",
        "()Ljava/lang/String;",
        None,
        &code,
        "Test",
        0x0008,
        &bootstrap,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    assert_eq!(method.statements.len(), 1);
    match &method.statements[0] {
        Statement::Return(Some(expr)) => {
            // "A" + "S" + "B" + 42 — recipe interleaves dynamics (\1) and constants (\2).
            // (Nested `+` renders left-associative with parens.)
            let rendered = crate::ast::render_expression_pub(expr);
            assert_eq!(rendered, "((\"A\" + \"S\") + \"B\") + 42");
        }
        other => panic!("expected Return with concat, got {other:?}"),
    }
}

#[test]
fn spills_fresh_array_store_into_temp() {
    let pool = vec![Recoverable::Missing];
    let instructions = vec![
        Instruction {
            offset: 0,
            length: 1,
            kind: InstructionKind::Iconst(1),
        },
        Instruction {
            offset: 1,
            length: 1,
            kind: InstructionKind::NewArray(10),
        },
        Instruction {
            offset: 2,
            length: 1,
            kind: InstructionKind::Iconst(0),
        },
        Instruction {
            offset: 3,
            length: 1,
            kind: InstructionKind::Iconst(5),
        },
        Instruction {
            offset: 4,
            length: 1,
            kind: InstructionKind::ArrayStore(crate::bytecode::LoadStoreType::Int),
        },
        Instruction {
            offset: 5,
            length: 1,
            kind: InstructionKind::Return(crate::bytecode::ReturnType::Void),
        },
    ];
    let code = test_code(instructions);
    let method = lower_method_to_ast(
        &pool,
        "test",
        "()V",
        None,
        &code,
        "Test",
        0x0008,
        &[],
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
    );
    assert!(method.statements.len() >= 2);
    match &method.statements[0] {
        Statement::VarDecl {
            target,
            value: Some(Expression::NewArray { .. }),
            ..
        } => {
            assert_eq!(target, "arr_tmp0");
        }
        other => panic!("expected fresh array temp, got {other:?}"),
    }
    match &method.statements[1] {
        Statement::Assign { target, .. } => {
            assert_eq!(target, "arr_tmp0[0]");
        }
        other => panic!("expected element store, got {other:?}"),
    }
}

#[test]
fn synchronized_exit_inside_try_body_is_claimed() {
    // Optimized `synchronized (o) { try { .. } ... }` shapes bury the
    // normal-path release inside the try instead of leaving it as a
    // sibling: the outer enter must claim it across the level.
    let lock = Expression::Local("o".to_string());
    let mut stmts = vec![
        Statement::Monitor {
            enter: true,
            lock: Box::new(lock.clone()),
        },
        Statement::TryCatch {
            try_body: vec![
                Statement::Expression(Expression::ConstInt(1)),
                Statement::Monitor {
                    enter: false,
                    lock: Box::new(lock.clone()),
                },
            ],
            catch_type: "Exception".to_string(),
            catch_var: "e".to_string(),
            catch_body: vec![],
            resources: vec![],
            finally_body: None,
        },
    ];
    fold_synchronized_recursive(&mut stmts);
    assert_eq!(
        stmts,
        vec![Statement::Synchronized {
            lock: Box::new(lock),
            body: vec![Statement::TryCatch {
                try_body: vec![Statement::Expression(Expression::ConstInt(1))],
                catch_type: "Exception".to_string(),
                catch_var: "e".to_string(),
                catch_body: vec![],
                resources: vec![],
                finally_body: None,
            }],
        }],
    );
}

#[test]
fn synchronized_markers_fold_and_strays_drop() {
    let lock = || Expression::Local("obj".to_string());
    let enter = || Statement::Monitor {
        enter: true,
        lock: Box::new(lock()),
    };
    let exit = || Statement::Monitor {
        enter: false,
        lock: Box::new(lock()),
    };
    // Stray exceptional-path exit first, matched pair, unmatched enter.
    let mut stmts = vec![
        exit(),
        enter(),
        Statement::Assign {
            target: "x".to_string(),
            value: Expression::ConstInt(1),
        },
        exit(),
        enter(),
        Statement::Assign {
            target: "y".to_string(),
            value: Expression::ConstInt(2),
        },
    ];
    fold_synchronized_recursive(&mut stmts);
    assert_eq!(
        stmts,
        vec![
            Statement::Synchronized {
                lock: Box::new(lock()),
                body: vec![Statement::Assign {
                    target: "x".to_string(),
                    value: Expression::ConstInt(1),
                }],
            },
            Statement::Assign {
                target: "y".to_string(),
                value: Expression::ConstInt(2),
            },
        ],
    );
}

#[test]
fn acmp_conditions_build_reference_comparisons() {
    // if_acmpeq/if_acmpne must not degrade to /* cond */: enum and
    // reference comparisons (the bulk of gson's unknown conditions).
    let mut stack = vec![
        StackValue::Expr(Expression::Local("a".to_string())),
        StackValue::Expr(Expression::Local("b".to_string())),
    ];
    assert_eq!(
        make_if_cond(0xa5, &mut stack),
        Expression::Binary {
            left: Box::new(Expression::Local("a".to_string())),
            op: BinaryOp::Eq,
            right: Box::new(Expression::Local("b".to_string())),
        }
    );
    let mut stack = vec![
        StackValue::Expr(Expression::Local("a".to_string())),
        StackValue::Expr(Expression::Local("b".to_string())),
    ];
    assert_eq!(
        make_if_cond(0xa6, &mut stack),
        Expression::Binary {
            left: Box::new(Expression::Local("a".to_string())),
            op: BinaryOp::Ne,
            right: Box::new(Expression::Local("b".to_string())),
        }
    );
}

#[test]
fn boolean_returns_coerce_int_literals_in_boolean_methods() {
    // Protector-stubbed bodies (`iconst_0; ireturn` in ()Z) must render
    // as false/true, including inside ternary arms. Other return types
    // are untouched.
    assert!(method_returns_boolean("()Z"));
    assert!(!method_returns_boolean("()V"));
    assert!(!method_returns_boolean("(I)I"));
    assert!(!method_returns_boolean("garbage"));

    let mut stmts = vec![
        Statement::Return(Some(Expression::ConstInt(0))),
        Statement::If {
            condition: Expression::Local("c".to_string()),
            then_body: vec![Statement::Return(Some(Expression::ConstInt(1)))],
            else_body: Some(vec![Statement::Return(Some(Expression::ConstInt(0)))]),
        },
    ];
    // Pre-fold to the ternary shape the pipeline would produce, then coerce.
    reconstruct_ternaries_recursive(&mut stmts);
    coerce_boolean_returns(&mut stmts);
    assert_eq!(
        stmts,
        vec![
            Statement::Return(Some(Expression::Unknown("false".to_string()))),
            Statement::Return(Some(Expression::Ternary {
                condition: Box::new(Expression::Local("c".to_string())),
                then_expr: Box::new(Expression::Unknown("true".to_string())),
                else_expr: Box::new(Expression::Unknown("false".to_string())),
            })),
        ],
    );

    // Only 0/1 map: other literals survive even in boolean methods
    // (invalid input stays visible instead of being mis-rewritten).
    let mut stmts = vec![Statement::Return(Some(Expression::ConstInt(2)))];
    coerce_boolean_returns(&mut stmts);
    assert_eq!(
        stmts,
        vec![Statement::Return(Some(Expression::ConstInt(2)))]
    );
}

#[test]
fn null_guarded_close_folds_into_twr_header() {
    // javac null-guarded close shape: guarded close in the handler +
    // guarded sibling close must fold into `try (res) { .. }`.
    let close = || {
        Statement::Expression(Expression::Invoke {
            ret: None,
            target: "out.close".to_string(),
            args: vec![],
        })
    };
    let mut stmts = vec![
        Statement::VarDecl {
            target: "out".to_string(),
            var_type: None,
            value: Some(Expression::Local("fresh".to_string())),
        },
        Statement::TryCatch {
            try_body: vec![Statement::Assign {
                target: "v".to_string(),
                value: Expression::ConstInt(1),
            }],
            catch_type: "Throwable".to_string(),
            catch_var: "e".to_string(),
            catch_body: vec![
                Statement::If {
                    condition: Expression::Binary {
                        left: Box::new(Expression::Local("out".to_string())),
                        op: BinaryOp::Eq,
                        right: Box::new(Expression::ConstNull),
                    },
                    then_body: vec![Statement::Expression(Expression::Invoke {
                        ret: None,
                        target: "prim.addSuppressed".to_string(),
                        args: vec![Expression::Local("ce".to_string())],
                    })],
                    else_body: Some(vec![close()]),
                },
                Statement::Expression(Expression::Unknown("throw prim".to_string())),
            ],
            resources: vec![],
            finally_body: None,
        },
        Statement::If {
            condition: Expression::Binary {
                left: Box::new(Expression::Local("out".to_string())),
                op: BinaryOp::Ne,
                right: Box::new(Expression::ConstNull),
            },
            then_body: vec![close()],
            else_body: None,
        },
        Statement::Return(Some(Expression::Local("v".to_string()))),
    ];
    fold_try_with_resources(&mut stmts);
    assert_eq!(stmts.len(), 1, "leftover statements: {stmts:?}");
    match &stmts[0] {
        Statement::TryCatch {
            try_body,
            catch_body,
            resources,
            ..
        } => {
            assert!(catch_body.is_empty(), "handler not cleared");
            assert_eq!(resources.len(), 1, "resource not hoisted");
            assert!(
                try_body.iter().any(|s| matches!(s, Statement::Return(_))),
                "trailing return not moved in: {try_body:?}"
            );
        }
        other => panic!("expected TryCatch, got {other:?}"),
    }
}

#[test]
fn structured_handler_close_folds_into_twr_header() {
    // Restructured-handler shape (copyToFile family): no TryCatch node,
    // just decl + body + the doubled null-guard with suppression.
    let close = || {
        Statement::Expression(Expression::Invoke {
            ret: None,
            target: "out.close".to_string(),
            args: vec![],
        })
    };
    let null_check = || Expression::Binary {
        left: Box::new(Expression::Local("out".to_string())),
        op: BinaryOp::Eq,
        right: Box::new(Expression::ConstNull),
    };
    let mut stmts = vec![
        Statement::Assign {
            target: "out".to_string(),
            value: Expression::Local("fresh".to_string()),
        },
        Statement::Expression(Expression::Invoke {
            ret: None,
            target: "IOUtils.copy".to_string(),
            args: vec![],
        }),
        Statement::If {
            condition: null_check(),
            then_body: vec![
                Statement::If {
                    condition: null_check(),
                    then_body: vec![Statement::Expression(Expression::Invoke {
                        ret: None,
                        target: "prim.addSuppressed".to_string(),
                        args: vec![Expression::Local("ce".to_string())],
                    })],
                    else_body: Some(vec![close()]),
                },
                Statement::Expression(Expression::Unknown("throw prim".to_string())),
            ],
            else_body: Some(vec![close()]),
        },
    ];
    fold_try_with_resources(&mut stmts);
    assert_eq!(stmts.len(), 1, "leftover statements: {stmts:?}");
    match &stmts[0] {
        Statement::TryCatch {
            try_body,
            catch_body,
            resources,
            ..
        } => {
            assert!(catch_body.is_empty(), "handler not cleared");
            assert_eq!(resources.len(), 1, "resource not hoisted");
            assert_eq!(try_body.len(), 1, "body wrong: {try_body:?}");
        }
        other => panic!("expected TryCatch, got {other:?}"),
    }
}

#[test]
fn redundant_checkcasts_elide_safely() {
    // Pool: class com/foo/Util with one method getFile()Lcom/foo/File;.
    let pool: Vec<Recoverable<ConstantPoolEntry>> = vec![
        Recoverable::Missing,
        Recoverable::Present(ConstantPoolEntry::Utf8("com/foo/Util".to_string())),
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 1 }),
        Recoverable::Present(ConstantPoolEntry::Utf8("com/foo/File".to_string())),
        Recoverable::Present(ConstantPoolEntry::Class { name_index: 3 }),
        Recoverable::Present(ConstantPoolEntry::Utf8("getFile".to_string())),
        Recoverable::Present(ConstantPoolEntry::Utf8("()Lcom/foo/File;".to_string())),
        Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index: 5,
            descriptor_index: 6,
        }),
        Recoverable::Present(ConstantPoolEntry::MethodRef {
            class_index: 2,
            name_and_type_index: 7,
        }),
    ];
    let call = Expression::Invoke {
        ret: None,
        target: "Util.getFile".to_string(),
        args: vec![],
    };
    // Matching concrete return elides.
    assert_eq!(
        elide_redundant_cast(&pool, &call, "com/foo/File"),
        Some(call.clone())
    );
    // Non-matching target is kept.
    assert_eq!(elide_redundant_cast(&pool, &call, "com/foo/Other"), None);
    // Stacked identical casts collapse one level per checkcast.
    let stacked = Expression::Cast {
        target_type: "File".to_string(),
        expr: Box::new(call.clone()),
    };
    assert_eq!(
        elide_redundant_cast(&pool, &stacked, "com/foo/File"),
        Some(call.clone())
    );
    // `new` needs no cast to its own type.
    let fresh = Expression::New {
        class: "com.foo.Widget".to_string(),
        args: vec![],
    };
    assert_eq!(
        elide_redundant_cast(&pool, &fresh, "com/foo/Widget"),
        Some(fresh.clone())
    );
    // ...but keeps casts to anything else.
    assert_eq!(elide_redundant_cast(&pool, &fresh, "com/foo/Gadget"), None);
    // Locals are never provable here: kept.
    let local = Expression::Local("x".to_string());
    assert_eq!(elide_redundant_cast(&pool, &local, "com/foo/File"), None);
}

#[test]
fn try_wrap_self_covering_range_terminates() {
    // Corrupt table: handler_pc < start_pc with overlapping spans.
    // Without cycle protection the identical (start, end, handler)
    // triple re-matches forever and overflows the stack.
    let stmts: Vec<(usize, Statement)> = (0..30)
        .map(|o| (o, Statement::Expression(Expression::ConstInt(o as i32))))
        .collect();
    let table = vec![crate::classfile::ExceptionEntry {
        start_pc: 10,
        end_pc: 20,
        handler_pc: 5,
        catch_type: 0,
    }];
    let pool: Vec<Recoverable<ConstantPoolEntry>> = vec![Recoverable::Missing];
    let out = wrap_try_catch(stmts, &table, &pool, &mut Default::default());
    assert!(!out.is_empty());
}

#[test]
fn removes_dead_constant_branches() {
    let mut stmts = vec![
        Statement::If {
            condition: Expression::ConstInt(0),
            then_body: vec![Statement::Return(Some(Expression::ConstInt(1)))],
            else_body: Some(vec![Statement::Return(Some(Expression::ConstInt(2)))]),
        },
        Statement::While {
            condition: Expression::ConstInt(0),
            body: vec![Statement::Expression(Expression::ConstInt(3))],
        },
    ];
    remove_dead_branches(&mut stmts);
    assert_eq!(stmts.len(), 1);
    assert_eq!(stmts[0], Statement::Return(Some(Expression::ConstInt(2))));
}
