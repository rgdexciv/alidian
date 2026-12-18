use alidian_core::command;
use alidian_core::glyph::{self, GLYPHS};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn bar(s: &Session) -> Vec<Value> {
    let groups: Value = serde_json::from_str(&s.snapshot("toolbar")).unwrap();
    groups.as_array().unwrap().iter().flat_map(|g| g["tools"].as_array().unwrap().clone()).collect()
}

fn tool(s: &Session, glyph: &str) -> Value {
    bar(s).into_iter().find(|t| t["glyph"] == glyph).unwrap_or_else(|| panic!("no {glyph} tool"))
}

#[test]
fn every_glyph_stays_inside_its_square_and_uses_absolute_commands_only() {
    let mut names = Vec::new();
    for (name, d) in GLYPHS {
        assert!(!names.contains(&name), "{name} is drawn twice");
        names.push(name);
        assert!(d.starts_with('M'), "{name} starts with a move");
        for token in d.split(|c: char| c == ' ' || c.is_ascii_alphabetic()).filter(|t| !t.is_empty()) {
            let n: f32 = token.parse().unwrap_or_else(|_| panic!("{name}: {token} is not a number"));
            assert!((0.0..=16.0).contains(&n), "{name}: {n} lies outside the square");
        }
        assert!(d.chars().filter(|c| c.is_ascii_alphabetic()).all(|c| "MLAZ".contains(c)), "{name} uses only M, L, A and Z");
        assert_eq!(glyph::path(name), Some(d));
    }
    assert_eq!(glyph::path("nothing"), None);
}

#[test]
fn every_tool_has_a_glyph_a_command_and_the_keys_it_has_now() {
    let mut s = Session::new();
    let tools = bar(&s);
    assert!(tools.len() >= 15);
    for t in &tools {
        let id = t["run"]["id"].as_str().unwrap();
        let spec = command::find(id).unwrap_or_else(|| panic!("{id} is not a command"));
        assert_eq!(t["title"], spec.title);
        assert!(!t["d"].as_str().unwrap().is_empty(), "{} has a glyph", t["glyph"]);
        assert!(Session::new().run(id, &Value::Null).is_ok(), "{id} runs as it stands");
    }
    assert_eq!(tool(&s, "distance")["keys"], json!(["D"]));
    assert_eq!(tool(&s, "select")["pressed"], true, "nothing is in hand");

    s.run("measure.distance", &Value::Null).unwrap();
    assert_eq!(tool(&s, "distance")["pressed"], true);
    assert_eq!(tool(&s, "select")["pressed"], false);
    s.run("nav.fly", &Value::Null).unwrap();
    assert_eq!(tool(&s, "fly")["pressed"], true);
    assert_eq!(tool(&s, "orbit")["pressed"], false);

    let rev = s.revision("toolbar");
    s.run("keys.bind", &json!({ "id": "measure.angle", "chord": "Q" })).unwrap();
    assert_ne!(s.revision("toolbar"), rev, "the toolbar follows the keys");
    assert_eq!(tool(&s, "angle")["keys"], json!(["Q"]));
}
