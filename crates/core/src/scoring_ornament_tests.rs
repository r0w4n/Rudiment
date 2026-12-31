#[test]
fn soft_early_principals_and_loud_graces_are_assessed_independently() {
    for bpm in [60.0_f64, 30.0] {
        let expected = ornament_set(4, false);
        let beat_ms = 60_000.0 / bpm;
        let mut observed = Vec::new();
        for index in 0..4 {
            observed.push(soft_hit(index as f64 * beat_ms - 10.0, 75));
        }
        let no_grace = score_session(&expected, &observed, bpm, 0.0, 0.0);
        assert_eq!(
            no_grace.score,
            Some(100.0),
            "soft early principal without grace at {bpm}"
        );
        assert_eq!(no_grace.matched, 4);
        assert_eq!(no_grace.extras, 0);
        assert_eq!(no_grace.ornament_detected, 0);
        let mut with_grace = Vec::new();
        for index in 0..4 {
            let ms = index as f64 * beat_ms;
            with_grace.push(soft_hit(ms - 25.0, 50));
            with_grace.push(soft_hit(ms - 10.0, 75));
        }
        let soft_grace = score_session(&expected, &with_grace, bpm, 0.0, 0.0);
        assert_eq!(
            soft_grace.score,
            Some(100.0),
            "soft early principal with grace at {bpm}"
        );
        assert_eq!(soft_grace.matched, 4);
        assert_eq!(soft_grace.extras, 0);
        assert_eq!(soft_grace.ornament_detected, 4);
        let mut loud_grace = Vec::new();
        for index in 0..4 {
            let ms = index as f64 * beat_ms;
            loud_grace.push(soft_hit(ms - 25.0, 100));
            loud_grace.push(soft_hit(ms - 10.0, 100));
        }
        let loud = score_session(&expected, &loud_grace, bpm, 0.0, 0.0);
        assert_eq!(loud.score, Some(100.0), "loud grace at {bpm}");
        assert_eq!(loud.matched, 4);
        assert_eq!(loud.extras, 0);
        assert_eq!(loud.ornament_detected, 4);
    }
}

#[test]
fn confirmed_ornament_evidence_survives_retime_and_origin_rebase() {
    let mut expected = ornament_set(2, false);
    for hit in &mut expected {
        hit.beat += 1.0;
    }
    for rebase in [false, true] {
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.observe(soft_hit(950.0, 50), 950.0).unwrap();
        scorer.observe(soft_hit(1_000.0, 100), 1_000.0).unwrap();
        scorer.advance_event_time(1_350.0).unwrap();
        if rebase {
            scorer.rebase_origin(5_000.0);
        } else {
            scorer.retime(120.0, &[]);
        }
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.score, Some(50.0), "rebase={rebase}");
        assert_eq!(summary.matched, 1);
        assert_eq!(summary.missed, 1);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.ornament_expected, 2);
        assert_eq!(summary.ornament_detected, 1);
    }
}


#[test]
fn soft_early_principal_survives_a_louder_grace() {
    for bpm in [60.0_f64, 30.0] {
        let expected = ornament_set(4, false);
        let beat_ms = 60_000.0 / bpm;
        let mut observed = Vec::new();
        for index in 0..4 {
            let ms = index as f64 * beat_ms;
            observed.push(soft_hit(ms - 25.0, 100));
            observed.push(soft_hit(ms - 10.0, 75));
        }
        let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
        assert_eq!(summary.score, Some(100.0), "soft early principal with loud grace at {bpm}");
        assert_eq!(summary.matched, 4);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.ornament_expected, 4);
        assert_eq!(summary.ornament_detected, 4);
    }
}

#[test]
fn very_soft_early_principal_survives_a_louder_grace() {
    for velocity in [50_u8, 60, 75] {
        for bpm in [60.0_f64, 30.0] {
            let expected = ornament_set(4, false);
            let beat_ms = 60_000.0 / bpm;
            let mut observed = Vec::new();
            for index in 0..4 {
                let ms = index as f64 * beat_ms;
                observed.push(soft_hit(ms - 25.0, 100));
                observed.push(soft_hit(ms - 10.0, velocity));
            }
            let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
            assert_eq!(
                summary.score,
                Some(100.0),
                "soft early principal velocity {velocity} with loud grace at {bpm}"
            );
            assert_eq!(summary.matched, 4);
            assert_eq!(summary.extras, 0);
            assert_eq!(summary.ornament_detected, 4);
        }
    }
}

