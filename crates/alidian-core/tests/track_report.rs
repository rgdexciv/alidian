//! The report: the project as one printable HTML page made in Rust, its
//! text escaped and its picture checked.

use alidian_core::analysis::chart::Chart;
use alidian_core::analysis::{Outcome, Table};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::json;

fn cloud(s: &mut Session, name: &str) -> u32 {
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 1.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    s.scene_open(name, built.tree)
}

fn with_result(s: &mut Session, scene: u32, message: &str) {
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let table = Table { title: "Points by class".into(), columns: vec!["Class".into(), "Points".into()], rows: vec![vec!["Ground".into(), "400".into()]] };
    let chart = Chart { title: "A profile".into(), x: "Along".into(), y: "Height".into(), line: vec![[0.0, 1.0], [5.0, 2.0], [10.0, 1.5]], breaks: Vec::new(), dots: Vec::new() };
    let o = Outcome { message: message.into(), tables: vec![table], charts: vec![chart], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
}

#[test]
fn the_report_holds_clouds_results_tables_and_charts() {
    let mut s = Session::new();
    let a = cloud(&mut s, "site.las");
    with_result(&mut s, a, "400 points in one class.");
    let html = s.report_html("2026-12-16", None);
    assert!(html.starts_with("<!doctype html>"), "{}", &html[..40.min(html.len())]);
    for want in ["<title>Alidian report</title>", "2026-12-16", "site.las", "400 points", "Points by class", "<td>Ground</td>", "<svg", "<polyline", "A profile"] {
        assert!(html.contains(want), "the report holds {want}");
    }
    assert!(!html.contains("<script"), "no scripts");
}

#[test]
fn text_in_the_report_is_escaped() {
    let mut s = Session::new();
    let a = cloud(&mut s, "<b>bold</b> & co.las");
    with_result(&mut s, a, "a <script>alert(1)</script> message");
    let picture = "data:image/png;base64,iVBORw0KGgo=";
    let html = s.report_html("<i>today</i>", Some(picture));
    assert!(html.contains("&lt;b&gt;bold&lt;/b&gt; &amp; co.las"), "the cloud's name, escaped");
    assert!(!html.contains("<b>bold</b>") && !html.contains("<script"), "no markup from the project gets through");
    assert!(html.contains("&lt;i&gt;today&lt;/i&gt;"));
    assert!(html.contains(&format!("<img src=\"{picture}\"")), "the view's picture");
    // Only a PNG given as base64 is taken as the picture.
    let html = s.report_html("2026-12-16", Some("javascript:alert(1)"));
    assert!(!html.contains("<img") && !html.contains("javascript:"));
    let html = s.report_html("2026-12-16", Some("data:image/png;base64,AAA\" onerror=\"x"));
    assert!(!html.contains("<img"));
}
