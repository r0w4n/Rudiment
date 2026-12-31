use super::*;
use crate::{Hand, paradiddle};

fn obs(ms: f64, instrument: Instrument) -> ObservedHit {
    ObservedHit {
        timestamp_ms: ms,
        instrument,
        articulation: Articulation::Unspecified,
        velocity: 100,
        source: InputSource::Demo,
        raw_note: None,
        raw_channel: None,
    }
}

fn rhythm_hits(beats: &[f64]) -> Vec<ExpectedHit> {
    beats
        .iter()
        .enumerate()
        .map(|(index, beat)| ExpectedHit {
            id: format!("rhythm-{index}"),
            tick: (*beat * 480.0).round() as u64,
            beat: *beat,
            notation_beat: *beat,
            raw_duration_ticks: Some(20),
            notation_duration_beats: 0.25,
            instrument: Instrument::Snare,
            articulation: Articulation::Center,
            velocity: 100,
            accent: false,
            grace: false,
            hand: Hand::Unknown,
            channel: 9,
            note: 38,
        })
        .collect()
}

#[test]
fn perfect_is_100_and_deterministic() {
    let e = paradiddle();
    let o: Vec<_> = e
        .hits
        .iter()
        .map(|h| obs(h.beat * 1000.0, Instrument::Snare))
        .collect();
    let a = score_session(&e.hits, &o, 60.0, 0.0, 0.0);
    let b = score_session(&e.hits, &o, 60.0, 0.0, 0.0);
    assert_eq!(a.score, Some(100.0));
    assert_eq!(a, b);
    assert_eq!(a.scoring_version, SCORING_VERSION);
}
#[test]
fn early_late_and_missing_extra_classify() {
    let e = paradiddle();
    let mut o = vec![obs(-61.0, Instrument::Snare), obs(561.0, Instrument::Snare)];
    o.push(obs(9_999.0, Instrument::Snare));
    let s = score_session(&e.hits[..3], &o, 60.0, 0.0, 0.0);
    assert_eq!(s.results[0].judgement, Judgement::Early);
    assert_eq!(s.results[1].judgement, Judgement::Late);
    assert_eq!(s.missed, 1);
    assert_eq!(s.extras, 1);
    assert!(s.score.unwrap() < 100.0);
}
#[test]
fn wrong_instrument_never_matches() {
    let e = paradiddle();
    let s = score_session(&e.hits[..1], &[obs(0.0, Instrument::Kick)], 60.0, 0.0, 0.0);
    assert_eq!(s.matched, 0);
    assert_eq!(s.wrong_instrument, 1);

    let mut closed_hat = e.hits[0].clone();
    closed_hat.instrument = Instrument::ClosedHat;
    closed_hat.articulation = Articulation::Closed;
    closed_hat.note = 42;
    let open = score_session(
        &[closed_hat],
        &[obs(0.0, Instrument::OpenHat)],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(open.matched, 0);
    assert_eq!(open.wrong_instrument, 1);
}
#[test]
fn pedal_hi_hat_identities_match_without_matching_other_drums() {
    // GM44 parses as a closed-hat strike with pedal articulation.
    let mut expected = paradiddle().hits[0].clone();
    expected.instrument = Instrument::ClosedHat;
    expected.articulation = Articulation::Pedal;
    expected.note = 44;
    let mut pedal = obs(0.0, Instrument::PedalHat);
    pedal.articulation = Articulation::Pedal;
    let matched = score_session(&[expected.clone()], &[pedal.clone()], 60.0, 0.0, 0.0);
    assert_eq!(matched.matched, 1);
    assert_eq!(matched.wrong_instrument, 0);
    assert_eq!(matched.missed, 0);

    // The reverse identity is equivalent too: a stored `pedal_hat`
    // expected note accepts the GM44 closed-hat/pedal strike.
    let mut stored_pedal = expected.clone();
    stored_pedal.instrument = Instrument::PedalHat;
    let mut gm44 = obs(0.0, Instrument::ClosedHat);
    gm44.articulation = Articulation::Pedal;
    let reverse = score_session(&[stored_pedal], &[gm44], 60.0, 0.0, 0.0);
    assert_eq!(reverse.matched, 1);
    assert_eq!(reverse.wrong_instrument, 0);

    // A genuinely different cymbal remains a wrong instrument.
    let wrong = score_session(
        &[expected],
        &[obs(0.0, Instrument::OpenHat)],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(wrong.matched, 0);
    assert_eq!(wrong.wrong_instrument, 1);
    assert_eq!(wrong.missed, 1);
}
#[test]
fn close_hits_are_not_double_matched() {
    let e = paradiddle();
    let s = score_session(&e.hits[..2], &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
    assert_eq!(s.matched, 1);
    assert_eq!(s.missed, 1);
}
#[test]
fn final_hit_inside_window_is_not_missed() {
    let e = paradiddle();
    let last = e.hits.last().unwrap().clone();
    let target = last.beat * 1000.0;
    let s = score_session(
        &[last],
        &[obs(target + 89.0, Instrument::Snare)],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(s.matched, 1);
    assert_eq!(s.missed, 0);
    assert_eq!(s.results[0].judgement, Judgement::Late);
}
#[test]
fn scoring_uses_tempo_map_times_without_changing_notation_beats() {
    let exercise = rhythm_hits(&[0.0, 1.0, 2.0]);
    let tempo_map = [
        TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 120.0,
        },
        TempoChange {
            tick: 480,
            beat: 1.0,
            bpm: 60.0,
        },
    ];
    let observed = [
        obs(0.0, Instrument::Snare),
        obs(500.0, Instrument::Snare),
        obs(1500.0, Instrument::Snare),
    ];
    let summary = score_session_with_tempo_map(
        &exercise,
        &observed,
        120.0,
        0.0,
        0.0,
        ScoringConfig::default(),
        &tempo_map,
    );
    assert_eq!(summary.matched, 3);
    assert_eq!(
        summary
            .results
            .iter()
            .map(|result| result.expected_beat.unwrap())
            .collect::<Vec<_>>(),
        vec![0.0, 1.0, 2.0]
    );
}
#[test]
fn configurable_timing_boundaries_and_simultaneous_hits_are_deterministic() {
    let e = paradiddle();
    let mut simultaneous = vec![e.hits[0].clone(), e.hits[0].clone()];
    simultaneous[1].id = "second".into();
    let observed = vec![obs(10.0, Instrument::Snare), obs(35.0, Instrument::Snare)];
    let config = ScoringConfig {
        perfect_ms: 12.0,
        good_ms: 35.0,
        ..ScoringConfig::default()
    };
    let a = score_session_with_config(&simultaneous, &observed, 60.0, 0.0, 0.0, config);
    let b = score_session_with_config(&simultaneous, &observed, 60.0, 0.0, 0.0, config);
    assert_eq!(a, b);
    assert_eq!(a.matched, 2);
    assert!(a.results[0].excellent);
    assert!(!a.results[1].excellent);
    assert_eq!(a.results[1].judgement, Judgement::Good);
}

fn expected_sequence(count: usize, spacing_beats: f64) -> Vec<ExpectedHit> {
    let template = paradiddle().hits[0].clone();
    (0..count)
        .map(|index| ExpectedHit {
            id: format!("expected-{index}"),
            tick: (index as f64 * spacing_beats * 480.0).round() as u64,
            beat: index as f64 * spacing_beats,
            notation_beat: index as f64 * spacing_beats,
            ..template.clone()
        })
        .collect()
}

#[test]
fn timing_boundaries_are_exact_and_have_no_gaps() {
    let config = ScoringConfig::default();
    for error in [-20.0, 0.0, 20.0] {
        assert_eq!(config.classify(error), Judgement::Perfect);
    }
    for error in [-60.0, -20.000_001, 20.000_001, 60.0] {
        assert_eq!(config.classify(error), Judgement::Good);
    }
    assert_eq!(config.classify(-60.000_001), Judgement::Early);
    assert_eq!(config.classify(-100.0), Judgement::Early);
    assert_eq!(config.classify(60.000_001), Judgement::Late);
    assert_eq!(config.classify(100.0), Judgement::Late);
    assert_eq!(config.classify(-100.000_001), Judgement::Missed);
    assert_eq!(config.classify(100.000_001), Judgement::Missed);
}

#[test]
fn performance_timestamps_keep_subdivision_independent_precision_for_demo_and_midi() {
    let expected = expected_sequence(7, 1.0);
    let offsets = [0.0, 7.0, 20.0, 43.0, 80.0, -35.0, -101.0];
    let judgements = [
        Judgement::Perfect,
        Judgement::Perfect,
        Judgement::Perfect,
        Judgement::Good,
        Judgement::Late,
        Judgement::Good,
    ];
    let start_ms = 10_000.0;

    for source in [InputSource::Demo, InputSource::Midi] {
        let observed = expected
            .iter()
            .zip(offsets)
            .map(|(hit, offset)| ObservedHit {
                timestamp_ms: start_ms + hit.beat * 1000.0 + offset,
                instrument: hit.instrument,
                articulation: hit.articulation,
                velocity: 100,
                source,
                raw_note: (source == InputSource::Midi).then_some(38),
                raw_channel: (source == InputSource::Midi).then_some(10),
            })
            .collect::<Vec<_>>();
        let summary = score_session(&expected, &observed, 60.0, start_ms, 0.0);

        assert_eq!(summary.matched, 6);
        assert_eq!(summary.missed, 1);
        assert_eq!(summary.extras, 1);
        for index in 0..6 {
            let result = &summary.results[index];
            assert_eq!(result.observed_ms, Some(observed[index].timestamp_ms));
            assert_eq!(
                result.actual_timestamp_ms,
                Some(observed[index].timestamp_ms)
            );
            assert_eq!(result.error_ms, Some(offsets[index]));
            assert_eq!(result.judgement, judgements[index]);
        }
        assert_eq!(summary.results[6].judgement, Judgement::Missed);
        let unmatched = summary.results.last().unwrap();
        assert_eq!(unmatched.judgement, Judgement::Extra);
        assert_eq!(unmatched.observed_ms, Some(observed[6].timestamp_ms));
        assert_eq!(
            unmatched.actual_timestamp_ms,
            Some(observed[6].timestamp_ms)
        );
    }
}

#[test]
fn irregular_hits_and_bar_boundaries_retain_fractional_ms_at_different_tempos() {
    let template = paradiddle().hits[0].clone();
    for (bpm, beats, offsets) in [
        (60.0, [1.0, 1.137], [7.125, -35.375]),
        (120.0, [3.75, 4.25], [7.25, -35.5]),
    ] {
        let expected = beats
            .into_iter()
            .enumerate()
            .map(|(index, beat)| ExpectedHit {
                id: format!("precision-{bpm}-{index}"),
                beat,
                notation_beat: beat,
                ..template.clone()
            })
            .collect::<Vec<_>>();
        let observed = expected
            .iter()
            .zip(offsets)
            .map(|(hit, offset)| ObservedHit {
                timestamp_ms: elapsed_ms_at_beat(hit.beat, bpm, &[]) + offset,
                instrument: hit.instrument,
                articulation: hit.articulation,
                velocity: 100,
                source: InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(10),
            })
            .collect::<Vec<_>>();
        let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
        assert_eq!(summary.matched, 2);
        for index in 0..2 {
            assert_eq!(
                summary.results[index].observed_ms,
                Some(observed[index].timestamp_ms)
            );
            assert!((summary.results[index].error_ms.unwrap() - offsets[index]).abs() < 0.000_001);
        }
    }
}

#[test]
fn note_scores_follow_the_documented_judgement_weights() {
    let config = ScoringConfig::default();
    for (error, expected_score) in [
        (0.0, 100.0),
        (20.0, 100.0),
        (20.000_001, 95.0),
        (60.0, 95.0),
        (60.000_001, 60.0),
        (100.0, 60.0),
        (100.000_001, 0.0),
    ] {
        assert!((config.note_score(error) - expected_score).abs() < 0.000_001);
        assert!((config.note_score(-error) - expected_score).abs() < 0.000_001);
    }
}

#[test]
fn acceptance_perfect_and_single_good_scores() {
    let expected = expected_sequence(100, 0.25);
    let perfect_observed = expected
        .iter()
        .enumerate()
        .map(|(index, hit)| {
            obs(
                hit.beat * 1000.0 + if index % 2 == 0 { -15.0 } else { 15.0 },
                hit.instrument,
            )
        })
        .collect::<Vec<_>>();
    let perfect = score_session(&expected, &perfect_observed, 60.0, 0.0, 0.0);
    assert_eq!(perfect.score, Some(100.0));
    assert_eq!(
        perfect
            .results
            .iter()
            .filter(|result| result.judgement == Judgement::Perfect)
            .count(),
        100
    );

    let mut mostly_perfect = perfect_observed;
    mostly_perfect[99].timestamp_ms = expected[99].beat * 1000.0 + 22.5;
    let summary = score_session(&expected, &mostly_perfect, 60.0, 0.0, 0.0);
    assert_eq!(summary.score, Some(100.0));
    assert_eq!(
        summary
            .results
            .iter()
            .filter(|result| result.judgement == Judgement::Good)
            .count(),
        1
    );
}

#[test]
fn documented_example_scores_86_and_awards_two_stars() {
    let expected = expected_sequence(4, 0.5);
    let observed = expected
        .iter()
        .enumerate()
        .map(|(index, hit)| {
            let offset = if index == 3 { -61.0 } else { 30.0 };
            obs(hit.beat * 1000.0 + offset, hit.instrument)
        })
        .collect::<Vec<_>>();
    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
    assert_eq!(summary.score, Some(86.3));
    assert_eq!(
        performance_rating(&summary),
        PerformanceRating {
            stars: 2,
            award: PerformanceAward::TwoStars,
        }
    );
}

#[test]
fn completion_and_gold_mastery_remain_distinct() {
    let expected = expected_sequence(4, 0.5);
    let all_good = expected
        .iter()
        .map(|hit| obs(hit.beat * 1000.0 + 30.0, hit.instrument))
        .collect::<Vec<_>>();
    let completed = score_session(&expected, &all_good, 60.0, 0.0, 0.0);
    assert_eq!(completed.score, Some(95.0));
    assert_eq!(
        performance_rating(&completed).award,
        PerformanceAward::Completed
    );

    let all_perfect = expected
        .iter()
        .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
        .collect::<Vec<_>>();
    let mastered = score_session(&expected, &all_perfect, 60.0, 0.0, 0.0);
    assert_eq!(
        performance_rating(&mastered).award,
        PerformanceAward::Mastered
    );
}

#[test]
fn acceptance_late_missed_and_extra_scenarios() {
    let expected = expected_sequence(100, 0.5);
    let late_observed = expected
        .iter()
        .map(|hit| obs(hit.beat * 1000.0 + 61.0, hit.instrument))
        .collect::<Vec<_>>();
    let late = score_session(&expected, &late_observed, 60.0, 0.0, 0.0);
    assert_eq!(late.score, Some(60.0));
    assert_eq!(late.signed_mean_error_ms, Some(61.0));
    assert_eq!(late.timing_consistency_ms, Some(0.0));
    assert!(
        late.results
            .iter()
            .all(|result| result.judgement == Judgement::Late)
    );

    let first_ninety = expected
        .iter()
        .take(90)
        .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
        .collect::<Vec<_>>();
    let missed = score_session(&expected, &first_ninety, 60.0, 0.0, 0.0);
    assert_eq!(missed.missed, 10);
    assert_eq!(missed.score, Some(90.0));

    let mut with_extras = expected
        .iter()
        .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
        .collect::<Vec<_>>();
    with_extras.extend((0..5).map(|index| obs(100_000.0 + index as f64, Instrument::Snare)));
    let extra = score_session(&expected, &with_extras, 60.0, 0.0, 0.0);
    assert_eq!(extra.extras, 5);
    assert_eq!(extra.score, Some(97.5));
}

#[test]
fn optimal_matching_handles_rapid_repeats_duplicates_and_simultaneous_drums() {
    let rapid = expected_sequence(2, 0.09);
    let rapid_observed = [obs(80.0, Instrument::Snare), obs(170.0, Instrument::Snare)];
    let rapid_summary = score_session(&rapid, &rapid_observed, 60.0, 0.0, 0.0);
    assert_eq!(rapid_summary.matched, 2);
    assert_eq!(rapid_summary.missed, 0);

    let duplicate = score_session(
        &rapid[..1],
        &[obs(0.0, Instrument::Snare), obs(1.0, Instrument::Snare)],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(duplicate.matched, 1);
    assert_eq!(duplicate.extras, 1);
    assert_eq!(duplicate.score, Some(50.0));

    let mut simultaneous = vec![rapid[0].clone(), rapid[0].clone()];
    simultaneous[1].id = "kick".into();
    simultaneous[1].instrument = Instrument::Kick;
    simultaneous[1].note = 36;
    simultaneous.push(ExpectedHit {
        id: "closed-hat".into(),
        instrument: Instrument::ClosedHat,
        articulation: Articulation::Closed,
        note: 42,
        ..rapid[0].clone()
    });
    let simultaneous_summary = score_session(
        &simultaneous,
        &[
            obs(5.0, Instrument::Kick),
            obs(-5.0, Instrument::Snare),
            obs(3.0, Instrument::ClosedHat),
        ],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(simultaneous_summary.matched, 3);
    assert_eq!(simultaneous_summary.score, Some(100.0));
}

#[test]
fn limb_independent_patterns_score_simultaneous_and_alternating_hits_separately() {
    let template = paradiddle().hits[0].clone();
    let expected =
        |id: &str, beat: f64, instrument: Instrument, hand: Hand, note: u8| ExpectedHit {
            id: id.into(),
            tick: (beat * 480.0).round() as u64,
            beat,
            notation_beat: beat,
            instrument,
            hand,
            note,
            ..template.clone()
        };
    // An ostinato (kick + closed hat) under an alternating snare reading
    // line, exactly the shape a limb-independence pathway produces.
    let hits = vec![
        expected("snare-r-0", 0.0, Instrument::Snare, Hand::R, 38),
        expected("kick-0", 0.0, Instrument::Kick, Hand::Unknown, 36),
        expected("hat-0", 0.0, Instrument::ClosedHat, Hand::R, 42),
        expected("snare-l-1", 0.5, Instrument::Snare, Hand::L, 38),
        expected("snare-r-2", 1.0, Instrument::Snare, Hand::R, 38),
        expected("kick-2", 1.0, Instrument::Kick, Hand::Unknown, 36),
        expected("hat-2", 1.0, Instrument::ClosedHat, Hand::R, 42),
        expected("snare-l-3", 1.5, Instrument::Snare, Hand::L, 38),
    ];
    // Deliberately delivered out of order and slightly offset: matching is
    // by instrument and event time, not arrival order.
    let observed = vec![
        obs(502.0, Instrument::Snare),
        obs(4.0, Instrument::Kick),
        obs(-3.0, Instrument::Snare),
        obs(2.0, Instrument::ClosedHat),
        obs(1498.0, Instrument::Snare),
        obs(998.0, Instrument::Kick),
        obs(999.0, Instrument::Snare),
        obs(1003.0, Instrument::ClosedHat),
    ];
    let summary = score_session(&hits, &observed, 60.0, 0.0, 0.0);
    assert_eq!(summary.matched, hits.len());
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.wrong_instrument, 0);
    for result in &summary.results {
        if let Some(id) = &result.expected_id {
            assert!(result.observed_ms.is_some(), "{id} was not matched");
        }
    }

    // Dropping one kick misses only the kick: the alternating snare and
    // the hat settle independently instead of losing their notes to it.
    let without_kick: Vec<_> = observed
        .iter()
        .filter(|hit| {
            !(hit.instrument == Instrument::Kick && (hit.timestamp_ms - 1000.0).abs() < 10.0)
        })
        .cloned()
        .collect();
    let summary = score_session(&hits, &without_kick, 60.0, 0.0, 0.0);
    assert_eq!(summary.matched, hits.len() - 1);
    assert_eq!(summary.missed, 1);
    let missed: Vec<_> = summary
        .results
        .iter()
        .filter(|result| result.missed)
        .collect();
    assert_eq!(missed.len(), 1);
    assert_eq!(missed[0].expected_id.as_deref(), Some("kick-2"));
    assert_eq!(missed[0].instrument, Instrument::Kick);
    assert!(
        summary
            .results
            .iter()
            .filter(|result| {
                result
                    .expected_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with("snare") || id.starts_with("hat"))
            })
            .all(|result| !result.missed)
    );

    // A single strike on one pad cannot satisfy two same-instrument notes
    // at the same instant. The generator therefore never encodes a
    // same-pad unison as two expected notes.
    let unison = vec![
        expected("pad-r", 0.0, Instrument::Snare, Hand::R, 38),
        expected("pad-l", 0.0, Instrument::Snare, Hand::L, 38),
    ];
    let summary = score_session(&unison, &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
    assert_eq!(summary.matched, 1);
    assert_eq!(summary.missed, 1);
}

#[test]
fn offsets_statistics_empty_sessions_and_rounding_are_accurate() {
    let expected = expected_sequence(2, 1.0);
    let calibrated = score_session(
        &expected[..1],
        &[obs(50.0, Instrument::Snare)],
        60.0,
        0.0,
        50.0,
    );
    assert_eq!(calibrated.results[0].error_ms, Some(0.0));
    assert_eq!(calibrated.score, Some(100.0));

    let statistics = score_session(
        &expected,
        &[
            obs(-10.0, Instrument::Snare),
            obs(1020.0, Instrument::Snare),
        ],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(statistics.signed_mean_error_ms, Some(5.0));
    assert_eq!(statistics.mean_abs_error_ms, Some(15.0));
    assert_eq!(statistics.timing_consistency_ms, Some(15.0));

    let empty = score_session(&[], &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
    assert_eq!(empty.score, None);
    assert_eq!(empty.extras, 1);
    assert_eq!(empty.timing_consistency_ms, None);

    let hundred = expected_sequence(100, 0.5);
    let almost_perfect = hundred
        .iter()
        .enumerate()
        .map(|(index, hit)| {
            obs(
                hit.beat * 1000.0 + if index == 0 { 20.000_001 } else { 0.0 },
                hit.instrument,
            )
        })
        .collect::<Vec<_>>();
    let rounded = score_session(&hundred, &almost_perfect, 60.0, 0.0, 0.0);
    assert_eq!(rounded.score, Some(100.0));
    assert_ne!(rounded.results[0].judgement, Judgement::Perfect);
}
fn dense_expected(count: usize, spacing_ms: f64) -> Vec<ExpectedHit> {
    let template = paradiddle().hits[0].clone();
    (0..count)
        .map(|index| ExpectedHit {
            id: format!("dense-{index}"),
            beat: index as f64 * spacing_ms / 1000.0,
            notation_beat: index as f64 * spacing_ms / 1000.0,
            tick: index as u64,
            ..template.clone()
        })
        .collect()
}

#[derive(Clone, Default)]
struct ReferencePlan {
    utility: i32,
    matches: usize,
    exact: usize,
    error_ns: i64,
    pairs: Vec<(usize, usize)>,
}

fn reference_preferred(candidate: &ReferencePlan, current: &ReferencePlan) -> bool {
    candidate.utility > current.utility
        || (candidate.utility == current.utility
            && (candidate.matches > current.matches
                || (candidate.matches == current.matches
                    && (candidate.exact > current.exact
                        || (candidate.exact == current.exact
                            && (candidate.error_ns < current.error_ns
                                || (candidate.error_ns == current.error_ns
                                    && candidate.pairs < current.pairs)))))))
}

fn reference_local_plan(
    expected: &[ExpectedHit],
    targets: &[f64],
    observed: &[ObservedHit],
    expected_indices: &[usize],
    observed_indices: &[usize],
    config: ScoringConfig,
) -> ReferencePlan {
    #[allow(clippy::too_many_arguments)]
    fn visit(
        expected: &[ExpectedHit],
        targets: &[f64],
        observed: &[ObservedHit],
        expected_indices: &[usize],
        observed_indices: &[usize],
        config: ScoringConfig,
        expected_cursor: usize,
        observed_cursor: usize,
        plan: &mut ReferencePlan,
        best: &mut ReferencePlan,
    ) {
        if expected_cursor == expected_indices.len() {
            if reference_preferred(plan, best) {
                *best = plan.clone();
            }
            return;
        }
        visit(
            expected,
            targets,
            observed,
            expected_indices,
            observed_indices,
            config,
            expected_cursor + 1,
            observed_cursor,
            plan,
            best,
        );
        let expected_index = expected_indices[expected_cursor];
        for candidate in observed_cursor..observed_indices.len() {
            let observed_index = observed_indices[candidate];
            let error = observed[observed_index].timestamp_ms - targets[expected_index];
            if error.abs() > config.boundaries().2 {
                continue;
            }
            let utility = config.note_score(error).round() as i32
                + SCORING_INVALID_HIT_PENALTY.round() as i32;
            let exact = usize::from(
                observed[observed_index].raw_note == Some(expected[expected_index].note),
            );
            plan.utility += utility;
            plan.matches += 1;
            plan.exact += exact;
            plan.error_ns += (error.abs() * 1_000_000.0).round() as i64;
            plan.pairs.push((expected_index, observed_index));
            visit(
                expected,
                targets,
                observed,
                expected_indices,
                observed_indices,
                config,
                expected_cursor + 1,
                candidate + 1,
                plan,
                best,
            );
            plan.pairs.pop();
            plan.error_ns -= (error.abs() * 1_000_000.0).round() as i64;
            plan.exact -= exact;
            plan.matches -= 1;
            plan.utility -= utility;
        }
    }
    let mut best = ReferencePlan::default();
    visit(
        expected,
        targets,
        observed,
        expected_indices,
        observed_indices,
        config,
        0,
        0,
        &mut ReferencePlan::default(),
        &mut best,
    );
    best
}

fn reference_v4_assignments(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    config: ScoringConfig,
) -> Vec<Option<usize>> {
    let targets = expected
        .iter()
        .map(|hit| elapsed_ms_at_beat(hit.beat, 60.0, &[]))
        .collect::<Vec<_>>();
    let mut expected_order = (0..expected.len()).collect::<Vec<_>>();
    expected_order.sort_by(|left, right| {
        targets[*left]
            .total_cmp(&targets[*right])
            .then(left.cmp(right))
    });
    let mut confirmed = vec![false; expected.len()];
    let mut consumed = vec![false; observed.len()];
    let mut assignments = vec![None; expected.len()];
    for current in expected_order {
        let watermark = targets[current] + 2.0 * config.boundaries().2 + 0.001;
        let instrument = expected[current].instrument;
        let mut observed_indices = observed
            .iter()
            .enumerate()
            .filter(|(index, hit)| {
                !consumed[*index] && hit.instrument == instrument && hit.timestamp_ms <= watermark
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        observed_indices.sort_by(|left, right| {
            observed[*left]
                .timestamp_ms
                .total_cmp(&observed[*right].timestamp_ms)
                .then(left.cmp(right))
        });
        let mut expected_indices = expected
            .iter()
            .enumerate()
            .filter(|(index, hit)| !confirmed[*index] && hit.instrument == instrument)
            .filter(|(index, _)| {
                targets[*index] <= targets[current] + 2.0 * config.boundaries().2 + 0.000_001
            })
            .filter(|(index, _)| {
                observed_indices.iter().any(|observed_index| {
                    (observed[*observed_index].timestamp_ms - targets[*index]).abs()
                        <= config.boundaries().2
                })
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if !expected_indices.contains(&current) {
            expected_indices.push(current);
        }
        expected_indices.sort_by(|left, right| {
            targets[*left]
                .total_cmp(&targets[*right])
                .then(left.cmp(right))
        });
        let plan = reference_local_plan(
            expected,
            &targets,
            observed,
            &expected_indices,
            &observed_indices,
            config,
        );
        if let Some(observed_index) =
            plan.pairs
                .iter()
                .find_map(|(expected_index, observed_index)| {
                    (*expected_index == current).then_some(*observed_index)
                })
        {
            assignments[current] = Some(observed_index);
            consumed[observed_index] = true;
        }
        confirmed[current] = true;
    }
    assignments
}

#[test]
fn v4_incremental_engine_matches_independent_short_sequence_reference() {
    let expected = dense_expected(3, 62.5);
    let candidates = [-100.0, -50.0, 0.0, 50.0, 100.0, 150.0, 200.0, 250.0];
    for first in 0..candidates.len() {
        for second in first..candidates.len() {
            for third in second..candidates.len() {
                let observed =
                    [first, second, third].map(|index| obs(candidates[index], Instrument::Snare));
                let reference =
                    reference_v4_assignments(&expected, &observed, ScoringConfig::default())
                        .into_iter()
                        .map(|assignment| assignment.map(|index| observed[index].timestamp_ms))
                        .collect::<Vec<_>>();
                let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
                let actual = summary.results[..expected.len()]
                    .iter()
                    .map(|result| result.observed_ms)
                    .collect::<Vec<_>>();
                assert_eq!(actual, reference, "case {first}/{second}/{third}");
            }
        }
    }
}

#[test]
fn v4_engine_matches_independent_reference_across_spacings_and_configured_windows() {
    let configs = [
        ScoringConfig::default(),
        ScoringConfig {
            perfect_ms: 10.0,
            good_ms: 30.0,
            ..ScoringConfig::default()
        },
        ScoringConfig {
            perfect_ms: 40.0,
            good_ms: 60.0,
            ..ScoringConfig::default()
        },
    ];
    let candidates = [
        -120.0, -60.0, -20.0, 0.0, 20.0, 60.0, 120.0, 180.0, 240.0, 300.0, 420.0, 480.0,
    ];
    for spacing in [50.0, 100.0, 200.0] {
        let expected = dense_expected(3, spacing);
        for config in configs {
            for first in 0..candidates.len() {
                for second in first..candidates.len() {
                    for third in second..candidates.len() {
                        let observed = [first, second, third]
                            .map(|index| obs(candidates[index], Instrument::Snare));
                        let reference = reference_v4_assignments(&expected, &observed, config)
                            .into_iter()
                            .map(|assignment| assignment.map(|index| observed[index].timestamp_ms))
                            .collect::<Vec<_>>();
                        let summary =
                            score_session_with_config(&expected, &observed, 60.0, 0.0, 0.0, config);
                        let actual = summary.results[..expected.len()]
                            .iter()
                            .map(|result| result.observed_ms)
                            .collect::<Vec<_>>();
                        assert_eq!(
                            actual, reference,
                            "spacing {spacing} config {config:?} case {first}/{second}/{third}"
                        );
                    }
                }
            }
        }
    }
}

fn ornament_note(id: &str, beat: f64, velocity: u8, grace: bool) -> ExpectedHit {
    let mut hit = paradiddle().hits[0].clone();
    hit.id = id.into();
    hit.beat = beat;
    hit.notation_beat = beat;
    hit.velocity = velocity;
    hit.grace = grace;
    hit
}

fn ornament_set(count: usize, drag: bool) -> Vec<ExpectedHit> {
    let mut hits = Vec::new();
    for index in 0..count {
        let beat = index as f64;
        if drag {
            hits.push(ornament_note(
                &format!("drag-g1-{index}"),
                beat - 0.10,
                50,
                true,
            ));
            hits.push(ornament_note(
                &format!("drag-g2-{index}"),
                beat - 0.05,
                50,
                true,
            ));
        } else {
            hits.push(ornament_note(
                &format!("flam-g-{index}"),
                beat - 0.05,
                50,
                true,
            ));
        }
        hits.push(ornament_note(
            &format!("principal-{index}"),
            beat,
            100,
            false,
        ));
    }
    hits
}

fn soft_hit(ms: f64, velocity: u8) -> ObservedHit {
    ObservedHit {
        velocity,
        ..obs(ms, Instrument::Snare)
    }
}

fn compact_grace_replay(
    bpm: f64,
    drag: bool,
    include_ornaments: bool,
    missing_principal: Option<usize>,
    late_principal: Option<usize>,
    extra: Option<(f64, u8)>,
) -> SessionSummary {
    let expected = ornament_set(4, drag);
    let beat_ms = 60_000.0 / bpm;
    let mut observed = Vec::new();
    for index in 0..4 {
        let principal_ms = index as f64 * beat_ms;
        if include_ornaments && missing_principal != Some(index) {
            if drag {
                observed.push(soft_hit(principal_ms - 40.0, 50));
                observed.push(soft_hit(principal_ms - 20.0, 50));
            } else {
                observed.push(soft_hit(principal_ms - 25.0, 50));
            }
        }
        if missing_principal != Some(index) {
            let offset = if late_principal == Some(index) {
                80.0
            } else {
                0.0
            };
            observed.push(soft_hit(principal_ms + offset, 100));
        }
    }
    if let Some((at_ms, velocity)) = extra {
        observed.push(soft_hit(at_ms, velocity));
    }
    score_session(&expected, &observed, bpm, 0.0, 0.0)
}

#[test]
fn v4_overlapping_cluster_matches_independent_reference() {
    // Overlapping non-grace notes use the same ordered score-first
    // reference, with no special cluster window.
    let mut expected = dense_expected(2, 30.0);
    expected[1].beat = 0.03;
    let mut later = dense_expected(1, 130.0).remove(0);
    later.beat = 0.13;
    later.id = "grace-principal-later".into();
    expected.push(later);
    let candidates = [-20.0, 0.0, 10.0, 30.0, 40.0, 60.0, 100.0, 130.0, 160.0];
    for first in 0..candidates.len() {
        for second in first..candidates.len() {
            for third in second..candidates.len() {
                let observed =
                    [first, second, third].map(|index| obs(candidates[index], Instrument::Snare));
                let reference =
                    reference_v4_assignments(&expected, &observed, ScoringConfig::default())
                        .into_iter()
                        .map(|assignment| assignment.map(|index| observed[index].timestamp_ms))
                        .collect::<Vec<_>>();
                let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
                let actual = summary.results[..expected.len()]
                    .iter()
                    .map(|result| result.observed_ms)
                    .collect::<Vec<_>>();
                assert_eq!(actual, reference, "cluster case {first}/{second}/{third}");
            }
        }
    }
}

#[test]
fn grace_principal_pulse_keeps_full_timing_credit_across_tempos() {
    for drag in [false, true] {
        for bpm in [60.0, 30.0] {
            let summary = compact_grace_replay(bpm, drag, true, None, None, None);
            assert_eq!(summary.score, Some(100.0), "{drag}/{bpm}");
            assert_eq!(summary.matched, 4);
            assert_eq!(summary.missed, 0);
            assert_eq!(summary.extras, 0);
            assert_eq!(summary.ornament_expected, if drag { 8 } else { 4 });
            assert_eq!(summary.ornament_detected, if drag { 8 } else { 4 });
            assert!(summary.results.iter().all(|result| !result.missed));
        }
    }
}

#[test]
fn principal_only_run_is_timing_only_and_does_not_claim_ornaments() {
    for drag in [false, true] {
        let summary = compact_grace_replay(60.0, drag, false, None, None, None);
        assert_eq!(summary.score, Some(100.0));
        assert_eq!(summary.matched, 4);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.ornament_detected, 0);
        assert_eq!(summary.ornament_expected, if drag { 8 } else { 4 });
    }
}

#[test]
fn missing_ornaments_do_not_create_extras_or_penalise_principals() {
    let expected = ornament_set(2, false);
    let observed = vec![soft_hit(0.0, 100), soft_hit(1_000.0, 100)];
    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
    assert_eq!(summary.score, Some(100.0));
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.ornament_expected, 2);
    assert_eq!(summary.ornament_detected, 0);
}

#[test]
fn genuine_extra_hits_still_penalise_grace_exercises() {
    let summary = compact_grace_replay(60.0, false, true, None, None, Some((500.0, 100)));
    assert_eq!(summary.matched, 4);
    assert_eq!(summary.extras, 1);
    assert_eq!(summary.score, Some(87.5));
    assert_eq!(summary.ornament_detected, 4);
    let loud_late = compact_grace_replay(60.0, true, true, None, None, Some((1_500.0, 100)));
    assert_eq!(loud_late.extras, 1);
    assert!(loud_late.score.is_some_and(|score| score < 100.0));
}

#[test]
fn missing_and_late_principals_are_reported_without_unexplained_ornament_extras() {
    let missing = compact_grace_replay(60.0, true, true, Some(1), None, None);
    assert_eq!(missing.matched, 3);
    assert_eq!(missing.missed, 1);
    assert_eq!(missing.extras, 0);
    assert_eq!(missing.score, Some(75.0));
    assert_eq!(missing.ornament_detected, 6);
    let late = compact_grace_replay(60.0, false, true, None, Some(2), None);
    assert_eq!(late.matched, 4);
    assert_eq!(late.missed, 0);
    assert!(late.extras <= 1);
    assert!(late.score.is_some_and(|score| score < 100.0));
}

include!("scoring_ornament_tests.rs");
#[test]
fn grace_ornaments_survive_barline_and_loop_expansion() {
    let mut expected = Vec::new();
    for loop_index in 0..2 {
        for (index, hit) in ornament_set(2, true).into_iter().enumerate() {
            let mut hit = hit;
            hit.id = format!("loop-{loop_index}-{index}");
            hit.beat += loop_index as f64 * 2.0;
            expected.push(hit);
        }
    }
    let mut observed = Vec::new();
    for principal in [0.0, 1_000.0, 2_000.0, 3_000.0] {
        observed.push(soft_hit(principal - 40.0, 50));
        observed.push(soft_hit(principal - 20.0, 50));
        observed.push(soft_hit(principal, 100));
    }
    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
    assert_eq!(summary.score, Some(100.0));
    assert_eq!(summary.ornament_expected, 8);
    assert_eq!(summary.ornament_detected, 8);
    assert_eq!(summary.extras, 0);
}

#[test]
fn v4_score_first_locality_prefers_nine_perfect_hits_over_a_shifted_chain() {
    let expected = dense_expected(10, 62.5);
    let mut observed = expected
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 3)
        .map(|(_, hit)| obs(hit.beat * 1000.0 + 5.0, Instrument::Snare))
        .collect::<Vec<_>>();
    observed.push(obs(
        expected.last().unwrap().beat * 1000.0 + 70.0,
        Instrument::Snare,
    ));
    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
    assert_eq!(summary.score, Some(85.0));
    assert_eq!(summary.matched, 9);
    assert_eq!(summary.missed, 1);
    assert_eq!(summary.extras, 1);
    assert_eq!(summary.results[3].judgement, Judgement::Missed);
    assert!(
        summary.results[4..10]
            .iter()
            .all(|result| result.judgement == Judgement::Perfect)
    );
}

#[test]
fn v4_confirmed_updates_are_emitted_once_from_the_single_result_store() {
    let expected = dense_expected(2, 100.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in &expected {
        scorer
            .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
            .unwrap();
    }
    scorer.advance_event_time(1_000.0).unwrap();
    let first = scorer.take_feedback_update().unwrap();
    assert_eq!(first.iter().filter(|item| item.confirmed).count(), 2);
    assert_eq!(scorer.confirmed_order.len(), 2);
    assert_eq!(
        scorer
            .expected_results
            .iter()
            .filter(|result| result.is_some())
            .count(),
        2
    );
    let second = scorer.take_feedback_update().unwrap();
    assert!(second.iter().all(|item| !item.confirmed));
}

#[test]
fn v4_miss_confirms_only_after_the_inclusive_late_boundary() {
    let expected = dense_expected(1, 100.0);
    let mut scorer =
        IncrementalScorer::new(&expected, 60.0, 1_000.0, ScoringConfig::default(), &[]);
    scorer.advance_event_time(1_200.0).unwrap();
    assert!(scorer.feedback().unwrap().is_empty());
    scorer.advance_event_time(1_200.001).unwrap();
    let feedback = scorer.feedback().unwrap();
    assert_eq!(feedback.len(), 1);
    assert!(feedback[0].confirmed);
    assert_eq!(feedback[0].result.judgement, Judgement::Missed);
}

#[test]
fn v4_confirmed_miss_cannot_be_reopened_by_late_delivery() {
    let expected = dense_expected(1, 100.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    // Past the note's decision frontier, so the note is confirmed as a miss
    // and no unconfirmed note can reach the late delivery.
    scorer.advance_event_time(300.001).unwrap();
    let outcome = scorer
        .observe(obs(100.0, Instrument::Snare), 100.0)
        .unwrap();
    assert!(matches!(outcome, DeliveryOutcome::Quarantined { .. }));
    assert_eq!(scorer.quarantined(), 1);
    assert_eq!(scorer.recovered(), 0);
    assert_eq!(scorer.summary().missed, 1);
}

#[test]
fn v4_delivery_contract_matrix_matches_the_documented_grace_and_calibration_bound() {
    // Issue 382 (T2 matrix, from #347 F2/§11): receipt delay is the gap
    // between an event's own time and the frame watermark at delivery.
    // main.rs advances that watermark at
    // `audible now - max(calibration, 0) - SCORING_DELIVERY_GRACE_MS`,
    // while an event reaches the scorer at `event time - calibration`.
    // The scorer itself only enforces `event >= watermark`, so this test
    // pins the resulting tolerated delay, `32 + max(C, 0) - C`, and the
    // integrity outcome on both sides of it for every calibration sign.
    // Issue 416 adds the bounded-attribution case: a delivery behind that
    // watermark is still recovered while an unconfirmed note's matching
    // window reaches it, and only becomes a quarantine once the note is
    // settled.
    const GRACE_MS: f64 = 32.0;
    const TARGET_MS: f64 = 1_000.0;
    const MATCH_MS: f64 = DEFAULT_MATCH_MS;
    for calibration in [-60.0_f64, 0.0, 45.0] {
        let tolerated = GRACE_MS + calibration.max(0.0) - calibration;
        for delay in [
            0.0,
            8.0,
            16.0,
            32.0,
            33.0,
            64.0,
            tolerated,
            tolerated + 1.0,
            150.0,
            350.0,
        ] {
            let expected = dense_expected(1, 1_000.0);
            let mut scorer =
                IncrementalScorer::new(&expected, 60.0, TARGET_MS, ScoringConfig::default(), &[]);
            let event_ms = TARGET_MS - calibration;
            let watermark = TARGET_MS + delay - calibration.max(0.0) - GRACE_MS;
            scorer.advance_event_time(watermark).unwrap();
            let accepted = delay <= tolerated + 0.000_001;
            // The single note stays unconfirmed until its decision
            // frontier, target + 2 * match, passes the watermark.
            let reachable = (TARGET_MS - event_ms).abs() <= MATCH_MS + 0.000_001
                && watermark <= TARGET_MS + 2.0 * MATCH_MS + 0.000_001;
            let recovered = !accepted && reachable;
            let result = scorer.observe(obs(event_ms, Instrument::Snare), event_ms);
            let outcome = result.expect("finite event time is never a scoring failure");
            let scored = accepted || recovered;
            assert_eq!(
                matches!(
                    outcome,
                    DeliveryOutcome::Accepted | DeliveryOutcome::Recovered { .. }
                ),
                scored,
                "calibration {calibration} ms, receipt delay {delay} ms (tolerated {tolerated} ms)"
            );
            if accepted {
                assert_eq!(outcome, DeliveryOutcome::Accepted);
            } else if recovered {
                assert!(matches!(
                    outcome,
                    DeliveryOutcome::Recovered { event_ms: recorded, watermark_ms }
                        if recorded == event_ms && watermark_ms == watermark
                ));
                assert_eq!(scorer.recovered(), 1);
                assert_eq!(scorer.quarantined(), 0);
            } else {
                // Issue 376 quarantine policy: a delivery behind the
                // frontier with no reachable open note is dropped, not an
                // attempt-ending error.
                assert!(matches!(outcome, DeliveryOutcome::Quarantined { .. }));
                assert_eq!(scorer.quarantined(), 1);
                assert_eq!(scorer.recovered(), 0);
            }
            // A delayed delivery never replaces a settled decision with a
            // second one: the note is either matched exactly once or
            // remains a single miss.
            let summary = scorer.finish().unwrap();
            assert_eq!(summary.matched, usize::from(scored));
            assert_eq!(summary.missed, 1 - usize::from(scored));
            assert_eq!(summary.extras, 0);
        }
    }
}

#[test]
fn v4_late_attributable_delivery_is_recovered_and_scored_once() {
    // Issue 416: a late event behind the watermark is accepted when an
    // unconfirmed note of the correct instrument still reaches it. It is
    // scored against that note with its original timestamp, exactly once.
    let expected = dense_expected(2, 1_000.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    // The first note is settled; the second is still open at 1 000 ms.
    scorer.advance_event_time(1_150.0).unwrap();
    // Attribution routing stays watermark-gated, while the delivery path
    // can still recover the hit for the open note.
    assert!(!scorer.can_attribute(1_000.0, Instrument::Snare));
    assert!(scorer.reaches_unconfirmed(1_000.0, Instrument::Snare));
    let outcome = scorer
        .observe(obs(1_000.0, Instrument::Snare), 1_000.0)
        .unwrap();
    assert!(matches!(
        outcome,
        DeliveryOutcome::Recovered { event_ms, watermark_ms }
            if event_ms == 1_000.0 && watermark_ms == 1_150.0
    ));
    assert_eq!(scorer.recovered(), 1);
    assert_eq!(scorer.quarantined(), 0);
    let summary = scorer.finish().unwrap();
    // One decision for the recovered event, one settled miss for the
    // first note: never a second decision for the same note.
    assert_eq!(summary.matched, 1);
    assert_eq!(summary.missed, 1);
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.results[1].judgement, Judgement::Perfect);
    assert_eq!(summary.results[1].error_ms, Some(0.0));
}

#[test]
fn v4_late_non_attributable_delivery_is_quarantined_without_changing_confirmed_results() {
    // Issue 416: attribution also requires the correct instrument. A late
    // event with no reachable unconfirmed note stays quarantined, and the
    // confirmed per-note results remain bit-identical to the run without
    // it.
    let expected = dense_expected(2, 1_000.0);
    let run = |late: bool| {
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.advance_event_time(1_150.0).unwrap();
        if late {
            // Same time as the open snare note, but the kick cannot be
            // attributed to it.
            let outcome = scorer
                .observe(obs(1_000.0, Instrument::Kick), 1_000.0)
                .unwrap();
            assert!(matches!(
                outcome,
                DeliveryOutcome::Quarantined { event_ms, watermark_ms }
                    if event_ms == 1_000.0 && watermark_ms == 1_150.0
            ));
        }
        let summary = scorer.finish().unwrap();
        (
            summary,
            scorer.quarantined(),
            scorer.recovered(),
            scorer.feedback().unwrap(),
        )
    };
    let (baseline, baseline_quarantined, baseline_recovered, baseline_results) = run(false);
    let (with_late, late_quarantined, late_recovered, late_results) = run(true);
    assert_eq!(baseline_quarantined, 0);
    assert_eq!(baseline_recovered, 0);
    assert_eq!(late_quarantined, 1);
    assert_eq!(late_recovered, 0);
    // Confirmed per-note results are bit-identical: the late delivery is
    // not a second decision for any settled note.
    assert_eq!(late_results, baseline_results);
    assert_eq!(with_late, baseline);
    assert_eq!(with_late.missed, 2);
    assert_eq!(with_late.extras, 0);
}

#[test]
fn v4_unrecoverable_scoring_errors_still_stop_the_run() {
    // Quarantine only covers late delivery: a non-finite event time is
    // still a genuine error the attempt cannot continue through.
    let expected = dense_expected(1, 1_000.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    assert_eq!(
        scorer.observe(obs(f64::NAN, Instrument::Snare), f64::NAN),
        Err(IncrementalScoringError::NonFiniteTime)
    );
    assert_eq!(scorer.quarantined(), 0);
}

#[test]
fn v4_retained_ledger_attributes_a_boundary_hit_after_the_handoff() {
    // Issue 158: one 4/4 bar of 16 snare sixteenths at 60 BPM. A seamless
    // handoff fires 260 ms before the boundary - before the final note's
    // target - so the previous attempt's ledger must still attribute that
    // correctly timed hit after the handoff, and the handoff must not act
    // on results that are not complete yet.
    let expected = dense_expected(16, 250.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in expected.iter().take(15) {
        scorer
            .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
            .unwrap();
    }
    // Handoff watermark: 260 ms before the boundary.
    scorer.advance_event_time(3_740.0).unwrap();
    assert_eq!(scorer.unsettled_expected(), 1);
    // The final hit arrives 0.9 ms after its target, after the handoff:
    // the retained ledger owns it by its covering matching window.
    assert!(scorer.can_attribute(3_750.9, Instrument::Snare));
    scorer
        .observe(obs(3_750.9, Instrument::Snare), 3_750.9)
        .unwrap();
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.matched, 16);
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.score, Some(100.0));
    // Once every expected note is settled, the retained ledger owns
    // nothing more: later hits route to the successor ledger.
    assert_eq!(scorer.unsettled_expected(), 0);
    assert!(!scorer.can_attribute(3_950.0, Instrument::Snare));
}

#[test]
fn v4_retained_ledger_quarantines_late_delivery_after_its_note_settles() {
    // Issue 158 review, refined by issue 416: a boundary hit that arrives
    // within the matching window but behind the settled watermark routes
    // to the successor ledger. Once the retained note itself is settled,
    // the late hit can no longer be attributed and must not reopen or
    // double-count a decided note.
    let expected = dense_expected(16, 250.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in expected.iter().take(15) {
        scorer
            .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
            .unwrap();
    }
    scorer.advance_event_time(3_740.0).unwrap();
    // Exactly at the watermark: still attributable (the inclusive
    // watermark boundary guards only deliveries strictly behind it).
    assert!(scorer.can_attribute(3_740.0, Instrument::Snare));
    // Past the final note's decision frontier: the note is settled, so a
    // hit at its target is a late delivery with no reachable open note.
    scorer.advance_event_time(3_951.0).unwrap();
    assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
    assert!(matches!(
        scorer
            .observe(obs(3_750.9, Instrument::Snare), 3_750.9)
            .unwrap(),
        DeliveryOutcome::Quarantined { .. }
    ));
    assert_eq!(scorer.quarantined(), 1);
    assert_eq!(scorer.recovered(), 0);
    // The unconfirmed note stays a single decision: missed at finish.
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.matched, 15);
    assert_eq!(summary.missed, 1);
}

#[test]
fn v4_retained_ledger_accepts_a_valid_late_boundary_hit() {
    // Issue 158 review: valid late delivery across the retained ledger.
    // The final hit arrives 40 ms after its target - within the matching
    // window, before the miss frontier - and must still be counted.
    let expected = dense_expected(16, 250.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in expected.iter().take(15) {
        scorer
            .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
            .unwrap();
    }
    scorer.advance_event_time(3_740.0).unwrap();
    assert!(scorer.can_attribute(3_790.0, Instrument::Snare));
    scorer
        .observe(obs(3_790.0, Instrument::Snare), 3_790.0)
        .unwrap();
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.matched, 16);
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.results[15].judgement, Judgement::Good);
}

#[test]
fn v4_retained_ledger_routes_boundary_hits_by_instrument_identity() {
    // Issue 158 review: attribution matches by expected identity, so a
    // foreign instrument at the boundary is not consumed by the retained
    // ledger even inside the window, while the expected instrument is.
    let mut expected = dense_expected(16, 250.0);
    expected[15].instrument = Instrument::Kick;
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in expected.iter().take(15) {
        scorer
            .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
            .unwrap();
    }
    scorer.advance_event_time(3_740.0).unwrap();
    // A snare strike at the final kick's target cannot match it and is
    // left for the successor ledger to classify as an extra.
    assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
    // The expected kick inside the same window is attributable.
    assert!(scorer.can_attribute(3_750.9, Instrument::Kick));
    scorer
        .observe(obs(3_750.9, Instrument::Kick), 3_750.9)
        .unwrap();
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.matched, 16);
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 0);
}

#[test]
fn v4_retained_ledger_routes_latency_calibrated_boundary_hits() {
    // Issue 158 review: input latency calibration shifts every hit's
    // authoritative event time backwards, so the retained ledger's
    // matching window must be probed with the calibrated time - exactly
    // as the web hit turn does - and not with the raw arrival timestamp.
    // A boundary hit that arrives well after the handoff (and after the
    // target plus the full matching window in raw time) is still a
    // perfect on-time hit once calibrated, and it must be routed to the
    // retained ledger, counted exactly once, and never misattributed by
    // its raw time.
    let expected = dense_expected(16, 250.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in expected.iter().take(15) {
        scorer
            .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
            .unwrap();
    }
    scorer.advance_event_time(3_740.0).unwrap();
    let latency_ms = 100.0;
    // The raw Web MIDI timestamp is late by the latency shift; the
    // calibrated event time is the hit's true time 0.9 ms after its
    // target.
    let raw_ms = 3_750.9 + latency_ms;
    let calibrated_ms = raw_ms - latency_ms;
    // Routing by the raw timestamp would miss the window entirely and
    // hand the hit to the successor ledger, where it is an unusable
    // early extra: the calibrated time is the only authoritative probe.
    assert!(!scorer.can_attribute(raw_ms, Instrument::Snare));
    assert!(scorer.can_attribute(calibrated_ms, Instrument::Snare));
    scorer
        .observe(obs(calibrated_ms, Instrument::Snare), calibrated_ms)
        .unwrap();
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.matched, 16);
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.results[15].judgement, Judgement::Perfect);
    assert!(
        (summary.results[15].error_ms.unwrap() - 0.9).abs() < 1e-6,
        "calibrated error, not the raw arrival shift"
    );
}

#[test]
fn v4_retained_ledger_survives_a_tempo_change_retime_across_the_boundary() {
    // Issue 158 review: a tempo change while the previous attempt's
    // ledger is still draining retimes the unconfirmed notes' targets on
    // the new tempo. The retained ledger's boundary ownership must
    // follow the retimed target: the final hit at its new tempo's true
    // time stays attributable to the old ledger, is observed there
    // against the retimed target, and still yields a complete clean
    // summary.
    let expected = dense_expected(16, 250.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in expected.iter().take(15) {
        scorer
            .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
            .unwrap();
    }
    scorer.advance_event_time(3_740.0).unwrap();
    // The tempo halves across the boundary: the unconfirmed final note's
    // target moves from 3 750 ms to 7 500 ms, past the settled
    // watermark.
    let retimed_map = [TempoChange {
        tick: 0,
        beat: 0.0,
        bpm: 30.0,
    }];
    // The web tempo change passes the new tempo together with a tempo
    // map starting at that tempo, so the effective event tempo halves.
    scorer.retime(30.0, &retimed_map);
    assert_eq!(scorer.unsettled_expected(), 1);
    // The retimed ledger still owns the boundary hit at the new target,
    // and it rejects nothing: the hit inside the retimed window is a
    // perfect on-time hit of the retained attempt.
    assert!(scorer.can_attribute(7_500.9, Instrument::Snare));
    assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
    scorer
        .observe(obs(7_500.9, Instrument::Snare), 7_500.9)
        .unwrap();
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.matched, 16);
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.results[15].judgement, Judgement::Perfect);
}

#[test]
fn v4_retime_settles_every_unconfirmed_note_even_when_targets_reorder() {
    // A retime can move unconfirmed targets before already-confirmed ones.
    // The next-note cursor must follow the first unconfirmed note in the
    // retimed order, not a binary partition that assumes confirmed notes
    // form a prefix (they no longer do). Otherwise an unconfirmed note
    // between two confirmed ones is never finalized.
    let mut expected = dense_expected(7, 1_000.0);
    let mut last = dense_expected(1, 1_000.0).remove(0);
    last.beat = 20.0;
    last.id = "retime-last".into();
    expected.push(last);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    scorer.advance_event_time(5_200.001).unwrap();
    assert_eq!(scorer.unsettled_expected(), 2);
    let retimed_map = [
        TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 720.0,
        },
        TempoChange {
            tick: 3_120,
            beat: 6.5,
            bpm: 30.0,
        },
    ];
    scorer.retime(720.0, &retimed_map);
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.expected, expected.len());
    assert_eq!(summary.results.len(), expected.len());
    assert_eq!(scorer.unsettled_expected(), 0);
}

#[test]
fn v4_retime_reordered_confirmed_note_cannot_make_a_late_event_attributable() {
    // A retime can move an unconfirmed target before already-confirmed
    // ones. Reachability must only consider unconfirmed notes: a hit
    // behind the watermark that falls inside a confirmed note's window is
    // not attributable and stays quarantined, exactly as without it.
    let mut expected = dense_expected(7, 1_000.0);
    let mut last = dense_expected(1, 1_000.0).remove(0);
    last.beat = 20.0;
    last.id = "retime-last".into();
    expected.push(last);
    let run = |late: bool| {
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.advance_event_time(5_200.001).unwrap();
        let retimed_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 720.0,
            },
            TempoChange {
                tick: 3_120,
                beat: 6.5,
                bpm: 30.0,
            },
        ];
        scorer.retime(720.0, &retimed_map);
        // The still-open note moved to 500 ms, between confirmed targets
        // at 0 and 1 000 ms. A hit at 1 000 ms is behind the watermark and
        // inside only the confirmed note's window.
        if late {
            assert!(!scorer.reaches_unconfirmed(1_000.0, Instrument::Snare));
            let outcome = scorer
                .observe(obs(1_000.0, Instrument::Snare), 1_000.0)
                .unwrap();
            assert!(matches!(
                outcome,
                DeliveryOutcome::Quarantined { event_ms, watermark_ms }
                    if event_ms == 1_000.0 && watermark_ms == 5_200.001
            ));
        }
        let summary = scorer.finish().unwrap();
        (
            summary,
            scorer.quarantined(),
            scorer.recovered(),
            scorer.feedback().unwrap(),
        )
    };
    let (baseline, baseline_quarantined, baseline_recovered, baseline_feedback) = run(false);
    let (with_late, late_quarantined, late_recovered, late_feedback) = run(true);
    assert_eq!(baseline_quarantined, 0);
    assert_eq!(baseline_recovered, 0);
    assert_eq!(late_quarantined, 1);
    assert_eq!(late_recovered, 0);
    assert_eq!(late_feedback, baseline_feedback);
    assert_eq!(with_late, baseline);
}

