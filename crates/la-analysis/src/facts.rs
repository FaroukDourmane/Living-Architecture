use la_graph::NodeKind;
use serde::{Deserialize, Serialize};

/// What one file states on its own. Names are as written; nothing is resolved yet.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileFacts {
    pub imports: Vec<Import>,
    pub symbols: Vec<Symbol>,
    pub calls: Vec<Call>,
    pub heritage: Vec<Heritage>,
    pub bindings: Vec<Binding>,
    pub endpoints: Vec<Endpoint>,
    /// Where each controller class is mounted.
    pub controllers: Vec<Controller>,
    /// Routes on a class that is no controller itself; the controllers extending it serve them.
    pub base_routes: Vec<Endpoint>,
    /// Routes whose path is not written out where they are declared.
    pub unread_routes: usize,
    pub db_ops: Vec<DbOp>,
    pub http_calls: Vec<HttpCall>,
    pub messages: Vec<Message>,
    pub sql: Vec<SqlRef>,
    pub relations: Vec<Relation>,
    /// The file's opening doc comment.
    pub doc: Option<String>,
    /// The parser met syntax it could not read; the facts may be incomplete.
    pub has_errors: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Import {
    /// The module as written; empty when a file re-exports its own names (`export default x`).
    pub spec: String,
    /// (name in the source module, local name). `*` is the whole module, `default` its default.
    pub names: Vec<(String, String)>,
    pub line: u32,
    pub reexport: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    /// Unique in the file: `Class.method`, `function`.
    pub path: String,
    pub kind: NodeKind,
    pub line: u32,
    pub end_line: u32,
    pub doc: Option<String>,
    pub tech: Option<String>,
}

impl Symbol {
    pub fn parent(&self) -> Option<&str> {
        self.path.rsplit_once('.').map(|(p, _)| p)
    }
    pub fn name(&self) -> &str {
        self.path.rsplit_once('.').map_or(&self.path, |(_, n)| n)
    }
}

/// `scope` fields name the symbol a fact sits in; empty means the file's top level.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Call {
    pub scope: String,
    pub callee: Callee,
    pub line: u32,
    pub rule: CallRule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallRule {
    Call,
    New,
    Jsx,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Callee {
    /// `name()`
    Name(String),
    /// `root.a.b.method()`; the root is `this`/`self` or a variable.
    Member { root: Root, fields: Vec<String>, method: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Root {
    This,
    Name(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heritage {
    pub class: String,
    pub target: String,
    pub implements: bool,
    pub line: u32,
}

/// A name with a type: a field of a class or interface, a parameter, a local variable.
/// `ty` is `None` when the type is unknown, which still matters: it shadows outer names.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Binding {
    pub owner: String,
    pub name: String,
    pub ty: Option<String>,
    pub line: u32,
    /// Received through the constructor.
    pub injected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Controller {
    pub class: String,
    pub paths: Vec<String>,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Endpoint {
    pub method: String,
    pub path: String,
    pub handler: String,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbOp {
    pub scope: String,
    pub receiver: String,
    pub model: String,
    pub op: String,
    pub write: bool,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpCall {
    pub scope: String,
    pub method: String,
    pub path: String,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub scope: String,
    pub name: String,
    pub handles: bool,
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SqlOp {
    Create,
    Read,
    Write,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SqlRef {
    pub scope: String,
    pub table: String,
    pub op: SqlOp,
    pub line: u32,
}

/// A table that refers to another in a schema file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    pub from: String,
    pub to: String,
    pub line: u32,
}
