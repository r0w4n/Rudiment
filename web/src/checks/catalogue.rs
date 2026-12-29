    #[test]
    fn pas_rudiments_display_in_the_manifest_learning_order() {
        // The manifest supplies one complete Vic Firth/John Wooton learning
        // sequence for the PAS 40; the library must present it instead of PAS
        // numerical order while keeping every other block unchanged.
        let catalogue = builtin_catalogue();
        let pas: Vec<(u32, u32)> = catalogue
            .iter()
            .filter(|item| item.pas_number.is_some())
            .map(|item| {
                (
                    item.pas_number.expect("filtered to PAS entries"),
                    item.pas_learning_order.expect("PAS learning order"),
                )
            })
            .collect();
        assert_eq!(pas.len(), 40);
        let mut orders: Vec<u32> = pas.iter().map(|(_, order)| *order).collect();
        orders.sort_unstable();
        assert_eq!(orders, (1..=40).collect::<Vec<u32>>());

        let mut displayed: Vec<&BuiltinRudiment> =
            catalogue.iter().collect::<Vec<&BuiltinRudiment>>();
        displayed.sort_by_key(|item| library_display_order(item));
        // Fundamentals keep the front of the catalogue, the PAS block follows
        // in learning order, then the startup paradiddle and the routines.
        let displayed_pas: Vec<u32> = displayed
            .iter()
            .filter(|item| item.pas_number.is_some())
            .map(|item| item.pas_learning_order.expect("PAS learning order"))
            .collect();
        assert_eq!(displayed_pas, (1..=40).collect::<Vec<u32>>());
        let displayed_ids: Vec<&str> = displayed.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(displayed_ids.first().copied(), Some("f01_singles_quarters"));
        let paradiddle_position = displayed_ids
            .iter()
            .position(|id| *id == "single-paradiddle")
            .expect("startup paradiddle is displayed");
        assert!(
            displayed[paradiddle_position..]
                .iter()
                .all(|item| item.pas_number.is_none()),
            "the PAS block ends before the startup paradiddle and routines"
        );
        assert_eq!(displayed_ids.last().copied(), Some("w12_advanced_warmup"));
        // The very first PAS entry shown must be the single stroke roll, and
        // the fourth the single paradiddle — the learning order, not PAS 4.
        let first_pas = displayed_ids[displayed
            .iter()
            .position(|item| item.pas_number.is_some())
            .unwrap()..]
            .iter()
            .take(4);
        assert_eq!(
            first_pas.collect::<Vec<&&str>>(),
            vec![
                &"pas01_single_stroke_roll",
                &"pas04_multiple_bounce_roll",
                &"pas06_double_stroke_open_roll",
                &"pas16_single_paradiddle"
            ]
        );
    }

    #[test]
    fn startup_paradiddle_and_library_entry_share_canonical_identity() {
        let entry = builtin_catalogue()
            .iter()
            .find(|item| item.id == "single-paradiddle")
            .expect("canonical startup paradiddle is catalogued");
        // The in-memory startup model carries the canonical built-in identity
        // without changing its rhythm, sticking, velocities or 60 BPM tempo.
        let startup = paradiddle();
        assert_eq!(startup.id, entry.id);
        assert_eq!(startup.content_hash, entry.sha256);
        assert_eq!(startup.title, "Single Paradiddle");
        assert_eq!(startup.tempo_bpm, 60.0);

        // Selecting the same exercise from the library parses the canonical
        // asset and adopts the manifest's stable id; the hash already agrees.
        let path = format!(
            "{}/public/exercises/rudiments/single-paradiddle.mid",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).expect("canonical startup MIDI is present");
        let parsed = parse_midi(&data, &format!("{}.mid", entry.title), None)
            .expect("canonical startup MIDI parses");
        assert_eq!(parsed.content_hash, entry.sha256);
        let loaded = canonical_library_exercise(parsed.clone(), &entry.id);
        assert_eq!(loaded.id, "single-paradiddle");
        assert_eq!(loaded.content_hash, startup.content_hash);
        // Identical musical content: onsets, sticking, instruments, accents
        // and velocities all agree with the startup model.
        assert_eq!(loaded.hits.len(), startup.hits.len());
        for (parsed_hit, model_hit) in loaded.hits.iter().zip(startup.hits.iter()) {
            assert_eq!(parsed_hit.beat, model_hit.beat);
            assert_eq!(parsed_hit.hand, model_hit.hand);
            assert_eq!(parsed_hit.instrument, model_hit.instrument);
            assert_eq!(parsed_hit.velocity, model_hit.velocity);
            assert_eq!(parsed_hit.accent, model_hit.accent);
        }
        // A session recorded against either path keys to the same exercise.
        let mut startup_session =
            session_record("startup", &startup.content_hash, SCORING_VERSION, 80.0);
        startup_session.exercise_id = startup.id.clone();
        let mut library_session =
            session_record("library", &loaded.content_hash, SCORING_VERSION, 90.0);
        library_session.exercise_id = loaded.id.clone();
        assert!(same_exercise(&library_session, &startup_session));
        // Sessions recorded before the canonical identity was unified keep
        // their history and high scores (non-destructive compatibility).
        startup_session.exercise_hash = LEGACY_PARADIDDLE_HASH.into();
        assert!(same_exercise(&library_session, &startup_session));
        assert!(is_new_high_score(&library_session, &[startup_session]));
    }

    #[test]
    fn canonical_identity_is_stable_across_repeat_loads_and_isolated_for_personal_imports() {
        let path = format!(
            "{}/public/exercises/rudiments/single-paradiddle.mid",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).expect("canonical startup MIDI is present");
        let first = canonical_library_exercise(
            parse_midi(&data, "Single Paradiddle - startup.mid", None).unwrap(),
            "single-paradiddle",
        );
        let second = canonical_library_exercise(
            parse_midi(&data, "Single Paradiddle - startup.mid", None).unwrap(),
            "single-paradiddle",
        );
        assert_eq!(first.id, second.id);
        assert_eq!(first.content_hash, second.content_hash);

        // Personal imports keep their content-hash identity even when their
        // file name matches a built-in exercise.
        let personal =
            parse_midi(&data, "single-paradiddle.mid", None).expect("personal import parses");
        let untouched = canonical_library_exercise(personal.clone(), "");
        assert_eq!(untouched.id, personal.id);
        assert!(untouched.id.starts_with("import-"));
        assert_eq!(untouched.content_hash, personal.content_hash);
        let unknown = canonical_library_exercise(personal, "not-a-builtin-id");
        assert!(unknown.id.starts_with("import-"));
        // Personal imports keep their content-hash identity: byte-identical
        // content still matches sessions by hash, but the import never adopts
        // the built-in's stable id through a library-load override.

        // Counterexample to the matching-hash case: a valid built-in ID with a
        // different parsed content hash must not override the personal ID or
        // the content hash, or unrelated music would be attributed to the
        // built-in exercise's history and high scores.
        let entry = builtin_catalogue()
            .iter()
            .find(|item| item.id == "single-paradiddle")
            .expect("canonical startup paradiddle is catalogued");
        let other_path = format!(
            "{}/public/exercises/rudiments/f01_singles_quarters.mid",
            env!("CARGO_MANIFEST_DIR")
        );
        let other_data = std::fs::read(&other_path).expect("another built-in MIDI is present");
        let other = parse_midi(&other_data, "Single Paradiddle.mid", None)
            .expect("different exercise parses");
        assert_ne!(other.content_hash, entry.sha256);
        let mismatched = canonical_library_exercise(other.clone(), &entry.id);
        assert_eq!(mismatched.id, other.id);
        assert!(mismatched.id.starts_with("import-"));
        assert_eq!(mismatched.content_hash, other.content_hash);
        // The matching hash still adopts the catalogue ID.
        let matching = canonical_library_exercise(
            parse_midi(&data, "Single Paradiddle.mid", None).unwrap(),
            &entry.id,
        );
        assert_eq!(matching.id, entry.id);
    }

    #[test]
    fn the_legacy_profile_exemption_is_frozen_and_still_in_the_manifest() {
        // The exemption is the exact 70-ID list frozen at 1f38620, not a
        // count, an index range or a flag. It is deliberately never extended:
        // a new manifest ID requires an authoring profile instead.
        let manifest: HashSet<&str> = builtin_catalogue()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        for id in rudiment_core::authoring::LEGACY_PROFILE_EXEMPT_IDS {
            assert!(manifest.contains(id), "legacy ID {id} left the manifest");
        }
        assert_eq!(rudiment_core::authoring::LEGACY_PROFILE_EXEMPT_IDS.len(), 70);
        assert!(
            manifest.len() > rudiment_core::authoring::LEGACY_PROFILE_EXEMPT_IDS.len(),
            "new catalogue IDs are outside the legacy exemption"
        );
    }

    #[test]
    fn browsing_excludes_assessment_only_probes_while_manifest_keeps_them() {
        let all = builtin_catalogue();
        assert_eq!(all.len(), 127);
        let visible = crate::catalogue::browsable_builtin_catalogue();
        assert_eq!(visible.len(), 123);
        assert_eq!(crate::catalogue::browsable_builtin_count(), 123);
        for probe in [
            "s01_pulse_omission_assessment",
            "g03_backbeat_ghost_control_assessment",
            "l04_independent_foot_transfer_assessment",
            "s04_eighth_displacement_assessment",
        ] {
            assert!(all.iter().any(|item| item.id == probe), "{probe} stays in manifest");
            assert!(visible.iter().all(|item| item.id != probe), "{probe} hidden from browsing");
        }
        assert_eq!(
            all.iter().filter(|item| crate::catalogue::is_assessment_only(item)).count(),
            4
        );
    }

    #[test]
    fn every_builtin_exercise_has_canonical_metadata() {
        // Issue 497: one canonical metadata record per exercise, keyed by the
        // existing stable ID so learner progress identity is unchanged.
        let catalogue = builtin_catalogue();
        assert_eq!(catalogue.len(), 127);
        let mut ids = HashSet::new();
        for item in catalogue {
            assert!(ids.insert(item.id.as_str()), "duplicate id {}", item.id);
            assert_eq!(item.metadata.stable_id, item.id, "{}", item.title);
            assert_eq!(
                item.metadata.technique_tags, item.technique_tags,
                "{}",
                item.title
            );
            assert!(!item.metadata.skill_tags.is_empty(), "{}", item.title);
            assert!(!item.sha256.is_empty(), "{}", item.title);
            // Equipment gating always carries a fallback for unavailable kits.
            assert!(item.metadata.equipment.fallback.is_some(), "{}", item.title);
        }
        let metadata: Vec<_> = catalogue.iter().map(|item| item.metadata.clone()).collect();
        rudiment_core::metadata::validate_catalogue(&metadata)
            .expect("built-in exercise metadata is valid");
        // Weighted multi-skill membership lives on one record per exercise.
        assert!(
            catalogue
                .iter()
                .any(|item| item.metadata.skill_tags.len() >= 3),
            "expected exercises training several skill areas"
        );
    }

    #[test]
    fn builtin_library_levels_have_valid_midi_and_simple_beginner_patterns() {
        // Catalogue counts from the versioned issue 116 manifest.
        assert_eq!(builtin_count(Some(Difficulty::Beginner)), 65);
        assert_eq!(builtin_count(Some(Difficulty::Intermediate)), 34);
        assert_eq!(builtin_count(Some(Difficulty::Advanced)), 28);
        assert_eq!(builtin_count(None), 127);
        for item in builtin_catalogue() {
            // The manifest's asset path must resolve inside the deployed
            // rudiments directory with a matching stable id.
            let file_name = item
                .asset_path
                .rsplit('/')
                .next()
                .expect("asset path has a file name");
            assert_eq!(file_name, format!("{}.mid", item.id), "{}", item.title);
            let path = format!(
                "{}/public/exercises/rudiments/{file_name}",
                env!("CARGO_MANIFEST_DIR")
            );
            let data = std::fs::read(path).expect("built-in MIDI is present");
            let exercise = parse_midi(&data, &item.title, None).expect("built-in MIDI parses");
            assert!(!exercise.hits.is_empty(), "{}", item.title);
            // The manifest meter must agree with the parsed audio data.
            assert!(
                (exercise.tempo_bpm - item.starting_bpm).abs() < 0.01,
                "{}",
                item.title
            );
            assert_eq!(exercise.hits.len(), item.note_count, "{}", item.title);
            assert_eq!(exercise.content_hash, item.sha256, "{}", item.title);
            let (meter_num, meter_den) = item
                .meter
                .split_once('/')
                .expect("manifest meter is n/d");
            assert_eq!(
                (exercise.meter_numerator, exercise.meter_denominator),
                (
                    meter_num.parse::<u8>().expect("meter numerator"),
                    meter_den.parse::<u8>().expect("meter denominator")
                ),
                "{}",
                item.title
            );
            let bar_beats = f64::from(exercise.meter_numerator) * 4.0
                / f64::from(exercise.meter_denominator);
            let last_bar = (exercise.hits.last().unwrap().beat / bar_beats).floor() + 1.0;
            assert!(last_bar <= item.bars as f64, "{}", item.title);
            if item.difficulty == Difficulty::Beginner {
                assert!(
                    exercise
                        .hits
                        .iter()
                        .all(|hit| hit.hand != rudiment_core::Hand::Unknown
                            || matches!(
                                hit.instrument,
                                rudiment_core::Instrument::Kick
                                    | rudiment_core::Instrument::PedalHat
                            )
                            || hit.articulation == rudiment_core::Articulation::Pedal),
                    "{}",
                    item.title
                );
                assert!(
                    exercise.hits.last().unwrap().beat < item.bars as f64 * bar_beats
                );
                // Snare-only beginner stroke exercises keep one uniform
                // subdivision; pyramids, warm-ups and grooves mix meters,
                // subdivisions or instruments by design.
                let mono = exercise
                    .hits
                    .iter()
                    .all(|hit| hit.instrument == rudiment_core::Instrument::Snare);
                if mono
                    && matches!(
                        item.id.as_str(),
                        "f01_singles_quarters"
                            | "f02_singles_eighths"
                            | "f04_singles_sixteenths"
                            | "f11_accent_displacement_eighths"
                    )
                {
                    let expected_spacing = match item.id.as_str() {
                        "f01_singles_quarters" => 1.0,
                        "f04_singles_sixteenths" => 0.25,
                        _ => 0.5,
                    };
                    assert!(
                        exercise
                            .hits
                            .windows(2)
                            .all(
                                |pair| ((pair[1].beat - pair[0].beat) - expected_spacing).abs()
                                    < 0.001
                            ),
                        "{}",
                        item.title
                    );
                }
            }
        }
    }

    fn pas19_cell_is_paradiddle_diddle(hands: &[char]) -> bool {
        hands.len() == 6
            && hands[0] != hands[1]
            && hands[2] == hands[0]
            && hands[3] == hands[0]
            && hands[4] == hands[1]
            && hands[5] == hands[1]
    }

    #[test]
    fn pas19_parses_every_cell_with_alternating_singles_and_opposite_doubles() {
        // Issue 713: the second six-stroke cell must be a pair of alternating
        // singles followed by two opposite-hand doubles, with a coherent lead
        // and accent. The old second cell RRLLRL is the regression fixture.
        assert!(
            !pas19_cell_is_paradiddle_diddle(&['R', 'R', 'L', 'L', 'R', 'L']),
            "the old doubled-second-cell defect must fail the musical predicate"
        );
        let entry = builtin_catalogue()
            .iter()
            .find(|item| item.id == "pas19_single_paradiddle_diddle")
            .expect("PAS19 is catalogued");
        let path = format!(
            "{}/public/exercises/rudiments/pas19_single_paradiddle_diddle.mid",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(path).expect("PAS19 MIDI is tracked");
        let exercise = parse_midi(&data, &entry.title, None).expect("PAS19 MIDI parses");
        assert_eq!(exercise.content_hash, entry.sha256);
        assert_eq!(exercise.hits.len(), 48);
        let manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../../public/exercises/rudiments/manifest.json"
        ))
        .expect("manifest parses");
        let manifest_entry = manifest["exercises"]
            .as_array()
            .expect("manifest exercises")
            .iter()
            .find(|item| item["id"] == "pas19_single_paradiddle_diddle")
            .expect("PAS19 manifest entry");
        let principal = manifest_entry["principal_pattern"]
            .as_array()
            .expect("principal pattern");
        assert_eq!(principal.len(), 12);
        for (hits, pattern) in exercise.hits.iter().take(12).zip(principal.iter()) {
            assert_eq!(format!("{:?}", hits.hand).chars().next().unwrap(), pattern["hand"].as_str().unwrap().chars().next().unwrap());
            assert_eq!(hits.velocity, pattern["velocity"].as_u64().unwrap() as u8);
        }

        let expected_bars = ["RLRRLLLRLLRR", "LRLLRRRLRRLL", "RLRRLLLRLLRR", "LRLLRRRLRRLL"];
        for (bar, expected) in expected_bars.iter().enumerate() {
            let hits: Vec<_> = exercise
                .hits
                .iter()
                .filter(|hit| (hit.beat / 4.0).floor() as usize == bar)
                .collect();
            assert_eq!(hits.len(), 12, "bar {} has two six-stroke cells", bar + 1);
            let chars: Vec<char> = expected.chars().collect();
            let hands: Vec<char> = hits
                .iter()
                .map(|hit| match hit.hand {
                    rudiment_core::Hand::R => 'R',
                    rudiment_core::Hand::L => 'L',
                    rudiment_core::Hand::Unknown => '?',
                })
                .collect();
            assert_eq!(hands, chars, "bar {} sticking", bar + 1);
            for cell in 0..2 {
                let cell_hands = &hands[cell * 6..(cell + 1) * 6];
                assert!(
                    pas19_cell_is_paradiddle_diddle(cell_hands),
                    "bar {} cell {} must be alternating singles then opposite doubles",
                    bar + 1,
                    cell + 1
                );
                let cell_hits = &hits[cell * 6..(cell + 1) * 6];
                assert!(cell_hits[0].accent, "each cell starts on the accent");
                assert!((cell_hits[0].beat.rem_euclid(4.0) - cell as f64 * 1.5).abs() < 0.001);
                assert!(cell_hits[1..].iter().all(|hit| !hit.accent));
            }
        }
    }

    #[test]
    fn pas04_guidance_is_visible_and_rebound_inputs_are_unscored_only_in_the_drill() {
        // Issue 713: PAS04 is a scored hand-pulse timing exercise, clearly
        // distinguished from F02, with an explicit multiple-bounce cue and a
        // stated timing proxy. Extra rebound strikes are genuinely penalised
        // by the canonical scorer, so an unscored technique drill must exist.
        let entry = builtin_catalogue()
            .iter()
            .find(|item| item.id == "pas04_multiple_bounce_roll")
            .expect("PAS04 is catalogued");
        let cue = entry.practice_cue.as_deref().expect("PAS04 practice cue");
        assert!(cue.contains("On each hand pulse"));
        assert!(cue.contains("multiple-bounce"));
        assert!(cue.contains("Timing proxy"));
        assert!(cue.contains("Rebound count and quality are not measured"));
        assert!(entry.description.contains("F02 Singles - eighths"));
        assert!(entry.description.contains("only the landing of each hand pulse"));
        let drill = entry.unscored_drill.as_deref().expect("unscored drill cue");
        assert!(drill.contains("Technique drill (unscored)"));
        assert!(drill.contains("not scored"));

        let path = format!(
            "{}/public/exercises/rudiments/pas04_multiple_bounce_roll.mid",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(path).expect("PAS04 MIDI is tracked");
        let exercise = parse_midi(&data, &entry.title, None).expect("PAS04 MIDI parses");
        let clean: Vec<_> = exercise
            .hits
            .iter()
            .map(|hit| rudiment_core::ObservedHit {
                timestamp_ms: hit.beat * 1_000.0,
                instrument: hit.instrument,
                articulation: hit.articulation,
                velocity: 100,
                source: rudiment_core::InputSource::Demo,
                raw_note: Some(hit.note),
                raw_channel: Some(9),
            })
            .collect();
        let clean_summary = rudiment_core::score_session(
            &exercise.hits,
            &clean,
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(clean_summary.extras, 0);
        assert_eq!(clean_summary.score, Some(100.0));

        // Extra rebound inputs (within the region between hand pulses) are
        // classified as extras and lower the canonical score.
        let mut rebound = clean.clone();
        for hit in &exercise.hits {
            rebound.push(rudiment_core::ObservedHit {
                timestamp_ms: hit.beat * 1_000.0 + 120.0,
                instrument: hit.instrument,
                articulation: hit.articulation,
                velocity: 60,
                source: rudiment_core::InputSource::Demo,
                raw_note: Some(hit.note),
                raw_channel: Some(9),
            });
        }
        rebound.sort_by(|left, right| left.timestamp_ms.total_cmp(&right.timestamp_ms));
        let rebound_summary =
            rudiment_core::score_session(&exercise.hits, &rebound, 60.0, 0.0, 0.0);
        assert!(rebound_summary.extras > 0, "extra rebounds are extras");
        assert!(
            rebound_summary.score.unwrap() < clean_summary.score.unwrap(),
            "extra rebounds penalise the scored hand-pulse run"
        );
        assert_eq!(entry.pas_number, Some(4));
        assert_eq!(entry.pas_learning_order, Some(2));
    }
