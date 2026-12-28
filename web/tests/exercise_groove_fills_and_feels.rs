//! Independent musical checks for the G04/G05 groove stages 5-6 exercises (#480).
//!
//! Every expected event is reconstructed here from the musical brief, never
//! from the authored profile, and then reconciled with that profile and with
//! the tracked MIDI. Negative cases reconstruct deliberately wrong
//! alternatives and prove the reconstruction and profile join reject them:
//! a fill without the pulse, a missing bar-7 pickup, straight hats instead of
//! sixteenths, and straight eighths instead of a triplet shuffle.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, Limb};
use rudiment_core::authoring_validation::{
    MusicalEvidence, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::{Exercise, Hand, Instrument, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const FILL_1BAR: &str = "g04_fill_transition_1bar";
const FILL_2BAR: &str = "g04_transition_two_bar_phrase";
const SIXTEENTH: &str = "g05_sixteenth_funk_groove";
const SHUFFLE: &str = "g05_shuffle_groove_jazz";
const PARENT_F15: &str = "f15_basic_groove_eighths";
const PARENT_F16: &str = "f16_basic_groove_moving_kick";
const PARENT_GHOSTS: &str = "g03_ghost_groove_1and_3and";

const KICK: u8 = 36;
const SNARE: u8 = 38;
const HAT: u8 = 42;
const TOM1: u8 = 50;
const TOM2: u8 = 47;
const TOM3: u8 = 43;

const KICK_VEL: u8 = 90;
const TAP_VEL: u8 = 80;
const GHOST_VEL: u8 = 45;

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}

fn parsed(id: &str) -> Exercise {
    let data = std::fs::read(exercise_dir().join(format!("{id}.mid"))).expect("MIDI asset");
    parse_midi(&data, id, None).expect("MIDI parses")
}

fn evidence(id: &str) -> MusicalEvidence {
    MusicalEvidence::from_exercise(&parsed(id))
}

fn profiles() -> AuthoringCatalogue {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("authoring-profiles.json")).expect("profiles"),
    )
    .expect("valid profiles")
}

fn profile(id: &str) -> ExerciseAuthoringProfile {
    profiles()
        .profiles
        .into_iter()
        .find(|profile| profile.exercise_id == id)
        .unwrap_or_else(|| panic!("profile {id} exists"))
}

fn key(bar: u32, num: u64, den: u64, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(num, den),
        note,
        channel: 9,
    }
}

fn beats(offset: QuarterPosition) -> f64 {
    offset.numerator() as f64 / offset.denominator() as f64
}

/// The g03 ghost-note backbeat bar on the eighth grid.
fn ghost_bar(bar: u32) -> BTreeSet<OnsetKey> {
    let mut keys = BTreeSet::new();
    for eighth in 0..8u64 {
        keys.insert(key(bar, eighth, 2, HAT));
    }
    for beat in [0u64, 2] {
        keys.insert(key(bar, beat, 1, KICK));
    }
    for beat in [1u64, 3] {
        keys.insert(key(bar, beat, 1, SNARE));
    }
    for eighth in [1u64, 5] {
        keys.insert(key(bar, eighth, 2, SNARE));
    }
    keys
}

/// The one-bar descending snare/tom fill over the quarter hat and kick pulse.
fn descending_fill_bar(bar: u32) -> BTreeSet<OnsetKey> {
    let mut keys = BTreeSet::new();
    for beat in [0u64, 2] {
        keys.insert(key(bar, beat, 1, HAT));
        keys.insert(key(bar, beat, 1, KICK));
    }
    let voices = [SNARE, SNARE, TOM1, TOM1, TOM2, TOM2, TOM3, TOM3];
    for (eighth, note) in voices.into_iter().enumerate() {
        keys.insert(key(bar, eighth as u64, 2, note));
    }
    keys
}

/// Bar 7 of the two-bar transition: the steady hat and kick pulse with a
/// backbeat on 2 and a 3&, 4, 4& snare pickup.
fn pickup_bar(bar: u32) -> BTreeSet<OnsetKey> {
    let mut keys = BTreeSet::new();
    for eighth in 0..8u64 {
        keys.insert(key(bar, eighth, 2, HAT));
    }
    for beat in [0u64, 2] {
        keys.insert(key(bar, beat, 1, KICK));
    }
    keys.insert(key(bar, 1, 1, SNARE));
    for eighth in [5u64, 6, 7] {
        keys.insert(key(bar, eighth, 2, SNARE));
    }
    keys
}

