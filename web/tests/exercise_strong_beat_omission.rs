//! Independent musical checks for the S02 strong-beat omission reading entries
//! (issue #570).
//!
//! The expected events are reconstructed from the musical brief as literal
//! bar patterns, never from the authored profile. The profile is then
//! reconciled with the tracked MIDI, the Reed-like criteria are evaluated
//! against the independent expectation, and the exact bar span, attack count
//! and short non-tied note gates are asserted. Negative cases show that a
//! missing downbeat simulated by a tie or by offsetting the file is rejected
//! even when the attack count and the onset set look plausible.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb};
use rudiment_core::authoring_validation::{
    Criterion, MusicalEvidence, MusicalExpectation, OnsetKey, QuarterPosition,
    check_r8_parent_objective, check_reed_like, reconcile_with_midi,
};
use rudiment_core::{Exercise, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "s02_strong_beat_omission";
const ENTRY_B: &str = "s02_downbeat_omission";

/// The brief for A, one entry per bar: the sounding quarter beats.
///
/// Bar 1 keeps a beat-4 omission from the S01 placement parent. Bar 3 moves its
/// omission from beat 2 to the stronger beat 3, restoring beat 2 and
/// re-entering on beat 4. Beat 1 sounds in every bar.
const BRIEF_A: &[&[u32]] = &[&[1, 2, 3], &[1, 2, 3, 4], &[1, 2, 4], &[1, 2, 3, 4]];

/// The brief for B, one entry per bar.
///
/// The remaining weak omission (bar 1 beat 4) moves to the downbeat of interior
/// bar 2. The preceding bar-1 beat 4 now sounds and the player re-enters on
/// bar-2 beat 2. Bar 3 keeps its beat-3 omission. Bars 1 and 4 are full.
const BRIEF_B: &[&[u32]] = &[&[1, 2, 3, 4], &[2, 3, 4], &[1, 2, 4], &[1, 2, 3, 4]];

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

fn position(bar: u32, beat: u32) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(beat - 1), 1),
        note: 38,
        channel: 9,
    }
}

/// Flat, time-ordered onsets from a literal per-bar brief.
fn brief_keys(brief: &[&[u32]]) -> Vec<OnsetKey> {
    brief
        .iter()
        .enumerate()
        .flat_map(|(index, beats)| {
            beats
                .iter()
                .map(move |beat| position(index as u32 + 1, *beat))
        })
        .collect()
}

/// The silences the brief leaves on the quarter grid.
fn brief_silences(brief: &[&[u32]]) -> Vec<(u32, u32)> {
    let mut silences = Vec::new();
    for (index, beats) in brief.iter().enumerate() {
        for beat in 1..=4u32 {
            if !beats.contains(&beat) {
                silences.push((index as u32 + 1, beat));
            }
        }
    }
    silences
}

/// Independent expectation from the brief, including the alternating-singles
/// sticking derived by attack order.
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
        silences: brief_silences(brief)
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

/// Every stroke is the same short tap and no stroke sustains across a barline.
///
/// A tie is the counterexample: the onset set would still show the missing
/// downbeat as absent, but the preceding note would sound through it. The gate
/// is a property of the MIDI, not of the profile's notation intent.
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

fn assert_entry(id: &str, brief: &[&[u32]]) {
    let profile = profile(id);
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile, brief);
    let brief_keys: BTreeSet<OnsetKey> = expected.reading.iter().copied().collect();

    // Independent reconstruction: the parsed onsets are exactly the brief.
    assert_eq!(
        evidence.key_set(),
        brief_keys,
        "{id} parsed events do not match the brief"
    );
    assert_eq!(
        reconcile_with_midi(&profile, &evidence),
        Vec::new(),
        "{id} profile reconciles with its MIDI"
    );
    let failures: Vec<(Criterion, String)> = check_reed_like(&expected, &evidence);
    assert_eq!(failures, Vec::new(), "{id} violates R1-R7: {failures:?}");

    // The profile really declares the same sounds and silences as the brief.
    let declared: BTreeSet<OnsetKey> = profile
        .expected_attacks
        .iter()
        .map(|attack| position(attack.event.bar, attack.event.offset.numerator + 1))
        .collect();
    assert_eq!(
        declared, brief_keys,
        "{id} profile attacks differ from brief"
    );
    let declared_silences: Vec<(u32, u32)> = profile
        .expected_silences
        .iter()
        .map(|silence| (silence.bar, silence.offset.numerator + 1))
        .collect();
    assert_eq!(declared_silences, brief_silences(brief), "{id} silences");

    // Exactly 14 attacks, four complete bars, and short non-tied taps.
    assert_eq!(exercise.hits.len(), 14, "{id} has 14 attacks");
    assert_eq!(
        exercise.end_tick,
        4 * bar_ticks(&exercise),
        "{id} spans four bars"
    );
    assert!(
        notes_are_single_short_taps(&exercise),
        "{id} must use separate short taps, not a sustained or tied note"
    );
    // Two isolated one-beat gaps: no bar loses two beats.
    for bar in 1..=4 {
        let missing = brief_silences(brief)
            .into_iter()
            .filter(|(candidate, _)| *candidate == bar)
            .count();
        assert!(missing <= 1, "{id} bar {bar} is not an isolated gap");
    }
    assert_eq!(brief_silences(brief).len(), 2, "{id} has two gaps");
    // Two full bars.
    let full = brief.iter().filter(|beats| beats.len() == 4).count();
    assert_eq!(full, 2, "{id} has two full bars");

    // Alternating singles from R by attack, preserved across the gaps.
    let hands: Vec<rudiment_core::Hand> = evidence.onsets.iter().map(|onset| onset.hand).collect();
    assert!(
        hands.iter().enumerate().all(|(index, hand)| *hand
            == if index % 2 == 0 {
                rudiment_core::Hand::R
            } else {
                rudiment_core::Hand::L
            }),
        "{id} keeps alternating singles from R across omissions"
    );
}

