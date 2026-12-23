use la_graph::{Certainty, EdgeKind, Evidence, GraphBuilder, Node, NodeKind};
use yaml_rust2::{Yaml, YamlLoader};

/// Services of a Docker Compose file. Development overrides are skipped: they repeat the
/// same services.
pub fn is_compose(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(name, "docker-compose.yml" | "docker-compose.yaml" | "compose.yml" | "compose.yaml")
}

fn kind_of(image: &str) -> (NodeKind, &'static str) {
    const KNOWN: [(&str, NodeKind, &str); 8] = [
        ("postgres", NodeKind::Database, "PostgreSQL container"),
        ("mysql", NodeKind::Database, "MySQL container"),
        ("mariadb", NodeKind::Database, "MariaDB container"),
        ("mongo", NodeKind::Database, "MongoDB container"),
        ("redis", NodeKind::Infrastructure, "Redis container"),
        ("minio", NodeKind::Infrastructure, "Object storage container"),
        ("rabbitmq", NodeKind::Infrastructure, "Message queue container"),
        ("nginx", NodeKind::Infrastructure, "Web server container"),
    ];
    KNOWN
        .iter()
        .find(|(name, ..)| image.contains(name))
        .map_or((NodeKind::Infrastructure, "Container"), |(_, kind, tech)| (*kind, tech))
}

/// `app_of` names the application that owns a directory, when there is one.
pub fn add(b: &mut GraphBuilder, project: &str, path: &str, source: &str, app_of: impl Fn(&str) -> Option<String>) {
    let Ok(documents) = YamlLoader::load_from_str(source) else { return };
    let Some(services) = documents.first().and_then(|d| d["services"].as_hash()) else { return };
    let group = format!("infra:{path}");
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let name = if dir.is_empty() { "Docker services".to_owned() } else { format!("Docker services ({dir})") };
    b.add_node(Node::new(&group, NodeKind::Infrastructure, name, Some(project)).at(path, None, None).with_tech(Some("Docker Compose".into())));

    let id = |service: &str| format!("{group}#{service}");
    let line_of = |service: &str| {
        let key = format!("{service}:");
        source.lines().position(|l| l.trim_end() == format!("  {key}")).map_or(1, |i| i as u32 + 1)
    };
    let names: Vec<&str> = services.keys().filter_map(Yaml::as_str).collect();
    for (key, service) in services {
        let Some(name) = key.as_str() else { continue };
        let (kind, tech) = kind_of(service["image"].as_str().unwrap_or(""));
        b.add_node(Node::new(id(name), kind, name, Some(&group)).at(path, Some(line_of(name)), None).with_tech(Some(tech.into())));
    }
    for (key, service) in services {
        let Some(name) = key.as_str() else { continue };
        let evidence = |rule: &str| Evidence { file: path.to_owned(), line: line_of(name), rule: rule.to_owned() };
        let depends: Vec<&str> = match &service["depends_on"] {
            Yaml::Array(items) => items.iter().filter_map(Yaml::as_str).collect(),
            Yaml::Hash(items) => items.keys().filter_map(Yaml::as_str).collect(),
            _ => Vec::new(),
        };
        for d in depends.into_iter().filter(|d| names.contains(d)) {
            b.add_edge(&id(name), &id(d), EdgeKind::DependsOn, Certainty::Verified, evidence("compose-depends-on"));
        }
        let build = &service["build"];
        let context = build["context"].as_str().or(build.as_str()).unwrap_or("").trim_start_matches("./").trim_matches('.');
        let dockerfile = build["dockerfile"].as_str().and_then(|d| d.rsplit_once('/')).map_or("", |(d, _)| d);
        let built = [dir, context, dockerfile].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/");
        if let Some(app) = app_of(&built).filter(|_| !built.is_empty()) {
            b.add_edge(&id(name), &app, EdgeKind::DependsOn, Certainty::Verified, evidence("compose-build"));
        }
    }
}
