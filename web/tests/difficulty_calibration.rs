//! Pool-wide difficulty calibration (issue #498).
//!
//! Verifies that every built-in exercise carries a feature vector matching its
//! MIDI asset, that the composites stay explainable, and that the derived
//! ordering is compared with - never substituted for - the hand-assigned bands
//! and PAS learning order.

use rudiment_core::authoring::{
    AuthoringCatalogue, LEGACY_PROFILE_EXEMPT_IDS, is_legacy_profile_exempt, validate_catalogue,
};
use rudiment_core::difficulty::{
    CalibrationSample, DEFAULT_REFERENCE_BPM, DifficultyProfile, calibrate, compute_default,
};
use rudiment_core::metadata::SkillTag;
use rudiment_core::{Instrument, parse_midi};
use std::collections::BTreeSet;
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

fn profiles() -> AuthoringCatalogue {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("public/exercises/rudiments/authoring-profiles.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("profiles are readable"))
        .expect("profiles are valid JSON")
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
    // Exact inventory equality, not a hard-coded sample count: the catalogue
    // is the 70 frozen legacy IDs plus one entry per non-legacy profile.
    let profiles = profiles();
    assert_eq!(
        exercises.len(),
        LEGACY_PROFILE_EXEMPT_IDS.len() + profiles.profiles.len()
    );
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
    assert_eq!(report.samples, samples.len());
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
fn manifest_midi_profiles_and_references_join_one_to_one() {
    let manifest = manifest();
    let exercises = manifest["exercises"].as_array().expect("exercises");
    let profiles = profiles();
    let ids: BTreeSet<String> = exercises
        .iter()
        .map(|entry| entry["id"].as_str().expect("id").to_string())
        .collect();
    assert_eq!(ids.len(), exercises.len(), "manifest IDs are unique");

    // Pin the legacy inventory by exact ID, then reconcile every addition by
    // ID. A new asset substituted at the same count cannot hide.
    for legacy in LEGACY_PROFILE_EXEMPT_IDS {
        assert!(ids.contains(legacy), "legacy ID {legacy} disappeared");
    }
    let profile_ids: BTreeSet<String> = profiles
        .profiles
        .iter()
        .map(|profile| profile.exercise_id.clone())
        .collect();
    assert_eq!(
        profile_ids.len(),
        profiles.profiles.len(),
        "profile IDs are unique"
    );
    for id in &profile_ids {
        assert!(ids.contains(id), "profile {id} has no manifest exercise");
        assert!(!is_legacy_profile_exempt(id), "{id} is legacy and profiled");
    }
    let expected_profiled: BTreeSet<String> = ids
        .difference(
            &LEGACY_PROFILE_EXEMPT_IDS
                .iter()
                .map(|id| id.to_string())
                .collect(),
        )
        .cloned()
        .collect();
    assert_eq!(
        profile_ids, expected_profiled,
        "every addition is reconciled by ID"
    );
    let ids_ref: Vec<&str> = ids.iter().map(String::as_str).collect();
    validate_catalogue(&ids_ref, &profiles.profiles).expect("profile catalogue is valid");
    eprintln!(
        "inventory: {} manifest, {} legacy, {} profiled",
        ids.len(),
        LEGACY_PROFILE_EXEMPT_IDS.len(),
        profile_ids.len()
    );

    // Tracked MIDI joins the manifest one-to-one.
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments");
    let midi_files: BTreeSet<String> = std::fs::read_dir(&directory)
        .expect("exercise directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".mid"))
        .collect();
    let manifest_files: BTreeSet<String> = exercises
        .iter()
        .map(|entry| {
            entry["asset_path"]
                .as_str()
                .expect("asset path")
                .rsplit('/')
                .next()
                .expect("file name")
                .to_string()
        })
        .collect();
    assert_eq!(
        midi_files, manifest_files,
        "MIDI assets join the manifest exactly"
    );

    for entry in exercises {
        let id = entry["id"].as_str().expect("id");
        let file = entry["asset_path"]
            .as_str()
            .expect("asset path")
            .rsplit('/')
            .next()
            .expect("file name");
        let bytes = midi_bytes(file);
        let exercise = parse_midi(&bytes, id, None).unwrap_or_else(|error| panic!("{id}: {error}"));

        // Hash, stable ID, meter, note count and GM inventory.
        assert_eq!(
            entry["sha256"].as_str().expect("sha256"),
            exercise.content_hash,
            "{id} sha256"
        );
        assert_eq!(
            entry["metadata"]["stable_id"].as_str().expect("stable id"),
            id,
            "{id} stable id"
        );
        assert_eq!(
            entry["meter"].as_str().expect("meter"),
            format!(
                "{}/{}",
                exercise.meter_numerator, exercise.meter_denominator
            ),
            "{id} meter"
        );
        assert_eq!(
            entry["note_count"].as_u64().expect("note count") as usize,
            exercise.hits.len(),
            "{id} note count"
        );
        let mut notes: Vec<u8> = exercise.hits.iter().map(|hit| hit.note).collect();
        notes.sort_unstable();
        notes.dedup();
        let declared_notes: Vec<u8> = entry["gm_notes"]
            .as_array()
            .expect("gm notes")
            .iter()
            .map(|note| note.as_u64().expect("note") as u8)
            .collect();
        assert_eq!(notes, declared_notes, "{id} GM notes");
        assert_eq!(
            notes
                .iter()
                .map(|note| Instrument::from_gm(*note))
                .collect::<BTreeSet<_>>(),
            declared_notes
                .iter()
                .map(|note| Instrument::from_gm(*note))
                .collect::<BTreeSet<_>>(),
            "{id} instrument mapping"
        );

        // Positive-velocity Note Ons only, and simultaneous strokes at one
        // tick never repeat the same note on the same channel.
        let bar_ticks = f64::from(exercise.meter_numerator) * 4.0
            / f64::from(exercise.meter_denominator)
            * f64::from(exercise.ticks_per_beat);
        let declared_bars = entry["bars"].as_u64().expect("bars") as f64;
        for hit in &exercise.hits {
            assert!(hit.velocity > 0, "{id} has a zero-velocity onset");
            assert!(
                hit.tick as f64 <= declared_bars * bar_ticks,
                "{id} has an onset beyond its declared {declared_bars} bars"
            );
        }
        let mut seen: BTreeSet<(u64, u8, u8)> = BTreeSet::new();
        for hit in &exercise.hits {
            assert!(
                seen.insert((hit.tick, hit.note, hit.channel)),
                "{id} repeats note {} at tick {}",
                hit.note,
                hit.tick
            );
        }
        let end_tick = exercise
            .hits
            .iter()
            .map(|hit| hit.tick + hit.raw_duration_ticks.unwrap_or(0))
            .max()
            .unwrap_or(0);
        let required_bars = (end_tick as f64 / bar_ticks).ceil();
        assert!(
            required_bars <= declared_bars,
            "{id} declares {declared_bars} bars but its events span {required_bars}"
        );
    }

    // Notation reference engravings pair SVG with PNG for exactly the retired
    // reference material; they are not part of the runtime catalogue.
    let references =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/rudiment-reference");
    let mut svg = BTreeSet::new();
    let mut png = BTreeSet::new();
    for entry in std::fs::read_dir(&references).expect("reference directory") {
        let name = entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .to_string();
        if let Some(stem) = name.strip_suffix(".svg") {
            svg.insert(stem.to_string());
        } else if let Some(stem) = name.strip_suffix(".png") {
            png.insert(stem.to_string());
        }
    }
    assert_eq!(svg, png, "every reference engraving has an SVG and a PNG");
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
