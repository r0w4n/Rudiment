//! Independent musical checks for the 4/4 rest-and-tie reading bridge family
//! (issue #874).
//!
//! The two studies are reconstructed from their musical brief as literal
//! per-bar quarter positions, never from the authored profile. The tests check
//! that the rests are real silences, that the tie is a sustained same-pitch
//! gate across the barline, that the tie continuation keeps the starting hand,
//! and that each progression parent edit is exactly the declared one.
//! Negative cases reject an attack written in place of a rest and a released
//! gate that merely re-strikes instead of tying.

use rudiment_core::authoring::{
    AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb, validate_catalogue,
    validate_profile,
};
use rudiment_core::authoring_validation::{
    Criterion, MusicalEvidence, MusicalExpectation, OnsetKey, QuarterPosition,
    check_r8_parent_objective, check_reed_like, reconcile_with_midi,
};
use rudiment_core::{Exercise, ExpectedHit, Hand, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const REST: &str = "s06_rest_reading";
const TIE: &str = "s06_tie_reading";
const F01: &str = "f01_singles_quarters";

/// A: quarter grid, quarter rest on bar 1 beat 4, half rest on bar 3 beats 3-4.
const BRIEF_A: &[&[u32]] = &[&[0, 1, 2], &[0, 1, 2, 3], &[0, 1], &[0, 1, 2, 3]];
/// B: A plus the bar-1 beat-4 tie start; the bar-3 half rest remains.
const BRIEF_B: &[&[u32]] = &[&[0, 1, 2, 3], &[0, 1, 2, 3], &[0, 1], &[0, 1, 2, 3]];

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

fn parsed(id: &str) -> Exercise {
    let bytes = std::fs::read(exercise_dir().join(format!("{id}.mid"))).expect("MIDI asset");
    parse_midi(&bytes, id, None).expect("MIDI parses")
}

fn position(bar: u32, beat: u32) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(beat), 1),
        note: 38,
        channel: 9,
    }
}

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

/// Every quarter beat the brief leaves silent, including both beats of a
/// half rest, so a half rest cannot hide a sounded second beat.
fn brief_silences(brief: &[&[u32]]) -> Vec<(u32, QuarterPosition)> {
    let mut silences = Vec::new();
    for (index, beats) in brief.iter().enumerate() {
        for beat in 0..4u32 {
            if !beats.contains(&beat) {
                silences.push((index as u32 + 1, QuarterPosition::new(u64::from(beat), 1)));
            }
        }
    }
    silences
}

/// Explicit hand assignments for the brief. Every shared B event keeps A's
/// hand; the new bar-1 beat-4 stroke starts the LH tie and its bar-2 beat-1
/// continuation stays on LH rather than re-striking with the alternating hand.
fn brief_hands(id: &str, brief: &[&[u32]]) -> BTreeMap<OnsetKey, Limb> {
    // A alternates R/L by attack. B keeps every shared A hand and inserts the
    // LH tie start on bar 1 beat 4; the LH tied continuation on bar 2 beat 1
    // keeps LH instead of starting a new alternating stroke.
    const HANDS_A: &[&[Hand]] = &[
        &[Hand::R, Hand::L, Hand::R],
        &[Hand::L, Hand::R, Hand::L, Hand::R],
        &[Hand::L, Hand::R],
        &[Hand::L, Hand::R, Hand::L, Hand::R],
    ];
    const HANDS_B: &[&[Hand]] = &[
        &[Hand::R, Hand::L, Hand::R, Hand::L],
        &[Hand::L, Hand::R, Hand::L, Hand::R],
        &[Hand::L, Hand::R],
        &[Hand::L, Hand::R, Hand::L, Hand::R],
    ];
    let mut hands = BTreeMap::new();
    let mut ordinal = 0usize;
    for (index, beats) in brief.iter().enumerate() {
        let bar = index as u32 + 1;
        for (beat_index, beat) in beats.iter().enumerate() {
            let hand = match id {
                TIE => HANDS_B[index][beat_index],
                REST => HANDS_A[index][beat_index],
                _ => {
                    if ordinal.is_multiple_of(2) {
                        Hand::R
                    } else {
                        Hand::L
                    }
                }
            };
            ordinal += 1;
            let limb = match hand {
                Hand::R => Limb::Rh,
                Hand::L => Limb::Lh,
                other => panic!("unexpected authored hand {other:?}"),
            };
            hands.insert(position(bar, *beat), limb);
        }
    }
    hands
}

