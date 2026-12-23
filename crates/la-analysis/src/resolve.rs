use crate::project::App;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// Where an import leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    File(String),
    /// A package of this repository whose entry file could not be found.
    App(String),
    /// Someone else's package.
    External(String),
    /// Written as a path inside the project, but nothing is there.
    Missing,
}

struct TsConfig {
    dir: String,
    base: String,
    paths: Vec<(String, Vec<String>)>,
}

pub struct ModuleResolver<'a> {
    files: HashSet<&'a str>,
    apps: &'a [App],
    configs: Vec<TsConfig>,
}

const SUFFIXES: [&str; 14] = [
    "", ".ts", ".tsx", ".d.ts", ".mts", ".js", ".jsx", ".mjs", ".cjs", "/index.ts", "/index.tsx", "/index.js", "/index.jsx", "/index.mjs",
];

impl<'a> ModuleResolver<'a> {
    pub fn new(files: HashSet<&'a str>, apps: &'a [App], manifests: &BTreeMap<String, String>) -> Self {
        let mut configs: Vec<TsConfig> = manifests
            .iter()
            .filter(|(p, _)| p.rsplit('/').next().is_some_and(|n| n.starts_with("tsconfig")))
            .filter_map(|(p, text)| ts_config(p, text))
            .collect();
        // The nearest configuration wins; plain `tsconfig.json` sorts before its variants.
        configs.sort_by_key(|c| std::cmp::Reverse(c.dir.len()));
        Self { files, apps, configs }
    }

    pub fn resolve(&self, from: &str, spec: &str) -> Target {
        if from.ends_with(".rs") {
            return self.rust(from, spec);
        }
        let dir = parent(from);
        if spec.starts_with('.') {
            return self.file(&join(dir, spec)).map_or(Target::Missing, Target::File);
        }
        let mut aliased = false;
        for config in self.configs.iter().filter(|c| within(from, &c.dir)) {
            for (pattern, targets) in &config.paths {
                let Some(rest) = matches(pattern, spec) else { continue };
                aliased = true;
                let hit = targets.iter().find_map(|t| self.file(&join(&config.base, &t.replacen('*', rest, 1))));
                if let Some(file) = hit {
                    return Target::File(file);
                }
            }
        }
        let package = package_name(spec);
        if let Some(app) = self.apps.iter().find(|a| a.package == package) {
            return self.package(app, spec[package.len()..].trim_start_matches('/'));
        }
        if aliased { Target::Missing } else { Target::External(package.to_owned()) }
    }

    /// A package's published entry is its build output; the source beside it is what we want.
    fn package(&self, app: &App, sub: &str) -> Target {
        let mut tries: Vec<String> = Vec::new();
        if sub.is_empty() {
            if let Some(entry) = &app.entry {
                let stem = entry.trim_start_matches("./").trim_end_matches(".d.ts");
                let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
                tries.push(stem.replacen("dist/", "src/", 1));
                tries.push(stem.to_owned());
            }
            tries.push("src/index".into());
            tries.push("index".into());
        } else {
            tries.push(format!("src/{sub}"));
            tries.push(sub.to_owned());
        }
        tries
            .iter()
            .find_map(|t| self.file(&join(&app.dir, t)))
            .map_or_else(|| Target::App(app.id.clone()), Target::File)
    }

    fn file(&self, path: &str) -> Option<String> {
        let known = |p: &str| SUFFIXES.iter().map(|s| format!("{p}{s}")).find(|c| self.files.contains(c.as_str()));
        known(path).or_else(|| {
            // Node's ESM style writes `./x.js` for a file that is `./x.ts`.
            [".js", ".mjs", ".jsx"].iter().find_map(|e| path.strip_suffix(e)).and_then(known)
        })
    }

