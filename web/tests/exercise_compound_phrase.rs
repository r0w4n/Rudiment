//! Independent event-set checks for the Z05a stage 8 6/8 compound-meter studies (#725).
//!
//! The three studies are reconstructed from their musical brief as literal
//! 6/8 events, never from the authored profile. They verify six eighth
//! positions, dotted-quarter pulse alignment, counting through rests, phrase
//! boundaries and returns to beat 1, parent deltas, equipment evidence and a
//! failing mutation that would pass under a mistaken 4/4 interpretation.

use rudiment_core::authoring::{
    AuthoringCatalogue, BeatOffset, EventRef, ExerciseAuthoringProfile, Limb, LineRole, Meter,
    validate_catalogue, validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, MusicalProfileError, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::{Exercise, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PULSE: &str = "c01_six_eight_pulse_grouping";
const RESTS: &str = "c02_six_eight_rest_reading";
const KIT: &str = "c03_six_eight_kit_backing";
const HAT: u8 = 42;
const SNARE: u8 = 38;
const KICK: u8 = 36;

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}
fn manifest() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("manifest.json")).unwrap())
        .unwrap()
}
fn stage_map() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("stage-map.json")).unwrap())
        .unwrap()
}
fn profiles() -> AuthoringCatalogue {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("authoring-profiles.json")).unwrap(),
    )
    .unwrap()
}
fn profile(id: &str) -> ExerciseAuthoringProfile {
    profiles()
        .profiles
        .into_iter()
        .find(|p| p.exercise_id == id)
        .unwrap()
}
fn parsed(id: &str) -> Exercise {
    parse_midi(
        &std::fs::read(exercise_dir().join(format!("{id}.mid"))).unwrap(),
        id,
        None,
    )
    .unwrap()
}
fn eighth(bar: u32, pos: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(pos), 2),
        note,
        channel: 9,
    }
}
fn bar_ticks(ex: &Exercise) -> u64 {
    u64::from(ex.meter_numerator) * 4 * u64::from(ex.ticks_per_beat)
        / u64::from(ex.meter_denominator)
}
fn tick_for(ex: &Exercise, bar: u32, pos: u32) -> u64 {
    (u64::from(bar) - 1) * bar_ticks(ex) + u64::from(pos) * u64::from(ex.ticks_per_beat) / 2
}
fn expected_set(id: &str) -> BTreeSet<OnsetKey> {
    let mut set = BTreeSet::new();
    match id {
        PULSE => {
            for bar in 1..=4 {
                for pos in 0..6 {
                    set.insert(eighth(bar, pos, SNARE));
                }
            }
        }
        RESTS => {
            let snare = [
                (1u32, vec![0u32, 1, 2, 3, 4]),
                (2, vec![0, 2, 3, 5]),
                (3, vec![0, 1, 3]),
                (4, vec![0, 1, 2, 3, 4, 5]),
            ];
            for bar in 1..=4 {
                set.insert(eighth(bar, 0, HAT));
                set.insert(eighth(bar, 3, HAT));
            }
            for (bar, positions) in snare {
                for pos in positions {
                    set.insert(eighth(bar, pos, SNARE));
                }
            }
        }
        KIT => {
            for bar in 1..=4 {
                for pos in 0..6 {
                    set.insert(eighth(bar, pos, HAT));
                }
                for pos in [0, 3] {
                    set.insert(eighth(bar, pos, KICK));
                }
                for pos in if bar <= 2 { [2, 5] } else { [1, 4] } {
                    set.insert(eighth(bar, pos, SNARE));
                }
            }
        }
        _ => panic!("unknown {id}"),
    }
    set
}
fn expected_silences() -> BTreeSet<(u32, QuarterPosition)> {
    [(1u32, 5u64), (2, 1), (2, 4), (3, 2), (3, 4), (3, 5)]
        .into_iter()
        .map(|(bar, pos)| (bar, QuarterPosition::new(pos, 2)))
        .collect()
}
fn onset_from_attack(attack: &rudiment_core::authoring::ExpectedAttack, meter: Meter) -> OnsetKey {
    OnsetKey {
        bar: attack.event.bar,
        offset: QuarterPosition::from_beat_offset(attack.event.offset, meter),
        note: attack.event.note,
        channel: 9,
    }
}
fn limb_for(profile: &ExerciseAuthoringProfile, event: &OnsetKey) -> Option<&'static str> {
    profile
        .limb_assignments
        .iter()
        .find(|assignment| {
            assignment.event.bar == event.bar
                && assignment.event.note == event.note
                && QuarterPosition::from_beat_offset(assignment.event.offset, profile.meter)
                    == event.offset
        })
        .map(|assignment| match assignment.limb {
            Limb::Rh => "RH",
            Limb::Lh => "LH",
            Limb::Rf => "RF",
            Limb::Lf => "LF",
        })
}
fn hit(ex: &Exercise, tick: u64, note: u8) -> Option<&rudiment_core::ExpectedHit> {
    ex.hits.iter().find(|h| h.tick == tick && h.note == note)
}