/// Bar 8 of the two-bar transition: descending tom fill with a snare lead-in.
fn resolution_fill_bar(bar: u32) -> BTreeSet<OnsetKey> {
    let mut keys = BTreeSet::new();
    for beat in [0u64, 2] {
        keys.insert(key(bar, beat, 1, HAT));
        keys.insert(key(bar, beat, 1, KICK));
    }
    let voices = [SNARE, SNARE, SNARE, TOM1, TOM1, TOM2, TOM3, TOM3];
    for (eighth, note) in voices.into_iter().enumerate() {
        keys.insert(key(bar, eighth as u64, 2, note));
    }
    keys
}

fn expected_fill_1bar() -> BTreeSet<OnsetKey> {
    (1..=8)
        .flat_map(|bar| {
            if bar == 4 || bar == 8 {
                descending_fill_bar(bar)
            } else {
                ghost_bar(bar)
            }
        })
        .collect()
}

fn expected_fill_2bar() -> BTreeSet<OnsetKey> {
    (1..=8)
        .flat_map(|bar| match bar {
            4 => descending_fill_bar(bar),
            7 => pickup_bar(bar),
            8 => resolution_fill_bar(bar),
            _ => ghost_bar(bar),
        })
        .collect()
}

/// f16's moving kick and backbeat on a continuous sixteenth closed-hat grid.
fn expected_sixteenth() -> BTreeSet<OnsetKey> {
    (1..=8)
        .flat_map(|bar| {
            let mut keys: BTreeSet<OnsetKey> = (0..16u64)
                .map(|sixteenth| key(bar, sixteenth, 4, HAT))
                .collect();
            for beat in [0u64, 3, 4, 7] {
                keys.insert(key(bar, beat, 2, KICK));
            }
            for beat in [1u64, 3] {
                keys.insert(key(bar, beat, 1, SNARE));
            }
            keys
        })
        .collect()
}

/// f15's kick and backbeat with long-short triplet hats at two-thirds of each beat.
fn expected_shuffle() -> BTreeSet<OnsetKey> {
    (1..=8)
        .flat_map(|bar| {
            let mut keys = BTreeSet::new();
            for beat in 0..4u64 {
                keys.insert(key(bar, beat * 3, 3, HAT));
                keys.insert(key(bar, beat * 3 + 2, 3, HAT));
            }
            for beat in [0u64, 2] {
                keys.insert(key(bar, beat, 1, KICK));
            }
            for beat in [1u64, 3] {
                keys.insert(key(bar, beat, 1, SNARE));
            }
            keys
        })
        .collect()
}

