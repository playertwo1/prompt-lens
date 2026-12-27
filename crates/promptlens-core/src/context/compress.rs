//! Compressão estrutural de código-fonte via Tree-sitter AST.
//!
//! Extrai imports, declarações de módulo/pacote, tipos, structs, traits,
//! classes, interfaces, enums e assinaturas de funções/métodos, substituindo
//! corpos de implementação por um marcador compacto de elisão.

use tree_sitter::{Language, Node, Parser};

const ELIDED_BLOCK: &str = "{ /* ... */ }";
const ELIDED_PY_BODY: &str = "...";
const MAX_VERBATIM_CONST_CHARS: usize = 200;

/// Linguagens de código-fonte suportadas para compressão AST.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceLang {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Java,
    C,
    Cpp,
}

impl SourceLang {
    /// Detecta a linguagem pela extensão do caminho relativo (case-insensitive).
    pub fn from_path(path: &str) -> Option<Self> {
        let ext = path
            .rsplit('.')
            .next()
            .filter(|_| path.contains('.'))
            .map(str::to_ascii_lowercase)?;
        match ext.as_str() {
            "rs" => Some(Self::Rust),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "js" | "mjs" | "cjs" | "jsx" => Some(Self::JavaScript),
            "py" | "pyi" => Some(Self::Python),
            "go" => Some(Self::Go),
            "java" => Some(Self::Java),
            "c" | "h" => Some(Self::C),
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => Some(Self::Cpp),
            _ => None,
        }
    }

    fn language(self) -> Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
            Self::Java => tree_sitter_java::LANGUAGE.into(),
            Self::C => tree_sitter_c::LANGUAGE.into(),
            Self::Cpp => tree_sitter_cpp::LANGUAGE.into(),
        }
    }
}

/// Comprime o código-fonte completo em sua estrutura de declarações e assinaturas.
///
/// Retorna `None` quando a extensão não é suportada, o código está vazio, o parser
/// reporta erros de sintaxe ou nenhuma assinatura/declaração válida é extraída.
pub fn compress_full(path: &str, source: &str) -> Option<String> {
    let lang = SourceLang::from_path(path)?;
    if source.trim().is_empty() {
        return None;
    }

    let mut parser = Parser::new();
    parser.set_language(&lang.language()).ok()?;
    let tree = parser.parse(source, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }

    let sections = match lang {
        SourceLang::Rust => extract_rust_list(source, root),
        SourceLang::TypeScript | SourceLang::Tsx | SourceLang::JavaScript => {
            extract_js_ts_list(source, root)
        }
        SourceLang::Python => extract_python_list(source, root),
        SourceLang::Go => extract_go_list(source, root),
        SourceLang::Java => extract_java_list(source, root),
        SourceLang::C | SourceLang::Cpp => extract_c_cpp_list(source, root),
    };

    if sections.is_empty() {
        return None;
    }

    let out = sections.join("\n");
    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Limita o texto comprimido a `max_chars` respeitando fronteiras de linha.
pub fn clip_compressed(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out = Vec::new();
    let mut used = 0usize;
    let budget = max_chars.saturating_sub(2); // reserva "\n…"
    for line in text.lines() {
        let line_chars = line.chars().count();
        let extra = if out.is_empty() { 0 } else { 1 };
        if used + extra + line_chars > budget {
            if out.is_empty() {
                out.push(line.chars().take(budget).collect());
            }
            out.push("…".to_string());
            break;
        }
        used += extra + line_chars;
        out.push(line.to_string());
    }
    out.join("\n")
}

/// Comprime `source` via Tree-sitter AST e limita a saída a `max_chars`.
pub fn compress_source(path: &str, source: &str, max_chars: usize) -> Option<String> {
    compress_full(path, source).map(|full| clip_compressed(&full, max_chars))
}

fn node_text<'a>(source: &'a str, node: Node<'_>) -> &'a str {
    source.get(node.start_byte()..node.end_byte()).unwrap_or("")
}

fn slice_before<'a>(source: &'a str, outer: Node<'_>, inner: Node<'_>) -> &'a str {
    let start = outer.start_byte();
    let end = inner.start_byte();
    if start <= end {
        source.get(start..end).unwrap_or("").trim_end()
    } else {
        ""
    }
}

