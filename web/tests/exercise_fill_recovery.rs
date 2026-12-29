//! Independent musical checks for the Z04b stage 5 fill-recovery studies (#721).
//!
//! The four studies are reconstructed from their musical brief as literal
//! eighth-grid events, never from the authored profile. Every fill lands on
//! the next bar's downbeat inside a complete following groove bar in a single
//! pass, the kick pulse continues through each fill, no crash cymbal is
//! required, and dropping a landing stroke changes the canonical score.

use rudiment_core::authoring::{
    AuthoringCatalogue, ExerciseAuthoringProfile, validate_catalogue, validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::scoring::{InputSource, ObservedHit, score_session};
use rudiment_core::{Exercise, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const SHORT: &str = "g06_short_snare_pickup";
const TOM: &str = "g06_tom_fill_transfer";
const LONG: &str = "g06_long_phrase_return";
const SHIFT: &str = "g06_pickup_entry_shift";
const HAT: u8 = 42;
const KICK: u8 = 36;
const SNARE: u8 = 38;
const HIGH: u8 = 50;
const MID: u8 = 47;
const FLOOR: u8 = 43;

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}
fn manifest() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("manifest.json")).unwrap())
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
fn pos(bar: u32, eighth: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighth), 2),
        note,
        channel: 9,
    }
}
fn pos16(bar: u32, sixteenth: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(sixteenth), 4),
        note,
        channel: 9,
    }
}
fn bar_ticks(ex: &Exercise) -> u64 {
    u64::from(ex.ticks_per_beat) * u64::from(ex.meter_numerator) * 4
        / u64::from(ex.meter_denominator)
}

fn groove(bar: u32, set: &mut BTreeSet<OnsetKey>) {
    for i in 0..8 {
        set.insert(pos(bar, i, HAT));
    }
    for beat in [0, 2] {
        set.insert(pos(bar, beat * 2, KICK));
    }
    for beat in [1, 3] {
        set.insert(pos(bar, beat * 2, SNARE));
    }
}
fn groove_until(bar: u32, set: &mut BTreeSet<OnsetKey>, eighths: u32) {
    for i in 0..eighths {
        set.insert(pos(bar, i, HAT));
    }
    for beat in [0, 2] {
        set.insert(pos(bar, beat * 2, KICK));
    }
    set.insert(pos(bar, 2, SNARE));
}

fn expected(id: &str) -> BTreeSet<OnsetKey> {
    let mut set = BTreeSet::new();
    match id {
        SHORT => {
            groove(1, &mut set);
            groove(2, &mut set);
            groove_until(3, &mut set, 7);
            set.insert(pos(3, 6, SNARE));
            set.insert(pos(3, 7, SNARE));
            groove(4, &mut set);
        }
        TOM => {
            groove(1, &mut set);
            groove(2, &mut set);
            for i in [0u32, 2] {
                set.insert(pos(3, i, HAT));
            }
            for beat in [0u32, 2] {
                set.insert(pos(3, beat * 2, KICK));
            }
            set.insert(pos(3, 2, SNARE));
            for (i, n) in [(4, HIGH), (5, HIGH), (6, MID), (7, FLOOR)] {
                set.insert(pos(3, i, n));
            }
            groove(4, &mut set);
        }
        LONG => {
            for bar in [1, 2, 3, 5, 6, 8] {
                groove(bar, &mut set);
            }
            for beat in [0u32, 2] {
                set.insert(pos(4, beat * 2, KICK));
            }
            for (i, n) in [SNARE, SNARE, HIGH, HIGH, MID, MID, FLOOR, FLOOR]
                .iter()
                .enumerate()
            {
                set.insert(pos(4, i as u32, *n));
            }
            groove_until(7, &mut set, 4);
            // Single paradiddle R L R R L R L L in sixteenths on beats 3-4.
            for index in 8u32..16 {
                set.insert(pos16(7, index, SNARE));
            }
        }
        SHIFT => {
            groove(1, &mut set);
            groove_until(2, &mut set, 4);
            for i in 4..8 {
                set.insert(pos(2, i, SNARE));
            }
            groove(3, &mut set);
            groove(4, &mut set);
        }
        _ => panic!("unknown {id}"),
    }
    set
}

fn observed_for(ex: &Exercise, skip_tick_note: Option<(u64, u8)>) -> Vec<ObservedHit> {
    ex.hits
        .iter()
        .filter(|h| Some((h.tick, h.note)) != skip_tick_note)
        .map(|h| ObservedHit {
            timestamp_ms: h.beat * 1000.0,
            instrument: h.instrument,
            articulation: h.articulation,
            velocity: h.velocity,
            source: InputSource::Demo,
            raw_note: Some(h.note),
            raw_channel: Some(h.channel),
        })
        .collect()
}

