use super::*;

fn file() -> Vec<u8> {
    let mut bytes = file_header(2).to_vec();
    bytes.extend(record(NAMES, 10, 10, b"names"));
    bytes.extend(record(POINTS, 10, 30, b"first points"));
    bytes.extend(record(POINTS, 40, 60, b"second points"));
    bytes
}

fn intact(bytes: &[u8]) -> Vec<(u8, i64, i64)> {
    records(bytes)
        .filter(Record::intact)
        .map(|r| (r.kind, r.first, r.last))
        .collect()
}

const ALL: [(u8, i64, i64); 3] = [(NAMES, 10, 10), (POINTS, 10, 30), (POINTS, 40, 60)];

#[test]
fn reads_back_the_records() {
    assert_eq!(intact(&file()), ALL);
    assert!(is_whole(&file()));
}

#[test]
fn tells_the_versions_apart() {
    let mut bytes = file();
    assert_eq!(header(&bytes), Header::Ours { level: 2 });
    bytes[4] = 2;
    assert_eq!(header(&bytes), Header::Newer);
    bytes[4] = 0;
    assert_eq!(header(&bytes), Header::Unreadable);
    bytes[0] = b'x';
    assert_eq!(header(&bytes), Header::Unreadable);
    assert_eq!(header(&file()[..7]), Header::Unreadable);
}

#[test]
fn gives_every_whole_record_of_a_file_cut_at_any_byte() {
    let whole = file();
    for length in 0..whole.len() {
        let found = intact(&whole[..length]);
        assert!(ALL.starts_with(&found), "cut at {length}: {found:?}");
        let ends = |count: usize| {
            let payloads = ["names", "first points", "second points"];
            HEADER_LEN
                + payloads[..count]
                    .iter()
                    .map(|p| 32 + p.len())
                    .sum::<usize>()
        };
        let length = length.max(HEADER_LEN);
        assert!(length >= ends(found.len()) && length < ends(found.len() + 1));
    }
}

#[test]
fn loses_at_most_the_record_of_a_flipped_byte() {
    let whole = file();
    for at in HEADER_LEN..whole.len() {
        let mut bytes = whole.clone();
        bytes[at] ^= 0x40;
        let found = intact(&bytes);
        assert_eq!(found.len(), 2, "flip at {at}");
        assert!(found.iter().all(|f| ALL.contains(f)));
        assert!(!is_whole(&bytes), "flip at {at}");
    }
}

#[test]
fn is_not_whole_with_a_torn_tail() {
    let mut bytes = file();
    bytes.extend_from_slice(&record(POINTS, 70, 80, b"torn")[..20]);
    assert!(!is_whole(&bytes));
    assert_eq!(intact(&bytes), ALL);
}
