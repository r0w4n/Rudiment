//! Independent musical checks for the L01 two-limb reading entries
//! (issue #573).
//!
//! The reader line is reconstructed from its source exercises as literal
//! per-bar eighth-grid positions, never from the authored profile, and the
//! foot system is reconstructed as all sixteen quarters. The two sources are
//! `s01_on_beat_omission_placement` (#569 B) for entry A and
//! `s03_isolated_offbeat` (#571 A) for entry B. The sources carry alternating
//! hand sticking; both new entries play the whole ordered line on the left
//! hand, which is the documented mapping from two alternating readers to one
//! reader. The kick keeps its one-bar quarter cycle through every gap.
//!
//! Negative cases reconstruct MIDI independently and reject a kick that
//! follows the reader through the gaps, a missing anchor, and continuous
//! eighths substituted for the reading line.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb};
use rudiment_core::authoring_validation::{
    Criterion, MusicalEvidence, MusicalExpectation, OnsetKey, QuarterPosition,
    check_c9_separate_changes, check_c10_independent_fingerprints, check_chester_like,
    ordered_reading_fingerprint, reconcile_with_midi, shortest_bar_period,
};
use rudiment_core::difficulty::{DifficultyProfile, compute_default};
use rudiment_core::metadata::SkillTag;
use rudiment_core::{Exercise, Hand, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "l01_two_limb_reading";
const ENTRY_B: &str = "l01_two_limb_reading_offbeat";

/// #569 B, the single-hand source of A's complete ordered reading line.
const SOURCE_A: &str = "s01_on_beat_omission_placement";
/// #571 A, the single-hand source of B's complete ordered reading line.
const SOURCE_B: &str = "s03_isolated_offbeat";

const KICK: u8 = 36;
const SNARE: u8 = 38;

/// #569 B: quarter onsets with two weak-beat omissions, as eighth-grid
/// positions in beats. The alternating source sticking is not part of the
/// reading identity.
const BRIEF_A: &[&[u32]] = &[&[0, 2, 4], &[0, 2, 4, 6], &[0, 4, 6], &[0, 2, 4, 6]];

/// #571 A: the same quarter skeleton plus isolated offbeats at bar 2 1& and
/// bar 4 1&.
const BRIEF_B: &[&[u32]] = &[&[0, 2, 4], &[0, 1, 2, 4, 6], &[0, 4, 6], &[0, 1, 2, 4, 6]];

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
fn position(bar: u32, eighths: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighths), 2),
        note,
        channel: 9,
    }
}

fn reader_keys(brief: &[&[u32]]) -> Vec<OnsetKey> {
    brief
        .iter()
        .enumerate()
        .flat_map(|(index, positions)| {
            positions
                .iter()
                .map(move |eighths| position(index as u32 + 1, *eighths, SNARE))
        })
        .collect()
}

fn system_keys() -> Vec<OnsetKey> {
    (1..=4)
        .flat_map(|bar| {
            (0..8)
                .step_by(2)
                .map(move |eighths| position(bar, eighths, KICK))
        })
        .collect()
}

fn full_set(brief: &[&[u32]]) -> BTreeSet<OnsetKey> {
    reader_keys(brief)
        .into_iter()
        .chain(system_keys())
        .collect()
}

fn positions(keys: &[OnsetKey]) -> BTreeSet<(u32, QuarterPosition)> {
    keys.iter().map(|key| (key.bar, key.offset)).collect()
}