fn find_child_by_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).find(|c| c.kind() == kind)
}

fn elide_brace_body(source: &str, node: Node<'_>, body_kind: &str) -> String {
    let body = node
        .child_by_field_name("body")
        .filter(|b| b.kind() == body_kind)
        .or_else(|| find_child_by_kind(node, body_kind));
    match body {
        Some(b) => {
            let sig = slice_before(source, node, b);
            format!("{sig} {ELIDED_BLOCK}")
        }
        None => node_text(source, node).trim().to_string(),
    }
}

fn indent_items(items: &[String], indent: &str) -> String {
    let mut lines = Vec::new();
    for item in items {
        for line in item.lines() {
            if line.is_empty() {
                lines.push(String::new());
            } else {
                lines.push(format!("{indent}{line}"));
            }
        }
    }
    lines.join("\n")
}

fn wrap_braced_container(header: &str, members: &[String], trailing_semi: bool) -> String {
    let close = if trailing_semi { "};" } else { "}" };
    if members.is_empty() {
        format!("{header} {{{close}")
            .replace("{{};", "{};")
            .replace("{{}", "{}")
    } else {
        let inner = indent_items(members, "    ");
        format!("{header} {{\n{inner}\n{close}")
    }
}

// ---------------------------------------------------------------------------
// Rust
// ---------------------------------------------------------------------------

fn extract_rust_list(source: &str, container: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut pending_attrs: Vec<String> = Vec::new();
    let mut cursor = container.walk();

    for child in container.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        if child.kind() == "attribute_item" {
            pending_attrs.push(node_text(source, child).trim().to_string());
            continue;
        }
        if let Some(compressed) = compress_rust_item(source, child) {
            if !pending_attrs.is_empty() {
                let mut combined = pending_attrs.join("\n");
                combined.push('\n');
                combined.push_str(&compressed);
                out.push(combined);
                pending_attrs.clear();
            } else {
                out.push(compressed);
            }
        } else {
            pending_attrs.clear();
        }
    }

    out
}

