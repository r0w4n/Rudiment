//! Independent event-set checks for the Z04d stage 6 independent-foot studies (#723).
//!
//! The four studies are reconstructed from their musical brief as literal
//! quarter/eighth events, never from the authored profile. They verify fixed
//! cycles, the transferred L03 reading line, omissions, simultaneous and
//! separated RF/LF attacks, explicit limb assignments, equipment and pad
//! guidance, and that mutations collapsing the new foot limb are rejected.

use rudiment_core::authoring::{
    AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb, LineRole, Meter,
    validate_catalogue, validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::{Articulation, Exercise, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const CHANGED: &str = "l04_changed_cycle_reading";
const TRANSFER: &str = "l04_reading_foot_transfer";
const PEDAL: &str = "l04_pedal_foot_independence";
const PHRASE: &str = "l04_phrase_pedal_consolidation";
const HAT: u8 = 42;
const KICK: u8 = 36;
const SNARE: u8 = 38;
const PEDAL_HAT: u8 = 44;
const L03_READING: [&[u32]; 4] = [&[0, 1, 2], &[0, 1, 2, 3], &[0, 2, 3], &[0, 1, 2, 3]];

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
fn key(bar: u32, offset: QuarterPosition, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset,
        note,
        channel: 9,
    }
}
fn quarter(bar: u32, beat: u32, note: u8) -> OnsetKey {
    key(bar, QuarterPosition::new(u64::from(beat), 1), note)
}
fn eighth(bar: u32, position: u32, note: u8) -> OnsetKey {
    key(bar, QuarterPosition::new(u64::from(position), 2), note)
}
fn expected_set(id: &str) -> BTreeSet<OnsetKey> {
    let mut set = BTreeSet::new();
    let hands = |set: &mut BTreeSet<OnsetKey>, bar: u32| {
        for beat in 0..4 {
            set.insert(quarter(bar, beat, HAT));
        }
        set.insert(quarter(bar, 1, SNARE));
        set.insert(quarter(bar, 3, SNARE));
    };
    match id {
        CHANGED => {
            for bar in 1..=4 {
                for beat in 0..4 {
                    set.insert(quarter(bar, beat, KICK));
                }
                for (num, den) in [(1, 2), (1, 1), (5, 2), (3, 1)] {
                    set.insert(key(bar, QuarterPosition::new(num, den), HAT));
                }
                for &beat in L03_READING[(bar - 1) as usize] {
                    set.insert(quarter(bar, beat, SNARE));
                }
            }
        }
        TRANSFER => {
            for bar in 1..=4 {
                hands(&mut set, bar);
                for &beat in L03_READING[(bar - 1) as usize] {
                    set.insert(quarter(bar, beat, KICK));
                }
            }
        }
        PEDAL => {
            for bar in 1..=4 {
                hands(&mut set, bar);
                if bar % 2 == 1 {
                    for beat in [0, 1, 2] {
                        set.insert(quarter(bar, beat, KICK));
                    }
                    set.insert(eighth(bar, 1, PEDAL_HAT));
                    set.insert(eighth(bar, 5, PEDAL_HAT));
                } else {
                    for beat in 0..4 {
                        set.insert(quarter(bar, beat, KICK));
                    }
                    set.insert(quarter(bar, 1, PEDAL_HAT));
                    set.insert(quarter(bar, 3, PEDAL_HAT));
                }
            }
        }
        PHRASE => {
            for bar in 1..=8 {
                hands(&mut set, bar);
                let (kicks, pedals): (Vec<u32>, Vec<(u32, u32)>) = match bar {
                    1 | 3 => (vec![0, 1, 2], vec![(1, 2), (5, 2)]),
                    2 | 4 => (vec![0, 1, 2, 3], vec![(1, 1), (3, 1)]),
                    5 => (vec![0, 1, 2, 3], vec![(1, 2), (5, 2)]),
                    6 => (vec![0, 1, 2], vec![(1, 1), (2, 1)]),
                    7 => (vec![0, 2, 3], vec![(1, 2), (5, 2)]),
                    _ => (vec![0, 1, 2, 3], vec![(1, 1), (3, 1)]),
                };
                for beat in kicks {
                    set.insert(quarter(bar, beat, KICK));
                }
                for (num, den) in pedals {
                    set.insert(key(
                        bar,
                        QuarterPosition::new(u64::from(num), u64::from(den)),
                        PEDAL_HAT,
                    ));
                }
            }
        }
        _ => panic!("unknown {id}"),
    }
    set
}
fn onset_from_attack(attack: &rudiment_core::authoring::ExpectedAttack, meter: Meter) -> OnsetKey {
    key(
        attack.event.bar,
        QuarterPosition::from_beat_offset(attack.event.offset, meter),
        attack.event.note,
    )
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

#[test]
fn stage6_independent_foot_studies_match_brief_and_reject_collapsed_limb_mutations() {
    let manifest = manifest();
    let catalogue = profiles();
    let ids: Vec<&str> = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        catalogue
            .profiles
            .iter()
            .filter(|p| p.exercise_id.starts_with("l04_") && p.role != LearningRole::Assessment)
            .count(),
        4
    );
    validate_catalogue(&ids, &catalogue.profiles).expect("catalogue profiles validate");

    for id in [CHANGED, TRANSFER, PEDAL, PHRASE] {
        let p = profile(id);
        validate_profile(&p).expect("profile valid");
        let ex = parsed(id);
        let evidence = MusicalEvidence::from_exercise(&ex);
        assert_eq!(
            reconcile_with_midi(&p, &evidence),
            Vec::new(),
            "{id} profile reconciles with MIDI"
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
        let reading_events: BTreeSet<OnsetKey> = p
            .expected_attacks
            .iter()
            .filter(|attack| attack.line == LineRole::Reading)
            .map(|attack| onset_from_attack(attack, p.meter))
            .collect();
        for silence in &p.expected_silences {
            let offset = QuarterPosition::from_beat_offset(silence.offset, p.meter);
            assert!(
                !reading_events
                    .iter()
                    .any(|k| k.bar == silence.bar && k.offset == offset),
                "{id} silence overlaps a reading attack"
            );
        }
        let entry = manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap();
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            expected_set(id).len()
        );
        assert_eq!(entry["sha256"].as_str().unwrap(), ex.content_hash);
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        let fallback = &entry["metadata"]["equipment"]["fallback"];
        assert!(
            fallback["note"].as_str().unwrap().contains("practice pad"),
            "{id} pad guidance"
        );
        let expected_gear = if id == TRANSFER {
            serde_json::json!(["practice-pad", "hi-hat-pedal"])
        } else {
            serde_json::json!(["practice-pad"])
        };
        assert_eq!(fallback["equipment"], expected_gear, "{id} fallback gear");
    }

    // A: the L03 reading line is reused unchanged and its fixed hat cycle has
    // at least one hat attack away from every kick quarter.
    let a = profile(CHANGED);
    let l03 = profile("l03_three_limb_system");
    let l03_reading: BTreeSet<OnsetKey> = l03
        .expected_attacks
        .iter()
        .filter(|a| a.line == LineRole::Reading)
        .map(|a| onset_from_attack(a, l03.meter))
        .collect();
    let a_reading: BTreeSet<OnsetKey> = a
        .expected_attacks
        .iter()
        .filter(|attack| attack.line == LineRole::Reading)
        .map(|attack| onset_from_attack(attack, a.meter))
        .collect();
    assert_eq!(
        a_reading, l03_reading,
        "A reuses the complete L03 reading line"
    );
    let kick_ticks: BTreeSet<(u32, QuarterPosition)> = expected_set(CHANGED)
        .into_iter()
        .filter(|k| k.note == KICK)
        .map(|k| (k.bar, k.offset))
        .collect();
    let hat_ticks: BTreeSet<(u32, QuarterPosition)> = expected_set(CHANGED)
        .into_iter()
        .filter(|k| k.note == HAT)
        .map(|k| (k.bar, k.offset))
        .collect();
    assert!(
        hat_ticks.difference(&kick_ticks).count() >= 8,
        "A has offbeat hat attacks away from the kick"
    );
    assert!(
        a.fixed_limbs
            .iter()
            .all(|l| matches!(l, Limb::Rf | Limb::Rh))
    );
    for hit in &a_reading {
        assert_eq!(limb_for(&a, hit), Some("LH"), "A reading attacks are LH");
    }

    // B: the same L03 reading line is transferred to RF under fixed hand cycles.
    let b = profile(TRANSFER);
    let b_reading: BTreeSet<OnsetKey> = b
        .expected_attacks
        .iter()
        .filter(|attack| attack.line == LineRole::Reading)
        .map(|attack| onset_from_attack(attack, b.meter))
        .collect();
    let l03_rhythm: BTreeSet<(u32, QuarterPosition)> =
        l03_reading.iter().map(|k| (k.bar, k.offset)).collect();
    let b_rhythm: BTreeSet<(u32, QuarterPosition)> =
        b_reading.iter().map(|k| (k.bar, k.offset)).collect();
    assert_eq!(
        b_rhythm, l03_rhythm,
        "B transfers the same L03 rhythm to the foot"
    );
    assert!(b_reading.iter().all(|k| k.note == KICK));
    for bar in 1..=4u32 {
        for beat in 0..4 {
            assert_eq!(limb_for(&b, &quarter(bar, beat, HAT)), Some("RH"));
        }
        for beat in [1, 3] {
            assert_eq!(limb_for(&b, &quarter(bar, beat, SNARE)), Some("LH"));
        }
        for &beat in L03_READING[(bar - 1) as usize] {
            assert_eq!(limb_for(&b, &quarter(bar, beat, KICK)), Some("RF"));
        }
    }
    let transfer_entry = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == TRANSFER)
        .unwrap();
    assert_eq!(
        transfer_entry["metadata"]["equipment"]["fallback"]["equipment"],
        serde_json::json!(["practice-pad", "hi-hat-pedal"])
    );

    // C/D: LF pedal-only offbeats are separated from RF kicks, and on-beat
    // pedal events are simultaneous foot attacks; all LF/RF assignments are explicit.
    let c = profile(PEDAL);
    let d = profile(PHRASE);
    for (p, label) in [(&c, "C"), (&d, "D")] {
        let pedal_events: Vec<_> = p
            .limb_assignments
            .iter()
            .filter(|l| l.limb == Limb::Lf)
            .collect();
        assert!(!pedal_events.is_empty(), "{label} declares LF pedal events");
        assert!(
            pedal_events.iter().all(|l| l.event.note == PEDAL_HAT),
            "{label} LF assignments are pedal hi-hat only"
        );
        for l in &p.limb_assignments {
            match l.limb {
                Limb::Rf => assert_eq!(l.event.note, KICK),
                Limb::Lf => assert_eq!(l.event.note, PEDAL_HAT),
                Limb::Lh => assert_eq!(l.event.note, SNARE),
                Limb::Rh => assert_eq!(l.event.note, HAT),
            }
        }
    }
    let c_set = expected_set(PEDAL);
    let pedal_only_bar1: Vec<&OnsetKey> = c_set
        .iter()
        .filter(|k| k.bar == 1 && k.note == PEDAL_HAT)
        .collect();
    assert_eq!(pedal_only_bar1.len(), 2);
    for pedal in pedal_only_bar1 {
        assert_eq!(limb_for(&c, pedal), Some("LF"));
        assert!(
            !c_set
                .iter()
                .any(|k| k.bar == pedal.bar && k.offset == pedal.offset && k.note != PEDAL_HAT),
            "C odd-bar pedal is a pedal-only event at {pedal:?}"
        );
    }
    for beat in [1, 3] {
        let pedal = quarter(2, beat, PEDAL_HAT);
        let kick = quarter(2, beat, KICK);
        assert!(c_set.contains(&pedal) && c_set.contains(&kick));
        assert_eq!(limb_for(&c, &pedal), Some("LF"));
        assert_eq!(limb_for(&c, &kick), Some("RF"));
        assert_eq!(
            pedal.offset, kick.offset,
            "simultaneous foot attacks in bar 2"
        );
    }
    let d_set = expected_set(PHRASE);
    let offbeat_pedal = eighth(5, 1, PEDAL_HAT);
    assert_eq!(limb_for(&d, &offbeat_pedal), Some("LF"));
    assert!(
        !d_set
            .iter()
            .any(|k| k.bar == 5 && k.offset == offbeat_pedal.offset && k.note != PEDAL_HAT)
    );
    let simultaneous_pedal = quarter(6, 2, PEDAL_HAT);
    let simultaneous_kick = quarter(6, 2, KICK);
    assert!(d_set.contains(&simultaneous_pedal) && d_set.contains(&simultaneous_kick));
    assert_eq!(limb_for(&d, &simultaneous_pedal), Some("LF"));
    assert_eq!(limb_for(&d, &simultaneous_kick), Some("RF"));
    let reading_d: Vec<_> = d
        .expected_attacks
        .iter()
        .filter(|a| a.line == LineRole::Reading)
        .collect();
    assert_eq!(reading_d.len(), 28, "D reading kicks across the eight bars");
    let silences_d: BTreeSet<u32> = d.expected_silences.iter().map(|s| s.bar).collect();
    assert_eq!(silences_d, BTreeSet::from([1, 3, 6, 7]));

    // Failing mutations:
    // 1. Replace the new LF pedal-only event with a second RF kick on an
    //    existing kick tick: validation rejects the duplicate expected event.
    let mut collapsed = c.clone();
    let pedal_event = collapsed
        .expected_attacks
        .iter_mut()
        .find(|a| {
            a.event.bar == 1
                && a.event.note == PEDAL_HAT
                && a.event.offset.numerator == 1
                && a.event.offset.denominator == 2
        })
        .unwrap();
    pedal_event.event.offset = rudiment_core::authoring::BeatOffset::new(1, 1);
    pedal_event.event.note = KICK;
    let errors = validate_profile(&collapsed).expect_err("duplicate RF kick mutation must fail");
    assert!(errors.iter().any(|e| matches!(
        e,
        rudiment_core::authoring::AuthoringError::DuplicateExpectedEvent { .. }
    )));
    // 2. Assign that LF pedal-only event to RH: a foot instrument on a hand limb fails.
    let ex = parsed(PEDAL);
    let evidence = MusicalEvidence::from_exercise(&ex);
    let mut wrong_limb = c.clone();
    let assignment = wrong_limb
        .limb_assignments
        .iter_mut()
        .find(|l| {
            l.event.bar == 1
                && l.event.note == PEDAL_HAT
                && l.event.offset.numerator == 1
                && l.event.offset.denominator == 2
        })
        .unwrap();
    assignment.limb = Limb::Rh;
    assert!(
        !reconcile_with_midi(&wrong_limb, &evidence).is_empty(),
        "hand limb mutation must fail reconciliation"
    );
    // 3. Collapse the parsed brief by dropping the pedal-only attacks: the
    //    profile reconciliation no longer matches the MIDI evidence.
    let mut partial = evidence.clone();
    partial
        .onsets
        .retain(|o| o.note != PEDAL_HAT || o.offset == QuarterPosition::new(1, 1));
    assert!(!reconcile_with_midi(&c, &partial).is_empty());
    // Pedal hi-hat articulation is pedal (GM 44) and remains a cymbal voice.
    assert_eq!(
        ex.hits
            .iter()
            .filter(|h| h.note == PEDAL_HAT && h.articulation == Articulation::Pedal)
            .count(),
        8
    );

    // Stage map publication and prerequisite order.
    let map: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("stage-map.json")).unwrap(),
    )
    .unwrap();
    let stage6 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 6)
        .unwrap();
    let first: Vec<&str> = stage6["first_teaching_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let cons: Vec<&str> = stage6["consolidation_application_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        first,
        vec![
            "w06_beginner_coordination_pyramid",
            "l03_three_limb_system",
            TRANSFER,
            PEDAL
        ]
    );
    assert_eq!(
        cons,
        vec![
            CHANGED,
            PHRASE,
            "w07_full_coordination_pyramid",
            "w08_advanced_coordination_pyramid",
            "l03_three_limb_system_offbeat"
        ]
    );
    let mut primary = BTreeSet::new();
    for id in first.iter().chain(cons.iter()) {
        assert!(primary.insert(*id), "duplicate stage 6 primary {id}");
    }
    let assignment_order: Vec<&str> = map["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["stage"] == 6)
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    let all_profiles = profiles();
    for (i, id) in assignment_order.iter().enumerate() {
        if let Some(parent) = all_profiles
            .profiles
            .iter()
            .find(|p| p.exercise_id == *id)
            .and_then(|p| p.progression_parent.as_deref())
            && let Some(j) = assignment_order.iter().position(|x| *x == parent)
        {
            assert!(j < i, "{id} parent {parent} must precede it");
        }
    }
    // Stage 6's l03 revisit moved to a spaced stage-7 return; g04 recovery
    // stays a stage-6 revisit.
    let revisits: Vec<(&str, u64)> = map["revisits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["id"].as_str().unwrap(), r["stage"].as_u64().unwrap()))
        .collect();
    assert!(revisits.contains(&("l03_three_limb_system", 7)));
    assert!(revisits.contains(&("g04_fill_transition_1bar", 6)));
    assert!(!revisits.contains(&("l03_three_limb_system", 6)));
}
