use super::common::*;
use super::LanguageAnalyzer;
use crate::*;
use la_graph::NodeKind;
use tree_sitter::{Node, Parser};

pub struct Rust;

impl LanguageAnalyzer for Rust {
    fn name(&self) -> &'static str {
        "rust"
    }

    fn accepts(&self, path: &str) -> bool {
        path.ends_with(".rs")
    }

    fn analyze(&self, _: &str, source: &str) -> FileFacts {
        let mut parser = Parser::new();
        let tree = match parser.set_language(&tree_sitter_rust::LANGUAGE.into()) {
            Ok(()) => parser.parse(source, None),
            Err(_) => None,
        };
        let Some(tree) = tree else {
            return FileFacts { has_errors: true, ..FileFacts::default() };
        };
        if too_deep(&tree) {
            return FileFacts { has_errors: true, ..FileFacts::default() };
        }
        let mut w = Walker { src: source, facts: FileFacts::default() };
        let root = tree.root_node();
        w.facts.has_errors = root.has_error();
        w.facts.doc = module_doc(source);
        w.items(root, "");
        w.facts
    }
}

fn module_doc(src: &str) -> Option<String> {
    let lines: Vec<&str> = src.lines().take_while(|l| l.starts_with("//!")).collect();
    clean_doc(&lines.join("\n"))
}

struct Walker<'s> {
    src: &'s str,
    facts: FileFacts,
}

impl<'s> Walker<'s> {
    fn text(&self, n: Node) -> &'s str {
        text(n, self.src)
    }

    fn name(&self, n: Node) -> Option<&'s str> {
        n.child_by_field_name("name").map(|c| self.text(c))
    }

    fn items(&mut self, node: Node, scope: &str) {
        for child in named_children(node) {
            self.visit(child, scope);
        }
    }

    fn visit(&mut self, node: Node, scope: &str) {
        match node.kind() {
            "use_declaration" => self.use_declaration(node),
            // Unit tests live next to the code; they are not part of its architecture.
            "mod_item" if self.name(node) == Some("tests") => {}
            "struct_item" | "enum_item" => {
                let Some(name) = self.name(node) else { return };
                self.symbol(name, NodeKind::Class, node, "Rust type");
                for f in node.child_by_field_name("body").map(named_children).unwrap_or_default() {
                    if let Some(field) = self.name(f).filter(|_| f.kind() == "field_declaration") {
                        let ty = f.child_by_field_name("type").and_then(|t| self.type_name(t));
                        self.bind(name, field, ty, f);
                    }
                }
            }
            "trait_item" => {
                let Some(name) = self.name(node) else { return };
                self.symbol(name, NodeKind::Interface, node, "Rust trait");
                self.body(node, name);
            }
            "impl_item" => {
                let Some(ty) = node.child_by_field_name("type").and_then(|t| self.type_name(t)) else { return };
                if let Some(target) = node.child_by_field_name("trait").and_then(|t| self.type_name(t)) {
                    self.facts.heritage.push(Heritage { class: ty.clone(), target, implements: true, line: line(node) });
                }
                self.body(node, &ty);
            }
            "function_item" | "function_signature_item" => self.function(node, scope),
            "call_expression" => {
                self.call(node, scope);
                self.items(node, scope);
            }
            "let_declaration" | "closure_expression" | "let_condition" | "for_expression" | "match_arm" => {
                self.locals(node, scope);
                self.items(node, scope);
            }
            "string_literal" | "raw_string_literal" => {
                sql_refs(self.text(node), scope, line(node), &mut self.facts.sql);
            }
            _ => self.items(node, scope),
        }
    }

    fn body(&mut self, node: Node, scope: &str) {
        if let Some(body) = node.child_by_field_name("body") {
            self.items(body, scope);
        }
    }

    fn symbol(&mut self, path: &str, kind: NodeKind, node: Node, tech: &str) {
        let mut doc = Vec::new();
        let mut before = node.prev_named_sibling();
        while let Some(b) = before.filter(|b| matches!(b.kind(), "line_comment" | "attribute_item")) {
            if self.text(b).starts_with("///") {
                doc.push(self.text(b).trim_end());
            }
            before = b.prev_named_sibling();
        }
        doc.reverse();
        self.facts.symbols.push(Symbol {
            path: path.to_owned(),
            kind,
            line: line(node),
            end_line: end_line(node),
            doc: clean_doc(&doc.join("\n")),
            tech: Some(tech.to_owned()),
        });
    }

    fn bind(&mut self, owner: &str, name: &str, ty: Option<String>, node: Node) {
        self.facts.bindings.push(Binding { owner: owner.into(), name: name.into(), ty, line: line(node), injected: false });
    }

    fn function(&mut self, node: Node, scope: &str) {
        let Some(name) = self.name(node) else { return };
        let path = if scope.is_empty() { name.to_owned() } else { format!("{scope}.{name}") };
        self.symbol(&path, NodeKind::Function, node, "Rust function");
        for p in node.child_by_field_name("parameters").map(named_children).unwrap_or_default() {
            if let Some(pattern) = p.child_by_field_name("pattern").filter(|n| n.kind() == "identifier") {
                let ty = p.child_by_field_name("type").and_then(|t| self.type_name(t));
                self.bind(&path, self.text(pattern), ty, p);
            }
        }
        self.body(node, &path);
    }

    /// Every name a pattern or closure introduces hides outer ones; its type is rarely written.
    fn locals(&mut self, node: Node, scope: &str) {
        let pattern = node.child_by_field_name("pattern").or_else(|| node.child_by_field_name("parameters"));
        let ty = node.child_by_field_name("type").and_then(|t| self.type_name(t));
        let mut stack: Vec<Node> = pattern.into_iter().collect();
        while let Some(n) = stack.pop() {
            if matches!(n.kind(), "identifier" | "shorthand_field_identifier") {
                self.bind(scope, self.text(n), ty.clone(), n);
            }
            // `Some(x) if ok(x)`: neither the variant nor the condition introduces a name.
            let skipped = [n.child_by_field_name("type"), n.child_by_field_name("condition")];
            stack.extend(named_children(n).into_iter().filter(|c| !skipped.contains(&Some(*c))));
        }
    }

    fn type_name(&self, ty: Node) -> Option<String> {
        match ty.kind() {
            "type_identifier" => Some(self.text(ty).to_owned()),
            "reference_type" | "generic_type" => self.type_name(ty.child_by_field_name("type")?),
            "scoped_type_identifier" => self.name(ty).map(str::to_owned),
            _ => None,
        }
    }

    fn call(&mut self, node: Node, scope: &str) {
        let Some(f) = node.child_by_field_name("function") else { return };
        let callee = match f.kind() {
            "identifier" => Some(Callee::Name(self.text(f).to_owned())),
            "scoped_identifier" => f.child_by_field_name("path").and_then(|p| {
                // The whole path is kept: `std::fs::read` is not a neighbour's `fs`.
                let root = self.text(p);
                // `Self::new()` is a method of the type being implemented.
                let root = if root == "Self" { Root::This } else { Root::Name(root.to_owned()) };
                Some(Callee::Member { root, fields: Vec::new(), method: self.name(f)?.to_owned() })
            }),
            "field_expression" => f.child_by_field_name("value").and_then(|v| self.chain(v)).and_then(|(root, fields)| {
                let method = self.text(f.child_by_field_name("field")?).to_owned();
                Some(Callee::Member { root, fields, method })
            }),
            _ => None,
        };
        if let Some(callee) = callee {
            self.facts.calls.push(Call { scope: scope.to_owned(), callee, line: line(node), rule: CallRule::Call });
        }
    }

    fn chain(&self, node: Node) -> Option<(Root, Vec<String>)> {
        match node.kind() {
            "self" => Some((Root::This, Vec::new())),
            "identifier" => Some((Root::Name(self.text(node).to_owned()), Vec::new())),
            "field_expression" => {
                let (root, mut fields) = self.chain(node.child_by_field_name("value")?)?;
                fields.push(self.text(node.child_by_field_name("field")?).to_owned());
                Some((root, fields))
            }
            _ => None,
        }
    }

    fn use_declaration(&mut self, node: Node) {
        let reexport = named_children(node).iter().any(|c| c.kind() == "visibility_modifier");
        let mut leaves = Vec::new();
        if let Some(argument) = node.child_by_field_name("argument") {
            flatten_use(self.text(argument), "", &mut leaves);
        }
        for (spec, name, alias) in leaves {
            self.facts.imports.push(Import { spec, names: vec![(name, alias)], line: line(node), reexport });
        }
    }
}