fn brief_expectation(profile: &ExerciseAuthoringProfile, brief: &[&[u32]]) -> MusicalExpectation {
    let reading = reader_keys(brief);
    let system = system_keys();
    let mut limbs = BTreeMap::new();
    for key in &system {
        limbs.insert(*key, Limb::Rf);
    }
    for key in &reading {
        limbs.insert(*key, Limb::Lh);
    }
    let cycle: Vec<OnsetKey> = system.iter().copied().filter(|key| key.bar == 1).collect();
    MusicalExpectation {
        meter: profile.meter,
        grid: profile.grid,
        reading: reading.clone(),
        system: system.clone(),
        silences: vec![
            (1, QuarterPosition::new(3, 1)),
            (3, QuarterPosition::new(1, 1)),
        ],
        limbs,
        reading_limb: Some(Limb::Lh),
        fixed_limbs: [Limb::Rf].into(),
        fixed_cycles: BTreeMap::from([(Limb::Rf, cycle)]),
        dynamics: reading
            .iter()
            .map(|key| (*key, 1))
            .chain(system.iter().map(|key| (*key, 2)))
            .collect(),
        reading_moves_between_pulses: brief
            .iter()
            .flat_map(|bar| bar.iter())
            .any(|eighth| eighth % 2 == 1),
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

fn assert_entry(id: &str, brief: &[&[u32]]) {
    let profile = profile(id);
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile, brief);

    // Independent reconstruction: the parsed onsets are exactly the source
    // reader line plus the sixteen-quarter anchor.
    assert_eq!(
        evidence.key_set(),
        full_set(brief),
        "{id} parsed events do not match the brief"
    );
    assert_eq!(
        reconcile_with_midi(&profile, &evidence),
        Vec::new(),
        "{id} profile reconciles with its MIDI"
    );
    let failures: Vec<(Criterion, String)> = check_chester_like(&expected, &evidence);
    assert_eq!(failures, Vec::new(), "{id} violates C1-C8: {failures:?}");

    // One-bar quarter system, shown four times, is the shortest period.
    let anchor: Vec<OnsetKey> = evidence
        .key_set()
        .into_iter()
        .filter(|key| key.note == KICK)
        .collect();
    assert_eq!(positions(&anchor), positions(&system_keys()));
    assert_eq!(shortest_bar_period(&anchor), Some(1));
    assert_eq!(anchor.len(), 16, "{id} has all sixteen kick quarters");

    // Reader relationships: shared, kick-only and snare-only onset sets.
    let reader: Vec<OnsetKey> = evidence
        .key_set()
        .into_iter()
        .filter(|key| key.note == SNARE)
        .collect();
    assert_eq!(positions(&reader), positions(&reader_keys(brief)));
    let shared = positions(&reader).intersection(&positions(&anchor)).count();
    let kick_only = positions(&anchor).difference(&positions(&reader)).count();
    let snare_only = positions(&reader).difference(&positions(&anchor)).count();
    // The brief-specific expectation, stated explicitly rather than derived.
    match id {
        ENTRY_A => assert_eq!((shared, kick_only, snare_only), (14, 2, 0)),
        ENTRY_B => assert_eq!((shared, kick_only, snare_only), (14, 2, 2)),
        other => panic!("unexpected entry {other}"),
    }

    // Each reader has at least two different bar patterns.
    let patterns: BTreeSet<Vec<QuarterPosition>> = reader
        .iter()
        .fold(
            BTreeMap::<u32, Vec<QuarterPosition>>::new(),
            |mut map, key| {
                map.entry(key.bar).or_default().push(key.offset);
                map
            },
        )
        .into_values()
        .map(|mut offsets| {
            offsets.sort();
            offsets
        })
        .collect();
    assert!(patterns.len() >= 2, "{id} needs two reader bar patterns");

    // Four complete bars, short non-tied taps and the exact instrument layers.
    assert_eq!(
        exercise.end_tick,
        4 * bar_ticks(&exercise),
        "{id} spans four bars"
    );
    assert!(
        (exercise.tempo_bpm - 60.0).abs() < 0.01,
        "{id} is at 60 BPM"
    );
    assert_eq!(
        (exercise.meter_numerator, exercise.meter_denominator),
        (4, 4)
    );
    assert!(
        notes_are_single_short_taps(&exercise),
        "{id} uses short taps"
    );
    for hit in &exercise.hits {
        match hit.note {
            KICK => {
                assert_eq!(hit.velocity, 90, "{id} kick velocity");
                assert_eq!(hit.hand, Hand::Unknown, "{id} kick carries a foot marker");
            }
            SNARE => {
                assert_eq!(hit.velocity, 80, "{id} snare velocity");
                assert_eq!(hit.hand, Hand::L, "{id} snare is the left-hand reader");
            }
            note => panic!("{id} has unexpected note {note}"),
        }
    }
}

#[test]
fn both_entries_reconstruct_and_satisfy_the_chester_like_criteria() {
    assert_entry(ENTRY_A, BRIEF_A);
    assert_entry(ENTRY_B, BRIEF_B);
}

/// The source exercises alternate R/L; the new entries collapse that ordered
/// line onto one LH reader without changing its onset identity.
#[test]
fn alternating_source_sticking_maps_to_one_left_hand_reader() {
    for (id, source, brief) in [(ENTRY_A, SOURCE_A, BRIEF_A), (ENTRY_B, SOURCE_B, BRIEF_B)] {
        let source_evidence = MusicalEvidence::from_exercise(&parsed(source));
        let source_hands: BTreeSet<Hand> = source_evidence
            .onsets
            .iter()
            .map(|onset| onset.hand)
            .collect();
        assert!(
            source_hands.contains(&Hand::R) && source_hands.contains(&Hand::L),
            "{source} alternates hands"
        );
        assert_eq!(
            source_evidence.key_set(),
            reader_keys(brief).into_iter().collect::<BTreeSet<_>>(),
            "{id} keeps the complete ordered source line"
        );
        let evidence = MusicalEvidence::from_exercise(&parsed(id));
        let reader_hands: BTreeSet<Hand> = evidence
            .onsets
            .iter()
            .filter(|onset| onset.note == SNARE)
            .map(|onset| onset.hand)
            .collect();
        assert_eq!(reader_hands, [Hand::L].into(), "{id} reads one hand");
        assert!(
            profile(id)
                .limb_assignments
                .iter()
                .filter(|assignment| assignment.event.note == SNARE)
                .all(|assignment| assignment.limb == Limb::Lh),
            "{id} resolves every reader stroke to LH"
        );
    }
}

#[test]
fn the_coordination_pair_shares_its_system_and_adds_only_two_offbeats() {
    let a = MusicalEvidence::from_exercise(&parsed(ENTRY_A)).key_set();
    let b = MusicalEvidence::from_exercise(&parsed(ENTRY_B)).key_set();
    let anchor_a: BTreeSet<OnsetKey> = a.iter().copied().filter(|key| key.note == KICK).collect();
    let anchor_b: BTreeSet<OnsetKey> = b.iter().copied().filter(|key| key.note == KICK).collect();
    assert_eq!(
        anchor_a, anchor_b,
        "the system is identical in both entries"
    );

    let reader_a: BTreeSet<OnsetKey> = a.iter().copied().filter(|key| key.note == SNARE).collect();
    let reader_b: BTreeSet<OnsetKey> = b.iter().copied().filter(|key| key.note == SNARE).collect();
    let added: BTreeSet<OnsetKey> = reader_b.difference(&reader_a).copied().collect();
    let removed: BTreeSet<OnsetKey> = reader_a.difference(&reader_b).copied().collect();
    assert!(removed.is_empty(), "B only adds to A's reader line");
    assert_eq!(
        added,
        [position(2, 1, SNARE), position(4, 1, SNARE)]
            .into_iter()
            .collect(),
        "B adds exactly the two isolated offbeats"
    );
}

#[test]
fn each_step_changes_exactly_one_of_the_system_and_the_reading_line() {
    let parent_a = MusicalEvidence::from_exercise(&parsed(SOURCE_A)).key_set();
    let a = MusicalEvidence::from_exercise(&parsed(ENTRY_A)).key_set();
    let a_reading: BTreeSet<OnsetKey> = a.iter().copied().filter(|key| key.note == SNARE).collect();
    let a_system: BTreeSet<OnsetKey> = a.iter().copied().filter(|key| key.note == KICK).collect();
    assert_eq!(
        check_c9_separate_changes(
            &a_reading.iter().copied().collect::<Vec<_>>(),
            &a_system.iter().copied().collect::<Vec<_>>(),
            &parent_a.iter().copied().collect::<Vec<_>>(),
            &[],
        ),
        Vec::new(),
        "A keeps the reading line and adds only the system"
    );

    let b = MusicalEvidence::from_exercise(&parsed(ENTRY_B)).key_set();
    let b_reading: BTreeSet<OnsetKey> = b.iter().copied().filter(|key| key.note == SNARE).collect();
    let b_system: BTreeSet<OnsetKey> = b.iter().copied().filter(|key| key.note == KICK).collect();
    assert_eq!(
        check_c9_separate_changes(
            &b_reading.iter().copied().collect::<Vec<_>>(),
            &b_system.iter().copied().collect::<Vec<_>>(),
            &a_reading.iter().copied().collect::<Vec<_>>(),
            &a_system.iter().copied().collect::<Vec<_>>(),
        ),
        Vec::new(),
        "B keeps the system and changes only the reading line"
    );

    for (id, brief) in [(ENTRY_A, BRIEF_A), (ENTRY_B, BRIEF_B)] {
        let profile = profile(id);
        let evidence = MusicalEvidence::from_exercise(&parsed(id));
        let reading: BTreeSet<OnsetKey> = evidence
            .key_set()
            .into_iter()
            .filter(|key| key.note == SNARE)
            .collect();
        let system: BTreeSet<OnsetKey> = evidence
            .key_set()
            .into_iter()
            .filter(|key| key.note == KICK)
            .collect();
        let silences = brief_expectation(&profile, brief).silences;
        let limbs: BTreeMap<OnsetKey, Limb> = profile
            .limb_assignments
            .iter()
            .map(|assignment| {
                (
                    OnsetKey {
                        bar: assignment.event.bar,
                        offset: QuarterPosition::from_beat_offset(
                            assignment.event.offset,
                            profile.meter,
                        ),
                        note: assignment.event.note,
                        channel: 9,
                    },
                    assignment.limb,
                )
            })
            .collect();
        let fingerprints =
            evidence.fingerprints_with_context(&reading, &system, &silences, Some(1), Some(&limbs));
        assert_eq!(
            check_c10_independent_fingerprints(&fingerprints),
            Vec::new(),
            "{id} has independent reading and system fingerprints"
        );
    }
}

/// Published instrument-independent fingerprints for both follow-ups:
/// `(bar, half-beats)` in time order.
const READER_FINGERPRINT_A: &[(u32, u64)] = &[
    (1, 0),
    (1, 2),
    (1, 4),
    (2, 0),
    (2, 2),
    (2, 4),
    (2, 6),
    (3, 0),
    (3, 4),
    (3, 6),
    (4, 0),
    (4, 2),
    (4, 4),
    (4, 6),
];

const READER_FINGERPRINT_B: &[(u32, u64)] = &[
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

const ANCHOR_FINGERPRINT: &[(u32, u64)] = &[
    (1, 0),
    (1, 2),
    (1, 4),
    (1, 6),
    (2, 0),
    (2, 2),
    (2, 4),
    (2, 6),
    (3, 0),
    (3, 2),
    (3, 4),
    (3, 6),
    (4, 0),
    (4, 2),
    (4, 4),
    (4, 6),
];

fn fingerprint(id: &str, note: u8) -> Vec<(u32, u64)> {
    let evidence = MusicalEvidence::from_exercise(&parsed(id));
    let selected: BTreeSet<OnsetKey> = evidence
        .key_set()
        .into_iter()
        .filter(|key| key.note == note)
        .collect();
    ordered_reading_fingerprint(&evidence, &selected)
        .into_iter()
        .map(|(bar, offset)| (bar, offset.numerator() * 2 / offset.denominator()))
        .collect()
}

#[test]
fn reader_and_anchor_fingerprints_are_published() {
    assert_eq!(fingerprint(ENTRY_A, SNARE), READER_FINGERPRINT_A);
    assert_eq!(fingerprint(ENTRY_B, SNARE), READER_FINGERPRINT_B);
    assert_eq!(fingerprint(ENTRY_A, KICK), ANCHOR_FINGERPRINT);
    assert_eq!(fingerprint(ENTRY_B, KICK), ANCHOR_FINGERPRINT);
}

#[test]
fn entries_are_chained_teaching_entries() {
    let a = profile(ENTRY_A);
    let b = profile(ENTRY_B);
    assert_eq!(a.role, LearningRole::Teaching);
    assert_eq!(b.role, LearningRole::Teaching);
    assert_eq!(a.progression_parent.as_deref(), Some(SOURCE_A));
    assert_eq!(b.progression_parent.as_deref(), Some(ENTRY_A));
    assert_eq!(a.assessment_reference, None);
    assert_eq!(b.assessment_reference, None);
    assert_eq!(a.reading_limb, Some(Limb::Lh));
    assert_eq!(b.reading_limb, Some(Limb::Lh));
    assert_eq!(a.fixed_limbs, vec![Limb::Rf]);
    assert_eq!(b.fixed_limbs, vec![Limb::Rf]);
}

#[test]
fn every_stroke_resolves_once_and_simultaneous_strokes_differ_by_limb() {
    for id in [ENTRY_A, ENTRY_B] {
        let profile = profile(id);
        let mut resolved = BTreeSet::new();
        for assignment in &profile.limb_assignments {
            assert!(
                resolved.insert((assignment.event.clone(), assignment.limb)),
                "{id} resolves an event twice"
            );
        }
        assert_eq!(resolved.len(), profile.expected_attacks.len());
        for attack in &profile.expected_attacks {
            let paired: Vec<Limb> = profile
                .limb_assignments
                .iter()
                .filter(|assignment| {
                    assignment.event.bar == attack.event.bar
                        && assignment.event.offset == attack.event.offset
                })
                .map(|assignment| assignment.limb)
                .collect();
            if paired.len() == 2 {
                assert_ne!(
                    paired[0], paired[1],
                    "{id} simultaneous strokes share a limb"
                );
            } else {
                assert_eq!(paired.len(), 1, "{id} resolves each single stroke once");
            }
        }
    }
}

#[test]
fn stored_difficulty_recomputes_at_the_120_bpm_reference() {
    for id in [ENTRY_A, ENTRY_B] {
        let stored: DifficultyProfile =
            serde_json::from_value(manifest_entry(id)["metadata"]["difficulty"].clone())
                .expect("stored difficulty");
        let computed = compute_default(&parsed(id));
        assert_eq!(stored, computed, "{id} stored profile matches its MIDI");
        assert_eq!(computed.reference_bpm, 120.0);
        assert_eq!(computed.features.limb_count, 2);
        assert_eq!(computed.features.independent_patterns, 2);
        assert!(computed.features.ostinato_load > 0.0);
        assert!(computed.features.reading_line_load > 0.0);
        assert!(computed.composite(SkillTag::LimbIndependence).score > 0);
    }
    let a = compute_default(&parsed(ENTRY_A)).features;
    let b = compute_default(&parsed(ENTRY_B)).features;
    assert_eq!(a.offbeat_onset_share, 0.0);
    assert_eq!(b.offbeat_onset_share, 0.0625);
    assert!(a.simultaneous_hit_share > b.simultaneous_hit_share);
}

// --- negative counterexamples: independently reconstructed MIDI -----------

fn vlq(mut value: u32, out: &mut Vec<u8>) {
    let mut bytes = vec![(value & 0x7f) as u8];
    value >>= 7;
    while value > 0 {
        bytes.push(((value & 0x7f) as u8) | 0x80);
        value >>= 7;
    }
    out.extend(bytes.iter().rev());
}

/// Format-0 4/4 60 BPM file from `(tick, note, velocity)` attacks, each 120
/// ticks long, ending after four bars. Sticking is omitted deliberately:
/// onset identity does not depend on it.
fn build_midi(events: &[(u32, u8, u8)]) -> Vec<u8> {
    let mut timed: Vec<(u32, u8, u8, u8)> = Vec::new();
    for (tick, note, velocity) in events {
        timed.push((*tick, 0, *note, 0));
        timed.push((tick + 120, 1, *note, *velocity));
    }
    timed.sort();
    let mut track = Vec::new();
    let mut last = 0;
    track.extend([0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40]);
    track.extend([0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08]);
    for (tick, kind, note, velocity) in timed {
        vlq(tick - last, &mut track);
        last = tick;
        if kind == 1 {
            track.extend([0x99, note, velocity]);
        } else {
            track.extend([0x89, note, 0]);
        }
    }
    let end: u32 = 4 * 4 * 480;
    vlq(end.saturating_sub(last), &mut track);
    track.extend([0xff, 0x2f, 0x00]);

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"MThd");
    bytes.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0]);
    bytes.extend_from_slice(b"MTrk");
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    bytes
}

