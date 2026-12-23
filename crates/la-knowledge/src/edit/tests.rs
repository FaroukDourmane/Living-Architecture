#![allow(clippy::unwrap_used)]

use super::*;
use crate::RecordKind;

const RULES: &str = "# Orders\n\nAn order is never\ncreated twice.\n";

fn draft(title: &str) -> Record {
    Record {
        id: String::new(),
        kind: RecordKind::Policy,
        status: Status::Suggested,
        title: title.into(),
        statement: "It holds.".into(),
        reason: None,
        alternatives: vec![],
        affects: vec!["file:a.ts".into()],
        sources: vec![],
        broken_links: vec![],
    }
}

fn quoting(quote: &str, status: Status) -> Record {
    Record { status, sources: vec![Source { file: "rules.md".into(), quote: quote.into(), line: None }], ..draft("Once") }
}

fn save(dir: &Path, record: Record, before: Option<&Record>) -> Result<String> {
    let checks = Checks { component_exists: &|id| id == "file:a.ts", text_of: &|f| if f == "rules.md" { Ok(RULES.to_owned()) } else { Err(format!("{f} cannot be read")) } };
    save_record(dir, record, before, &checks)
}

fn load(dir: &Path) -> Vec<Record> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("records.json")).unwrap()).unwrap()
}

#[test]
fn ids_come_from_the_title_stay_unique_and_survive_a_new_title() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("new/project");
    assert_eq!(save(&at, draft("Prices: never negative!"), None).unwrap(), "prices-never-negative");
    assert_eq!(save(&at, draft("Prices never negative"), None).unwrap(), "prices-never-negative-2");
    let first = load(&at).remove(0);
    assert_eq!(save(&at, Record { title: "Other".into(), ..first.clone() }, Some(&first)).unwrap(), first.id);
    let titles: Vec<_> = load(&at).into_iter().map(|r| r.title).collect();
    assert_eq!(titles, ["Other", "Prices never negative"]);
}

#[test]
fn a_file_with_a_mistake_is_never_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("records.json");
    for text in ["[{ \"id\": ", r#"[{"id":"x","kind":"typo"}]"#] {
        std::fs::write(&file, text).unwrap();
        assert!(matches!(save(dir.path(), draft("T"), None), Err(EditError::Unreadable { .. })));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
}

#[test]
fn only_the_edited_record_changes_and_unknown_fields_stay() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("records.json");
    let entry = |id: &str| format!(r#"{{"id":"{id}","owner":"Ann","kind":"policy","status":"suggested","title":"T","statement":"s","reason":"old","affects":["file:gone.ts"],"sources":[]}}"#);
    std::fs::write(&file, format!("[{},{}]", entry("a"), entry("b"))).unwrap();
    let before: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut first = load(dir.path()).remove(0);
    first.broken_links = vec!["file:gone.ts".into()];

    save(dir.path(), Record { reason: Some(" ".into()), ..first.clone() }, Some(&first)).unwrap();

    let after: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(after[1], before[1]);
    assert_eq!(after[0]["owner"], "Ann");
    assert!(after[0].get("reason").is_none() && after[0].get("broken_links").is_none());
    assert_eq!(std::fs::read_to_string(dir.path().join("records.previous.json")).unwrap(), format!("[{},{}]", entry("a"), entry("b")));
}

#[test]
fn what_a_person_added_to_a_source_stays() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("records.json");
    let source = r#"{"file":"rules.md","quote":"An order is never","note":"agreed with Ann"}"#;
    std::fs::write(&file, format!(r#"[{{"id":"a","kind":"policy","status":"suggested","title":"T","statement":"s","affects":["file:a.ts"],"sources":[{source}]}}]"#)).unwrap();
    let before = load(dir.path()).remove(0);
    save(dir.path(), Record { status: Status::Confirmed, ..before.clone() }, Some(&before)).unwrap();
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(after[0]["sources"][0], serde_json::from_str::<Value>(source).unwrap());
}

#[test]
fn a_file_that_cannot_be_read_is_not_called_a_wrong_quote() {
    let dir = tempfile::tempdir().unwrap();
    let mut record = quoting("An order is never", Status::Suggested);
    record.sources[0].file = "other.md".into();
    assert_eq!(save(dir.path(), record, None).unwrap_err().to_string(), "other.md cannot be read");
}

#[test]
fn an_edit_made_elsewhere_is_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), draft("T"), None).unwrap();
    let opened = load(dir.path()).remove(0);
    save(dir.path(), Record { statement: "By hand.".into(), ..opened.clone() }, Some(&opened)).unwrap();
    assert!(matches!(save(dir.path(), opened.clone(), Some(&opened)), Err(EditError::Changed)));
    assert!(matches!(delete_record(dir.path(), &opened), Err(EditError::Changed)));
    delete_record(dir.path(), &load(dir.path()).remove(0)).unwrap();
    assert!(load(dir.path()).is_empty());
}

#[test]
fn confirming_needs_a_quote_that_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let refused = |r: Record| matches!(save(dir.path(), r, None), Err(EditError::Invalid(_)));
    assert!(refused(Record { status: Status::Confirmed, ..draft("T") }));
    assert!(refused(quoting("an order is sometimes made twice", Status::Suggested)));
    assert!(refused(quoting("An", Status::Suggested)));
    save(dir.path(), quoting("never\n created twice.", Status::Confirmed), None).unwrap();
    let kept = load(dir.path()).remove(0);
    assert_eq!((kept.sources[0].quote.as_str(), kept.sources[0].line), ("never created twice.", None));
}

#[test]
fn a_quote_that_was_removed_blocks_confirming_but_not_a_suggestion() {
    let dir = tempfile::tempdir().unwrap();
    let old = Record { id: "x".into(), ..quoting("words that are gone", Status::Confirmed) };
    write(&dir.path().join("records.json"), &[serde_json::to_value(&old).unwrap()]).unwrap();
    assert!(matches!(save(dir.path(), old.clone(), Some(&old)), Err(EditError::Invalid(_))));
    save(dir.path(), Record { status: Status::Suggested, ..old.clone() }, Some(&old)).unwrap();
}

#[test]
fn a_record_must_say_something_about_something() {
    let dir = tempfile::tempdir().unwrap();
    let refused = |r: Record| matches!(save(dir.path(), r, None), Err(EditError::Invalid(_)));
    assert!(refused(draft("  ")));
    assert!(refused(Record { statement: "\n".into(), ..draft("T") }));
    assert!(refused(Record { affects: vec![" ".into()], ..draft("T") }));
    assert!(refused(Record { affects: vec!["file:none.ts".into()], ..draft("T") }));
    assert!(!dir.path().join("records.json").exists());
}
