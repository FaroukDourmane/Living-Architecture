//! The relationships between things, each with the rule that found it.

use super::names::{Names, Place};
use super::structure::{is_test, PROJECT};
use super::{Facts, LinkStats, Linked};
use crate::project::App;
use crate::resolve::{ModuleResolver, Target};
use crate::lang::typescript::join_route;
use crate::{CallRule, Endpoint, FileFacts, SqlOp};
use la_graph::{Certainty, EdgeKind, Evidence, GraphBuilder, Node, NodeKind};
use std::collections::{HashMap, HashSet};

const MAX_SAMPLES: usize = 20;

/// Packages that stand for a system outside the project.
const EXTERNAL_SERVICES: [(&str, &str, &str); 14] = [
    ("nodemailer", "smtp", "Email server (SMTP)"),
    ("ioredis", "redis", "Redis"),
    ("redis", "redis", "Redis"),
    ("bullmq", "redis", "Redis"),
    ("@aws-sdk/client-s3", "s3", "Object storage (S3)"),
    ("minio", "s3", "Object storage (S3)"),
    ("@whiskeysockets/baileys", "whatsapp", "WhatsApp"),
    ("whatsapp-web.js", "whatsapp", "WhatsApp"),
    ("openai", "openai", "OpenAI API"),
    ("@anthropic-ai/sdk", "anthropic", "Claude API"),
    ("firebase-admin", "firebase", "Firebase"),
    ("expo-server-sdk", "expo-push", "Expo push service"),
    ("stripe", "stripe", "Stripe"),
    ("electron-updater", "updates", "App update server"),
];

pub fn file_id(path: &str) -> String {
    format!("file:{path}")
}

pub fn symbol_id(path: &str, symbol: &str) -> String {
    format!("sym:{path}#{symbol}")
}

/// A fact's scope as a node: its symbol, or the file when it sits at the top level.
fn scope_id(path: &str, scope: &str) -> String {
    if scope.is_empty() { file_id(path) } else { symbol_id(path, scope) }
}

fn evidence(file: &str, line: u32, rule: &str) -> Evidence {
    Evidence { file: file.to_owned(), line, rule: rule.to_owned() }
}

struct Route {
    app: String,
    id: String,
    segments: Vec<String>,
}

pub struct Linker<'a> {
    pub(super) facts: &'a Facts,
    pub(super) apps: &'a [App],
    modules: &'a ModuleResolver<'a>,
    names: Names<'a>,
    pub(super) graph: GraphBuilder,
    pub(super) stats: LinkStats,
    /// Prisma models by lower-case name; client properties differ only in case.
    pub(super) models: HashMap<String, Vec<String>>,
}

impl<'a> Linker<'a> {
    pub fn new(facts: &'a Facts, apps: &'a [App], modules: &'a ModuleResolver<'a>) -> Self {
        Self {
            facts,
            apps,
            modules,
            names: Names::new(facts, modules),
            graph: GraphBuilder::default(),
            stats: LinkStats::default(),
            models: HashMap::new(),
        }
    }

    pub fn finish(self) -> Linked {
        Linked { graph: self.graph.build(), stats: self.stats }
    }

    pub fn add_imports(&mut self) {
        let facts = self.facts;
        for (path, f) in facts {
            let from = file_id(path);
            for i in f.imports.iter().filter(|i| !i.spec.is_empty()) {
                self.stats.imports += 1;
                let e = evidence(path, i.line, if i.reexport { "re-export" } else { "import" });
                match self.modules.resolve(path, &i.spec) {
                    Target::File(to) => {
                        self.graph.add_edge(&from, &file_id(&to), EdgeKind::DependsOn, Certainty::Verified, e);
                    }
                    Target::App(to) => {
                        self.graph.add_edge(&from, &to, EdgeKind::DependsOn, Certainty::Verified, e);
                    }
                    Target::External(package) => self.external(&from, &package, path, i.line),
                    // Styles, images and files a framework generates are no part of the map.
                    Target::Missing if is_asset(&i.spec) => self.stats.asset_imports += 1,
                    Target::Missing => {
                        self.stats.missing_imports += 1;
                        if self.stats.missing_import_samples.len() < MAX_SAMPLES {
                            self.stats.missing_import_samples.push(format!("{path}:{} {}", i.line, i.spec));
                        }
                    }
                }
            }
        }
    }

