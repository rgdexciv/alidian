//! Attribute forms: values checked against their fields.

use datum_core::annotate::{AttrKind, AttrSpec, Taxonomy};
use serde_json::json;

fn field(kind: AttrKind) -> AttrSpec {
    AttrSpec { key: "f".into(), name: "Field".into(), kind, required: false, default: None, per_frame: false }
}

#[test]
fn values_are_checked_against_their_kind() {
    let t = Taxonomy::driving();
    let occluded = t.find("car").unwrap().attrs.iter().find(|a| a.key == "occluded").unwrap().clone();
    assert_eq!(occluded.check(&json!("Partly")), Ok(json!("Partly")));
    let refused = occluded.check(&json!("Sideways")).unwrap_err();
    assert!(refused.contains("Sideways") && refused.contains("Occluded"), "{refused}");

    let speed = field(AttrKind::Number { min: Some(0.0), max: Some(70.0), unit: "m/s".into() });
    assert_eq!(speed.check(&json!(12.5)), Ok(json!(12.5)));
    assert!(speed.check(&json!(90)).unwrap_err().contains("70"));
    assert!(speed.check(&json!("fast")).is_err());

    let note = field(AttrKind::Text);
    assert_eq!(note.check(&json!("  parked badly ")), Ok(json!("parked badly")));
    assert!(note.check(&json!("x".repeat(501))).is_err());

    let flag = field(AttrKind::Flag);
    assert_eq!(flag.check(&json!(true)), Ok(json!(true)));
    assert!(flag.check(&json!("yes")).is_err());

    // Nothing clears a value, whatever the kind.
    for spec in [&occluded, &speed, &note, &flag] {
        assert_eq!(spec.check(&serde_json::Value::Null), Ok(serde_json::Value::Null));
    }
}
