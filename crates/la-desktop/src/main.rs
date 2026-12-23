//! The desktop window: Tauri commands over the engine, and nothing else. The repository is
//! only read; records are written to the project's knowledge folder.
#![windows_subsystem = "windows"]

mod commands;
mod session;

use session::Session;

fn main() {
    let result = tauri::Builder::default()
        .manage(Session::default())
        .invoke_handler(tauri::generate_handler![
            commands::open_last,
            commands::open_repository,
            commands::pick_repository,
            commands::status,
            commands::view,
            commands::children,
            commands::inspect,
            commands::search,
            commands::knowledge,
            commands::trace,
            commands::impact,
            commands::history,
            commands::recent_commits,
            commands::source,
            commands::save_record,
            commands::delete_record,
            commands::find_quote,
            commands::find_files,
            commands::open_in_editor,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("The window could not start: {e}");
        std::process::exit(1);
    }
}
