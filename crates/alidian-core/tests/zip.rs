//! Label exports packed into a zip archive.

use alidian_core::zip::{crc32, dos_time, store};

fn u16_at(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Every entry of an archive, read through its central directory.
fn entries(zip: &[u8]) -> Vec<(String, Vec<u8>, u32)> {
    let end = zip.len() - 22;
    assert_eq!(u32_at(zip, end), 0x0605_4B50, "the archive ends with its end record");
    let count = u16_at(zip, end + 10);
    let mut at = u32_at(zip, end + 16) as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        assert_eq!(u32_at(zip, at), 0x0201_4B50);
        let crc = u32_at(zip, at + 16);
        let size = u32_at(zip, at + 24) as usize;
        let name_len = u16_at(zip, at + 28);
        let local = u32_at(zip, at + 42) as usize;
        let name = String::from_utf8(zip[at + 46..at + 46 + name_len].to_vec()).unwrap();
        assert_eq!(u32_at(zip, local), 0x0403_4B50);
        assert_eq!(u16_at(zip, local + 8), 0, "stored, not compressed");
        let data_at = local + 30 + u16_at(zip, local + 26) + u16_at(zip, local + 28);
        out.push((name, zip[data_at..data_at + size].to_vec(), crc));
        at += 46 + name_len;
    }
    out
}

#[test]
fn crc_matches_the_known_value() {
    assert_eq!(crc32(b"hello"), 0x3610_A686);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn stored_files_come_back_whole() {
    let files = vec![("label_2/000000.txt".to_string(), b"Car 0.00 0 1.00\n".to_vec()), ("classes/frame é.bin".to_string(), vec![0, 1, 2, 255]), ("empty.txt".to_string(), Vec::new())];
    let zip = store(&files, dos_time(2026, 12, 14, 10, 30, 0)).unwrap();
    let back = entries(&zip);
    assert_eq!(back.len(), 3);
    for ((name, data), (n, d, crc)) in files.iter().zip(&back) {
        assert_eq!((name, data), (n, d));
        assert_eq!(*crc, crc32(data));
    }
}

#[test]
fn an_empty_archive_is_just_its_end_record() {
    let zip = store(&[], dos_time(1970, 1, 1, 0, 0, 0)).unwrap();
    assert_eq!(zip.len(), 22);
    assert!(entries(&zip).is_empty());
}