#[test]
fn confirmed_extra_after_a_confirmed_principal_stays_extra_after_rebase() {
    let expected = ornament_set(2, false);
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    scorer.observe(soft_hit(1_000.0, 100), 1_000.0).unwrap();
    scorer.observe(soft_hit(1_150.0, 100), 1_050.0).unwrap();
    scorer.advance_event_time(1_350.0).unwrap();
    scorer.rebase_origin(5_000.0);
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.matched, 1);
    assert_eq!(summary.extras, 1);
    assert_eq!(summary.ornament_detected, 0);
}

#[test]
fn confirmed_grace_moves_with_its_unconfirmed_principal_on_retime() {
    let mut expected = ornament_set(1, true);
    for hit in &mut expected {
        hit.beat += 1.0;
    }
    let mut scorer = IncrementalScorer::new(&expected, 50.0, 0.0, ScoringConfig::default(), &[]);
    scorer.observe(soft_hit(1_080.0, 50), 1_080.0).unwrap();
    scorer.advance_event_time(1_390.0).unwrap();
    scorer.retime(30.0, &[]);
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.ornament_detected, 1);
}

#[test]
fn tie_and_loud_grace_do_not_reject_early_principals() {
    for bpm in [60.0_f64, 30.0] {
        let expected = ornament_set(4, false);
        let beat_ms = 60_000.0 / bpm;
        let mut tie = Vec::new();
        for index in 0..4 {
            let ms = index as f64 * beat_ms;
            tie.push(soft_hit(ms - 50.0, 50));
            tie.push(soft_hit(ms - 25.0, 100));
        }
        let tied = score_session(&expected, &tie, bpm, 0.0, 0.0);
        assert_eq!(tied.matched, 4, "tie grace/principal at {bpm}");
        assert_eq!(tied.extras, 0, "tie grace/principal extras at {bpm}");
        assert!(tied.score.is_some_and(|score| score >= 95.0), "tie score at {bpm}");
        let mut loud = Vec::new();
        for index in 0..4 {
            let ms = index as f64 * beat_ms;
            loud.push(soft_hit(ms - 50.0, 100));
            loud.push(soft_hit(ms - 20.0, 75));
        }
        let loud_summary = score_session(&expected, &loud, bpm, 0.0, 0.0);
        assert_eq!(loud_summary.score, Some(100.0), "loud grace/soft principal at {bpm}");
        assert_eq!(loud_summary.matched, 4);
        assert_eq!(loud_summary.extras, 0);
        assert_eq!(loud_summary.ornament_detected, 4);
    }
}

#[test]
fn late_principal_and_grace_only_clusters_report_the_right_roles() {
    let expected = ornament_set(4, false);
    let mut observed = Vec::new();
    for index in 0..4 {
        let ms = index as f64 * 1_000.0;
        observed.push(soft_hit(ms - 25.0, 50));
        observed.push(soft_hit(ms + if index == 2 { 80.0 } else { 0.0 }, 100));
    }
    let late = score_session(&expected, &observed, 60.0, 0.0, 0.0);
    assert_eq!(late.matched, 4);
    assert_eq!(late.missed, 0);
    assert_eq!(late.extras, 0);
    assert_eq!(late.ornament_detected, 4);
    let late_principal = late
        .results
        .iter()
        .find(|result| result.expected_beat == Some(2.0))
        .expect("principal result");
    assert_eq!(late_principal.judgement, Judgement::Late);
    let mut missing = ornament_set(1, false);
    for hit in &mut missing {
        hit.beat += 1.0;
    }
    let principal_only = score_session(&missing, &[soft_hit(975.0, 50)], 60.0, 0.0, 0.0);
    assert_eq!(principal_only.matched, 1);
    assert_eq!(principal_only.missed, 0);
    assert_eq!(principal_only.extras, 0);
    assert_eq!(principal_only.ornament_expected, 1);
    assert_eq!(principal_only.ornament_detected, 0);
}

