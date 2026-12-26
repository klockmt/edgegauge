use super::*;

const LOAD: SeriesId = SeriesId::CpuLoad1m;

fn value(memory: &mut Memory, time: i64, value: f64) {
    memory.record(time, &[(LOAD, value)]);
}

fn point(block: &Block) -> Vec<(i64, Stat)> {
    let column = block.series.get(&LOAD).into_iter().flatten();
    column
        .map(|&(row, s)| (block.times[row as usize], s))
        .collect()
}

#[test]
fn makes_points_of_the_samples_each_level_covers() {
    let mut memory = Memory::new();
    for (time, v) in [(0, 2.0), (10, 6.0), (60, 1.0), (70, f64::NAN)] {
        value(&mut memory, time, v);
    }
    let minutes = memory.rollups[0].unwritten(&[LOAD]);
    let stat = |mean, min, max, count, span_s| Stat {
        mean,
        min,
        max,
        count,
        span_s,
    };
    assert_eq!(
        point(&minutes),
        [
            (0, stat(4.0, 2.0, 6.0, 2, 10)),
            (60, stat(1.0, 1.0, 1.0, 1, 0))
        ]
    );
    // The pause before the third sample ends the hour's first point.
    let hour = memory.rollups[2].unwritten(&[LOAD]);
    assert_eq!(
        point(&hour),
        [
            (0, stat(4.0, 2.0, 6.0, 2, 10)),
            (60, stat(1.0, 1.0, 1.0, 1, 0))
        ]
    );
    assert_eq!(memory.newest, Some(70));
}

#[test]
fn hands_out_a_level_once_it_has_waited() {
    let mut memory = Memory::new();
    for time in (0..3_700).step_by(10) {
        value(&mut memory, time, 1.0);
    }
    let due = memory.take_due(false);
    assert_eq!(due[0].times.len(), 370);
    assert_eq!(due[1].times.len(), 61);
    assert_eq!(due[2].span(), None);
    memory.put_back(due);
    assert_eq!(memory.pending.times.len(), 360, "bounded");
    assert_eq!(memory.rollups[0].pending.times.len(), 61);
    let all = memory.take_due(true);
    // The open points are not handed out: the next samples belong to them.
    assert_eq!(all[2].times, [0, 900, 1_800, 2_700]);
    assert_eq!(all[3].times, [0]);
}

/// A figure there at every other sample is a pause each time.
fn flapping(memory: &mut Memory, times: std::ops::Range<i64>, series: u32) {
    for time in times.step_by(20) {
        let ids = (0..series).map(SeriesId::CoreUsagePct);
        memory.record(time, &ids.map(|id| (id, 1.0)).collect::<Vec<_>>());
    }
}

#[test]
fn keeps_a_few_points_of_a_series_that_comes_and_goes() {
    let mut memory = Memory::new();
    flapping(&mut memory, 0..3_600, 1);
    let hour = memory.rollups[2].unwritten(&[SeriesId::CoreUsagePct(0)]);
    assert_eq!(hour.points(), MOST_PIECES as usize);
}

#[test]
fn hands_out_a_level_early_when_it_holds_many_points() {
    let mut memory = Memory::new();
    flapping(&mut memory, 0..1_800, 2_000);
    assert!(memory.take_due(false)[1].points() > MOST_POINTS);
    assert_eq!(memory.rollups[0].pending.points(), 0);
}

#[test]
fn ends_the_open_points_when_the_clock_goes_back() {
    let mut memory = Memory::new();
    value(&mut memory, 7_200, 1.0);
    memory.close_all();
    value(&mut memory, 100, 2.0);
    assert_eq!(memory.rollups[2].pending.times, [7_200]);
    assert_eq!(memory.rollups[2].unwritten(&[LOAD]).times, [7_200, 100]);
}

#[test]
fn holds_one_hour_of_unsynchronised_samples() {
    let mut memory = Memory::new();
    for time in 0..400 {
        memory.hold(time, &[(LOAD, 1.0)]);
    }
    assert_eq!(memory.unsynced.span(), Some((40, 399)));
    assert_eq!(memory.newest, None);
    assert_eq!(memory.pending.span(), None);
}

fn written(spans: &[(i64, i64)]) -> Vec<Written> {
    let file = |&span: &(i64, i64)| Written {
        path: "x".into(),
        span,
    };
    spans.iter().map(file).collect()
}

#[test]
fn takes_the_files_since_the_clock_last_went_back() {
    let spans = |files: Vec<Written>| files.iter().map(|f| f.span).collect::<Vec<_>>();
    let newest_first = written(&[(500, 600), (300, 400), (350, 900), (0, 100)]);
    assert_eq!(spans(timeline(newest_first)), [(300, 400), (500, 600)]);
    assert!(timeline(Vec::new()).is_empty());
}
