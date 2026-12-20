//! Pool-wide difficulty calibration (issue #498).
//!
//! Verifies that every built-in exercise carries a feature vector matching its
//! MIDI asset, that the composites stay explainable, and that the derived
//! ordering is compared with - never substituted for - the hand-assigned bands
//! and PAS learning order.

use rudiment_core::difficulty::{
    CalibrationSample, DEFAULT_REFERENCE_BPM, DifficultyProfile, calibrate, compute_default,
};
use rudiment_core::metadata::SkillTag;
use rudiment_core::parse_midi;
use std::path::Path;

fn manifest() -> serde_json::Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments/manifest.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("manifest is readable"))
        .expect("manifest is valid JSON")
}

fn midi_bytes(file: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("public/exercises/rudiments")
        .join(file);
    std::fs::read(path).expect("MIDI asset is present")
}

fn band(label: &str) -> u8 {
    match label {
        "Beginner" => 1,
        "Intermediate" => 2,
        "Advanced" => 3,
        other => panic!("unexpected hand band {other}"),
    }
}

#[test]
fn every_pool_exercise_has_a_reproducible_feature_vector() {
    let manifest = manifest();
    let exercises = manifest["exercises"].as_array().expect("exercises");
    assert_eq!(exercises.len(), 70);
    for entry in exercises {
        let id = entry["id"].as_str().expect("id");
        let file = entry["asset_path"]
            .as_str()
            .expect("asset path")
            .rsplit('/')
            .next()
            .expect("file name");
        let stored: DifficultyProfile =
            serde_json::from_value(entry["metadata"]["difficulty"].clone())
                .unwrap_or_else(|error| panic!("{id} has a stored difficulty profile: {error}"));
        let exercise = parse_midi(&midi_bytes(file), id, None).expect("MIDI parses");
        let computed = compute_default(&exercise);
        assert_eq!(stored, computed, "{id} stored profile matches its MIDI");
        assert_eq!(computed.reference_bpm, DEFAULT_REFERENCE_BPM);

        let composites = computed.composites();
        assert_eq!(composites.len(), SkillTag::ALL.len(), "{id}");
        for composite in composites {
            assert!(
                !composite.contributions.is_empty(),
                "{id} {} has no explained contributors",
                composite.skill
            );
            for contribution in &composite.contributions {
                assert!((0.0..=1.0).contains(&contribution.normalized_value));
                assert!(contribution.weight > 0.0);
            }
        }
        assert!(computed.dominant_skill().is_some());
    }
}

#[test]
fn calibration_compares_against_hand_bands_without_rebanding() {
    let manifest = manifest();
    let mut samples = Vec::new();
    for entry in manifest["exercises"].as_array().expect("exercises") {
        let id = entry["id"].as_str().expect("id").to_string();
        let file = entry["asset_path"]
            .as_str()
            .expect("asset path")
            .rsplit('/')
            .next()
            .expect("file name");
        let exercise = parse_midi(&midi_bytes(file), &id, None).expect("MIDI parses");
        samples.push(CalibrationSample {
            stable_id: id,
            hand_band: band(entry["difficulty"].as_str().expect("difficulty")),
            pas_learning_order: entry["pas_learning_order"]
                .as_u64()
                .map(|value| value as u32),
            profile: compute_default(&exercise),
        });
    }
    let report = calibrate(&samples);
    assert_eq!(report.samples, 70);
    assert_eq!(
        report.band_agreements + report.disagreements.len(),
        report.samples
    );
    assert!(report.band_correlation.is_finite());
    assert!(
        report.pas_order_correlation.is_some_and(f64::is_finite),
        "PAS entries should provide a learning order"
    );
    // Disagreements are explicit review items, not silent re-bandings: the
    // hand band is reported unchanged alongside the derived band.
    for item in &report.disagreements {
        let sample = samples
            .iter()
            .find(|sample| sample.stable_id == item.stable_id)
            .expect("disagreement refers to a real exercise");
        assert_eq!(item.hand_band, sample.hand_band);
        assert!((1..=3).contains(&item.derived_band));
        assert_eq!(item.calibration_index, sample.profile.calibration_index());
    }
    // The derived ordering must at least not be anti-correlated with the
    // existing hand bands; stronger agreement is a calibration goal, not a
    // regression gate for this chunk.
    assert!(
        report.band_correlation >= 0.0,
        "derived ordering is anti-correlated with hand bands: {}",
        report.band_correlation
    );
}

#[test]
fn imported_midi_uses_the_same_scoring_path() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/retired-rudiment-midi/08_flam_paradiddle.mid");
    let bytes = std::fs::read(path).expect("imported fixture is present");
    let exercise = parse_midi(&bytes, "08_flam_paradiddle.mid", None).expect("fixture parses");
    let profile = compute_default(&exercise);
    assert!(profile.features.density > 0.0);
    assert_eq!(profile, compute_default(&exercise));
    // No catalogue identity was required: an import is scored from its notes.
    assert_eq!(profile.composites().len(), SkillTag::ALL.len());
}