#[test]
fn v4_rebase_origin_keeps_retimed_targets_aligned_with_a_negative_origin() {
    // Pause/resume rebases the scoring origin. The origin can be negative
    // (practice started at a later bar than the performance clock) and the
    // exercise can change tempo, so the unconfirmed notes must follow the
    // new origin through the tempo map - a shifted target either side of a
    // tempo change would otherwise turn a correct hit into a miss.
    let expected = dense_expected(2, 4_000.0);
    let tempo_map = [
        TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 60.0,
        },
        TempoChange {
            tick: 960,
            beat: 2.0,
            bpm: 120.0,
        },
    ];
    let mut scorer = IncrementalScorer::new(
        &expected,
        60.0,
        -5_000.0,
        ScoringConfig::default(),
        &tempo_map,
    );
    let first_target = -5_000.0 + elapsed_ms_at_beat(expected[0].beat, 60.0, &tempo_map);
    scorer
        .observe(obs(first_target, Instrument::Snare), first_target)
        .unwrap();
    scorer
        .advance_event_time(first_target + 2.0 * DEFAULT_MATCH_MS + 1.0)
        .unwrap();
    assert_eq!(scorer.unsettled_expected(), 1);

    let next_origin = -5_500.0;
    scorer.rebase_origin(next_origin);
    assert_eq!(scorer.origin_ms(), next_origin);

    let second_target = next_origin + elapsed_ms_at_beat(expected[1].beat, 60.0, &tempo_map);
    scorer
        .observe(obs(second_target, Instrument::Snare), second_target)
        .unwrap();
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.expected, 2);
    assert_eq!(summary.matched, 2);
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 0);
}

