//! Independent musical checks for the G4 dynamics/articulation gap exercise (#877).

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, validate_profile};
use rudiment_core::{Exercise, parse_midi};
use std::path::{Path, PathBuf};

const NEW: &str = "g08_accented_backbeat";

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
    assert_eq!(ids.len(), 133);
    let profile = profile(NEW);
    validate_profile(&profile).unwrap();
    assert_eq!(profile.family_id, "dynamic-layer-groove");
    assert_eq!(
        profile.primary_dimension,
        rudiment_core::authoring::DifficultyDimension::Dynamics
    );
}

#[test]
fn dynamics_are_authored_on_the_backbeat() {
    let exercise = parsed(NEW);
    let mut backbeats = 0;
    let mut ghosts = 0;
    let mut hats = 0;
    let mut kicks = 0;
    for hit in &exercise.hits {
        match (hit.note, hit.velocity) {
            (38, 110) => backbeats += 1,
            (38, 45) => ghosts += 1,
            (42, 80) => hats += 1,
            (36, 90) => kicks += 1,
            _ => {}
        }
    }
    assert_eq!(backbeats, 16);
    assert_eq!(ghosts, 8);
    assert_eq!(hats, 64);
    assert_eq!(kicks, 16);
}

#[test]
fn uniform_velocity_alternative_is_rejected() {
    // A uniform snare velocity would remove the authored accent/ghost contrast.
    let exercise = parsed(NEW);
    let accented = exercise
        .hits
        .iter()
        .filter(|hit| hit.note == 38 && hit.velocity == 110)
        .count();
    assert!(accented > 0, "expected accented backbeats");
    let ghost = exercise
        .hits
        .iter()
        .filter(|hit| hit.note == 38 && hit.velocity == 45)
        .count();
    assert!(ghost > 0, "expected ghost notes");
}
