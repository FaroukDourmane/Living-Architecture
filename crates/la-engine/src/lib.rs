//! Keeps one repository's architecture graph up to date and answers questions about it.

mod impact;
mod inspect;
mod records;
mod watch;

pub use impact::{Affected, Impact};
pub use inspect::{Inspection, Neighbour, SearchHit, SourceExcerpt};
pub use watch::{watch, WatchHandle};

use la_analysis::{analyze, analyzer_for, is_manifest, link, FileFacts, LinkStats};
use la_git::{Change, Commit, Head, Repo};
use la_graph::{Graph, NodeKind, TraceStep, View, ViewOptions};
use la_knowledge::Knowledge;
use la_store::Store;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Instant;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Git(#[from] la_git::GitError),
    #[error(transparent)]
    Store(#[from] la_store::StoreError),
    #[error(transparent)]
    Record(#[from] la_knowledge::EditError),
    #[error("could not watch the repository: {0}")]
    Watch(#[from] notify::Error),
    #[error("could not start the analysis workers: {0}")]
    Workers(#[from] rayon::ThreadPoolBuildError),
    #[error("nothing in the graph has the id {0}")]
    UnknownNode(String),
    #[error("{0} is not a file of this repository")]
    UnknownFile(String),
    #[error("could not read {path}: {source}")]
    Read { path: String, source: std::io::Error },
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Files above this size are data or build output, not source a person reads.
const MAX_SOURCE_BYTES: u64 = 1_500_000;
/// Leaves processor and memory for the developer's other tools.
const MAX_WORKERS: usize = 6;
/// Parsed files are walked by functions that call themselves once per level.
const WORKER_STACK_BYTES: usize = 32 * 1024 * 1024;
const MAX_LISTED_CHANGES: usize = 100;
const HISTORY_LIMIT: usize = 25;
const TRACE_DEPTH: usize = 3;

struct FileEntry {
    stamp: String,
    hash: String,
    facts: Arc<FileFacts>,
}

/// One consistent picture of the repository. Readers keep theirs while the next is built.
pub struct Snapshot {
    pub graph: Arc<Graph>,
    pub stats: LinkStats,
    pub knowledge: Knowledge,
    pub head: Head,
    pub changes: Vec<Change>,
    files: HashSet<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub files_read: usize,
    pub files_parsed: usize,
    pub files_removed: usize,
    pub scan_ms: u128,
    pub link_ms: u128,
    pub total_ms: u128,
    /// Nothing in the graph moved.
    pub unchanged: bool,
    pub architecture: ArchitectureChange,
}

/// The difference between two pictures of the architecture.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ArchitectureChange {
    pub added_nodes: Vec<String>,
    pub removed_nodes: Vec<String>,
    pub added_edges: Vec<(String, String)>,
    pub removed_edges: Vec<(String, String)>,
    /// Changes beyond the listed ones.
    pub not_listed: usize,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub name: String,
    pub root: String,
    pub head: Head,
    pub changes: Vec<Change>,
    pub stats: LinkStats,
    pub nodes: usize,
    pub edges: usize,
    pub inferred_edges: usize,
    pub knowledge_problems: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Child {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub has_children: bool,
}

struct Working {
    entries: BTreeMap<String, FileEntry>,
    manifests: BTreeMap<String, String>,
    store: Store,
    /// Files whose cached row is not up to date.
    unsaved: BTreeSet<String>,
    /// The graph on show is older than `entries`; stays set when a refresh fails half-way.
    stale: bool,
}

enum Scanned {
    /// Listed by Git but not on disk, too large, or no plain file.
    Gone(String),
    /// Moved since last time; the flag tells whether it had to be parsed.
    Moved(String, FileEntry, bool),
}

pub struct Engine {
    repo: Repo,
    name: String,
    knowledge_dir: PathBuf,
    workers: rayon::ThreadPool,
    working: Mutex<Working>,
    current: RwLock<Arc<Snapshot>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // The data is a cache rebuilt on every refresh, so a panic elsewhere does not spoil it.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    /// Opens a repository and analyzes it. `data_dir` holds the cache, `knowledge_dir` one
    /// folder of records per project.
    pub fn open(path: &Path, data_dir: &Path, knowledge_dir: &Path) -> Result<(Self, Report)> {
        let repo = Repo::open(path)?;
        let name = repo.root().file_name().map_or_else(|| "project".into(), |n| n.to_string_lossy().into_owned());
        let key = blake3::hash(repo.root().to_string_lossy().to_lowercase().as_bytes()).to_hex();
        let store = Store::open(&data_dir.join(format!("{}-{}.db", name.to_lowercase(), &key[..12])))?;
        let entries = store
            .load()?
            .into_iter()
            .map(|f| (f.path, FileEntry { stamp: f.stamp, hash: f.hash, facts: Arc::new(f.facts) }))
            .collect();
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        let workers = rayon::ThreadPoolBuilder::new().num_threads(cores.saturating_sub(2).clamp(1, MAX_WORKERS)).stack_size(WORKER_STACK_BYTES).build()?;
        let empty = Snapshot {
            graph: Arc::new(la_graph::GraphBuilder::default().build()),
            stats: LinkStats::default(),
            knowledge: Knowledge::default(),
            head: Head { branch: None, commit: None },
            changes: Vec::new(),
            files: HashSet::new(),
        };
        let engine = Self {
            knowledge_dir: knowledge_dir.join(name.to_lowercase()),
            repo,
            name,
            workers,
            working: Mutex::new(Working { entries, manifests: BTreeMap::new(), store, unsaved: BTreeSet::new(), stale: true }),
            current: RwLock::new(Arc::new(empty)),
        };
        let mut report = engine.refresh()?;
        // Everything is new on opening; that is not a change to the architecture.
        report.architecture = ArchitectureChange::default();
        Ok((engine, report))
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.current.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn repo(&self) -> &Repo {
        &self.repo
    }

    /// Brings the graph in line with the working tree. Only files that changed are parsed.
    pub fn refresh(&self) -> Result<Report> {
        let started = Instant::now();
        let mut working = lock(&self.working);
        let files = self.repo.files()?;
        let (scan, manifests) = self.scan(&working.entries, &files);
        let present: HashSet<&str> = files.iter().map(String::as_str).collect();
        let mut removed: Vec<String> = working.entries.keys().filter(|p| !present.contains(p.as_str())).cloned().collect();

        let mut report = Report::default();
        for scanned in scan {
            match scanned {
                Scanned::Gone(path) => removed.push(path),
                Scanned::Moved(path, entry, parsed) => {
                    report.files_read += 1;
                    report.files_parsed += usize::from(parsed);
                    working.stale |= parsed;
                    working.unsaved.insert(path.clone());
                    working.entries.insert(path, entry);
                }
            }
        }
        report.files_removed = removed.len();
        working.stale |= !removed.is_empty() || manifests != working.manifests;
        for path in removed {
            working.entries.remove(&path);
            working.unsaved.insert(path);
        }
        working.manifests = manifests;
        report.scan_ms = started.elapsed().as_millis();

        let linking = Instant::now();
        let before = self.snapshot();
        let (graph, stats) = if working.stale {
            let facts = working.entries.iter().map(|(p, e)| (p.clone(), e.facts.clone())).collect();
            let linked = link(&self.name, &facts, &working.manifests);
            report.architecture = compare(&before.graph, &linked.graph);
            (Some(Arc::new(linked.graph)), linked.stats)
        } else {
            (None, before.stats.clone())
        };
        report.link_ms = linking.elapsed().as_millis();
        report.unchanged = graph.is_none();
        self.publish(graph, stats, files)?;
        working.stale = false;
        save(&mut working)?;
        report.total_ms = started.elapsed().as_millis();
        Ok(report)
    }

    /// The records are read again each time: a quoted document may have changed even when no
    /// source did.
    fn publish(&self, graph: Option<Arc<Graph>>, stats: LinkStats, files: Vec<String>) -> Result<()> {
        let head = self.repo.head()?;
        let changes = self.repo.changes()?;
        let graph = graph.unwrap_or_else(|| self.snapshot().graph.clone());
        let files: HashSet<String> = files.into_iter().collect();
        let knowledge = self.load_knowledge(&graph, &files);
        let next = Snapshot { graph, stats, knowledge, head, changes, files };
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(next);
        Ok(())
    }

    fn load_knowledge(&self, graph: &Graph, files: &HashSet<String>) -> Knowledge {
        let root = self.repo.root();
        Knowledge::load(&self.knowledge_dir).checked(graph, root, |p| files.contains(p) && size_of_file(&root.join(p)).is_some())
    }

    /// Reads the files that moved since last time.
    fn scan(&self, entries: &BTreeMap<String, FileEntry>, files: &[String]) -> (Vec<Scanned>, BTreeMap<String, String>) {
        let root = self.repo.root();
        let manifests = files
            .iter()
            .filter(|p| is_manifest(p) && size_of_file(&root.join(p)).is_some())
            .filter_map(|p| Some((p.clone(), std::fs::read_to_string(root.join(p)).ok()?)))
            .collect();
        let read = |path: &String| -> Option<Scanned> {
            analyzer_for(path)?;
            // Folders such as .claude or .agents hold tools, not the project's own code.
            if path.split('/').any(|p| p.starts_with('.')) {
                return None;
            }
            let known = entries.get(path);
            let full = root.join(path);
            let Some(stamp) = stamp(&full) else { return known.map(|_| Scanned::Gone(path.clone())) };
            if known.is_some_and(|k| k.stamp == stamp) {
                return None;
            }
            // A file another program holds is read at a later refresh; its stamp still differs.
            let bytes = std::fs::read(&full).ok()?;
            let hash = blake3::hash(&bytes).to_hex().to_string();
            if let Some(k) = known.filter(|k| k.hash == hash) {
                return Some(Scanned::Moved(path.clone(), FileEntry { stamp, hash, facts: k.facts.clone() }, false));
            }
            let facts = analyze(path, &String::from_utf8_lossy(&bytes))?;
            Some(Scanned::Moved(path.clone(), FileEntry { stamp, hash, facts: Arc::new(facts) }, true))
        };
        (self.workers.install(|| files.par_iter().filter_map(read).collect()), manifests)
    }

    // ---- questions ----

    pub fn status(&self) -> Status {
        let s = self.snapshot();
        Status {
            name: self.name.clone(),
            root: self.repo.root().to_string_lossy().into_owned(),
            head: s.head.clone(),
            changes: s.changes.clone(),
            stats: s.stats.clone(),
            nodes: s.graph.nodes().len(),
            edges: s.graph.edges().len(),
            inferred_edges: s.graph.edges().iter().filter(|e| e.certainty == la_graph::Certainty::Inferred).count(),
            knowledge_problems: s.knowledge.problems.clone(),
        }
    }

    /// `keep` names a child to show even if the view is too full for it.
    pub fn view(&self, id: &str, keep: Option<&str>, options: ViewOptions) -> Result<View> {
        let s = self.snapshot();
        let keep = keep.and_then(|k| s.graph.find(k));
        Ok(s.graph.view(s.find(id)?, ViewOptions { keep, ..options }))
    }

    /// What sits directly inside a node, groups first, for the explorer.
    pub fn children(&self, id: &str) -> Result<Vec<Child>> {
        let s = self.snapshot();
        let mut children: Vec<Child> = s
            .graph
            .children_of(s.find(id)?)
            .iter()
            .map(|&c| (c, s.graph.node(c)))
            .filter(|(_, n)| !n.is_test)
            .map(|(c, n)| Child {
                id: n.id.clone(),
                name: n.name.clone(),
                kind: n.kind,
                has_children: s.graph.children_of(c).iter().any(|&g| !s.graph.node(g).is_test),
            })
            .collect();
        let leaf = |c: &Child| matches!(c.kind, NodeKind::File);
        children.sort_by_key(|c| (leaf(c), c.name.to_lowercase()));
        Ok(children)
    }

    pub fn trace(&self, id: &str) -> Result<Vec<TraceStep>> {
        let s = self.snapshot();
        Ok(s.graph.trace(s.find(id)?, TRACE_DEPTH))
    }

    /// The commits that touched a node's files.
    pub fn history(&self, id: &str) -> Result<Vec<Commit>> {
        let s = self.snapshot();
        let node = s.graph.node(s.find(id)?);
        if node.parent.is_none() {
            return Ok(self.repo.log(&[], HISTORY_LIMIT)?);
        }
        // An application is described by its manifest but made of its whole folder.
        let folder = node.id.strip_prefix("dir:").map(str::to_owned);
        match folder.or_else(|| node.path.clone()) {
            // An application may be the repository itself.
            Some(path) if path.is_empty() => Ok(self.repo.log(&[], HISTORY_LIMIT)?),
            Some(path) => Ok(self.repo.log(&[path], HISTORY_LIMIT)?),
            None => Ok(Vec::new()),
        }
    }
}

/// The size of a plain file. A link is none: it may lead outside the repository.
fn size_of_file(path: &Path) -> Option<u64> {
    std::fs::symlink_metadata(path).ok().filter(std::fs::Metadata::is_file).map(|m| m.len())
}

/// Tells one state of a source file from another without reading it.
fn stamp(path: &Path) -> Option<String> {
    let size = size_of_file(path).filter(|s| *s <= MAX_SOURCE_BYTES)?;
    let modified = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{modified}:{size}"))
}

fn save(working: &mut Working) -> Result<()> {
    if working.unsaved.is_empty() {
        return Ok(());
    }
    let Working { entries, store, unsaved, .. } = working;
    let rows: Vec<(&str, &str, &str, &FileFacts)> = unsaved
        .iter()
        .filter_map(|p| entries.get(p).map(|e| (p.as_str(), e.stamp.as_str(), e.hash.as_str(), e.facts.as_ref())))
        .collect();
    let removed: Vec<String> = unsaved.iter().filter(|p| !entries.contains_key(*p)).cloned().collect();
    store.save(&rows, &removed)?;
    unsaved.clear();
    Ok(())
}

impl Snapshot {
    pub fn find(&self, id: &str) -> Result<u32> {
        self.graph.find(id).ok_or_else(|| EngineError::UnknownNode(id.to_owned()))
    }
}

fn compare(before: &Graph, after: &Graph) -> ArchitectureChange {
    fn edges(g: &Graph) -> HashMap<(&str, &str), ()> {
        g.edges().iter().map(|e| ((g.node(e.from).id.as_str(), g.node(e.to).id.as_str()), ())).collect()
    }
    let mut change = ArchitectureChange {
        added_nodes: after.nodes().iter().filter(|n| before.find(&n.id).is_none()).map(|n| n.id.clone()).collect(),
        removed_nodes: before.nodes().iter().filter(|n| after.find(&n.id).is_none()).map(|n| n.id.clone()).collect(),
        ..ArchitectureChange::default()
    };
    let (old, new) = (edges(before), edges(after));
    let missing = |a: &HashMap<(&str, &str), ()>, b: &HashMap<(&str, &str), ()>| {
        let mut list: Vec<(String, String)> =
            a.keys().filter(|k| !b.contains_key(*k)).map(|(f, t)| ((*f).to_owned(), (*t).to_owned())).collect();
        list.sort();
        list
    };
    change.added_edges = missing(&new, &old);
    change.removed_edges = missing(&old, &new);
    let total = |c: &ArchitectureChange| c.added_nodes.len() + c.removed_nodes.len() + c.added_edges.len() + c.removed_edges.len();
    let all = total(&change);
    change.added_nodes.truncate(MAX_LISTED_CHANGES);
    change.removed_nodes.truncate(MAX_LISTED_CHANGES);
    change.added_edges.truncate(MAX_LISTED_CHANGES);
    change.removed_edges.truncate(MAX_LISTED_CHANGES);
    change.not_listed = all - total(&change);
    change
}