fn brief_expectation(
    profile: &ExerciseAuthoringProfile,
    id: &str,
    brief: &[&[u32]],
) -> MusicalExpectation {
    let reading = brief_keys(brief);
    let limbs = brief_hands(id, brief);
    MusicalExpectation {
        meter: profile.meter,
        grid: profile.grid,
        reading: reading.clone(),
        system: Vec::new(),
        silences: brief_silences(brief),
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

fn hit_at(exercise: &Exercise, bar: u32, beat: u32) -> &ExpectedHit {
    let tick = u64::from(bar - 1) * bar_ticks(exercise)
        + u64::from(beat) * u64::from(exercise.ticks_per_beat);
    exercise
        .hits
        .iter()
        .find(|hit| hit.tick == tick && hit.note == 38)
        .unwrap_or_else(|| panic!("snare hit at bar {bar} beat {beat} exists"))
}

/// Pair consecutive same-pitch strokes whose previous MIDI gate overlaps the
/// next onset, matching the production renderer's tie derivation.
fn tie_pairs(exercise: &Exercise, hits: &[ExpectedHit]) -> Vec<(u64, u64)> {
    let ticks_per_beat = f64::from(exercise.ticks_per_beat);
    let mut last_by_note: BTreeMap<u8, &ExpectedHit> = BTreeMap::new();
    let mut pairs = Vec::new();
    for hit in hits.iter().filter(|hit| !hit.grace) {
        if let Some(previous) = last_by_note.get(&hit.note)
            && let Some(duration) = previous.raw_duration_ticks
        {
            let gate_end = previous.beat + duration as f64 / ticks_per_beat;
            if gate_end > hit.beat + 0.001 {
                pairs.push((previous.tick, hit.tick));
            }
        }
        last_by_note.insert(hit.note, hit);
    }
    pairs
}

fn assert_entry(id: &str, brief: &[&[u32]]) {
    let profile = profile(id);
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    let expected = brief_expectation(&profile, id, brief);
    let expected_keys: BTreeSet<OnsetKey> = expected.reading.iter().copied().collect();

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
    let failures = check_reed_like(&expected, &evidence);
    assert_eq!(failures, Vec::new(), "{id} violates R1-R7: {failures:?}");

    // Profile silences name the exact silent positions in the brief.
    let profile_silences: BTreeSet<(u32, u64)> = profile
        .expected_silences
        .iter()
        .map(|silence| {
            (
                silence.bar,
                QuarterPosition::from_beat_offset(silence.offset, profile.meter).numerator(),
            )
        })
        .collect();
    let brief_silences: BTreeSet<(u32, u64)> = brief_silences(brief)
        .into_iter()
        .map(|(bar, offset)| (bar, offset.numerator()))
        .collect();
    assert_eq!(profile_silences, brief_silences, "{id} silence positions");

    // At least two distinct bar patterns, four complete bars, uniform taps.
    let patterns: BTreeSet<Vec<u64>> = brief
        .iter()
        .map(|beats| beats.iter().map(|beat| u64::from(*beat)).collect())
        .collect();
    assert!(patterns.len() >= 2, "{id} has one bar pattern only");
    assert!((exercise.tempo_bpm - 60.0).abs() < 0.01);
    assert_eq!(
        (exercise.meter_numerator, exercise.meter_denominator),
        (4, 4)
    );
    assert_eq!(exercise.end_tick, 4 * bar_ticks(&exercise));
    assert!(
        exercise
            .hits
            .iter()
            .all(|hit| hit.note == 38 && hit.velocity == 80 && !hit.grace),
        "{id} uses non-grace uniform snare taps at velocity 80"
    );

    // Every parsed hand agrees with the independently authored limb map.
    for hit in &exercise.hits {
        let key = OnsetKey {
            bar: u32::try_from(hit.tick / bar_ticks(&exercise)).expect("bar") + 1,
            offset: QuarterPosition::new(
                (hit.tick % bar_ticks(&exercise)) / u64::from(exercise.ticks_per_beat),
                1,
            ),
            note: hit.note,
            channel: hit.channel,
        };
        let expected_limb = expected.limbs.get(&key).expect("brief limb");
        assert_eq!(
            match expected_limb {
                Limb::Rh => Hand::R,
                Limb::Lh => Hand::L,
                other => panic!("unexpected brief limb {other:?}"),
            },
            hit.hand,
            "{id} hand at {key}"
        );
    }
}

#[test]
fn catalogue_entries_and_profiles_are_complete_and_reconcile() {
    let manifest = manifest();
    let ids: Vec<&str> = manifest["exercises"]
        .as_array()
        .expect("exercises")
        .iter()
        .map(|entry| entry["id"].as_str().expect("id"))
        .collect();
    assert_eq!(ids.len(), 131, "catalogue count includes the two additions");
    let catalogue = profiles();
    validate_catalogue(&ids, &catalogue.profiles).expect("catalogue profiles validate");
    assert_eq!(
        catalogue
            .profiles
            .iter()
            .filter(|profile| profile.family_id == "rest-and-tie-reading")
            .count(),
        2,
        "the bridge family has two entries"
    );

    for (id, title) in [(REST, "Rest reading bridge"), (TIE, "Tie reading bridge")] {
        let profile = profile(id);
        validate_profile(&profile).expect("profile valid");
        assert_eq!(profile.role, LearningRole::Teaching);
        assert_eq!(profile.family_id, "rest-and-tie-reading");
        assert_eq!(profile.meter.numerator, 4);
        assert_eq!(profile.meter.denominator, 4);
        assert_eq!(profile.grid.subdivisions_per_beat, 1);
        assert!(profile.expected_parent_edit.is_some());
        assert!(
            profile.learning_objective.contains("rest")
                || profile.learning_objective.contains("tie")
        );

        let entry = manifest_entry(id);
        let exercise = parsed(id);
        assert_eq!(entry["title"], title);
        assert_eq!(entry["meter"], "4/4");
        assert_eq!(entry["bars"], 4);
        assert_eq!(entry["starting_bpm"], 60);
        assert_eq!(
            entry["note_count"].as_u64().expect("note count") as usize,
            exercise.hits.len()
        );
        assert_eq!(
            entry["sha256"].as_str().expect("sha"),
            exercise.content_hash
        );
        assert_eq!(entry["instruments"], serde_json::json!(["snare"]));
        assert_eq!(entry["gm_notes"], serde_json::json!([38]));
        assert!(
            entry["provenance"]
                .as_str()
                .expect("provenance")
                .contains("Issue #874")
        );
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        let fallback = &entry["metadata"]["equipment"]["fallback"];
        assert!(!fallback["note"].as_str().expect("fallback note").is_empty());
    }
}

#[test]
fn rest_bridge_has_real_silences_and_no_tie() {
    let exercise = parsed(REST);
    assert_entry(REST, BRIEF_A);
    assert_eq!(exercise.hits.len(), 13);
    assert_eq!(tie_pairs(&exercise, &exercise.hits), Vec::new());

    // Bar 1 beat 4 and bar 3 beats 3-4 (0-based offsets 3, 2 and 3) are silent.
    for (bar, beat) in [(1u32, 3u32), (3, 2), (3, 3)] {
        assert!(
            !exercise.hits.iter().any(|hit| hit.tick
                == u64::from(bar - 1) * bar_ticks(&exercise)
                    + u64::from(beat) * u64::from(exercise.ticks_per_beat)),
            "bar {bar} beat {} stays silent",
            beat + 1
        );
    }
    // Beats 1 and 2 sound in every bar; bars 2 and 4 stay full.
    for bar in 1..=4u32 {
        for beat in [0u32, 1] {
            let _ = hit_at(&exercise, bar, beat);
        }
    }
    for bar in [2u32, 4] {
        for beat in 0..4u32 {
            let _ = hit_at(&exercise, bar, beat);
        }
    }
    let profile = profile(REST);
    assert!(profile.notation_intent.rest_or_tie.contains("half rest"));
    assert!(
        profile
            .notation_intent
            .rest_or_tie
            .to_lowercase()
            .contains("quarter rest")
    );
    assert!(profile.notation_intent.rest_or_tie.contains("no ties"));
}

#[test]
fn tie_bridge_has_one_cross_bar_tie_on_the_starting_hand() {
    let exercise = parsed(TIE);
    assert_entry(TIE, BRIEF_B);
    assert_eq!(exercise.hits.len(), 14);

    // The bar-1 beat-4 gate overlaps the bar-2 beat-1 onset: the renderer
    // derives the cross-bar tie from the production MIDI gate.
    let start = hit_at(&exercise, 1, 3);
    let continuation = hit_at(&exercise, 2, 0);
    assert_eq!(start.hand, Hand::L);
    assert_eq!(continuation.hand, Hand::L, "tie continuation stays on LH");
    assert!(
        start
            .raw_duration_ticks
            .is_some_and(|duration| duration > u64::from(exercise.ticks_per_beat)),
        "bar-1 beat-4 gate must extend past bar-2 beat 1"
    );
    assert_eq!(
        tie_pairs(&exercise, &exercise.hits),
        vec![(start.tick, continuation.tick)],
        "exactly one same-pitch overlap crosses the barline"
    );

    let profile = profile(TIE);
    assert!(profile.notation_intent.rest_or_tie.contains("tie"));
    assert!(
        profile
            .notation_intent
            .rest_or_tie
            .to_lowercase()
            .contains("half rest")
    );
    assert!(profile.notation_intent.sticking.contains("continuation"));
}

#[test]
fn r8_measures_exactly_each_declared_parent_edit() {
    let parent = parsed(F01);
    let evidence = MusicalEvidence::from_exercise(&parent);
    let keys: BTreeSet<OnsetKey> = evidence.key_set();
    let a: BTreeSet<OnsetKey> = brief_keys(BRIEF_A).into_iter().collect();
    let allowed_a: BTreeSet<OnsetKey> = [position(1, 3), position(3, 2), position(3, 3)].into();
    assert_eq!(
        keys.symmetric_difference(&a)
            .copied()
            .collect::<BTreeSet<_>>(),
        allowed_a,
        "A removes only bar-1 beat 4 and bar-3 beats 3-4 from f01"
    );
    assert_eq!(
        check_r8_parent_objective(
            &a.iter().copied().collect::<Vec<_>>(),
            &keys.iter().copied().collect::<Vec<_>>(),
            &allowed_a
        ),
        Vec::new()
    );

    let b: BTreeSet<OnsetKey> = brief_keys(BRIEF_B).into_iter().collect();
    let allowed_b: BTreeSet<OnsetKey> = [position(1, 3)].into();
    assert_eq!(
        a.symmetric_difference(&b).copied().collect::<BTreeSet<_>>(),
        allowed_b,
        "B adds only bar-1 beat 4 over A"
    );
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
fn named_wrong_alternatives_are_rejected() {
    // Wrong alternative 1: an attack written into a required rest. It changes
    // the rest brief and fails R5 when compared with the authored rest file.
    let rest_exercise = parsed(REST);
    let rest_evidence = MusicalEvidence::from_exercise(&rest_exercise);
    // Fill the bar-1 beat-3 rest with an extra attack.
    let wrong_first: &[u32] = &[0, 1, 2, 3];
    let wrong_brief: [&[u32]; 4] = [wrong_first, BRIEF_A[1], BRIEF_A[2], BRIEF_A[3]];
    let wrong_expected = brief_expectation(&profile(REST), "wrong-rest", &wrong_brief);
    let failures = check_reed_like(&wrong_expected, &rest_evidence);
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::R5),
        "extra attack in a rest is rejected: {failures:?}"
    );

    // Wrong alternative 2: a released short gate at bar 1 beat 4 re-strikes
    // bar 2 beat 1 instead of sustaining a tie.
    let tie_exercise = parsed(TIE);
    let mut released = tie_exercise.clone();
    let start_tick = hit_at(&tie_exercise, 1, 3).tick;
    for hit in &mut released.hits {
        if hit.tick == start_tick {
            hit.raw_duration_ticks = Some(120);
        }
    }
    assert_eq!(
        tie_pairs(&released, &released.hits),
        Vec::new(),
        "released gate must not render a tie"
    );

    // Wrong alternative 3: B also removes the bar-3 beat-4 rest (adds an
    // undeclared attack). R8 rejects the extra edit outside the allowed one.
    let a: BTreeSet<OnsetKey> = brief_keys(BRIEF_A).into_iter().collect();
    let mut wrong_b: BTreeSet<OnsetKey> = brief_keys(BRIEF_B).into_iter().collect();
    wrong_b.insert(position(3, 3));
    let allowed_b: BTreeSet<OnsetKey> = [position(1, 3)].into();
    let failures = check_r8_parent_objective(
        &wrong_b.iter().copied().collect::<Vec<_>>(),
        &a.iter().copied().collect::<Vec<_>>(),
        &allowed_b,
    );
    assert!(
        failures
            .iter()
            .any(|(criterion, _)| *criterion == Criterion::R8),
        "undeclared extra attack is rejected: {failures:?}"
    );
}
