    fn auto_reset_expected() -> Vec<ScoringHit> {
        ["first", "second", "third"]
            .into_iter()
            .enumerate()
            .map(|(index, id)| ScoringHit {
                id: id.into(),
                beat: index as f64,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                note: 38,
            })
            .collect()
    }

    fn auto_reset_feedback(id: &str, judgement: Judgement, missed: bool) -> ScoringFeedback {
        ScoringFeedback {
            result: HitResult {
                expected_id: Some(id.into()),
                expected_beat: Some(0.0),
                expected_timestamp_ms: Some(1_000.0),
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: None,
                window_ms: 60.0,
                instrument: Instrument::Snare,
                midi_note: Some(38),
                judgement,
                excellent: false,
                note_score: 0.0,
                missed,
            },
            confirmed: true,
        }
    }

    #[test]
    fn auto_reset_toggle_is_available_when_practice_is_idle_or_complete() {
        assert!(auto_reset_toggle_available("idle", false));
        assert!(auto_reset_toggle_available("complete", false));
        assert!(!auto_reset_toggle_available("idle", true));
        assert!(!auto_reset_toggle_available("complete", true));
        for active_phase in ["starting", "count_in", "running", "paused", "coach_finished"] {
            assert!(!auto_reset_toggle_available(active_phase, false));
        }
    }

    #[test]
    fn auto_reset_only_triggers_for_a_missed_first_or_second_expected_note() {
        let expected = auto_reset_expected();
        for id in ["first", "second"] {
            assert!(first_two_note_missed(
                &[auto_reset_feedback(id, Judgement::Missed, true)],
                &expected,
                &[],
                0.0,
            ));
        }
        assert!(!first_two_note_missed(
            &[auto_reset_feedback("third", Judgement::Missed, true)],
            &expected,
            &[],
            0.0,
        ));
    }

    #[test]
    fn auto_reset_does_not_trigger_after_both_first_notes_are_played() {
        let expected = auto_reset_expected();
        let feedback = [
            auto_reset_feedback("first", Judgement::Perfect, false),
            auto_reset_feedback("second", Judgement::Late, false),
        ];
        assert!(!first_two_note_missed(&feedback, &expected, &[], 0.0));
    }

    #[test]
    fn auto_reset_treats_any_drum_strike_inside_the_hit_window_as_played() {
        let expected = auto_reset_expected();
        let mut wrong_drum = observed_at(1_020.0);
        wrong_drum.instrument = Instrument::Kick;
        assert!(!first_two_note_missed(
            &[auto_reset_feedback("first", Judgement::Missed, true)],
            &expected,
            &[wrong_drum],
            20.0,
        ));

        assert!(first_two_note_missed(
            &[auto_reset_feedback("first", Judgement::Missed, true)],
            &expected,
            &[observed_at(1_081.0)],
            20.0,
        ));
    }

    #[test]
    fn auto_reset_does_not_treat_an_early_or_late_judgement_as_a_miss() {
        assert!(!first_two_note_missed(
            &[auto_reset_feedback("first", Judgement::Late, false)],
            &auto_reset_expected(),
            &[],
            0.0,
        ));
        let mut provisional = auto_reset_feedback("first", Judgement::Missed, true);
        provisional.confirmed = false;
        assert!(!first_two_note_missed(
            &[provisional],
            &auto_reset_expected(),
            &[],
            0.0,
        ));
    }

    #[test]
    fn live_feedback_reports_only_physical_hits_and_never_synthesises_misses() {
        let expected = two_note_bar();
        let feedback = live_feedback(&expected, &[0.0]);
        assert_eq!(feedback.len(), 1);
        assert_eq!(feedback[0].expected_id.as_deref(), Some("bar-note-1"));
        assert_eq!(feedback[0].judgement, Judgement::Perfect);
        assert!(
            feedback
                .iter()
                .all(|hit| hit.judgement != Judgement::Missed)
        );
    }

    #[test]
    fn repeated_bar_feedback_stays_on_the_selected_staff() {
        let expected = vec![ExpectedHit {
            id: "bar-eight-loop2".into(),
            beat: 32.0,
            ..two_note_bar()[0].clone()
        }];
        let mut matched = HashSet::new();
        let mut exercise = paradiddle();
        for bar in 4..8 {
            let mut extra = exercise.hits[0].clone();
            extra.id = format!("p-{bar}-0");
            extra.beat = bar as f64 * 4.0;
            extra.notation_beat = extra.beat;
            exercise.hits.push(extra);
        }
        let sequence = BarSequence::new(&exercise, &[7]);
        assert_eq!(sequence.origin(), 28.0);
        let result = live_judgement_for_hit(
            &expected,
            &mut matched,
            &observed_at(8_000.0),
            &LiveTimingContext {
                session_start_ms: 0.0,
                bpm: 240.0,
                tempo_map: &[],
                sequence: &sequence,
                latency_ms: 0.0,
                config: ScoringConfig::default(),
            },
        );
        assert_eq!(result.expected_beat, Some(28.0));
        assert_eq!(result.actual_beat, Some(28.0));
    }

    #[test]
    fn repeat_tolerance_changes_acceptance_without_changing_classification() {
        let expected = two_note_bar();
        let early = live_feedback(&expected, &[0.0, 1_061.0]);
        assert_eq!(early[1].judgement, Judgement::Late);
        assert!(bar_attempt_is_good(2, 2, &early, RepeatTolerance::Relaxed));
        assert!(!bar_attempt_is_good(
            2,
            2,
            &early,
            RepeatTolerance::Standard
        ));
        let good = live_feedback(&expected, &[0.0, 1_025.0]);
        assert!(bar_attempt_is_good(2, 2, &good, RepeatTolerance::Standard));
        assert!(!bar_attempt_is_good(2, 2, &good, RepeatTolerance::Strict));
    }

    #[test]
    fn selected_bars_keep_score_order_and_contiguous_scoring_time() {
        let mut exercise = paradiddle();
        let mut fifth = exercise.hits[0].clone();
        fifth.id = "fifth-bar".into();
        fifth.beat = 16.0;
        fifth.notation_beat = 16.0;
        exercise.hits.push(fifth);
        let sequence = BarSequence::new(&exercise, &[4, 1, 2]);
        assert_eq!(sequence.bars(), &[1, 2, 4]);
        assert_eq!(sequence.origin(), 4.0);
        for (timeline, score) in [
            (4.0, 4.0),
            (8.0, 8.0),
            (12.0, 16.0),
            (16.0, 4.0),
            (20.0, 8.0),
            (24.0, 16.0),
        ] {
            assert_eq!(sequence.display_beat(timeline), score);
        }
        let hits = expanded_sequence_hits(&exercise, &sequence, 2);
        assert!(hits.iter().all(|hit| (4.0..28.0).contains(&hit.beat)));
        assert_eq!(
            hits.iter().map(|hit| &hit.id).collect::<HashSet<_>>().len(),
            hits.len()
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "fifth-bar-loop1" && hit.beat == 12.0)
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "fifth-bar-loop2" && hit.beat == 24.0)
        );
        let observed = hits
            .iter()
            .map(|hit| observed_at(1_000.0 + hit.beat * 250.0))
            .collect::<Vec<_>>();
        let summary = score_session_with_tempo_map(
            &hits,
            &observed,
            240.0,
            1_000.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(summary.matched, hits.len());
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(BarSequence::new(&exercise, &[]).bars(), &[0, 1, 2, 3, 4]);
    }

    #[test]
    fn presentation_uses_scoring_bar_membership_for_early_grace_notes() {
        let mut exercise = paradiddle();
        let mut grace = exercise.hits[0].clone();
        grace.id = "early-grace".into();
        grace.beat = 7.99;
        grace.notation_beat = 8.0;
        grace.grace = true;
        exercise.hits.push(grace);
        let source = presentation_exercise(&exercise);
        let presented = source
            .hits
            .iter()
            .find(|item| item.hit.id == "early-grace")
            .unwrap();
        assert_eq!(presented.source_bar, 2);
        assert_eq!(presented.hit.beat, 7.99);
        let serialized = serde_json::to_value(&source).unwrap();
        let serialized_grace = serialized["hits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "early-grace")
            .unwrap();
        assert_eq!(serialized_grace["source_bar"], 2);
        assert_eq!(serialized_grace["beat"], 7.99);
        let sequence = BarSequence::new(&exercise, &[2]);
        let expanded = expanded_sequence_hits(&exercise, &sequence, 1);
        assert!(
            expanded
                .iter()
                .any(|hit| hit.id == "early-grace-loop1" && hit.beat == 7.99)
        );
    }

    #[test]
    fn loop_label_follows_the_bar_indicator_current_total_convention() {
        assert_eq!(loop_label(0, 1), "1/1 LOOPS");
        assert_eq!(loop_label(0, 4), "1/4 LOOPS");
        assert_eq!(loop_label(1, 4), "2/4 LOOPS");
        assert_eq!(loop_label(3, 4), "4/4 LOOPS");
        assert_eq!(loop_label(0, 0), "1/∞ LOOPS");
        assert_eq!(loop_label(2, 0), "3/∞ LOOPS");
    }

    #[test]
    fn notes_immediately_after_a_loop_boundary_keep_distinct_ids_and_match() {
        let exercise = paradiddle();
        let sequence = BarSequence::new(&exercise, &[]);
        let hits = expanded_sequence_hits(&exercise, &sequence, 2);
        let boundary = hits
            .iter()
            .filter(|hit| (hit.beat - 16.0).abs() < 0.001 || (hit.beat - 16.5).abs() < 0.001)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(
            boundary
                .iter()
                .map(|hit| hit.id.as_str())
                .collect::<Vec<_>>(),
            vec!["p-0-0-loop2", "p-0-1-loop2"]
        );
        let observed = boundary
            .iter()
            .map(|hit| observed_at(hit.beat * 1_000.0))
            .collect::<Vec<_>>();
        let summary = score_session_with_tempo_map(
            &boundary,
            &observed,
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(summary.matched, 2);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
    }

    #[test]
    fn selected_bar_jumps_preserve_source_tempos_and_grace_offsets() {
        let mut exercise = paradiddle();
        let mut principal = exercise.hits[0].clone();
        principal.id = "principal".into();
        principal.beat = 16.0;
        principal.notation_beat = 16.0;
        let mut grace = principal.clone();
        grace.id = "grace".into();
        grace.beat = 15.875;
        grace.grace = true;
        exercise.hits.extend([grace, principal]);
        exercise.tempo_map = [(0.0, 60.0), (4.0, 120.0), (8.0, 90.0), (16.0, 180.0)]
            .into_iter()
            .map(|(beat, bpm)| TempoChange {
                tick: (beat * exercise.ticks_per_beat as f64) as u64,
                beat,
                bpm,
            })
            .collect();
        let sequence = BarSequence::new(&exercise, &[1, 2, 4]);
        let tempo = expanded_sequence_tempo_map(&exercise, &sequence, 2);
        assert_eq!(
            tempo
                .iter()
                .map(|change| (change.beat, change.bpm))
                .collect::<Vec<_>>(),
            vec![
                (4.0, 120.0),
                (8.0, 90.0),
                (12.0, 180.0),
                (16.0, 120.0),
                (20.0, 90.0),
                (24.0, 180.0)
            ]
        );
        let hits = expanded_sequence_hits(&exercise, &sequence, 2);
        assert!(
            hits.iter()
                .any(|hit| hit.id == "grace-loop1" && hit.beat == 11.875)
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "principal-loop1" && hit.beat == 12.0)
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "grace-loop2" && hit.beat == 23.875)
        );
    }

    #[test]
    fn legacy_bar_ranges_migrate_to_individual_selections() {
        let exercise = paradiddle();
        assert_eq!(legacy_selected_bars(&exercise, 1, 2), vec![1, 2]);
        assert_eq!(
            legacy_selected_bars(&exercise, 1, usize::MAX),
            vec![1, 2, 3]
        );
        assert!(legacy_selected_bars(&exercise, 0, usize::MAX).is_empty());
    }

    #[test]
    fn repeat_attempt_aggregate_matches_combined_summaries() {
        let expected = two_note_bar();
        let score = |timestamps: &[f64]| {
            score_session_with_tempo_map(
                &expected,
                &timestamps
                    .iter()
                    .copied()
                    .map(observed_at)
                    .collect::<Vec<_>>(),
                60.0,
                0.0,
                0.0,
                ScoringConfig::default(),
                &[],
            )
        };
        let attempts = vec![
            score(&[0.0, 1_000.0]),
            score(&[10.0]),
            score(&[0.0, 1_040.0, 1_500.0]),
        ];

        let combined = combined_summaries(&attempts);
        let mut aggregate = RepeatAttemptAggregate::default();
        for attempt in &attempts {
            aggregate.push(attempt, 4.0, &[0]);
        }
        let incremental = aggregate.summary();

        assert_eq!(incremental.score, combined.score);
        assert_eq!(incremental.matched, combined.matched);
        assert_eq!(incremental.expected, combined.expected);
        assert_eq!(incremental.missed, combined.missed);
        assert_eq!(incremental.extras, combined.extras);
        assert_eq!(incremental.wrong_instrument, combined.wrong_instrument);
        assert_eq!(incremental.mean_abs_error_ms, combined.mean_abs_error_ms);
        assert_eq!(
            incremental.signed_mean_error_ms,
            combined.signed_mean_error_ms
        );
        // The running aggregate derives the spread from accumulated sums, so
        // it can differ from the concatenated two-pass result only by rounding.
        assert!(
            (incremental.timing_consistency_ms.unwrap() - combined.timing_consistency_ms.unwrap())
                .abs()
                < 1e-9
        );
        assert_eq!(incremental.scoring_version, combined.scoring_version);
        // Per-hit detail is intentionally not retained.
        assert!(incremental.results.is_empty());

        assert_eq!(
            aggregate.aggregates(),
            SessionAggregates::from_summary(&combined)
        );

        // The finish-time diagnosis input must match what the concatenated
        // summary produced. Downstream state keeps only the counts, so compare
        // the recorded attempt rather than the intentionally unretained
        // per-hit error lists.
        let conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        let expected_observation =
            diagnosis_observation(1, "exercise", &[0], conditions, 4.0, &combined);
        let actual_observation = aggregate.observation(1, "exercise", &[0], conditions);
        assert_eq!(actual_observation.canonical, expected_observation.canonical);
        assert_eq!(
            actual_observation
                .bars
                .iter()
                .map(|bar| (bar.bar, bar.expected, bar.perfect, bar.good, bar.missed))
                .collect::<Vec<_>>(),
            expected_observation
                .bars
                .iter()
                .map(|bar| (bar.bar, bar.expected, bar.perfect, bar.good, bar.missed))
                .collect::<Vec<_>>()
        );
        let mut expected_state = LearningState::new(16);
        let mut actual_state = LearningState::new(16);
        let mut expected_record = expected_state.record(&expected_observation, 0).record;
        let mut actual_record = actual_state.record(&actual_observation, 0).record;
        // The repeat aggregate deliberately keeps only counts, so it has no
        // per-hit errors from which to build the bounded timing summary. Every
        // other recorded field must still match exactly.
        assert!(!expected_record.bar_timing.is_empty());
        assert!(actual_record.bar_timing.is_empty());
        expected_record.bar_timing.clear();
        actual_record.bar_timing.clear();
        // The aggregate keeps the per-pass authored sequence position. A
        // concatenated summary has only a global result index, so compare the
        // shared occurrence/count evidence independently of that tie-breaker.
        for note in &mut expected_record.note_timing {
            note.authored_order = 0;
        }
        for note in &mut actual_record.note_timing {
            note.authored_order = 0;
        }
        assert_eq!(actual_record, expected_record);
    }

    #[test]
    fn repeat_attempt_aggregate_retains_no_per_attempt_detail() {
        let expected = two_note_bar();
        let attempt = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut aggregate = RepeatAttemptAggregate::default();
        let baseline = std::mem::size_of_val(&aggregate);
        for _ in 0..1_000 {
            aggregate.push(&attempt, 4.0, &[0]);
        }
        assert_eq!(std::mem::size_of_val(&aggregate), baseline);
        assert_eq!(aggregate.attempts, 1_000);
        // The bar map is bounded by the performed selection, not attempts.
        assert_eq!(aggregate.bars.len(), 1);
        assert!(aggregate.summary().results.is_empty());
    }

    #[test]
    fn failed_repeat_attempts_remain_in_the_score() {
        let expected = two_note_bar();
        let mut summary = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let failed = live_feedback(&expected, &[0.0]);
        include_failed_repeat_attempts(&mut summary, &[(2, failed)]);
        assert_eq!(summary.expected, 4);
        assert_eq!(summary.matched, 3);
        assert_eq!(summary.missed, 1);
        assert_eq!(summary.score, Some(75.0));
    }

    #[test]
    fn live_projection_bounds_unmatched_markers_without_losing_expected_feedback() {
        let expected = LiveJudgement {
            expected_id: Some("expected-note".into()),
            iteration: Some(0),
            expected_beat: Some(0.0),
            actual_beat: None,
            instrument: Instrument::Snare,
            judgement: Judgement::Missed,
            error_ms: 0.0,
            excellent: false,
            note_score: 0.0,
            event_id: Some("expected-note:none:0".into()),
            confirmed: true,
            suppressed: false,
        };
        let mut update = vec![expected];
        update.extend((0..300).map(|index| LiveJudgement {
            expected_id: None,
            iteration: None,
            expected_beat: None,
            actual_beat: Some(index as f64),
            instrument: Instrument::Snare,
            judgement: Judgement::Extra,
            error_ms: 0.0,
            excellent: false,
            note_score: 0.0,
            event_id: Some(format!("extra-{index}")),
            confirmed: true,
            suppressed: false,
        }));

        let mut visible = Vec::new();
        merge_live_feedback(&mut visible, update);

        assert_eq!(visible.len(), LIVE_UNMATCHED_FEEDBACK_LIMIT + 1);
        assert!(
            visible
                .iter()
                .any(|judgement| judgement.expected_id.as_deref() == Some("expected-note"))
        );
        let unmatched = visible
            .iter()
            .filter(|judgement| judgement.expected_id.is_none())
            .collect::<Vec<_>>();
        assert_eq!(unmatched.len(), LIVE_UNMATCHED_FEEDBACK_LIMIT);
        assert_eq!(unmatched[0].event_id.as_deref(), Some("extra-44"));
        assert_eq!(
            unmatched.last().unwrap().event_id.as_deref(),
            Some("extra-299")
        );
    }

    #[test]
    fn live_projection_merge_keeps_only_the_latest_value_for_each_key() {
        let judgement = |expected_id: Option<&str>,
                         iteration: Option<usize>,
                         event_id: Option<&str>,
                         judgement: Judgement,
                         confirmed: bool| LiveJudgement {
            expected_id: expected_id.map(str::to_string),
            iteration,
            expected_beat: expected_id.map(|_| 1.0),
            actual_beat: Some(1.0),
            instrument: Instrument::Snare,
            judgement,
            error_ms: 0.0,
            excellent: judgement == Judgement::Perfect,
            note_score: 0.0,
            event_id: event_id.map(str::to_string),
            confirmed,
            suppressed: false,
        };
        let mut visible = vec![
            judgement(
                Some("expected"),
                Some(0),
                Some("old-expected"),
                Judgement::Perfect,
                true,
            ),
            judgement(None, None, Some("extra"), Judgement::Extra, true),
            judgement(None, None, Some("stale"), Judgement::Extra, false),
        ];
        let update = vec![
            judgement(
                Some("expected"),
                Some(0),
                Some("first-expected"),
                Judgement::Good,
                false,
            ),
            judgement(
                Some("expected"),
                Some(0),
                Some("latest-expected"),
                Judgement::Late,
                false,
            ),
            judgement(None, None, Some("extra"), Judgement::WrongInstrument, false),
            judgement(None, None, Some("extra"), Judgement::Extra, false),
        ];

        merge_live_feedback(&mut visible, update);

        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].event_id.as_deref(), Some("latest-expected"));
        assert_eq!(visible[0].judgement, Judgement::Late);
        assert_eq!(visible[1].event_id.as_deref(), Some("extra"));
        assert_eq!(visible[1].judgement, Judgement::Extra);
    }

    #[test]
    fn merge_live_feedback_reports_whether_the_projection_changed() {
        let judgement = |event_id: &str, confirmed: bool| LiveJudgement {
            expected_id: Some("expected".into()),
            iteration: Some(0),
            expected_beat: Some(0.0),
            actual_beat: Some(0.0),
            instrument: Instrument::Snare,
            judgement: Judgement::Perfect,
            error_ms: 0.0,
            excellent: true,
            note_score: 100.0,
            event_id: Some(event_id.into()),
            confirmed,
            suppressed: false,
        };

        let mut projection = vec![judgement("first", true)];
        // An empty update - a scoring turn that produced nothing - neither
        // clones nor marks the projection, so no visual commit is scheduled.
        assert!(!merge_live_feedback(&mut projection, vec![]));
        assert_eq!(projection.len(), 1);
        // A provisional correction replaces the keyed entry.
        assert!(merge_live_feedback(
            &mut projection,
            vec![judgement("second", false)]
        ));
        assert_eq!(projection[0].event_id.as_deref(), Some("second"));
        // A confirmation of the same entry is a change.
        assert!(merge_live_feedback(
            &mut projection,
            vec![judgement("second", true)]
        ));
        assert_eq!(projection.len(), 1);
        assert!(projection[0].confirmed);
        // Dropping the last unmatched entry through the visual bound is also
        // a change, even though nothing was appended.
        let overflow = (0..LIVE_UNMATCHED_FEEDBACK_LIMIT + 1)
            .map(|index| LiveJudgement {
                expected_id: None,
                iteration: None,
                expected_beat: None,
                actual_beat: Some(index as f64),
                instrument: Instrument::Snare,
                judgement: Judgement::Extra,
                error_ms: 0.0,
                excellent: false,
                note_score: 0.0,
                event_id: Some(format!("overflow-{index}")),
                confirmed: true,
                suppressed: false,
            })
            .collect();
        assert!(merge_live_feedback(&mut projection, overflow));
    }

    /// Issue 278 (A): the boundary drain merges the outgoing attempt's
    /// settled tail feedback into the running successor's projection. Once
    /// the outgoing summary is complete, exactly those judgements are erased
    /// so the repeated attempt begins unjudged - while the successor's own
    /// judgements, including a fresh re-judgement of the same expected note
    /// under a different event id, survive untouched.
    #[test]
    fn drained_tail_feedback_is_erased_without_touching_successor_judgements() {
        let judgement = |expected_id: Option<&str>, event_id: &str| LiveJudgement {
            expected_id: expected_id.map(str::to_string),
            iteration: Some(0),
            expected_beat: expected_id.map(|_| 1.0),
            actual_beat: Some(1.0),
            instrument: Instrument::Snare,
            judgement: Judgement::Late,
            error_ms: 12.0,
            excellent: false,
            note_score: 70.0,
            event_id: Some(event_id.into()),
            confirmed: true,
            suppressed: false,
        };
        // The outgoing attempt's final two notes settled during the drain and
        // were merged onto the successor's frames; the successor has already
        // judged its own first note, and re-judged one of the tail notes
        // under a fresh event id (the keyed merge replaced the drained
        // entry).
        let mut projection = vec![
            judgement(Some("bar-0-note-14"), "bar-0-note-14:3221.400:12"),
            judgement(Some("bar-0-note-15"), "bar-0-note-15:3327.900:13"),
            judgement(Some("bar-0-note-0"), "bar-0-note-0:3335.100:0"),
            judgement(Some("bar-0-note-15"), "bar-0-note-15:3340.200:1"),
        ];
        let drained_ids = [
            "bar-0-note-14:3221.400:12".to_string(),
            "bar-0-note-15:3327.900:13".to_string(),
        ];

        assert!(remove_drained_events(&mut projection, &drained_ids));
        let event_ids: Vec<_> = projection
            .iter()
            .map(|judgement| judgement.event_id.as_deref().unwrap())
            .collect();
        assert_eq!(
            event_ids,
            ["bar-0-note-0:3335.100:0", "bar-0-note-15:3340.200:1"]
        );
        // Erasing again is a no-op and schedules no commit.
        assert!(!remove_drained_events(&mut projection, &drained_ids));
        // An empty ledger never touches the projection.
        assert!(!remove_drained_events(&mut projection, &[]));
        assert_eq!(projection.len(), 2);
    }

    /// Quantify the projection cost that each visual commit serializes at
    /// early, middle and late positions of a long iteration. This is a
    /// labelled proxy: serde_json bytes here stand in for the
    /// serde_wasm_bindgen payload the browser receives. Per hit the presenter
    /// performs none of this work - only the commit does.
    #[test]
    fn visual_commit_payload_proxy_across_long_iterations() {
        let unmatched = |index: usize| LiveJudgement {
            expected_id: None,
            iteration: None,
            expected_beat: None,
            actual_beat: Some(index as f64),
            instrument: Instrument::Snare,
            judgement: Judgement::Extra,
            error_ms: 0.0,
            excellent: false,
            note_score: 0.0,
            event_id: Some(format!("unmatched:{index}")),
            confirmed: true,
            suppressed: false,
        };
        let mut projection = Vec::new();
        for (position, count) in [("early", 32), ("middle", 128), ("late", 256)] {
            while projection.len() < count {
                let index = projection.len();
                let update = if index % 8 == 0 {
                    vec![LiveJudgement {
                        expected_id: Some(format!("expected-{index}")),
                        iteration: Some(0),
                        expected_beat: Some(index as f64),
                        actual_beat: Some(index as f64),
                        instrument: Instrument::Snare,
                        judgement: Judgement::Good,
                        error_ms: 12.0,
                        excellent: false,
                        note_score: 90.0,
                        event_id: Some(format!("expected-{index}:hit")),
                        confirmed: true,
                        suppressed: false,
                    }]
                } else {
                    vec![unmatched(index)]
                };
                assert!(merge_live_feedback(&mut projection, update));
            }
            let items = projection.len();
            let bytes = serde_json::to_vec(&projection)
                .expect("proxy serialization")
                .len();
            assert_eq!(items, count, "{position} position item count");
            // The whole projection is still handed to the notation diff per
            // commit; entry-level deltas are the coordinated F06/F07 follow-up.
            assert!(bytes > 0, "{position} position must quantify payload bytes");
            assert!(
                bytes < 64 * 1024,
                "{position} position payload {bytes} bytes"
            );
        }
    }