    /// The import is a fact; that the package means a remote system is our reading of it.
    fn external(&mut self, from: &str, package: &str, path: &str, line: u32) {
        if is_test(path) {
            return;
        }
        let Some((_, key, name)) = EXTERNAL_SERVICES.iter().find(|(p, ..)| *p == package) else { return };
        let id = format!("ext:{key}");
        self.graph.add_node(Node::new(&id, NodeKind::ExternalService, *name, Some(PROJECT)));
        self.graph.add_edge(from, &id, EdgeKind::CommunicatesWith, Certainty::Inferred, evidence(path, line, "sdk-import"));
    }

    pub fn add_heritage_and_injection(&mut self) {
        let facts = self.facts;
        for (path, f) in facts {
            for h in &f.heritage {
                if let Some((file, symbol)) = self.names.local(path, &h.target) {
                    let kind = if h.implements { EdgeKind::Implements } else { EdgeKind::Extends };
                    self.graph.add_edge(&symbol_id(path, &h.class), &symbol_id(&file, &symbol), kind, Certainty::Verified, evidence(path, h.line, "heritage"));
                }
            }
            for b in f.bindings.iter().filter(|b| b.injected) {
                let target = b.ty.as_deref().and_then(|t| self.names.local(path, t));
                if let Some((file, symbol)) = target {
                    self.graph.add_edge(&symbol_id(path, &b.owner), &symbol_id(&file, &symbol), EdgeKind::DependsOn, Certainty::Verified, evidence(path, b.line, "constructor-injection"));
                }
            }
        }
    }

    pub fn add_calls(&mut self) {
        let facts = self.facts;
        for (path, f) in facts {
            for c in &f.calls {
                self.stats.calls += 1;
                let Some(to) = self.names.callee(path, &c.scope, &c.callee) else { continue };
                self.stats.calls_resolved += 1;
                let rule = match c.rule {
                    CallRule::Call => "call",
                    CallRule::New => "constructs",
                    CallRule::Jsx => "renders",
                };
                self.graph.add_edge(&scope_id(path, &c.scope), &place_id(&to), EdgeKind::Calls, Certainty::Verified, evidence(path, c.line, rule));
            }
        }
    }

    pub fn add_data_access(&mut self) {
        let facts = self.facts;
        for (path, f) in facts {
            for op in &f.db_ops {
                let Some([table]) = self.models.get(&op.model.to_lowercase()).map(Vec::as_slice) else { continue };
                let class = op.scope.split('.').next().unwrap_or("");
                let ty = [op.scope.as_str(), class].iter().find_map(|o| self.names.binding(path, o, &op.receiver)).flatten();
                // Known by its declared type, or only by what the variable is called.
                let (certainty, rule) = if ty.is_some_and(|t| t.contains("Prisma")) {
                    (Certainty::Verified, "prisma-client")
                } else {
                    (Certainty::Inferred, "prisma-client-by-name")
                };
                let kind = if op.write { EdgeKind::WritesTo } else { EdgeKind::ReadsFrom };
                self.graph.add_edge(&scope_id(path, &op.scope), table, kind, certainty, evidence(path, op.line, rule));
            }
            for s in &f.sql {
                let own = self.app_of(path).map(|a| format!("table:sql:{}/{}", a.dir, s.table)).filter(|id| self.graph.contains(id));
                let shared = || match self.models.get(&s.table.to_lowercase()).map(Vec::as_slice) {
                    Some([only]) if only.ends_with(&format!("/{}", s.table)) => Some(only.clone()),
                    _ => None,
                };
                let Some(table) = own.or_else(shared) else { continue };
                let kind = if s.op == SqlOp::Read { EdgeKind::ReadsFrom } else { EdgeKind::WritesTo };
                self.graph.add_edge(&scope_id(path, &s.scope), &table, kind, Certainty::Inferred, evidence(path, s.line, "sql-text"));
            }
        }
    }

    /// Routes a controller serves because a class it extends declares them: the file that
    /// declares each, the controller's own line, and the route at the controller's address.
    fn inherited_routes(&self, path: &str, f: &FileFacts) -> Vec<(String, u32, Endpoint)> {
        let mut found = Vec::new();
        for c in &f.controllers {
            for (file, class) in self.names.bases(path, &c.class) {
                let Some(base) = self.facts.get(&file) else { continue };
                for r in &base.base_routes {
                    let Some((owner, method)) = r.handler.split_once('.') else { continue };
                    // A method written again in the controller replaces the inherited one, route included.
                    if owner != class || self.names.has(path, &format!("{}.{method}", c.class)) {
                        continue;
                    }
                    found.extend(c.paths.iter().map(|p| (file.clone(), c.line, Endpoint { path: join_route(p, &r.path), ..r.clone() })));
                }
            }
        }
        found
    }

