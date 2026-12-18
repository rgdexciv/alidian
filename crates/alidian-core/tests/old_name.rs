//! The program was called Datum before it was Alidian. Files it wrote then
//! carry the old name inside, and still open.

mod draw_common;
use draw_common::*;
use serde_json::{json, Value};

#[test]
fn a_project_saved_under_the_old_name_opens_and_is_saved_under_the_new() {
    let mut s = open();
    let old = json!({ "datum": "project", "version": 1, "objects": [{ "id": "a", "name": "Kerb", "shape": { "kind": "polyline", "points": [at(2.0, 2.0, 0.0), at(9.0, 5.0, 0.0)] } }] });
    s.project_load(&old.to_string(), false).unwrap();
    assert_eq!(objects(&s).len(), 1);
    let saved: Value = serde_json::from_str(&s.project_json()).unwrap();
    assert_eq!(saved["alidian"], "project");
    assert!(saved.get("datum").is_none(), "the old name is not written again");
}

#[test]
fn a_file_of_neither_name_is_still_no_project() {
    let mut s = open();
    let why = s.project_load(&json!({ "version": 1, "objects": [] }).to_string(), false).unwrap_err();
    assert!(why.contains("not an Alidian project"), "{why}");
    let why = s.project_load(&json!({ "datum": "labels", "version": 1, "objects": [] }).to_string(), false).unwrap_err();
    assert!(why.contains("not an Alidian project"), "{why}");
}

#[test]
fn a_label_list_saved_under_the_old_name_opens_and_another_kind_is_refused() {
    let mut s = open();
    // Today's label list, written as the program wrote it under its old name.
    let mut file: Value = serde_json::from_str(&s.label_list().taxonomy.to_json()).unwrap();
    let said = file.as_object_mut().unwrap().remove("alidian").unwrap();
    file["datum"] = said;
    s.labels_load(&file.to_string()).unwrap();
    let why = s.labels_load(&json!({ "datum": "project", "version": 1, "objects": [] }).to_string()).unwrap_err();
    assert!(why.contains("project file, not a label list"), "{why}");
}
