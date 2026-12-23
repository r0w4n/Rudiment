//! Independent musical checks for the L02 foot-reading role transfers
//! (issue #574).
//!
//! The reading line is reconstructed from its L01 sources as literal per-bar
//! eighth-grid positions, never from the authored profile, and the hand system
//! is reconstructed as all sixteen quarters. In each matching pair the L01
//! roles are exchanged: the right foot inherits the complete ordered reader
//! line and its silences, and the left hand inherits the quarter pulse. The
//! source and transfer fingerprints are matched per instrument, so the inverse
//! mapping must reconstruct both L01 studies exactly.
//!
//! Negative cases reject an unchanged L01 performance merely relabelled as
//! foot reading, and a shuffled kick line with the same number of attacks.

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

const ENTRY_A: &str = "l02_two_limb_foot_reading";
const ENTRY_B: &str = "l02_two_limb_foot_reading_offbeat";

/// L01 A, the hand-reading source whose roles A exchanges.
const SOURCE_A: &str = "l01_two_limb_reading";
/// L01 B, the hand-reading source whose roles B exchanges.
const SOURCE_B: &str = "l01_two_limb_reading_offbeat";

const KICK: u8 = 36;
const SNARE: u8 = 38;

/// L01 A: quarter onsets with two weak-beat omissions, as eighth-grid
/// positions in beats.
const BRIEF_A: &[&[u32]] = &[&[0, 2, 4], &[0, 2, 4, 6], &[0, 4, 6], &[0, 2, 4, 6]];

/// L01 B: the same quarter skeleton plus isolated offbeats at bar 2 1& and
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

/// The reading line inherited from L01, now played by the right foot.
fn reader_keys(brief: &[&[u32]]) -> Vec<OnsetKey> {
    brief
        .iter()
        .enumerate()
        .flat_map(|(index, positions)| {
            positions
                .iter()
                .map(move |eighths| position(index as u32 + 1, *eighths, KICK))
        })
        .collect()
}