    pub fn add_http(&mut self) {
        let facts = self.facts;
        let mut routes: HashMap<(String, usize), Vec<Route>> = HashMap::new();
        for (path, f) in facts.iter().filter(|(p, _)| !is_test(p)) {
            let app = self.app_of(path).map_or("", |a| a.dir.as_str()).to_owned();
            let own = f.endpoints.iter().map(|e| (path.clone(), e.line, e.clone()));
            for (declared_in, line, e) in own.chain(self.inherited_routes(path, f)) {
                let label = format!("{} {}", e.method, e.path);
                let id = format!("api:{app}/{label}");
                let node = Node::new(&id, NodeKind::ApiEndpoint, &label, Some(&file_id(path)));
                self.graph.add_node(node.at(path, Some(line), None).with_tech(Some("HTTP endpoint".into())));
                self.graph.add_edge(&id, &symbol_id(&declared_in, &e.handler), EdgeKind::Calls, Certainty::Verified, evidence(&declared_in, e.line, "route-decorator"));
                self.stats.endpoints += 1;
                let segments: Vec<String> = segments(&e.path);
                routes.entry((e.method, segments.len())).or_default().push(Route { app: app.clone(), id, segments });
            }
        }
        for (path, f) in facts.iter().filter(|(p, _)| !is_test(p)) {
            let app = self.app_of(path).map_or("", |a| a.dir.as_str()).to_owned();
            for c in &f.http_calls {
                self.stats.http_calls += 1;
                let wanted = segments(&c.path);
                let candidates = [c.method.as_str(), "ALL"].into_iter().filter_map(|m| routes.get(&(m.to_owned(), wanted.len()))).flatten();
                let mut hits: Vec<(usize, &Route)> =
                    candidates.filter(|r| r.app != app).filter_map(|r| Some((similarity(&r.segments, &wanted)?, r))).collect();
                hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
                let best = hits.first().map_or(0, |h| h.0);
                match hits.iter().filter(|h| h.0 == best).count() {
                    0 => {}
                    1 => {
                        self.stats.http_calls_matched += 1;
                        self.graph.add_edge(&scope_id(path, &c.scope), &hits[0].1.id, EdgeKind::CommunicatesWith, Certainty::Inferred, evidence(path, c.line, "http-path-match"));
                    }
                    // Two routes fit equally well: guessing would put a false line on the map.
                    _ => self.stats.http_calls_ambiguous += 1,
                }
            }
        }
    }

    pub fn add_messages(&mut self) {
        let facts = self.facts;
        let mut handlers: HashMap<&str, Vec<String>> = HashMap::new();
        for (path, f) in facts.iter().filter(|(p, _)| !is_test(p)) {
            let symbols: HashSet<&str> = f.symbols.iter().map(|s| s.path.as_str()).collect();
            for m in f.messages.iter().filter(|m| m.handles) {
                let method = format!("{}.handle", m.scope);
                let scope = if symbols.contains(method.as_str()) { &method } else { &m.scope };
                handlers.entry(&m.name).or_default().push(scope_id(path, scope));
            }
        }
        for (path, f) in facts.iter().filter(|(p, _)| !is_test(p)) {
            for m in f.messages.iter().filter(|m| !m.handles) {
                self.stats.messages_sent += 1;
                let Some(targets) = handlers.get(m.name.as_str()) else { continue };
                self.stats.messages_matched += 1;
                for to in targets {
                    self.graph.add_edge(&scope_id(path, &m.scope), to, EdgeKind::CommunicatesWith, Certainty::Inferred, evidence(path, m.line, "message-name"));
                }
            }
        }
    }
}

fn is_asset(spec: &str) -> bool {
    const ASSETS: [&str; 9] = [".css", ".scss", ".svg", ".png", ".jpg", ".json", ".html", ".astro", ".wasm"];
    let spec = spec.split('?').next().unwrap_or(spec);
    ASSETS.iter().any(|e| spec.ends_with(e)) || spec.contains("/+types/")
}

fn place_id((file, symbol): &Place) -> String {
    if symbol == "*" { file_id(file) } else { symbol_id(file, symbol) }
}

fn segments(path: &str) -> Vec<String> {
    path.split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// How many literal segments agree; `None` when the paths cannot be the same route.
fn similarity(route: &[String], call: &[String]) -> Option<usize> {
    let mut literal = 0;
    for (r, c) in route.iter().zip(call) {
        match (r.starts_with(':'), c.contains(":x")) {
            (true, _) => {}
            (false, true) => return None,
            (false, false) if r == c => literal += 1,
            _ => return None,
        }
    }
    (literal > 0).then_some(literal)
}
