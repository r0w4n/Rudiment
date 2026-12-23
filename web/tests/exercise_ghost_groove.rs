//! Independent musical checks for the G03 ghost-note groove studies (#578).
//!
//! A adds one left-hand snare ghost on 1& of every bar to the unchanged f15
//! eighth-note backbeat groove; B keeps that and adds a second ghost on 3&.
//! Every event is reconstructed here from the musical brief, never from the
//! authored profile: the closed hat keeps all eight eighths, the snare keeps
//! its 2 and 4 backbeat, and the kick keeps 1 and 3.
//!
//! The checks prove the 8-then-16 ghost counts, same-bar co-occurrence with the
//! hat inside a complete groove bar, the preserved backbeat, and that removing
//! the ghosts recovers the parent exactly. Negative cases reconstruct
//! deliberately wrong alternatives: uniform taps, a softened backbeat and a
//! missing hat under the ghost.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, Limb};
use rudiment_core::authoring_validation::{
    MusicalDifference, MusicalEvidence, OnsetKey, QuarterPosition, compare, near_match,
    reconcile_with_midi,
};
use rudiment_core::dynamics::{DynamicIntent, intent_from_authored_velocity};
use rudiment_core::{Exercise, Hand, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const ENTRY_1AND: &str = "g03_ghost_groove_1and";
const ENTRY_1AND_3AND: &str = "g03_ghost_groove_1and_3and";
const PARENT_F15: &str = "f15_basic_groove_eighths";

const KICK: u8 = 36;
const SNARE: u8 = 38;
const HAT: u8 = 42;

const GHOST_VELOCITY: u8 = 45;
const BACKBEAT_VELOCITY: u8 = 80;

/// The closed-hat eighth grid and the snare backbeat.
const HATS: &[u32] = &[0, 1, 2, 3, 4, 5, 6, 7];
const BACKBEATS: &[u32] = &[2, 6];
/// The ghost positions as eighth-grid indexes: 1& and 3&.
const GHOST_1AND: u32 = 1;
const GHOST_3AND: u32 = 5;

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

fn evidence(id: &str) -> MusicalEvidence {
    MusicalEvidence::from_exercise(&parsed(id))
}

fn position(bar: u32, eighths: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighths), 2),
        note,
        channel: 9,
    }
}

/// The eighth-grid index of an exact quarter position.
fn eighth(offset: QuarterPosition) -> u32 {
    (offset.numerator() as f64 * 2.0 / offset.denominator() as f64).round() as u32
}

/// The complete f15 groove, optionally with the G03 ghost positions.
fn full_set(ghosts: &[u32]) -> BTreeSet<OnsetKey> {
    (1..=8)
        .flat_map(|bar| {
            HATS.iter()
                .map(move |eighth| position(bar, *eighth, HAT))
                .chain(
                    BACKBEATS
                        .iter()
                        .map(move |eighth| position(bar, *eighth, SNARE)),
                )
                .chain([position(bar, 0, KICK), position(bar, 4, KICK)])
                .chain(
                    ghosts
                        .iter()
                        .map(move |eighth| position(bar, *eighth, SNARE)),
                )
        })
        .collect()
}

fn snare_eighths(keys: &BTreeSet<OnsetKey>, bar: u32) -> BTreeSet<u32> {
    keys.iter()
        .filter(|key| key.bar == bar && key.note == SNARE)
        .map(|key| eighth(key.offset))
        .collect()
}

/// Off-backbeat snare strokes: the ghosts.
fn ghosts(keys: &BTreeSet<OnsetKey>) -> Vec<OnsetKey> {
    keys.iter()
        .copied()
        .filter(|key| key.note == SNARE && !BACKBEATS.contains(&eighth(key.offset)))
        .collect()
}

