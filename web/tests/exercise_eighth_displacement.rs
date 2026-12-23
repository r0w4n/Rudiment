//! Independent musical checks for the S04 eighth-displacement reading family
//! (issue #572).
//!
//! The expected events are reconstructed from the musical brief as literal
//! per-bar eighth-grid positions, never from the authored profile. Each step
//! is an exact one-quarter-to-adjacent-eighth delay measured against its
//! declared parent, the Reed-like criteria are evaluated against the
//! independent expectation, and the matched assessment is checked for equal
//! demand, a distinct reading fingerprint and separation from teaching and
//! scoring. Negative cases reject a balanced edit that keeps the original
//! attack and a shifted copy of a teaching study.

use rudiment_core::authoring::{
    AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb, SequenceKind,
    validate_profile, validate_sequence,
};
use rudiment_core::authoring_validation::{
    Criterion, MusicalDifference, MusicalEvidence, MusicalExpectation, OnsetKey, QuarterPosition,
    check_r8_parent_objective, check_reed_like, compare, ordered_reading_fingerprint,
    reconcile_with_midi, shortest_bar_period,
};
use rudiment_core::difficulty::DifficultyProfile;
use rudiment_core::metadata::SkillTag;
use rudiment_core::{Exercise, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "s04_eighth_displacement";
const ENTRY_B: &str = "s04_eighth_displacement_placement";
const ASSESSMENT: &str = "s04_eighth_displacement_assessment";
/// #571 B, the underlying quarter/offbeat reference.
const PARENT: &str = "s03_isolated_offbeat_placement";

/// #571 B: two inherited offbeats at bar 2 1& and bar 4 2&.
const BRIEF_PARENT: &[&[u32]] = &[&[0, 2, 4], &[0, 1, 2, 4, 6], &[0, 4, 6], &[0, 2, 3, 4, 6]];

/// A: #571 B with the bar-1 beat-3 quarter delayed to 3&.
const BRIEF_A: &[&[u32]] = &[&[0, 2, 5], &[0, 1, 2, 4, 6], &[0, 4, 6], &[0, 2, 3, 4, 6]];

/// B: A with the bar-3 beat-3 quarter delayed to 3&.
const BRIEF_B: &[&[u32]] = &[&[0, 2, 5], &[0, 1, 2, 4, 6], &[0, 5, 6], &[0, 2, 3, 4, 6]];

/// Assessment: the same two delays applied to the complementary bars (2 and 4)
/// of #571 B.
const BRIEF_ASSESSMENT: &[&[u32]] = &[&[0, 2, 4], &[0, 1, 2, 5, 6], &[0, 4, 6], &[0, 2, 3, 5, 6]];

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

/// An eighth-grid position: `eighths` counts half-beats from the bar start.
fn position(bar: u32, eighths: u32) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighths), 2),
        note: 38,
        channel: 9,
    }
}

fn brief_keys(brief: &[&[u32]]) -> Vec<OnsetKey> {
    brief
        .iter()
        .enumerate()
        .flat_map(|(index, positions)| {
            positions
                .iter()
                .map(move |eighths| position(index as u32 + 1, *eighths))
        })
        .collect()
}

fn brief_set(brief: &[&[u32]]) -> BTreeSet<OnsetKey> {
    brief_keys(brief).into_iter().collect()
}

/// The quarter beats the brief leaves silent, as `(bar, beat)`.
fn brief_quarter_silences(brief: &[&[u32]]) -> Vec<(u32, u32)> {
    let mut silences = Vec::new();
    for (index, positions) in brief.iter().enumerate() {
        for beat in 1..=4u32 {
            let eighth = (beat - 1) * 2;
            if !positions.contains(&eighth) {
                silences.push((index as u32 + 1, beat));
            }
        }
    }
    silences
}

