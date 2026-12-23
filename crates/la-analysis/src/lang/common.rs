use crate::{SqlOp, SqlRef};
use tree_sitter::{Node, Tree};

const MAX_DOC: usize = 500;
/// Far beyond what people write; generated files can nest without limit.
const MAX_DEPTH: usize = 1500;

/// The walkers call themselves once per level, and running out of stack cannot be caught.
pub fn too_deep(tree: &Tree) -> bool {
    let mut cursor = tree.walk();
    let mut depth = 0;
    loop {
        if cursor.goto_first_child() {
            depth += 1;
            if depth > MAX_DEPTH {
                return true;
            }
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
            depth -= 1;
        }
    }
}

pub fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

pub fn line(node: Node) -> u32 {
    node.start_position().row as u32 + 1
}

pub fn end_line(node: Node) -> u32 {
    node.end_position().row as u32 + 1
}

pub fn named_children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    // Asking for each child by number would start over from the first one every time.
    node.named_children(&mut node.walk()).collect()
}

pub fn has_token(node: Node, token: &str) -> bool {
    node.children(&mut node.walk()).any(|c| c.kind() == token)
}

/// The first paragraph of a doc comment, without its comment marks.
pub fn clean_doc(raw: &str) -> Option<String> {
    let body = raw.trim().trim_start_matches("/**").trim_end_matches("*/");
    let mut out = String::new();
    for l in body.lines() {
        let l = l.trim();
        let l = l.strip_prefix("///").or_else(|| l.strip_prefix("//!")).or_else(|| l.strip_prefix('*')).unwrap_or(l).trim();
        if l.is_empty() {
            if out.is_empty() {
                continue;
            }
            break;
        }
        if l.starts_with('@') {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(l);
    }
    if out.chars().count() > MAX_DOC {
        out = out.chars().take(MAX_DOC).collect::<String>() + "…";
    }
    (!out.is_empty()).then_some(out)
}

/// Table names in embedded SQL. Keywords must be upper case, so prose is not mistaken for SQL.
pub fn sql_refs(sql: &str, scope: &str, first_line: u32, out: &mut Vec<SqlRef>) {
    const VERBS: [&str; 5] = ["SELECT ", "INSERT ", "UPDATE ", "DELETE ", "CREATE TABLE "];
    if !VERBS.iter().any(|v| sql.contains(v)) {
        return;
    }
    let sql = sql.trim_matches(|c| c == '"' || c == '\'' || c == '`');
    let mut words: Vec<(&str, u32)> = Vec::new();
    for (i, l) in sql.lines().enumerate() {
        words.extend(l.split_whitespace().map(|w| (w, first_line + i as u32)));
    }
    let word = |i: usize| words.get(i).map_or("", |w| w.0);
    for i in 0..words.len() {
        let previous = if i == 0 { "" } else { word(i - 1) };
        let (at, op) = match word(i) {
            "TABLE" if previous == "CREATE" => {
                (if word(i + 1) == "IF" { i + 4 } else { i + 1 }, SqlOp::Create)
            }
            "INTO" if previous == "INSERT" || previous == "REPLACE" => (i + 1, SqlOp::Write),
            "UPDATE" if previous != "DO" && previous != "FOR" => (i + 1, SqlOp::Write),
            "FROM" if previous == "DELETE" => (i + 1, SqlOp::Write),
            "FROM" | "JOIN" => (i + 1, SqlOp::Read),
            _ => continue,
        };
        let name = word(at)
            .split(['(', ';', ',', ')'])
            .next()
            .unwrap_or("")
            .trim_matches(|c| c == '"' || c == '`' || c == '\'');
        let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if valid && !name.chars().all(|c| c.is_ascii_uppercase()) {
            let line = words.get(at).map_or(first_line, |w| w.1);
            out.push(SqlRef { scope: scope.to_owned(), table: name.to_owned(), op, line });
        }
    }
}