#[test]
fn v4_per_hit_work_does_not_grow_with_the_expected_set() {
    // Issue #348 F1: the scorer used to scan every expected and observed
    // note per hit. The count is deterministic work, not wall time.
    let feed = |expected_count: usize| {
        let expected = dense_expected(expected_count, 125.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        EXPECTED_SCAN_STEPS.with(|steps| steps.set(0));
        for index in 0..500 {
            let at = index as f64 * 125.0;
            scorer.advance_event_time(at).unwrap();
            scorer.observe(obs(at, Instrument::Snare), at).unwrap();
            scorer.take_feedback_update().unwrap();
        }
        EXPECTED_SCAN_STEPS.with(std::cell::Cell::get)
    };
    let small = feed(500);
    let large = feed(50_000);
    assert!(
        large <= small + 10_000,
        "expected-note scan work grew with the expected set: {small} -> {large}"
    );
}

#[test]
fn v4_settled_observed_hits_are_compacted() {
    // Issue #348 F1: consumed and confirmed-invalid hits are dropped once
    // they outnumber the live ones, so per-tick scans stay proportional to
    // the live window rather than the whole session.
    let expected = dense_expected(4, 250.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for index in 0..200 {
        let at = index as f64 * 10.0;
        scorer.advance_event_time(at).unwrap();
        scorer.observe(obs(at, Instrument::Kick), at).unwrap();
        scorer.take_feedback_update().unwrap();
    }
    scorer.advance_event_time(10_000.0).unwrap();
    assert!(
        scorer.observed.len() < 16,
        "observed retained {} entries",
        scorer.observed.len()
    );
}

#[test]
fn v4_projects_unmatched_hits_before_confirming_them() {
    let mut future = dense_expected(1, 100.0);
    future[0].beat = 1.0;
    let mut scorer = IncrementalScorer::new(&future, 60.0, 0.0, ScoringConfig::default(), &[]);
    scorer
        .observe(obs(150.0, Instrument::Snare), 150.0)
        .unwrap();
    let feedback = scorer.feedback().unwrap();
    assert_eq!(feedback.len(), 1);
    assert!(!feedback[0].confirmed);
    assert_eq!(feedback[0].result.judgement, Judgement::Extra);

    let expected = dense_expected(1, 100.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    scorer.observe(obs(0.0, Instrument::Kick), 0.0).unwrap();
    let feedback = scorer.feedback().unwrap();
    assert_eq!(feedback.len(), 1);
    assert!(!feedback[0].confirmed);
    assert_eq!(feedback[0].result.judgement, Judgement::WrongInstrument);
}

#[test]
fn v4_batching_does_not_change_admissible_results() {
    let expected = dense_expected(8, 62.5);
    let observed = expected
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 2)
        .map(|(_, hit)| obs(hit.beat * 1000.0 + 8.0, Instrument::Snare))
        .collect::<Vec<_>>();
    let mut batched = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in &observed {
        batched.observe(hit.clone(), hit.timestamp_ms).unwrap();
    }
    let batched = batched.finish().unwrap();

    let mut streamed = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in &observed {
        streamed.observe(hit.clone(), hit.timestamp_ms).unwrap();
        streamed
            .advance_event_time((hit.timestamp_ms - 1.0).max(0.0))
            .unwrap();
    }
    let streamed = streamed.finish().unwrap();
    assert_eq!(streamed, batched);
}
#[test]
fn v4_pathological_simultaneous_cluster_fails_explicitly() {
    let expected = dense_expected(129, 0.0);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for index in 0..129 {
        let mut hit = obs(0.0, Instrument::Snare);
        hit.raw_note = Some((index % 128) as u8);
        scorer.observe(hit, 0.0).unwrap();
    }
    assert!(matches!(
        scorer.feedback(),
        Err(IncrementalScoringError::Overloaded {
            expected: 129,
            observed: 129
        })
    ));
    assert!(scorer.is_overloaded());
}
#[cfg(test)]
mod historical_summary_tests {
    use super::*;
    #[test]
    fn historical_summaries_without_ornament_fields_stay_readable() {
        let mut summary = summary_from_results(
            2,
            vec![HitResult {
                expected_id: Some("a".into()),
                expected_beat: Some(0.0),
                expected_timestamp_ms: Some(0.0),
                observed_ms: Some(5.0),
                actual_timestamp_ms: Some(5.0),
                error_ms: Some(5.0),
                window_ms: 100.0,
                instrument: Instrument::Snare,
                midi_note: Some(38),
                judgement: Judgement::Perfect,
                excellent: true,
                note_score: 100.0,
                missed: false,
            }],
        );
        summary.scoring_version = "v4".into();
        let mut value = serde_json::to_value(&summary).unwrap();
        value.as_object_mut().unwrap().remove("ornament_expected");
        value.as_object_mut().unwrap().remove("ornament_detected");
        let restored: SessionSummary = serde_json::from_value(value).unwrap();
        assert_eq!(restored.scoring_version, "v4");
        assert_ne!(SCORING_VERSION, "v4");
        assert_eq!(restored.ornament_expected, 0);
        assert_eq!(restored.ornament_detected, 0);
        assert_eq!(restored.results.len(), 1);
    }
}
