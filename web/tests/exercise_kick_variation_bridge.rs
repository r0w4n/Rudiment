//! Independent musical checks for the G01 kick-variation bridge (issue #576).
//!
//! A extends f15 by one kick on 2& in every bar. B then moves the beat-3 kick
//! to 3& in every bar, keeping the coincident closed hat. Both one-bar kick
//! patterns are reconstructed here from the musical brief as eighth-grid
//! positions, never from the authored profile, and every hat and backbeat is
//! compared with f15 exactly.
//!
//! Negative cases reconstruct deliberately wrong alternatives and show that
//! the checks reject them: B keeping the kick on 3, B losing the hat on 3&, A
//! reusing f16, and a profile that mis-assigns a kick or drops an expected
//! event.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, Limb};
use rudiment_core::authoring_validation::{
    OnsetKey, QuarterPosition, reconcile_with_midi, shortest_bar_period,
};
use rudiment_core::{Exercise, Hand, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "g01_kick_variation_bridge";
const ENTRY_B: &str = "g01_kick_variation_bridge_displaced";
const PARENT_F15: &str = "f15_basic_groove_eighths";
const DENSER_F16: &str = "f16_basic_groove_moving_kick";

const KICK: u8 = 36;
const SNARE: u8 = 38;
const HAT: u8 = 42;

/// f15's one-bar kick pattern: 1 and 3.
const KICK_F15: &[u32] = &[0, 4];
/// A: f15 plus the kick on 2& (eighth position 3).
const KICK_A: &[u32] = &[0, 3, 4];
/// B: A with the beat-3 kick moved to 3& (eighth position 5).
const KICK_B: &[u32] = &[0, 3, 5];

/// The closed-hat eighth grid: positions 0..7.
const HATS: &[u32] = &[0, 1, 2, 3, 4, 5, 6, 7];
/// The snare backbeat on 2 and 4.
const BACKBEATS: &[u32] = &[2, 6];

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}

fn manifest() -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("manifest.json")).expect("manifest"),
    )
    .expect("valid manifest")
}

fn manifest_entry(id: &str) -> serde_json::Value {
    manifest()["exercises"]
        .as_array()
        .expect("exercises")
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("manifest entry {id} exists"))
        .clone()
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

fn midi_for(id: &str) -> Vec<u8> {
    let entry = manifest_entry(id);
    let file = entry["asset_path"]
        .as_str()
        .expect("asset path")
        .rsplit('/')
        .next()
        .expect("file name");
    std::fs::read(exercise_dir().join(file)).expect("MIDI asset")
}

fn parsed(id: &str) -> Exercise {
    parse_midi(&midi_for(id), id, None).expect("MIDI parses")
}

/// An eighth-grid position: `eighths` counts half-beats from the bar start.
fn position(bar: u32, eighths: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighths), 2),
        note,
        channel: 9,
    }
}

/// One complete eight-bar performance reconstructed from a one-bar brief.
fn full_set(kick: &[u32]) -> BTreeSet<OnsetKey> {
    (1..=8)
        .flat_map(|bar| {
            HATS.iter()
                .map(move |eighth| position(bar, *eighth, HAT))
                .chain(
                    BACKBEATS
                        .iter()
                        .map(move |eighth| position(bar, *eighth, SNARE)),
                )
                .chain(kick.iter().map(move |eighth| position(bar, *eighth, KICK)))
        })
        .collect()
}

fn note_positions(keys: &BTreeSet<OnsetKey>, note: u8) -> BTreeSet<(u32, QuarterPosition)> {
    keys.iter()
        .filter(|key| key.note == note)
        .map(|key| (key.bar, key.offset))
        .collect()
}

fn positions(keys: &[OnsetKey]) -> BTreeSet<(u32, QuarterPosition)> {
    keys.iter().map(|key| (key.bar, key.offset)).collect()
}

