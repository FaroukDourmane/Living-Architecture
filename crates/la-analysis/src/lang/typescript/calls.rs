//! Calls, and what a call can mean: database access, an HTTP request, a message sent.

use super::*;

impl Walker<'_> {
    pub(super) fn call(&mut self, node: Node, scope: &Scope) {
        let Some(mut function) = node.child_by_field_name("function") else { return };
        // The grammar reads `await f<T>(x)` as `(await f)<T>(x)`.
        if function.kind() == "await_expression" {
            let Some(awaited) = function.named_child(0) else { return };
            function = awaited;
        }
        let args = node.child_by_field_name("arguments").map(named_children).unwrap_or_default();
        let name = match function.kind() {
            "identifier" => {
                let name = self.text(function);
                self.push_call(scope, Callee::Name(name.to_owned()), node, CallRule::Call);
                name
            }
            "member_expression" => {
                let Some(method) = self.field_text(function, "property") else { return };
                if self.prisma_call(function, method, node, scope) {
                    return;
                }
                if let Some((root, fields)) = function.child_by_field_name("object").and_then(|o| self.chain(o)) {
                    self.push_call(scope, Callee::Member { root, fields, method: method.to_owned() }, node, CallRule::Call);
                }
                method
            }
            _ => return,
        };
        self.http_call(name, &args, node, scope);
        if SENDERS.contains(&name) {
            self.sent_messages(&args, node, scope);
        }
    }

    /// `a.b.c` as a root and its fields; anything computed on the way gives `None`.
    fn chain(&self, node: Node) -> Option<(Root, Vec<String>)> {
        match node.kind() {
            "this" => Some((Root::This, Vec::new())),
            "identifier" => Some((Root::Name(self.text(node).to_owned()), Vec::new())),
            "non_null_expression" => self.chain(node.named_child(0)?),
            "member_expression" => {
                let (root, mut fields) = self.chain(node.child_by_field_name("object")?)?;
                fields.push(self.field_text(node, "property")?.to_owned());
                Some((root, fields))
            }
            _ => None,
        }
    }

    /// `this.prisma.product.findMany()`: receiver, model, operation.
    fn prisma_call(&mut self, function: Node, op: &str, node: Node, scope: &Scope) -> bool {
        let write = PRISMA_WRITES.contains(&op);
        if !write && !PRISMA_READS.contains(&op) {
            return false;
        }
        let Some((root, mut fields)) = function.child_by_field_name("object").and_then(|o| self.chain(o)) else { return false };
        let Some(model) = fields.pop() else { return false };
        let receiver = match (fields.last(), &root) {
            (Some(f), _) => f.clone(),
            (None, Root::Name(n)) => n.clone(),
            (None, Root::This) => return false,
        };
        let known = ["tx", "db", "client", "trx"].contains(&receiver.as_str()) || receiver.to_lowercase().contains("prisma");
        if known {
            self.facts.db_ops.push(DbOp {
                scope: scope.path.clone(),
                receiver,
                model,
                op: op.to_owned(),
                write,
                line: line(node),
            });
        }
        known
    }

    fn http_call(&mut self, name: &str, args: &[Node], node: Node, scope: &Scope) {
        let lower = name.to_lowercase();
        let is_verb = HTTP_VERBS.contains(&lower.as_str());
        if !is_verb && !lower.ends_with("fetch") && !["json", "request"].contains(&lower.as_str()) {
            return;
        }
        let Some(path) = args.first().and_then(|a| self.literal(*a)).filter(|p| p.starts_with('/') && p.len() > 1) else {
            return;
        };
        let option = args.iter().skip(1).filter(|a| a.kind() == "object").find_map(|o| {
            named_children(*o)
                .into_iter()
                .find(|p| self.field_text(*p, "key") == Some("method"))
                .and_then(|p| self.literal(p.child_by_field_name("value")?))
        });
        let method = option.unwrap_or_else(|| if is_verb { lower } else { "get".into() }).to_uppercase();
        let path = path.split('?').next().unwrap_or_default().to_owned();
        self.facts.http_calls.push(HttpCall { scope: scope.path.clone(), method, path, line: line(node) });
    }

    fn sent_messages(&mut self, args: &[Node], node: Node, scope: &Scope) {
        let Some(first) = args.first() else { return };
        let names = if first.kind() == "object" {
            named_children(*first)
                .into_iter()
                .filter(|p| self.field_text(*p, "key") == Some("type"))
                .filter_map(|p| p.child_by_field_name("value"))
                .flat_map(|v| self.message_names(v))
                .collect()
        } else {
            self.event_names(*first)
        };
        for name in names {
            self.facts.messages.push(Message { scope: scope.path.clone(), name, handles: false, line: line(node) });
        }
    }

    /// `EVENTS.APPROVAL_CREATED` or a literal such as `'sale.created'`.
    pub(super) fn event_names(&self, arg: Node) -> Vec<String> {
        match arg.kind() {
            "array" => named_children(arg).into_iter().flat_map(|e| self.event_names(e)).collect(),
            "member_expression" => {
                let t = self.text(arg);
                t.starts_with(char::is_uppercase).then(|| t.to_owned()).into_iter().collect()
            }
            _ => self.message_names(arg),
        }
    }

    /// Dotted literals in an expression, both sides of a condition included.
    pub(super) fn message_names(&self, value: Node) -> Vec<String> {
        if value.kind() == "string" {
            let dotted = |s: &String| {
                s.contains('.') && s.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-'))
            };
            return self.literal(value).filter(dotted).into_iter().collect();
        }
        if matches!(value.kind(), "ternary_expression" | "parenthesized_expression" | "as_expression") {
            return named_children(value).into_iter().flat_map(|c| self.message_names(c)).collect();
        }
        Vec::new()
    }

    // ---- literals ----
}