/// `a::{b, c::D as E}` becomes (`a`, `b`, `b`) and (`a::c`, `D`, `E`).
fn flatten_use(tree: &str, prefix: &str, out: &mut Vec<(String, String, String)>) {
    let tree = tree.trim();
    let join = |tail: &str| if prefix.is_empty() { tail.to_owned() } else { format!("{prefix}::{tail}") };
    if let Some(open) = tree.find('{') {
        let base = tree[..open].trim_end_matches("::").trim();
        let base = if base.is_empty() { prefix.to_owned() } else { join(base) };
        let inner = tree[open + 1..].trim_end().trim_end_matches('}');
        let inner = if tree[open + 1..].trim_end().ends_with('}') {
            &tree[open + 1..tree.trim_end().len() - 1]
        } else {
            inner
        };
        let (mut depth, mut start) = (0, 0);
        for (i, c) in inner.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                ',' if depth == 0 => {
                    flatten_use(&inner[start..i], &base, out);
                    start = i + 1;
                }
                _ => {}
            }
        }
        flatten_use(&inner[start..], &base, out);
        return;
    }
    if tree.is_empty() {
        return;
    }
    let (path, alias) = tree.split_once(" as ").map_or((tree, None), |(p, a)| (p.trim(), Some(a.trim())));
    let full = join(path);
    let (spec, name) = full.rsplit_once("::").unwrap_or(("", &full));
    let (spec, name) = if name == "self" { spec.rsplit_once("::").unwrap_or(("", spec)) } else { (spec, name) };
    out.push((spec.to_owned(), name.to_owned(), alias.unwrap_or(name).to_owned()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_use_trees_are_flattened() {
        let mut out = Vec::new();
        flatten_use("crate::{a::{B, C as D}, e}", "", &mut out);
        let got: Vec<_> = out.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str())).collect();
        assert_eq!(got, [("crate::a", "B", "B"), ("crate::a", "C", "D"), ("crate", "e", "e")]);
    }

    #[test]
    fn names_from_patterns_hide_functions_but_guards_do_not() {
        let f = Rust.analyze("a.rs", "fn go(x: X) { match x { Some(parse) if valid(parse) => parse(), _ => {} } if let Ok(run) = y { run() } for each in z { each() } }");
        let names: Vec<_> = f.bindings.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["x", "parse", "run", "each"]);
    }

    #[test]
    fn methods_belong_to_their_type_and_tests_are_skipped() {
        let f = Rust.analyze("a.rs", "/// Sells.\npub struct S { db: Db }\nimpl S { fn go(&self) { self.db.save(); Self::x(); } }\n#[cfg(test)] mod tests { fn t() {} }");
        let s: Vec<_> = f.symbols.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(s, ["S", "S.go"]);
        assert_eq!(f.symbols[0].doc.as_deref(), Some("Sells."));
        assert_eq!(f.calls.len(), 2);
    }
}
