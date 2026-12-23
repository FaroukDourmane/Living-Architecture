//! The parts of the graph that come from where things are: applications, folders, files,
//! symbols, databases and containers.

use super::builder::{file_id, symbol_id, Linker};
use crate::project::App;
use crate::resolve::{parent, within};
use crate::{compose, SqlOp};
use la_graph::{Certainty, EdgeKind, Evidence, Node, NodeKind};
use std::collections::BTreeMap;

pub const PROJECT: &str = "project";

/// Folders that only hold an application's sources; a box for them would say nothing.
const SOURCE_ROOTS: [&str; 2] = ["src", "app"];

pub fn is_test(path: &str) -> bool {
    const MARKS: [&str; 9] =
        [".spec.", ".test.", ".stories.", "/__tests__/", "/__mocks__/", "/e2e/", "/testing/", "-test-kit.", "/tests/"];
    MARKS.iter().any(|m| path.contains(m))
}

impl Linker<'_> {
    pub fn app_of(&self, path: &str) -> Option<&App> {
        self.apps.iter().filter(|a| within(path, &a.dir)).max_by_key(|a| a.dir.len())
    }

    pub fn add_structure(&mut self, name: &str, manifests: &BTreeMap<String, String>) {
        self.graph.add_node(Node::new(PROJECT, NodeKind::Project, name, None));
        for app in self.apps {
            let label = if app.dir.is_empty() { &app.package } else { &app.dir };
            self.graph.add_node(
                Node::new(&app.id, app.kind, label, Some(PROJECT))
                    .at(&app.manifest, None, None)
                    .with_tech(app.tech.clone())
                    .described(app.description.clone()),
            );
        }
        let facts = self.facts;
        for (path, f) in facts {
            if path.ends_with(".prisma") {
                continue;
            }
            let folder = self.folder(parent(path));
            let test = is_test(path);
            let name = path.rsplit('/').next().unwrap_or(path);
            let id = file_id(path);
            self.graph.add_node(
                Node::new(&id, NodeKind::File, name, Some(&folder)).at(path, None, None).described(f.doc.clone()).test(test),
            );
            for s in &f.symbols {
                let owner = s.parent().map(|p| symbol_id(path, p)).filter(|p| self.graph.contains(p)).unwrap_or_else(|| id.clone());
                self.graph.add_node(
                    Node::new(symbol_id(path, &s.path), s.kind, s.name(), Some(&owner))
                        .at(path, Some(s.line), Some(s.end_line))
                        .with_tech(s.tech.clone())
                        .described(s.doc.clone())
                        .test(test),
                );
            }
            self.stats.symbols += f.symbols.len();
            self.stats.routes_unread += f.unread_routes;
            self.stats.files_with_syntax_errors += usize::from(f.has_errors);
        }
        self.stats.files = facts.len();
        for (path, content) in manifests.iter().filter(|(p, _)| compose::is_compose(p)) {
            let apps = self.apps;
            compose::add(&mut self.graph, PROJECT, path, content, |dir| apps.iter().find(|a| a.dir == dir).map(|a| a.id.clone()));
        }
    }

    /// The box for a folder, created with its ancestors on first use.
    fn folder(&mut self, dir: &str) -> String {
        if let Some(app) = self.apps.iter().find(|a| a.dir == dir) {
            return app.id.clone();
        }
        if dir.is_empty() {
            return PROJECT.to_owned();
        }
        let (above, name) = dir.rsplit_once('/').unwrap_or(("", dir));
        let up = self.folder(above);
        let in_app = self.apps.iter().any(|a| a.dir == above);
        if in_app && SOURCE_ROOTS.contains(&name) {
            return up;
        }
        let id = format!("dir:{dir}");
        self.graph.add_node(Node::new(&id, NodeKind::Module, name, Some(&up)).at(dir, None, None).test(is_test(&format!("/{dir}/"))));
        id
    }

    pub fn add_databases(&mut self, manifests: &BTreeMap<String, String>) {
        self.add_prisma(manifests);
        self.add_embedded_sql();
    }

    fn add_prisma(&mut self, manifests: &BTreeMap<String, String>) {
        let facts = self.facts;
        let mut by_app: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for (path, _) in facts.iter().filter(|(p, f)| p.ends_with(".prisma") && !f.symbols.is_empty()) {
            let dir = self.app_of(path).map_or("", |a| a.dir.as_str()).to_owned();
            by_app.entry(dir).or_default().push(path);
        }
        for (app, paths) in by_app {
            let provider = manifests
                .iter()
                .filter(|(p, _)| p.ends_with("schema.prisma") && within(p, &app))
                .find_map(|(_, text)| {
                    let after = &text[text.find("datasource")?..];
                    after.lines().find(|l| l.trim().starts_with("provider"))?.split('"').nth(1)
                });
            let name = match provider {
                Some("postgresql") => "PostgreSQL",
                Some("sqlite") => "SQLite",
                Some("mysql") => "MySQL",
                _ => "Database",
            };
            let db = format!("db:{app}");
            self.graph.add_node(Node::new(&db, NodeKind::Database, name, Some(PROJECT)).with_tech(Some(format!("Prisma schema in {app}"))));
            let common = common_dir(&paths);
            for path in &paths {
                let owner = self.table_group(&db, &common, parent(path));
                for s in &facts[*path].symbols {
                    let id = format!("table:{app}/{}", s.path);
                    self.graph.add_node(
                        Node::new(&id, NodeKind::Table, &s.path, Some(&owner))
                            .at(path, Some(s.line), Some(s.end_line))
                            .with_tech(s.tech.clone())
                            .described(s.doc.clone()),
                    );
                    self.models.entry(s.path.to_lowercase()).or_default().push(id);
                    self.stats.tables += 1;
                }
            }
            for path in &paths {
                for r in &facts[*path].relations {
                    let evidence = Evidence { file: (*path).to_owned(), line: r.line, rule: "foreign-key".into() };
                    let (from, to) = (format!("table:{app}/{}", r.from), format!("table:{app}/{}", r.to));
                    self.graph.add_edge(&from, &to, EdgeKind::DependsOn, Certainty::Verified, evidence);
                }
            }
        }
    }

    fn table_group(&mut self, db: &str, common: &str, dir: &str) -> String {
        if dir.len() <= common.len() {
            return db.to_owned();
        }
        let (above, name) = dir.rsplit_once('/').unwrap_or(("", dir));
        let up = self.table_group(db, common, above);
        let id = format!("tables:{dir}");
        self.graph.add_node(Node::new(&id, NodeKind::Module, name, Some(&up)).at(dir, None, None).with_tech(Some("Table group".into())));
        id
    }

    /// Tables an application creates in its own SQL.
    fn add_embedded_sql(&mut self) {
        let facts = self.facts;
        for (path, f) in facts.iter().filter(|(p, _)| !is_test(p)) {
            for s in f.sql.iter().filter(|s| s.op == SqlOp::Create) {
                let Some(app) = self.app_of(path) else { continue };
                let sqlite = app.dependencies.iter().any(|d| d.contains("sqlite"));
                let kind = if sqlite { "SQLite" } else { "SQL database" };
                let (label, dir) = (format!("{kind} ({})", app.dir), app.dir.clone());
                let db = format!("db:sql:{dir}");
                self.graph.add_node(Node::new(&db, NodeKind::Database, label, Some(PROJECT)).with_tech(Some("Tables created in code".into())));
                let id = format!("table:sql:{dir}/{}", s.table);
                if !self.graph.contains(&id) {
                    self.stats.tables += 1;
                }
                self.graph.add_node(
                    Node::new(&id, NodeKind::Table, &s.table, Some(&db)).at(path, Some(s.line), None).with_tech(Some("SQL table".into())),
                );
            }
        }
    }
}

fn common_dir(paths: &[&str]) -> String {
    let mut common = parent(paths[0]).to_owned();
    while !paths.iter().all(|p| within(p, &common)) {
        common = parent(&common).to_owned();
    }
    common
}