fn compress_rust_item(source: &str, node: Node<'_>) -> Option<String> {
    match node.kind() {
        "inner_attribute_item"
        | "use_declaration"
        | "extern_crate_declaration"
        | "type_item"
        | "struct_item"
        | "enum_item"
        | "union_item"
        | "const_item"
        | "static_item"
        | "function_signature_item"
        | "associated_type" => Some(node_text(source, node).trim().to_string()),
        "function_item" => Some(elide_brace_body(source, node, "block")),
        "macro_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(source, n))
                .unwrap_or("");
            if name.is_empty() {
                None
            } else {
                Some(format!("macro_rules! {name} {ELIDED_BLOCK}"))
            }
        }
        "mod_item" => match node.child_by_field_name("body") {
            Some(body) if body.kind() == "declaration_list" => {
                let header = slice_before(source, node, body);
                let members = extract_rust_list(source, body);
                Some(wrap_braced_container(header, &members, false))
            }
            _ => Some(node_text(source, node).trim().to_string()),
        },
        "trait_item" | "impl_item" | "foreign_mod_item" => {
            let body = node
                .child_by_field_name("body")
                .or_else(|| find_child_by_kind(node, "declaration_list"))?;
            let header = slice_before(source, node, body);
            let members = extract_rust_list(source, body);
            Some(wrap_braced_container(header, &members, false))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// TypeScript / TSX / JavaScript
// ---------------------------------------------------------------------------

fn extract_js_ts_list(source: &str, container: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        if let Some(item) = compress_js_ts_item(source, child) {
            out.push(item);
        }
    }
    out
}

fn compress_js_ts_item(source: &str, node: Node<'_>) -> Option<String> {
    match node.kind() {
        "import_statement"
        | "type_alias_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "function_signature"
        | "abstract_method_signature"
        | "ambient_declaration" => Some(node_text(source, node).trim().to_string()),
        "function_declaration" | "generator_function_declaration" => {
            Some(elide_brace_body(source, node, "statement_block"))
        }
        "class_declaration" | "abstract_class_declaration" => {
            let body = node
                .child_by_field_name("body")
                .or_else(|| find_child_by_kind(node, "class_body"))?;
            let header = slice_before(source, node, body);
            let members = extract_js_ts_class_members(source, body);
            Some(wrap_braced_container(header, &members, false))
        }
        "module" | "internal_module" => {
            let body = node
                .child_by_field_name("body")
                .or_else(|| find_child_by_kind(node, "statement_block"))?;
            let header = slice_before(source, node, body);
            let members = extract_js_ts_list(source, body);
            Some(wrap_braced_container(header, &members, false))
        }
        "lexical_declaration" | "variable_declaration" => compress_js_ts_var_decl(source, node),
        "export_statement" => compress_js_ts_export(source, node),
        _ => None,
    }
}

fn compress_js_ts_export(source: &str, node: Node<'_>) -> Option<String> {
    if let Some(decl) = node.child_by_field_name("declaration") {
        let compressed = compress_js_ts_item(source, decl)?;
        let prefix = slice_before(source, node, decl);
        return if prefix.is_empty() {
            Some(compressed)
        } else {
            Some(format!("{prefix} {compressed}"))
        };
    }

    if let Some(val) = node.child_by_field_name("value") {
        let prefix = slice_before(source, node, val);
        if matches!(
            val.kind(),
            "arrow_function" | "function_expression" | "generator_function"
        ) {
            let compressed = compress_js_ts_fn_expr(source, val);
            return Some(format!("{prefix} {compressed}"));
        }
        if matches!(val.kind(), "class" | "abstract_class")
            && let Some(body) = val
                .child_by_field_name("body")
                .or_else(|| find_child_by_kind(val, "class_body"))
        {
            let header = slice_before(source, val, body);
            let members = extract_js_ts_class_members(source, body);
            let cls = wrap_braced_container(header, &members, false);
            return Some(format!("{prefix} {cls}"));
        }
    }

    let text = node_text(source, node).trim();
    if text.chars().count() <= MAX_VERBATIM_CONST_CHARS {
        Some(text.to_string())
    } else {
        None
    }
}

fn compress_js_ts_fn_expr(source: &str, fn_node: Node<'_>) -> String {
    if let Some(body) = fn_node.child_by_field_name("body") {
        if body.kind() == "statement_block" {
            let sig = slice_before(source, fn_node, body);
            return format!("{sig} {ELIDED_BLOCK}");
        }
        let full = node_text(source, fn_node).trim();
        if full.chars().count() <= MAX_VERBATIM_CONST_CHARS {
            return full.to_string();
        }
        let sig = slice_before(source, fn_node, body);
        return format!("{sig} /* ... */");
    }
    node_text(source, fn_node).trim().to_string()
}

fn compress_js_ts_var_decl(source: &str, node: Node<'_>) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "variable_declarator"
            && let Some(value) = child.child_by_field_name("value")
            && matches!(
                value.kind(),
                "arrow_function" | "function_expression" | "generator_function"
            )
        {
            let prefix = slice_before(source, node, value);
            let compressed = compress_js_ts_fn_expr(source, value);
            return Some(format!("{prefix} {compressed};"));
        }
    }
    let text = node_text(source, node).trim();
    if text.chars().count() <= MAX_VERBATIM_CONST_CHARS {
        Some(text.to_string())
    } else {
        None
    }
}