fn brief_expectation(profile: &ExerciseAuthoringProfile, brief: &[&[u32]]) -> MusicalExpectation {
    let reading = brief_keys(brief);
    let limbs: BTreeMap<OnsetKey, Limb> = reading
        .iter()
        .enumerate()
        .map(|(index, key)| (*key, if index % 2 == 0 { Limb::Rh } else { Limb::Lh }))
        .collect();
    MusicalExpectation {
        meter: profile.meter,
        grid: profile.grid,
        reading: reading.clone(),
        system: Vec::new(),
        silences: brief_quarter_silences(brief)
            .into_iter()
            .map(|(bar, beat)| (bar, QuarterPosition::new(u64::from(beat - 1), 1)))
            .collect(),
        limbs,
        reading_limb: None,
        fixed_limbs: BTreeSet::new(),
        fixed_cycles: BTreeMap::new(),
        dynamics: reading.into_iter().map(|key| (key, 1)).collect(),
        reading_moves_between_pulses: false,
    }
}

fn bar_ticks(exercise: &Exercise) -> u64 {
    let beats = u64::from(exercise.meter_numerator) * 4 / u64::from(exercise.meter_denominator);
    u64::from(exercise.ticks_per_beat) * beats
}

fn notes_are_single_short_taps(exercise: &Exercise) -> bool {
    let bar = bar_ticks(exercise);
    let durations: BTreeSet<u64> = exercise
        .hits
        .iter()
        .filter_map(|hit| hit.raw_duration_ticks)
        .collect();
    if durations.len() != 1 {
        return false;
    }
    let duration = *durations.first().expect("one duration");
    duration <= u64::from(exercise.ticks_per_beat)
        && exercise
            .hits
            .iter()
            .all(|hit| hit.tick / bar == (hit.tick + duration.saturating_sub(1)) / bar)
}

fn quarter_keys(keys: &BTreeSet<OnsetKey>) -> BTreeSet<OnsetKey> {
    keys.iter()
        .copied()
        .filter(|key| key.offset.denominator() == 1)
        .collect()
}

fn offbeat_keys(keys: &BTreeSet<OnsetKey>) -> BTreeSet<OnsetKey> {
    keys.iter()
        .copied()
        .filter(|key| key.offset.denominator() == 2)
        .collect()
}

fn assert_entry(id: &str, brief: &[&[u32]]) {
    let profile = profile(id);
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile, brief);
    let expected_keys = brief_set(brief);

    // Independent reconstruction: the parsed onsets are exactly the brief.
    assert_eq!(
        evidence.key_set(),
        expected_keys,
        "{id} parsed events do not match the brief"
    );
    assert_eq!(
        reconcile_with_midi(&profile, &evidence),
        Vec::new(),
        "{id} profile reconciles with its MIDI"
    );
    let failures: Vec<(Criterion, String)> = check_reed_like(&expected, &evidence);
    assert_eq!(failures, Vec::new(), "{id} violates R1-R7: {failures:?}");

    // Exactly 16 attacks, four complete bars and short non-tied taps.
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
            .all(|hit| hit.note == 38 && hit.velocity == 80),
        "{id} uses uniform snare taps at velocity 80"
    );
    assert_eq!(
        exercise.end_tick,
        4 * bar_ticks(&exercise),
        "{id} spans four bars"
    );
    assert!(
        notes_are_single_short_taps(&exercise),
        "{id} must use separate short taps, not a sustained or tied note"
    );

    // No subdivision other than quarters and eighths.
    assert!(
        evidence
            .onsets
            .iter()
            .all(|onset| matches!(onset.offset.denominator(), 1 | 2)),
        "{id} introduces a deeper subdivision"
    );

    // Alternating singles from R by attack, preserved across the displacements.
    let hands: Vec<rudiment_core::Hand> = evidence.onsets.iter().map(|onset| onset.hand).collect();
    assert!(
        hands.iter().enumerate().all(|(index, hand)| *hand
            == if index % 2 == 0 {
                rudiment_core::Hand::R
            } else {
                rudiment_core::Hand::L
            }),
        "{id} keeps alternating singles from R across displacements"
    );
}

#[test]
fn all_entries_reconcile_and_satisfy_the_reed_like_criteria() {
    assert_entry(ENTRY_A, BRIEF_A);
    assert_entry(ENTRY_B, BRIEF_B);
    assert_entry(ASSESSMENT, BRIEF_ASSESSMENT);
}

