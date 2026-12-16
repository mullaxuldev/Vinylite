use super::*;

pub(crate) fn cp_utf8(pool: &Pool, index: u16) -> String {
    match pool.get(index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::Utf8(s))) => s.clone(),
        _ => format!("#{index}"),
    }
}

pub(crate) fn cp_class_name(pool: &Pool, index: u16) -> String {
    match pool.get(index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::Class { name_index })) => {
            let raw = cp_utf8(pool, *name_index);
            if raw.starts_with("[L") && raw.ends_with(';') {
                let inner = &raw[2..raw.len() - 1];
                return format!("{}[]", inner.replace('/', "."));
            }
            if raw.starts_with('[') {
                return raw.replace('/', ".");
            }
            raw.replace('/', ".")
        }
        _ => format!("Class#{index}"),
    }
}

pub(crate) fn cp_name_and_type(pool: &Pool, index: u16) -> (String, String) {
    match pool.get(index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::NameAndType {
            name_index,
            descriptor_index,
        })) => (cp_utf8(pool, *name_index), cp_utf8(pool, *descriptor_index)),
        _ => (format!("nat#{index}"), String::new()),
    }
}

pub(crate) fn cp_field_ref(pool: &Pool, index: u16) -> (String, String, String) {
    match pool.get(index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::FieldRef {
            class_index,
            name_and_type_index,
        })) => {
            let class = cp_class_name(pool, *class_index);
            let (name, desc) = cp_name_and_type(pool, *name_and_type_index);
            (class, name, desc)
        }
        _ => (String::new(), format!("field#{index}"), String::new()),
    }
}

pub(crate) fn cp_method_ref(pool: &Pool, index: u16) -> (String, String, String) {
    match pool.get(index as usize) {
        Some(Recoverable::Present(
            ConstantPoolEntry::MethodRef {
                class_index,
                name_and_type_index,
            }
            | ConstantPoolEntry::InterfaceMethodRef {
                class_index,
                name_and_type_index,
            },
        )) => {
            let class = cp_class_name(pool, *class_index);
            let (name, desc) = cp_name_and_type(pool, *name_and_type_index);
            (class, name, desc)
        }
        Some(Recoverable::Present(ConstantPoolEntry::InvokeDynamic {
            bootstrap_method_attr_index: _,
            name_and_type_index,
        })) => {
            let (name, desc) = cp_name_and_type(pool, *name_and_type_index);
            // For invokedynamic, the class is usually implicit or handled by the bootstrap method.
            // We'll just return the name and descriptor.
            (String::new(), name, desc)
        }
        _ => (String::new(), format!("method#{index}"), String::new()),
    }
}

pub(crate) fn cp_ldc(pool: &Pool, index: u16) -> Expression {
    match pool.get(index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::Integer(v))) => Expression::ConstInt(*v),
        Some(Recoverable::Present(ConstantPoolEntry::Float(v))) => {
            Expression::ConstFloat(f32::from_bits(*v))
        }
        Some(Recoverable::Present(ConstantPoolEntry::Long(v))) => Expression::ConstLong(*v),
        Some(Recoverable::Present(ConstantPoolEntry::Double(v))) => {
            Expression::ConstDouble(f64::from_bits(*v))
        }
        Some(Recoverable::Present(ConstantPoolEntry::String { string_index })) => {
            Expression::ConstString(cp_utf8(pool, *string_index))
        }
        Some(Recoverable::Present(ConstantPoolEntry::Class { name_index })) => {
            let raw = cp_utf8(pool, *name_index);
            let display = if raw.starts_with('[') {
                decode_type_descriptor(&raw)
            } else {
                raw.replace('/', ".")
            };
            Expression::Unknown(format!("{display}.class"))
        }
        _ => Expression::Unknown(format!("ldc#{index}")),
    }
}

pub(crate) fn short_name(full: &str) -> String {
    full.rsplit('.').next().unwrap_or(full).to_string()
}

/// Return type of a method descriptor as a dotted display name
/// (`java.lang.String`, `int[]`), or None for void.
pub(crate) fn descriptor_ret(desc: &str) -> Option<String> {
    let (_, ret) = parse_descriptor(desc);
    if ret.is_empty() || ret == "void" {
        None
    } else {
        Some(ret)
    }
}

/// Split a JVM type descriptor into (base display name, array dimensions):
/// `[[F` → (`float`, 2), `[Ljava/lang/String;` → (`String`, 1),
/// `com/foo/Bar` → (`Bar`, 0). Handles already-dotted names too.
pub(crate) fn split_array_descriptor(raw: &str) -> (String, usize) {
    let raw = raw.trim();
    let dims = raw.bytes().take_while(|&b| b == b'[').count();
    let base = &raw[dims.min(raw.len())..];
    let base_name = match base {
        "B" => "byte".to_string(),
        "C" => "char".to_string(),
        "D" => "double".to_string(),
        "F" => "float".to_string(),
        "I" => "int".to_string(),
        "J" => "long".to_string(),
        "S" => "short".to_string(),
        "Z" => "boolean".to_string(),
        "V" => "void".to_string(),
        _ => {
            let named = base
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .unwrap_or(base);
            short_name(&named.replace('/', "."))
        }
    };
    (base_name, dims)
}

/// Full display type for a (possibly array) descriptor: `[[F` → `float[][]`.
pub(crate) fn decode_type_descriptor(raw: &str) -> String {
    let (base, dims) = split_array_descriptor(raw);
    format!("{base}{}", "[]".repeat(dims))
}

/// Raw class constant text (no package shortening), for array descriptors.
pub(crate) fn cp_raw_class(pool: &Pool, index: u16) -> String {
    match pool.get(index as usize) {
        Some(Recoverable::Present(ConstantPoolEntry::Class { name_index })) => {
            cp_utf8(pool, *name_index)
        }
        _ => format!("Class#{index}"),
    }
}

// â”€â”€â”€ Stack simulation â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