fn extract_js_ts_class_members(source: &str, class_body: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = class_body.walk();
    for child in class_body.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        match child.kind() {
            "public_field_definition"
            | "field_definition"
            | "property_signature"
            | "abstract_method_signature"
            | "method_signature"
            | "index_signature" => {
                out.push(node_text(source, child).trim().to_string());
            }
            "method_definition" => {
                out.push(elide_brace_body(source, child, "statement_block"));
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Python
// ---------------------------------------------------------------------------

fn extract_python_list(source: &str, container: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        if let Some(item) = compress_python_item(source, child) {
            out.push(item);
        }
    }
    out
}

fn compress_python_item(source: &str, node: Node<'_>) -> Option<String> {
    match node.kind() {
        "import_statement"
        | "import_from_statement"
        | "future_import_statement"
        | "type_alias_statement" => Some(node_text(source, node).trim().to_string()),
        "decorated_definition" => {
            let mut decorators = Vec::new();
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() == "decorator" {
                    decorators.push(node_text(source, child).trim().to_string());
                }
            }
            let def = node.child_by_field_name("definition")?;
            let compressed = compress_python_item(source, def)?;
            if decorators.is_empty() {
                Some(compressed)
            } else {
                Some(format!("{}\n{compressed}", decorators.join("\n")))
            }
        }
        "function_definition" => {
            let body = node
                .child_by_field_name("body")
                .or_else(|| find_child_by_kind(node, "block"))?;
            let header = slice_before(source, node, body);
            Some(format!("{header} {ELIDED_PY_BODY}"))
        }
        "class_definition" => {
            let body = node
                .child_by_field_name("body")
                .or_else(|| find_child_by_kind(node, "block"))?;
            let header = slice_before(source, node, body);
            let members = extract_python_class_members(source, body);
            if members.is_empty() {
                Some(format!("{header} {ELIDED_PY_BODY}"))
            } else {
                let inner = indent_items(&members, "    ");
                Some(format!("{header}\n{inner}"))
            }
        }
        "expression_statement" => {
            let child = node.named_child(0)?;
            if child.kind() == "assignment"
                && (child.child_by_field_name("type").is_some()
                    || node_text(source, node).trim().chars().count() <= MAX_VERBATIM_CONST_CHARS)
            {
                let text = node_text(source, node).trim();
                if text.chars().count() <= MAX_VERBATIM_CONST_CHARS && !text.contains('\n') {
                    return Some(text.to_string());
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_python_class_members(source: &str, block: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = block.walk();
    for child in block.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        match child.kind() {
            "function_definition" | "decorated_definition" | "class_definition" => {
                if let Some(item) = compress_python_item(source, child) {
                    out.push(item);
                }
            }
            "expression_statement" => {
                if let Some(inner) = child.named_child(0)
                    && inner.kind() == "assignment"
                {
                    let text = node_text(source, child).trim();
                    if text.chars().count() <= MAX_VERBATIM_CONST_CHARS && !text.contains('\n') {
                        out.push(text.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Go
// ---------------------------------------------------------------------------

fn extract_go_list(source: &str, container: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        match child.kind() {
            "package_clause" | "import_declaration" | "type_declaration" => {
                out.push(node_text(source, child).trim().to_string());
            }
            "const_declaration" | "var_declaration" => {
                let text = node_text(source, child).trim();
                if text.chars().count() <= MAX_VERBATIM_CONST_CHARS * 2 {
                    out.push(text.to_string());
                }
            }
            "function_declaration" | "method_declaration" => {
                out.push(elide_brace_body(source, child, "block"));
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Java
// ---------------------------------------------------------------------------

fn extract_java_list(source: &str, container: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        if let Some(item) = compress_java_item(source, child) {
            out.push(item);
        }
    }
    out
}

fn compress_java_item(source: &str, node: Node<'_>) -> Option<String> {
    match node.kind() {
        "package_declaration" | "import_declaration" => {
            Some(node_text(source, node).trim().to_string())
        }
        "class_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "record_declaration"
        | "annotation_type_declaration" => {
            let body = node.child_by_field_name("body")?;
            let header = slice_before(source, node, body);
            let members = extract_java_members(source, body);
            Some(wrap_braced_container(header, &members, false))
        }
        _ => None,
    }
}

fn extract_java_members(source: &str, body: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        match child.kind() {
            "field_declaration"
            | "constant_declaration"
            | "enum_constant"
            | "annotation_type_element_declaration" => {
                out.push(node_text(source, child).trim().to_string());
            }
            "method_declaration" => {
                out.push(elide_brace_body(source, child, "block"));
            }
            "constructor_declaration" | "compact_constructor_declaration" => {
                out.push(elide_brace_body(source, child, "constructor_body"));
            }
            "enum_body_declarations" => {
                out.extend(extract_java_members(source, child));
            }
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration" => {
                if let Some(nested) = compress_java_item(source, child) {
                    out.push(nested);
                }
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------
// C / C++
// ---------------------------------------------------------------------------

fn extract_c_cpp_list(source: &str, container: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = container.walk();
    for child in container.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        if let Some(item) = compress_c_cpp_item(source, child) {
            out.push(item);
        }
    }
    out
}

fn compress_c_cpp_item(source: &str, node: Node<'_>) -> Option<String> {
    match node.kind() {
        "preproc_include" | "using_declaration" | "alias_declaration" | "type_definition" => {
            Some(node_text(source, node).trim().to_string())
        }
        "preproc_def" | "preproc_function_def" => {
            let text = node_text(source, node).trim();
            if text.chars().count() <= MAX_VERBATIM_CONST_CHARS && !text.contains('\n') {
                Some(text.to_string())
            } else {
                let first_line = text.lines().next().unwrap_or(text).trim_end_matches('\\');
                Some(format!("{} /* ... */", first_line.trim_end()))
            }
        }
        "preproc_ifdef" | "preproc_ifndef" | "preproc_if" => {
            let inner = extract_c_cpp_list(source, node);
            if inner.is_empty() {
                None
            } else {
                Some(inner.join("\n"))
            }
        }
        "declaration" => Some(node_text(source, node).trim().to_string()),
        "function_definition" => Some(elide_brace_body(source, node, "compound_statement")),
        "enum_specifier" => Some(format!(
            "{};",
            node_text(source, node).trim().trim_end_matches(';')
        )),
        "struct_specifier" | "class_specifier" | "union_specifier" => {
            compress_c_cpp_record(source, node, true)
        }
        "namespace_definition" => {
            let body = node
                .child_by_field_name("body")
                .or_else(|| find_child_by_kind(node, "declaration_list"))?;
            let header = slice_before(source, node, body);
            let members = extract_c_cpp_list(source, body);
            Some(wrap_braced_container(header, &members, false))
        }
        "linkage_specification" => {
            if let Some(body) = node.child_by_field_name("body")
                && body.kind() == "declaration_list"
            {
                let header = slice_before(source, node, body);
                let members = extract_c_cpp_list(source, body);
                return Some(wrap_braced_container(header, &members, false));
            }
            Some(node_text(source, node).trim().to_string())
        }
        "template_declaration" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if !child.is_named() || child.kind() == "template_parameter_list" {
                    continue;
                }
                if let Some(inner) = compress_c_cpp_item(source, child) {
                    let prefix = slice_before(source, node, child);
                    return Some(format!("{prefix}\n{inner}"));
                }
            }
            None
        }
        _ => None,
    }
}

fn compress_c_cpp_record(source: &str, node: Node<'_>, trailing_semi: bool) -> Option<String> {
    let body = node
        .child_by_field_name("body")
        .or_else(|| find_child_by_kind(node, "field_declaration_list"));
    let Some(body) = body else {
        let text = node_text(source, node).trim().trim_end_matches(';');
        return Some(if trailing_semi {
            format!("{text};")
        } else {
            text.to_string()
        });
    };
    let header = slice_before(source, node, body);
    let mut members = Vec::new();
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if !child.is_named() {
            continue;
        }
        match child.kind() {
            "access_specifier" | "field_declaration" | "alias_declaration" | "type_definition"
            | "using_declaration" | "friend_declaration" => {
                members.push(node_text(source, child).trim().to_string());
            }
            "function_definition" => {
                members.push(elide_brace_body(source, child, "compound_statement"));
            }
            "template_declaration"
            | "struct_specifier"
            | "class_specifier"
            | "union_specifier"
            | "enum_specifier" => {
                if let Some(nested) = compress_c_cpp_item(source, child) {
                    members.push(nested);
                }
            }
            _ => {}
        }
    }
    Some(wrap_braced_container(header, &members, trailing_semi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compresses_rust_signatures_and_elides_bodies() {
        let src = r#"
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Config {
    pub timeout_ms: u64,
}

pub trait Runner {
    fn run(&self, input: &str) -> Result<String, String>;
    fn default_mode(&self) -> u8 {
        let secret_logic = 42;
        secret_logic
    }
}

impl Runner for Config {
    fn run(&self, input: &str) -> Result<String, String> {
        let mut map = HashMap::new();
        map.insert("k", input);
        Ok(format!("{:?}", map))
    }
}

pub fn helper(a: i32, b: i32) -> i32 {
    let sum = a + b;
    sum * 2
}
"#;
        let out = compress_full("src/runner.rs", src).expect("should compress rust");
        assert!(out.contains("use std::collections::HashMap;"));
        assert!(out.contains("#[derive(Debug, Clone)]\npub struct Config"));
        assert!(out.contains("pub trait Runner"));
        assert!(out.contains("fn default_mode(&self) -> u8 { /* ... */ }"));
        assert!(out.contains("impl Runner for Config"));
        assert!(out.contains("fn run(&self, input: &str) -> Result<String, String> { /* ... */ }"));
        assert!(out.contains("pub fn helper(a: i32, b: i32) -> i32 { /* ... */ }"));
        assert!(!out.contains("secret_logic"));
        assert!(!out.contains("map.insert"));
        assert!(!out.contains("sum * 2"));
    }

    #[test]
    fn compresses_typescript_and_tsx_signatures() {
        let ts_src = r#"
import { useState } from "react";

export interface User {
    id: string;
    name: string;
}

export type UserId = string;

export class UserService {
    private baseUrl: string;

    constructor(baseUrl: string) {
        this.baseUrl = baseUrl;
    }

    async fetchUser(id: UserId): Promise<User> {
        const res = await fetch(`${this.baseUrl}/${id}`);
        return res.json();
    }
}

export const formatUser = (u: User): string => {
    const label = `${u.name} (${u.id})`;
    return label.trim();
};
"#;
        let out = compress_full("src/user.ts", ts_src).expect("should compress ts");
        assert!(out.contains(r#"import { useState } from "react";"#));
        assert!(out.contains("export interface User"));
        assert!(out.contains("export type UserId = string;"));
        assert!(out.contains("export class UserService"));
        assert!(out.contains("async fetchUser(id: UserId): Promise<User> { /* ... */ }"));
        assert!(out.contains("export const formatUser = (u: User): string => { /* ... */ };"));
        assert!(!out.contains("res.json()"));
        assert!(!out.contains("label.trim()"));

        let tsx_src = r#"
import React from "react";

export interface ButtonProps {
    label: string;
}

export function Button({ label }: ButtonProps) {
    const cls = "btn-primary";
    return <button className={cls}>{label}</button>;
}
"#;
        let tsx_out = compress_full("src/Button.tsx", tsx_src).expect("should compress tsx");
        assert!(tsx_out.contains("export interface ButtonProps"));
        assert!(tsx_out.contains("export function Button({ label }: ButtonProps) { /* ... */ }"));
        assert!(!tsx_out.contains("<button"));
    }

    #[test]
    fn compresses_javascript_python_go_java_c_and_cpp() {
        let js = r#"
import path from "node:path";
export function build(root) {
    const joined = path.join(root, "dist");
    return joined;
}
"#;
        let js_out = compress_full("scripts/build.js", js).expect("js");
        assert!(js_out.contains("export function build(root) { /* ... */ }"));
        assert!(!js_out.contains("path.join"));

        let py = r#"
from typing import List

class AuthClient:
    timeout: int = 30

    @staticmethod
    def verify(token: str) -> bool:
        parts = token.split(".")
        return len(parts) == 3

def load_users(ids: List[str]) -> dict:
    result = {}
    for item in ids:
        result[item] = True
    return result
"#;
        let py_out = compress_full("auth/client.py", py).expect("py");
        assert!(py_out.contains("from typing import List"));
        assert!(py_out.contains("class AuthClient:"));
        assert!(py_out.contains("timeout: int = 30"));
        assert!(py_out.contains("@staticmethod"));
        assert!(py_out.contains("def verify(token: str) -> bool: ..."));
        assert!(py_out.contains("def load_users(ids: List[str]) -> dict: ..."));
        assert!(!py_out.contains("token.split"));
        assert!(!py_out.contains("result[item]"));

        let go = r#"
package auth

import "fmt"

type Token struct {
    Raw string
}

func (t Token) Format() string {
    return fmt.Sprintf("tok:%s", t.Raw)
}
"#;
        let go_out = compress_full("auth/token.go", go).expect("go");
        assert!(go_out.contains("package auth"));
        assert!(go_out.contains("type Token struct"));
        assert!(go_out.contains("func (t Token) Format() string { /* ... */ }"));
        assert!(!go_out.contains("fmt.Sprintf"));

        let java = r#"
package com.example;

import java.util.List;

public class Greeter {
    private final String prefix;

    public Greeter(String prefix) {
        this.prefix = prefix;
    }

    public String greet(String name) {
        return this.prefix + " " + name;
    }
}
"#;
        let java_out = compress_full("Greeter.java", java).expect("java");
        assert!(java_out.contains("package com.example;"));
        assert!(java_out.contains("public class Greeter"));
        assert!(java_out.contains("public String greet(String name) { /* ... */ }"));
        assert!(!java_out.contains("this.prefix +"));

        let c = r#"
#include <stdio.h>

struct Point {
    int x;
    int y;
};

int add(int a, int b) {
    int total = a + b;
    return total;
}
"#;
        let c_out = compress_full("math.c", c).expect("c");
        assert!(c_out.contains("#include <stdio.h>"));
        assert!(c_out.contains("struct Point"));
        assert!(c_out.contains("int add(int a, int b) { /* ... */ }"));
        assert!(!c_out.contains("int total"));

        let cpp = r#"
#include <string>

namespace demo {
class Engine {
public:
    int run(const std::string& name) {
        return static_cast<int>(name.size());
    }
};
}
"#;
        let cpp_out = compress_full("engine.cpp", cpp).expect("cpp");
        assert!(cpp_out.contains("#include <string>"));
        assert!(cpp_out.contains("namespace demo"));
        assert!(cpp_out.contains("class Engine"));
        assert!(cpp_out.contains("int run(const std::string& name) { /* ... */ }"));
        assert!(!cpp_out.contains("static_cast"));
    }

    #[test]
    fn returns_none_for_unsupported_or_malformed_files() {
        assert!(compress_full("README.md", "# Title\nbody").is_none());
        assert!(compress_full("Cargo.toml", "[package]\nname = \"x\"").is_none());
        assert!(compress_full("config.json", "{\"a\": 1}").is_none());
        assert!(compress_full("src/broken.rs", "pub fn broken( { {{{{").is_none());
        assert!(compress_full("src/empty.rs", "   \n\t ").is_none());
    }

    #[test]
    fn clip_compressed_respects_line_boundaries() {
        let text = "use a;\nuse b;\nfn foo() { /* ... */ }\nfn bar() { /* ... */ }";
        let clipped = clip_compressed(text, 20);
        assert!(clipped.chars().count() <= 20);
        assert!(clipped.ends_with('…'));
        assert!(clipped.starts_with("use a;"));
    }
}