/// Each step must remove exactly one sounded quarter and add exactly the
/// adjacent eighth, leaving every other attack in place.
fn assert_exact_delay(
    child: &BTreeSet<OnsetKey>,
    parent: &BTreeSet<OnsetKey>,
    bar: u32,
    quarter_eighth: u32,
) {
    let removed: BTreeSet<OnsetKey> = parent.difference(child).copied().collect();
    let added: BTreeSet<OnsetKey> = child.difference(parent).copied().collect();
    let original = position(bar, quarter_eighth);
    let delayed = position(bar, quarter_eighth + 1);
    assert_eq!(
        removed,
        [original].into_iter().collect(),
        "exactly the bar-{bar} quarter is removed"
    );
    assert_eq!(
        added,
        [delayed].into_iter().collect(),
        "exactly the adjacent eighth is added"
    );
    assert_eq!(
        original.offset.denominator(),
        1,
        "the removed event is a quarter"
    );
    assert_eq!(added.iter().next().unwrap().offset.denominator(), 2);
    assert!(
        !child.contains(&original),
        "the original attack must not remain"
    );
    assert_eq!(child.len(), parent.len(), "the total attack count is kept");
    assert_eq!(child.len(), 16);
}

#[test]
fn each_teaching_step_delays_exactly_one_quarter_to_an_adjacent_eighth() {
    let parent = brief_set(BRIEF_PARENT);
    let a = brief_set(BRIEF_A);
    let b = brief_set(BRIEF_B);
    assert_exact_delay(&a, &parent, 1, 4);
    assert_exact_delay(&b, &a, 3, 4);
    // The two inherited offbeats survive both steps.
    for inherited in [position(2, 1), position(4, 3)] {
        assert!(a.contains(&inherited));
        assert!(b.contains(&inherited));
    }
    // The inherited weak-beat gaps survive as well.
    for gap in [position(1, 6), position(3, 2)] {
        assert!(!a.contains(&gap) && !b.contains(&gap));
    }
    // And the tracked MIDI agrees with the brief-derived sets.
    for (id, brief) in [(ENTRY_A, BRIEF_A), (ENTRY_B, BRIEF_B)] {
        assert_eq!(
            MusicalEvidence::from_exercise(&parsed(id)).key_set(),
            brief_set(brief)
        );
    }
}

#[test]
fn a_balanced_counterexample_that_keeps_the_original_attack_is_rejected() {
    // Same 16 attacks and one added eighth, but the bar-1 beat 3 stays and a
    // different quarter is deleted. Count balance alone must not pass.
    let parent = brief_set(BRIEF_PARENT);
    let mut counterexample = parent.clone();
    counterexample.remove(&position(1, 2));
    counterexample.insert(position(1, 5));
    assert_eq!(counterexample.len(), parent.len());
    assert!(counterexample.contains(&position(1, 4)));
    let removed: BTreeSet<OnsetKey> = parent.difference(&counterexample).copied().collect();
    let added: BTreeSet<OnsetKey> = counterexample.difference(&parent).copied().collect();
    assert_eq!(removed, [position(1, 2)].into_iter().collect());
    assert_eq!(added, [position(1, 5)].into_iter().collect());
    // It is not the declared edit: the original quarter is still present.
    let declared_removed = position(1, 4);
    assert!(!removed.contains(&declared_removed));

    // The S04 A profile rejects it as well: one expected event is missing and
    // the un-moved quarter is unexpected.
    let errors = reconcile_with_midi(
        &profile(ENTRY_A),
        &MusicalEvidence::from_hits(
            profile(ENTRY_A).meter,
            480,
            &counterexample_midi_hits(&counterexample),
        ),
    );
    assert!(!errors.is_empty(), "the balanced counterexample must fail");
}

/// Build just enough parsed hits for the counterexample by parsing a raw SMF.
fn counterexample_midi_hits(keys: &BTreeSet<OnsetKey>) -> Vec<rudiment_core::ExpectedHit> {
    let events: Vec<(u32, u32)> = keys
        .iter()
        .map(|key| {
            let tick = (key.bar - 1) * 4 * 480
                + (key.offset.numerator() as u32 * 480) / key.offset.denominator() as u32;
            (tick, 120)
        })
        .collect();
    parse_midi(&build_midi(&events), "counterexample.mid", None)
        .expect("counterexample parses")
        .hits
}

