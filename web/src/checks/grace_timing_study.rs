
    #[test]
    fn grace_timing_study_guidance_covers_all_twenty_flam_and_drag_exercises() {
        let ids = [
            "pas20_flam",
            "pas21_flam_accent",
            "pas22_flam_tap",
            "pas23_flamacue",
            "pas24_flam_paradiddle",
            "pas25_single_flammed_mill",
            "pas26_flam_paradiddle_diddle",
            "pas27_pataflafla",
            "pas28_swiss_army_triplet",
            "pas29_inverted_flam_tap",
            "pas30_flam_drag",
            "pas31_drag",
            "pas32_single_drag_tap",
            "pas33_double_drag_tap",
            "pas34_lesson_25",
            "pas36_drag_paradiddle_1",
            "pas37_drag_paradiddle_2",
            "pas38_single_ratamacue",
            "pas39_double_ratamacue",
            "pas40_triple_ratamacue",
        ];
        let catalogue = builtin_catalogue();
        for id in ids {
            let entry = catalogue
                .iter()
                .find(|entry| entry.id == id)
                .unwrap_or_else(|| panic!("missing {id}"));
            let cue = entry.practice_cue.as_deref().unwrap_or_default();
            let drill = entry.unscored_drill.as_deref().unwrap_or_default();
            assert!(cue.contains("timing study"), "{id} cue labels timing study");
            assert!(cue.contains("not the"), "{id} rejects exact placement as standard");
            assert!(cue.contains("free unscored technique practice"), "{id} points to free practice");
            assert!(drill.contains("Free unscored technique practice"), "{id} unscored practice");
            assert!(drill.contains("not scored"), "{id} practice is unscored");
            assert!(entry.description.contains("exact-spacing timing study"), "{id} description");
            let is_drag = entry.pas_family.as_deref() == Some("drag");
            if is_drag {
                assert!(cue.contains("even soft double"), "{id} drag goal");
            } else {
                assert!(cue.contains("broadened attack"), "{id} flam goal");
            }
        }
        let pas30 = catalogue.iter().find(|entry| entry.id == "pas30_flam_drag").unwrap();
        assert!(pas30.description.contains("timing study"));
        let pas35 = catalogue.iter().find(|entry| entry.id == "pas35_single_dragadiddle").unwrap();
        assert!(pas35.practice_cue.is_none(), "PAS35 measured opening double is not a grace timing study");
    }

    #[test]
    fn measured_doubles_in_pas30_and_pas35_remain_measured_strokes() {
        for id in ["pas30_flam_drag", "pas35_single_dragadiddle"] {
            let data = std::fs::read(format!(
                "{}/public/exercises/rudiments/{id}.mid",
                env!("CARGO_MANIFEST_DIR")
            ))
            .expect("MIDI exists");
            let parsed = parse_midi(&data, &format!("{id}.mid"), None).unwrap();
            let measured = |beat: f64| {
                parsed
                    .hits
                    .iter()
                    .filter(|hit| (hit.beat - beat).abs() < 0.001)
                    .all(|hit| !hit.grace)
            };
            if id == "pas35_single_dragadiddle" {
                assert_eq!(parsed.hits.iter().filter(|hit| hit.grace).count(), 0);
                assert!(measured(0.0) && measured(0.125));
            } else {
                let non_grace_at = |beat: f64| {
                    parsed
                        .hits
                        .iter()
                        .filter(|hit| (hit.beat - beat).abs() < 0.001 && !hit.grace)
                        .count()
                };
                assert!(non_grace_at(1.0) >= 1 && non_grace_at(1.25) >= 1);
                assert!(parsed.hits.iter().any(|hit| hit.grace));
            }
        }
    }

    #[test]
    fn compact_grace_replays_of_pas20_and_pas31_earn_full_principal_credit() {
        for (id, drag) in [("pas20_flam", false), ("pas31_drag", true)] {
            let data = std::fs::read(format!(
                "{}/public/exercises/rudiments/{id}.mid",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();
            let parsed = parse_midi(&data, &format!("{id}.mid"), None).unwrap();
            let principals: Vec<_> = parsed.hits.iter().filter(|hit| !hit.grace).collect();
            let expected_ornaments = parsed.hits.iter().filter(|hit| hit.grace).count();
            for bpm in [60.0_f64, 30.0] {
                let mut observed = Vec::new();
                for principal in &principals {
                    let ms = principal.beat * 60_000.0 / bpm;
                    let mut add = |at: f64, velocity: u8| {
                        observed.push(rudiment_core::ObservedHit {
                            timestamp_ms: at,
                            instrument: principal.instrument,
                            articulation: principal.articulation,
                            velocity,
                            source: rudiment_core::InputSource::Midi,
                            raw_note: Some(principal.note),
                            raw_channel: Some(9),
                        });
                    };
                    if drag {
                        add(ms - 40.0, 50);
                        add(ms - 20.0, 50);
                    } else {
                        add(ms - 25.0, 50);
                    }
                    add(ms, 100);
                }
                observed.sort_by(|a, b| a.timestamp_ms.total_cmp(&b.timestamp_ms));
                let summary = rudiment_core::score_session(&parsed.hits, &observed, bpm, 0.0, 0.0);
                assert_eq!(summary.score, Some(100.0), "{id} at {bpm}");
                assert_eq!(summary.expected, principals.len());
                assert_eq!(summary.matched, principals.len());
                assert_eq!(summary.extras, 0);
                assert_eq!(summary.missed, 0);
                assert_eq!(summary.ornament_expected, expected_ornaments);
                assert_eq!(summary.ornament_detected, expected_ornaments);
            }
        }
    }
