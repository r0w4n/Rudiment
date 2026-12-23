//! Independent musical checks for the G02 kick-phrase studies (issue #577).
//!
//! A and B are the two one-bar kick patterns established by G01 (#576):
//! A is [1, 2&, 3] and B is [1, 2&, 3&], with the closed-hat eighths and the
//! 2-and-4 snare backbeat unchanged. The first study alternates them ABABABAB;
//! the second pairs them AABBAABB. Both are reconstructed here from the musical
//! brief as eighth-grid positions, never from the authored profile.
//!
//! The checks measure the shortest *exact* kick period (2 and 4 bars), count
//! four occurrences of each vocabulary item, verify wraparound equality of all
//! eight bars and prove that the distinct-bar count stays two while the period
//! changes. Negative cases reconstruct deliberately wrong alternatives: ABAB
//! labelled a four-bar phrase, a velocity-only variation and an altered final
//! bar.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, Limb};
use rudiment_core::authoring_validation::{
    MusicalDifference, OnsetKey, QuarterPosition, compare, reconcile_with_midi, shortest_bar_period,
};
use rudiment_core::{Exercise, Hand, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_PHRASE_2: &str = "g02_kick_phrase_alternating";
const ENTRY_PHRASE_4: &str = "g02_kick_phrase_pairing";
const PARENT_F15: &str = "f15_basic_groove_eighths";
const PARENT_A: &str = "g01_kick_variation_bridge";
const PARENT_B: &str = "g01_kick_variation_bridge_displaced";

const KICK: u8 = 36;
const SNARE: u8 = 38;
const HAT: u8 = 42;

/// G01 A: [1, 2&, 3] as eighth positions.
const KICK_A: &[u32] = &[0, 3, 4];
/// G01 B: [1, 2&, 3&] as eighth positions.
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

fn evidence(id: &str) -> rudiment_core::authoring_validation::MusicalEvidence {
    rudiment_core::authoring_validation::MusicalEvidence::from_exercise(&parsed(id))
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

/// One complete eight-bar performance reconstructed from eight one-bar kick
/// patterns; the hat and backbeat voices are fixed.
fn full_set(kick_bars: &[&[u32]]) -> BTreeSet<OnsetKey> {
    assert_eq!(kick_bars.len(), 8, "the study is eight bars");
    kick_bars
        .iter()
        .enumerate()
        .flat_map(|(index, kick)| {
            let bar = index as u32 + 1;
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

fn kick_keys(keys: &BTreeSet<OnsetKey>) -> Vec<OnsetKey> {
    keys.iter()
        .copied()
        .filter(|key| key.note == KICK)
        .collect()
}

fn note_positions(keys: &BTreeSet<OnsetKey>, note: u8) -> BTreeSet<(u32, QuarterPosition)> {
    keys.iter()
        .filter(|key| key.note == note)
        .map(|key| (key.bar, key.offset))
        .collect()
}

/// Each bar's kick fingerprint, so a phrase is compared bar by bar.
fn kick_bars(keys: &[OnsetKey]) -> BTreeMap<u32, BTreeSet<QuarterPosition>> {
    let mut bars: BTreeMap<u32, BTreeSet<QuarterPosition>> = BTreeMap::new();
    for key in keys.iter().filter(|key| key.note == KICK) {
        bars.entry(key.bar).or_default().insert(key.offset);
    }
    bars
}

/// The kick vocabulary: how many times each distinct one-bar pattern occurs.
fn kick_vocabulary(keys: &[OnsetKey]) -> BTreeMap<BTreeSet<QuarterPosition>, usize> {
    let mut vocabulary = BTreeMap::new();
    for pattern in kick_bars(keys).into_values() {
        *vocabulary.entry(pattern).or_default() += 1;
    }
    vocabulary
}

fn assert_entry(id: &str, kick_bars_brief: &[&[u32]], period: u32) {
    let exercise = parsed(id);
    let evidence = evidence(id);

    // Independent reconstruction of every event, then the profile join.
    assert_eq!(
        evidence.key_set(),
        full_set(kick_bars_brief),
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

    // Every one of the eight bars is present with exactly three kicks.
    let per_bar = kick_bars(&kick_keys(&keys));
    assert_eq!(per_bar.len(), 8, "{id} spans all eight bars");
    for bar in 1..=8 {
        assert_eq!(per_bar[&bar].len(), 3, "{id} bar {bar} has three kicks");
    }

    // Both studies use exactly the two G01 kick bars, each four times.
    let vocabulary = kick_vocabulary(&kick_keys(&keys));
    assert_eq!(vocabulary.len(), 2, "{id} uses only two distinct kick bars");
    assert_eq!(
        vocabulary.values().copied().collect::<Vec<_>>(),
        vec![4, 4],
        "{id} has four occurrences of each kick vocabulary item"
    );
    assert_eq!(
        vocabulary.keys().cloned().collect::<BTreeSet<_>>(),
        [
            KICK_A
                .iter()
                .map(|eighth| QuarterPosition::new(u64::from(*eighth), 2))
                .collect::<BTreeSet<_>>(),
            KICK_B
                .iter()
                .map(|eighth| QuarterPosition::new(u64::from(*eighth), 2))
                .collect::<BTreeSet<_>>(),
        ]
        .into_iter()
        .collect(),
        "{id} introduces no new kick position"
    );

    // The exact period, measured on the kick line only.
    assert_eq!(
        shortest_bar_period(&kick_keys(&keys)),
        Some(period),
        "{id} shortest exact kick period"
    );

    // Wraparound: every bar equals the bar one exact period earlier, including
    // the final bars that only the wrap can prove.
    for bar in 1..=8 {
        let wrapped = ((bar - 1) % period) + 1;
        assert_eq!(
            per_bar[&bar], per_bar[&wrapped],
            "{id} bar {bar} wraps to bar {wrapped}"
        );
    }

    // The hand voices stay one-bar cycles.
    for note in [HAT, SNARE] {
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

    // The profile resolves every event to one limb and declares the measured
    // phrase as its kick cycle, not a one-bar pattern.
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
    let kick_pattern = profile
        .declared_patterns
        .iter()
        .find(|pattern| pattern.limb == Limb::Rf)
        .expect("a kick pattern");
    assert_eq!(
        (kick_pattern.bars, kick_pattern.repeats),
        (period, 8 / period),
        "{id} declares the measured kick phrase"
    );
}

#[test]
fn both_phrase_studies_reconstruct_and_reconcile() {
    assert_entry(
        ENTRY_PHRASE_2,
        &[
            KICK_A, KICK_B, KICK_A, KICK_B, KICK_A, KICK_B, KICK_A, KICK_B,
        ],
        2,
    );
    assert_entry(
        ENTRY_PHRASE_4,
        &[
            KICK_A, KICK_A, KICK_B, KICK_B, KICK_A, KICK_A, KICK_B, KICK_B,
        ],
        4,
    );
}

#[test]
fn hand_voices_are_f15_unchanged() {
    let f15 = evidence(PARENT_F15).key_set();
    for id in [ENTRY_PHRASE_2, ENTRY_PHRASE_4] {
        let keys = evidence(id).key_set();
        for note in [HAT, SNARE] {
            assert_eq!(
                note_positions(&f15, note),
                note_positions(&keys, note),
                "{id} changes note {note}"
            );
        }
    }
}

#[test]
fn first_study_introduces_a_two_bar_phrase_over_g01_a() {
    let a = evidence(PARENT_A).key_set();
    let b = evidence(PARENT_B).key_set();
    let first = evidence(ENTRY_PHRASE_2).key_set();

    // The one-bar parent really is one bar; the new study is the first
    // multi-bar phrase.
    assert_eq!(shortest_bar_period(&kick_keys(&a)), Some(1));
    assert_eq!(shortest_bar_period(&kick_keys(&first)), Some(2));

    // The vocabulary is exactly the two G01 bars, nothing else.
    let vocabulary = kick_vocabulary(&kick_keys(&first));
    assert_eq!(
        vocabulary.keys().cloned().collect::<BTreeSet<_>>(),
        kick_vocabulary(&kick_keys(&a))
            .into_keys()
            .chain(kick_vocabulary(&kick_keys(&b)).into_keys())
            .collect::<BTreeSet<_>>()
    );

    // Kick count is unchanged at 24; the change is phrasing, not density.
    assert_eq!(kick_keys(&a).len(), kick_keys(&first).len());
}

#[test]
fn second_study_changes_only_the_phrase_period() {
    let first = evidence(ENTRY_PHRASE_2).key_set();
    let second = evidence(ENTRY_PHRASE_4).key_set();

    // Same vocabulary multiset: AABB regroups ABAB without adding, moving or
    // velocity-changing a stroke.
    assert_eq!(
        kick_vocabulary(&kick_keys(&first)),
        kick_vocabulary(&kick_keys(&second))
    );
    assert_eq!(kick_keys(&first).len(), kick_keys(&second).len());

    // Two distinct kick bars in both, but periods 2 and 4: the distinct-bar
    // count is not the period.
    for keys in [&first, &second] {
        assert_eq!(kick_vocabulary(&kick_keys(keys)).len(), 2);
    }
    assert_eq!(shortest_bar_period(&kick_keys(&first)), Some(2));
    assert_eq!(shortest_bar_period(&kick_keys(&second)), Some(4));

    // A and B swap places in the first four bars, so the files are not
    // rotation- or retime-equal duplicates.
    assert_ne!(first, second);
    assert!(matches!(
        compare(&kick_keys(&first), &kick_keys(&second)),
        MusicalDifference::Different
    ));
}

#[test]
fn deliberately_wrong_alternatives_are_rejected() {
    // 1. ABAB labelled a four-bar phrase. ABAB is also a true four-bar
    //    period, so a mere repeat/span check accepts the label; only the
    //    shortest exact period rejects it. The authored profile must declare
    //    that measured minimum.
    let first = evidence(ENTRY_PHRASE_2);
    let measured = shortest_bar_period(&kick_keys(&first.key_set()));
    assert_eq!(measured, Some(2));
    assert_ne!(measured, Some(4), "ABAB is not a four-bar phrase");
    let authored = profile(ENTRY_PHRASE_2);
    let kick_pattern = authored
        .declared_patterns
        .iter()
        .find(|pattern| pattern.limb == Limb::Rf)
        .expect("a kick pattern");
    assert_eq!(
        kick_pattern.bars,
        measured.expect("a measured period"),
        "the declared kick phrase is the shortest exact period"
    );
    let mut mislabelled = authored;
    let kick_pattern = mislabelled
        .declared_patterns
        .iter_mut()
        .find(|pattern| pattern.limb == Limb::Rf)
        .expect("a kick pattern");
    kick_pattern.bars = 4;
    kick_pattern.repeats = 2;
    assert_ne!(
        kick_pattern.bars,
        measured.expect("a measured period"),
        "ABAB declared as a four-bar phrase is rejected by the exact-period check"
    );

    // 2. A velocity-only variation. Onset identity and every fingerprint stay
    //    equal, so it is a duplicate, not a new exercise.
    let mut louder = first.clone();
    for onset in &mut louder.onsets {
        if onset.note == KICK {
            onset.velocity = 91;
        }
    }
    assert_eq!(
        compare(&kick_keys(&first.key_set()), &kick_keys(&louder.key_set())),
        MusicalDifference::Duplicate,
        "velocity-only variation is not a new kick phrase"
    );
    let reading: BTreeSet<OnsetKey> = first
        .key_set()
        .into_iter()
        .filter(|key| key.note == KICK)
        .collect();
    let system: BTreeSet<OnsetKey> = first
        .key_set()
        .into_iter()
        .filter(|key| key.note != KICK)
        .collect();
    assert_eq!(
        first.fingerprints(&reading, &system).reading,
        louder.fingerprints(&reading, &system).reading,
        "the reading fingerprint ignores a velocity-only change"
    );

    // 3. An altered final bar. Replacing bar 8's B kick with A destroys the
    //    four-bar period and the profile join rejects the altered evidence.
    let second = evidence(ENTRY_PHRASE_4);
    let mut altered = second.clone();
    altered.onsets.retain(|onset| onset.bar != 8);
    for onset in second.onsets.iter().filter(|onset| onset.bar == 1) {
        let mut moved = onset.clone();
        moved.bar = 8;
        altered.onsets.push(moved);
    }
    altered.onsets.sort();
    assert_ne!(altered.key_set(), second.key_set());
    assert!(
        !reconcile_with_midi(&profile(ENTRY_PHRASE_4), &altered).is_empty(),
        "an altered final bar must be rejected by the profile join"
    );
    let altered_kick: Vec<OnsetKey> = altered
        .key_set()
        .into_iter()
        .filter(|key| key.note == KICK)
        .collect();
    assert_ne!(shortest_bar_period(&altered_kick), Some(4));
}
