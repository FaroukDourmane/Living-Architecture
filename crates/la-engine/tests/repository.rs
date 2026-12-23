//! The whole engine against a small real repository.
#![allow(clippy::unwrap_used)]

use la_engine::Engine;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const SERVICE: &str = "import { price } from './price';\nexport class Sales {\n  create() { return price(2); }\n}\n";
const PRICE: &str = "export function price(n: number) { return n * 2; }\n";

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn repository() -> (TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("shop");
    write(&root, "app/package.json", r#"{"name":"app"}"#);
    write(&root, "app/src/sales.ts", SERVICE);
    write(&root, "app/src/price.ts", PRICE);
    write(&root, ".gitignore", ".env\n");
    write(&root, ".env", "KEY=1\n");
    git(&root, &["init", "-q"]);
    git(&root, &["add", "."]);
    git(&root, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "first"]);
    let (engine, _) = Engine::open(&root, &dir.path().join("data"), &dir.path().join("knowledge")).unwrap();
    (dir, engine)
}

#[test]
fn only_changed_files_are_parsed_again() {
    let (dir, engine) = repository();
    assert_eq!(engine.refresh().unwrap().files_parsed, 0);

    write(&dir.path().join("shop"), "app/src/price.ts", "export function price(n: number) { return n * 3 + 1; }\n");
    let report = engine.refresh().unwrap();

    assert_eq!(report.files_parsed, 1);
}

#[test]
fn a_new_file_appears_and_a_deleted_one_goes() {
    let (dir, engine) = repository();
    let root = dir.path().join("shop");

    write(&root, "app/src/tax.ts", "export function tax() { return 1; }\n");
    let added = engine.refresh().unwrap();
    assert!(added.architecture.added_nodes.contains(&"file:app/src/tax.ts".to_owned()), "{:?}", added.architecture);

    std::fs::remove_file(root.join("app/src/tax.ts")).unwrap();
    engine.refresh().unwrap();
    assert!(engine.inspect("file:app/src/tax.ts").is_err());
}

#[test]
fn a_change_reaches_what_calls_it() {
    let (_dir, engine) = repository();
    let impact = engine.impact(Some("sym:app/src/price.ts#price")).unwrap();
    assert!(impact.affected.iter().any(|a| a.id == "sym:app/src/sales.ts#Sales.create"));
}

#[test]
fn a_method_is_found_by_its_class() {
    let (_dir, engine) = repository();
    assert_eq!(engine.search("Sales.create")[0].id, "sym:app/src/sales.ts#Sales.create");
}

#[test]
fn only_files_git_lists_can_be_read() {
    let (_dir, engine) = repository();
    assert!(engine.source("app/src/price.ts", Some(1), Some(1)).is_ok());
    assert!(engine.source(".env", None, None).is_err());
    assert!(engine.source("../outside.txt", None, None).is_err());
}

#[test]
fn reading_leaves_the_repository_as_it_was() {
    let (dir, engine) = repository();
    let root = dir.path().join("shop");
    // The same text saved again: plain `git status` would write the new time into the index.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(&root, "app/src/price.ts", PRICE);
    let kept = || (std::fs::read(root.join(".git/index")).unwrap(), std::fs::read(root.join(".git/HEAD")).unwrap(), std::fs::read(root.join(".git/logs/HEAD")).unwrap());
    let before = kept();
    engine.refresh().unwrap();
    engine.status();
    engine.history("file:app/src/price.ts").unwrap();
    assert!(before == kept(), "the engine wrote into .git");
    git(&root, &["status"]);
    assert!(before != kept(), "this test must be able to notice a write");
}

/// Opens a repository made of the given files, all of them committed.
fn repository_of(files: &[(&str, &str)]) -> (TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("r");
    for (path, text) in files {
        write(&root, path, text);
    }
    git(&root, &["init", "-q"]);
    git(&root, &["add", "."]);
    git(&root, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "first"]);
    let (engine, _) = Engine::open(&root, &dir.path().join("data"), &dir.path().join("knowledge")).unwrap();
    (dir, engine)
}

#[test]
fn a_committed_file_that_is_deleted_leaves_the_map() {
    let (dir, engine) = repository();
    std::fs::remove_file(dir.path().join("shop/app/src/price.ts")).unwrap();
    let report = engine.refresh().unwrap();
    assert_eq!(report.files_removed, 1);
    assert!(engine.inspect("sym:app/src/price.ts#price").is_err());
    assert_eq!(engine.refresh().unwrap().files_removed, 0);
}

#[test]
fn a_repository_cannot_make_git_run_its_programs() {
    let (dir, _) = repository();
    let root = dir.path().join("shop");
    let mark = |name: &str| dir.path().join(name).to_string_lossy().replace('\\', "/");
    git(&root, &["config", "core.fsmonitor", &format!("echo x >> '{}' #", mark("fsmonitor"))]);
    git(&root, &["config", "filter.f.clean", &format!("echo x >> '{}'; cat", mark("filter"))]);
    write(&root, ".gitattributes", "*.ts filter=f\n");
    write(&root, "app/src/price.ts", &PRICE.replace('2', "4"));

    let (engine, _) = Engine::open(&root, &dir.path().join("data"), &dir.path().join("knowledge")).unwrap();
    engine.refresh().unwrap();
    assert!(!Path::new(&mark("fsmonitor")).exists() && !Path::new(&mark("filter")).exists());

    git(&root, &["status"]);
    assert!(Path::new(&mark("fsmonitor")).exists() && Path::new(&mark("filter")).exists(), "plain git does run them");
}

