use super::*;

fn round_trip(values: &[f64]) -> (Vec<f64>, usize) {
    kept(values, false)
}

fn kept(values: &[f64], exact: bool) -> (Vec<f64>, usize) {
    let mut bytes = Vec::new();
    put_column(&mut bytes, values, exact);
    let mut input = Cursor(&bytes);
    let read = get_column(&mut input, values.len()).unwrap();
    assert!(input.0.is_empty(), "the column was read whole");
    (read, bytes.len())
}

#[test]
fn matches_the_known_crc32() {
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(
        crc32(b"The quick brown fox jumps over the lazy dog"),
        0x414F_A339
    );
}

#[test]
fn keeps_integers_and_three_decimals_exactly() {
    for values in [
        vec![0.0, 1.0, -1.0, 4_294_967_296.0],
        vec![45.3, 45.4, 45.2, 45.3],
        vec![3.875, 3.874, -0.001],
        vec![9_000_000_000_000_000.0, 9_000_000_000_000_001.0],
    ] {
        assert_eq!(round_trip(&values).0, values);
    }
}

#[test]
fn rounds_to_three_decimals_and_large_values_to_integers() {
    assert_eq!(round_trip(&[12.345_678, 0.000_4]).0, [12.346, 0.0]);
    assert_eq!(round_trip(&[123_456.7, 2.2]).0, [123_457.0, 2.0]);
}

#[test]
fn rounds_by_no_more_than_the_stated_bound() {
    let mut x = 0.123_456_789_f64;
    for largest in [1.0, 99_999.0, 100_000.0, 3e9] {
        let values: Vec<f64> = (0..200)
            .map(|_| {
                x = (x * 3.9 * (1.0 - x)).clamp(0.0, 1.0);
                x * largest
            })
            .chain([largest])
            .collect();
        let bound = if largest < 100_000.0 { 0.0005 } else { 0.5 };
        for (read, value) in round_trip(&values).0.iter().zip(&values) {
            assert!(
                (read - value).abs() <= bound + 1e-9,
                "{value} read as {read}"
            );
        }
    }
}

#[test]
fn gives_an_exact_column_back_to_the_last_bit() {
    for values in [
        vec![12.345_678_912, 1.0 / 3.0],
        vec![2.5, 3.456, 0.000_001],
        vec![1e300, -1.5],
        vec![120_000.25, 7.0],
    ] {
        assert_eq!(kept(&values, true).0, values);
    }
    // Plain decimals stay small.
    let watts: Vec<f64> = (0..30).map(|i| f64::from(2_500 + i) / 1000.0).collect();
    assert!(kept(&watts, true).1 < 16);
}

#[test]
fn keeps_byte_counts_to_the_byte_and_rates_to_a_whole_byte_from_100_000() {
    // Memory, an empty swap, an 8 TB disk and 9 PB, near the last integer an `f64` holds.
    let sizes = [
        5_905_580_032.0,
        0.0,
        8_001_563_222_016.0,
        9_007_199_254_740_991.0,
    ];
    assert_eq!(round_trip(&sizes).0, sizes);
    // A rate is a quotient: one busy sample makes its whole block whole bytes per second.
    assert_eq!(round_trip(&[0.4, 1_234_567.89]).0, [0.0, 1_234_568.0]);
    assert_eq!(round_trip(&[0.4, 99_999.999_9]).0, [0.4, 100_000.0]);
}

#[test]
fn keeps_what_cannot_be_scaled_as_it_is() {
    let huge = [1e300, -2.5, f64::INFINITY];
    assert_eq!(round_trip(&huge).0, huge);
}

#[test]
fn takes_few_bytes_for_steady_and_regular_columns() {
    let constant = [7_000_000.0; 300];
    assert!(round_trip(&constant).1 <= 6);
    // Kibibytes: the common factor is taken out.
    let kib: Vec<f64> = (0..30).map(|i| f64::from(1024 * (4_000 + i % 3))).collect();
    assert!(round_trip(&kib).1 <= 16);
    let clock: Vec<f64> = (0..30)
        .map(|i| 1_700_000_000.0 + 10.0 * f64::from(i))
        .collect();
    assert!(round_trip(&clock).1 <= 16);
    assert_eq!(round_trip(&[]).1, 0);
}

#[test]
fn refuses_cut_or_impossible_bytes_without_panicking() {
    let mut bytes = Vec::new();
    put_column(&mut bytes, &[1.0, 500.0, 2.0], false);
    for length in 0..bytes.len() {
        assert_eq!(get_column(&mut Cursor(&bytes[..length]), 3), None);
    }
    assert_eq!(get_column(&mut Cursor(&[15, 0, 0]), 1), None);
    assert_eq!(get_column(&mut Cursor(&[0, 0, 64]), 1), None);
    assert_eq!(get_column(&mut Cursor(&[RAW]), usize::MAX), None);
    assert_eq!(Cursor(&[0x80; 11]).varint(), None);
}

#[test]
fn reads_back_varints_and_signs() {
    for value in [0, 1, 127, 128, 300, u64::MAX] {
        let mut bytes = Vec::new();
        put_varint(&mut bytes, value);
        assert_eq!(Cursor(&bytes).varint(), Some(value));
    }
    for value in [0, 1, -1, i64::MAX, i64::MIN] {
        assert_eq!(unzigzag(zigzag(value)), value);
    }
}