fn tick_of(key: &OnsetKey) -> u32 {
    (key.bar - 1) * 4 * 480
        + (key.offset.numerator() as u32 * 480) / key.offset.denominator() as u32
}

fn velocity_of(key: &OnsetKey) -> u8 {
    if key.note == KICK { 90 } else { 80 }
}

fn evidence_from(keys: &BTreeSet<OnsetKey>) -> MusicalEvidence {
    let events: Vec<(u32, u8, u8)> = keys
        .iter()
        .map(|key| (tick_of(key), key.note, velocity_of(key)))
        .collect();
    let exercise = parse_midi(&build_midi(&events), "counterexample.mid", None)
        .expect("counterexample parses");
    MusicalEvidence::from_exercise(&exercise)
}

#[test]
fn a_kick_that_follows_the_reader_through_the_gaps_is_rejected() {
    let mut keys = full_set(BRIEF_A);
    for gap in [position(1, 6, KICK), position(3, 2, KICK)] {
        keys.remove(&gap);
    }
    let evidence = evidence_from(&keys);
    let expected = brief_expectation(&profile(ENTRY_A), BRIEF_A);
    let failures = check_chester_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::C4),
        "the incomplete anchor cycle must fail C4: {failures:?}"
    );
    // And the independent anchor reconstruction notices the missing pulse.
    let anchor: Vec<OnsetKey> = evidence
        .key_set()
        .into_iter()
        .filter(|key| key.note == KICK)
        .collect();
    assert_ne!(positions(&anchor), positions(&system_keys()));
}

#[test]
fn a_missing_anchor_is_rejected() {
    let mut keys = full_set(BRIEF_B);
    keys.remove(&position(2, 0, KICK));
    let evidence = evidence_from(&keys);
    let expected = brief_expectation(&profile(ENTRY_B), BRIEF_B);
    let failures = check_chester_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::C4),
        "a missing quarter must fail C4: {failures:?}"
    );
}

#[test]
fn continuous_eighths_substituted_for_the_reader_are_rejected() {
    let mut keys: BTreeSet<OnsetKey> = system_keys().into_iter().collect();
    for bar in 1..=4 {
        for eighth in 0..8 {
            keys.insert(position(bar, eighth, SNARE));
        }
    }
    let evidence = evidence_from(&keys);
    let expected = brief_expectation(&profile(ENTRY_B), BRIEF_B);
    let failures = check_chester_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::C1),
        "extra continuous eighth strokes have no declared limb: {failures:?}"
    );
    assert_ne!(
        evidence.key_set(),
        full_set(BRIEF_B),
        "continuous eighths are not the reading line"
    );
}
