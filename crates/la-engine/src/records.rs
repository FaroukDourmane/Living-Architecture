use crate::{lock, Engine, Result, Snapshot};
use la_knowledge::{delete_record, line_of, save_record, Checks, Record};
use std::sync::{Arc, PoisonError};

const MAX_FILES: usize = 20;

impl Engine {
    /// Saves a record of this project, outside the repository, and returns its id.
    pub fn save_record(&self, record: Record, before: Option<&Record>) -> Result<String> {
        self.change_records(|s| {
            let checks = Checks { component_exists: &|id| s.graph.find(id).is_some(), text_of: &|file| self.listed_text(s, file).map_err(|e| e.to_string()) };
            Ok(save_record(&self.knowledge_dir, record, before, &checks)?)
        })
    }

    pub fn delete_record(&self, before: &Record) -> Result<()> {
        self.change_records(|_| Ok(delete_record(&self.knowledge_dir, before)?))
    }

    /// The line where a quote starts in a repository file.
    pub fn find_quote(&self, file: &str, quote: &str) -> Result<Option<u32>> {
        Ok(line_of(&self.listed_text(&self.snapshot(), file)?, quote))
    }

    /// Repository files whose path contains the text, those that match by name first.
    pub fn find_files(&self, query: &str) -> Vec<String> {
        let wanted = query.trim().to_lowercase();
        if wanted.is_empty() {
            return Vec::new();
        }
        let s = self.snapshot();
        let mut hits: Vec<(bool, usize, &String)> = s
            .files
            .iter()
            .filter(|f| f.to_lowercase().contains(&wanted))
            .map(|f| (!f.rsplit('/').next().unwrap_or(f).to_lowercase().contains(&wanted), f.len(), f))
            .collect();
        hits.sort();
        hits.into_iter().take(MAX_FILES).map(|(_, _, f)| f.clone()).collect()
    }

    /// Nothing watches the records, so what the file now holds is published here, also when the
    /// change was refused because someone edited the file by hand. A refresh waits
    /// meanwhile; it would otherwise publish a graph that this then replaces by an older one.
    fn change_records<T>(&self, change: impl FnOnce(&Snapshot) -> Result<T>) -> Result<T> {
        let _working = lock(&self.working);
        let s = self.snapshot();
        let done = change(&s);
        let next = Snapshot {
            graph: s.graph.clone(),
            stats: s.stats.clone(),
            knowledge: self.load_knowledge(&s.graph, &s.files),
            head: s.head.clone(),
            changes: s.changes.clone(),
            files: s.files.clone(),
        };
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(next);
        done
    }
}
