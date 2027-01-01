//! Independent event-set checks for the graded foot/hat variation (#876).

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, validate_profile};
use rudiment_core::authoring_validation::{OnsetKey, QuarterPosition, check_r8_parent_objective};
use rudiment_core::{Exercise, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const NEW: &str = "l05_pedal_hat_variation";
const PARENT: &str = "l04_pedal_foot_independence";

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
    let asset_path = entry["asset_path"].as_str().unwrap();
    let file = asset_path.rsplit('/').next().unwrap();
    let exercise =
        parse_midi(&std::fs::read(exercise_dir().join(file)).unwrap(), id, None).unwrap();
    assert_eq!(exercise.content_hash, entry["sha256"].as_str().unwrap());
    exercise
}
fn event_set(exercise: &Exercise) -> BTreeSet<(u32, u32, u8)> {
    let tpb = exercise.ticks_per_beat;
    let bar_ticks = u64::from(exercise.meter_numerator) * 4 / u64::from(exercise.meter_denominator)
        * u64::from(tpb);
    exercise
        .hits
        .iter()
        .map(|hit| {
            let bar = (hit.tick / bar_ticks) as u32 + 1;
            let eighth = ((hit.tick % bar_ticks) / (u64::from(tpb) / 2)) as u32;
            (bar, eighth, hit.note)
        })
        .collect()
}
fn onset(bar: u32, eighth: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighth), 2),
        note,
        channel: 9,
    }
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
    assert_eq!(profile.family_id, "graded-foot-hat-independence");
    assert_eq!(profile.progression_parent.as_deref(), Some(PARENT));
    assert_eq!(
        profile.fixed_limbs,
        vec![
            rudiment_core::authoring::Limb::Lh,
            rudiment_core::authoring::Limb::Rh,
            rudiment_core::authoring::Limb::Rf
        ]
    );
    assert_eq!(
        profile.reading_limb,
        Some(rudiment_core::authoring::Limb::Lf)
    );
    let exercise = parsed(NEW);
    assert_eq!(exercise.hits.len(), 46);
    // The changed pedal appears at bar 1 eighth 3 and not at eighth 1.
    let new_set = event_set(&exercise);
    assert!(new_set.contains(&(1, 3, 44)));
    assert!(!new_set.contains(&(1, 1, 44)));
}

#[test]
fn parent_edit_is_exactly_one_pedal_move() {
    let parent_set = event_set(&parsed(PARENT));
    let new_set = event_set(&parsed(NEW));
    let diff: BTreeSet<_> = parent_set.symmetric_difference(&new_set).copied().collect();
    assert_eq!(diff, [(1, 1, 44), (1, 3, 44)].into_iter().collect());
    let allowed: BTreeSet<OnsetKey> = [onset(1, 1, 44), onset(1, 3, 44)].into_iter().collect();
    let parent_keys: Vec<OnsetKey> = parent_set
        .iter()
        .map(|(b, e, n)| onset(*b, *e, *n))
        .collect();
    let new_keys: Vec<OnsetKey> = new_set.iter().map(|(b, e, n)| onset(*b, *e, *n)).collect();
    assert!(check_r8_parent_objective(&new_keys, &parent_keys, &allowed).is_empty());
}

#[test]
fn wrong_alternative_is_rejected() {
    let parent_set = event_set(&parsed(PARENT));
    let new_set = event_set(&parsed(NEW));
    // Keep the moved pedal and add an undeclared extra pedal.
    let mut wrong = new_set.clone();
    wrong.insert((1, 7, 44));
    let wrong_keys: Vec<OnsetKey> = wrong.iter().map(|(b, e, n)| onset(*b, *e, *n)).collect();
    let parent_keys: Vec<OnsetKey> = parent_set
        .iter()
        .map(|(b, e, n)| onset(*b, *e, *n))
        .collect();
    let allowed: BTreeSet<OnsetKey> = [onset(1, 1, 44), onset(1, 3, 44)].into_iter().collect();
    let failures = check_r8_parent_objective(&wrong_keys, &parent_keys, &allowed);
    assert!(!failures.is_empty(), "undeclared edit must be rejected");

    // A shuffled pedal position is also rejected.
    let mut shuffled = new_set.clone();
    shuffled.remove(&(1, 3, 44));
    shuffled.insert((1, 7, 44));
    let shuffled_keys: Vec<OnsetKey> = shuffled.iter().map(|(b, e, n)| onset(*b, *e, *n)).collect();
    let shuffled_failures = check_r8_parent_objective(&shuffled_keys, &parent_keys, &allowed);
    assert!(
        !shuffled_failures.is_empty(),
        "shuffled pedal must be rejected"
    );

    // A relabelled reading line is rejected by profile validation.
    let mut bad_profile = profile(NEW);
    bad_profile.reading_limb = Some(rudiment_core::authoring::Limb::Rf);
    assert!(
        validate_profile(&bad_profile).is_err(),
        "relabelled reading limb must be rejected"
    );
}
