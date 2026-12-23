//! Independent musical checks for the S03 isolated-offbeat reading entries
//! (issue #571).
//!
//! The expected events are reconstructed from the musical brief as literal
//! per-bar eighth-grid positions, never from the authored profile. The profile
//! is reconciled with the tracked MIDI, the Reed-like criteria are evaluated
//! against the independent expectation, and the quarter skeleton, per-bar
//! offbeat placement, exact silences, final bar span and short non-tied taps
//! are asserted. Negative cases show that continuous eighths and an offbeat
//! that substitutes for a quarter are rejected even when the attack count
//! still looks plausible.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb};
use rudiment_core::authoring_validation::{
    Criterion, MusicalEvidence, MusicalExpectation, OnsetKey, QuarterPosition,
    check_r8_parent_objective, check_reed_like, ordered_reading_fingerprint, reconcile_with_midi,
};
use rudiment_core::{Exercise, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "s03_isolated_offbeat";
const ENTRY_B: &str = "s03_isolated_offbeat_placement";
const ON_BEAT_PARENT: &str = "s01_on_beat_omission_placement";

/// The brief for A, one entry per bar: eighth-grid positions in beats.
///
/// A copies every quarter onset and both weak-beat omissions of S01 B, then
/// adds one isolated offbeat at 1& in each previously full bar (bars 2 and 4).
const BRIEF_A: &[&[u32]] = &[&[0, 2, 4], &[0, 1, 2, 4, 6], &[0, 4, 6], &[0, 1, 2, 4, 6]];

/// The brief for B: the bar-4 offbeat moves from 1& to 2&; bar 2 stays at 1&.
const BRIEF_B: &[&[u32]] = &[&[0, 2, 4], &[0, 1, 2, 4, 6], &[0, 4, 6], &[0, 2, 3, 4, 6]];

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

fn quarter_keys(evidence: &MusicalEvidence) -> BTreeSet<OnsetKey> {
    evidence
        .key_set()
        .into_iter()
        .filter(|key| key.offset.denominator() == 1)
        .collect()
}

fn offbeat_keys(evidence: &MusicalEvidence) -> BTreeSet<OnsetKey> {
    evidence
        .key_set()
        .into_iter()
        .filter(|key| key.offset.denominator() == 2)
        .collect()
}

fn assert_entry(id: &str, brief: &[&[u32]]) {
    let profile = profile(id);
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile, brief);
    let expected_keys: BTreeSet<OnsetKey> = expected.reading.iter().copied().collect();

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

    // Every position on the eighth grid is either expected or silent.
    for bar in 1..=4u32 {
        for eighths in 0..8u32 {
            let key = position(bar, eighths);
            if !expected_keys.contains(&key) {
                assert!(
                    !evidence.key_set().contains(&key),
                    "{id} has an onset outside the expected set at bar {bar} eighth {eighths}"
                );
            }
        }
    }

    // Exactly 16 attacks, four complete bars, and short non-tied taps.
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

    // No subdivision other than quarters and isolated eighths.
    assert!(
        evidence
            .onsets
            .iter()
            .all(|onset| matches!(onset.offset.denominator(), 1 | 2)),
        "{id} introduces a deeper subdivision"
    );
    // Exactly two offbeats, at most one per bar, so each is isolated.
    let offbeats = offbeat_keys(&evidence);
    assert_eq!(offbeats.len(), 2, "{id} has two offbeats");
    let offbeat_bars: BTreeSet<u32> = offbeats.iter().map(|key| key.bar).collect();
    assert_eq!(offbeat_bars.len(), 2, "{id} offbeats are in separate bars");
    assert_eq!(
        offbeats.iter().filter(|key| key.bar == 1).count()
            + offbeats.iter().filter(|key| key.bar == 3).count(),
        0,
        "{id} only adds offbeats to the previously full bars"
    );
    // The offbeat share is 2/16, below the dense offbeat stage's 0.5 floor.
    let share = offbeats.len() as f64 / evidence.onsets.len() as f64;
    assert!((share - 0.125).abs() < f64::EPSILON, "{id} offbeat share");
    assert!(share < 0.5, "{id} stays below the dense offbeat floor");

    // Alternating singles from R by attack, preserved across the omissions.
    let hands: Vec<rudiment_core::Hand> = evidence.onsets.iter().map(|onset| onset.hand).collect();
    assert!(
        hands.iter().enumerate().all(|(index, hand)| *hand
            == if index % 2 == 0 {
                rudiment_core::Hand::R
            } else {
                rudiment_core::Hand::L
            }),
        "{id} keeps alternating singles from R across omissions and offbeats"
    );
}

