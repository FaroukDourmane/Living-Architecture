use la_engine::{watch, Engine, Report, WatchHandle};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Emitter};

/// The repository on screen.
#[derive(Default)]
pub struct Session {
    open: Mutex<Option<Open>>,
    /// One repository is opened at a time, so the last one asked for is the one shown.
    opening: Mutex<()>,
    /// Counts the repositories shown, so that a former one's watcher stays silent.
    shown: Arc<AtomicU64>,
}

struct Open {
    engine: Arc<Engine>,
    _watching: WatchHandle,
}

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    last_repository: Option<PathBuf>,
}

/// Next to the program's sources when run from them, else the user's own data folder.
fn home() -> PathBuf {
    let from_sources = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.ancestors().find(|a| a.join("knowledge").is_dir() && a.join("crates").is_dir()).map(Path::to_path_buf));
    from_sources.unwrap_or_else(|| {
        let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
        PathBuf::from(base).join("LivingArchitecture")
    })
}

fn settings_file() -> PathBuf {
    home().join("data").join("settings.json")
}

impl Session {
    pub fn engine(&self) -> Result<Arc<Engine>, String> {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.as_ref().map(|o| o.engine.clone()).ok_or_else(|| "No repository is open.".to_owned())
    }

    pub fn last_repository() -> Option<PathBuf> {
        let text = std::fs::read_to_string(settings_file()).ok()?;
        serde_json::from_str::<Settings>(&text).ok()?.last_repository
    }

    pub fn open(&self, app: &AppHandle, path: &Path) -> Result<Report, String> {
        let _alone = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
        let home = home();
        let (engine, report) = Engine::open(path, &home.join("data"), &home.join("knowledge")).map_err(|e| e.to_string())?;
        let engine = Arc::new(engine);
        let app = app.clone();
        let shown = self.shown.clone();
        let own = shown.load(Ordering::SeqCst) + 1;
        let watching = watch(engine.clone(), move |outcome| {
            if shown.load(Ordering::SeqCst) != own {
                return;
            }
            // The window may already be closing; there is nobody left to tell.
            let _ = match outcome {
                Ok(report) => app.emit("refreshed", report),
                Err(e) => app.emit("refresh-failed", e.to_string()),
            };
        })
        .map_err(|e| e.to_string())?;
        let settings = Settings { last_repository: Some(engine.repo().root().to_path_buf()) };
        let saved = serde_json::to_string(&settings).map_err(|e| e.to_string())?;
        std::fs::write(settings_file(), saved).map_err(|e| format!("The choice of repository could not be remembered: {e}"))?;
        self.shown.store(own, Ordering::SeqCst);
        *self.open.lock().unwrap_or_else(PoisonError::into_inner) = Some(Open { engine, _watching: watching });
        Ok(report)
    }
}
