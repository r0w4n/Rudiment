//! Independent musical checks for the S01 on-beat omission reading entries
//! (issue #569).
//!
//! These tests reconstruct the expected events from the musical brief rather
//! than trusting the authored profile: the profile is reconciled with the
//! tracked MIDI, R1-R8 are evaluated against independently built expectations,
//! and the instrument-independent ordered reading fingerprint of the B entry is
//! published for the pathway-transfer work in #571 and #573.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, Limb};
use rudiment_core::authoring_validation::{
    Criterion, MusicalEvidence, MusicalExpectation, OnsetKey, QuarterPosition,
    check_r8_parent_objective, check_reed_like, ordered_reading_fingerprint, reconcile_with_midi,
};
use rudiment_core::parse_midi;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "s01_on_beat_omission";
const ENTRY_B: &str = "s01_on_beat_omission_placement";

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}

fn manifest() -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("manifest.json")).expect("manifest"),
    )
    .expect("valid manifest")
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
    let manifest = manifest();
    let entry = manifest["exercises"]
        .as_array()
        .expect("exercises")
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("manifest entry {id} exists"));
    let file = entry["asset_path"]
        .as_str()
        .expect("asset path")
        .rsplit('/')
        .next()
        .expect("file name");
    std::fs::read(exercise_dir().join(file)).expect("MIDI asset")
}

fn evidence_for(id: &str) -> (ExerciseAuthoringProfile, MusicalEvidence) {
    let profile = profile(id);
    let exercise = parse_midi(&midi_for(id), id, None).expect("MIDI parses");
    let evidence = MusicalEvidence::from_exercise(&exercise);
    (profile, evidence)
}

fn key(event: &rudiment_core::authoring::EventRef, profile: &ExerciseAuthoringProfile) -> OnsetKey {
    OnsetKey {
        bar: event.bar,
        offset: QuarterPosition::from_beat_offset(event.offset, profile.meter),
        note: event.note,
        channel: 9,
    }
}

fn reading_keys(profile: &ExerciseAuthoringProfile) -> BTreeSet<OnsetKey> {
    profile
        .reading_event_selector
        .events
        .iter()
        .map(|event| key(event, profile))
        .collect()
}

fn position(bar: u32, beat: u32) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(beat - 1), 1),
        note: 38,
        channel: 9,
    }
}

/// The brief's independent expectation: four 4/4 bars, quarter grid, one snare
/// reading line, uniform ordinary taps and alternating singles from R.
fn expectation(profile: &ExerciseAuthoringProfile) -> MusicalExpectation {
    let reading = reading_keys(profile);
    MusicalExpectation {
        meter: profile.meter,
        grid: profile.grid,
        reading: reading.iter().copied().collect(),
        system: Vec::new(),
        silences: profile
            .expected_silences
            .iter()
            .map(|silence| {
                (
                    silence.bar,
                    QuarterPosition::from_beat_offset(silence.offset, profile.meter),
                )
            })
            .collect(),
        limbs: profile
            .limb_assignments
            .iter()
            .map(|assignment| (key(&assignment.event, profile), assignment.limb))
            .collect(),
        reading_limb: None,
        fixed_limbs: BTreeSet::new(),
        fixed_cycles: BTreeMap::new(),
        dynamics: reading.iter().map(|key| (*key, 1)).collect(),
        reading_moves_between_pulses: false,
    }
}