#[test]
fn both_entries_reconcile_and_satisfy_the_reed_like_criteria() {
    assert_entry(ENTRY_A, BRIEF_A);
    assert_entry(ENTRY_B, BRIEF_B);
}

#[test]
fn entry_a_keeps_the_parent_quarter_skeleton_and_adds_isolated_offbeats() {
    let parent = MusicalEvidence::from_exercise(&parsed(ON_BEAT_PARENT)).key_set();
    let evidence = MusicalEvidence::from_exercise(&parsed(ENTRY_A));
    // Quarter-set equality with S01 B: no quarter is removed or moved.
    assert_eq!(quarter_keys(&evidence), parent);
    // Per-bar eighth positions: one 1& offbeat in bars 2 and 4 only.
    let per_bar: BTreeMap<u32, Vec<u64>> =
        offbeat_keys(&evidence)
            .into_iter()
            .fold(BTreeMap::new(), |mut map, key| {
                map.entry(key.bar).or_default().push(key.offset.numerator());
                map
            });
    assert_eq!(
        per_bar,
        BTreeMap::from([(2, vec![1]), (4, vec![1])]),
        "A places one offbeat at 1& in each full bar"
    );
    // Both inherited omissions remain silent on the quarter grid.
    for (bar, beat) in [(1u32, 4u32), (3, 2)] {
        assert!(
            !evidence.key_set().contains(&position(bar, (beat - 1) * 2)),
            "bar {bar} beat {beat} stays silent"
        );
    }
}

#[test]
fn entry_b_moves_only_one_offbeat_from_one_and_to_two_and() {
    let a: BTreeSet<OnsetKey> = brief_keys(BRIEF_A).into_iter().collect();
    let b: BTreeSet<OnsetKey> = brief_keys(BRIEF_B).into_iter().collect();
    let changed: BTreeSet<OnsetKey> = a.symmetric_difference(&b).copied().collect();
    assert_eq!(
        changed,
        [position(4, 1), position(4, 3)].into_iter().collect(),
        "only the bar-4 offbeat moves"
    );
    assert!(b.contains(&position(2, 1)), "the bar-2 offbeat stays at 1&");
    assert!(
        b.contains(&position(4, 3)),
        "bar 4 now places the offbeat at 2&"
    );
    // The quarter skeleton is unchanged between A and B.
    let quarters = |keys: &BTreeSet<OnsetKey>| -> BTreeSet<OnsetKey> {
        keys.iter()
            .copied()
            .filter(|key| key.offset.denominator() == 1)
            .collect()
    };
    assert_eq!(quarters(&a), quarters(&b));
}

