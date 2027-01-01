use crate::settings::recover_settings;

    #[test]
    fn coach_observation_and_timing_cue_are_independent_persisted_settings() {
        // Absent means on for both settings; an explicit off survives reload.
        let fresh = recover_settings(&serde_json::json!({})).unwrap().settings;
        assert_eq!(fresh.coach_observation, None);
        assert_eq!(fresh.timing_cue, None);

        // A legacy adaptive session toggle migrates to observation on without
        // creating a session mode or touching saved tempo/click preferences.
        let legacy = recover_settings(&serde_json::json!({
            "adaptiveEnabled": true,
            "bpm": 111,
            "metronome": false
        }))
        .unwrap();
        assert!(legacy.rejected.is_empty());
        assert_eq!(legacy.settings.coach_observation, None);
        assert_eq!(legacy.settings.bpm, Some(111.0));
        assert_eq!(legacy.settings.metronome, Some(false));

        let explicit = recover_settings(&serde_json::json!({
            "coachObservation": false,
            "timingCue": false
        }))
        .unwrap()
        .settings;
        assert_eq!(explicit.coach_observation, Some(false));
        assert_eq!(explicit.timing_cue, Some(false));
    }

    #[test]
    fn legacy_default_foundations_path_is_not_an_explicit_choice() {
        let legacy_default = recover_settings(&serde_json::json!({
            "learningPath": "foundations"
        }))
        .unwrap()
        .settings;
        assert!(!legacy_default.has_explicit_learning_path());

        let legacy_active_path = recover_settings(&serde_json::json!({
            "learningPath": "foundations",
            "activePathway": "foundations"
        }))
        .unwrap()
        .settings;
        assert!(legacy_active_path.has_explicit_learning_path());

        let legacy_nondefault_path = recover_settings(&serde_json::json!({
            "learningPath": "pas-40"
        }))
        .unwrap()
        .settings;
        assert!(legacy_nondefault_path.has_explicit_learning_path());

        let current_explicit_choice = recover_settings(&serde_json::json!({
            "learningPath": "foundations",
            "learningPathExplicit": true
        }))
        .unwrap()
        .settings;
        assert!(current_explicit_choice.has_explicit_learning_path());

        let current_unselected_default = recover_settings(&serde_json::json!({
            "learningPathExplicit": false
        }))
        .unwrap()
        .settings;
        assert!(!current_unselected_default.has_explicit_learning_path());
    }