    fn rust(&self, from: &str, spec: &str) -> Target {
        let mut parts: Vec<&str> = spec.split("::").filter(|p| !p.is_empty()).collect();
        let Some(first) = parts.first().copied() else { return Target::Missing };
        let own = self.apps.iter().filter(|a| a.manifest.ends_with("Cargo.toml") && within(from, &a.dir)).max_by_key(|a| a.dir.len());
        let base = match first {
            "crate" => own.map(|a| join(&a.dir, "src")),
            "self" | "super" => {
                let file = from.rsplit('/').next().unwrap_or(from);
                let is_root = matches!(file, "mod.rs" | "lib.rs" | "main.rs");
                let module = if is_root { parent(from).to_owned() } else { from.trim_end_matches(".rs").to_owned() };
                Some(if first == "self" { module } else { parent(&module).to_owned() })
            }
            name => self
                .apps
                .iter()
                .find(|a| a.manifest.ends_with("Cargo.toml") && a.package.replace('-', "_") == name)
                .map(|a| join(&a.dir, "src")),
        };
        let Some(mut base) = base else { return Target::External(first.to_owned()) };
        parts.remove(0);
        while parts.first() == Some(&"super") {
            base = parent(&base).to_owned();
            parts.remove(0);
        }
        // The path may end in a type; take the deepest part of it that is a file.
        for n in (0..=parts.len()).rev() {
            let stem = if n == 0 { base.clone() } else { format!("{base}/{}", parts[..n].join("/")) };
            let hit = [format!("{stem}.rs"), format!("{stem}/mod.rs"), format!("{stem}/lib.rs"), format!("{stem}/main.rs")]
                .into_iter()
                .find(|c| self.files.contains(c.as_str()));
            if let Some(file) = hit {
                return Target::File(file);
            }
        }
        Target::Missing
    }
}

pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

pub fn within(path: &str, dir: &str) -> bool {
    dir.is_empty() || path.strip_prefix(dir).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

pub fn join(dir: &str, relative: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in relative.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn package_name(spec: &str) -> &str {
    let slashes = if spec.starts_with('@') { 2 } else { 1 };
    spec.match_indices('/').nth(slashes - 1).map_or(spec, |(i, _)| &spec[..i])
}

fn matches<'s>(pattern: &str, spec: &'s str) -> Option<&'s str> {
    match pattern.split_once('*') {
        Some((head, tail)) => spec.strip_prefix(head)?.strip_suffix(tail),
        None => (pattern == spec).then_some(""),
    }
}

fn ts_config(path: &str, text: &str) -> Option<TsConfig> {
    let json: Value = serde_json::from_str(&strip_json_comments(text)).ok()?;
    let options = &json["compilerOptions"];
    let dir = parent(path).to_owned();
    let base = join(&dir, options["baseUrl"].as_str().unwrap_or("."));
    let paths = options["paths"]
        .as_object()?
        .iter()
        .map(|(k, v)| {
            let targets = v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
            (k.clone(), targets)
        })
        .collect();
    Some(TsConfig { dir, base, paths })
}

/// tsconfig files allow comments and trailing commas; JSON does not.
fn strip_json_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|&n| n != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
            }
            ('}' | ']', _) => {
                let kept = out.trim_end().len();
                if out[..kept].ends_with(',') {
                    out.truncate(kept - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_alias_means_a_different_folder_in_each_app() {
        let files = HashSet::from(["backend/src/core/a.ts", "frontend/app/dashboard/core/a.tsx", "frontend/app/x.ts"]);
        let manifests = BTreeMap::from([
            ("backend/tsconfig.json".to_owned(), r#"{"compilerOptions":{"baseUrl":"./src", /* c */ "paths":{"@core/*":["core/*"],}}}"#.to_owned()),
            ("frontend/tsconfig.json".to_owned(), r#"{"compilerOptions":{"paths":{"@core/*":["./app/dashboard/core/*"]}}} // x"#.to_owned()),
        ]);
        let r = ModuleResolver::new(files, &[], &manifests);
        assert_eq!(r.resolve("backend/src/m.ts", "@core/a"), Target::File("backend/src/core/a.ts".into()));
        assert_eq!(r.resolve("frontend/app/x.ts", "@core/a"), Target::File("frontend/app/dashboard/core/a.tsx".into()));
        assert_eq!(r.resolve("frontend/app/x.ts", "@core/none"), Target::Missing);
        assert_eq!(r.resolve("frontend/app/x.ts", "@scope/pkg/sub"), Target::External("@scope/pkg".into()));
    }

    #[test]
    fn js_suffixes_lead_to_ts_files() {
        let r = ModuleResolver::new(HashSet::from(["a/b.ts", "a/c/index.ts"]), &[], &BTreeMap::new());
        assert_eq!(r.resolve("a/x.ts", "./b.js"), Target::File("a/b.ts".into()));
        assert_eq!(r.resolve("a/c/y.ts", "../c"), Target::File("a/c/index.ts".into()));
    }
}