#[test]
fn a_quoted_document_is_checked_again_when_only_it_changes() {
    let (dir, engine) = repository_of(&[("a.ts", "export const a = 1;"), ("rules.md", "first")]);
    let record = r#"[{"id":"r","kind":"policy","title":"T","statement":"t","status":"confirmed","affects":[],"sources":[{"file":"rules.md","quote":"always this"}]}]"#;
    write(&dir.path().join("knowledge/r"), "records.json", record);
    let line = |text: &str| {
        write(&dir.path().join("r"), "rules.md", text);
        engine.refresh().unwrap();
        let s = engine.snapshot();
        assert_eq!(s.knowledge.problems, Vec::<String>::new());
        s.knowledge.records[0].sources[0].line
    };
    assert_eq!(line("x\nalways this"), Some(2));
    assert_eq!(line("x\nnever this one"), None);
}

#[test]
fn a_rust_path_is_followed_from_its_first_part() {
    let (_dir, engine) = repository_of(&[
        ("Cargo.toml", "[package]\nname = \"tool\"\n"),
        ("src/lib.rs", "mod fs;\nmod store;\nuse crate::store::Store;\nfn outside() { std::fs::read(); }\nfn inside() { crate::fs::read(); }\nfn child() { fs::read(); }\nfn ty() { Store::open(); }\nfn long() { crate::store::Store::open(); }\n"),
        ("src/fs.rs", "pub fn read() {}\n"),
        ("src/store.rs", "pub struct Store;\nimpl Store { pub fn open() {} }\n"),
    ]);
    let s = engine.snapshot();
    let calls = |name: &str| -> Vec<String> {
        let at = s.find(&format!("sym:src/lib.rs#{name}")).unwrap();
        s.graph.edges().iter().filter(|e| e.from == at).map(|e| s.graph.node(e.to).id.clone()).collect()
    };
    assert_eq!(calls("outside"), Vec::<String>::new());
    assert_eq!(calls("inside"), ["sym:src/fs.rs#read"]);
    assert_eq!(calls("child"), ["sym:src/fs.rs#read"]);
    assert_eq!(calls("ty"), ["sym:src/store.rs#Store.open"]);
    assert_eq!(calls("long"), ["sym:src/store.rs#Store.open"]);
}

#[test]
fn history_works_for_a_root_application_and_without_commits() {
    let (_dir, engine) = repository_of(&[("package.json", r#"{"name":"r"}"#), ("a.ts", "export const a = 1;")]);
    let app = engine.children("project").unwrap()[0].id.clone();
    assert_eq!(engine.history(&app).unwrap().len(), 1);

    let empty = tempfile::tempdir().unwrap();
    let root = empty.path().join("new");
    write(&root, "a.ts", "export const a = 1;");
    git(&root, &["init", "-q"]);
    let (engine, _) = Engine::open(&root, &empty.path().join("data"), &empty.path().join("knowledge")).unwrap();
    assert!(engine.history("project").unwrap().is_empty());
}

#[test]
fn a_record_is_saved_shown_and_deleted_without_touching_the_repository() {
    let (dir, engine) = repository_of(&[("a.ts", "// A price is never\n// below zero.\nexport const a = 1;")]);
    let root = dir.path().join("r");
    let draft = serde_json::json!({
        "id": "", "kind": "business_rule", "status": "confirmed", "title": "Price floor", "statement": "s",
        "affects": ["file:a.ts"], "sources": [{ "file": "a.ts", "quote": "A price is never\n// below zero." }]
    });
    let id = engine.save_record(serde_json::from_value(draft).unwrap(), None).unwrap();

    let shown = engine.inspect("file:a.ts").unwrap().records.remove(0);
    assert_eq!((shown.id.as_str(), shown.sources[0].line), (id.as_str(), Some(1)));
    let text = std::fs::read_to_string(dir.path().join("knowledge/r/records.json")).unwrap();
    assert!(!text.contains("\"line\"") && !text.contains("broken_links"));
    assert_eq!(git(&root, &["status", "--porcelain"]), "");

    // An edit by hand is reported, and shown from then on.
    std::fs::write(dir.path().join("knowledge/r/records.json"), text.replace("Price floor", "By hand")).unwrap();
    assert!(engine.save_record(shown.clone(), Some(&shown)).is_err());
    let shown = engine.inspect("file:a.ts").unwrap().records.remove(0);
    assert_eq!(shown.title, "By hand");

    engine.delete_record(&shown).unwrap();
    assert!(engine.inspect("file:a.ts").unwrap().records.is_empty());
}

#[test]
fn quotes_and_files_are_looked_up_only_among_listed_files() {
    let (_dir, engine) = repository();
    assert_eq!(engine.find_quote("app/src/price.ts", "return n * 2").unwrap(), Some(1));
    assert_eq!(engine.find_quote("app/src/price.ts", "return n * 3").unwrap(), None);
    assert!(engine.find_quote(".env", "KEY=1").is_err());
    assert_eq!(engine.find_files("PRICE"), ["app/src/price.ts"]);
    assert!(engine.find_files(".env").is_empty());
}
