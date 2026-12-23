use crate::session::Session;
use la_engine::{Child, Impact, Inspection, Report, SearchHit, SourceExcerpt, Status};
use la_git::Commit;
use la_graph::{TraceStep, View, ViewOptions};
use la_knowledge::{Knowledge, Record};
use std::path::Path;
use std::process::Command;
use tauri::{AppHandle, State};

type Answer<T> = Result<T, String>;

const RECENT_COMMITS: usize = 30;

fn said<T>(result: la_engine::Result<T>) -> Answer<T> {
    result.map_err(|e| e.to_string())
}

// `async` runs each command on a worker thread, so the window never waits for the engine.

/// `None` when no repository was opened before, or it is gone.
#[tauri::command(async)]
pub fn open_last(app: AppHandle, session: State<Session>) -> Answer<Option<Report>> {
    match Session::last_repository().filter(|p| p.is_dir()) {
        Some(path) => session.open(&app, &path).map(Some),
        None => Ok(None),
    }
}

#[tauri::command(async)]
pub fn open_repository(app: AppHandle, session: State<Session>, path: String) -> Answer<Report> {
    session.open(&app, Path::new(&path))
}

#[tauri::command(async)]
pub fn pick_repository() -> Option<String> {
    let folder = rfd::FileDialog::new().set_title("Open a Git repository").pick_folder()?;
    Some(folder.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn status(session: State<Session>) -> Answer<Status> {
    Ok(session.engine()?.status())
}

#[tauri::command(async)]
pub fn view(session: State<Session>, id: String, keep: Option<String>) -> Answer<View> {
    said(session.engine()?.view(&id, keep.as_deref(), ViewOptions::default()))
}

#[tauri::command(async)]
pub fn children(session: State<Session>, id: String) -> Answer<Vec<Child>> {
    said(session.engine()?.children(&id))
}

#[tauri::command(async)]
pub fn inspect(session: State<Session>, id: String) -> Answer<Inspection> {
    said(session.engine()?.inspect(&id))
}

#[tauri::command(async)]
pub fn search(session: State<Session>, query: String) -> Answer<Vec<SearchHit>> {
    Ok(session.engine()?.search(&query))
}

#[tauri::command(async)]
pub fn knowledge(session: State<Session>) -> Answer<Knowledge> {
    Ok(session.engine()?.snapshot().knowledge.clone())
}

#[tauri::command(async)]
pub fn trace(session: State<Session>, id: String) -> Answer<Vec<TraceStep>> {
    said(session.engine()?.trace(&id))
}

#[tauri::command(async)]
pub fn impact(session: State<Session>, id: Option<String>) -> Answer<Impact> {
    said(session.engine()?.impact(id.as_deref()))
}

#[tauri::command(async)]
pub fn history(session: State<Session>, id: String) -> Answer<Vec<Commit>> {
    said(session.engine()?.history(&id))
}

#[tauri::command(async)]
pub fn recent_commits(session: State<Session>) -> Answer<Vec<Commit>> {
    session.engine()?.repo().log(&[], RECENT_COMMITS).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn source(session: State<Session>, path: String, line: Option<u32>, end_line: Option<u32>) -> Answer<SourceExcerpt> {
    said(session.engine()?.source(&path, line, end_line))
}

/// Writes to the project's knowledge folder, never to the repository.
#[tauri::command(async)]
pub fn save_record(session: State<Session>, record: Record, before: Option<Record>) -> Answer<String> {
    said(session.engine()?.save_record(record, before.as_ref()))
}

#[tauri::command(async)]
pub fn delete_record(session: State<Session>, before: Record) -> Answer<()> {
    said(session.engine()?.delete_record(&before))
}

#[tauri::command(async)]
pub fn find_quote(session: State<Session>, file: String, quote: String) -> Answer<Option<u32>> {
    said(session.engine()?.find_quote(&file, &quote))
}

#[tauri::command(async)]
pub fn find_files(session: State<Session>, query: String) -> Answer<Vec<String>> {
    Ok(session.engine()?.find_files(&query))
}

/// Opens a repository file in VS Code. The path must be one Git lists.
#[tauri::command(async)]
pub fn open_in_editor(session: State<Session>, path: String, line: Option<u32>) -> Answer<()> {
    let engine = session.engine()?;
    if !engine.snapshot().is_repository_file(&path) {
        return Err(format!("{path} is not a file of this repository."));
    }
    let target = format!("{}:{}", engine.repo().root().join(&path).display(), line.unwrap_or(1));
    let mut command = Command::new(if cfg!(windows) { "code.cmd" } else { "code" });
    command.arg("--goto").arg(target);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let out = command.output().map_err(|e| format!("VS Code could not be started: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}