fn vlq(mut value: u32, out: &mut Vec<u8>) {
    let mut bytes = vec![(value & 0x7f) as u8];
    value >>= 7;
    while value > 0 {
        bytes.push(((value & 0x7f) as u8) | 0x80);
        value >>= 7;
    }
    out.extend(bytes.iter().rev());
}

/// Format-0 4/4 60 BPM snare file from `(tick, duration)` events, ending after
/// four bars. Sticking is omitted deliberately: onset identity does not depend
/// on it.
fn build_midi(events: &[(u32, u32)]) -> Vec<u8> {
    let mut timed: Vec<(u32, u8)> = Vec::new();
    for (tick, duration) in events {
        timed.push((*tick, 1));
        timed.push((tick + duration, 0));
    }
    timed.sort();
    let mut track = Vec::new();
    let mut last = 0;
    track.extend([0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40]);
    track.extend([0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08]);
    for (tick, kind) in timed {
        vlq(tick - last, &mut track);
        last = tick;
        if kind == 1 {
            track.extend([0x99, 38, 80]);
        } else {
            track.extend([0x89, 38, 0]);
        }
    }
    let end = 4 * 4 * 480;
    vlq(end - last, &mut track);
    track.extend([0xff, 0x2f, 0x00]);

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"MThd");
    bytes.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0]);
    bytes.extend_from_slice(b"MTrk");
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    bytes
}

#[test]
fn r8_measures_exactly_each_declared_parent_edit() {
    let parent_keys: BTreeSet<OnsetKey> = MusicalEvidence::from_exercise(&parsed(PARENT)).key_set();
    let a = brief_set(BRIEF_A);
    let allowed_a: BTreeSet<OnsetKey> = [position(1, 4), position(1, 5)].into();
    assert_eq!(
        check_r8_parent_objective(
            &a.iter().copied().collect::<Vec<_>>(),
            &parent_keys.iter().copied().collect::<Vec<_>>(),
            &allowed_a
        ),
        Vec::new()
    );

    let b = brief_set(BRIEF_B);
    let allowed_b: BTreeSet<OnsetKey> = [position(3, 4), position(3, 5)].into();
    assert_eq!(
        check_r8_parent_objective(
            &b.iter().copied().collect::<Vec<_>>(),
            &a.iter().copied().collect::<Vec<_>>(),
            &allowed_b
        ),
        Vec::new()
    );
}

#[test]
fn entries_are_chained_teaching_entries() {
    let a = profile(ENTRY_A);
    let b = profile(ENTRY_B);
    assert_eq!(a.role, LearningRole::Teaching);
    assert_eq!(b.role, LearningRole::Teaching);
    assert_eq!(a.progression_parent.as_deref(), Some(PARENT));
    assert_eq!(b.progression_parent.as_deref(), Some(ENTRY_A));
    assert_eq!(a.assessment_reference, None);
    assert_eq!(b.assessment_reference, None);
}

