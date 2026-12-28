    fn diagnosis_hit(beat: Option<f64>, judgement: Judgement, error: Option<f64>) -> HitResult {
        HitResult {
            expected_id: beat.map(|_| "expected".into()),
            expected_beat: beat,
            expected_timestamp_ms: None,
            observed_ms: error.map(|error| 1_000.0 + error),
            actual_timestamp_ms: None,
            error_ms: error,
            window_ms: 100.0,
            instrument: Instrument::Snare,
            midi_note: None,
            judgement,
            excellent: false,
            note_score: 0.0,
            missed: matches!(judgement, Judgement::Missed),
        }
    }

    #[test]
    fn diagnosis_groups_canonical_results_by_source_bar() {
        let results = vec![
            diagnosis_hit(Some(0.0), Judgement::Perfect, Some(5.0)),
            diagnosis_hit(Some(5.0), Judgement::Missed, None),
            diagnosis_hit(Some(4.0), Judgement::Good, Some(-3.0)),
            // Extra hits carry no expected beat and stay attempt-level.
            diagnosis_hit(None, Judgement::Extra, None),
        ];
        let bars = diagnosis_bar_observations(&results, 4.0, &[0, 1]);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].bar, 0);
        assert_eq!(bars[0].expected, 1);
        assert_eq!(bars[0].perfect, 1);
        assert_eq!(bars[0].matched_errors_ms, vec![5.0]);
        assert_eq!(bars[1].bar, 1);
        assert_eq!(bars[1].expected, 2);
        assert_eq!(bars[1].good, 1);
        assert_eq!(bars[1].missed, 1);
        assert_eq!(bars[1].matched_errors_ms, vec![-3.0]);

        let summary = SessionSummary {
            score: None,
            matched: 2,
            expected: 3,
            missed: 1,
            extras: 1,
            wrong_instrument: 0,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: SCORING_VERSION.into(),
            results,
        };
        let conditions = PracticeConditions::new(
            60.0,
            diagnosis_metronome_support(true, 1),
            DEFAULT_GOOD_MS,
            80.0,
        );
        let observation = diagnosis_observation(7, "exercise", &[0, 1], conditions, 4.0, &summary);
        assert_eq!(observation.attempt, 7);
        assert_eq!(observation.performed_bars, vec![0, 1]);
        assert_eq!(observation.canonical.expected, 3);
        assert_eq!(observation.canonical.perfect, 1);
        assert_eq!(observation.canonical.good, 1);
        assert_eq!(observation.canonical.missed, 1);
        assert_eq!(observation.canonical.extra, 1);
        assert_eq!(observation.bars.len(), 2);
        assert_eq!(conditions.metronome, MetronomeSupport::Click);
    }

    fn diagnosis_summary_of(results: Vec<HitResult>) -> SessionSummary {
        let missed = results
            .iter()
            .filter(|result| result.judgement == Judgement::Missed)
            .count();
        let matched = results
            .iter()
            .filter(|result| {
                matches!(
                    result.judgement,
                    Judgement::Perfect
                        | Judgement::Good
                        | Judgement::OnTime
                        | Judgement::Early
                        | Judgement::Late
                )
            })
            .count();
        SessionSummary {
            score: None,
            matched,
            expected: matched + missed,
            missed,
            extras: 0,
            wrong_instrument: 0,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: SCORING_VERSION.into(),
            results,
        }
    }

    #[test]
    fn diagnosis_maps_noncontiguous_timeline_beats_to_performed_bars() {
        // Performed bars 1 and 3: timeline bar 1 is source 1, timeline bar 2
        // is source 3 (not source 2).
        let results = vec![
            diagnosis_hit(Some(4.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(8.0), Judgement::Missed, None),
        ];
        let bars = diagnosis_bar_observations(&results, 4.0, &[1, 3]);
        assert_eq!(
            bars.iter().map(|bar| bar.bar).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(bars[0].perfect, 1);
        assert_eq!(bars[1].missed, 1);
    }

    #[test]
    fn looped_noncontiguous_diagnosis_practises_only_performed_weak_bars() {
        // Two loops over bars [1, 3]: timeline bars 1..4 map to 1, 3, 1, 3.
        let results = vec![
            diagnosis_hit(Some(4.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(8.0), Judgement::Missed, None),
            diagnosis_hit(Some(12.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(16.0), Judgement::Missed, None),
        ];
        let summary = diagnosis_summary_of(results);
        let bars = diagnosis_bar_observations(&summary.results, 4.0, &[1, 3]);
        assert_eq!(
            bars.iter().map(|bar| bar.bar).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(bars[0].perfect, 2);
        assert_eq!(bars[1].missed, 2);

        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        let mut recommendation = None;
        for attempt in 1..=4u64 {
            let observation =
                diagnosis_observation(attempt, "exercise", &[1, 3], conditions, 4.0, &summary);
            state.record(&observation, 0);
            if let DiagnosisOutcome::Recommendation(found) =
                policy.observe(&state, &observation, PracticeMode::Practice)
            {
                recommendation = Some(found);
            }
        }
        let recommendation = recommendation.expect("expected a recommendation");
        assert_eq!(recommendation.range, BarRange::new(3, 3));
        let practise_selection: Vec<usize> = recommendation.range.bars().collect();
        assert_eq!(practise_selection, vec![3]);
    }

    #[test]
    fn diagnosis_metronome_support_tracks_enablement_and_subdivision() {
        assert_eq!(diagnosis_metronome_support(false, 4), MetronomeSupport::Off);
        assert_eq!(
            diagnosis_metronome_support(true, 1),
            MetronomeSupport::Click
        );
        assert_eq!(
            diagnosis_metronome_support(true, 2),
            MetronomeSupport::Subdivision
        );
    }

    #[test]
    fn a_drained_attempt_keeps_its_launch_time_metronome() {
        use crate::coach_observation::attempt_metronome_support;
        // A seamless successor may already play new support when the previous
        // attempt's scoring tail drains. The drained attempt is observed with
        // what it launched with; an ordinary attempt uses its own launch.
        let outgoing = (MetronomeSupport::Subdivision, 4);
        let successor = (MetronomeSupport::Subdivision, 2);
        assert_eq!(attempt_metronome_support(Some(outgoing), successor), outgoing);
        assert_eq!(attempt_metronome_support(None, successor), successor);
    }

    fn diagnosis_summary(fail_bar_one: bool) -> SessionSummary {
        let results = (0..4)
            .map(|bar| {
                let beat = bar as f64 * 4.0;
                if bar == 1 && fail_bar_one {
                    diagnosis_hit(Some(beat), Judgement::Missed, None)
                } else {
                    diagnosis_hit(Some(beat), Judgement::Perfect, Some(2.0))
                }
            })
            .collect::<Vec<_>>();
        let missed = results
            .iter()
            .filter(|result| result.judgement == Judgement::Missed)
            .count();
        SessionSummary {
            score: None,
            matched: results.len() - missed,
            expected: results.len(),
            missed,
            extras: 0,
            wrong_instrument: 0,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: SCORING_VERSION.into(),
            results,
        }
    }

    #[test]
    fn assembled_observations_drive_a_dismissible_recommendation() {
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        let mut last = None;
        for attempt in 1..=4u64 {
            // The first attempt is warm-up; the next three repeat the weak bar.
            let summary = diagnosis_summary(attempt >= 2);
            let observation = diagnosis_observation(
                attempt,
                "exercise",
                &[0, 1, 2, 3],
                conditions,
                4.0,
                &summary,
            );
            state.record(&observation, 0);
            let outcome = policy.observe(&state, &observation, PracticeMode::Practice);
            last = Some((observation, outcome));
        }
        let (observation, outcome) = last.unwrap();
        let DiagnosisOutcome::Recommendation(recommendation) = outcome else {
            panic!("expected a recommendation, got {outcome:?}");
        };
        assert!(recommendation.range.contains(1));
        let key = diagnosis_prompt_key(&recommendation);
        policy.choose(DiagnosisChoice::Dismiss, &recommendation);
        // Unchanged evidence is suppressed after a dismissal.
        assert_eq!(
            policy.observe(&state, &observation, PracticeMode::Practice),
            DiagnosisOutcome::Dismissed
        );
        assert_eq!(diagnosis_prompt_key(&recommendation), key);
    }

    fn repetition_context(expected_per_repetition: usize) -> RepetitionDiagnosisContext {
        RepetitionDiagnosisContext {
            exercise: "exercise".into(),
            content_hash: "hash".into(),
            selected_track: 0,
            performed_bars: vec![0],
            patterns: Vec::new(),
            conditions: PracticeConditions::new(
                60.0,
                MetronomeSupport::Click,
                DEFAULT_GOOD_MS,
                80.0,
            ),
            bar_beats: 4.0,
            sequence_origin: 0.0,
            sequence_length: 4.0,
            expected_per_repetition,
            origin_ms: 0.0,
            bpm: 60.0,
            tempo_map: Vec::new(),
        }
    }

    #[test]
    fn looped_run_splits_into_one_independent_attempt_per_repetition() {
        // Four repetitions of one bar: repetitions 2 and 4 fail the bar.
        let results = vec![
            diagnosis_hit(Some(0.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(1.0), Judgement::Perfect, Some(-2.0)),
            diagnosis_hit(Some(4.0), Judgement::Missed, None),
            diagnosis_hit(Some(5.0), Judgement::Perfect, Some(3.0)),
            diagnosis_hit(Some(8.0), Judgement::Perfect, Some(1.0)),
            diagnosis_hit(Some(9.0), Judgement::Perfect, Some(-1.0)),
            diagnosis_hit(Some(12.0), Judgement::Missed, None),
            diagnosis_hit(Some(13.0), Judgement::Missed, None),
        ];
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let attempts = (0..4)
            .map(|repetition| context.summary_for(&summary, repetition, 4))
            .collect::<Vec<_>>();
        assert_eq!(attempts.len(), 4);
        assert!(attempts.iter().all(|attempt| attempt.expected == 2));
        assert_eq!(attempts[0].missed, 0);
        assert_eq!(attempts[1].missed, 1);
        assert_eq!(attempts[2].missed, 0);
        assert_eq!(attempts[3].missed, 2);

        // Each repetition is its own diagnosis attempt: the first is
        // familiarisation and the remaining three are comparable evidence.
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let mut recommendation = None;
        for (index, attempt) in attempts.iter().enumerate() {
            let observation = context.observation(index as u64 + 1, attempt);
            state.record(&observation, 0);
            if let DiagnosisOutcome::Recommendation(found) =
                policy.observe(&state, &observation, PracticeMode::Practice)
            {
                recommendation = Some(found);
            }
        }
        let recommendation =
            recommendation.expect("four finite loops should establish persistent weakness");
        assert_eq!(recommendation.range, BarRange::new(0, 0));
    }

    fn observe_looped_summaries(
        context: &RepetitionDiagnosisContext,
        state: &mut LearningState,
        policy: &mut DiagnosisPolicy,
        attempt_offset: u64,
        summaries: &[SessionSummary],
    ) -> Vec<DiagnosisOutcome> {
        summaries
            .iter()
            .enumerate()
            .map(|(index, summary)| {
                let observation = context.observation(attempt_offset + index as u64 + 1, summary);
                state.record(&observation, 0);
                policy.observe(state, &observation, PracticeMode::Practice)
            })
            .collect()
    }

    #[test]
    fn clean_looped_repetitions_never_suggest_focused_practice() {
        // Four clean repetitions: enough comparable attempts, but no weakness.
        let results = (0..4)
            .flat_map(|repetition| {
                let base = repetition as f64 * 4.0;
                [
                    diagnosis_hit(Some(base), Judgement::Perfect, Some(1.0)),
                    diagnosis_hit(Some(base + 1.0), Judgement::Perfect, Some(-1.0)),
                ]
            })
            .collect::<Vec<_>>();
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let summaries = (0..4)
            .map(|repetition| context.summary_for(&summary, repetition, 4))
            .collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        assert!(
            outcomes
                .iter()
                .all(|outcome| !matches!(outcome, DiagnosisOutcome::Recommendation(_))),
            "clean repetitions must not diagnose: {outcomes:?}"
        );
    }

    #[test]
    fn too_few_looped_repetitions_stay_below_the_evidence_threshold() {
        // Three failing repetitions are still one warm-up plus only two
        // assessed attempts, one short of the policy's default requirement.
        let results = (0..3)
            .flat_map(|repetition| {
                let base = repetition as f64 * 4.0;
                [
                    diagnosis_hit(Some(base), Judgement::Missed, None),
                    diagnosis_hit(Some(base + 1.0), Judgement::Missed, None),
                ]
            })
            .collect::<Vec<_>>();
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let summaries = (0..3)
            .map(|repetition| context.summary_for(&summary, repetition, 3))
            .collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        assert!(
            outcomes
                .iter()
                .all(|outcome| !matches!(outcome, DiagnosisOutcome::Recommendation(_))),
            "insufficient repetitions must not diagnose: {outcomes:?}"
        );
        assert!(matches!(
            outcomes.last(),
            Some(DiagnosisOutcome::InsufficientEvidence { .. })
        ));
    }

    #[test]
    fn changed_conditions_do_not_pool_repetition_evidence() {
        let failing = diagnosis_summary_of(vec![
            diagnosis_hit(Some(0.0), Judgement::Missed, None),
            diagnosis_hit(Some(1.0), Judgement::Missed, None),
        ]);
        let context = repetition_context(2);
        let summaries = (0..4).map(|_| failing.clone()).collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        assert!(
            outcomes
                .iter()
                .any(|outcome| matches!(outcome, DiagnosisOutcome::Recommendation(_))),
            "the first run should establish persistent weakness: {outcomes:?}"
        );

        // A tempo change makes the new repetition incomparable with the first
        // run, so it starts a fresh warm-up instead of inheriting a prompt.
        let mut faster = repetition_context(2);
        faster.conditions =
            PracticeConditions::new(75.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        faster.bpm = 75.0;
        let outcomes = observe_looped_summaries(&faster, &mut state, &mut policy, 4, &[failing]);
        assert_eq!(outcomes, vec![DiagnosisOutcome::WarmingUp { remaining: 1 }]);
    }

    #[test]
    fn dismissal_identity_ignores_monotonic_evidence_counts() {
        let failing = diagnosis_summary_of(vec![
            diagnosis_hit(Some(0.0), Judgement::Missed, None),
            diagnosis_hit(Some(1.0), Judgement::Missed, None),
        ]);
        let context = repetition_context(2);
        let summaries = (0..5).map(|_| failing.clone()).collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        let recommendations = outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                DiagnosisOutcome::Recommendation(recommendation) => Some(recommendation),
                _ => None,
            })
            .collect::<Vec<_>>();
        let (first, later) = (
            recommendations.first().expect("first recommendation"),
            recommendations.last().expect("later recommendation"),
        );
        // The exact evidence digest changes as the weakness continues...
        assert_ne!(diagnosis_prompt_key(first), diagnosis_prompt_key(later));
        // ...but the stable identity does not, so a dismissal still holds.
        let identity = diagnosis_recommendation_identity(first);
        assert_eq!(identity, diagnosis_recommendation_identity(later));
        assert!(diagnosis_prompt_suppressed(later, None, Some(&identity)));
    }

    #[test]
    fn unaddressed_hits_are_owned_by_the_repetition_they_sounded_in() {
        let mut extra = diagnosis_hit(None, Judgement::Extra, None);
        extra.actual_timestamp_ms = Some(4_500.0);
        let results = vec![
            diagnosis_hit(Some(0.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(1.0), Judgement::Perfect, Some(-2.0)),
            diagnosis_hit(Some(4.0), Judgement::Missed, None),
            diagnosis_hit(Some(5.0), Judgement::Perfect, Some(3.0)),
            extra,
            diagnosis_hit(Some(8.0), Judgement::Perfect, Some(1.0)),
            diagnosis_hit(Some(9.0), Judgement::Perfect, Some(-1.0)),
        ];
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let attempts = (0..3)
            .map(|repetition| context.summary_for(&summary, repetition, 3))
            .collect::<Vec<_>>();
        assert_eq!(attempts[0].extras, 0);
        assert_eq!(attempts[1].extras, 1);
        assert_eq!(attempts[2].extras, 0);
    }

    #[test]
    fn continuous_tracker_consumes_each_settled_repetition_exactly_once() {
        let mut expected = two_note_bar();
        let mut second = expected.clone();
        for hit in &mut second {
            hit.id = format!("{}-second", hit.id);
            hit.beat += 4.0;
            hit.notation_beat += 4.0;
        }
        expected.extend(second);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        let mut tracker = ContinuousRepetitionDiagnosis {
            context: repetition_context(2),
            next: 0,
            match_ms: DEFAULT_MATCH_MS,
        };

        // The first repetition's tail is not settled yet.
        let before_tail = 4_000.0 + DEFAULT_MATCH_MS;
        scorer.advance_event_time(before_tail).unwrap();
        assert!(tracker.settled(&scorer, 2).is_empty());
        assert_eq!(tracker.next, 0);

        // Once its last note can no longer match, exactly one attempt lands.
        scorer
            .advance_event_time(4_000.0 + 2.0 * DEFAULT_MATCH_MS + 1.0)
            .unwrap();
        let settled = tracker.settled(&scorer, 2);
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].expected, 2);
        assert_eq!(tracker.next, 1);
        // Re-observing the same settled ledger must not duplicate it.
        assert!(tracker.settled(&scorer, 2).is_empty());

        scorer
            .advance_event_time(8_000.0 + 2.0 * DEFAULT_MATCH_MS + 1.0)
            .unwrap();
        let settled = tracker.settled(&scorer, 2);
        assert_eq!(settled.len(), 1);
        assert_eq!(tracker.next, 2);
        assert!(tracker.settled(&scorer, 2).is_empty());
    }

    #[test]
    fn diagnosis_choice_persists_through_the_settings_store() {
        let saved = Settings {
            diagnosis_enabled: Some(false),
            diagnosis_dismissed: Some("exercise|0|1|60".into()),
            ..Settings::default()
        };
        let value = serde_json::to_value(&saved).unwrap();
        assert_eq!(value["diagnosisEnabled"], false);
        assert_eq!(value["diagnosisDismissed"], "exercise|0|1|60");
        let restored: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(restored.diagnosis_enabled, Some(false));
        assert_eq!(
            restored.diagnosis_dismissed.as_deref(),
            Some("exercise|0|1|60")
        );

        let recovered = recover_settings(&serde_json::json!({
            "diagnosisEnabled": true,
            "diagnosisDismissed": "other"
        }))
        .expect("object record");
        assert_eq!(recovered.settings.diagnosis_enabled, Some(true));
        assert_eq!(
            recovered.settings.diagnosis_dismissed.as_deref(),
            Some("other")
        );
    }

    use rudiment_core::learning::{NoteTimingOutcome, NoteTimingRecord};

    #[test]
    fn canonical_scorer_attributes_misses_but_not_extras_or_wrong_instruments() {
        use rudiment_core::scoring::{ScoringConfig, score_session_with_config};

        let expected = vec![rudiment_core::ExpectedHit {
            id: "snare-0".into(),
            tick: 0,
            beat: 0.0,
            notation_beat: 0.0,
            raw_duration_ticks: None,
            notation_duration_beats: 0.25,
            instrument: Instrument::Snare,
            articulation: rudiment_core::Articulation::Unspecified,
            velocity: 100,
            accent: false,
            grace: false,
            hand: rudiment_core::Hand::Unknown,
            channel: 10,
            note: 38,
        }];
        let observed = vec![
            rudiment_core::ObservedHit {
                timestamp_ms: 0.0,
                instrument: Instrument::Kick,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                source: rudiment_core::InputSource::Midi,
                raw_note: Some(36),
                raw_channel: Some(10),
            },
            rudiment_core::ObservedHit {
                timestamp_ms: 500.0,
                instrument: Instrument::Kick,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                source: rudiment_core::InputSource::Midi,
                raw_note: Some(36),
                raw_channel: Some(10),
            },
        ];
        let summary = score_session_with_config(
            &expected,
            &observed,
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
        );
        let observation = diagnosis_observation(
            1,
            "exercise",
            &[0],
            PracticeConditions::new(
                60.0,
                MetronomeSupport::Off,
                DEFAULT_GOOD_MS,
                100.0,
            ),
            4.0,
            &summary,
        );

        assert_eq!(observation.canonical.missed, 1);
        assert_eq!(observation.canonical.wrong_instrument, 1);
        assert_eq!(observation.canonical.extra, 1);
        assert_eq!(
            observation.note_timing,
            vec![NoteTimingRecord {
                bar: 0,
                offset_micro_beats: 0,
                instrument: Instrument::Snare,
                outcome: NoteTimingOutcome::Missed,
                count: 1,
                authored_order: 0,
            }],
        );
    }

    #[test]
    fn real_scorer_miss_recurrence_keeps_expected_identity_and_ignores_extras() {
        use rudiment_core::learning::{
            NoteTimingOutcome, PracticeConditions, select_repeated_timing_target,
        };
        use rudiment_core::scoring::{ScoringConfig, score_session_with_config};

        let expected = vec![
            rudiment_core::ExpectedHit {
                id: "required-snare".into(),
                tick: 480,
                beat: 1.0,
                notation_beat: 1.0,
                raw_duration_ticks: None,
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                accent: false,
                grace: false,
                hand: rudiment_core::Hand::Unknown,
                channel: 10,
                note: 38,
            },
            rudiment_core::ExpectedHit {
                id: "required-kick".into(),
                tick: 960,
                beat: 2.0,
                notation_beat: 2.0,
                raw_duration_ticks: None,
                notation_duration_beats: 0.25,
                instrument: Instrument::Kick,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                accent: false,
                grace: false,
                hand: rudiment_core::Hand::Unknown,
                channel: 10,
                note: 36,
            },
        ];
        // The first kick conflicts with the required snare, the second matches
        // a required kick, and the last is unmatched. Only the snare miss has
        // the selected expected-note identity.
        let observed = vec![
            rudiment_core::ObservedHit {
                timestamp_ms: 1_000.0,
                instrument: Instrument::Kick,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                source: rudiment_core::InputSource::Midi,
                raw_note: Some(36),
                raw_channel: Some(10),
            },
            rudiment_core::ObservedHit {
                timestamp_ms: 2_000.0,
                instrument: Instrument::Kick,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                source: rudiment_core::InputSource::Midi,
                raw_note: Some(36),
                raw_channel: Some(10),
            },
            rudiment_core::ObservedHit {
                timestamp_ms: 3_000.0,
                instrument: Instrument::Kick,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                source: rudiment_core::InputSource::Midi,
                raw_note: Some(36),
                raw_channel: Some(10),
            },
        ];
        let conditions = PracticeConditions::new(
            60.0,
            MetronomeSupport::Off,
            DEFAULT_GOOD_MS,
            100.0,
        );
        let mut state = rudiment_core::learning::LearningState::new(4);
        let mut final_observation = None;
        for attempt in [40, 41] {
            let summary = score_session_with_config(
                &expected,
                &observed,
                60.0,
                0.0,
                0.0,
                ScoringConfig::default(),
            );
            assert_eq!(summary.missed, 1);
            assert_eq!(summary.matched, 1);
            assert_eq!(summary.wrong_instrument, 1);
            assert_eq!(summary.extras, 1);
            let observation =
                diagnosis_observation(attempt, "exercise", &[0], conditions, 4.0, &summary);
            assert!(observation.note_timing.contains(&NoteTimingRecord {
                bar: 0,
                offset_micro_beats: 1_000_000,
                instrument: Instrument::Snare,
                outcome: NoteTimingOutcome::Missed,
                count: 1,
                authored_order: 0,
            }));
            state.record(&observation, 0);
            final_observation = Some(observation);
        }

        let current = final_observation.expect("two settled observations");
        let target = select_repeated_timing_target(state.attempts(), &current)
            .expect("the confirmed required miss recurs across two passes");
        assert_eq!(target.direction, NoteTimingOutcome::Missed);
        assert_eq!((target.bar, target.beat_label()), (0, "2".into()));
        assert_eq!(target.instrument, Instrument::Snare);
        assert_eq!(target.affected_passes, 2);
        assert_eq!(target.observed_count, 2);
    }

    #[test]
    fn no_input_recovery_pass_does_not_complete_a_single_real_miss_recurrence() {
        use rudiment_core::learning::{
            NoteTimingOutcome, PracticeConditions, select_repeated_timing_target,
        };
        use rudiment_core::scoring::{ScoringConfig, score_session_with_config};

        let expected = [0u64, 1]
            .map(|index| rudiment_core::ExpectedHit {
                id: format!("snare-{index}"),
                tick: index * 480,
                beat: index as f64,
                notation_beat: index as f64,
                raw_duration_ticks: None,
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                accent: false,
                grace: false,
                hand: rudiment_core::Hand::Unknown,
                channel: 10,
                note: 38,
            })
            .to_vec();
        let conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Off, DEFAULT_GOOD_MS, 100.0);

        // The scorer reports every required note as missed, but neither is
        // recurrence evidence when there was no attributable input.
        let silent_summary = score_session_with_config(
            &expected,
            &[],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
        );
        let silent =
            diagnosis_observation(60, "exercise", &[0], conditions, 4.0, &silent_summary);
        assert_eq!(silent.canonical.matched(), 0);
        assert_eq!(
            silent
                .note_timing
                .iter()
                .filter(|record| record.outcome == NoteTimingOutcome::Missed)
                .map(|record| record.count)
                .sum::<u32>(),
            2
        );

        // A later usable pass has one attributable hit and one genuine miss.
        // Its single missed note must not be called a recurrence.
        let observed = [rudiment_core::ObservedHit {
            timestamp_ms: 0.0,
            instrument: Instrument::Snare,
            articulation: rudiment_core::Articulation::Unspecified,
            velocity: 100,
            source: rudiment_core::InputSource::Midi,
            raw_note: Some(38),
            raw_channel: Some(10),
        }];
        let usable_summary = score_session_with_config(
            &expected,
            &observed,
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
        );
        let usable =
            diagnosis_observation(61, "exercise", &[0], conditions, 4.0, &usable_summary);
        assert_eq!(usable.canonical.matched(), 1);
        assert_eq!(usable.canonical.missed, 1);
        assert!(usable.note_timing.iter().any(|record| {
            record.offset_micro_beats == 1_000_000
                && record.outcome == NoteTimingOutcome::Missed
        }));

        let mut state = LearningState::new(8);
        state.record(&silent, 0);
        state.record(&usable, 0);
        assert!(
            select_repeated_timing_target(state.attempts(), &usable).is_none(),
            "no-input recovery cannot supply the second affected pass",
        );
    }

    #[test]
    fn practice_projection_changes_feedback_not_canonical_observation() {
        use rudiment_core::precision::project_judgement;
        use rudiment_core::scoring::{ScoringConfig, score_session_with_config};

        let expected = [0u64, 1].map(|index| rudiment_core::ExpectedHit {
            id: format!("snare-{index}"),
            tick: index * 480,
            beat: index as f64,
            notation_beat: index as f64,
            raw_duration_ticks: None,
            notation_duration_beats: 0.25,
            instrument: Instrument::Snare,
            articulation: rudiment_core::Articulation::Unspecified,
            velocity: 100,
            accent: false,
            grace: false,
            hand: rudiment_core::Hand::Unknown,
            channel: 10,
            note: 38,
        });
        let observed = vec![
            rudiment_core::ObservedHit {
                timestamp_ms: 0.0,
                instrument: Instrument::Snare,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                source: rudiment_core::InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(10),
            },
            rudiment_core::ObservedHit {
                timestamp_ms: 1_090.0,
                instrument: Instrument::Snare,
                articulation: rudiment_core::Articulation::Unspecified,
                velocity: 100,
                source: rudiment_core::InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(10),
            },
        ];
        let summary = score_session_with_config(
            &expected,
            &observed,
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
        );
        let narrow_conditions = PracticeConditions::new(
            60.0,
            MetronomeSupport::Off,
            40.0,
            100.0,
        );
        let wide_conditions = PracticeConditions::new(
            60.0,
            MetronomeSupport::Off,
            95.0,
            100.0,
        );
        let narrow = diagnosis_observation(50, "exercise", &[0], narrow_conditions, 4.0, &summary);
        let wide = diagnosis_observation(51, "exercise", &[0], wide_conditions, 4.0, &summary);

        assert_eq!(summary.results[1].judgement, Judgement::Late);
        assert_eq!(narrow.canonical, wide.canonical);
        assert_eq!(narrow.note_timing, wide.note_timing);
        assert_eq!(narrow.canonical.late, 1);

        let narrow_feedback = project_judgement(
            summary.results[1].judgement,
            summary.results[1].error_ms.unwrap(),
            narrow.conditions.practice_tolerance_ms,
            ScoringConfig::default().match_ms,
        );
        let wide_feedback = project_judgement(
            summary.results[1].judgement,
            summary.results[1].error_ms.unwrap(),
            wide.conditions.practice_tolerance_ms,
            ScoringConfig::default().match_ms,
        );
        assert_eq!(narrow_feedback, Judgement::Late);
        assert_eq!(wide_feedback, Judgement::Good);
        assert_eq!(summary.results[1].judgement, Judgement::Late);
    }

    #[test]
    fn note_timing_carries_expected_identity_from_matched_hits() {
        // Bar 3 beat 3 is timeline beat 10 in a 4/4 selection from bar 0; a
        // second late snare sits later in score order. Everything else on
        // time, plus one confirmed miss attributed to its expected beat.
        let results = vec![
            diagnosis_hit(Some(10.0), Judgement::Late, Some(80.0)),
            diagnosis_hit(Some(13.0), Judgement::Late, Some(75.0)),
            diagnosis_hit(Some(0.0), Judgement::Perfect, Some(3.0)),
            diagnosis_hit(Some(5.0), Judgement::Missed, None),
            // Extra hits carry no expected beat and stay unlocated.
            diagnosis_hit(None, Judgement::Extra, None),
            // Wrong-instrument events never become expected-note evidence,
            // even when the scorer can associate the event with a time.
            diagnosis_hit(Some(7.0), Judgement::WrongInstrument, None),
        ];
        let notes = diagnosis_note_timing(&results, 4.0, &[0, 1, 2, 3]);
        assert_eq!(
            notes,
            vec![
                NoteTimingRecord {
                    bar: 0,
                    offset_micro_beats: 0,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::OnTime,
                    count: 1,
                    authored_order: 2,
                },
                // The confirmed required miss is recorded at its expected
                // location (C05a): a missed beat at timeline 5 maps to source
                // bar 1 beat 2. Authored order remains the expected result
                // index even when test records are enumerated out of order.
                NoteTimingRecord {
                    bar: 1,
                    offset_micro_beats: 1_000_000,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::Missed,
                    count: 1,
                    authored_order: 3,
                },
                NoteTimingRecord {
                    bar: 2,
                    offset_micro_beats: 2_000_000,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::Late,
                    count: 1,
                    authored_order: 0,
                },
                NoteTimingRecord {
                    bar: 3,
                    offset_micro_beats: 1_000_000,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::Late,
                    count: 1,
                    authored_order: 1,
                },
            ]
        );

        let summary = diagnosis_summary_of(results);
        let observation = diagnosis_observation(1, "exercise", &[0, 1, 2, 3],
            PracticeConditions::new(120.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 100.0),
            4.0, &summary);
        assert_eq!(observation.note_timing.len(), 4);
    }

    #[test]
    fn simultaneous_same_voice_notes_keep_distinct_authored_orders() {
        let mut first = diagnosis_hit(Some(10.0), Judgement::Late, Some(80.0));
        first.expected_id = Some("first-snare".into());
        first.midi_note = Some(38);
        let mut second = diagnosis_hit(Some(10.0), Judgement::Late, Some(90.0));
        second.expected_id = Some("second-snare".into());
        second.midi_note = Some(40);

        let notes = diagnosis_note_timing(&[first, second], 4.0, &[0, 1, 2, 3]);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].authored_order, 0);
        assert_eq!(notes[1].authored_order, 1);
        assert!(notes.iter().all(|note| note.bar == 2
            && note.offset_micro_beats == 2_000_000
            && note.outcome == NoteTimingOutcome::Late));
    }

    #[test]
    fn note_timing_keeps_source_numbering_on_a_noncontiguous_selection() {
        // Performed bars 1 and 3: timeline beat 10 (timeline bar 2) is source
        // bar 3, beat 3 — not the second performed bar renumbered as 2.
        let results = vec![diagnosis_hit(Some(10.0), Judgement::Late, Some(80.0))];
        let authored_order = std::collections::BTreeMap::from([("expected".into(), 14)]);
        let notes = crate::coach_observation::note_timing_with_authored_order(
            &results,
            4.0,
            &[1, 3],
            Some(&authored_order),
        );
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].bar, 3);
        assert_eq!(notes[0].beat_label(), "3");
        assert_eq!(notes[0].outcome, NoteTimingOutcome::Late);
        assert_eq!(notes[0].authored_order, 14);
    }

    #[test]
    fn repeated_note_hits_in_one_pass_aggregate_with_a_count() {
        // Two loops over a 2-bar selection: source bar 1 beat 1 is late in
        // both repetitions of the same pass, so one record with count 2.
        let results = vec![
            diagnosis_hit(Some(4.0), Judgement::Late, Some(80.0)),
            diagnosis_hit(Some(12.0), Judgement::Late, Some(80.0)),
        ];
        let notes = diagnosis_note_timing(&results, 4.0, &[1, 3]);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].bar, 1);
        assert_eq!(notes[0].count, 2);
    }