fn assert_entry(id: &str, kick: &[u32]) {
    let exercise = parsed(id);
    let evidence = rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&exercise);

    // Independent reconstruction of every event, then the profile join.
    assert_eq!(
        evidence.key_set(),
        full_set(kick),
        "{id} parsed events do not match the brief"
    );
    assert_eq!(
        reconcile_with_midi(&profile(id), &evidence),
        Vec::new(),
        "{id} profile reconciles with its MIDI"
    );

    let keys = evidence.key_set();
    let count = |note: u8| keys.iter().filter(|key| key.note == note).count();
    assert_eq!(count(KICK), 24, "{id} has 24 kicks");
    assert_eq!(count(HAT), 64, "{id} has 64 hats");
    assert_eq!(count(SNARE), 16, "{id} has 16 backbeats");

    // Each voice is an unchanged one-bar cycle repeated eight times.
    for note in [KICK, HAT, SNARE] {
        let voice: Vec<OnsetKey> = keys
            .iter()
            .copied()
            .filter(|key| key.note == note)
            .collect();
        assert_eq!(
            shortest_bar_period(&voice),
            Some(1),
            "{id} note {note} cycle"
        );
    }
    let kick_keys: Vec<OnsetKey> = keys
        .iter()
        .copied()
        .filter(|key| key.note == KICK)
        .collect();
    assert_eq!(
        positions(&kick_keys),
        (1..=8)
            .flat_map(|bar| kick
                .iter()
                .map(move |eighth| (bar, QuarterPosition::new(u64::from(*eighth), 2))))
            .collect::<BTreeSet<_>>()
    );

    // Eight 4/4 bars at 60 BPM with the exact instrument layers and velocities.
    assert_eq!(
        exercise.end_tick,
        8 * 4 * u64::from(exercise.ticks_per_beat)
    );
    assert!(
        (exercise.tempo_bpm - 60.0).abs() < 0.01,
        "{id} is at 60 BPM"
    );
    assert_eq!(
        (exercise.meter_numerator, exercise.meter_denominator),
        (4, 4)
    );
    for hit in &exercise.hits {
        match hit.note {
            KICK => {
                assert_eq!(hit.velocity, 90, "{id} kick velocity");
                assert_eq!(hit.hand, Hand::Unknown, "{id} kick carries a foot marker");
            }
            SNARE => {
                assert_eq!(hit.velocity, 80, "{id} snare velocity");
                assert_eq!(hit.hand, Hand::L, "{id} snare is the left hand");
            }
            HAT => {
                assert_eq!(hit.velocity, 80, "{id} hat velocity");
                assert_eq!(hit.hand, Hand::R, "{id} hat is the right hand");
            }
            note => panic!("{id} has unexpected note {note}"),
        }
    }

    // The profile resolves every event to one limb: kick RF, snare LH, hat RH.
    let profile = profile(id);
    for assignment in &profile.limb_assignments {
        let expected = match assignment.event.note {
            KICK => Limb::Rf,
            SNARE => Limb::Lh,
            HAT => Limb::Rh,
            note => panic!("unexpected note {note}"),
        };
        assert_eq!(
            assignment.limb, expected,
            "{id} limb for {}",
            assignment.event.note
        );
    }
}

#[test]
fn both_bridge_entries_reconstruct_and_reconcile() {
    assert_entry(ENTRY_A, KICK_A);
    assert_entry(ENTRY_B, KICK_B);
}

#[test]
fn a_adds_exactly_one_kick_per_bar_to_f15() {
    let parent =
        rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(PARENT_F15))
            .key_set();
    let child =
        rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(ENTRY_A))
            .key_set();

    // Hat and backbeat voices are untouched.
    for note in [HAT, SNARE] {
        assert_eq!(
            note_positions(&parent, note),
            note_positions(&child, note),
            "A changes note {note}"
        );
    }

    let added: BTreeSet<_> = child.difference(&parent).copied().collect();
    let removed: BTreeSet<_> = parent.difference(&child).copied().collect();
    assert!(removed.is_empty(), "A removes nothing from f15");
    assert_eq!(
        added,
        (1..=8).map(|bar| position(bar, 3, KICK)).collect(),
        "A adds exactly the eight 2& kicks"
    );

    // f15's kicks on 1 and 3 survive.
    assert_eq!(
        note_positions(&parent, KICK),
        (1..=8)
            .flat_map(|bar| KICK_F15
                .iter()
                .map(move |eighth| (bar, QuarterPosition::new(u64::from(*eighth), 2))))
            .collect::<BTreeSet<_>>()
    );
    assert_eq!(
        note_positions(&child, KICK),
        (1..=8)
            .flat_map(|bar| KICK_A
                .iter()
                .map(move |eighth| (bar, QuarterPosition::new(u64::from(*eighth), 2))))
            .collect::<BTreeSet<_>>()
    );
}