#[test]
fn extras_at_or_near_the_principal_are_not_ornament_evidence() {
    let mut expected = ornament_set(1, false);
    for hit in &mut expected {
        hit.beat += 1.0;
    }
    let duplicate = score_session(
        &expected,
        &[soft_hit(1_000.0, 100), soft_hit(1_000.0, 100)],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(duplicate.matched, 1);
    assert_eq!(duplicate.extras, 1);
    assert_eq!(duplicate.ornament_detected, 0);
    let near = score_session(
        &expected,
        &[soft_hit(1_000.0, 100), soft_hit(990.0, 100)],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(near.matched, 1);
    assert_eq!(near.extras, 1);
    assert_eq!(near.ornament_detected, 0);
    let missing_after = score_session(&expected, &[soft_hit(1_150.0, 100)], 60.0, 0.0, 0.0);
    assert_eq!(missing_after.matched, 0);
    assert_eq!(missing_after.missed, 1);
    assert_eq!(missing_after.extras, 1);
    assert_eq!(missing_after.ornament_detected, 0);
}

#[test]
fn early_principals_with_all_graces_omitted_keep_principal_credit() {
    for bpm in [60.0_f64, 30.0] {
        let expected = ornament_set(4, false);
        let beat_ms = 60_000.0 / bpm;
        for early in [25.0, 40.0] {
            let observed: Vec<_> = (0..4)
                .map(|index| soft_hit(index as f64 * beat_ms - early, 100))
                .collect();
            let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
            assert_eq!(summary.matched, 4, "early {early} at {bpm}");
            assert_eq!(summary.missed, 0);
            assert_eq!(summary.extras, 0);
            assert_eq!(summary.ornament_detected, 0);
            assert!(summary.score.is_some_and(|score| score > 50.0));
        }
    }
}

#[test]
fn later_grace_cannot_satisfy_an_earlier_missing_principal() {
    for spacing in [100.0_f64, 110.0, 125.0, 150.0, 200.0] {
        let p1 = 1_000.0;
        let p2 = p1 + spacing;
        let expected = vec![
            ornament_note("g1", (p1 - 50.0) / 1_000.0, 50, true),
            ornament_note("p1", p1 / 1_000.0, 100, false),
            ornament_note("g2", (p2 - 50.0) / 1_000.0, 50, true),
            ornament_note("p2", p2 / 1_000.0, 100, false),
        ];
        let observed = vec![soft_hit(p2 - 50.0, 50), soft_hit(p2, 100)];
        let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(summary.matched, 1, "spacing {spacing}");
        assert_eq!(summary.missed, 1, "spacing {spacing}");
        assert_eq!(summary.extras, 0, "spacing {spacing}");
        assert_eq!(summary.ornament_expected, 2, "spacing {spacing}");
        assert_eq!(summary.ornament_detected, 1, "spacing {spacing}");
        let first = summary
            .results
            .iter()
            .find(|result| result.expected_beat == Some(1.0))
            .expect("first principal");
        assert!(first.missed, "spacing {spacing}");
    }
    let expected = vec![
        ornament_note("g1a", 0.9, 50, true),
        ornament_note("g1b", 0.95, 50, true),
        ornament_note("p1", 1.0, 100, false),
        ornament_note("g2a", 1.1, 50, true),
        ornament_note("g2b", 1.15, 50, true),
        ornament_note("p2", 1.2, 100, false),
    ];
    let observed = vec![soft_hit(1_100.0, 50), soft_hit(1_150.0, 50), soft_hit(1_200.0, 100)];
    let drag = score_session(&expected, &observed, 60.0, 0.0, 0.0);
    assert_eq!(drag.matched, 1);
    assert_eq!(drag.missed, 1);
    assert_eq!(drag.extras, 0);
    assert_eq!(drag.ornament_expected, 4);
    assert_eq!(drag.ornament_detected, 2);
}

#[test]
fn live_feedback_does_not_report_a_grace_as_an_extra() {
    let expected = vec![
        ornament_note("g", 0.95, 50, true),
        ornament_note("p", 1.0, 100, false),
    ];
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    for hit in [soft_hit(950.0, 50), soft_hit(1_000.0, 100)] {
        scorer.observe(hit.clone(), hit.timestamp_ms).unwrap();
        let feedback = scorer.feedback().unwrap();
        assert!(
            feedback
                .iter()
                .all(|entry| entry.result.judgement != Judgement::Extra),
            "{feedback:?}"
        );
    }
    scorer.advance_event_time(1_500.0).unwrap();
    let confirmed = scorer.take_feedback_update().unwrap();
    assert!(
        confirmed
            .iter()
            .all(|entry| entry.result.judgement != Judgement::Extra),
        "{confirmed:?}"
    );
    let summary = scorer.finish().unwrap();
    assert_eq!(summary.extras, 0);
    assert_eq!(summary.ornament_detected, 1);
}

#[test]
fn early_principal_with_rapid_following_tap_stays_credited() {
    let expected = vec![
        ornament_note("g", 0.95, 50, true),
        ornament_note("p1", 1.0, 100, false),
        ornament_note("p2", 1.25, 100, false),
    ];
    let observed = vec![
        soft_hit(380.0, 50),
        obs(390.0, Instrument::Snare),
        obs(500.0, Instrument::Snare),
    ];
    let summary = score_session(&expected, &observed, 150.0, 0.0, 0.0);
    assert_eq!(summary.matched, 2);
    assert_eq!(summary.missed, 0);
    assert_eq!(summary.extras, 1);
    assert_eq!(summary.ornament_detected, 0);
    let extra = summary
        .results
        .iter()
        .find(|result| result.judgement == Judgement::Extra)
        .expect("near-principal grace");
    assert_eq!(extra.actual_timestamp_ms, Some(380.0));
    let first = summary
        .results
        .iter()
        .find(|result| result.expected_beat == Some(1.0))
        .expect("first principal");
    assert_eq!(first.judgement, Judgement::Perfect);
    assert_eq!(first.error_ms, Some(-10.0));
}

#[test]
fn missing_drag_principal_with_both_graces_played_is_not_a_match() {
    let expected = vec![
        ornament_note("g1", 0.90, 50, true),
        ornament_note("g2", 0.95, 50, true),
        ornament_note("p", 1.0, 100, false),
    ];
    for velocity in [50_u8, 100] {
        for (first, second) in [(960.0_f64, 980.0), (965.0, 985.0)] {
            let observed = vec![soft_hit(first, velocity), soft_hit(second, velocity)];
            let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
            assert_eq!(summary.matched, 0, "velocity {velocity} pair {first}/{second}");
            assert_eq!(summary.missed, 1, "velocity {velocity} pair {first}/{second}");
            assert_eq!(summary.extras, 0, "velocity {velocity} pair {first}/{second}");
            assert_eq!(summary.ornament_expected, 2, "velocity {velocity} pair {first}/{second}");
            assert_eq!(summary.ornament_detected, 2, "velocity {velocity} pair {first}/{second}");
        }
    }
}

#[test]
fn soft_principal_only_hits_stay_principal_timed() {
    let expected = vec![
        ornament_note("g", 0.95, 50, true),
        ornament_note("p", 1.0, 100, false),
    ];
    for early in [20.0_f64, 30.0] {
        let summary = score_session(&expected, &[soft_hit(1_000.0 - early, 50)], 60.0, 0.0, 0.0);
        assert_eq!(summary.matched, 1, "early {early}");
        assert_eq!(summary.missed, 0, "early {early}");
        assert_eq!(summary.extras, 0, "early {early}");
        assert_eq!(summary.ornament_expected, 1, "early {early}");
        assert_eq!(summary.ornament_detected, 0, "early {early}");
    }
}

#[test]
fn drag_early_and_late_principals_with_grace_pair_keep_full_credit() {
    for bpm in [60.0_f64, 30.0] {
        let beat_ms = 60_000.0 / bpm;
        let expected = vec![
            ornament_note("g1", 0.90, 50, true),
            ornament_note("g2", 0.95, 50, true),
            ornament_note("p", 1.0, 100, false),
        ];
        for offset in [-0.5_f64, -5.0, -10.0, -15.0, -20.0, 10.0] {
            let observed = vec![
                soft_hit(beat_ms * 0.90, 50),
                soft_hit(beat_ms * 0.95, 50),
                soft_hit(beat_ms + offset, 100),
            ];
            let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
            assert_eq!(summary.score, Some(100.0), "bpm {bpm} offset {offset}");
            assert_eq!(summary.matched, 1, "bpm {bpm} offset {offset}");
            assert_eq!(summary.missed, 0, "bpm {bpm} offset {offset}");
            assert_eq!(summary.extras, 0, "bpm {bpm} offset {offset}");
            assert_eq!(summary.ornament_expected, 2, "bpm {bpm} offset {offset}");
            assert_eq!(summary.ornament_detected, 2, "bpm {bpm} offset {offset}");
        }
    }
}

#[test]
fn drag_early_principal_with_one_grace_missing_keeps_full_credit() {
    for bpm in [60.0_f64, 30.0] {
        let beat_ms = 60_000.0 / bpm;
        let expected = vec![
            ornament_note("g1", 0.90, 50, true),
            ornament_note("g2", 0.95, 50, true),
            ornament_note("p", 1.0, 100, false),
        ];
        for grace_shift in [0.0_f64, 10.0] {
            for offset in [-15.0_f64, -20.0] {
                let observed = vec![
                    soft_hit(beat_ms * 0.95 + grace_shift, 50),
                    soft_hit(beat_ms + offset, 100),
                ];
                let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
                assert_eq!(
                    summary.score,
                    Some(100.0),
                    "bpm {bpm} grace shift {grace_shift} offset {offset}"
                );
                assert_eq!(summary.matched, 1, "bpm {bpm} offset {offset}");
                assert_eq!(summary.missed, 0, "bpm {bpm} offset {offset}");
                assert_eq!(summary.extras, 0, "bpm {bpm} offset {offset}");
                assert_eq!(summary.ornament_expected, 2, "bpm {bpm} offset {offset}");
                assert_eq!(summary.ornament_detected, 1, "bpm {bpm} offset {offset}");
            }
        }
    }
}
