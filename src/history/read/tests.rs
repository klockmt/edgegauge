use super::*;

const LOAD: SeriesId = SeriesId::CpuLoad1m;

fn range(from_unix_s: i64, step_s: u32, points: u32) -> Range {
    Range {
        from_unix_s,
        step_s,
        points,
    }
}

fn block(samples: &[(i64, f64)]) -> Block {
    let mut block = Block::default();
    for &(time, value) in samples {
        block.push(time, [(&LOAD, Stat::of(value))]);
    }
    block
}

#[test]
fn places_a_point_in_the_step_it_starts_in() {
    let steps = range(100, 60, 3);
    assert_eq!(points_of(99, 10, steps), 0..0);
    assert_eq!(points_of(100, 10, steps), 0..1);
    assert_eq!(points_of(219, 60, steps), 1..2);
    assert_eq!(points_of(280, 10, steps), 3..3);
}

#[test]
fn spreads_a_long_point_over_the_steps_it_covers() {
    let steps = range(100, 10, 12);
    assert_eq!(points_of(100, 60, steps), 0..6);
    assert_eq!(points_of(70, 60, steps), 0..3);
    assert_eq!(points_of(160, 60, steps), 6..12);
    assert_eq!(points_of(215, 60, steps), 12..12);
    assert_eq!(points_of(0, 60, steps), 0..0);
}

#[test]
fn lets_unsynchronised_samples_fill_only_what_is_empty() {
    let mut view = View::default();
    view.memory[0] = block(&[(100, 1.0), (120, 2.0)]);
    view.unsynced = block(&[(110, 7.0), (120, 8.0), (130, 9.0)]);
    let series = query(&view, &[LOAD], range(100, 10, 4)).unwrap();
    assert_eq!(series[0].mean, [Some(1.0), Some(7.0), Some(2.0), Some(9.0)]);
    let samples = raw(&view, &LOAD, 0, 200).unwrap();
    assert_eq!(samples, [(100, 1.0), (120, 2.0), (130, 9.0)]);
}

#[test]
fn gives_the_times_from_the_first_up_to_the_last_asked() {
    let mut view = View::default();
    view.memory[0] = block(&[(100, 1.0), (110, 2.0), (120, 3.0)]);
    assert_eq!(raw(&view, &LOAD, 110, 120).unwrap(), [(110, 2.0)]);
    assert!(
        raw(&view, &SeriesId::CpuUsagePct, 0, 200)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn skips_a_file_removed_since_the_view_was_taken() {
    let mut view = View::default();
    view.files[0].push(Written {
        path: "/nonexistent/s0000000001-l0.egh".into(),
        span: (100, 200),
    });
    assert!(raw(&view, &LOAD, 0, 300).unwrap().is_empty());
}
