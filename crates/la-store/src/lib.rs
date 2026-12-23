//! What the application remembers between runs: the facts of every analyzed file.
//!
//! One SQLite database per repository, kept in the application's own data folder and never
//! inside the repository. It is a cache: deleting it costs one full analysis.

use la_analysis::{FileFacts, FACTS_VERSION};
use rusqlite::{params, Connection};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the local database failed: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("facts could not be written: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the data folder could not be created: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct StoredFile {
    pub path: String,
    /// Modification time and size: when neither moved, the file is not read again.
    pub stamp: String,
    /// Hash of the content: when only the time moved (a checkout), it is not parsed again.
    pub hash: String,
    pub facts: FileFacts,
}

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS files (
               path TEXT PRIMARY KEY,
               stamp TEXT NOT NULL,
               hash TEXT NOT NULL,
               version INTEGER NOT NULL,
               facts TEXT NOT NULL
             ) WITHOUT ROWID;",
        )?;
        db.execute("DELETE FROM files WHERE version <> ?1", params![FACTS_VERSION])?;
        Ok(Self { db })
    }

    pub fn load(&self) -> Result<Vec<StoredFile>> {
        let mut query = self.db.prepare("SELECT path, stamp, hash, facts FROM files")?;
        let rows = query.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
        })?;
        let mut files = Vec::new();
        for row in rows {
            let (path, stamp, hash, facts) = row?;
            // An unreadable row is only a cache miss: the file is analyzed again.
            if let Ok(facts) = serde_json::from_str(&facts) {
                files.push(StoredFile { path, stamp, hash, facts });
            }
        }
        Ok(files)
    }

    pub fn save(&mut self, changed: &[(&str, &str, &str, &FileFacts)], removed: &[String]) -> Result<()> {
        let tx = self.db.transaction()?;
        {
            let mut put = tx.prepare("INSERT OR REPLACE INTO files (path, stamp, hash, version, facts) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for (path, stamp, hash, facts) in changed {
                put.execute(params![path, stamp, hash, FACTS_VERSION, serde_json::to_string(facts)?])?;
            }
            let mut delete = tx.prepare("DELETE FROM files WHERE path = ?1")?;
            for path in removed {
                delete.execute(params![path])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn facts_survive_a_round_trip_and_removed_files_go() {
        let mut s = Store::in_memory().unwrap();
        let facts = la_analysis::analyze("a.ts", "export function f() {}").unwrap();
        s.save(&[("a.ts", "1", "h", &facts), ("b.ts", "1", "h", &facts)], &[]).unwrap();
        s.save(&[], &["b.ts".to_owned()]).unwrap();
        let back = s.load().unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].facts.symbols[0].path, "f");
    }
}