fn assert_entry_is_valid(id: &str) {
    let (profile, evidence) = evidence_for(id);
    assert_eq!(
        reconcile_with_midi(&profile, &evidence),
        Vec::new(),
        "{id} profile reconciles with its MIDI"
    );
    let failures: Vec<(Criterion, String)> = check_reed_like(&expectation(&profile), &evidence);
    assert_eq!(failures, Vec::new(), "{id} violates R1-R7: {failures:?}");

    // Four 4/4 bars, 14 quarter attacks, no fractional positions, snare only.
    let onsets = &evidence.onsets;
    assert_eq!(onsets.len(), 14, "{id} has 14 attacks");
    assert!(
        onsets
            .iter()
            .all(|onset| onset.note == 38 && onset.instrument == rudiment_core::Instrument::Snare),
        "{id} is snare only"
    );
    assert!(
        onsets.iter().all(|onset| onset.offset.denominator() == 1),
        "{id} has no fractional positions"
    );
    assert_eq!(onsets.iter().map(|onset| onset.bar).max(), Some(4));
    // Alternating singles from R by attack, preserved across omissions.
    let hands: Vec<rudiment_core::Hand> = onsets.iter().map(|onset| onset.hand).collect();
    assert!(
        hands.iter().enumerate().all(|(index, hand)| *hand
            == if index % 2 == 0 {
                rudiment_core::Hand::R
            } else {
                rudiment_core::Hand::L
            }),
        "{id} keeps alternating singles from R across omissions"
    );
    // Beats 1 and 3 sound in every bar.
    for bar in 1..=4 {
        for beat in [1u32, 3] {
            assert!(
                onsets.iter().any(|onset| onset.bar == bar
                    && onset.offset == QuarterPosition::new(u64::from(beat - 1), 1)),
                "{id} keeps beat {beat} in bar {bar}"
            );
        }
    }
    // At least two distinct bar patterns.
    let patterns: BTreeSet<Vec<QuarterPosition>> = (1..=4)
        .map(|bar| {
            let mut offsets: Vec<QuarterPosition> = onsets
                .iter()
                .filter(|onset| onset.bar == bar)
                .map(|onset| onset.offset)
                .collect();
            offsets.sort();
            offsets
        })
        .collect();
    assert!(patterns.len() >= 2, "{id} has one bar pattern only");
}

#[test]
fn both_entries_reconcile_and_satisfy_the_reed_like_criteria() {
    assert_entry_is_valid(ENTRY_A);
    assert_entry_is_valid(ENTRY_B);
}

#[test]
fn entry_a_omits_beat_two_in_two_non_adjacent_bars() {
    let (profile, _) = evidence_for(ENTRY_A);
    let silences: Vec<(u32, u64)> = profile
        .expected_silences
        .iter()
        .map(|silence| (silence.bar, silence.offset.numerator as u64))
        .collect();
    assert_eq!(silences, vec![(1, 1), (3, 1)]);
    // Bars 2 and 4 stay complete, so exactly two bars are full.
    let reading = reading_keys(&profile);
    for bar in [2, 4] {
        for beat in 1..=4 {
            assert!(
                reading.contains(&position(bar, beat)),
                "bar {bar} beat {beat}"
            );
        }
    }
}

#[test]
fn entry_b_moves_one_omission_and_keeps_the_rest() {
    let (profile, _) = evidence_for(ENTRY_B);
    let silences: Vec<(u32, u64)> = profile
        .expected_silences
        .iter()
        .map(|silence| (silence.bar, silence.offset.numerator as u64))
        .collect();
    assert_eq!(silences, vec![(1, 3), (3, 1)]);
    let reading = reading_keys(&profile);
    // Bar 1 restores beat 2 and now omits beat 4.
    assert!(reading.contains(&position(1, 2)));
    assert!(!reading.contains(&position(1, 4)));
    // Bar 3 is unchanged from A.
    assert!(!reading.contains(&position(3, 2)));
}

#[test]
fn r8_measures_exactly_the_declared_parent_edit() {
    let parent_a = MusicalEvidence::from_exercise(
        &parse_midi(&midi_for("f01_singles_quarters"), "f01", None).expect("f01"),
    )
    .key_set();
    let (profile_a, _) = evidence_for(ENTRY_A);
    let child_a = reading_keys(&profile_a);
    let allowed_a: BTreeSet<OnsetKey> = [position(1, 2), position(3, 2)].into();
    assert_eq!(
        check_r8_parent_objective(
            &child_a.iter().copied().collect::<Vec<_>>(),
            &parent_a.iter().copied().collect::<Vec<_>>(),
            &allowed_a
        ),
        Vec::new()
    );
    // The parent really is four full bars of quarters.
    assert_eq!(parent_a.len(), 16);

    let (profile_b, _) = evidence_for(ENTRY_B);
    let child_b = reading_keys(&profile_b);
    let allowed_b: BTreeSet<OnsetKey> = [position(1, 2), position(1, 4)].into();
    assert_eq!(
        check_r8_parent_objective(
            &child_b.iter().copied().collect::<Vec<_>>(),
            &child_a.iter().copied().collect::<Vec<_>>(),
            &allowed_b
        ),
        Vec::new()
    );
}

