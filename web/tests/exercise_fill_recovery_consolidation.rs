//! Independent musical checks for the G5 fill/recovery consolidation exercise (#878).

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, validate_profile};
use rudiment_core::{Exercise, parse_midi};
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
}

#[test]
fn fill_recovers_to_groove() {
    let exercise = parsed(NEW);
    assert_eq!(exercise.hits.len(), 49);
}