#[test]
fn b_moves_the_beat_three_kick_and_keeps_the_coincident_hat() {
    let a = rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(ENTRY_A))
        .key_set();
    let b = rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(ENTRY_B))
        .key_set();

    // Both hand voices are unchanged.
    for note in [HAT, SNARE] {
        assert_eq!(note_positions(&a, note), note_positions(&b, note));
    }

    let removed: BTreeSet<_> = a.difference(&b).copied().collect();
    let added: BTreeSet<_> = b.difference(&a).copied().collect();
    assert_eq!(
        removed,
        (1..=8).map(|bar| position(bar, 4, KICK)).collect(),
        "B removes exactly the eight beat-3 kicks"
    );
    assert_eq!(
        added,
        (1..=8).map(|bar| position(bar, 5, KICK)).collect(),
        "B adds exactly the eight 3& kicks"
    );

    // Beat 3 keeps its hat but has no kick; 3& has both kick and hat.
    for bar in 1..=8 {
        assert!(b.contains(&position(bar, 4, HAT)), "bar {bar} beat 3 hat");
        assert!(
            !b.contains(&position(bar, 4, KICK)),
            "bar {bar} beat 3 kick"
        );
        assert!(b.contains(&position(bar, 5, HAT)), "bar {bar} 3& hat");
        assert!(b.contains(&position(bar, 5, KICK)), "bar {bar} 3& kick");
    }

    // The kick count is unchanged: displacement, not addition.
    assert_eq!(
        note_positions(&a, KICK).len(),
        note_positions(&b, KICK).len()
    );
}

#[test]
fn deliberately_wrong_alternatives_are_rejected() {
    let b = rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(ENTRY_B))
        .key_set();

    // B keeping the kick on 3 would be four kicks per bar, not a displacement.
    let preserved: BTreeSet<OnsetKey> = full_set(&[0, 3, 4, 5]);
    assert_ne!(b, preserved, "B must not preserve the kick on 3");

    // B losing the coincident hat on 3& would silently drop a hat.
    let lost_hat: BTreeSet<OnsetKey> = full_set(KICK_B)
        .into_iter()
        .filter(|key| !(key.note == HAT && key.offset == QuarterPosition::new(5, 2)))
        .collect();
    assert_ne!(b, lost_hat, "B must keep the hat on 3&");

    // A must not be f16 under another title.
    let f16 =
        rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(DENSER_F16))
            .key_set();
    let a = rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(ENTRY_A))
        .key_set();
    assert_ne!(a, f16, "A is not f16");

    // A profile that assigns a kick to a hand is rejected by the MIDI join.
    let evidence =
        rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(ENTRY_A));
    let mut wrong_limb = profile(ENTRY_A);
    let kick = wrong_limb
        .limb_assignments
        .iter_mut()
        .find(|assignment| assignment.event.note == KICK)
        .expect("a kick assignment");
    kick.limb = Limb::Lh;
    assert!(
        !reconcile_with_midi(&wrong_limb, &evidence).is_empty(),
        "a kick assigned to the left hand must be rejected"
    );

    // A profile that omits the 3& kick is rejected as an unexpected onset.
    let mut missing = profile(ENTRY_B);
    missing
        .expected_attacks
        .retain(|attack| !(attack.event.note == KICK && attack.event.offset.numerator == 5));
    assert!(
        !reconcile_with_midi(&missing, &evidence_for(ENTRY_B)).is_empty(),
        "a dropped 3& expected event must be rejected"
    );
}

fn evidence_for(id: &str) -> rudiment_core::authoring_validation::MusicalEvidence {
    rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(id))
}