#[test]
fn stage8_compound_studies_keep_six_eighths_pulses_rests_and_phrase_boundaries() {
    let manifest = manifest();
    let catalogue = profiles();
    let ids: Vec<&str> = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    validate_catalogue(&ids, &catalogue.profiles).expect("catalogue profiles validate");
    assert_eq!(
        catalogue
            .profiles
            .iter()
            .filter(|p| p.exercise_id.starts_with("c0"))
            .count(),
        3
    );

    // Parents form the explicit bridge f03 -> c01 -> c02 -> c03.
    let parents = [
        (PULSE, "f03_singles_triplets"),
        (RESTS, PULSE),
        (KIT, RESTS),
    ];
    for (id, parent) in parents {
        let p = profile(id);
        assert_eq!(p.progression_parent.as_deref(), Some(parent), "{id} parent");
        assert!(p.expected_parent_edit.is_some(), "{id} parent edit");
        assert_eq!(
            p.meter,
            Meter {
                numerator: 6,
                denominator: 8
            }
        );
        assert_eq!(p.grid.subdivisions_per_beat, 1);
        validate_profile(&p).expect("profile valid");
    }
    let pulse_edit = profile(PULSE).expected_parent_edit.unwrap();
    let pulse_text = format!("{pulse_edit:?}").to_lowercase();
    assert!(
        pulse_text.contains("triplet") && pulse_text.contains("dotted"),
        "bridge states triplet pulse equivalence"
    );
    assert!(pulse_text.contains("6/8") && pulse_text.contains("three"));

    for id in [PULSE, RESTS, KIT] {
        let p = profile(id);
        let ex = parsed(id);
        let evidence = MusicalEvidence::from_exercise(&ex);
        assert_eq!(
            reconcile_with_midi(&p, &evidence),
            Vec::new(),
            "{id} profile reconciles"
        );
        assert_eq!(
            evidence.key_set(),
            expected_set(id),
            "{id} parsed event set"
        );
        let profile_events: BTreeSet<OnsetKey> = p
            .expected_attacks
            .iter()
            .map(|a| onset_from_attack(a, p.meter))
            .collect();
        assert_eq!(profile_events, expected_set(id), "{id} profile event set");
        assert_eq!((ex.meter_numerator, ex.meter_denominator), (6, 8));
        assert!((ex.tempo_bpm - 60.0).abs() < 0.01);
        assert_eq!(bar_ticks(&ex), 1440);
        assert_eq!(ex.end_tick, 4 * 1440);
        let entry = manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap();
        assert_eq!(entry["meter"], "6/8");
        assert_eq!(entry["bars"], 4);
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            expected_set(id).len()
        );
        assert_eq!(entry["sha256"].as_str().unwrap(), ex.content_hash);
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        let fallback = &entry["metadata"]["equipment"]["fallback"];
        assert!(
            fallback["note"].as_str().unwrap().contains("practice pad"),
            "{id} pad fallback guidance"
        );
        assert_eq!(
            fallback["equipment"],
            serde_json::json!(["practice-pad"]),
            "{id} fallback gear"
        );
        // Every attack is one of the declared eighth positions, and every bar
        // has six eighth positions in total (attacks and declared rests).
        for hit in &ex.hits {
            let b = bar_ticks(&ex);
            let bar = (hit.tick / b) as u32 + 1;
            let off_ticks = hit.tick % b;
            assert_eq!(off_ticks % (u64::from(ex.ticks_per_beat) / 2), 0);
            let pos = (off_ticks / (u64::from(ex.ticks_per_beat) / 2)) as u32;
            assert!(pos < 6, "{id} hit inside six eighth positions");
            assert!(expected_set(id).contains(&eighth(bar, pos, hit.note)));
        }
    }

    // A: six eighth positions, two dotted-quarter pulses at positions 0 and 3
    // with accents (100) on the pulses, alternation RH/LH, beat-1 return.
    let a = profile(PULSE);
    let ex_a = parsed(PULSE);
    for bar in 1..=4u32 {
        for pos in 0..6u32 {
            let t = tick_for(&ex_a, bar, pos);
            let h = hit(&ex_a, t, SNARE).expect("A snare on every eighth");
            let expected_vel = if pos == 0 || pos == 3 { 100 } else { 80 };
            assert_eq!(h.velocity, expected_vel, "A accent on bar {bar} pos {pos}");
        }
        for pulse_pos in [0u32, 3] {
            let t = tick_for(&ex_a, bar, pulse_pos);
            assert!(hit(&ex_a, t, SNARE).is_some(), "A pulse at pos {pulse_pos}");
            assert_eq!(hit(&ex_a, t, SNARE).unwrap().beat % 1.5, 0.0);
        }
        assert_eq!(
            limb_for(&a, &eighth(bar, 0, SNARE)),
            Some("RH"),
            "A returns to beat 1 with RH"
        );
        let limbs: Vec<Option<&str>> = (0..6)
            .map(|pos| limb_for(&a, &eighth(bar, pos, SNARE)))
            .collect();
        assert_eq!(
            limbs,
            [
                Some("RH"),
                Some("LH"),
                Some("RH"),
                Some("LH"),
                Some("RH"),
                Some("LH")
            ]
        );
    }
    assert_eq!(limb_for(&a, &eighth(2, 0, SNARE)), Some("RH"));

    // B: RH closed hat marks both dotted pulses (0 and 3) in every bar; LH
    // snare has explicit rests, re-enters on beat 1 each bar, and fills all
    // six eighths at the phrase boundary (bar 4).
    let b = profile(RESTS);
    let ex_b = parsed(RESTS);
    let p_silences: BTreeSet<(u32, QuarterPosition)> = b
        .expected_silences
        .iter()
        .filter(|s| s.line == LineRole::Reading)
        .map(|s| (s.bar, QuarterPosition::from_beat_offset(s.offset, b.meter)))
        .collect();
    assert_eq!(p_silences, expected_silences(), "B declared reading rests");
    assert_eq!(b.expected_silences.len(), 6);
    for (bar, pos) in expected_silences() {
        let pos_num = (pos.numerator() * 2 / pos.denominator()) as u32;
        assert!(
            hit(&ex_b, tick_for(&ex_b, bar, pos_num), SNARE).is_none(),
            "B rest at bar {bar} pos {pos_num} has no snare"
        );
        // No hat masks a reading rest either.
        assert!(hit(&ex_b, tick_for(&ex_b, bar, pos_num), HAT).is_none());
    }
    for bar in 1..=4u32 {
        for pulse_pos in [0u32, 3] {
            let t = tick_for(&ex_b, bar, pulse_pos);
            let h = hit(&ex_b, t, HAT).expect("B hat marks dotted pulse");
            assert_eq!(h.velocity, 80);
            assert_eq!(limb_for(&b, &eighth(bar, pulse_pos, HAT)), Some("RH"));
        }
        // Counting through rests: every bar starts on beat 1 (position 0), and
        // each of the six positions is either a snare reading attack or a
        // declared reading silence.
        assert!(
            hit(&ex_b, tick_for(&ex_b, bar, 0), SNARE).is_some(),
            "B returns to beat 1 in bar {bar}"
        );
        for pos in 0..6u32 {
            let q = QuarterPosition::new(u64::from(pos), 2);
            let is_snare = expected_set(RESTS).contains(&eighth(bar, pos, SNARE));
            let is_rest = expected_silences().contains(&(bar, q));
            assert!(
                is_snare ^ is_rest,
                "B position accounted once bar {bar} pos {pos}"
            );
            if is_snare {
                assert_eq!(limb_for(&b, &eighth(bar, pos, SNARE)), Some("LH"));
                assert_eq!(
                    hit(&ex_b, tick_for(&ex_b, bar, pos), SNARE)
                        .unwrap()
                        .velocity,
                    80
                );
            }
        }
    }
    // Phrase boundary: bar 4 fills all six eighths, last hit ends before the
    // final barline, and every barline starts with the overt pulse.
    for pos in 0..6u32 {
        assert!(hit(&ex_b, tick_for(&ex_b, 4, pos), SNARE).is_some());
    }
    let last_b = ex_b.hits.iter().map(|h| h.tick).max().unwrap();
    assert_eq!(last_b, tick_for(&ex_b, 4, 5));
    assert!(last_b < ex_b.end_tick);
    assert_eq!(ex_b.hits.iter().filter(|h| h.note == SNARE).count(), 18);
    assert_eq!(ex_b.hits.iter().filter(|h| h.note == HAT).count(), 8);

    // C: prepared kit backing returns to beat 1 with kick+hat in every bar and
    // adds a distinct consolidation pattern by moving snare from 2/5 to 1/4.
    let c = profile(KIT);
    let ex_c = parsed(KIT);
    let mut first_snare = BTreeSet::new();
    let mut second_snare = BTreeSet::new();
    for bar in 1..=4u32 {
        let start = tick_for(&ex_c, bar, 0);
        assert!(hit(&ex_c, start, HAT).is_some(), "C beat 1 hat bar {bar}");
        assert!(hit(&ex_c, start, KICK).is_some(), "C beat 1 kick bar {bar}");
        assert_eq!(limb_for(&c, &eighth(bar, 0, KICK)), Some("RF"));
        for pos in [0u32, 3] {
            let pulse_t = tick_for(&ex_c, bar, pos);
            let k = hit(&ex_c, pulse_t, KICK).expect("C kick on dotted pulse");
            assert_eq!(k.velocity, 90);
            assert_eq!(
                pulse_t,
                start + u64::from(ex_c.ticks_per_beat) * 3 / 2 * u64::from(pos) / 3
            );
        }
        for pos in 0..6u32 {
            let h = hit(&ex_c, tick_for(&ex_c, bar, pos), HAT).expect("C hat on sixth");
            assert_eq!(h.velocity, 80);
            assert_eq!(limb_for(&c, &eighth(bar, pos, HAT)), Some("RH"));
        }
        let snare_positions: Vec<u32> = (0..6)
            .filter(|pos| hit(&ex_c, tick_for(&ex_c, bar, *pos), SNARE).is_some())
            .collect();
        if bar <= 2 {
            assert_eq!(snare_positions, vec![2, 5], "C bars 1-2 snare");
            first_snare.extend(snare_positions.iter().map(|p| (bar, *p)));
        } else {
            assert_eq!(snare_positions, vec![1, 4], "C bars 3-4 consolidation");
            second_snare.extend(snare_positions.iter().map(|p| (bar, *p)));
        }
        for pos in &snare_positions {
            let h = hit(&ex_c, tick_for(&ex_c, bar, *pos), SNARE).unwrap();
            assert_eq!(h.velocity, 80);
            assert_eq!(limb_for(&c, &eighth(bar, *pos, SNARE)), Some("LH"));
        }
    }
    assert_ne!(first_snare, second_snare, "distinct consolidation pattern");
    assert_eq!(ex_c.hits.iter().filter(|h| h.note == HAT).count(), 24);
    assert_eq!(ex_c.hits.iter().filter(|h| h.note == KICK).count(), 8);
    assert_eq!(ex_c.hits.iter().filter(|h| h.note == SNARE).count(), 8);
    assert_eq!(
        ex_c.hits.iter().map(|h| h.tick).max().unwrap(),
        tick_for(&ex_c, 4, 5)
    );

    // Equipment cases are registered per study; required gear matches the
    // parsed voices and no fallback claims missing gear as evidence.
    let entry = |id: &str| -> serde_json::Value {
        manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
            .clone()
    };
    for (id, required) in [
        (PULSE, vec!["snare-drum"]),
        (RESTS, vec!["hi-hat", "snare-drum"]),
        (
            KIT,
            vec!["bass-drum", "bass-drum-pedal", "hi-hat", "snare-drum"],
        ),
    ] {
        let entry = entry(id);
        let equip = &entry["metadata"]["equipment"];
        for gear in required {
            assert!(
                equip.to_string().contains(gear),
                "{id} registers required equipment {gear}"
            );
        }
        let fallback_text = equip["fallback"].to_string();
        assert!(fallback_text.contains("practice-pad"));
        assert!(
            fallback_text.contains("cannot evidence")
                || fallback_text.contains("do not evidence")
                || fallback_text.contains("not a kit backing")
        );
    }

    // Stage map: compound-meter outcomes are primary and equipment cases are
    // attached; Z05b (#726) added the swing-ride family and published stage 8.
    let map = stage_map();
    let stage8 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 8)
        .unwrap();
    assert!(
        stage8["first_teaching_ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == PULSE)
    );
    for id in [RESTS, KIT] {
        assert!(
            stage8["consolidation_application_ids"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == id)
        );
    }
    assert_eq!(stage8["unseen_evidence"], false);
    assert_eq!(stage8["missing_outcomes"], serde_json::json!([]));
    for id in [PULSE, RESTS, KIT] {
        let assignment = map["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .expect("stage 8 assignment");
        assert_eq!(assignment["stage"], 8);
        assert_eq!(assignment["disposition"], "primary");
        assert_eq!(assignment["outcome_key"], "compound-meter");
        assert_eq!(assignment["family"], "compound-pulse-and-phrase");
    }
    let map_text = map.to_string();
    assert!(!map_text.contains("c01_six_eight_pulse_grouping_assessment"));

    // No accidental focused-path admissions: weighted skill tags stay below
    // the focused Groove/Limb-independence thresholds (20), and no syncopation
    // weight is introduced.
    for id in [PULSE, RESTS, KIT] {
        let tags = &entry(id)["metadata"]["skill_tags"];
        for tag in tags.as_array().unwrap() {
            let name = tag["tag"].as_str().unwrap();
            let weight = tag["weight"].as_u64().unwrap();
            assert!(
                weight < 20,
                "{id} {name} weight {weight} below focused threshold"
            );
            assert_ne!(name, "syncopation");
        }
    }

    // Failing mutation: rebar the same raw eighth-note ticks as three 4/4
    // bars of eight eighths. Under a mistaken 4/4 interpretation this mutant
    // reconciles exactly (it would pass a meter-blind validator), but against
    // the real 6/8 evidence reconcile rejects the meter and bar placement.
    let rebar_event = |event: &mut EventRef| {
        let old_tick = u64::from(event.bar - 1) * 1440
            + u64::from(event.offset.numerator) * 240 / u64::from(event.offset.denominator);
        let new_bar = (old_tick / 1920) as u32 + 1;
        let new_pos = (old_tick % 1920) / 240;
        event.bar = new_bar;
        event.offset = BeatOffset::new(new_pos as u32, 2);
    };
    let mut rebar = profile(PULSE);
    rebar.meter = Meter {
        numerator: 4,
        denominator: 4,
    };
    for attack in &mut rebar.expected_attacks {
        rebar_event(&mut attack.event);
    }
    for assignment in &mut rebar.limb_assignments {
        rebar_event(&mut assignment.event);
    }
    for event in &mut rebar.reading_event_selector.events {
        rebar_event(event);
    }
    let mistaken = MusicalEvidence::from_hits(
        Meter {
            numerator: 4,
            denominator: 4,
        },
        ex_a.ticks_per_beat,
        &ex_a.hits,
    );
    assert_eq!(
        reconcile_with_midi(&rebar, &mistaken),
        Vec::new(),
        "the 4/4 rebar mutation passes under a mistaken 4/4 interpretation"
    );
    let real = MusicalEvidence::from_exercise(&ex_a);
    let errors = reconcile_with_midi(&rebar, &real);
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, MusicalProfileError::MeterMismatch { .. })),
        "real 6/8 evidence rejects the 4/4 rebar mutant: {errors:?}"
    );
    assert!(
        errors.iter().any(
            |e| matches!(e, MusicalProfileError::ExpectedEventMissing { .. })
                || matches!(e, MusicalProfileError::UnexpectedOnset { .. })
        ),
        "4/4 bar placement does not match the 6/8 barline: {errors:?}"
    );
}
