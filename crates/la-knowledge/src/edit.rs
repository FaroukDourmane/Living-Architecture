//! Writing records to `records.json`.
//!
//! The file belongs to a person: it is read again before every change, only the record in
//! question is touched, and a file that cannot be read is never written over.

use crate::{line_of, tidy_quote, Record, Source, Status};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 4000;
const MIN_QUOTE: usize = 8;
const MAX_ID: usize = 60;

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("{0}")]
    Invalid(String),
    #[error("{} cannot be read, so nothing was saved: {problem}", path.display())]
    Unreadable { path: PathBuf, problem: String },
    #[error("This record was changed in its file meanwhile, so nothing was done. Open it again to see the new text.")]
    Changed,
    #[error("The record could not be written: {0}")]
    Write(#[from] std::io::Error),
    #[error("The record could not be written: {0}")]
    Json(#[from] serde_json::Error),
}

type Result<T> = std::result::Result<T, EditError>;

fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(EditError::Invalid(message.into()))
}

/// What the rules for a record need to know about the repository.
pub struct Checks<'a> {
    pub component_exists: &'a dyn Fn(&str) -> bool,
    /// The text of a repository file, or why it may not or cannot be read.
    pub text_of: &'a dyn Fn(&str) -> std::result::Result<String, String>,
}

/// Saves a record and returns its id. `before` is the record as it was when editing began;
/// without it a new record is added.
pub fn save_record(dir: &Path, record: Record, before: Option<&Record>, checks: &Checks) -> Result<String> {
    let record = validated(tidy(record), before, checks)?;
    let path = file_in(dir);
    let mut entries = entries(&path)?;
    let id = match before {
        Some(before) => {
            let at = position(&entries, before)?;
            let Some(entry) = entries[at].as_object_mut() else { return Err(EditError::Changed) };
            write_into(entry, &Record { id: before.id.clone(), ..record })?;
            before.id.clone()
        }
        None => {
            let id = free_id(&record.title, &entries);
            let mut entry = Map::new();
            write_into(&mut entry, &Record { id: id.clone(), ..record })?;
            entries.push(Value::Object(entry));
            id
        }
    };
    write(&path, &entries)?;
    Ok(id)
}

pub fn delete_record(dir: &Path, before: &Record) -> Result<()> {
    let path = file_in(dir);
    let mut entries = entries(&path)?;
    let at = position(&entries, before)?;
    entries.remove(at);
    write(&path, &entries)
}

/// The file itself where `records.json` is a link: the rename would replace the link.
fn file_in(dir: &Path) -> PathBuf {
    let path = dir.join("records.json");
    path.canonicalize().unwrap_or(path)
}

fn tidy(r: Record) -> Record {
    let lines = |list: Vec<String>| list.iter().map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect::<Vec<_>>();
    let mut seen = HashSet::new();
    Record {
        title: r.title.split_whitespace().collect::<Vec<_>>().join(" "),
        statement: r.statement.trim().to_owned(),
        reason: r.reason.map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()),
        alternatives: lines(r.alternatives),
        affects: lines(r.affects).into_iter().filter(|id| seen.insert(id.clone())).collect(),
        sources: r.sources.into_iter().map(|s| Source { file: s.file.trim().to_owned(), quote: tidy_quote(&s.quote), line: None }).collect(),
        broken_links: Vec::new(),
        ..r
    }
}

fn validated(record: Record, before: Option<&Record>, checks: &Checks) -> Result<Record> {
    if record.title.is_empty() || record.title.chars().count() > MAX_TITLE {
        return invalid(format!("Give the record a title of at most {MAX_TITLE} characters."));
    }
    if record.statement.is_empty() {
        return invalid("Write what the decision or rule says.");
    }
    let texts = [Some(&record.statement), record.reason.as_ref()].into_iter().flatten().chain(&record.alternatives).chain(record.sources.iter().map(|s| &s.quote));
    if texts.into_iter().any(|t| t.chars().count() > MAX_TEXT) {
        return invalid(format!("Keep each text under {MAX_TEXT} characters."));
    }
    if record.affects.is_empty() {
        return invalid("Add at least one component that this is about.");
    }
    // What was already there may point at code that is gone; only additions must exist.
    let known = |id: &String| before.is_some_and(|b| b.affects.contains(id));
    if let Some(id) = record.affects.iter().find(|id| !known(id) && !(checks.component_exists)(id)) {
        return invalid(format!("{id} is not a component of this project."));
    }
    let mut missing = None;
    for s in &record.sources {
        if s.quote.chars().count() < MIN_QUOTE {
            return invalid(format!("Quote at least {MIN_QUOTE} characters from {}.", if s.file.is_empty() { "the source" } else { &s.file }));
        }
        let text = (checks.text_of)(&s.file);
        if text.as_ref().is_ok_and(|t| line_of(t, &s.quote).is_some()) {
            continue;
        }
        let kept = before.is_some_and(|b| b.sources.iter().any(|o| o.file == s.file && tidy_quote(&o.quote) == s.quote));
        if !kept {
            return invalid(text.err().unwrap_or_else(|| format!("The quoted text is not in {}. Copy it word for word.", s.file)));
        }
        missing = Some(&s.file);
    }
    if record.status == Status::Confirmed {
        if let Some(file) = missing {
            return invalid(format!("A quote is no longer in {file}. Correct or remove it before confirming, or save the record as suggested."));
        }
        if record.sources.is_empty() {
            return invalid("A confirmed record needs a source: a file of the project and a quote from it. Without one, save it as suggested.");
        }
    }
    Ok(record)
}

