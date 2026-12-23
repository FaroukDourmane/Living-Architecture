use la_graph::NodeKind;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// An application or library: a directory with its own package manifest.
#[derive(Debug, Clone)]
pub struct App {
    pub dir: String,
    pub id: String,
    pub kind: NodeKind,
    pub tech: Option<String>,
    pub description: Option<String>,
    /// The name other packages import it by.
    pub package: String,
    pub entry: Option<String>,
    pub manifest: String,
    pub dependencies: BTreeSet<String>,
}

pub fn is_manifest(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(name, "package.json" | "Cargo.toml" | "schema.prisma")
        || (name.starts_with("tsconfig") && name.ends_with(".json"))
        || crate::compose::is_compose(path)
}

/// Known frameworks, most telling first: an Electron app also depends on React.
const FRAMEWORKS: [(&str, NodeKind, &str); 11] = [
    ("@nestjs/core", NodeKind::Application, "NestJS backend"),
    ("electron", NodeKind::Application, "Electron desktop app"),
    ("expo", NodeKind::Application, "Expo mobile app"),
    ("react-native", NodeKind::Application, "React Native app"),
    ("astro", NodeKind::Application, "Astro website"),
    ("next", NodeKind::Application, "Next.js web app"),
    ("react-router", NodeKind::Application, "React Router web app"),
    ("express", NodeKind::Application, "Express backend"),
    ("vue", NodeKind::Application, "Vue web app"),
    ("react-dom", NodeKind::Application, "React web app"),
    ("@prisma/client", NodeKind::Library, "Prisma database package"),
];

pub fn detect(manifests: &BTreeMap<String, String>, sources: &[&str]) -> Vec<App> {
    let mut apps = Vec::new();
    for (path, content) in manifests {
        let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
        let app = match file {
            "package.json" => node_app(dir, path, content),
            "Cargo.toml" => rust_app(dir, path, content, sources),
            _ => None,
        };
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let hidden = dir.split('/').any(|p| p.starts_with('.'));
        if let Some(app) = app.filter(|_| !hidden && sources.iter().any(|s| s.starts_with(&prefix))) {
            apps.push(app);
        }
    }
    apps
}

fn node_app(dir: &str, path: &str, content: &str) -> Option<App> {
    let json: Value = serde_json::from_str(content).ok()?;
    // A workspace root groups packages; it is the project, not an application.
    if json.get("workspaces").is_some() {
        return None;
    }
    let dependencies: BTreeSet<String> = ["dependencies", "devDependencies", "peerDependencies"]
        .iter()
        .filter_map(|k| json[*k].as_object())
        .flat_map(|o| o.keys().cloned())
        .collect();
    let framework = FRAMEWORKS.iter().find(|(name, ..)| dependencies.contains(*name));
    let entry = ["source", "main", "types"].iter().filter_map(|k| json[*k].as_str()).next();
    Some(App {
        dir: dir.to_owned(),
        id: format!("dir:{dir}"),
        kind: framework.map_or(NodeKind::Library, |f| f.1),
        tech: Some(framework.map_or("TypeScript library", |f| f.2).to_owned()),
        description: json["description"].as_str().filter(|d| !d.trim().is_empty()).map(str::to_owned),
        package: json["name"].as_str().unwrap_or(dir).to_owned(),
        entry: entry.map(str::to_owned),
        manifest: path.to_owned(),
        dependencies,
    })
}

/// Only a few plain keys are needed, so the manifest is read line by line.
fn rust_app(dir: &str, path: &str, content: &str, sources: &[&str]) -> Option<App> {
    let mut section = "";
    let mut package = None;
    let mut description = None;
    let mut dependencies = BTreeSet::new();
    for l in content.lines().map(str::trim) {
        if l.starts_with('[') {
            section = l;
            continue;
        }
        let Some((key, value)) = l.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim().trim_matches('"'));
        match (section, key) {
            ("[package]", "name") => package = Some(value.to_owned()),
            ("[package]", "description") => description = Some(value.to_owned()),
            ("[dependencies]", _) => {
                dependencies.insert(key.split('.').next().unwrap_or(key).to_owned());
            }
            _ => {}
        }
    }
    let main = if dir.is_empty() { "src/main.rs".to_owned() } else { format!("{dir}/src/main.rs") };
    let runs = sources.contains(&main.as_str());
    Some(App {
        dir: dir.to_owned(),
        id: format!("dir:{dir}"),
        kind: if runs { NodeKind::Application } else { NodeKind::Library },
        tech: Some(match (dependencies.contains("tauri"), runs) {
            (true, _) => "Tauri desktop app".into(),
            (_, true) => "Rust program".into(),
            _ => "Rust library".to_owned(),
        }),
        description,
        package: package?,
        entry: None,
        manifest: path.to_owned(),
        dependencies,
    })
}
