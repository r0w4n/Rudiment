//! Independent musical checks for the G5 fill/recovery consolidation exercise (#878).

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, validate_profile};
use rudiment_core::authoring_validation::{OnsetKey, QuarterPosition};
use rudiment_core::{Exercise, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const NEW: &str = "g09_fill_recovery_consolidation";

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
    let m = manifest();
    let entry = m["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap();
    let file = entry["asset_path"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let exercise =
        parse_midi(&std::fs::read(exercise_dir().join(file)).unwrap(), id, None).unwrap();
    assert_eq!(exercise.content_hash, entry["sha256"].as_str().unwrap());
    exercise
}

fn bar_counts(exercise: &Exercise) -> Vec<usize> {
    let tpb = exercise.ticks_per_beat;
    let bar_ticks = u64::from(exercise.meter_numerator) * 4 / u64::from(exercise.meter_denominator)
        * u64::from(tpb);
    let bars = exercise
        .hits
        .iter()
        .map(|hit| (hit.tick / bar_ticks) as usize + 1)
        .max()
        .unwrap_or(0);
    let mut counts = vec![0usize; bars];
    for hit in &exercise.hits {
        let bar = (hit.tick / bar_ticks) as usize;
        counts[bar] += 1;
    }
    counts
}

fn event_set(exercise: &Exercise) -> BTreeSet<OnsetKey> {
    let tpb = exercise.ticks_per_beat;
    let bar_ticks = u64::from(exercise.meter_numerator) * 4 / u64::from(exercise.meter_denominator)
        * u64::from(tpb);
    exercise
        .hits
        .iter()
        .map(|hit| OnsetKey {
            bar: (hit.tick / bar_ticks) as u32 + 1,
            offset: QuarterPosition::new((hit.tick % bar_ticks) / (u64::from(tpb) / 2), 2),
            note: hit.note,
            channel: 9,
        })
        .collect()
}

fn bar_pattern(keys: &BTreeSet<OnsetKey>, bar: u32) -> BTreeSet<(QuarterPosition, u8)> {
    keys.iter()
        .filter(|key| key.bar == bar)
        .map(|key| (key.offset, key.note))
        .collect()
}

fn bar_counts_from_keys(keys: &BTreeSet<OnsetKey>) -> Vec<usize> {
    let mut counts = vec![0usize; 4];
    for key in keys {
        counts[(key.bar as usize) - 1] += 1;
    }
    counts
}

fn profile_event_set(profile: &ExerciseAuthoringProfile) -> BTreeSet<OnsetKey> {
    profile
        .expected_attacks
        .iter()
        .map(|attack| OnsetKey {
            bar: attack.event.bar,
            offset: QuarterPosition::new(
                u64::from(attack.event.offset.numerator),
                u64::from(attack.event.offset.denominator),
            ),
            note: attack.event.note,
            channel: 9,
        })
        .collect()
}

#[test]
fn catalogue_entry_and_profile_are_complete() {
    let m = manifest();
    let ids: Vec<&str> = m["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 134);
    let profile = profile(NEW);
    validate_profile(&profile).unwrap();
    assert_eq!(profile.family_id, "fill-recovery-phrase");
    assert_eq!(
        profile.progression_parent.as_deref(),
        Some("f17_groove_and_fill")
    );
    let exercise = parsed(NEW);
    assert_eq!(exercise.hits.len(), 49);
    assert_eq!(profile.expected_attacks.len(), exercise.hits.len());
    assert_eq!(profile_event_set(&profile), event_set(&exercise));
}

#[test]
fn fill_and_recovery_have_bar_level_fingerprints() {
    let exercise = parsed(NEW);
    assert_eq!(bar_counts(&exercise), vec![12, 12, 13, 12]);
    let keys = event_set(&exercise);
    // Bars 1, 2 and 4 are the parent groove.
    for bar in [1u32, 2, 4] {
        assert!(keys.contains(&OnsetKey {
            bar,
            offset: QuarterPosition::new(2, 2),
            note: 38,
            channel: 9,
        }));
        assert!(keys.contains(&OnsetKey {
            bar,
            offset: QuarterPosition::new(6, 2),
            note: 38,
            channel: 9,
        }));
    }
    // Bar 3 carries the two-stroke fill and omits the beat-4 backbeat.
    assert!(keys.contains(&OnsetKey {
        bar: 3,
        offset: QuarterPosition::new(4, 2),
        note: 38,
        channel: 9,
    }));
    assert!(keys.contains(&OnsetKey {
        bar: 3,
        offset: QuarterPosition::new(5, 2),
        note: 38,
        channel: 9,
    }));
    assert!(!keys.contains(&OnsetKey {
        bar: 3,
        offset: QuarterPosition::new(6, 2),
        note: 38,
        channel: 9,
    }));
    // The closed hat stays on every eighth of bar 3, including 4&.
    assert!(keys.contains(&OnsetKey {
        bar: 3,
        offset: QuarterPosition::new(7, 2),
        note: 42,
        channel: 9,
    }));
}

#[test]
fn missing_fill_or_landing_is_detectable() {
    let exercise = parsed(NEW);
    let keys = event_set(&exercise);
    let mut missing_fill = keys.clone();
    missing_fill.remove(&OnsetKey {
        bar: 3,
        offset: QuarterPosition::new(4, 2),
        note: 38,
        channel: 9,
    });
    assert_ne!(missing_fill.len(), keys.len());

    let mut missing_landing = keys.clone();
    missing_landing.retain(|key| key.bar != 4);
    assert!(missing_landing.len() < keys.len());
}

#[test]
fn profile_with_missing_hat_does_not_match_midi() {
    let mut profile = profile(NEW);
    profile.expected_attacks.retain(|attack| {
        !(attack.event.bar == 3
            && attack.event.offset.numerator == 7
            && attack.event.offset.denominator == 2
            && attack.event.note == 42)
    });
    assert_ne!(profile.expected_attacks.len(), parsed(NEW).hits.len());
}

#[test]
fn parent_groove_bars_are_identical() {
    let keys = event_set(&parsed(NEW));
    let first = bar_pattern(&keys, 1);
    assert_eq!(bar_pattern(&keys, 2), first);
    assert_eq!(bar_pattern(&keys, 4), first);
}

#[test]
fn mutated_parent_groove_breaks_the_invariant() {
    let keys = event_set(&parsed(NEW));
    let mut wrong = keys.clone();
    wrong.remove(&OnsetKey {
        bar: 1,
        offset: QuarterPosition::new(2, 2),
        note: 38,
        channel: 9,
    });
    wrong.insert(OnsetKey {
        bar: 1,
        offset: QuarterPosition::new(4, 2),
        note: 38,
        channel: 9,
    });
    assert_ne!(bar_pattern(&wrong, 1), bar_pattern(&wrong, 2));
}

#[test]
fn missing_landing_removes_groove_recovery() {
    let keys = event_set(&parsed(NEW));
    let mut wrong = keys.clone();
    wrong.retain(|key| key.bar != 4);
    assert!(bar_pattern(&wrong, 4).is_empty());
    assert_ne!(bar_counts_from_keys(&wrong), vec![12, 12, 13, 12]);
}