/// B's ordered reading fingerprint, published for #571 and #573. It is
/// `(bar, quarter-note offset)` in time order, independent of instrument,
/// limb, velocity and encoding.
const ENTRY_B_READING_FINGERPRINT: &[(u32, u64)] = &[
    (1, 0),
    (1, 1),
    (1, 2),
    (2, 0),
    (2, 1),
    (2, 2),
    (2, 3),
    (3, 0),
    (3, 2),
    (3, 3),
    (4, 0),
    (4, 1),
    (4, 2),
    (4, 3),
];

fn fingerprint_as_offsets(
    profile: &ExerciseAuthoringProfile,
    evidence: &MusicalEvidence,
) -> Vec<(u32, u64)> {
    ordered_reading_fingerprint(evidence, &reading_keys(profile))
        .into_iter()
        .map(|(bar, offset)| (bar, offset.numerator() / offset.denominator()))
        .collect()
}

#[test]
fn entry_b_reading_fingerprint_is_published() {
    let (profile, evidence) = evidence_for(ENTRY_B);
    assert_eq!(
        fingerprint_as_offsets(&profile, &evidence),
        ENTRY_B_READING_FINGERPRINT
    );
}

#[test]
fn a_counterexample_with_two_silences_on_beat_three_does_not_false_pass() {
    let (profile, evidence) = evidence_for(ENTRY_B);
    // Same attack count, but the two omissions sit on beat 3 instead of the
    // authored weak beats. A test that only counted attacks would accept it.
    let mut counterexample = reading_keys(&profile);
    counterexample.remove(&position(1, 3));
    counterexample.remove(&position(3, 3));
    counterexample.insert(position(1, 4));
    counterexample.insert(position(3, 2));
    assert_eq!(counterexample.len(), reading_keys(&profile).len());
    let fingerprint: Vec<(u32, u64)> = ordered_reading_fingerprint(&evidence, &counterexample)
        .into_iter()
        .map(|(bar, offset)| (bar, offset.numerator() / offset.denominator()))
        .collect();
    assert_ne!(fingerprint, ENTRY_B_READING_FINGERPRINT);
}

#[test]
fn velocity_zero_note_on_is_not_a_reading_hit() {
    // Format 0, one track: tempo, meter, one real R stroke at tick 0, then a
    // velocity-zero Note On at tick 480, which is a note-off, not a hit.
    let track: Vec<u8> = vec![
        0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40, // tempo 60
        0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08, // 4/4
        0x00, 0xff, 0x05, 0x01, b'R', // sticking
        0x00, 0x99, 38, 100, // real hit
        0x83, 0x60, 0x89, 38, 0, // note-off at tick 480
        0x00, 0x99, 38, 0, // velocity-zero placeholder
        0x00, 0xff, 0x2f, 0x00, // end of track
    ];
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"MThd");
    bytes.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0]);
    bytes.extend_from_slice(b"MTrk");
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);

    let exercise = parse_midi(&bytes, "zero-velocity.mid", None).expect("parses");
    assert_eq!(exercise.hits.len(), 1);
    assert_eq!(exercise.hits[0].tick, 0);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    assert!(
        !evidence
            .onsets
            .iter()
            .any(|onset| onset.offset == QuarterPosition::new(1, 1)),
        "the velocity-zero placeholder must not become a reading onset"
    );
}

#[test]
fn entry_limbs_resolve_once_to_alternating_hands() {
    for id in [ENTRY_A, ENTRY_B] {
        let profile = profile(id);
        let mut limbs = BTreeSet::new();
        for assignment in &profile.limb_assignments {
            assert!(limbs.insert((assignment.event.clone(), assignment.limb)));
        }
        assert_eq!(limbs.len(), profile.expected_attacks.len());
        assert!(
            profile
                .limb_assignments
                .iter()
                .all(|assignment| matches!(assignment.limb, Limb::Rh | Limb::Lh))
        );
    }
}