fn assert_entry(id: &str, expected: &BTreeSet<OnsetKey>, grid: u64) {
    let exercise = parsed(id);
    let musical = evidence(id);
    let profiled = profile(id);

    assert_eq!(musical.key_set(), *expected, "{id} reconstructed events");
    assert_eq!(
        reconcile_with_midi(&profiled, &musical),
        Vec::new(),
        "{id} profile reconciles with its MIDI"
    );
    assert_eq!(
        (exercise.meter_numerator, exercise.meter_denominator),
        (4, 4)
    );
    assert!((exercise.tempo_bpm - 60.0).abs() < 0.01);
    assert_eq!(
        exercise.end_tick,
        8 * 4 * u64::from(exercise.ticks_per_beat)
    );
    assert_eq!(profiled.grid.subdivisions_per_beat as u64, grid);
    assert_eq!(profiled.expected_attacks.len(), expected.len());
    assert_eq!(profiled.limb_assignments.len(), expected.len());

    let mut ghosts = 0;
    for hit in &exercise.hits {
        match hit.instrument {
            Instrument::Kick => {
                assert_eq!(hit.velocity, KICK_VEL, "{id} kick velocity");
                assert_eq!(hit.hand, Hand::Unknown, "{id} kick is a foot stroke");
            }
            Instrument::ClosedHat => {
                assert_eq!(hit.velocity, TAP_VEL, "{id} hat velocity");
                assert_eq!(hit.hand, Hand::R, "{id} hat is the right hand");
            }
            Instrument::Snare | Instrument::Tom1 | Instrument::Tom2 | Instrument::Tom3 => {
                if hit.velocity == GHOST_VEL {
                    ghosts += 1;
                    assert_eq!(
                        hit.instrument,
                        Instrument::Snare,
                        "{id} ghosts are on snare"
                    );
                    assert_eq!(hit.hand, Hand::L, "{id} ghost is the left hand");
                } else {
                    assert_eq!(hit.velocity, TAP_VEL, "{id} tap velocity");
                }
            }
            other => panic!("{id} has unexpected instrument {other:?}"),
        }
    }
    assert_eq!(
        ghosts,
        match id {
            FILL_1BAR => 12,
            FILL_2BAR => 10,
            _ => 0,
        },
        "{id} ghost count"
    );

    // Every event resolves exactly once to the limb its MIDI hand label
    // declares, and simultaneous strokes never share a limb.
    let hands: std::collections::BTreeMap<(i64, u8), Hand> = exercise
        .hits
        .iter()
        .map(|hit| ((hit.beat * 1000.0).round() as i64, hit.note, hit.hand))
        .map(|(beat, note, hand)| ((beat, note), hand))
        .collect();
    let mut seen = BTreeSet::new();
    let mut simultaneous: std::collections::BTreeMap<(u32, i64), Vec<Limb>> =
        std::collections::BTreeMap::new();
    for assignment in &profiled.limb_assignments {
        assert!(
            seen.insert(assignment.event.clone()),
            "{id} duplicate limb assignment"
        );
        let offset_beats = assignment.event.offset.to_beats();
        let beat =
            (offset_beats * 1000.0).round() as i64 + i64::from(assignment.event.bar - 1) * 4000;
        let hand = hands[&(beat, assignment.event.note)];
        let expected_limb = match hand {
            Hand::Unknown => Limb::Rf,
            Hand::R => Limb::Rh,
            Hand::L => Limb::Lh,
        };
        assert_eq!(
            assignment.limb, expected_limb,
            "{id} limb for {:?}",
            assignment.event
        );
        simultaneous
            .entry((assignment.event.bar, (offset_beats * 1000.0).round() as i64))
            .or_default()
            .push(assignment.limb);
    }
    assert_eq!(seen.len(), expected.len(), "{id} covers every event");
    for (position, limbs) in simultaneous {
        let unique: BTreeSet<Limb> = limbs.iter().copied().collect();
        assert_eq!(unique.len(), limbs.len(), "{id} limb clash at {position:?}");
    }

    // Profile attack lines and reading selector agree with the brief.
    let reading: BTreeSet<OnsetKey> = profiled
        .reading_event_selector
        .events
        .iter()
        .map(|event| {
            key(
                event.bar,
                u64::from(event.offset.numerator),
                u64::from(event.offset.denominator),
                event.note,
            )
        })
        .collect();
    let expected_reading: BTreeSet<OnsetKey> = expected
        .iter()
        .copied()
        .filter(|event| event.note != HAT && event.note != KICK)
        .collect();
    assert_eq!(reading, expected_reading, "{id} reading line selector");
}

#[test]
fn all_four_exercises_reconstruct_and_reconcile() {
    assert_entry(FILL_1BAR, &expected_fill_1bar(), 2);
    assert_entry(FILL_2BAR, &expected_fill_2bar(), 2);
    assert_entry(SIXTEENTH, &expected_sixteenth(), 4);
    assert_entry(SHUFFLE, &expected_shuffle(), 3);
}