#[test]
fn r8_measures_exactly_each_declared_parent_edit() {
    let parent_a = MusicalEvidence::from_exercise(&parsed(ON_BEAT_PARENT)).key_set();
    let a: BTreeSet<OnsetKey> = brief_keys(BRIEF_A).into_iter().collect();
    let allowed_a: BTreeSet<OnsetKey> = [position(2, 1), position(4, 1)].into();
    assert_eq!(
        check_r8_parent_objective(
            &a.iter().copied().collect::<Vec<_>>(),
            &parent_a.iter().copied().collect::<Vec<_>>(),
            &allowed_a
        ),
        Vec::new()
    );
    // The parent really keeps 14 quarter attacks and two omissions.
    assert_eq!(parent_a.len(), 14);

    let b: BTreeSet<OnsetKey> = brief_keys(BRIEF_B).into_iter().collect();
    let allowed_b: BTreeSet<OnsetKey> = [position(4, 1), position(4, 3)].into();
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
    assert_eq!(a.progression_parent.as_deref(), Some(ON_BEAT_PARENT));
    assert_eq!(b.progression_parent.as_deref(), Some(ENTRY_A));
    // The strong-omission family is a parallel lesson, not a dependency.
    assert_ne!(
        a.progression_parent.as_deref(),
        Some("s02_downbeat_omission")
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

/// A's ordered reading fingerprint, published for #573: `(bar, half-beats)`
/// in time order, independent of instrument, limb, velocity and encoding.
const ENTRY_A_READING_FINGERPRINT: &[(u32, u64)] = &[
    (1, 0),
    (1, 2),
    (1, 4),
    (2, 0),
    (2, 1),
    (2, 2),
    (2, 4),
    (2, 6),
    (3, 0),
    (3, 4),
    (3, 6),
    (4, 0),
    (4, 1),
    (4, 2),
    (4, 4),
    (4, 6),
];

#[test]
fn entry_a_reading_fingerprint_is_published() {
    let profile = profile(ENTRY_A);
    let evidence = MusicalEvidence::from_exercise(&parsed(ENTRY_A));
    let reading: BTreeSet<OnsetKey> = profile
        .reading_event_selector
        .events
        .iter()
        .map(|event| {
            position(
                event.bar,
                event.offset.numerator * 2 / event.offset.denominator,
            )
        })
        .collect();
    let fingerprint: Vec<(u32, u64)> = ordered_reading_fingerprint(&evidence, &reading)
        .into_iter()
        .map(|(bar, offset)| (bar, offset.numerator() * 2 / offset.denominator()))
        .collect();
    assert_eq!(fingerprint, ENTRY_A_READING_FINGERPRINT);
}

// --- negative counterexamples -------------------------------------------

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
/// four bars. Sticking is omitted deliberately: the onset identity does not
/// depend on it.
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

fn ticks_of(keys: &[OnsetKey]) -> Vec<u32> {
    keys.iter()
        .map(|key| {
            (key.bar - 1) * 4 * 480
                + (key.offset.numerator() as u32 * 480) / key.offset.denominator() as u32
        })
        .collect()
}

#[test]
fn continuous_eighths_do_not_false_pass() {
    // All 32 eighth positions: twice the attacks, every offbeat present.
    let events: Vec<(u32, u32)> = (0..32).map(|eighth| (eighth * 240, 120)).collect();
    let exercise = parse_midi(&build_midi(&events), "continuous.mid", None).expect("parses");
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile(ENTRY_A), BRIEF_A);
    let failures = check_reed_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::R5),
        "continuous eighths must fail the exact-placement criterion: {failures:?}"
    );
    // And the isolation property rejects them independently.
    let per_bar: BTreeMap<u32, usize> =
        offbeat_keys(&evidence)
            .into_iter()
            .fold(BTreeMap::new(), |mut map, key| {
                *map.entry(key.bar).or_default() += 1;
                map
            });
    assert!(per_bar.values().any(|count| *count > 1));
}

#[test]
fn a_substituted_offbeat_that_removes_a_quarter_does_not_false_pass() {
    // Same attack count as A, but bar-2 beat 1 is replaced by an offbeat at
    // 1.5. An onset-count-only check would accept it.
    let mut keys = brief_keys(BRIEF_A);
    let removed = position(2, 0);
    keys.retain(|key| *key != removed);
    keys.push(position(2, 3));
    keys.sort();
    assert_eq!(keys.len(), 16, "the attack count still looks right");

    let events: Vec<(u32, u32)> = ticks_of(&keys)
        .into_iter()
        .map(|tick| (tick, 120))
        .collect();
    let exercise = parse_midi(&build_midi(&events), "substituted.mid", None).expect("parses");
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile(ENTRY_A), BRIEF_A);
    assert_ne!(
        evidence.key_set(),
        brief_keys(BRIEF_A).into_iter().collect::<BTreeSet<_>>(),
        "the substituted offbeat must not match the brief"
    );
    let failures = check_reed_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::R5),
        "the missing quarter must fail exact placement: {failures:?}"
    );
    // The quarter skeleton is demonstrably broken.
    assert!(!quarter_keys(&evidence).contains(&removed));
}
