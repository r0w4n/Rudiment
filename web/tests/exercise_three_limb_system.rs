//! Independent musical checks for the L03 three-limb systems (issue #575).
//!
//! L03 extends L01 directly: the complete L01 performance is preserved and a
//! right-hand closed hi-hat is added on beats 2 and 4 of every bar. The reader
//! line is reconstructed from its L01 source as literal per-bar eighth-grid
//! positions, never from the authored profile, and the two fixed limbs are
//! reconstructed independently: sixteen kick quarters and eight hat attacks
//! with a one-bar cycle.
//!
//! Negative cases reconstruct MIDI independently and reject a hat that follows
//! the reader into its omissions, an extra offbeat in the system and a swapped
//! hand marker.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb};
use rudiment_core::authoring_validation::{
    Criterion, MusicalEvidence, MusicalExpectation, MusicalProfileError, OnsetKey, QuarterPosition,
    check_c9_separate_changes, check_c10_independent_fingerprints, check_chester_like,
    ordered_reading_fingerprint, reconcile_with_midi, shortest_bar_period,
};
use rudiment_core::difficulty::{DifficultyProfile, compute_default};
use rudiment_core::metadata::SkillTag;
use rudiment_core::{Exercise, Hand, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const ENTRY_A: &str = "l03_three_limb_system";
const ENTRY_B: &str = "l03_three_limb_system_offbeat";

/// L01 A, the complete two-limb performance A preserves.
const SOURCE_A: &str = "l01_two_limb_reading";
/// L01 B, the complete two-limb performance B preserves.
const SOURCE_B: &str = "l01_two_limb_reading_offbeat";

const KICK: u8 = 36;
const SNARE: u8 = 38;
const HAT: u8 = 42;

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

/// The kick quarter pulse, all sixteen quarters.
fn kick_keys() -> Vec<OnsetKey> {
    (1..=4)
        .flat_map(|bar| {
            (0..8)
                .step_by(2)
                .map(move |eighths| position(bar, eighths, KICK))
        })
        .collect()
}

/// The closed hat on beats 2 and 4, two per bar.
fn hat_keys() -> Vec<OnsetKey> {
    (1..=4)
        .flat_map(|bar| {
            [2, 6]
                .into_iter()
                .map(move |eighths| position(bar, eighths, HAT))
        })
        .collect()
}

fn system_keys() -> Vec<OnsetKey> {
    kick_keys().into_iter().chain(hat_keys()).collect()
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
        limbs.insert(*key, if key.note == KICK { Limb::Rf } else { Limb::Rh });
    }
    for key in &reading {
        limbs.insert(*key, Limb::Lh);
    }
    let kick_cycle: Vec<OnsetKey> = kick_keys().into_iter().filter(|key| key.bar == 1).collect();
    let hat_cycle: Vec<OnsetKey> = hat_keys().into_iter().filter(|key| key.bar == 1).collect();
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
        fixed_limbs: [Limb::Rf, Limb::Rh].into(),
        fixed_cycles: BTreeMap::from([(Limb::Rf, kick_cycle), (Limb::Rh, hat_cycle)]),
        dynamics: reading
            .iter()
            .map(|key| (*key, 1))
            .chain(hat_keys().iter().map(|key| (*key, 1)))
            .chain(kick_keys().iter().map(|key| (*key, 2)))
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

    // Independent reconstruction: the parsed onsets are exactly the preserved
    // L01 reader line plus the two fixed limbs.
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

    let keys = evidence.key_set();

    // Each fixed limb is verified separately with its own one-bar cycle.
    let kick: Vec<OnsetKey> = keys
        .iter()
        .copied()
        .filter(|key| key.note == KICK)
        .collect();
    assert_eq!(positions(&kick), positions(&kick_keys()));
    assert_eq!(shortest_bar_period(&kick), Some(1));
    assert_eq!(kick.len(), 16, "{id} has all sixteen kick quarters");
    let hat: Vec<OnsetKey> = keys.iter().copied().filter(|key| key.note == HAT).collect();
    assert_eq!(positions(&hat), positions(&hat_keys()));
    assert_eq!(
        shortest_bar_period(&hat),
        Some(1),
        "{id} hat cycle is one bar"
    );
    assert_eq!(hat.len(), 8, "{id} has exactly eight hat attacks");

    // The new component is exactly eight events; removing it recovers L01.
    let source =
        MusicalEvidence::from_exercise(&parsed(if id == ENTRY_A { SOURCE_A } else { SOURCE_B }))
            .key_set();
    let hat_set: BTreeSet<OnsetKey> = hat.iter().copied().collect();
    assert_eq!(
        keys.difference(&hat_set).copied().collect::<BTreeSet<_>>(),
        source,
        "{id} without the hat is the complete L01 performance"
    );
    assert_eq!(
        hat_set.difference(&source).count(),
        8,
        "{id} adds exactly eight events"
    );

    // At least one three-way coincidence and one kick+hat attack without the
    // reader, so all three limbs and the two fixed limbs interact.
    let positions_of = |note: u8| note_positions(&keys, note);
    let kick_pos = positions_of(KICK);
    let snare_pos = positions_of(SNARE);
    let hat_pos = positions_of(HAT);
    let three_way = kick_pos
        .intersection(&snare_pos)
        .filter(|pos| hat_pos.contains(pos))
        .count();
    let kick_hat_without_reader = kick_pos
        .intersection(&hat_pos)
        .filter(|pos| !snare_pos.contains(pos))
        .count();
    assert!(three_way >= 1, "{id} needs a three-way coincidence");
    assert!(
        kick_hat_without_reader >= 1,
        "{id} needs a kick+hat attack without the reader"
    );

    // A withholds the reader on two anchor pulses; B has exactly two reading
    // attacks between the anchors.
    let kick_only = kick_pos.difference(&snare_pos).count();
    let reader_only = snare_pos.difference(&kick_pos).count();
    match id {
        ENTRY_A => assert_eq!((kick_only, reader_only), (2, 0)),
        ENTRY_B => assert_eq!((kick_only, reader_only), (2, 2)),
        other => panic!("unexpected entry {other}"),
    }

    // Each reading line has at least two different bar patterns.
    let patterns: BTreeSet<Vec<QuarterPosition>> = snare_pos
        .iter()
        .fold(
            BTreeMap::<u32, Vec<QuarterPosition>>::new(),
            |mut map, (bar, offset)| {
                map.entry(*bar).or_default().push(*offset);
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
            HAT => {
                assert_eq!(hit.velocity, 80, "{id} hat velocity");
                assert_eq!(hit.hand, Hand::R, "{id} hat is the right hand");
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

#[test]
fn the_new_component_has_a_distinct_one_bar_cycle() {
    for id in [ENTRY_A, ENTRY_B] {
        let keys = MusicalEvidence::from_exercise(&parsed(id)).key_set();
        let hat: Vec<OnsetKey> = keys.iter().copied().filter(|key| key.note == HAT).collect();
        let snare: Vec<OnsetKey> = keys
            .iter()
            .copied()
            .filter(|key| key.note == SNARE)
            .collect();
        assert_eq!(shortest_bar_period(&hat), Some(1), "{id} hat cycle");
        assert_ne!(
            shortest_bar_period(&snare),
            Some(1),
            "{id} reader is not a one-bar cycle"
        );
    }
}

#[test]
fn b_changes_only_the_reading_line_relative_to_a() {
    let a = MusicalEvidence::from_exercise(&parsed(ENTRY_A)).key_set();
    let b = MusicalEvidence::from_exercise(&parsed(ENTRY_B)).key_set();
    assert_eq!(note_positions(&a, KICK), note_positions(&b, KICK));
    assert_eq!(note_positions(&a, HAT), note_positions(&b, HAT));
    let added: BTreeSet<(u32, QuarterPosition)> = note_positions(&b, SNARE)
        .difference(&note_positions(&a, SNARE))
        .copied()
        .collect();
    let removed: BTreeSet<(u32, QuarterPosition)> = note_positions(&a, SNARE)
        .difference(&note_positions(&b, SNARE))
        .copied()
        .collect();
    assert!(removed.is_empty(), "B only adds to A's reader line");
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
    let keys = |id: &str| MusicalEvidence::from_exercise(&parsed(id)).key_set();
    let reading = |set: &BTreeSet<OnsetKey>| -> Vec<OnsetKey> {
        set.iter()
            .copied()
            .filter(|key| key.note == SNARE)
            .collect()
    };
    let system = |set: &BTreeSet<OnsetKey>| -> Vec<OnsetKey> {
        set.iter()
            .copied()
            .filter(|key| key.note != SNARE)
            .collect()
    };

    // A keeps L01 A's reader and adds only the hat to the system.
    let parent_a = keys(SOURCE_A);
    let a = keys(ENTRY_A);
    assert_eq!(
        check_c9_separate_changes(
            &reading(&a),
            &system(&a),
            &reading(&parent_a),
            &system(&parent_a)
        ),
        Vec::new(),
        "A keeps the reading line and changes only the system"
    );

    // B keeps A's system and changes only the reading line.
    let b = keys(ENTRY_B);
    assert_eq!(
        check_c9_separate_changes(&reading(&b), &system(&b), &reading(&a), &system(&a)),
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
            .filter(|key| key.note != SNARE)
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

/// Published instrument-independent fingerprints for the reader:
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
fn reader_fingerprints_are_published() {
    assert_eq!(fingerprint(ENTRY_A, SNARE), READER_FINGERPRINT_A);
    assert_eq!(fingerprint(ENTRY_B, SNARE), READER_FINGERPRINT_B);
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
    assert_eq!(a.fixed_limbs, vec![Limb::Rf, Limb::Rh]);
    assert_eq!(b.fixed_limbs, vec![Limb::Rf, Limb::Rh]);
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
            if paired.len() >= 2 {
                let unique: BTreeSet<Limb> = paired.iter().copied().collect();
                assert_eq!(
                    unique.len(),
                    paired.len(),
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
        assert_eq!(
            stored,
            computed,
            "{id} stored profile matches its MIDI: {}",
            serde_json::to_string_pretty(&computed).expect("serialisable difficulty")
        );
        assert_eq!(computed.reference_bpm, 120.0);
        assert_eq!(computed.features.limb_count, 3);
        assert_eq!(computed.features.independent_patterns, 3);
        assert!(computed.features.ostinato_load > 0.0);
        assert!(computed.features.reading_line_load > 0.0);
        assert!(computed.composite(SkillTag::LimbIndependence).score > 0);
    }
    let a = compute_default(&parsed(ENTRY_A)).features;
    let b = compute_default(&parsed(ENTRY_B)).features;
    assert_eq!(a.offbeat_onset_share, 0.0);
    assert!(b.offbeat_onset_share > 0.0);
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

/// Format-0 4/4 60 BPM file from `(tick, note, velocity, lyric)` attacks, each
/// 120 ticks long, ending after four bars. At one tick the lyrics come first in
/// note order, then the attacks, then any note-offs, so the parser pairs each
/// lyric with its note positionally.
fn build_midi(events: &[(u32, u8, u8, Option<&str>)]) -> Vec<u8> {
    // (tick, order, bytes): lyrics before attacks, attacks before note-offs.
    let mut ordered: Vec<(u32, u8, Vec<u8>)> = Vec::new();
    for (tick, note, velocity, lyric) in events {
        if let Some(text) = lyric {
            let mut bytes = vec![0xff, 0x05, text.len() as u8];
            bytes.extend_from_slice(text.as_bytes());
            ordered.push((*tick, 0, bytes));
        }
        ordered.push((*tick, 1, vec![0x99, *note, *velocity]));
        ordered.push((tick + 120, 2, vec![0x89, *note, 0]));
    }
    ordered.sort_by_key(|(tick, order, _)| (*tick, *order));
    let mut track = Vec::new();
    let mut last = 0;
    track.extend([0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40]);
    track.extend([0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08]);
    for (tick, _, bytes) in ordered {
        vlq(tick - last, &mut track);
        last = tick;
        track.extend(bytes);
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

fn lyric_of(key: &OnsetKey) -> Option<&'static str> {
    match key.note {
        KICK => Some("F"),
        SNARE => Some("L"),
        HAT => Some("R"),
        _ => None,
    }
}

fn midi_from(
    keys: &BTreeSet<OnsetKey>,
    lyric: impl Fn(&OnsetKey) -> Option<&'static str>,
) -> Vec<u8> {
    let events: Vec<(u32, u8, u8, Option<&str>)> = keys
        .iter()
        .map(|key| (tick_of(key), key.note, velocity_of(key), lyric(key)))
        .collect();
    build_midi(&events)
}

fn evidence_from(keys: &BTreeSet<OnsetKey>) -> MusicalEvidence {
    let exercise = parse_midi(&midi_from(keys, lyric_of), "counterexample.mid", None)
        .expect("counterexample parses");
    MusicalEvidence::from_exercise(&exercise)
}

#[test]
fn a_hat_that_follows_the_reader_omission_is_rejected() {
    // The hat has its own one-bar cycle, so it must sound where the reader rests.
    let mut keys = full_set(BRIEF_A);
    for gap in [position(1, 6, HAT), position(3, 2, HAT)] {
        keys.remove(&gap);
    }
    let evidence = evidence_from(&keys);
    let expected = brief_expectation(&profile(ENTRY_A), BRIEF_A);
    let failures = check_chester_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::C4),
        "a hat that drops out with the reader must fail C4: {failures:?}"
    );
    let hat: Vec<OnsetKey> = evidence
        .key_set()
        .into_iter()
        .filter(|key| key.note == HAT)
        .collect();
    assert_ne!(positions(&hat), positions(&hat_keys()));
}

#[test]
fn an_extra_offbeat_in_the_system_is_rejected() {
    let mut keys = full_set(BRIEF_A);
    keys.insert(position(2, 1, HAT));
    let evidence = evidence_from(&keys);
    let expected = brief_expectation(&profile(ENTRY_A), BRIEF_A);
    let failures = check_chester_like(&expected, &evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::C1),
        "an extra offbeat hat has no declared limb: {failures:?}"
    );
}

#[test]
fn a_swapped_hand_is_rejected() {
    // The hat is marked L and the snare R: the onset set is unchanged, so only
    // the sticking-versus-limb reconciliation can catch the swap.
    let keys = full_set(BRIEF_A);
    let swapped = |key: &OnsetKey| match key.note {
        HAT => Some("L"),
        SNARE => Some("R"),
        KICK => Some("F"),
        _ => None,
    };
    let exercise =
        parse_midi(&midi_from(&keys, swapped), "swapped.mid", None).expect("counterexample parses");
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let errors = reconcile_with_midi(&profile(ENTRY_A), &evidence);
    assert!(
        errors
            .iter()
            .any(|error| matches!(error, MusicalProfileError::StickingDisagreesWithLimb { .. })),
        "a swapped hand marker must be rejected: {errors:?}"
    );
}
