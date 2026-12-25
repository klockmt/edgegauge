use super::*;

const LOAD: SeriesId = SeriesId::CpuLoad1m;
const USAGE: SeriesId = SeriesId::CpuUsagePct;

fn sample() -> Block {
    let mut block = Block::default();
    let mount = SeriesId::DiskUsedBytes("/var".to_owned());
    block.push(100, [(&LOAD, Stat::of(0.5)), (&mount, Stat::of(4096.0))]);
    block.push(110, [(&LOAD, Stat::of(0.75))]);
    let stat = Stat {
        mean: 2.5,
        min: 1.0,
        max: 4.0,
        count: 6,
        span_s: 50,
    };
    block.push(120, [(&LOAD, Stat::of(1.0)), (&mount, stat)]);
    block
}

fn read_back(block: &Block, level: usize) -> Vec<(SeriesId, i64, Stat)> {
    let mut numbers = HashMap::new();
    let names = read_names(&new_names(block, &mut numbers).unwrap());
    let names: HashMap<u32, usize> = names.iter().map(|(n, id)| (*n, position(id))).collect();
    let mut all = Vec::new();
    let bytes = encode(block, level, &numbers);
    let ids: Vec<&SeriesId> = block.series.keys().collect();
    decode(
        &bytes,
        level,
        |n| names.get(&n).copied(),
        |k, t, s| all.push((ids[k].clone(), t, s)),
    )
    .unwrap();
    all
}

fn position(id: &SeriesId) -> usize {
    sample().series.keys().position(|k| k == id).unwrap()
}

#[test]
fn reads_back_gaps_and_every_figure_of_a_coarse_level() {
    let block = sample();
    let expected: Vec<_> = block
        .series
        .iter()
        .flat_map(|(id, column)| {
            column
                .iter()
                .map(|(row, stat)| (id.clone(), block.times[*row as usize], *stat))
        })
        .collect();
    assert_eq!(read_back(&block, 1), expected);
}

#[test]
fn keeps_only_the_value_at_the_first_level() {
    let mount = SeriesId::DiskUsedBytes("/var".to_owned());
    let last = read_back(&sample(), 0)
        .into_iter()
        .rfind(|(id, _, _)| *id == mount);
    assert_eq!(last, Some((mount, 120, Stat::of(2.5))));
}

#[test]
fn names_each_series_once_and_skips_the_unknown_ones() {
    let mut numbers = HashMap::new();
    assert!(new_names(&sample(), &mut numbers).is_some());
    assert_eq!(new_names(&sample(), &mut numbers), None);
    // Series 7 with a name of a later version, then series 8 with a known one.
    let mut bytes = vec![7, 9];
    bytes.extend(b"gpu.watts");
    bytes.extend([8, 11]);
    bytes.extend(b"cpu.load_1m");
    assert_eq!(read_names(&bytes), [(8, LOAD)]);
}

#[test]
fn drops_the_oldest_rows_and_copies_single_series() {
    let mut block = sample();
    block.keep_newest(2);
    assert_eq!(block.span(), Some((110, 120)));
    assert_eq!(block.series[&LOAD][0], (0, Stat::of(0.75)));
    let only = block.only(&[LOAD, USAGE]);
    assert_eq!(only.series.len(), 1);
    block.keep_newest(0);
    assert_eq!((block.span(), block.series.len()), (None, 0));
}

#[test]
fn splits_at_gaps_longer_than_a_point_and_five_minutes() {
    let mut block = Block::default();
    for (time, value) in [(0, 1.0), (10, 2.0), (320, 3.0), (631, 4.0), (641, 5.0)] {
        block.push(time, [(&LOAD, Stat::of(value))]);
    }
    assert_eq!(block.runs(10), [0..3, 3..5]);
    assert_eq!(block.spans(10).collect::<Vec<_>>(), [(0, 320), (631, 641)]);
    assert_eq!(block.runs(3_600).len(), 1);
    let second = block.rows(3..5);
    assert_eq!(second.times, [631, 641]);
    assert_eq!(
        second.series[&LOAD],
        [(0, Stat::of(4.0)), (1, Stat::of(5.0))]
    );
    assert!(Block::default().runs(10).is_empty());
}

#[test]
fn ignores_a_second_point_of_the_same_series_in_a_row() {
    let mut block = Block::default();
    block.push(5, [(&USAGE, Stat::of(1.0)), (&USAGE, Stat::of(2.0))]);
    assert_eq!(block.series[&USAGE], [(0, Stat::of(1.0))]);
}

#[test]
fn refuses_bytes_that_are_not_a_block() {
    let mut numbers = HashMap::new();
    new_names(&sample(), &mut numbers);
    let bytes = encode(&sample(), 1, &numbers);
    for length in 0..bytes.len() {
        assert_eq!(decode(&bytes[..length], 1, Some, |_, _, _| {}), None);
    }
    assert_eq!(
        decode(&[0xFF, 0xFF, 0xFF, 0x7F], 0, Some, |_, _, _| {}),
        None
    );
}