fn assert_entry(id: &str, ghost_positions: &[u32]) {
    let exercise = parsed(id);
    let evidence = evidence(id);

    // Independent reconstruction of every event, then the profile join.
    assert_eq!(
        evidence.key_set(),
        full_set(ghost_positions),
        "{id} parsed events do not match the brief"
    );
    assert_eq!(
        reconcile_with_midi(&profile(id), &evidence),
        Vec::new(),
        "{id} profile reconciles with its MIDI"
    );

    let keys = evidence.key_set();
    let count = |note: u8| keys.iter().filter(|key| key.note == note).count();
    assert_eq!(count(HAT), 64, "{id} keeps all 64 hat eighths");
    assert_eq!(count(KICK), 16, "{id} keeps all 16 kicks");
    assert_eq!(
        count(SNARE) - 16,
        ghost_positions.len() * 8,
        "{id} ghost count"
    );
    assert_eq!(
        ghosts(&keys).len(),
        ghost_positions.len() * 8,
        "{id} ghosts are only off the backbeat"
    );

    // Same-bar groove context: every bar has the full hat, kick and backbeat
    // pattern, and each ghost is coincident with a hat attack in it.
    for bar in 1..=8 {
        let bar_keys: BTreeSet<OnsetKey> =
            keys.iter().copied().filter(|key| key.bar == bar).collect();
        for eighth in HATS {
            assert!(
                bar_keys.contains(&position(bar, *eighth, HAT)),
                "{id} bar {bar} is missing the hat at eighth {eighth}"
            );
        }
        for eighth in BACKBEATS {
            assert!(
                bar_keys.contains(&position(bar, *eighth, SNARE)),
                "{id} bar {bar} is missing the backbeat at eighth {eighth}"
            );
        }
        for eighth in [0, 4] {
            assert!(
                bar_keys.contains(&position(bar, eighth, KICK)),
                "{id} bar {bar} is missing the kick at eighth {eighth}"
            );
        }
        for eighth in ghost_positions {
            assert!(
                bar_keys.contains(&position(bar, *eighth, SNARE)),
                "{id} bar {bar} is missing the ghost at eighth {eighth}"
            );
            assert!(
                bar_keys.contains(&position(bar, *eighth, HAT)),
                "{id} bar {bar} ghost at {eighth} has no coincident hat"
            );
        }
        // Exact silences on the snare line: only the backbeat and the declared
        // ghosts sound.
        let expected: BTreeSet<u32> = BACKBEATS
            .iter()
            .copied()
            .chain(ghost_positions.iter().copied())
            .collect();
        assert_eq!(
            snare_eighths(&keys, bar),
            expected,
            "{id} bar {bar} snare line"
        );
    }

    // Eight 4/4 bars at 60 BPM with exactly the three voices, velocities and
    // hand labels.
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
                assert_eq!(hit.hand, Hand::Unknown, "{id} kick is a foot stroke");
            }
            SNARE => {
                assert_eq!(hit.hand, Hand::L, "{id} snare is the left hand");
                let in_bar = hit.beat.rem_euclid(4.0);
                if in_bar == 1.0 || in_bar == 3.0 {
                    assert_eq!(hit.velocity, BACKBEAT_VELOCITY, "{id} backbeat velocity");
                    assert_eq!(
                        intent_from_authored_velocity(hit.velocity),
                        DynamicIntent::Tap,
                        "{id} backbeat is an ordinary tap"
                    );
                } else {
                    assert_eq!(hit.velocity, GHOST_VELOCITY, "{id} ghost velocity");
                    assert_eq!(
                        intent_from_authored_velocity(hit.velocity),
                        DynamicIntent::Ghost,
                        "{id} ghost intent"
                    );
                }
            }
            HAT => {
                assert_eq!(hit.velocity, 80, "{id} hat velocity");
                assert_eq!(hit.hand, Hand::R, "{id} hat is the right hand");
            }
            note => panic!("{id} has unexpected note {note}"),
        }
    }

    // Limb assignments resolve every event once; the reading line is exactly
    // the snare line the ghosts join.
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
    let selected: BTreeSet<OnsetKey> = profile
        .reading_event_selector
        .events
        .iter()
        .map(|event| OnsetKey {
            bar: event.bar,
            offset: QuarterPosition::new(
                u64::from(event.offset.numerator),
                u64::from(event.offset.denominator),
            ),
            note: event.note,
            channel: 9,
        })
        .collect();
    let snares: BTreeSet<OnsetKey> = keys
        .iter()
        .copied()
        .filter(|key| key.note == SNARE)
        .collect();
    assert_eq!(selected, snares, "{id} reading line is the snare line");
}

#[test]
fn both_ghost_studies_reconstruct_and_reconcile() {
    assert_entry(ENTRY_1AND, &[GHOST_1AND]);
    assert_entry(ENTRY_1AND_3AND, &[GHOST_1AND, GHOST_3AND]);
}

#[test]
fn removing_the_ghosts_recovers_the_parent_exactly() {
    let parent = evidence(PARENT_F15).key_set();
    let single = evidence(ENTRY_1AND).key_set();
    let double = evidence(ENTRY_1AND_3AND).key_set();

    let without = |keys: &BTreeSet<OnsetKey>, positions: &[u32]| -> BTreeSet<OnsetKey> {
        keys.iter()
            .copied()
            .filter(|key| !(key.note == SNARE && positions.contains(&eighth(key.offset))))
            .collect()
    };

    assert_eq!(
        without(&single, &[GHOST_1AND]),
        parent,
        "A minus ghosts is f15"
    );
    assert_eq!(
        without(&double, &[GHOST_1AND, GHOST_3AND]),
        parent,
        "B minus both ghost layers is f15"
    );
    assert_eq!(without(&double, &[GHOST_3AND]), single, "B minus 3& is A");

    // The only difference from the parent is the added ghost layer.
    assert_eq!(
        compare(
            &parent.iter().copied().collect::<Vec<_>>(),
            &single.iter().copied().collect::<Vec<_>>()
        ),
        MusicalDifference::Added(ghosts(&single)),
        "A adds exactly the 1& ghosts"
    );
    let added_3and: Vec<OnsetKey> = ghosts(&double)
        .into_iter()
        .filter(|key| eighth(key.offset) == GHOST_3AND)
        .collect();
    assert_eq!(
        compare(
            &single.iter().copied().collect::<Vec<_>>(),
            &double.iter().copied().collect::<Vec<_>>()
        ),
        MusicalDifference::Added(added_3and),
        "B adds exactly the 3& ghosts"
    );
}

