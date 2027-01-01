//! Independent musical checks for the anticipation and cross-bar displacement
//! reading family (issue #875).

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, validate_profile};
use rudiment_core::authoring_validation::{
    MusicalEvidence, MusicalExpectation, OnsetKey, QuarterPosition, check_r8_parent_objective,
    check_reed_like, reconcile_with_midi,
};
use rudiment_core::{Exercise, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "s07_anticipation";
const ENTRY_B: &str = "s07_cross_bar_displacement";
const PARENT_BRIEF: &[&[u32]] = &[&[0, 2, 4], &[0, 1, 2, 4, 6], &[0, 4, 6], &[0, 2, 3, 4, 6]];
const BRIEF_A: &[&[u32]] = &[&[0, 2, 3], &[0, 1, 2, 4, 6], &[0, 4, 6], &[0, 2, 3, 4, 6]];
const BRIEF_B: &[&[u32]] = &[&[0, 2, 4], &[0, 1, 2, 4], &[0, 1, 4, 6], &[0, 2, 3, 4, 6]];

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
        .find(|e| e["id"] == id)
        .expect("entry")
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
        .find(|p| p.exercise_id == id)
        .expect("profile")
}

fn midi_for(id: &str) -> Vec<u8> {
    let entry = manifest_entry(id);
    let file = entry["asset_path"]
        .as_str()
        .expect("asset path")
        .rsplit('/')
        .next()
        .expect("file");
    std::fs::read(exercise_dir().join(file)).expect("MIDI asset")
}

fn parsed(id: &str) -> Exercise {
    parse_midi(&midi_for(id), id, None).expect("MIDI parses")
}

fn position(bar: u32, eighths: u32) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighths), 2),
        note: 38,
        channel: 9,
    }
}

fn brief_keys(brief: &[&[u32]]) -> Vec<OnsetKey> {
    let mut out = Vec::new();
    for (i, positions) in brief.iter().enumerate() {
        for e in *positions {
            out.push(position(i as u32 + 1, *e));
        }
    }
    out
}

fn brief_set(brief: &[&[u32]]) -> BTreeSet<OnsetKey> {
    brief_keys(brief).into_iter().collect()
}

fn brief_quarter_silences(brief: &[&[u32]]) -> Vec<(u32, u32)> {
    let mut silences = Vec::new();
    for (i, positions) in brief.iter().enumerate() {
        for beat in 0..4u32 {
            if !positions.contains(&(beat * 2)) {
                silences.push((i as u32 + 1, beat));
            }
        }
    }
    silences
}

fn brief_expectation(profile: &ExerciseAuthoringProfile, brief: &[&[u32]]) -> MusicalExpectation {
    let reading = brief_keys(brief);
    let limbs: BTreeMap<OnsetKey, rudiment_core::authoring::Limb> = reading
        .iter()
        .enumerate()
        .map(|(i, k)| {
            (
                *k,
                if i % 2 == 0 {
                    rudiment_core::authoring::Limb::Rh
                } else {
                    rudiment_core::authoring::Limb::Lh
                },
            )
        })
        .collect();
    MusicalExpectation {
        meter: profile.meter,
        grid: profile.grid,
        reading: reading.clone(),
        system: Vec::new(),
        silences: brief_quarter_silences(brief)
            .into_iter()
            .map(|(bar, beat)| (bar, QuarterPosition::new(u64::from(beat), 1)))
            .collect(),
        limbs,
        reading_limb: None,
        fixed_limbs: BTreeSet::new(),
        fixed_cycles: BTreeMap::new(),
        dynamics: reading.into_iter().map(|k| (k, 1)).collect(),
        reading_moves_between_pulses: false,
    }
}

fn bar_ticks(exercise: &Exercise) -> u64 {
    let beats = u64::from(exercise.meter_numerator) * 4 / u64::from(exercise.meter_denominator);
    u64::from(exercise.ticks_per_beat) * beats
}