#[test]
fn entry_limbs_resolve_once_to_alternating_hands() {
    for id in [ENTRY_A, ENTRY_B, ASSESSMENT] {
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

#[test]
fn assessment_role_and_reference_are_explicit_and_stay_out_of_teaching() {
    let assessment = profile(ASSESSMENT);
    assert_eq!(assessment.role, LearningRole::Assessment);
    assert_eq!(
        assessment.assessment_reference.as_deref(),
        Some(ENTRY_B),
        "the assessment references the taught B form"
    );
    assert_eq!(assessment.progression_parent, None);
    assert_eq!(assessment.expected_parent_edit, None);
    validate_profile(&assessment).expect("the assessment profile is valid");

    // It is never used as a prerequisite or recommended next step.
    for entry in manifest()["exercises"].as_array().expect("exercises") {
        let prerequisites: Vec<&str> = entry["metadata"]["prerequisites"]
            .as_array()
            .map(|list| list.iter().filter_map(|value| value.as_str()).collect())
            .unwrap_or_default();
        assert!(
            !prerequisites.contains(&ASSESSMENT),
            "{} must not depend on assessment material",
            entry["id"]
        );
    }

    // The authoring contract rejects assessment material in ordinary
    // sequences even though it carries qualifying skill tags.
    let catalogue = profiles().profiles;
    for kind in [
        SequenceKind::Teaching,
        SequenceKind::Prerequisite,
        SequenceKind::Recommendation,
    ] {
        assert!(
            validate_sequence(&catalogue, &[ASSESSMENT], kind).is_err(),
            "assessment material must be rejected from a {kind:?} sequence"
        );
    }
}

#[test]
fn assessment_is_equal_demand_to_b_not_a_harder_study() {
    let b_entry = manifest_entry(ENTRY_B);
    let assessment_entry = manifest_entry(ASSESSMENT);
    let b: DifficultyProfile =
        serde_json::from_value(b_entry["metadata"]["difficulty"].clone()).expect("B profile");
    let assessment: DifficultyProfile =
        serde_json::from_value(assessment_entry["metadata"]["difficulty"].clone())
            .expect("assessment profile");

    // Exact equality is required for these dimensions.
    assert_eq!(
        b.features.subdivision_depth,
        assessment.features.subdivision_depth
    );
    assert_eq!(b.features.density, assessment.features.density);
    assert_eq!(
        b.features.offbeat_onset_share,
        assessment.features.offbeat_onset_share
    );
    assert_eq!(
        b.features.omitted_downbeat_share,
        assessment.features.omitted_downbeat_share
    );
    assert_eq!(b.features.limb_count, assessment.features.limb_count);
    assert_eq!(
        b.features.simultaneous_hit_share,
        assessment.features.simultaneous_hit_share
    );
    assert_eq!(
        b.features.displaced_accent_share,
        assessment.features.displaced_accent_share
    );
    assert_eq!(
        b.features.velocity_spread,
        assessment.features.velocity_spread
    );
    assert_eq!(b.features.flam_density, assessment.features.flam_density);
    assert_eq!(b.features.drag_density, assessment.features.drag_density);
    assert_eq!(b.features.flam_density, 0.0);
    assert_eq!(b.features.drag_density, 0.0);

    // These are measured and equal too, so there is no hidden demand increase
    // to explain: phrase length, pattern entropy and peak density all match.
    assert_eq!(b.features.phrase_length, assessment.features.phrase_length);
    assert_eq!(
        b.features.pattern_entropy,
        assessment.features.pattern_entropy
    );
    assert_eq!(b.features.peak_density, assessment.features.peak_density);
    assert_eq!(
        b.features.repetition_share,
        assessment.features.repetition_share
    );

    // Equal demand, not a difficulty increase: the syncopation composite is
    // identical.
    assert_eq!(
        b.composite(SkillTag::Syncopation).score,
        assessment.composite(SkillTag::Syncopation).score
    );

    // Same surface: meter, voice, technique and hand band.
    for field in ["meter", "gm_notes", "instruments", "technique_tags"] {
        assert_eq!(
            b_entry[field], assessment_entry[field],
            "the assessment keeps the same {field}"
        );
    }
    assert_eq!(b_entry["bars"], assessment_entry["bars"]);
    assert_eq!(b_entry["starting_bpm"], assessment_entry["starting_bpm"]);
    assert_eq!(b_entry["note_count"], assessment_entry["note_count"]);
    assert_eq!(b.features.limb_count, 2);
    assert_eq!(
        b.features.sticking_alternation,
        assessment.features.sticking_alternation
    );
}

fn canonical_rotation(keys: &BTreeSet<OnsetKey>) -> Vec<(u32, QuarterPosition)> {
    let bars: Vec<Vec<QuarterPosition>> = (1..=4)
        .map(|bar| {
            keys.iter()
                .filter(|key| key.bar == bar)
                .map(|key| key.offset)
                .collect()
        })
        .collect();
    (0..4)
        .map(|shift| {
            let mut rotated = Vec::new();
            for index in 0..4 {
                for offset in &bars[(index + shift) % 4] {
                    rotated.push((index as u32 + 1, *offset));
                }
            }
            rotated
        })
        .min()
        .expect("at least one rotation")
}

#[test]
fn assessment_is_not_a_clone_a_shifted_copy_or_a_padded_repeat() {
    let assessment_evidence = MusicalEvidence::from_exercise(&parsed(ASSESSMENT));
    let assessment_keys = assessment_evidence.key_set();

    let cases: [(&str, BTreeSet<OnsetKey>); 3] = [
        (
            PARENT,
            MusicalEvidence::from_exercise(&parsed(PARENT)).key_set(),
        ),
        (ENTRY_A, brief_set(BRIEF_A)),
        (ENTRY_B, brief_set(BRIEF_B)),
    ];
    for (id, keys) in cases {
        let difference = compare(
            &assessment_keys.iter().copied().collect::<Vec<_>>(),
            &keys.iter().copied().collect::<Vec<_>>(),
        );
        assert!(
            matches!(
                difference,
                MusicalDifference::Added(_)
                    | MusicalDifference::Removed(_)
                    | MusicalDifference::Different
            ),
            "{id} must not be a clone or a shifted/retimed copy: {difference:?}"
        );
        assert_ne!(
            canonical_rotation(&assessment_keys),
            canonical_rotation(&keys)
        );
    }

    // Not repeated padding of a shorter bar cell either.
    assert_eq!(
        shortest_bar_period(&assessment_keys.iter().copied().collect::<Vec<_>>()),
        None
    );

    // The ordered reading fingerprint differs from every teaching study.
    let assessment_fingerprint =
        ordered_reading_fingerprint(&assessment_evidence, &assessment_keys);
    for (id, brief) in [
        (ENTRY_A, BRIEF_A),
        (ENTRY_B, BRIEF_B),
        (PARENT, BRIEF_PARENT),
    ] {
        let evidence = MusicalEvidence::from_exercise(&parsed(id));
        assert_ne!(
            assessment_fingerprint,
            ordered_reading_fingerprint(&evidence, &brief_set(brief)),
            "{id} shares the assessment's ordered reading fingerprint"
        );
    }
}

#[test]
fn assessment_has_two_displacements_four_offbeats_and_four_missing_quarters() {
    let parent = brief_set(BRIEF_PARENT);
    let assessment = brief_set(BRIEF_ASSESSMENT);
    assert_eq!(assessment.len(), 16);
    assert_eq!(offbeat_keys(&assessment).len(), 4, "four eighth offbeats");
    assert_eq!(
        quarter_keys(&assessment).len(),
        12,
        "twelve quarters remain"
    );
    // A full 4/4 grid has 16 quarters, so four are missing.
    assert_eq!(16 - quarter_keys(&assessment).len(), 4);

    let removed: BTreeSet<OnsetKey> = parent.difference(&assessment).copied().collect();
    let added: BTreeSet<OnsetKey> = assessment.difference(&parent).copied().collect();
    assert_eq!(
        removed,
        [position(2, 4), position(4, 4)].into_iter().collect(),
        "two bar beat-3 quarters are removed"
    );
    assert_eq!(
        added,
        [position(2, 5), position(4, 5)].into_iter().collect(),
        "each is replaced by the adjacent 3& eighth"
    );
    // The inherited offbeats stay: bar 2 1& and bar 4 2&.
    assert!(assessment.contains(&position(2, 1)));
    assert!(assessment.contains(&position(4, 3)));
    // The two inherited weak-beat gaps stay silent.
    assert!(!assessment.contains(&position(1, 6)));
    assert!(!assessment.contains(&position(3, 2)));
}

#[test]
fn assessment_loads_independently_and_shares_no_identity_with_b() {
    let b = manifest_entry(ENTRY_B);
    let assessment = manifest_entry(ASSESSMENT);
    assert_ne!(b["id"], assessment["id"]);
    assert_ne!(
        b["sha256"], assessment["sha256"],
        "different content means a different exercise identity and score history"
    );
    assert_ne!(b["asset_path"], assessment["asset_path"]);

    // Loading it alone, without any teaching exercise in memory, yields its
    // own complete four-bar exercise.
    let exercise = parsed(ASSESSMENT);
    assert_ne!(exercise.id, ENTRY_B);
    assert_eq!(exercise.hits.len(), 16);
    assert_eq!(
        exercise.content_hash,
        assessment["sha256"].as_str().unwrap()
    );
    assert_eq!(exercise.end_tick, 4 * bar_ticks(&exercise));
    assert_eq!(
        exercise.track_names,
        vec!["Displacement assessment".to_string()]
    );
}