#[test]
fn deliberately_wrong_alternatives_are_rejected() {
    let single = evidence(ENTRY_1AND);

    // 1. Uniform taps: the ghost strokes at 80 instead of 45. Onsets are
    //    unchanged, so the onset comparison calls it a duplicate; only the
    //    dynamics path (velocity layers and authored intent) rejects it.
    let mut uniform = single.clone();
    for onset in &mut uniform.onsets {
        if onset.note == SNARE && eighth(onset.offset) == GHOST_1AND {
            assert_eq!(
                intent_from_authored_velocity(onset.velocity),
                DynamicIntent::Ghost
            );
            onset.velocity = 80;
        }
    }
    assert_eq!(
        compare(
            &single.key_set().iter().copied().collect::<Vec<_>>(),
            &uniform.key_set().iter().copied().collect::<Vec<_>>()
        ),
        MusicalDifference::Duplicate,
        "uniform taps keep every onset"
    );
    let match_report = near_match(&single.onsets, &uniform.onsets);
    assert_eq!(match_report.difference, MusicalDifference::VelocityOnly);
    assert_eq!(
        match_report.velocity_changes.len(),
        8,
        "exactly the eight ghost strokes changed"
    );
    assert!(
        uniform
            .onsets
            .iter()
            .all(|onset| intent_from_authored_velocity(onset.velocity) != DynamicIntent::Ghost),
        "uniform taps leave no ghost intent"
    );

    // 2. A softened backbeat: the 2 and 4 strokes at ghost velocity. The ghost
    //    count alone would still be right, so the preserved backbeat velocity
    //    and its tap intent reject it.
    let mut softened = single.clone();
    for onset in &mut softened.onsets {
        if onset.note == SNARE && BACKBEATS.contains(&eighth(onset.offset)) {
            assert_eq!(
                intent_from_authored_velocity(onset.velocity),
                DynamicIntent::Tap
            );
            onset.velocity = GHOST_VELOCITY;
        }
    }
    let softened_report = near_match(&single.onsets, &softened.onsets);
    assert_eq!(softened_report.difference, MusicalDifference::VelocityOnly);
    assert_eq!(
        softened_report.velocity_changes.len(),
        16,
        "the sixteen backbeats changed"
    );
    assert!(
        softened.onsets.iter().any(|onset| {
            onset.note == SNARE
                && BACKBEATS.contains(&eighth(onset.offset))
                && intent_from_authored_velocity(onset.velocity) == DynamicIntent::Ghost
        }),
        "the softened backbeat now reads as a ghost"
    );

    // 3. A missing hat under the ghost: remove the hat at 1& in every bar.
    //    The onset set changes, so the profile join rejects it.
    let mut missing = evidence(ENTRY_1AND);
    missing
        .onsets
        .retain(|onset| !(onset.note == HAT && eighth(onset.offset) == GHOST_1AND));
    assert!(
        missing
            .key_set()
            .iter()
            .filter(|key| key.note == HAT)
            .count()
            < 64,
        "a hat is missing"
    );
    assert!(
        !reconcile_with_midi(&profile(ENTRY_1AND), &missing).is_empty(),
        "a missing hat is rejected by the profile join"
    );

    // 4. A separate snare-only section: bar 8 keeps only its snare strokes.
    //    The ghost is still there, but the same-bar hat, kick and backbeat
    //    context is gone, so the full-groove reconstruction and the profile
    //    join both reject it.
    let mut snare_only = evidence(ENTRY_1AND_3AND);
    snare_only
        .onsets
        .retain(|onset| onset.bar != 8 || onset.note == SNARE);
    assert_ne!(
        snare_only.key_set(),
        full_set(&[GHOST_1AND, GHOST_3AND]),
        "a snare-only bar is not the full groove"
    );
    assert!(
        !reconcile_with_midi(&profile(ENTRY_1AND_3AND), &snare_only).is_empty(),
        "a separate snare-only section is rejected by the profile join"
    );
}
