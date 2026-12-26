    fn adaptive_conditions(bpm: f64, metronome: MetronomeSupport) -> PracticeConditions {
        PracticeConditions::new(bpm, metronome, DEFAULT_GOOD_MS, 200.0)
    }

    #[test]
    fn adaptive_session_recovers_from_missing_input_without_progressing() {
        // Coach C04: an attempt with required notes but no input is not
        // difficulty evidence. It never adds support, lowers tempo, moves
        // precision or claims success; the same conditions repeat with a
        // recovery action until the player can produce a hit.
        let expected = two_note_bar();
        let failed = score_session_with_tempo_map(
            &expected,
            &[],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        let start = session.start();
        assert_eq!(start.phase, AdaptivePhase::Assessment);
        assert_eq!(start.action, AdaptiveAction::Start);
        assert_eq!(
            session.learning.precision_authority(),
            PrecisionAuthority::PolicyOwned,
            "the adaptive session cuts precision over to the learning policy"
        );

        let conditions = adaptive_conditions(60.0, MetronomeSupport::Off);
        let mut tolerance = conditions.practice_tolerance_ms;
        for _ in 0..12 {
            let step = session.observe(
                &AdaptiveAttempt {
                    summary: failed.clone(),
                    performed_bars: vec![0],
                },
                PracticeConditions {
                    practice_tolerance_ms: tolerance,
                    ..conditions
                },
            );
            assert_eq!(
                step.decision.action,
                AdaptiveAction::Repeat,
                "missing input repeats the same run"
            );
            assert_eq!(step.decision.bpm, 60.0, "missing input never changes tempo");
            assert_eq!(
                step.metronome,
                MetronomeRequest::Hold,
                "missing input never adds metronome support"
            );
            assert_eq!(
                step.precision.tolerance_ms, tolerance,
                "missing input never moves the practice window"
            );
            tolerance = step.precision.tolerance_ms;
            let guidance = step.decision.guidance.expect("typed recovery guidance");
            assert_eq!(
                guidance.missing,
                Some(MissingPrerequisite::NoHits),
                "the reason is missing input, not a timing problem"
            );
            assert_eq!(guidance.outcome, GuidanceOutcome::Recover);
            assert_eq!(guidance.action, GuidanceAction::RetryAfterInputCheck);
            assert!(
                guidance.success_text().contains("No progress"),
                "a recovery pass never claims success: {}",
                guidance.success_text()
            );
        }
    }

    #[test]
    fn adaptive_session_first_pass_reports_a_count_through_start() {
        // Coach C04: a real first pass driven through the ordinary start path
        // gets a factual count and a specific check, not a generic "not enough
        // evidence" line.
        let expected = two_note_bar();
        let clean = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        session.start();
        let step = session.observe(
            &AdaptiveAttempt {
                summary: clean,
                performed_bars: vec![0],
            },
            adaptive_conditions(60.0, MetronomeSupport::Off),
        );
        let guidance = step.decision.guidance.expect("typed guidance");
        assert_eq!(guidance.observation_text(), "2 of 2 on time.");
        assert!(guidance.missing.is_none());
        assert_eq!(guidance.action, GuidanceAction::RepeatSame);
        assert!(
            guidance.success_text().contains("Next checkpoint: attempt"),
            "the first pass states when the next decision is due: {}",
            guidance.success_text()
        );
        assert!(
            !guidance.success_text().contains("No progress"),
            "a usable first pass is not a recovery"
        );
    }

    #[test]
    fn adaptive_boundary_renders_the_captured_live_trend_guidance() {
        let expected = two_note_bar();
        let clean = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        session.start();
        let step = session.observe_with_timing(
            &AdaptiveAttempt {
                summary: clean.clone(),
                performed_bars: vec![0],
            },
            adaptive_conditions(60.0, MetronomeSupport::Click),
            crate::coach_trend::CompletedTimingTrend {
                boundary_id: 1,
                snapshot: rudiment_core::timing_trend::TimingTrendSnapshot::default(),
                cue: rudiment_core::timing_cue::TimingCue::Placement,
            },
        );
        let guidance = step.decision.guidance.expect("typed boundary guidance");
        assert_eq!(
            guidance.observation_text(),
            "2 of 2 on time. Overall placement is offset. Match the click."
        );

        let mut voice_session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        voice_session.identify("exercise", "hash", 0);
        voice_session.start();
        let mut snapshot = rudiment_core::timing_trend::TimingTrendSnapshot::default();
        let kick = rudiment_core::timing_trend::TimingVoice::ALL
            .iter()
            .position(|voice| *voice == rudiment_core::timing_trend::TimingVoice::Kick)
            .unwrap();
        let hat = rudiment_core::timing_trend::TimingVoice::ALL
            .iter()
            .position(|voice| *voice == rudiment_core::timing_trend::TimingVoice::HiHat)
            .unwrap();
        snapshot.voice_samples[kick] = 8;
        snapshot.voice_bias_ms[kick] = -24.0;
        snapshot.voice_samples[hat] = 8;
        snapshot.voice_bias_ms[hat] = 1.0;
        let voiced = voice_session.observe_with_timing(
            &AdaptiveAttempt {
                summary: clean,
                performed_bars: vec![0],
            },
            adaptive_conditions(60.0, MetronomeSupport::Off),
            crate::coach_trend::CompletedTimingTrend {
                boundary_id: 2,
                snapshot,
                cue: rudiment_core::timing_cue::TimingCue::Neutral,
            },
        );
        assert!(
            voiced
                .decision
                .guidance
                .expect("voiced boundary guidance")
                .observation_text()
                .contains("The kick is landing early. Place it with the pulse."),
            "the captured kick snapshot must survive through the session boundary"
        );
    }

    #[test]
    fn adaptive_session_applies_difficulty_decision_at_attempt_boundary() {
        // A comparable attempt with attributable late hits is difficulty
        // evidence: the boundary changes at most one dimension, eventually
        // lowering tempo after support and precision have been tried.
        let expected = two_note_bar();
        let difficult = score_session_with_tempo_map(
            &expected,
            &[observed_at(1_080.0), observed_at(2_080.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        session.start();

        let mut bpm = 60.0;
        let mut metronome = MetronomeSupport::Off;
        let mut metronome_added = false;
        let mut tempo_reduced = false;
        for _ in 0..20 {
            let previous_bpm = bpm;
            let previous_metronome = metronome;
            let step = session.observe(
                &AdaptiveAttempt {
                    summary: difficult.clone(),
                    performed_bars: vec![0],
                },
                adaptive_conditions(bpm, metronome),
            );
            bpm = step.decision.bpm;
            if let MetronomeRequest::Set(support) = step.metronome {
                metronome = support;
            }
            let changed = [bpm != previous_bpm, metronome != previous_metronome]
                .into_iter()
                .filter(|changed| *changed)
                .count();
            assert!(
                changed <= 1,
                "a boundary changes at most one difficulty dimension, got {changed}"
            );
            metronome_added |= metronome != previous_metronome;
            tempo_reduced |= bpm < previous_bpm;
        }
        assert!(metronome_added, "sustained difficulty first adds support");
        assert!(
            tempo_reduced,
            "sustained difficulty eventually reduces tempo"
        );
    }

    #[test]
    fn adaptive_session_policy_owns_precision_and_holds_across_tempo_changes() {
        // Clean late hits are attributable timing evidence: after support has
        // been added, the policy may widen the practice-only tolerance. The
        // legacy tracker is not advanced at all.
        let expected = two_note_bar();
        let late = score_session_with_tempo_map(
            &expected,
            &[observed_at(80.0), observed_at(1_080.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let tracker = PrecisionTracker::new();
        let tracker_tolerance = tracker.tolerance_ms();
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        session.start();
        assert_eq!(
            session.learning.precision_authority(),
            PrecisionAuthority::PolicyOwned
        );

        let mut metronome = MetronomeSupport::Off;
        let mut tolerance = tracker_tolerance;
        let mut precision_widened = false;
        for _ in 0..20 {
            let previous_tolerance = tolerance;
            let previous_bpm = 60.0;
            let step = session.observe(
                &AdaptiveAttempt {
                    summary: late.clone(),
                    performed_bars: vec![0],
                },
                PracticeConditions::new(60.0, metronome, previous_tolerance, 200.0),
            );
            if let MetronomeRequest::Set(support) = step.metronome {
                metronome = support;
            }
            tolerance = step.precision.tolerance_ms;
            if tolerance > previous_tolerance + f64::EPSILON {
                precision_widened = true;
                assert_eq!(
                    step.decision.bpm, previous_bpm,
                    "precision and tempo never change at the same boundary"
                );
            }
        }
        assert_eq!(metronome, MetronomeSupport::Click);
        assert!(precision_widened, "the policy adapts the tolerance");
        assert_eq!(
            tracker.tolerance_ms(),
            tracker_tolerance,
            "the demoted tracker never mutates the tolerance"
        );

        // A tempo-change boundary holds the tolerance even when the policy
        // asks for a change.
        let held = session.learning.apply_precision(
            &session.precision,
            PrecisionRequest::SetToleranceMs(20.0),
            tolerance,
            true,
            200.0,
            AttemptQuality::new(2, 2, true),
        );
        assert_eq!(held.tolerance_ms, tolerance);
        assert!(held.policy_request_ignored);
    }

    #[test]
    fn adaptive_session_preserves_noncontiguous_selection() {
        let expected = two_note_bar();
        let clean = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session = AdaptiveSession::new(
            AdaptiveSettings::default(),
            60.0,
            vec![2, 0],
            4,
            vec![2, 0, 2, 0],
            4.0,
        );
        session.identify("exercise", "hash", 0);
        session.start();
        let step = session.observe(
            &AdaptiveAttempt {
                summary: clean,
                performed_bars: vec![0, 2],
            },
            adaptive_conditions(60.0, MetronomeSupport::Off),
        );
        assert_eq!(
            step.decision.bars,
            vec![0, 2],
            "the active noncontiguous selection stays the practice scope"
        );
    }

    #[test]
    fn adaptive_session_count_in_preserves_entry_and_seamless_repeats() {
        let expected = two_note_bar();
        // Attributable late hits are usable difficulty evidence; an attempt
        // with no input would now stay in recovery and never enter bar
        // practice.
        let difficult = score_session_with_tempo_map(
            &expected,
            &[observed_at(1_080.0), observed_at(2_080.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        let start = session.start();
        assert_eq!(
            adaptive_count_in_bars(&start, AdaptivePhase::Inactive, 2),
            2,
            "the initial assessment counts in"
        );
        let mut bpm = 60.0;
        let mut metronome = MetronomeSupport::Off;
        let mut entered_bar_practice = None;
        for _ in 0..8 {
            let previous_phase = session.phase();
            let step = session.observe(
                &AdaptiveAttempt {
                    summary: difficult.clone(),
                    performed_bars: vec![0],
                },
                adaptive_conditions(bpm, metronome),
            );
            if let MetronomeRequest::Set(support) = step.metronome {
                metronome = support;
            }
            bpm = step.decision.bpm;
            if step.decision.phase == AdaptivePhase::BarPractice
                && previous_phase != AdaptivePhase::BarPractice
            {
                entered_bar_practice =
                    Some(adaptive_count_in_bars(&step.decision, previous_phase, 2));
            } else if step.decision.phase == AdaptivePhase::BarPractice
                && entered_bar_practice.is_some()
            {
                assert_eq!(
                    adaptive_count_in_bars(&step.decision, previous_phase, 2),
                    0,
                    "unchanged bar repeats continue seamlessly"
                );
                break;
            }
        }
        assert_eq!(
            entered_bar_practice,
            Some(2),
            "entering bar practice counts in once"
        );
    }

    #[test]
    fn adaptive_placeholder_is_replaced_when_the_decision_changes_support() {
        // A running seamless placeholder already is the decided attempt only
        // when every execution dimension matches: its bars, tempo, scope and
        // the metronome support it launched with.
        let unchanged = PlaceholderChanges::default();
        assert!(placeholder_matches_decision(
            0,
            false,
            unchanged,
            60.0,
            60.0,
            &[0],
            &[0]
        ));
        assert!(
            !placeholder_matches_decision(
                0,
                false,
                PlaceholderChanges {
                    metronome: true,
                    ..unchanged
                },
                60.0,
                60.0,
                &[0],
                &[0]
            ),
            "a metronome-only decision must relaunch so the learner hears the support change"
        );
        assert!(
            !placeholder_matches_decision(
                0,
                false,
                PlaceholderChanges {
                    precision: true,
                    ..unchanged
                },
                60.0,
                60.0,
                &[0],
                &[0]
            ),
            "a precision-only decision replaces the placeholder so feedback uses it"
        );
        assert!(
            !placeholder_matches_decision(0, false, unchanged, 54.0, 60.0, &[0], &[0]),
            "a tempo change replaces the placeholder"
        );
        assert!(
            !placeholder_matches_decision(0, false, unchanged, 60.0, 60.0, &[2], &[0]),
            "a scope change replaces the placeholder"
        );
        assert!(
            !placeholder_matches_decision(1, false, unchanged, 60.0, 60.0, &[0], &[0]),
            "a configured count-in replaces the placeholder"
        );
        assert!(
            !placeholder_matches_decision(0, true, unchanged, 60.0, 60.0, &[0], &[0]),
            "an assessment filler is never the decided attempt"
        );
    }

    #[test]
    fn adaptive_bar_practice_reentry_counts_in_after_leaving() {
        // Issue 230: every genuine entry into bar practice — including the
        // unchanged-tempo floor switch from another full-piece phase after
        // the session already left bar practice — counts in once before the
        // first remedial bar, while unchanged repeats inside bar practice
        // never do. The configured count-in bars stay authoritative when the
        // count-in is turned off.
        let decision = AdaptiveDecision {
            phase: AdaptivePhase::BarPractice,
            action: AdaptiveAction::Repeat,
            bpm: 30.0,
            bars: vec![2],
            explanation: String::new(),
            guidance: None,
            attempt_accuracy: None,
            attempt_bpm: 30.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        // Genuine entries from each full-piece phase count in.
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Assessment, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Reassessment, 2),
            2
        );
        // A repeat inside bar practice continues seamlessly.
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::BarPractice, 2),
            0
        );
        // With the count-in turned off, nothing counts in.
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 0),
            0
        );
    }

    #[test]
    fn adaptive_single_bar_section_entry_counts_in() {
        // Entering a one-bar section from a full-sheet attempt is a scope
        // change (mapped to `AdvanceBar`), not a continuation of guided
        // practice: it must count in once before the first remedial bar. The
        // same action inside bar practice stays a seamless bar handoff.
        let decision = AdaptiveDecision {
            phase: AdaptivePhase::BarPractice,
            action: AdaptiveAction::AdvanceBar,
            bpm: 60.0,
            bars: vec![2],
            explanation: String::new(),
            guidance: None,
            attempt_accuracy: None,
            attempt_bpm: 60.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Assessment, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::BarPractice, 2),
            0
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Assessment, 0),
            0
        );
    }

    /// The entry announcement names the upcoming remedial bars in the
    /// displayed 1-based numbering and carries the policy's reason text, not
    /// an internal phase name.
    #[test]
    fn adaptive_bar_practice_entry_announces_displayed_bars_and_reason() {
        let reason = "Difficult attempts: reducing tempo to 72 BPM after exhausting support and precision options.";
        let status = AdaptiveStatus {
            phase: AdaptivePhase::BarPractice,
            bpm: 72.0,
            bars: vec![2],
            explanation: reason.into(),
            guidance: None,
            attempt_accuracy: Some(65.0),
            attempt_bpm: 80.0,
            improvement_points: Some(4.0),
            baseline_accuracy: None,
        };
        let splash = AdaptiveSplash::bar_practice_entry(&status);
        assert_eq!(splash.heading, format!("Focused bars \u{2014} {reason}"));
        assert_eq!(
            splash.detail,
            "bar 3 \u{00b7} 65% accuracy at 80 BPM (+4 pp)"
        );

        // Several remedial bars read as a displayed 1-based span.
        let status = AdaptiveStatus {
            bars: vec![2, 3, 4],
            ..status
        };
        let splash = AdaptiveSplash::bar_practice_entry(&status);
        assert!(splash.detail.starts_with("bars 3\u{2013}5 \u{00b7} "));

        // Noncontiguous and unsorted selections stay complete and ordered.
        let status = AdaptiveStatus {
            bars: vec![3, 0, 2],
            ..status
        };
        let splash = AdaptiveSplash::bar_practice_entry(&status);
        assert!(splash.detail.starts_with("bars 1, 3\u{2013}4 \u{00b7} "));

        // The ordinary transition announcement uses the same reason text.
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            status.reason()
        );
    }

    /// The transition announcement reports the policy reason, the completed
    /// whole-selection attempt's accuracy at the previous tempo plus the
    /// comparable improvement, and keeps guided bar attempts on their
    /// factual detail so unlike scopes never compare.
    #[test]
    fn adaptive_splash_reports_reason_accuracy_and_improvement() {
        let reason = "Difficult attempts: reducing tempo to 72 BPM after exhausting support and precision options.";
        let status = AdaptiveStatus {
            phase: AdaptivePhase::BarPractice,
            bpm: 72.0,
            bars: vec![0],
            explanation: reason.into(),
            guidance: None,
            attempt_accuracy: Some(65.0),
            attempt_bpm: 80.0,
            improvement_points: Some(4.0),
            baseline_accuracy: None,
        };
        let splash = AdaptiveSplash::from_status(&status);
        assert_eq!(splash.heading, format!("Focused bars \u{2014} {reason}"));
        assert_eq!(splash.detail, "65% accuracy at 80 BPM (+4 pp)");

        // A guided bar attempt has no comparable full-piece accuracy: the
        // announcement keeps no unrelated detail.
        let status = AdaptiveStatus {
            attempt_accuracy: None,
            attempt_bpm: 72.0,
            improvement_points: None,
            explanation: "Practice conditions changed at this boundary.".into(),
            ..status
        };
        let splash = AdaptiveSplash::from_status(&status);
        assert_eq!(
            splash.heading,
            "Focused bars \u{2014} Practice conditions changed at this boundary. \u{00b7} 72 BPM"
        );
        assert_eq!(splash.detail, "");

        // Fractional tempos keep their decimal when the reason has no tempo.
        let status = AdaptiveStatus {
            bpm: 77.5,
            ..status
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            "Focused bars \u{2014} Practice conditions changed at this boundary. \u{00b7} 77.5 BPM"
        );
    }

    /// Every constructible explanation code has a deterministic preview
    /// produced by the real policy, with a non-empty reason that never names
    /// an internal phase, and the preview names stay unique.
    #[test]
    fn coach_preview_covers_every_explanation_code() {
        let mut names = HashSet::new();
        for code in ExplanationCode::ALL {
            assert!(
                names.insert(code.as_str()),
                "duplicate code name for {code:?}"
            );
            let status = coach_preview_status(*code)
                .unwrap_or_else(|| panic!("no preview decision for {code:?}"));
            assert_eq!(
                coach_preview_decision(*code).map(|decision| decision.explanation.code),
                Some(*code),
                "preview decision drifted for {code:?}"
            );
            let reason = status.reason();
            assert!(!reason.is_empty(), "empty reason for {code:?}");
            for name in [
                "Inactive",
                "Assessment",
                "Bar practice",
                "Consolidation",
                "Acceleration",
                "Deceleration",
                "Reassessment",
                "Progress check",
            ] {
                assert!(
                    !reason.contains(name),
                    "phase name {name:?} leaked into {reason:?}"
                );
            }
        }
        assert_eq!(names.len(), ExplanationCode::ALL.len());
    }

    /// Coach announcements carry the policy reason and never an internal
    /// phase name, for every phase.
    #[test]
    fn coach_announcements_never_use_phase_names() {
        let phases = [
            AdaptivePhase::Inactive,
            AdaptivePhase::Assessment,
            AdaptivePhase::BarPractice,
            AdaptivePhase::Consolidation,
            AdaptivePhase::Acceleration,
            AdaptivePhase::Deceleration,
            AdaptivePhase::Reassessment,
            AdaptivePhase::Diagnostic,
        ];
        for phase in phases {
            let status = AdaptiveStatus {
                phase,
                bpm: 90.0,
                bars: vec![0],
                explanation: "The policy's own reason.".into(),
                guidance: None,
                attempt_accuracy: None,
                attempt_bpm: 90.0,
                improvement_points: None,
                baseline_accuracy: None,
            };
            let text = format!(
                "{} {} {}",
                status.reason(),
                AdaptiveSplash::from_status(&status).heading,
                AdaptiveSplash::bar_practice_entry(&status).heading
            );
            for name in [
                "Inactive",
                "Assessment",
                "Bar practice",
                "Consolidation",
                "Acceleration",
                "Deceleration",
                "Reassessment",
                "Progress check",
            ] {
                assert!(
                    !text.contains(name),
                    "phase name {name:?} leaked into {text:?}"
                );
            }
        }
    }

    /// Issue 241: the diagnostic transition announces the progress check at
    /// the original target tempo during the configured count-in, and the
    /// status line keeps the phase available throughout.
    #[test]
    fn adaptive_diagnostic_transition_announces_the_progress_check() {
        let status = AdaptiveStatus {
            phase: AdaptivePhase::Diagnostic,
            bpm: 100.0,
            bars: vec![0, 1, 2, 3],
            explanation: "Let's check your progress at the target tempo: 100 BPM.".into(),
            guidance: None,
            attempt_accuracy: Some(99.0),
            attempt_bpm: 70.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        let splash = AdaptiveSplash::diagnostic_entry(&status);
        assert_eq!(
            splash.heading,
            "Let's check your progress at the target tempo: 100 BPM."
        );
        assert_eq!(
            splash.detail,
            "Target tempo check \u{00b7} 100 BPM \u{00b7} 99% accuracy at 70 BPM"
        );
        // The plain transition announcement uses the same reason text.
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            status.reason()
        );
    }

    /// Issue 241: the diagnostic result announcement shows the original
    /// BPM, the baseline and latest comparable accuracies and the signed
    /// percentage-point change — accurately, without claiming improvement
    /// for an equal or worse result.
    #[test]
    fn adaptive_diagnostic_comparison_reports_both_scores_and_signed_change() {
        let status = AdaptiveStatus {
            phase: AdaptivePhase::Diagnostic,
            bpm: 70.0,
            bars: vec![0, 1, 2, 3],
            explanation: "30% at 100 BPM against a 12% baseline — resuming training at 70 BPM."
                .into(),
            attempt_accuracy: Some(30.0),
            attempt_bpm: 100.0,
            improvement_points: Some(18.0),
            baseline_accuracy: Some(12.0),
            guidance: None,
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            "30% at 100 BPM against a 12% baseline \u{2014} resuming training at 70 BPM."
        );
        assert_eq!(
            AdaptiveSplash::from_status(&status).detail,
            "Baseline 12% \u{2192} 30% at 100 BPM (+18 pp)"
        );
        // An unchanged result states no change instead of claiming progress.
        let status = AdaptiveStatus {
            attempt_accuracy: Some(12.0),
            improvement_points: None,
            explanation: "12% at 100 BPM against a 12% baseline — resuming training at 70 BPM."
                .into(),
            ..status
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).detail,
            "Baseline 12% \u{2192} 12% at 100 BPM"
        );
        // A worse result keeps the factual negative change.
        let status = AdaptiveStatus {
            attempt_accuracy: Some(10.0),
            improvement_points: Some(-2.0),
            explanation: "10% at 100 BPM against a 12% baseline — resuming training at 70 BPM."
                .into(),
            ..status
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).detail,
            "Baseline 12% \u{2192} 10% at 100 BPM (-2 pp)"
        );
    }

    /// Issue 241: the diagnostic attempt is a full-sheet attempt and always
    /// begins with the configured count-in at the original tempo; the
    /// configured count-in bars remain authoritative when turned off.
    #[test]
    fn adaptive_diagnostic_attempt_counts_in_at_the_original_tempo() {
        let decision = AdaptiveDecision {
            phase: AdaptivePhase::Diagnostic,
            action: AdaptiveAction::BeginDiagnostic,
            bpm: 100.0,
            bars: vec![0, 1, 2, 3],
            explanation: "Let's check your progress at the target tempo: 100 BPM.".into(),
            guidance: None,
            attempt_accuracy: Some(99.0),
            attempt_bpm: 70.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 0),
            0
        );
        // The diagnostic result resumes consolidation at the earned tempo
        // with its own count-in.
        let resumed = AdaptiveDecision {
            phase: AdaptivePhase::Consolidation,
            action: AdaptiveAction::BeginConsolidation,
            bpm: 70.0,
            ..decision
        };
        assert_eq!(
            adaptive_count_in_bars(&resumed, AdaptivePhase::Diagnostic, 2),
            2
        );
    }

    /// Coach C04: every preview decision carries the typed guidance the status
    /// renderer shows, and its stated successor conditions agree with the
    /// decision itself instead of being reconstructed from prose.
    #[test]
    fn coach_preview_carries_typed_guidance_for_every_code() {
        for code in ExplanationCode::ALL {
            let decision = coach_preview_decision(*code)
                .unwrap_or_else(|| panic!("no preview decision for {code:?}"));
            let status = coach_preview_status(*code)
                .unwrap_or_else(|| panic!("no preview status for {code:?}"));
            let guidance = status.guidance.as_ref().expect("typed guidance");
            assert_eq!(
                guidance.next.scope, decision.scope,
                "guidance scope drifted for {code:?}"
            );
            assert_eq!(
                status.guidance.as_ref(),
                Some(&decision.guidance),
                "the status must carry the decision's guidance unchanged for {code:?}"
            );
            assert!(
                guidance.next.bpm > 0.0,
                "the successor tempo must be concrete for {code:?}"
            );
            let text = status.guidance_text().expect("rendered guidance");
            assert!(!text.is_empty(), "empty guidance for {code:?}");
            assert!(
                !text.contains("guarantee"),
                "a pass never promises promotion: {text}"
            );
            assert!(
                !status.guidance_success().unwrap_or_default().is_empty(),
                "missing success measure for {code:?}"
            );
        }
    }

    /// Coach C04: the error fallback shows what happened, the single next
    /// action and the actual conditions, through the same typed guidance the
    /// live application renders.
    #[test]
    fn coach_preview_fallback_shows_what_happened_and_the_actual_conditions() {
        let status = crate::coach_preview::coach_preview_fallback()
            .expect("the fallback preview builds from the real session fallback");
        assert_eq!(status.bpm, 60.0);
        let guidance = status.guidance.as_ref().expect("typed fallback guidance");
        assert_eq!(
            guidance.outcome,
            rudiment_core::learning::GuidanceOutcome::Recover
        );
        assert_eq!(guidance.action, GuidanceAction::RetryAfterInputCheck);
        assert!(
            guidance.observation_text().contains("No hits received"),
            "what happened: {}",
            guidance.observation_text()
        );
        assert!(
            guidance.next_text().contains("Check the kit"),
            "the next action: {}",
            guidance.next_text()
        );
        assert!(
            guidance.conditions_text().contains("the full selection"),
            "the actual scope: {}",
            guidance.conditions_text()
        );
        assert!(
            guidance.conditions_text().contains("60 BPM"),
            "the actual tempo: {}",
            guidance.conditions_text()
        );
        assert!(guidance.success_text().contains("No progress"));
        let rendered = status.guidance_success().expect("rendered fallback");
        assert!(rendered.contains("Recovery:"));
        assert!(!rendered.starts_with(' '), "no empty successor line: {rendered:?}");
    }

    /// A finished lesson queues nothing, so the quieter line is the success
    /// measure alone and never a trailing empty successor.
    #[test]
    fn finished_guidance_renders_no_successor_line() {
        let mut observation = rudiment_core::learning::AttemptObservation::new(
            1,
            "exercise",
            vec![0],
            PracticeConditions::new(60.0, MetronomeSupport::Off, 60.0, 100.0),
        );
        observation.canonical = rudiment_core::learning::CanonicalAttemptResult {
            expected: 4,
            perfect: 4,
            ..rudiment_core::learning::CanonicalAttemptResult::default()
        };
        let status = AdaptiveStatus {
            phase: AdaptivePhase::Consolidation,
            bpm: 60.0,
            bars: vec![0],
            explanation: "Competence demonstrated under the current conditions.".into(),
            guidance: Some(DecisionGuidance::from_attempt(
                &LearningState::new(8),
                &observation,
                &rudiment_core::learning::LearningPolicyConfig::default(),
                rudiment_core::learning::PracticeIntent::Complete,
                rudiment_core::learning::PracticeScope::FullSelection,
                rudiment_core::learning::TempoRequest::Hold,
                rudiment_core::learning::MetronomeRequest::Hold,
                rudiment_core::learning::PrecisionRequest::Hold,
            )),
            attempt_accuracy: None,
            attempt_bpm: 60.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        assert_eq!(
            status.guidance_success().as_deref(),
            Some("Lesson complete.")
        );
    }

    #[test]
    fn coach_guidance_reports_counts_and_recovers_from_missing_input() {
        let status = coach_preview_status(ExplanationCode::EvidenceInsufficient).unwrap();
        assert_eq!(
            status.guidance_text().as_deref(),
            Some("4 of 4 on time. Try the same run.")
        );

        let conditions = PracticeConditions::new(60.0, MetronomeSupport::Off, 60.0, 100.0);
        let observation =
            rudiment_core::learning::AttemptObservation::new(1, "empty", vec![0], conditions);
        let guidance = DecisionGuidance::from_attempt(
            &LearningState::new(8),
            &observation,
            &rudiment_core::learning::LearningPolicyConfig::default(),
            rudiment_core::learning::PracticeIntent::Repeat,
            rudiment_core::learning::PracticeScope::FullSelection,
            rudiment_core::learning::TempoRequest::Hold,
            rudiment_core::learning::MetronomeRequest::Hold,
            rudiment_core::learning::PrecisionRequest::Hold,
        );
        assert_eq!(guidance.counts.expected, 0);
        assert!(guidance.observation_text().contains("No required notes"));
        assert!(guidance.next_text().contains("Choose a bar with notes"));
        assert_eq!(
            guidance.outcome,
            rudiment_core::learning::GuidanceOutcome::Recover
        );
    }
