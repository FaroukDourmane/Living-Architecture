//! Read-only access to a Git repository through the `git` command.
//!
//! Every call goes through [`Repo::run`], which takes no optional locks, and only reading
//! subcommands are used: nothing here can change the repository or its history. A repository's
//! own settings can name programs for Git to run; those are switched off.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("could not start git: {0}")]
    Start(#[from] std::io::Error),
    #[error("git {command} failed: {message}")]
    Failed { command: String, message: String },
}

pub type Result<T> = std::result::Result<T, GitError>;

#[derive(Debug, Clone, Serialize)]
pub struct Commit {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: String,
    pub old_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Head {
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    pub commit: Option<Commit>,
}

#[derive(Debug, Clone)]
pub struct Repo {
    root: PathBuf,
    /// Settings that keep the repository's own configuration from starting programs.
    safe: Vec<(String, &'static str)>,
}

const FORMAT: &str = "--format=%H%x1f%an%x1f%aI%x1f%s";

impl Repo {
    /// Opens the repository that contains `path`.
    pub fn open(path: &Path) -> Result<Self> {
        let probe = Self { root: path.to_path_buf(), safe: vec![("core.fsmonitor".into(), "false")] };
        let top = probe.run(&["rev-parse", "--show-toplevel"])?;
        let safe = probe.safe.iter().cloned().chain(probe.own_filters()).collect();
        Ok(Self { root: PathBuf::from(top.trim()), safe })
    }

    /// Content filters set by the repository itself, emptied. Those of the user or the
    /// machine (Git LFS, for one) are trusted and stay.
    fn own_filters(&self) -> Vec<(String, &'static str)> {
        // Git answers with an error when there is no such setting.
        let listed = self.run(&["config", "--show-scope", "--includes", "--name-only", "--get-regexp", "^filter\\."]).unwrap_or_default();
        listed
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .filter(|(scope, _)| matches!(*scope, "local" | "worktree"))
            .map(|(_, key)| (key.to_owned(), if key.ends_with(".required") { "false" } else { "" }))
            .collect()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The Git directory of this checkout (a worktree has its own).
    pub fn git_dir(&self) -> Result<PathBuf> {
        Ok(PathBuf::from(self.run(&["rev-parse", "--absolute-git-dir"])?.trim()))
    }

    /// Tracked and new files, ignored ones left out. Asking Git instead of walking the disk
    /// keeps `node_modules` and nested worktrees out of the picture.
    pub fn files(&self) -> Result<Vec<String>> {
        let out = self.run(&["ls-files", "-z", "--cached", "--others", "--exclude-standard"])?;
        let mut files: Vec<String> =
            out.split('\0').filter(|p| !p.is_empty() && !p.ends_with('/')).map(str::to_owned).collect();
        files.sort_unstable();
        files.dedup();
        Ok(files)
    }

    pub fn head(&self) -> Result<Head> {
        let branch = self.run(&["symbolic-ref", "--short", "-q", "HEAD"]).ok().map(|b| b.trim().to_owned());
        // A repository without a commit has a branch but no log.
        let commit = self.run(&["log", "-1", "--no-show-signature", FORMAT]).ok().and_then(|o| parse_log(&o).into_iter().next());
        Ok(Head { branch, commit })
    }

    /// Working-tree changes against HEAD, new files included.
    pub fn changes(&self) -> Result<Vec<Change>> {
        Ok(parse_status(&self.run(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignore-submodules=dirty"])?))
    }

    /// The latest commits that touched any of `paths` (the whole repository when empty).
    pub fn log(&self, paths: &[String], limit: usize) -> Result<Vec<Commit>> {
        // Git calls a log without any commit an error.
        if self.run(&["rev-parse", "--verify", "-q", "HEAD"]).is_err() {
            return Ok(Vec::new());
        }
        let limit = format!("-{limit}");
        let mut args = vec!["--literal-pathspecs", "log", &limit, "--no-show-signature", FORMAT, "--"];
        args.extend(paths.iter().map(String::as_str));
        Ok(parse_log(&self.run(&args)?))
    }

    fn run(&self, args: &[&str]) -> Result<String> {
        let mut command = Command::new("git");
        command.arg("--no-optional-locks").arg("-C").arg(&self.root).args(args);
        command.env("GIT_NO_LAZY_FETCH", "1").env("GIT_CONFIG_COUNT", self.safe.len().to_string());
        for (i, (key, value)) in self.safe.iter().enumerate() {
            command.env(format!("GIT_CONFIG_KEY_{i}"), key).env(format!("GIT_CONFIG_VALUE_{i}"), value);
        }
        hide_console(&mut command);
        let out = command.output()?;
        if !out.status.success() {
            return Err(GitError::Failed {
                command: args.first().copied().unwrap_or_default().to_owned(),
                message: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// Without this, every Git call flashes a console window in the desktop app.
#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
fn hide_console(_: &mut Command) {}

fn parse_log(out: &str) -> Vec<Commit> {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\u{1f}').map(str::to_owned);
            Some(Commit { hash: parts.next()?, author: parts.next()?, date: parts.next()?, subject: parts.next()? })
        })
        .collect()
}

fn parse_status(out: &str) -> Vec<Change> {
    let mut parts = out.split('\0');
    let mut changes = Vec::new();
    while let Some(entry) = parts.next() {
        let (Some(code), Some(path)) = (entry.get(..2), entry.get(3..)) else { continue };
        let kind = match code {
            c if c.contains('R') => ChangeKind::Renamed,
            c if c.contains('D') => ChangeKind::Deleted,
            "??" => ChangeKind::Added,
            c if c.contains('A') || c.contains('C') => ChangeKind::Added,
            _ => ChangeKind::Modified,
        };
        // Renames and copies carry the old path as a second entry.
        let old_path = (code.contains('R') || code.contains('C')).then(|| parts.next().map(str::to_owned)).flatten();
        changes.push(Change { kind, path: path.to_owned(), old_path });
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reads_renames_new_and_deleted_files() {
        let changes = parse_status("R  new.ts\0old.ts\0?? a b.ts\0 D gone.ts\0 M changed.ts\0");
        let seen: Vec<_> = changes.iter().map(|c| (&c.kind, c.path.as_str(), c.old_path.as_deref())).collect();
        assert_eq!(
            seen,
            [
                (&ChangeKind::Renamed, "new.ts", Some("old.ts")),
                (&ChangeKind::Added, "a b.ts", None),
                (&ChangeKind::Deleted, "gone.ts", None),
                (&ChangeKind::Modified, "changed.ts", None),
            ]
        );
    }

    #[test]
    fn log_keeps_separators_inside_the_subject() {
        let log = parse_log("abc\u{1f}Ann\u{1f}2026-01-01T00:00:00Z\u{1f}fix: a, b | c\n");
        assert_eq!(log[0].subject, "fix: a, b | c");
    }
}
