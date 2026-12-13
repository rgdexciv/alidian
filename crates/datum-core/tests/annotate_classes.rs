//! Classes painted on points, stored by each point's place in its scan.

use datum_core::annotate::classes::{decode, encode};

#[test]
fn runs_encode_and_decode_any_class_list() {
    let mut seed = 7u32;
    let mut rand = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        seed >> 16
    };
    let lists: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0; 1000],
        (0..1000).map(|i| (i % 2) as u8).collect(),
        (0..5000).map(|i| if i % 700 < 400 { 3 } else { 0 }).collect(),
        (0..20_000).map(|_| (rand() % 4) as u8).collect(),
    ];
    for list in lists {
        let runs = encode(&list);
        assert!(runs.iter().all(|&(count, _)| count > 0));
        assert!(runs.windows(2).all(|w| w[0].1 != w[1].1), "neighbouring runs differ");
        assert_eq!(decode(&runs, list.len()).unwrap(), list);
    }
    assert_eq!(encode(&[5, 5, 5, 0, 0, 5]), vec![(3, 5), (2, 0), (1, 5)]);
    // Runs that do not add up to the scan's point count are refused.
    assert!(decode(&[(3, 1)], 4).is_err());
    assert!(decode(&[(3, 1), (u32::MAX, 2)], 4).is_err());
}
