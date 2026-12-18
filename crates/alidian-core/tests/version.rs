#[test]
fn version_is_set() {
    assert_eq!(alidian_core::VERSION, env!("CARGO_PKG_VERSION"));
    assert!(!alidian_core::VERSION.is_empty());
}
