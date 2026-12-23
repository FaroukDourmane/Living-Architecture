use crate::{Engine, Report, Result};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Saving a file or switching a branch raises many events; wait until they stop.
const QUIET: Duration = Duration::from_millis(350);
const LONGEST_WAIT: Duration = Duration::from_secs(3);
/// Folders that usually hold downloads and build output, where thousands of files change at once.
const IGNORED: [&str; 8] = ["node_modules", "target", "dist", "build", ".turbo", ".cache", "coverage", "worktrees"];

/// Watching stops when this is dropped.
pub struct WatchHandle {
    _watcher: RecommendedWatcher,
}

/// Refreshes the engine whenever the working tree, HEAD or the index moves, on a thread of
/// its own, and hands each outcome to `on_refresh`.
pub fn watch(engine: Arc<Engine>, on_refresh: impl Fn(Result<Report>) + Send + 'static) -> Result<WatchHandle> {
    let (send, receive) = channel::<()>();
    let root = engine.repo().root().to_path_buf();
    let git = engine.repo().git_dir()?;
    let scope = Scope::new(&root, &git, engine.snapshot().files.iter());
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        // An error can mean lost events (a full buffer), so it asks for a refresh too.
        let relevant = event.map_or(true, |e| e.need_rescan() || (!e.kind.is_access() && e.paths.iter().any(|p| scope.matters(p))));
        if relevant {
            // The receiver is gone only when the app is closing.
            let _ = send.send(());
        }
    })?;
    watcher.watch(&root, RecursiveMode::Recursive)?;
    // A linked worktree keeps its Git directory elsewhere.
    if !git.starts_with(&root) {
        watcher.watch(&git, RecursiveMode::NonRecursive)?;
    }
    std::thread::spawn(move || {
        // What was saved between the first reading and now raised no event.
        on_refresh(engine.refresh());
        while receive.recv().is_ok() {
            let first = Instant::now();
            while first.elapsed() < LONGEST_WAIT {
                match receive.recv_timeout(QUIET) {
                    Ok(()) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            on_refresh(engine.refresh());
        }
    });
    Ok(WatchHandle { _watcher: watcher })
}

struct Scope {
    root: PathBuf,
    git_dir: PathBuf,
    /// Folders with an ignored name that hold files of the project all the same.
    kept: HashSet<String>,
}

impl Scope {
    fn new<'a>(root: &Path, git_dir: &Path, files: impl Iterator<Item = &'a String>) -> Self {
        let kept = files.filter_map(|f| ignored_part(f)).map(str::to_owned).collect();
        Self { root: root.to_path_buf(), git_dir: git_dir.to_path_buf(), kept }
    }

    fn matters(&self, path: &Path) -> bool {
        if let Ok(inside) = path.strip_prefix(&self.git_dir) {
            return ["HEAD", "index", "logs/HEAD"].iter().any(|f| inside == Path::new(f));
        }
        // Names above the repository say nothing about what is in it.
        let Ok(inside) = path.strip_prefix(&self.root) else { return false };
        let inside = inside.to_string_lossy().replace('\\', "/");
        !inside.split('/').any(|p| p == ".git") && ignored_part(&inside).is_none_or(|p| self.kept.contains(p))
    }
}

/// The path up to its first folder with an ignored name.
fn ignored_part(path: &str) -> Option<&str> {
    let mut end = 0;
    for part in path.split('/') {
        end += part.len();
        if IGNORED.contains(&part) {
            return Some(&path[..end]);
        }
        end += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sources_and_the_git_head_wake_the_engine() {
        let files = ["app/coverage/report.ts".to_owned()];
        let scope = Scope::new(Path::new("/build/r"), Path::new("/build/r/.git"), files.iter());
        let matters = |p: &str| scope.matters(&Path::new("/build/r").join(p));
        assert!(matters("a/b.ts"), "a folder above the repository has an ignored name");
        assert!(matters(".git/HEAD") && matters(".git/logs/HEAD"));
        assert!(matters("app/coverage/other.ts"), "the project keeps files here");
        assert!(!matters("coverage/other.ts"));
        assert!(!matters(".git/objects/ab/cd"));
        assert!(!matters("a/node_modules/x.js"));
    }
}