/// A missing file is an empty list; an unreadable one is an error, or saving would wipe it.
fn entries(path: &Path) -> Result<Vec<Value>> {
    let unreadable = |problem: String| EditError::Unreadable { path: path.to_path_buf(), problem };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(unreadable(e.to_string())),
    };
    // Read as records first: one bad record hides all of them from the window.
    serde_json::from_str::<Vec<Record>>(&text).map_err(|e| unreadable(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| unreadable(e.to_string()))
}

fn position(entries: &[Value], before: &Record) -> Result<usize> {
    let wanted = stored(before.clone());
    let same = |v: &Value| serde_json::from_value::<Record>(v.clone()).is_ok_and(|r| stored(r) == wanted);
    entries.iter().position(same).ok_or(EditError::Changed)
}

/// A record without what is worked out on load.
fn stored(r: Record) -> Record {
    let sources = r.sources.into_iter().map(|s| Source { line: None, ..s }).collect();
    Record { sources, broken_links: Vec::new(), ..r }
}

/// Sets the known fields and leaves any other the person added.
fn write_into(entry: &mut Map<String, Value>, r: &Record) -> Result<()> {
    let old = entry.get("sources").and_then(Value::as_array).cloned().unwrap_or_default();
    let sources = r.sources.iter().map(|s| source_entry(s, &old)).collect();
    let fields = [
        ("id", Some(Value::from(r.id.as_str()))),
        ("kind", Some(serde_json::to_value(r.kind)?)),
        ("status", Some(serde_json::to_value(r.status)?)),
        ("title", Some(Value::from(r.title.as_str()))),
        ("statement", Some(Value::from(r.statement.as_str()))),
        ("reason", r.reason.as_deref().map(Value::from)),
        ("alternatives", (!r.alternatives.is_empty()).then(|| Value::from(r.alternatives.clone()))),
        ("affects", Some(Value::from(r.affects.clone()))),
        ("sources", Some(Value::Array(sources))),
    ];
    for (key, value) in fields {
        match value {
            Some(value) => {
                entry.insert(key.to_owned(), value);
            }
            None => {
                entry.shift_remove(key);
            }
        }
    }
    entry.shift_remove("broken_links");
    Ok(())
}

/// Keeps what a person added to the same source, or to the only one of that file.
fn source_entry(s: &Source, old: &[Value]) -> Value {
    let of_file: Vec<&Value> = old.iter().filter(|o| o["file"] == s.file.as_str()).collect();
    let same = of_file.iter().find(|o| o["quote"].as_str().is_some_and(|q| tidy_quote(q) == s.quote)).or_else(|| of_file.first().filter(|_| of_file.len() == 1));
    let mut entry = same.and_then(|o| o.as_object()).cloned().unwrap_or_default();
    entry.insert("file".to_owned(), Value::from(s.file.as_str()));
    entry.insert("quote".to_owned(), Value::from(s.quote.as_str()));
    entry.shift_remove("line");
    Value::Object(entry)
}

/// Written beside the file and then renamed, so that a reader never meets half of it. The
/// version before stays as `records.previous.json`: Git does not keep these files.
fn write(path: &Path, entries: &[Value]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(entries)? + "\n";
    let next = path.with_file_name("records.next.json");
    std::fs::write(&next, text)?;
    if path.exists() {
        std::fs::copy(path, path.with_file_name("records.previous.json"))?;
    }
    std::fs::rename(&next, path)?;
    Ok(())
}

/// An id made from the title. Flows refer to it, so it stays when the title changes.
fn free_id(title: &str, entries: &[Value]) -> String {
    let taken: HashSet<&str> = entries.iter().filter_map(|e| e.get("id")?.as_str()).collect();
    let mut slug = String::new();
    for word in title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        if slug.chars().count() + word.chars().count() > MAX_ID {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word.to_lowercase());
    }
    if slug.is_empty() {
        slug.push_str("record");
    }
    if !taken.contains(slug.as_str()) {
        return slug;
    }
    (2..).map(|n| format!("{slug}-{n}")).find(|id| !taken.contains(id.as_str())).unwrap_or(slug)
}

#[cfg(test)]
mod tests;