#[test]
fn both_entries_reconcile_and_satisfy_the_reed_like_criteria() {
    assert_entry(ENTRY_A, BRIEF_A);
    assert_entry(ENTRY_B, BRIEF_B);
}

#[test]
fn entry_a_moves_the_weak_omission_to_strong_beat_three() {
    let keys: BTreeSet<OnsetKey> = brief_keys(BRIEF_A).into_iter().collect();
    // Bar 1 keeps its beat-4 omission.
    assert!(!keys.contains(&position(1, 4)));
    // Bar 3 restores beat 2, omits beat 3 and re-enters on 4.
    assert!(keys.contains(&position(3, 2)));
    assert!(!keys.contains(&position(3, 3)));
    assert!(keys.contains(&position(3, 4)));
    // Beat 1 sounds in every bar.
    for bar in 1..=4 {
        assert!(keys.contains(&position(bar, 1)), "bar {bar} keeps beat 1");
    }
}

#[test]
fn entry_b_omits_one_downbeat_and_re_enters_on_beat_two() {
    let a: BTreeSet<OnsetKey> = brief_keys(BRIEF_A).into_iter().collect();
    let b: BTreeSet<OnsetKey> = brief_keys(BRIEF_B).into_iter().collect();
    // Exactly one downbeat is silent, in interior bar 2, distinct from bar 3's
    // beat-3 omission.
    assert!(!b.contains(&position(2, 1)));
    assert!(b.contains(&position(2, 2)));
    assert!(!b.contains(&position(3, 3)));
    // The preceding beat 4 sounds and the previously omitted beat 4 is
    // restored.
    assert!(b.contains(&position(1, 4)));
    assert!(!a.contains(&position(1, 4)));
    // Only omission placement changes between A and B.
    let changed: BTreeSet<OnsetKey> = a.symmetric_difference(&b).copied().collect();
    assert_eq!(
        changed,
        [position(1, 4), position(2, 1)].into_iter().collect()
    );
}

#[test]
fn r8_measures_exactly_each_declared_parent_edit() {
    let s01_b = MusicalEvidence::from_exercise(&parsed("s01_on_beat_omission_placement")).key_set();
    let a: BTreeSet<OnsetKey> = brief_keys(BRIEF_A).into_iter().collect();
    let allowed_a: BTreeSet<OnsetKey> = [position(3, 2), position(3, 3)].into();
    assert_eq!(
        check_r8_parent_objective(
            &a.iter().copied().collect::<Vec<_>>(),
            &s01_b.iter().copied().collect::<Vec<_>>(),
            &allowed_a
        ),
        Vec::new()
    );

    let b: BTreeSet<OnsetKey> = brief_keys(BRIEF_B).into_iter().collect();
    let allowed_b: BTreeSet<OnsetKey> = [position(1, 4), position(2, 1)].into();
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
    assert_eq!(
        a.progression_parent.as_deref(),
        Some("s01_on_beat_omission_placement")
    );
    assert_eq!(b.progression_parent.as_deref(), Some(ENTRY_A));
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
        timed.push((*tick, 1)); // note on
        timed.push((tick + duration, 0)); // note off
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
        .map(|key| (key.bar - 1) * 4 * 480 + key.offset.numerator() as u32 * 480)
        .collect()
}

#[test]
fn a_tied_downbeat_does_not_false_pass() {
    // B's onsets, but the bar-1 beat-4 stroke is held across the barline while
    // the bar-2 downbeat stays absent. An onset-only check sees exactly B.
    let keys = brief_keys(BRIEF_B);
    let ticks = ticks_of(&keys);
    let events: Vec<(u32, u32)> = ticks
        .iter()
        .map(|tick| (*tick, if *tick == 1440 { 600 } else { 120 }))
        .collect();
    let exercise = parse_midi(&build_midi(&events), "tied.mid", None).expect("tied MIDI parses");
    let evidence = MusicalEvidence::from_exercise(&exercise);
    assert_eq!(
        evidence.key_set(),
        keys.into_iter().collect::<BTreeSet<_>>(),
        "the onset set alone cannot see the tie"
    );
    assert!(
        !notes_are_single_short_taps(&exercise),
        "a note crossing the barline must be rejected"
    );
}

#[test]
fn an_offset_first_note_does_not_false_pass() {
    // Keep the attack count at 14 but push the opening stroke one beat later:
    // the file is offset rather than edited musically.
    let keys = brief_keys(BRIEF_B);
    let ticks: Vec<u32> = ticks_of(&keys)
        .into_iter()
        .enumerate()
        .map(|(index, tick)| if index == 0 { tick + 480 } else { tick })
        .collect();
    let events: Vec<(u32, u32)> = ticks.into_iter().map(|tick| (tick, 120)).collect();
    let exercise =
        parse_midi(&build_midi(&events), "offset.mid", None).expect("offset MIDI parses");
    let evidence = MusicalEvidence::from_exercise(&exercise);
    assert_eq!(
        evidence.onsets.len(),
        14,
        "the attack count still looks right"
    );
    assert_eq!(exercise.end_tick, 4 * 4 * 480, "the span still looks right");
    assert_ne!(
        evidence.key_set(),
        brief_keys(BRIEF_B).into_iter().collect::<BTreeSet<_>>(),
        "the offset first note must not match the brief"
    );
}
