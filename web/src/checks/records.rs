// Session-record, progress and settings checks, included inside the crate's
// test module so shared fixtures and imports from `main.rs` stay in scope.

    /// Issue 380: the compact stored record keeps every history view's values
    /// while dropping the per-hit detail that dominated its size. The numbers
    /// are measured from serialisation (the same encoding IndexedDB writes),
    /// not estimated from field counts.
    #[test]
    fn compact_history_record_materially_shrinks_size_and_preserves_views() {
        let base = session_record("size", "size-hash", SCORING_VERSION, 92.5);
        let mut full = base.clone();
        let template = full.summary.results.clone();
        full.summary.results = (0..200)
            .map(|index| {
                let mut result = template[index % template.len()].clone();
                result.expected_id = Some(format!("note-{index}"));
                result.expected_beat = Some(index as f64 / 2.0);
                result.expected_timestamp_ms = Some(index as f64 * 500.0);
                result.observed_ms = Some(1_000.0 + index as f64 * 10.0);
                result.actual_timestamp_ms = Some(1_010.0 + index as f64 * 10.0);
                result.error_ms = Some(index as f64 % 7.0 - 3.0);
                result.midi_note = Some(38);
                result
            })
            .collect();
        full.observed = (0..200)
            .map(|index| ObservedHit {
                timestamp_ms: 1_000.0 + index as f64 * 10.0,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                source: InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(9),
            })
            .collect();
        full.aggregates = None;

        let full_bytes = serde_json::to_vec(&full).unwrap().len();
        let aggregates = SessionAggregates::from_summary(&full.summary);
        let stored = SessionRecord {
            observed: vec![],
            summary: SessionSummary {
                results: vec![],
                ..full.summary.clone()
            },
            aggregates: Some(aggregates),
            ..full.clone()
        };
        let stored_bytes = serde_json::to_vec(&stored).unwrap().len();
        println!(
            "issue 380: full record {full_bytes} B, stored record {stored_bytes} B, 1,000 stored sessions {} B",
            stored_bytes * 1_000
        );
        assert!(
            stored_bytes * 4 < full_bytes,
            "stored record {stored_bytes} B should be far below {full_bytes} B"
        );

        // Every history view reads these; they must be identical to the live
        // record that still carries its detail.
        assert_eq!(stored.timing_counts(), timing_hit_counts(&full.summary));
        assert_eq!(stored.stars(), performance_rating(&full.summary).stars);
        assert_eq!(stored.mastery(), is_white_mastery(&full.summary));

        // A legacy record loaded from IndexedDB keeps the same view values
        // while its inline detail is dropped from memory only.
        let loaded = full.clone().into_compact();
        assert!(loaded.observed.is_empty());
        assert!(loaded.summary.results.is_empty());
        assert_eq!(loaded.timing_counts(), timing_hit_counts(&full.summary));
        assert_eq!(loaded.stars(), performance_rating(&full.summary).stars);
        assert_eq!(loaded.mastery(), is_white_mastery(&full.summary));

        // Startup materialises only compact records: 1,000 stored sessions.
        let thousand = stored_bytes * 1_000;
        assert!(
            thousand < 4 * 1024 * 1024,
            "1,000 compact sessions are {thousand} B, expected under 4 MiB"
        );
        assert!(
            full_bytes * 1_000 > thousand * 8,
            "splitting should reduce a thousand-session load by at least 8x"
        );
    }
    /// A scored record that is never a white mastery performance (issue 279
    /// keeps the gold/mastery distinction independent of the star count): one
    /// expected note lands outside the good window, so the run is judged
    /// early/late instead of clean.
    fn gold_record(id: &str, hash: &str, score: f64) -> SessionRecord {
        let mut record = session_record(id, hash, SCORING_VERSION, score);
        let mut summary = score_session_with_tempo_map(
            &two_note_bar(),
            &[observed_at(0.0), observed_at(1_061.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        summary.score = Some(score);
        record.summary = summary;
        assert!(!is_white_mastery(&record.summary));
        record
    }

    #[test]
    fn best_achievement_keeps_the_historical_star_peak_over_weaker_attempts() {
        // Issue 279: a three-star history followed by a weaker two-star
        // session keeps three best-achievement stars while the personal-best
        // score stays the earlier, higher result.
        let peak = gold_record("peak", "same-file", 96.0);
        let weaker = gold_record("weaker", "same-file", 80.0);
        let best = best_achievement(&weaker, &[peak.clone(), weaker.clone()]);
        assert_eq!(best.stars, 3);
        assert!(!best.mastery);
        assert_eq!(best.score, Some(96.0));
        // The session's own result is untouched by the best selection.
        assert_eq!(performance_rating(&weaker.summary).stars, 2);
        assert_eq!(weaker.summary.score, Some(80.0));
    }

    #[test]
    fn best_achievement_tracks_a_new_eligible_personal_best() {
        let earlier = gold_record("earlier", "same-file", 80.0);
        let stronger = gold_record("stronger", "same-file", 96.0);
        let best = best_achievement(&stronger, &[earlier.clone(), stronger.clone()]);
        assert_eq!(best.stars, 3);
        assert_eq!(best.score, Some(96.0));
        // A better score that stays at the same star level still updates.
        let improved = gold_record("improved", "same-file", 98.0);
        let best = best_achievement(&improved, &[stronger.clone(), improved.clone()]);
        assert_eq!(best.score, Some(98.0));
        assert_eq!(best.stars, 3);
    }

    #[test]
    fn best_achievement_without_history_shows_the_unearned_state() {
        let current = gold_record("current", "same-file", 80.0);
        let best = best_achievement(&current, &[]);
        assert_eq!(
            best,
            BestAchievement {
                stars: 0,
                mastery: false,
                score: None,
            }
        );
        // A single weak session earns exactly what it scored — no fabricated
        // stars — and the just-completed attempt counts without a reload.
        let best = best_achievement(&current, std::slice::from_ref(&current));
        assert_eq!(best.stars, 2);
        assert_eq!(best.score, Some(80.0));
    }

    #[test]
    fn best_achievement_is_isolated_per_exercise_and_ineligible_modes() {
        let peak = gold_record("peak", "same-file", 96.0);
        // Another exercise never leaks into this one, and the legacy
        // paradiddle hash alias keeps counting as the canonical identity.
        let other = gold_record("other", "other-file", 96.0);
        let alias = gold_record("alias", LEGACY_PARADIDDLE_HASH, 97.0);
        let current = gold_record("current", CANONICAL_PARADIDDLE_HASH, 70.0);
        let best = best_achievement(&current, &[peak, other, alias, current.clone()]);
        assert_eq!(best.stars, 3);
        assert_eq!(best.score, Some(97.0));
        // Stale scoring versions and unscored sessions earn no persistent
        // stars, exactly like the authoritative pathway selector.
        let stale = session_record("stale", "same-file", "v2", 99.0);
        let unscored = {
            let mut record = gold_record("unscored", "same-file", 96.0);
            record.summary.score = None;
            record
        };
        let weak = gold_record("weak", "same-file", 80.0);
        let best = best_achievement(&weak, &[stale, unscored, weak.clone()]);
        assert_eq!(best.stars, 2);
        assert_eq!(best.score, Some(80.0));
    }

    #[test]
    fn best_achievement_preserves_the_white_mastery_distinction() {
        // A white mastery session followed by weaker attempts keeps the
        // mastery display; a clean mastery at the best star level shows
        // white stars even when another session matched the level in gold.
        let mastery = session_record("mastery", "same-file", SCORING_VERSION, 100.0);
        assert!(is_white_mastery(&mastery.summary));
        let weaker = gold_record("weaker", "same-file", 80.0);
        let best = best_achievement(&weaker, &[mastery.clone(), weaker.clone()]);
        assert_eq!(best.stars, 3);
        assert!(best.mastery);
        let gold_peak = gold_record("peak", "same-file", 96.0);
        let best = best_achievement(
            &weaker,
            &[gold_peak.clone(), mastery.clone(), weaker.clone()],
        );
        assert!(best.mastery);
        // Gold-only peaks never masquerade as mastery.
        let best = best_achievement(&weaker, &[gold_peak, weaker.clone()]);
        assert!(!best.mastery);
    }

    #[test]
    fn best_achievement_and_high_score_compare_at_the_same_tempo() {
        // Saved runs at another tempo are still retained in history, but they
        // are not comparable achievements for this result view.
        let mut current = gold_record("current", "same-file", 80.0);
        current.bpm = 120.0;
        let mut faster = gold_record("faster", "same-file", 99.0);
        faster.bpm = 60.0;
        let mut lower_same_tempo = gold_record("lower-same-tempo", "same-file", 70.0);
        lower_same_tempo.bpm = 120.0;
        let mut higher_same_tempo = gold_record("higher-same-tempo", "same-file", 90.0);
        higher_same_tempo.bpm = 120.0;
        let best = best_achievement(
            &current,
            &[
                faster.clone(),
                higher_same_tempo.clone(),
                lower_same_tempo.clone(),
                current.clone(),
            ],
        );
        assert_eq!(best.score, Some(90.0));
        // A faster-tempo 99 never suppresses this tempo's high score...
        assert!(is_new_high_score(
            &current,
            &[faster, lower_same_tempo, current.clone()]
        ));
        // ...while a higher same-tempo result does.
        assert!(!is_new_high_score(
            &current,
            &[higher_same_tempo, current.clone()]
        ));
    }

    #[test]
    fn timing_diagnostics_label_signed_error_and_consistency() {
        let mut summary = session_record("timing", "same-file", SCORING_VERSION, 80.0).summary;
        summary.signed_mean_error_ms = Some(-12.4);
        summary.timing_consistency_ms = Some(8.2);
        let diagnostic = timing_diagnostic(&summary).expect("matched timing exists");
        assert_eq!(diagnostic.average_label(), "12 ms early on average");
        assert_eq!(
            diagnostic.consistency_label().as_deref(),
            Some("±8 ms spread")
        );

        summary.signed_mean_error_ms = Some(4.6);
        assert_eq!(
            timing_diagnostic(&summary).unwrap().average_label(),
            "5 ms late on average"
        );

        summary.signed_mean_error_ms = Some(0.2);
        assert_eq!(
            timing_diagnostic(&summary).unwrap().average_label(),
            "on time on average"
        );

        summary.signed_mean_error_ms = Some(3.0);
        summary.timing_consistency_ms = None;
        let diagnostic = timing_diagnostic(&summary).unwrap();
        assert_eq!(diagnostic.average_label(), "3 ms late on average");
        assert_eq!(diagnostic.consistency_label(), None);

        summary.signed_mean_error_ms = None;
        assert_eq!(timing_diagnostic(&summary), None);
    }

    #[test]
    fn older_history_without_consistency_still_compares_and_labels() {
        // `timing_consistency_ms` was added after the original saved schema:
        // older records deserialize with `None` and must keep counting toward
        // best achievement without inventing a consistency measurement.
        let current = gold_record("current", "same-file", 80.0);
        let legacy = gold_record("legacy", "same-file", 96.0);
        let mut value = serde_json::to_value(&legacy).unwrap();
        value["summary"]
            .as_object_mut()
            .unwrap()
            .remove("timing_consistency_ms");
        let restored: SessionRecord = serde_json::from_value(value).unwrap();
        assert_eq!(restored.summary.timing_consistency_ms, None);
        let diagnostic = timing_diagnostic(&restored.summary).expect("signed error is present");
        assert_eq!(diagnostic.consistency_label(), None);
        let best = best_achievement(&current, &[restored, current.clone()]);
        assert_eq!(best.score, Some(96.0));
        assert_eq!(best.stars, 3);
    }

    #[test]
    fn white_mastery_requires_a_clean_perfect_or_good_run() {
        let expected = two_note_bar();
        let clean = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_025.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert!(is_white_mastery(&clean));

        let early = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_061.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert!(!is_white_mastery(&early));

        let extra = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0), observed_at(1_500.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert!(!is_white_mastery(&extra));
    }

    #[test]
    fn progress_includes_all_prior_scores_for_the_same_exercise() {
        let mut history = (0..12)
            .map(|index| {
                let mut session = session_record(
                    &format!("session-{index:02}"),
                    "same-file",
                    SCORING_VERSION,
                    index as f64,
                );
                session.ended_at = format!("2026-11-11T18:{index:02}:00Z");
                session
            })
            .collect::<Vec<_>>();
        let current = history.last().unwrap().clone();
        let mut other_tempo = session_record("other-tempo", "same-file", SCORING_VERSION, 99.0);
        other_tempo.bpm = 120.0;
        other_tempo.ended_at = "2026-11-11T18:05:30Z".into();
        history.push(other_tempo);
        let progress = progress_sessions(&current, &history);
        assert_eq!(progress.len(), 13);
        assert_eq!(progress[6], ("other-tempo".into(), 99.0));
        assert_eq!(progress.last().unwrap().0, current.id);

        let lone = session_record("lone", "new-file", SCORING_VERSION, 78.0);
        assert_eq!(progress_sessions(&lone, &[]), vec![("lone".into(), 78.0)]);
        assert_eq!(progress_chart_points(&[78.0]).len(), 1);
        assert_eq!(progress_chart_points(&[60.0, 80.0]).len(), 2);

        // The warm-up is transient for ordinary history: its chart never
        // consumes exercise sessions, even though it has its own separate
        // persisted history below.
        let warm_up = session_record("warm-up-run", "warm-up-file", SCORING_VERSION, 64.0);
        assert_eq!(
            progress_entries(&warm_up, &history),
            progress_sessions(&warm_up, &history)
        );
        let mut unscored = warm_up;
        unscored.summary.score = None;
        assert_eq!(progress_entries(&unscored, &[]), vec![]);
        assert_eq!(
            progress_sessions(&history[2], &history)
                .iter()
                .map(|(_, score)| *score)
                .collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0]
        );
        let mut unrelated = session_record("unrelated", "different-file", SCORING_VERSION, 100.0);
        unrelated.exercise_title = current.exercise_title.clone();
        assert!(!same_exercise(&current, &unrelated));
        let mut legacy = current.clone();
        legacy.exercise_hash.clear();
        assert!(same_exercise(&current, &legacy));
    }

    fn warm_up_record(
        id: &str,
        ended_at: &str,
        score: f64,
        bpm: f64,
        exercise_ids: &[&str],
    ) -> WarmUpSessionRecord {
        WarmUpSessionRecord {
            id: id.into(),
            ended_at: ended_at.into(),
            score,
            bpm,
            difficulty: "Beginner".into(),
            exercise_ids: exercise_ids.iter().map(|id| (*id).into()).collect(),
        }
    }

    #[test]
    fn warm_up_history_charts_completed_sessions_and_only_compares_like_for_like() {
        let first = warm_up_record("warm-up-1", "2026-12-13T12:00:00Z", 55.0, 72.0, &["a", "b"]);
        let second = warm_up_record("warm-up-2", "2026-12-13T12:05:00Z", 70.0, 72.0, &["a", "b"]);
        let mut current = session_record("warm-up-2", "warm-up-file", SCORING_VERSION, 70.0);
        current.ended_at = second.ended_at.clone();
        // The current completed run is already persisted: it appears once in
        // chronological order and never duplicates a stored record.
        let entries = warm_up_progress_entries(&current, &[second.clone(), first.clone()]);
        assert_eq!(
            entries,
            vec![("warm-up-1".into(), 55.0), ("warm-up-2".into(), 70.0)]
        );
        assert_eq!(
            warm_up_comparison(&second, &[second.clone(), first.clone()]),
            "+15 points from the previous warm-up."
        );
        assert!(
            warm_up_comparison(&first, std::slice::from_ref(&first)).contains("First recorded")
        );
        // A different tempo or exercise mix is named instead of implying that
        // the raw score change measures improvement.
        let faster = warm_up_record("warm-up-3", "2026-12-13T12:10:00Z", 80.0, 90.0, &["a", "b"]);
        let comparison =
            warm_up_comparison(&faster, &[first.clone(), second.clone(), faster.clone()]);
        assert!(comparison.contains("Not directly comparable"));
        assert!(comparison.contains("tempo"));
        let remixed = warm_up_record("warm-up-4", "2026-12-13T12:15:00Z", 60.0, 72.0, &["c", "d"]);
        let comparison =
            warm_up_comparison(&remixed, &[first.clone(), second.clone(), remixed.clone()]);
        assert!(comparison.contains("exercise mix changed"));
        // Unscored runs have no chart point at all.
        let mut unscored = current;
        unscored.summary.score = None;
        assert!(warm_up_progress_entries(&unscored, &[first, second]).is_empty());
    }
    #[test]
    fn practice_time_formats_accumulated_minutes_and_hours() {
        assert_eq!(format_practice_time(0.0), "0 minutes");
        assert_eq!(format_practice_time(60_000.0), "1 minute");
        assert_eq!(format_practice_time(12.0 * 60_000.0), "12 minutes");
        assert_eq!(format_practice_time(85.0 * 60_000.0), "1 hour 25 minutes");
        assert_eq!(
            format_practice_time(850.0 * 60_000.0),
            "14 hours 10 minutes"
        );
    }
    #[test]
    fn active_pathway_round_trips_through_the_settings_store() {
        // Issue 180: the active pathway context persists through the existing
        // camelCase settings store alongside the retained path selection, so it
        // survives ordinary navigation and a reload without a second store.
        let saved = Settings {
            active_pathway: Some("pas-40".into()),
            ..Settings::default()
        };
        let value = serde_json::to_value(&saved).unwrap();
        assert_eq!(value["activePathway"], "pas-40");
        let restored: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(restored.active_pathway.as_deref(), Some("pas-40"));

        // Older stores without the field restore to no active pathway, and
        // exiting writes the cleared value back the same way.
        let cleared: Settings = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(cleared.active_pathway, None);
        let cleared_value = serde_json::to_value(&Settings {
            active_pathway: None,
            ..Settings::default()
        })
        .unwrap();
        assert_eq!(cleared_value["activePathway"], serde_json::Value::Null);
    }

    #[test]
    fn malformed_settings_field_preserves_valid_neighbours() {
        // F-01/F-02: a stored 111 BPM with a malformed precision payload used
        // to fail the whole record parse, reload as 60 BPM and then be
        // overwritten by autosave. Field-by-field recovery keeps the tempo and
        // rejects only the unreadable field.
        let value = serde_json::json!({
            "bpm": 111,
            "precision": {"schema_version": "not-a-number"},
            "snareReferenceMode": "notes"
        });
        let recovered = recover_settings(&value).expect("object record");
        assert_eq!(recovered.settings.bpm, Some(111.0));
        assert_eq!(
            recovered.settings.snare_reference_mode.as_deref(),
            Some("notes")
        );
        assert_eq!(recovered.rejected, vec!["precision"]);
        assert_eq!(recovered.recovered, 2);
    }

    #[test]
    fn legacy_adaptive_settings_keep_loading_with_defaults() {
        // Settings saved by the previous algorithm may contain only some of
        // the fields (or none at all). Every missing field keeps its default
        // and an unknown legacy key is ignored, so old records still load.
        let partial: AdaptiveSettings = serde_json::from_value(serde_json::json!({
            "minBpm": 40.0,
            "legacyAdaptiveEnabled": true
        }))
        .expect("legacy adaptive settings");
        assert_eq!(partial.min_bpm, 40.0);
        assert_eq!(partial.max_bpm, AdaptiveSettings::default().max_bpm);
        assert_eq!(
            partial.tempo_increase_bpm,
            AdaptiveSettings::default().tempo_increase_bpm
        );
        assert_eq!(
            partial.failures_before_slowdown,
            AdaptiveSettings::default().failures_before_slowdown
        );
        assert_eq!(
            partial.slowdown_bpm,
            AdaptiveSettings::default().slowdown_bpm
        );

        let empty: AdaptiveSettings =
            serde_json::from_value(serde_json::json!({})).expect("empty adaptive settings");
        assert_eq!(empty, AdaptiveSettings::default());
        let round_trip = serde_json::to_value(empty).expect("adaptive settings serialize");
        assert_eq!(round_trip["minBpm"], 30.0);
    }

    #[test]
    fn non_object_settings_record_is_not_recovered() {
        // Preserve the original record: the caller must not enable autosave.
        assert!(recover_settings(&serde_json::json!("broken")).is_none());
        assert!(recover_settings(&serde_json::json!(42)).is_none());
    }

    #[test]
    fn wholly_malformed_settings_record_recovers_nothing() {
        let value = serde_json::json!({"bpm": "fast", "precision": 7});
        let recovered = recover_settings(&value).expect("object record");
        assert_eq!(recovered.recovered, 0);
        assert_eq!(recovered.settings.bpm, None);
        assert_eq!(recovered.rejected, vec!["bpm", "precision"]);
    }
