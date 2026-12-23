use super::common::*;
mod calls;

use super::LanguageAnalyzer;
use crate::*;
use la_graph::NodeKind;
use std::borrow::Cow;
use tree_sitter::{Node, Parser};

pub struct TypeScript;

const EXTENSIONS: [&str; 8] = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];
const HTTP_VERBS: [&str; 5] = ["get", "post", "put", "patch", "delete"];
const SENDERS: [&str; 5] = ["enqueue", "publish", "dispatch", "emit", "emitAsync"];
const PRISMA_READS: [&str; 9] = [
    "findMany", "findFirst", "findUnique", "findFirstOrThrow", "findUniqueOrThrow", "count", "aggregate", "groupBy",
    "findRaw",
];
const PRISMA_WRITES: [&str; 9] = [
    "create", "createMany", "createManyAndReturn", "update", "updateMany", "updateManyAndReturn", "upsert", "delete",
    "deleteMany",
];

impl LanguageAnalyzer for TypeScript {
    fn name(&self) -> &'static str {
        "typescript"
    }

    fn accepts(&self, path: &str) -> bool {
        EXTENSIONS.iter().any(|e| path.ends_with(e)) && !path.ends_with(".min.js")
    }

    fn analyze(&self, path: &str, source: &str) -> FileFacts {
        // `<T>x` casts only parse in .ts, JSX only in the TSX grammar.
        let plain = [".ts", ".mts", ".cts"].iter().any(|e| path.ends_with(e));
        let language = if plain {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT
        } else {
            tree_sitter_typescript::LANGUAGE_TSX
        };
        let mut parser = Parser::new();
        let parsed = match parser.set_language(&language.into()) {
            Ok(()) => parser.parse(source, None),
            Err(_) => None,
        };
        let Some(mut tree) = parsed else {
            return FileFacts { has_errors: true, ..FileFacts::default() };
        };
        let mut readable = Cow::Borrowed(source);
        if tree.root_node().has_error() {
            readable = Cow::Owned(blank_tag_types(source));
            if let Some(better) = parser.parse(readable.as_ref(), None) {
                tree = better;
            }
        }
        if too_deep(&tree) {
            return FileFacts { has_errors: true, ..FileFacts::default() };
        }
        let source = readable.as_ref();
        let mut w = Walker { src: source, tsx: path.ends_with("x"), facts: FileFacts::default() };
        let root = tree.root_node();
        w.facts.has_errors = root.has_error();
        w.facts.doc = file_doc(root, source);
        w.children(root, &Scope::default());
        w.facts
    }
}

/// The grammar cannot read type arguments on a tagged template (`$queryRaw<Row[]>` before a
/// template). They say nothing about architecture, so they are replaced by spaces, which
/// keeps every position in the file.
fn blank_tag_types(source: &str) -> String {
    let mut bytes = source.as_bytes().to_vec();
    for (tick, _) in source.match_indices(">`") {
        let mut depth = 0;
        let mut at = tick;
        let open = loop {
            match bytes[at] {
                // The arrow of a function type is not a bracket.
                b'>' if at == 0 || bytes[at - 1] != b'=' => depth += 1,
                b'<' => depth -= 1,
                b'`' => break None,
                _ => {}
            }
            if depth == 0 {
                break Some(at);
            }
            if at == 0 {
                break None;
            }
            at -= 1;
        };
        let named = |i: usize| i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'_' | b'$'));
        if let Some(open) = open.filter(|&i| named(i)) {
            bytes[open..=tick].iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = b' ');
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| source.to_owned())
}

/// A doc comment at the top describes the file, unless it sits right on a declaration.
fn file_doc(root: Node, src: &str) -> Option<String> {
    let first = root.named_child(0).filter(|n| n.kind() == "comment")?;
    let next = first.next_named_sibling();
    let detached = next.is_none_or(|n| n.kind() == "import_statement" || line(n) > end_line(first) + 1);
    let raw = text(first, src);
    (detached && raw.starts_with("/**")).then(|| clean_doc(raw)).flatten()
}

#[derive(Default, Clone)]
struct Scope {
    /// The symbol we are in; empty at the top level.
    path: String,
    /// The class we are in, for `this`.
    class: Option<String>,
}

impl Scope {
    fn is_top(&self) -> bool {
        self.path.is_empty()
    }
}

