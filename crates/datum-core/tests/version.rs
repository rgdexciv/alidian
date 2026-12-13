#[test]
fn version_is_set() {
    assert_eq!(datum_core::VERSION, env!("CARGO_PKG_VERSION"));
    assert!(!datum_core::VERSION.is_empty());
}