#[test]
fn one_dimension_edits_recover_their_parents_and_preserve_the_pulse() {
    let ghost_parent = evidence(PARENT_GHOSTS).key_set();
    let fill_1 = evidence(FILL_1BAR).key_set();
    let fill_2 = evidence(FILL_2BAR).key_set();

    // Restoring the groove bar in bars 4 and 8 recovers g03 exactly.
    let restored: BTreeSet<OnsetKey> = (1..=8)
        .flat_map(|bar| {
            if bar == 4 || bar == 8 {
                ghost_bar(bar)
            } else {
                fill_1
                    .iter()
                    .copied()
                    .filter(|event| event.bar == bar)
                    .collect::<BTreeSet<_>>()
            }
        })
        .collect();
    assert_eq!(restored, ghost_parent, "A minus its two fill bars is g03");
    assert_ne!(fill_1, ghost_parent, "A is a distinct musical exercise");
    assert_ne!(fill_2, fill_1, "B is a distinct musical exercise");

    // Both fill bars keep the kick on 1 and 3 and the quarter hat pulse.
    for bar in [4u32, 8] {
        for beat in [0u64, 2] {
            assert!(fill_1.contains(&key(bar, beat, 1, KICK)));
            assert!(fill_1.contains(&key(bar, beat, 1, HAT)));
        }
    }
    // The two-bar transition keeps the kick pulse in bars 7 and 8 too.
    for bar in [7u32, 8] {
        for beat in [0u64, 2] {
            assert!(fill_2.contains(&key(bar, beat, 1, KICK)));
        }
    }

    // Sixteenth hats and swung triplet hats are the single grid change from
    // their parents; kick and snare onsets are identical.
    let kick_and_snare = |keys: &BTreeSet<OnsetKey>| -> BTreeSet<OnsetKey> {
        keys.iter()
            .copied()
            .filter(|event| event.note != HAT)
            .collect()
    };
    assert_eq!(
        kick_and_snare(&evidence(SIXTEENTH).key_set()),
        kick_and_snare(&evidence(PARENT_F16).key_set()),
        "the sixteenth study keeps f16's kick and backbeat"
    );
    assert_eq!(
        kick_and_snare(&evidence(SHUFFLE).key_set()),
        kick_and_snare(&evidence(PARENT_F15).key_set()),
        "the shuffle keeps f15's kick and backbeat"
    );
}

#[test]
fn deliberately_wrong_alternatives_are_rejected() {
    // 1. A fill that drops the kick pulse in bar 4: same descending tom line,
    //    but the groove pulse is gone.
    let mut no_kick = evidence(FILL_1BAR);
    no_kick
        .onsets
        .retain(|onset| !(onset.bar == 4 && onset.note == KICK));
    assert!(
        !reconcile_with_midi(&profile(FILL_1BAR), &no_kick).is_empty(),
        "a fill without the kick pulse is rejected"
    );

    // 2. B without its bar-7 snare pickup: the onset set no longer matches the
    //    two-bar transition.
    let mut no_pickup = evidence(FILL_2BAR);
    no_pickup.onsets.retain(|onset| {
        !(onset.bar == 7
            && onset.note == SNARE
            && matches!(
                beats(onset.offset),
                beats if (beats - 2.5).abs() < 1e-6
                    || (beats - 3.0).abs() < 1e-6
                    || (beats - 3.5).abs() < 1e-6
            ))
    });
    assert_ne!(
        no_pickup.key_set(),
        expected_fill_2bar(),
        "the pickup is missing"
    );
    assert!(
        !reconcile_with_midi(&profile(FILL_2BAR), &no_pickup).is_empty(),
        "a missing pickup is rejected"
    );

    // 3. Straight-eighth hats instead of continuous sixteenths: the kick and
    //    backbeat are right, but the subdivision is not.
    let mut straight_hats = evidence(SIXTEENTH);
    straight_hats
        .onsets
        .retain(|onset| onset.note != HAT || (beats(onset.offset) * 2.0).fract() < 1e-6);
    assert_ne!(
        straight_hats.key_set(),
        expected_sixteenth(),
        "the sixteenth hats are gone"
    );
    assert!(
        !reconcile_with_midi(&profile(SIXTEENTH), &straight_hats).is_empty(),
        "straight-eighth hats are rejected"
    );

    // 4. Straight eighths instead of the 2/3-beat triplet shuffle: the
    //    offbeat hat lands at 1/2 instead of 2/3 of each beat.
    let mut straight_shuffle = evidence(SHUFFLE);
    for onset in &mut straight_shuffle.onsets {
        if onset.note == HAT && (beats(onset.offset) % 1.0 - 2.0 / 3.0).abs() < 1e-6 {
            let beat = beats(onset.offset).floor() as u64;
            onset.offset = QuarterPosition::new(beat * 2 + 1, 2);
        }
    }
    assert_ne!(
        straight_shuffle.key_set(),
        expected_shuffle(),
        "the swung hats moved to 1/2"
    );
    assert!(
        !reconcile_with_midi(&profile(SHUFFLE), &straight_shuffle).is_empty(),
        "straight eighths are rejected"
    );
}