/// The fixed left-hand quarter pulse, all sixteen quarters.
fn system_keys() -> Vec<OnsetKey> {
    (1..=4)
        .flat_map(|bar| {
            (0..8)
                .step_by(2)
                .map(move |eighths| position(bar, eighths, SNARE))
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

fn note_positions(keys: &BTreeSet<OnsetKey>, note: u8) -> BTreeSet<(u32, QuarterPosition)> {
    keys.iter()
        .filter(|key| key.note == note)
        .map(|key| (key.bar, key.offset))
        .collect()
}

fn brief_expectation(profile: &ExerciseAuthoringProfile, brief: &[&[u32]]) -> MusicalExpectation {
    let reading = reader_keys(brief);
    let system = system_keys();
    let mut limbs = BTreeMap::new();
    for key in &system {
        limbs.insert(*key, Limb::Lh);
    }
    for key in &reading {
        limbs.insert(*key, Limb::Rf);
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
        reading_limb: Some(Limb::Rf),
        fixed_limbs: [Limb::Lh].into(),
        fixed_cycles: BTreeMap::from([(Limb::Lh, cycle)]),
        dynamics: reading
            .iter()
            .map(|key| (*key, 2))
            .chain(system.iter().map(|key| (*key, 1)))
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

    // Independent reconstruction: the parsed onsets are exactly the inherited
    // foot reading line plus the sixteen-quarter hand pulse.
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
        .filter(|key| key.note == SNARE)
        .collect();
    assert_eq!(positions(&anchor), positions(&system_keys()));
    assert_eq!(shortest_bar_period(&anchor), Some(1));
    assert_eq!(anchor.len(), 16, "{id} has all sixteen hand quarters");

    // Reader relationships: shared, hand-only and foot-only onset sets.
    let reader: Vec<OnsetKey> = evidence
        .key_set()
        .into_iter()
        .filter(|key| key.note == KICK)
        .collect();
    assert_eq!(positions(&reader), positions(&reader_keys(brief)));
    let shared = positions(&reader).intersection(&positions(&anchor)).count();
    let hand_only = positions(&anchor).difference(&positions(&reader)).count();
    let foot_only = positions(&reader).difference(&positions(&anchor)).count();
    // The brief-specific expectation, stated explicitly rather than derived.
    match id {
        ENTRY_A => assert_eq!((shared, hand_only, foot_only), (14, 2, 0)),
        ENTRY_B => assert_eq!((shared, hand_only, foot_only), (14, 2, 2)),
        other => panic!("unexpected entry {other}"),
    }

    // Each reading bar has at least two different bar patterns overall.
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
                assert_eq!(hit.hand, Hand::L, "{id} snare is the left-hand pulse");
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

/// Exchange the two instrument roles while keeping every onset position: the
/// snare line becomes the foot reader and the kick pulse becomes the hand.
fn role_swap(keys: &BTreeSet<OnsetKey>) -> BTreeSet<OnsetKey> {
    keys.iter()
        .map(|key| OnsetKey {
            note: match key.note {
                KICK => SNARE,
                SNARE => KICK,
                other => other,
            },
            ..*key
        })
        .collect()
}

#[test]
fn the_inverse_role_mapping_reconstructs_both_l01_studies() {
    for (source, target) in [(SOURCE_A, ENTRY_A), (SOURCE_B, ENTRY_B)] {
        let source_evidence = MusicalEvidence::from_exercise(&parsed(source));
        let target_evidence = MusicalEvidence::from_exercise(&parsed(target));
        assert_eq!(
            role_swap(&source_evidence.key_set()),
            target_evidence.key_set(),
            "{target} is exactly {source} with the two roles exchanged"
        );
        assert_eq!(
            role_swap(&target_evidence.key_set()),
            source_evidence.key_set(),
            "the mapping is its own inverse for {source}"
        );

        // The per-instrument fingerprints match after the exchange, not just
        // the totals: the ordered reader line and the complete pulse.
        let source_reader = note_positions(&source_evidence.key_set(), SNARE);
        let source_system = note_positions(&source_evidence.key_set(), KICK);
        let target_reader = note_positions(&target_evidence.key_set(), KICK);
        let target_system = note_positions(&target_evidence.key_set(), SNARE);
        assert_eq!(source_reader, target_reader, "{target} reader line");
        assert_eq!(source_system, target_system, "{target} system line");

        // Velocities stay with the instrument, not with the role.
        let velocity = |exercise: &Exercise, note: u8| -> BTreeSet<u8> {
            exercise
                .hits
                .iter()
                .filter(|hit| hit.note == note)
                .map(|hit| hit.velocity)
                .collect()
        };
        assert_eq!(
            velocity(&parsed(source), SNARE),
            velocity(&parsed(target), SNARE)
        );
        assert_eq!(
            velocity(&parsed(source), KICK),
            velocity(&parsed(target), KICK)
        );
    }
}

#[test]
fn the_transfer_pair_shares_its_system_and_adds_only_two_foot_offbeats() {
    let a = MusicalEvidence::from_exercise(&parsed(ENTRY_A)).key_set();
    let b = MusicalEvidence::from_exercise(&parsed(ENTRY_B)).key_set();
    assert_eq!(
        note_positions(&a, SNARE),
        note_positions(&b, SNARE),
        "the hand system is identical in both entries"
    );

    let added: BTreeSet<(u32, QuarterPosition)> = note_positions(&b, KICK)
        .difference(&note_positions(&a, KICK))
        .copied()
        .collect();
    let removed: BTreeSet<(u32, QuarterPosition)> = note_positions(&a, KICK)
        .difference(&note_positions(&b, KICK))
        .copied()
        .collect();
    assert!(removed.is_empty(), "B only adds to A's foot reader");
    assert_eq!(
        added,
        [
            (2, QuarterPosition::new(1, 2)),
            (4, QuarterPosition::new(1, 2))
        ]
        .into_iter()
        .collect(),
        "B adds exactly the two isolated offbeats"
    );
}

#[test]
fn each_step_changes_exactly_one_of_the_system_and_the_reading_line() {
    // Role transfer is a permutation: the reading positions and the system
    // positions are unchanged from the parent, only their instruments and
    // limbs exchange.
    for (source, target) in [(SOURCE_A, ENTRY_A), (SOURCE_B, ENTRY_B)] {
        let parent = MusicalEvidence::from_exercise(&parsed(source)).key_set();
        let child = MusicalEvidence::from_exercise(&parsed(target)).key_set();
        assert_eq!(
            note_positions(&parent, SNARE),
            note_positions(&child, KICK),
            "{target} inherits the complete ordered reader line"
        );
        assert_eq!(
            note_positions(&parent, KICK),
            note_positions(&child, SNARE),
            "{target} inherits the complete pulse"
        );
    }

    // Within the transfer family, B keeps the system and changes only the
    // reading line, exactly like the L01 pair.
    let a = MusicalEvidence::from_exercise(&parsed(ENTRY_A)).key_set();
    let b = MusicalEvidence::from_exercise(&parsed(ENTRY_B)).key_set();
    let a_reading: BTreeSet<OnsetKey> = a.iter().copied().filter(|key| key.note == KICK).collect();
    let a_system: BTreeSet<OnsetKey> = a.iter().copied().filter(|key| key.note == SNARE).collect();
    let b_reading: BTreeSet<OnsetKey> = b.iter().copied().filter(|key| key.note == KICK).collect();
    let b_system: BTreeSet<OnsetKey> = b.iter().copied().filter(|key| key.note == SNARE).collect();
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
            .filter(|key| key.note == KICK)
            .collect();
        let system: BTreeSet<OnsetKey> = evidence
            .key_set()
            .into_iter()
            .filter(|key| key.note == SNARE)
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

/// Published instrument-independent fingerprints for both transfers:
/// `(bar, half-beats)` in time order.
const FOOT_READER_FINGERPRINT_A: &[(u32, u64)] = &[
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

const FOOT_READER_FINGERPRINT_B: &[(u32, u64)] = &[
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

const HAND_ANCHOR_FINGERPRINT: &[(u32, u64)] = &[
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
    assert_eq!(fingerprint(ENTRY_A, KICK), FOOT_READER_FINGERPRINT_A);
    assert_eq!(fingerprint(ENTRY_B, KICK), FOOT_READER_FINGERPRINT_B);
    assert_eq!(fingerprint(ENTRY_A, SNARE), HAND_ANCHOR_FINGERPRINT);
    assert_eq!(fingerprint(ENTRY_B, SNARE), HAND_ANCHOR_FINGERPRINT);
}

#[test]
fn entries_are_chained_teaching_entries() {
    let a = profile(ENTRY_A);
    let b = profile(ENTRY_B);
    assert_eq!(a.role, LearningRole::Teaching);
    assert_eq!(b.role, LearningRole::Teaching);
    assert_eq!(a.progression_parent.as_deref(), Some(SOURCE_A));
    assert_eq!(b.progression_parent.as_deref(), Some(SOURCE_B));
    assert_eq!(a.assessment_reference, None);
    assert_eq!(b.assessment_reference, None);
    assert_eq!(a.reading_limb, Some(Limb::Rf));
    assert_eq!(b.reading_limb, Some(Limb::Rf));
    assert_eq!(a.fixed_limbs, vec![Limb::Lh]);
    assert_eq!(b.fixed_limbs, vec![Limb::Lh]);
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
fn an_unchanged_l01_performance_relabelled_as_foot_reading_is_rejected() {
    // The negative is the source performance itself: same note assignment,
    // only the sticking story changed. The inverse mapping must not accept it.
    let source = MusicalEvidence::from_exercise(&parsed(SOURCE_A)).key_set();
    let expected = full_set(BRIEF_A);
    assert_ne!(source, expected, "relabelling does not change the notes");
    assert_eq!(role_swap(&source), expected);
    assert_ne!(
        source, expected,
        "an unchanged L01 performance is not foot reading"
    );

    // And it fails the independent Chester expectation: the kick line is the
    // full pulse, not the inherited reader, and the snare is not the pulse.
    let expected_music = brief_expectation(&profile(ENTRY_A), BRIEF_A);
    let failures = check_chester_like(&expected_music, &evidence_from(&source));
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::C4
                || *criterion == Criterion::C5
                || *criterion == Criterion::C7),
        "the unchanged source must fail the transfer expectation: {failures:?}"
    );
}

#[test]
fn a_shuffled_kick_line_with_equal_totals_is_rejected() {
    // Fourteen kick attacks like the real reader, but shifted within the bars:
    // the totals match while the reading line does not.
    let mut keys: BTreeSet<OnsetKey> = system_keys().into_iter().collect();
    let real = reader_keys(BRIEF_A);
    let shuffled: Vec<OnsetKey> = real
        .iter()
        .enumerate()
        .map(|(index, key)| {
            let shift = if index % 3 == 0 { 2 } else { 0 };
            position(key.bar, (key.offset.numerator() as u32 + shift) % 8, KICK)
        })
        .collect();
    keys.extend(shuffled.iter().copied());
    assert_eq!(
        shuffled.len(),
        real.len(),
        "the shuffled line keeps the attack count"
    );
    assert_ne!(positions(&shuffled), positions(&real));

    let evidence = evidence_from(&keys);
    let expected = brief_expectation(&profile(ENTRY_A), BRIEF_A);
    let failures = check_chester_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::C1),
        "shuffled foot onsets have no declared limb: {failures:?}"
    );
}