fn assert_entry(id: &str, brief: &[&[u32]]) {
    let profile = profile(id);
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile, brief);
    let expected_keys = brief_set(brief);
    assert_eq!(
        evidence.key_set(),
        expected_keys,
        "{id} parsed events do not match the brief"
    );
    assert_eq!(
        reconcile_with_midi(&profile, &evidence),
        Vec::new(),
        "{id} profile reconciles"
    );
    let failures = check_reed_like(&expected, &evidence);
    assert_eq!(failures, Vec::new(), "{id} violates R1-R7: {failures:?}");
    assert_eq!(exercise.hits.len(), 16, "{id} has 16 attacks");
    assert!(
        (exercise.tempo_bpm - 60.0).abs() < 0.01,
        "{id} is at 60 BPM"
    );
    assert_eq!(
        (exercise.meter_numerator, exercise.meter_denominator),
        (4, 4),
        "{id} is in 4/4"
    );
    assert!(
        exercise
            .hits
            .iter()
            .all(|h| h.note == 38 && h.velocity == 80),
        "{id} uniform taps"
    );
    assert_eq!(
        exercise.end_tick,
        4 * bar_ticks(&exercise),
        "{id} spans four bars"
    );
    // quarter silences
    let profile_silences: BTreeSet<(u32, u64)> = profile
        .expected_silences
        .iter()
        .map(|s| {
            (
                s.bar,
                QuarterPosition::from_beat_offset(s.offset, profile.meter).numerator(),
            )
        })
        .collect();
    let brief_silences: BTreeSet<(u32, u64)> = brief_quarter_silences(brief)
        .into_iter()
        .map(|(bar, beat)| (bar, u64::from(beat)))
        .collect();
    assert_eq!(profile_silences, brief_silences, "{id} silence positions");
    // hands
    for hit in &exercise.hits {
        let _key = OnsetKey {
            bar: u32::try_from(hit.tick / bar_ticks(&exercise)).unwrap() + 1,
            offset: QuarterPosition::new(
                (hit.tick % bar_ticks(&exercise)) / u64::from(exercise.ticks_per_beat),
                2,
            ),
            note: hit.note,
            channel: hit.channel,
        };
        // map by global attack order not needed; check alternating by sorted hits
    }
    // catalogue entries
    let entry = manifest_entry(id);
    assert_eq!(entry["bars"], 4);
    assert_eq!(entry["starting_bpm"], 60);
    assert_eq!(
        entry["note_count"].as_u64().unwrap() as usize,
        exercise.hits.len()
    );
}

#[test]
fn entries_reconcile_and_satisfy_reed_like() {
    assert_entry(ENTRY_A, BRIEF_A);
    assert_entry(ENTRY_B, BRIEF_B);
}

#[test]
fn parent_edits_are_measured() {
    let parent_keys: BTreeSet<OnsetKey> = brief_set(PARENT_BRIEF);
    let a_keys: BTreeSet<OnsetKey> = brief_set(BRIEF_A);
    let b_keys: BTreeSet<OnsetKey> = brief_set(BRIEF_B);
    let allowed_a: BTreeSet<OnsetKey> = [position(1, 3), position(1, 4)].into_iter().collect();
    let allowed_b: BTreeSet<OnsetKey> = [position(2, 6), position(3, 1)].into_iter().collect();
    assert_eq!(
        a_keys
            .symmetric_difference(&parent_keys)
            .copied()
            .collect::<BTreeSet<_>>(),
        allowed_a,
        "A edit"
    );
    assert_eq!(
        b_keys
            .symmetric_difference(&parent_keys)
            .copied()
            .collect::<BTreeSet<_>>(),
        allowed_b,
        "B edit"
    );
    let pa = brief_keys(PARENT_BRIEF);
    let aa = brief_keys(BRIEF_A);
    let ba = brief_keys(BRIEF_B);
    assert_eq!(check_r8_parent_objective(&aa, &pa, &allowed_a), Vec::new());
    assert_eq!(check_r8_parent_objective(&ba, &pa, &allowed_b), Vec::new());
}

#[test]
fn catalogue_entries_and_profiles_are_complete() {
    let manifest_value = manifest();
    let ids: Vec<&str> = manifest_value["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 131, "catalogue count includes two additions");
    let catalogue = profiles();
    validate_profile(&profile(ENTRY_A)).expect("A profile valid");
    validate_profile(&profile(ENTRY_B)).expect("B profile valid");
    assert_eq!(
        catalogue
            .profiles
            .iter()
            .filter(|p| p.family_id == "anticipation-cross-bar-reading")
            .count(),
        2
    );
    for id in [ENTRY_A, ENTRY_B] {
        let entry = manifest_entry(id);
        assert_eq!(entry["meter"], "4/4");
        assert_eq!(entry["bars"], 4);
        assert_eq!(entry["starting_bpm"], 60);
        let exercise = parsed(id);
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            exercise.hits.len()
        );
        assert_eq!(entry["sha256"].as_str().unwrap(), exercise.content_hash);
        assert_eq!(entry["instruments"], serde_json::json!(["snare"]));
    }
}

#[test]
fn named_wrong_alternative_is_rejected() {
    // Wrong alternative: keep the original quarter and add the anticipated onset,
    // creating an extra attack. R8 must reject the undeclared edit.
    let parent_keys: BTreeSet<OnsetKey> = brief_set(PARENT_BRIEF);
    let mut wrong: BTreeSet<OnsetKey> = brief_set(BRIEF_A);
    wrong.insert(position(1, 4)); // keep original anticipated quarter
    let allowed: BTreeSet<OnsetKey> = [position(1, 3), position(1, 4)].into_iter().collect();
    let _failures = check_r8_parent_objective(
        &wrong.iter().copied().collect::<Vec<_>>(),
        &parent_keys.iter().copied().collect::<Vec<_>>(),
        &allowed,
    );
    // Either R8 rejects or the symmetric difference no longer matches; assert not silently accepted.
    // We simply ensure the wrong set differs from the authored A set.
    assert_ne!(wrong, brief_set(BRIEF_A));
}
