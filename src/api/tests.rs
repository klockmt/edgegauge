use super::*;

fn problem(level: Level) -> Problem {
    Problem {
        level,
        code: ProblemCode::DiskUsed,
        section: Section::Disks,
        subject: Some("/".to_owned()),
        plugin: None,
        value: Some(96.0),
        unit: Some(Unit::Pct),
        since_s: 60,
    }
}

#[test]
fn takes_the_worst_level_as_the_state() {
    assert_eq!(State::of(&[]), State::Ok);
    assert_eq!(State::of(&[problem(Level::Attention)]), State::Attention);
    let both = [problem(Level::Attention), problem(Level::Problem)];
    assert_eq!(State::of(&both), State::Problem);
}

#[test]
fn sends_every_unread_figure_as_null() {
    let json = serde_json::to_value(Status::default()).unwrap();
    assert_eq!(json["schema"], "edgegauge.status/v1");
    for path in [
        "/cpu/usage_pct",
        "/memory/total_bytes",
        "/disks",
        "/machine/name",
        "/containers",
    ] {
        let value = json
            .pointer(path)
            .unwrap_or_else(|| panic!("{path} is missing"));
        assert!(value.is_null(), "{path}");
    }
}

#[test]
fn names_periods_and_shapes_as_the_page_uses_them() {
    for period in Period::ALL {
        let json = serde_json::to_value(period).unwrap();
        assert_eq!(json, period.name());
    }
    assert_eq!(Period::Minutes10.points() * Period::Minutes10.step_s(), 600);
    assert_eq!(Period::Hour.points() * Period::Hour.step_s(), 3600);
    assert_eq!(Period::Day.points() * Period::Day.step_s(), 86_400);
    assert_eq!(Period::Week.points() * Period::Week.step_s(), 604_800);
}

#[test]
fn answers_gaps_of_the_asked_length() {
    let series = Series::gaps(SeriesId::CpuUsagePct, 3);
    let range = Range {
        from_unix_s: 100,
        step_s: 10,
        points: 3,
    };
    let answer = HistoryAnswer::new(range, vec![series]);
    let json = serde_json::to_string(&answer).unwrap();
    assert!(
        json.contains(r#""schema":"edgegauge.history/v1","from_unix_s":100"#),
        "{json}"
    );
    assert!(json.contains(r#""mean":[null,null,null]"#), "{json}");
}

#[test]
fn lists_every_period_in_the_capabilities() {
    let capabilities = Capabilities::new(vec![SeriesId::CpuUsagePct], None, false);
    assert_eq!(capabilities.periods.len(), 4);
    assert_eq!(capabilities.sample_interval_s, 10);
    assert_eq!(capabilities.agent_version, env!("CARGO_PKG_VERSION"));
}

/// What the agent may have to hold for each connection that asks and does not read.
#[test]
fn keeps_the_largest_history_answer_near_a_megabyte() {
    let range = Range {
        from_unix_s: 4_102_444_800,
        step_s: 3600,
        points: MAX_POINTS,
    };
    // Disk bytes with a mean: about as long as a figure gets.
    let column = vec![Some(100_000_000_000.0 / 3.0); MAX_POINTS as usize];
    let series = (0..MAX_SERIES).map(|core| Series {
        id: SeriesId::CoreFrequencyMhz(core as u32),
        mean: column.clone(),
        min: column.clone(),
        max: column.clone(),
    });
    let answer = HistoryAnswer::new(range, series.collect());
    let bytes = serde_json::to_vec(&answer).unwrap().len();
    assert!(bytes > 500_000 && bytes < 1_100_000, "{bytes} bytes");
}