struct Walker<'s> {
    src: &'s str,
    tsx: bool,
    facts: FileFacts,
}

impl<'s> Walker<'s> {
    fn text(&self, n: Node) -> &'s str {
        text(n, self.src)
    }

    fn field_text(&self, n: Node, field: &str) -> Option<&'s str> {
        n.child_by_field_name(field).map(|c| self.text(c))
    }

    fn children(&mut self, node: Node, scope: &Scope) {
        for child in named_children(node) {
            self.visit(child, scope);
        }
    }

    fn visit(&mut self, node: Node, scope: &Scope) {
        match node.kind() {
            // What decorators mean is read with the class or method they sit on.
            "comment" | "decorator" => {}
            "import_statement" => self.import(node),
            "export_statement" => self.export(node, scope),
            "class_declaration" | "abstract_class_declaration" if scope.is_top() => self.class(node, scope),
            "interface_declaration" if scope.is_top() => self.interface(node),
            "function_declaration" | "generator_function_declaration" => self.function(node, scope),
            "variable_declarator" => self.variable(node, scope),
            "arrow_function" | "function_expression" | "method_definition" => {
                self.parameters(node, scope, None);
                self.children(node, scope);
            }
            // The names these introduce hide functions of the same name.
            "for_in_statement" => {
                if let Some(left) = node.child_by_field_name("left").filter(|_| node.child_by_field_name("kind").is_some()) {
                    self.bind_names(left, scope);
                }
                self.children(node, scope);
            }
            "catch_clause" => {
                if let Some(parameter) = node.child_by_field_name("parameter") {
                    self.bind_names(parameter, scope);
                }
                self.children(node, scope);
            }
            "call_expression" => {
                self.call(node, scope);
                self.children(node, scope);
            }
            "new_expression" => {
                if let Some(c) = node.child_by_field_name("constructor").filter(|c| c.kind() == "identifier") {
                    self.push_call(scope, Callee::Name(self.text(c).to_owned()), node, CallRule::New);
                }
                self.children(node, scope);
            }
            "jsx_opening_element" | "jsx_self_closing_element" => {
                if let Some(name) = self.field_text(node, "name") {
                    // Lower-case tags are HTML elements.
                    if name.starts_with(char::is_uppercase) && !name.contains('.') {
                        self.push_call(scope, Callee::Name(name.to_owned()), node, CallRule::Jsx);
                    }
                }
                self.children(node, scope);
            }
            "string" | "template_string" => {
                sql_refs(self.text(node), &scope.path, line(node), &mut self.facts.sql);
                self.children(node, scope);
            }
            _ => self.children(node, scope),
        }
    }

    fn push_call(&mut self, scope: &Scope, callee: Callee, node: Node, rule: CallRule) {
        self.facts.calls.push(Call { scope: scope.path.clone(), callee, line: line(node), rule });
    }

    // ---- modules ----

    fn import(&mut self, node: Node) {
        let Some(spec) = node.child_by_field_name("source").and_then(|s| self.literal(s)) else { return };
        let mut names = Vec::new();
        for clause in named_children(node).into_iter().filter(|c| c.kind() == "import_clause") {
            for part in named_children(clause) {
                match part.kind() {
                    "identifier" => names.push(("default".to_owned(), self.text(part).to_owned())),
                    "namespace_import" => {
                        if let Some(n) = part.named_child(0) {
                            names.push(("*".to_owned(), self.text(n).to_owned()));
                        }
                    }
                    _ => names.extend(named_children(part).into_iter().filter_map(|s| self.specifier(s))),
                }
            }
        }
        self.facts.imports.push(Import { spec, names, line: line(node), reexport: false });
    }

    fn specifier(&self, node: Node) -> Option<(String, String)> {
        let name = self.field_text(node, "name")?;
        let alias = self.field_text(node, "alias").unwrap_or(name);
        Some((name.to_owned(), alias.to_owned()))
    }

    fn export(&mut self, node: Node, scope: &Scope) {
        if let Some(spec) = node.child_by_field_name("source").and_then(|s| self.literal(s)) {
            let clause = named_children(node).into_iter().find(|c| matches!(c.kind(), "export_clause" | "namespace_export"));
            let names = match clause {
                // `export * as ns` offers one name, not everything inside.
                Some(c) if c.kind() == "namespace_export" => {
                    c.named_child(0).map(|n| ("*".to_owned(), self.text(n).to_owned())).into_iter().collect()
                }
                Some(c) => named_children(c).into_iter().filter_map(|s| self.specifier(s)).collect(),
                None => vec![("*".to_owned(), "*".to_owned())],
            };
            self.facts.imports.push(Import { spec, names, line: line(node), reexport: true });
            return;
        }
        for (name, public) in self.own_exports(node) {
            let names = vec![(name, public)];
            self.facts.imports.push(Import { spec: String::new(), names, line: line(node), reexport: true });
        }
        self.children(node, scope);
    }

    /// Names this file publishes under another one: `export default X`, `export { a as b }`.
    fn own_exports(&self, node: Node) -> Vec<(String, String)> {
        if has_token(node, "default") {
            let value = node.child_by_field_name("value").filter(|v| v.kind() == "identifier");
            let declared = node.child_by_field_name("declaration").and_then(|d| d.child_by_field_name("name"));
            return value.or(declared).map(|n| (self.text(n).to_owned(), "default".to_owned())).into_iter().collect();
        }
        named_children(node)
            .into_iter()
            .filter(|c| c.kind() == "export_clause")
            .flat_map(named_children)
            .filter_map(|s| self.specifier(s))
            .collect()
    }

    // ---- declarations ----

    /// Decorators and doc comments sit before the declaration, sometimes on its export.
    fn doc_of(&self, node: Node) -> Option<String> {
        let outer = node.parent().filter(|p| p.kind() == "export_statement").unwrap_or(node);
        let mut before = outer.prev_named_sibling();
        while let Some(b) = before.filter(|b| b.kind() == "decorator") {
            before = b.prev_named_sibling();
        }
        let raw = self.text(before.filter(|b| b.kind() == "comment")?);
        raw.starts_with("/**").then(|| clean_doc(raw)).flatten()
    }

    fn decorators<'t>(&self, node: Node<'t>) -> Vec<(&'s str, Option<Node<'t>>)> {
        let mut found: Vec<Node> = named_children(node);
        if let Some(export) = node.parent().filter(|p| p.kind() == "export_statement") {
            found.extend(named_children(export));
        }
        let mut before = node.prev_named_sibling();
        while let Some(b) = before.filter(|b| matches!(b.kind(), "decorator" | "comment")) {
            found.push(b);
            before = b.prev_named_sibling();
        }
        found
            .into_iter()
            .filter(|n| n.kind() == "decorator")
            .filter_map(|d| {
                let inner = d.named_child(0)?;
                if inner.kind() == "call_expression" {
                    let args = inner.child_by_field_name("arguments");
                    return Some((self.field_text(inner, "function")?, args.and_then(|a| a.named_child(0))));
                }
                Some((self.text(inner), None))
            })
            .collect()
    }

    fn symbol(&mut self, path: &str, kind: NodeKind, node: Node, tech: Option<&str>) {
        let doc = self.doc_of(node);
        self.facts.symbols.push(Symbol {
            path: path.to_owned(),
            kind,
            line: line(node),
            end_line: end_line(node),
            doc,
            tech: tech.map(str::to_owned),
        });
    }

    fn class(&mut self, node: Node, _: &Scope) {
        let Some(name) = self.field_text(node, "name") else { return };
        let decorators = self.decorators(node);
        let find = |d: &str| decorators.iter().find(|(n, _)| *n == d);
        let (kind, tech) = if find("Controller").is_some() {
            (NodeKind::Controller, Some("NestJS controller"))
        } else if find("Module").is_some() {
            (NodeKind::Class, Some("NestJS module"))
        } else if find("Injectable").is_some() {
            (NodeKind::Service, Some("NestJS provider"))
        } else if find("WebSocketGateway").is_some() {
            (NodeKind::Controller, Some("WebSocket gateway"))
        } else {
            (NodeKind::Class, None)
        };
        self.symbol(name, kind, node, tech);
        let base = find("Controller").map(|(_, arg)| arg.map_or_else(|| vec![String::new()], |a| self.route_paths(a).unwrap_or_default()));
        if let Some(paths) = &base {
            self.facts.controllers.push(Controller { class: name.to_owned(), paths: paths.clone(), line: line(node) });
        }

        for h in named_children(node).into_iter().filter(|c| c.kind() == "class_heritage") {
            for clause in named_children(h) {
                let implements = clause.kind() == "implements_clause";
                for target in named_children(clause) {
                    let target = if target.kind() == "generic_type" { target.named_child(0).unwrap_or(target) } else { target };
                    if matches!(target.kind(), "identifier" | "type_identifier") {
                        self.facts.heritage.push(Heritage {
                            class: name.to_owned(),
                            target: self.text(target).to_owned(),
                            implements,
                            line: line(target),
                        });
                    }
                }
            }
        }

        let class = Scope { path: name.to_owned(), class: Some(name.to_owned()) };
        let Some(body) = node.child_by_field_name("body") else { return };
        for member in named_children(body) {
            match member.kind() {
                "method_definition" => self.method(member, &class, base.as_deref()),
                "public_field_definition" => self.class_field(member, &class),
                _ => {}
            }
        }
    }

    fn class_field(&mut self, node: Node, class: &Scope) {
        let Some(name) = self.field_text(node, "name") else { return };
        let value = node.child_by_field_name("value");
        if let Some(function) = value.filter(|v| matches!(v.kind(), "arrow_function" | "function_expression")) {
            let path = format!("{}.{name}", class.path);
            self.symbol(&path, NodeKind::Function, node, None);
            self.visit(function, &Scope { path, class: class.class.clone() });
            return;
        }
        let ty = self.annotated(node).or_else(|| value.and_then(|v| self.constructed(v)));
        self.bind(&class.path, name, ty, node, false);
        let Some(value) = value else { return };
        // `readonly type = 'counterSale.create'` names the message a handler class answers.
        if name == "type" {
            for message in self.message_names(value) {
                self.facts.messages.push(Message { scope: class.path.clone(), name: message, handles: true, line: line(node) });
            }
        }
        self.visit(value, class);
    }

    fn method(&mut self, node: Node, class: &Scope, base: Option<&[String]>) {
        let Some(name) = self.field_text(node, "name") else { return };
        let path = format!("{}.{name}", class.path);
        let mut kind = NodeKind::Function;
        let mut tech = None;
        for (decorator, arg) in self.decorators(node) {
            let verb = decorator.to_lowercase();
            if HTTP_VERBS.contains(&verb.as_str()) || matches!(decorator, "Sse" | "All") {
                let method = if decorator == "Sse" { "GET".to_owned() } else { verb.to_uppercase() };
                let subs = arg.map_or_else(|| Some(vec![String::new()]), |a| self.route_paths(a));
                let Some(subs) = subs.filter(|_| base.is_none_or(|b| !b.is_empty())) else {
                    self.facts.unread_routes += 1;
                    continue;
                };
                let route = |at: String| Endpoint { method: method.clone(), path: at, handler: path.clone(), line: line(node) };
                match base {
                    Some(base) => self.facts.endpoints.extend(base.iter().flat_map(|b| subs.iter().map(|s| route(join_route(b, s))))),
                    None => self.facts.base_routes.extend(subs.into_iter().map(route)),
                }
            }
            match decorator {
                "Cron" | "Interval" => {
                    kind = NodeKind::Job;
                    tech = Some("scheduled job");
                }
                "OnEvent" => {
                    for event in arg.map(|a| self.event_names(a)).unwrap_or_default() {
                        self.facts.messages.push(Message { scope: path.clone(), name: event, handles: true, line: line(node) });
                    }
                }
                _ => {}
            }
        }
        self.symbol(&path, kind, node, tech);
        let scope = Scope { path, class: class.class.clone() };
        self.parameters(node, &scope, (name == "constructor").then_some(class.path.as_str()));
        if let Some(body) = node.child_by_field_name("body") {
            self.children(body, &scope);
        }
    }

    fn interface(&mut self, node: Node) {
        let Some(name) = self.field_text(node, "name") else { return };
        self.symbol(name, NodeKind::Interface, node, None);
        let Some(body) = node.child_by_field_name("body") else { return };
        for member in named_children(body) {
            let Some(field) = self.field_text(member, "name") else { continue };
            match member.kind() {
                "property_signature" => {
                    let ty = self.annotated(member);
                    self.bind(name, field, ty, member, false);
                }
                "method_signature" => {
                    self.symbol(&format!("{name}.{field}"), NodeKind::Function, member, Some("signature"));
                }
                _ => {}
            }
        }
    }

    fn function(&mut self, node: Node, scope: &Scope) {
        let Some(name) = self.field_text(node, "name") else { return };
        if !scope.is_top() {
            // A helper inside a function belongs to it, but hides outer names.
            self.bind(&scope.path, name, None, node, false);
            self.parameters(node, scope, None);
            self.children(node, scope);
            return;
        }
        let kind = self.function_kind(name);
        self.symbol(name, kind, node, None);
        let inner = Scope { path: name.to_owned(), class: None };
        self.parameters(node, &inner, None);
        if let Some(body) = node.child_by_field_name("body") {
            self.children(body, &inner);
        }
    }

    fn function_kind(&self, name: &str) -> NodeKind {
        if self.tsx && name.starts_with(char::is_uppercase) { NodeKind::Component } else { NodeKind::Function }
    }

    fn variable(&mut self, node: Node, scope: &Scope) {
        let Some(pattern) = node.child_by_field_name("name") else { return };
        let value = node.child_by_field_name("value");
        if pattern.kind() != "identifier" {
            self.bind_pattern(pattern, scope);
            if let Some(v) = value {
                self.visit(v, scope);
            }
            return;
        }
        let name = self.text(pattern);
        // Doc comments sit on the whole `const` statement.
        let statement = node.parent().unwrap_or(node);
        if scope.is_top() {
            if let Some(v) = value {
                if self.is_function_like(v) {
                    let kind = self.function_kind(name);
                    self.symbol(name, kind, statement, None);
                    self.visit(v, &Scope { path: name.to_owned(), class: None });
                    return;
                }
                if v.kind() == "object" && self.function_object(name, v, statement) {
                    return;
                }
            }
        }
        let ty = self.annotated(node).or_else(|| value.and_then(|v| self.constructed(v)));
        self.bind(&scope.path, name, ty, node, false);
        if let Some(v) = value {
            self.visit(v, scope);
        }
    }

    /// An arrow function, or one wrapped as in `memo(() => …)`.
    fn is_function_like(&self, value: Node) -> bool {
        let function = |n: Node| matches!(n.kind(), "arrow_function" | "function_expression");
        function(value)
            || (value.kind() == "call_expression"
                && value
                    .child_by_field_name("arguments")
                    .and_then(|a| a.named_child(0))
                    .is_some_and(function))
    }

    /// `export const salesApi = { create: () => … }`: each function gets its own symbol.
    fn function_object(&mut self, name: &str, object: Node, statement: Node) -> bool {
        let members = named_children(object);
        let is_function = |m: &Node| {
            m.kind() == "method_definition"
                || m.child_by_field_name("value")
                    .is_some_and(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
        };
        if !members.iter().any(is_function) {
            return false;
        }
        self.symbol(name, NodeKind::Class, statement, Some("object"));
        for m in members {
            let key = self.field_text(m, "key").or_else(|| self.field_text(m, "name"));
            match key.filter(|k| is_function(&m) && k.chars().all(|c| c.is_alphanumeric() || c == '_')) {
                Some(key) => {
                    let path = format!("{name}.{key}");
                    self.symbol(&path, NodeKind::Function, m, None);
                    let scope = Scope { path, class: None };
                    self.visit(m.child_by_field_name("value").unwrap_or(m), &scope);
                }
                None => self.children(m, &Scope { path: name.to_owned(), class: None }),
            }
        }
        true
    }

    // ---- types ----

    fn bind(&mut self, owner: &str, name: &str, ty: Option<String>, node: Node, injected: bool) {
        self.facts.bindings.push(Binding {
            owner: owner.to_owned(),
            name: name.to_owned(),
            ty,
            line: line(node),
            injected,
        });
    }

    fn bind_names(&mut self, target: Node, scope: &Scope) {
        if target.kind() == "identifier" {
            self.bind(&scope.path, self.text(target), None, target, false);
        } else {
            self.bind_pattern(target, scope);
        }
    }

    /// Destructured names have no known type but still hide outer ones.
    fn bind_pattern(&mut self, pattern: Node, scope: &Scope) {
        for n in named_children(pattern) {
            match n.kind() {
                "identifier" | "shorthand_property_identifier_pattern" => {
                    self.bind(&scope.path, self.text(n), None, n, false);
                }
                "pair_pattern" => {
                    if let Some(v) = n.child_by_field_name("value") {
                        if v.kind() == "identifier" {
                            self.bind(&scope.path, self.text(v), None, v, false);
                        } else {
                            self.bind_pattern(v, scope);
                        }
                    }
                }
                _ => self.bind_pattern(n, scope),
            }
        }
    }

    /// `class` is set for a constructor: `private readonly x: Y` parameters are also fields.
    fn parameters(&mut self, function: Node, scope: &Scope, class: Option<&str>) {
        if let Some(single) = function.child_by_field_name("parameter") {
            self.bind(&scope.path, self.text(single), None, single, false);
        }
        let Some(parameters) = function.child_by_field_name("parameters") else { return };
        for p in named_children(parameters) {
            let Some(pattern) = p.child_by_field_name("pattern") else { continue };
            if pattern.kind() != "identifier" {
                self.bind_pattern(pattern, scope);
                continue;
            }
            let ty = self.annotated(p);
            let name = self.text(pattern);
            self.bind(&scope.path, name, ty.clone(), p, false);
            let is_field = named_children(p).iter().any(|c| c.kind() == "accessibility_modifier") || has_token(p, "readonly");
            if let Some(class) = class.filter(|_| is_field) {
                self.bind(class, name, ty, p, true);
            }
        }
    }

    fn annotated(&self, node: Node) -> Option<String> {
        self.type_name(node.child_by_field_name("type")?.named_child(0)?)
    }

    /// The one named type an annotation refers to: `X`, `X<…>` or `X | null`.
    fn type_name(&self, ty: Node) -> Option<String> {
        match ty.kind() {
            "type_identifier" => Some(self.text(ty).to_owned()),
            "generic_type" => self.type_name(ty.child_by_field_name("name")?),
            "union_type" => {
                let mut parts = named_children(ty)
                    .into_iter()
                    .filter(|t| !matches!(self.text(*t), "null" | "undefined"));
                let only = parts.next()?;
                parts.next().is_none().then(|| self.type_name(only)).flatten()
            }
            _ => None,
        }
    }

    fn constructed(&self, value: Node) -> Option<String> {
        let c = value.child_by_field_name("constructor").filter(|_| value.kind() == "new_expression")?;
        (c.kind() == "identifier").then(|| self.text(c).to_owned())
    }

    // ---- calls ----

    /// A string's value; in a template each `${…}` becomes `:x`.
    fn literal(&self, node: Node) -> Option<String> {
        match node.kind() {
            "string" => Some(self.text(node).trim_matches(|c| c == '"' || c == '\'').to_owned()),
            "template_string" => Some(
                named_children(node)
                    .into_iter()
                    .map(|p| if p.kind() == "template_substitution" { ":x" } else { self.text(p) })
                    .collect(),
            ),
            _ => None,
        }
    }

    /// The paths a route decorator names; `None` when they are not written out there, as a
    /// guess would put a route on the map that does not exist.
    fn route_paths(&self, arg: Node) -> Option<Vec<String>> {
        let parts = named_children(arg);
        let paths = match arg.kind() {
            "template_string" if parts.iter().any(|p| p.kind() == "template_substitution") => return None,
            "string" | "template_string" => vec![self.literal(arg)?],
            "array" => parts.into_iter().map(|e| self.route_paths(e)).collect::<Option<Vec<_>>>()?.concat(),
            "object" => {
                let path = parts.iter().find(|p| self.field_text(**p, "key") == Some("path"));
                match path {
                    Some(p) => self.route_paths(p.child_by_field_name("value")?)?,
                    // Something other than `key: value` may bring the path in.
                    None if parts.iter().any(|p| !matches!(p.kind(), "pair" | "comment")) => return None,
                    None => Vec::new(),
                }
            }
            _ => return None,
        };
        Some(if paths.is_empty() { vec![String::new()] } else { paths })
    }
}

pub(crate) fn join_route(base: &str, sub: &str) -> String {
    let parts: Vec<&str> = [base, sub].iter().map(|p| p.trim_matches('/')).filter(|p| !p.is_empty()).collect();
    format!("/{}", parts.join("/"))
}

#[cfg(test)]
mod tests;