#[test]
fn stage5_fill_studies_recover_inside_the_phrase_and_score_landings() {
    let manifest = manifest();
    let ids: Vec<String> = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect();
    let ids_ref: Vec<&str> = ids.iter().map(String::as_str).collect();
    let catalogue = profiles();
    validate_catalogue(&ids_ref, &catalogue.profiles).expect("profiles valid");

    for (id, bars, fill_bars, last_fill) in [
        (SHORT, 4u32, vec![3u32], (3u32, 7u32, 2u32, SNARE, 4u32)),
        (TOM, 4, vec![3], (3, 7, 2, FLOOR, 4)),
        (LONG, 8, vec![4, 7], (7, 15, 4, SNARE, 8)),
        (SHIFT, 4, vec![2], (2, 7, 2, SNARE, 3)),
    ] {
        let p = profile(id);
        validate_profile(&p).expect("profile valid");
        let ex = parsed(id);
        let ev = MusicalEvidence::from_exercise(&ex);
        assert_eq!(ev.key_set(), expected(id), "{id} reconstructed events");
        assert_eq!(
            reconcile_with_midi(&p, &ev),
            Vec::new(),
            "{id} profile reconciles"
        );
        if id == LONG {
            let attacks: Vec<_> = p
                .expected_attacks
                .iter()
                .filter(|a| a.event.bar == 7 && a.event.offset.denominator == 4)
                .collect();
            assert_eq!(
                attacks.len(),
                8,
                "bar 7 paradiddle has eight sixteenth strokes"
            );
            let sticking: Vec<String> = attacks
                .iter()
                .map(|a| {
                    p.limb_assignments
                        .iter()
                        .find(|l| l.event == a.event)
                        .map(|l| format!("{:?}", l.limb))
                        .unwrap_or_default()
                })
                .collect();
            assert_eq!(
                sticking,
                ["Rh", "Lh", "Rh", "Rh", "Lh", "Rh", "Lh", "Lh"],
                "single paradiddle sticking R L R R L R L L"
            );
        }
        assert_eq!((ex.meter_numerator, ex.meter_denominator), (4, 4));
        assert!((ex.tempo_bpm - 60.0).abs() < 0.01);
        assert_eq!(ex.end_tick, u64::from(bars) * bar_ticks(&ex));
        assert!(
            !ex.hits.iter().any(|h| h.note == 49),
            "{id} needs no crash cymbal"
        );

        // The last fill stroke is exact by tick and voice, and the next bar's
        // downbeat contains the continuing hat and kick pulse.
        let bt = bar_ticks(&ex);
        let last_tick = u64::from(last_fill.0 - 1) * bt
            + u64::from(last_fill.1) * bt / u64::from(last_fill.2 * 4);
        assert!(
            ex.hits
                .iter()
                .any(|h| h.tick == last_tick && h.note == last_fill.3),
            "{id} last fill stroke"
        );
        let landing_tick = u64::from(last_fill.4 - 1) * bt;
        assert!(
            ex.hits
                .iter()
                .any(|h| h.tick == landing_tick && h.note == HAT),
            "{id} landing hat"
        );
        assert!(
            ex.hits
                .iter()
                .any(|h| h.tick == landing_tick && h.note == KICK),
            "{id} landing kick"
        );
        // Every fill bar keeps kick 1 and 3.
        for fb in &fill_bars {
            for beat in [0u64, 2] {
                let tick = u64::from(fb - 1) * bt + beat * u64::from(ex.ticks_per_beat);
                assert!(
                    ex.hits.iter().any(|h| h.tick == tick && h.note == KICK),
                    "{id} fill bar {fb} kick pulse"
                );
            }
            // The bar after the fill is a complete groove bar within the pass.
            let after = fb + 1;
            let after_set: BTreeSet<OnsetKey> = ev
                .key_set()
                .into_iter()
                .filter(|k| k.bar == after)
                .collect();
            let mut expected_groove = BTreeSet::new();
            groove(after, &mut expected_groove);
            assert_eq!(
                after_set, expected_groove,
                "{id} complete groove bar {after} after fill"
            );
        }

        // A missed landing changes the canonical result.
        let perfect = score_session(&ex.hits, &observed_for(&ex, None), 60.0, 0.0, 0.0);
        assert_eq!(perfect.score, Some(100.0), "{id} perfect score");
        let missed = score_session(
            &ex.hits,
            &observed_for(&ex, Some((landing_tick, KICK))),
            60.0,
            0.0,
            0.0,
        );
        assert!(missed.missed >= 1, "{id} missed landing counted");
        assert!(
            missed.score.unwrap() < perfect.score.unwrap(),
            "{id} missed landing lowers score"
        );
        assert!(
            missed
                .results
                .iter()
                .any(|r| r.missed && r.instrument == rudiment_core::Instrument::Kick)
        );
    }

    // Stage map: golden interleaved order, G02 phrase revisits kept, no
    // duplicate primary IDs, equipment fallback declared.
    let map: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("stage-map.json")).unwrap(),
    )
    .unwrap();
    let stage5 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 5)
        .unwrap();
    let first: Vec<&str> = stage5["first_teaching_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let cons: Vec<&str> = stage5["consolidation_application_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(first, vec!["f17_groove_and_fill", SHORT]);
    assert_eq!(
        cons,
        vec![
            TOM,
            LONG,
            SHIFT,
            "g04_fill_transition_1bar",
            "g04_transition_two_bar_phrase"
        ]
    );
    let revisits: Vec<&str> = map["revisits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["stage"] == 5)
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert!(
        revisits.contains(&"g02_kick_phrase_alternating")
            && revisits.contains(&"g02_kick_phrase_pairing")
    );
    let mut primary = BTreeSet::new();
    for id in first.iter().chain(cons.iter()) {
        assert!(primary.insert(*id), "duplicate stage 5 primary {id}");
    }
    for id in [SHORT, TOM, LONG, SHIFT] {
        let entry = manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap();
        assert!(
            entry["metadata"]["equipment"]["fallback"]["note"]
                .as_str()
                .unwrap()
                .contains("practice pad"),
            "{id} fallback"
        );
    }
    // Prerequisite order follows the published stage order.
    let order: Vec<&str> = [SHORT, TOM, LONG, SHIFT].to_vec();
    for (i, id) in order.iter().enumerate() {
        let prereq = profile(id).progression_parent.unwrap();
        let prereq = if prereq == "f17_groove_and_fill" {
            "g03_ghost_groove_1and_3and"
        } else {
            prereq.as_str()
        };
        if let Some(j) = order.iter().position(|x| *x == prereq) {
            assert!(j < i, "{id} prerequisite {prereq} must precede it");
        }
    }
}
