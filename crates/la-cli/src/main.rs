//! Runs the engine without a window: to check a repository, script it, or debug an analyzer.

mod audit;

use la_engine::{Engine, EngineError};
use la_graph::ViewOptions;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: la-cli <repository> [status|check|audit|view|inspect|trace|impact|search|flows] [id or text]
  LA_DATA and LA_KNOWLEDGE choose the cache and knowledge folders (default ./data, ./knowledge)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(repository) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    let command = args.get(1).map_or("status", String::as_str);
    match run(repository, command, args.get(2).map(String::as_str)) {
        Ok(Some(json)) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Ok(None) => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(repository: &str, command: &str, argument: Option<&str>) -> Result<Option<String>, EngineError> {
    let folder = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let (data, knowledge) = (folder("LA_DATA", "data"), folder("LA_KNOWLEDGE", "knowledge"));
    let (engine, report) = Engine::open(Path::new(repository), Path::new(&data), Path::new(&knowledge))?;
    eprintln!(
        "read {} parsed {} scan {} ms, link {} ms, total {} ms",
        report.files_read, report.files_parsed, report.scan_ms, report.link_ms, report.total_ms
    );
    let id = argument.unwrap_or("project");
    let json = match command {
        "status" => serde_json::to_string_pretty(&engine.status()),
        "check" => serde_json::to_string_pretty(&engine.snapshot().knowledge),
        "audit" => serde_json::to_string_pretty(&audit::audit(&engine)),
        "flows" => serde_json::to_string_pretty(&engine.snapshot().knowledge.flows),
        "view" => serde_json::to_string_pretty(&engine.view(id, None, ViewOptions::default())?),
        "inspect" => serde_json::to_string_pretty(&engine.inspect(id)?),
        "trace" => serde_json::to_string_pretty(&engine.trace(id)?),
        "impact" => serde_json::to_string_pretty(&engine.impact(argument)?),
        "search" => serde_json::to_string_pretty(&engine.search(id)),
        _ => return Ok(None),
    };
    Ok(json.ok())
}
