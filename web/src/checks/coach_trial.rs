    #[test]
    fn trial_boundary_keeps_or_replaces_the_seamless_placeholder() {
        use TrialBoundaryAction::*;
        // No placeholder: launch the decided pass immediately.
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Focus), false, false, None),
            Launch
        );
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Reassess), false, false, None),
            Launch
        );
        // The placeholder already performs the decided stage: keep it.
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Focus),
                false,
                true,
                Some(TrialStage::Focus)
            ),
            KeepPlaceholder
        );
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Reassess),
                false,
                true,
                Some(TrialStage::Reassess)
            ),
            KeepPlaceholder
        );
        // Competence changed the stage while a focused placeholder runs: defer
        // the reassessment launch to that placeholder's own boundary.
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Reassess),
                false,
                true,
                Some(TrialStage::Focus)
            ),
            DeferLaunch
        );
        // The trial is finished: no further pass is launched.
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Finished),
                false,
                true,
                Some(TrialStage::Focus)
            ),
            Stop
        );
        assert_eq!(trial_boundary_action(None, false, false, None), Stop);
    }

    #[test]
    fn recovery_offer_stops_the_trial_instead_of_continuing() {
        use TrialBoundaryAction::*;
        // #364: at the floor the learner must choose; never launch another
        // pass, whether or not a seamless placeholder is running.
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Focus), true, false, None),
            Stop
        );
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Focus), true, true, Some(TrialStage::Focus)),
            Stop
        );
        assert!(!trial_continues_after_attempt(
            Some(TrialStage::Focus),
            true,
            true
        ));
        // Without a recovery offer a comparable focused attempt continues,
        // and an incomparable one does not.
        assert!(trial_continues_after_attempt(
            Some(TrialStage::Focus),
            false,
            true
        ));
        assert!(trial_continues_after_attempt(
            Some(TrialStage::Reassess),
            false,
            true
        ));
        assert!(!trial_continues_after_attempt(
            Some(TrialStage::Focus),
            false,
            false
        ));
        assert!(!trial_continues_after_attempt(
            Some(TrialStage::Finished),
            false,
            true
        ));
    }

    #[test]
    fn cancelling_a_focused_trial_restores_the_original_tempo() {
        // #364: a trial may start below the target. Cancelling it from
        // adaptive start/toggle must restore the original tempo, not leave the
        // slowed practice tempo for the adaptive session to adopt.
        let selected_bars = RwSignal::new(vec![2, 3]);
        let loops = RwSignal::new(1u8);
        let repeat = RwSignal::new(false);
        let tolerance = RwSignal::new(40.0);
        let bpm = RwSignal::new(45.0);
        let metronome = RwSignal::new(false);
        let subdivision = RwSignal::new(1u8);
        restore_trial_settings(
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 2,
                repeat_until_good: true,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Click,
                subdivision: 1,
            },
            selected_bars,
            loops,
            repeat,
            tolerance,
            bpm,
            metronome,
            subdivision,
        );
        assert_eq!(bpm.get_untracked(), 60.0);
        assert!(metronome.get_untracked());
        assert_eq!(selected_bars.get_untracked(), vec![0, 1, 2, 3]);
        assert_eq!(loops.get_untracked(), 2);
        assert!(repeat.get_untracked());
        assert_eq!(tolerance.get_untracked(), 60.0);
    }

    #[test]
    fn cancelling_a_focused_trial_restores_the_exact_subdivision() {
        // The support level only distinguishes "some subdivision" from a
        // click. Leaving the trial must put back the learner's exact
        // subdivision (here sixteenth notes), not collapse it to eighths.
        let selected_bars = RwSignal::new(vec![2, 3]);
        let loops = RwSignal::new(1u8);
        let repeat = RwSignal::new(false);
        let tolerance = RwSignal::new(40.0);
        let bpm = RwSignal::new(45.0);
        let metronome = RwSignal::new(true);
        let subdivision = RwSignal::new(2u8);
        restore_trial_settings(
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 2,
                repeat_until_good: true,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Subdivision,
                subdivision: 4,
            },
            selected_bars,
            loops,
            repeat,
            tolerance,
            bpm,
            metronome,
            subdivision,
        );
        assert!(metronome.get_untracked());
        assert_eq!(subdivision.get_untracked(), 4);
    }

    #[test]
    fn full_reset_discards_the_focused_trial_without_restoring_its_context() {
        // #393: confirming a full reset while a focused trial runs must not
        // leave the trial alive to restore its pre-trial tempo, selection and
        // loops on Exit or at the next boundary.
        let conditions = PracticeConditions::new(45.0, MetronomeSupport::Off, 30.0, 80.0);
        let session = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(1, 2),
            conditions,
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 2,
                repeat_until_good: true,
                tolerance_ms: 55.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Subdivision,
                subdivision: 4,
            },
            Some(75.0),
        )
        .unwrap();
        let trial_session = Rc::new(RefCell::new(Some(session)));
        let trial_pending = Rc::new(RefCell::new(Some(ExecutionStart::resolve(
            CountIn::Off,
            false,
        ))));
        let trial_placeholder_stage = Rc::new(Cell::new(Some(TrialStage::Focus)));
        let trial_prompt = RwSignal::new(Some(TrialPrompt::Practising {
            range: BarRange::new(1, 2),
            clean_streak: 1,
            required: 3,
            note: "focused".into(),
        }));
        let trial_precision_hold = RwSignal::new(Some(30.0));
        let precision_tolerance = RwSignal::new(30.0);
        let precision_tracker = Rc::new(RefCell::new(PrecisionTracker::new()));
        let tracker_tolerance = precision_tracker.borrow().tolerance_ms();
        let metronome = RwSignal::new(false);
        let subdivision = RwSignal::new(1u8);

        discard_trial_for_exercise_reset(
            &trial_session,
            &trial_pending,
            &trial_placeholder_stage,
            trial_prompt,
            trial_precision_hold,
            precision_tolerance,
            &precision_tracker,
            metronome,
            subdivision,
        );

        assert!(trial_session.borrow().is_none());
        assert!(trial_pending.borrow().is_none());
        assert_eq!(trial_placeholder_stage.get(), None);
        assert!(trial_prompt.get_untracked().is_none());
        assert!(trial_precision_hold.get_untracked().is_none());
        // The trial's frozen tolerance is released to the autonomous tracker,
        // not to the pre-trial value it would have restored on a normal exit.
        assert_eq!(precision_tolerance.get_untracked(), tracker_tolerance);
        // Exact support the trial interrupted comes back.
        assert!(metronome.get_untracked());
        assert_eq!(subdivision.get_untracked(), 4);
    }

    #[test]
    fn trial_hold_wins_over_autonomous_precision_requests() {
        // While held, an autonomous request (the adaptive tracker) can never
        // change the practice tolerance; only the safety cap can lower it.
        assert_eq!(
            resolve_practice_tolerance(Some(60.0), Some(20.0), 100.0),
            Some(60.0)
        );
        assert_eq!(
            resolve_practice_tolerance(Some(60.0), Some(90.0), 100.0),
            Some(60.0)
        );
        assert_eq!(
            resolve_practice_tolerance(Some(60.0), None, 40.0),
            Some(40.0)
        );
        // Without a hold the caller keeps its own autonomous value.
        assert_eq!(resolve_practice_tolerance(None, Some(20.0), 100.0), None);
    }

    #[test]
    fn focused_trial_uses_production_observations_and_restores_context() {
        let conditions = PracticeConditions::new(60.0, MetronomeSupport::Click, 60.0, 80.0);
        let selection = vec![0, 1, 2, 3];
        let mut state = LearningState::new(8);
        let baseline_summary = diagnosis_summary(true);
        state.record(
            &diagnosis_observation(
                1,
                "exercise",
                &selection,
                conditions,
                4.0,
                &baseline_summary,
            ),
            0,
        );
        let baseline = baseline_accuracy_pct(&state, &selection);
        assert_eq!(baseline, Some(75.0));

        let mut trial = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(1, 2),
            conditions,
            TrialRestoration {
                selection: selection.clone(),
                loops: 2,
                repeat_until_good: false,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Click,
                subdivision: 1,
            },
            baseline,
        )
        .unwrap();
        let mut competent = None;
        for attempt in 2..=5u64 {
            let event = trial.observe(&diagnosis_observation(
                attempt,
                "exercise",
                &[1, 2],
                conditions,
                4.0,
                &diagnosis_summary(false),
            ));
            if let TrialEvent::Competent { restoration, .. } = event {
                competent = Some(restoration);
            }
        }
        assert_eq!(
            competent
                .expect("three clean repetitions demonstrate competence")
                .selection,
            selection
        );
        assert_eq!(trial.stage(), rudiment_core::learning::TrialStage::Reassess);

        let event = trial.observe(&diagnosis_observation(
            6,
            "exercise",
            &selection,
            conditions,
            4.0,
            &diagnosis_summary(false),
        ));
        let TrialEvent::Reassessed(reassessment) = event else {
            panic!("expected a reassessment, got {event:?}");
        };
        assert_eq!(reassessment.verdict, ReassessmentVerdict::Improved);
        assert_eq!(trial.stage(), rudiment_core::learning::TrialStage::Finished);
    }
