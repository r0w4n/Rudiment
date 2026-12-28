//! Independent musical checks for the Z04a stage 4 soft-stroke bridge (#720).
//!
//! The three studies are reconstructed here from their musical brief as
//! literal per-bar eighth-grid positions, never from the authored profile.
//! A adds one isolated soft snare stroke to a quarter pulse in a new position
//! each bar, B consolidates with two soft strokes in changing pair positions,
//! and C transfers the S04 B displaced reading line as left-hand ghost/offbeat
//! strokes over a fixed quarter closed-hat and kick system.

use rudiment_core::authoring::{
    AuthoringCatalogue, ExerciseAuthoringProfile, LearningRole, Limb, validate_catalogue,
    validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, MusicalProfileError, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::dynamics::{
    DynamicIntent, DynamicOutcome, DynamicsThresholds, assess, intent_from_authored_velocity,
    summarize,
};
use rudiment_core::{Exercise, Hand, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const A: &str = "s05_isolated_ghost";
const B: &str = "s05_ghost_pair";
const C: &str = "s05_displacement_ghost_kit";
const SNARE: u8 = 38;
const HAT: u8 = 42;
const KICK: u8 = 36;

/// A: quarter pulse plus one ghost at eighth positions 1, 3, 5, 7.
const BRIEF_A: &[&[u32]] = &[
    &[0, 1, 2, 4, 6],
    &[0, 2, 3, 4, 6],
    &[0, 2, 4, 5, 6],
    &[0, 2, 4, 6, 7],
];
/// B: quarter pulse plus two ghosts in changing pairs.
const BRIEF_B: &[&[u32]] = &[
    &[0, 1, 2, 4, 5, 6],
    &[0, 2, 3, 4, 6, 7],
    &[0, 1, 2, 4, 6, 7],
    &[0, 2, 3, 4, 5, 6],
];
/// C: the S04 B displaced reading line.
const BRIEF_C: &[&[u32]] = &[&[0, 2, 5], &[0, 1, 2, 4, 6], &[0, 5, 6], &[0, 2, 3, 4, 6]];

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}

fn manifest() -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("manifest.json")).expect("manifest"),
    )
    .expect("valid manifest")
}

fn entry(id: &str) -> serde_json::Value {
    manifest()["exercises"]
        .as_array()
        .expect("exercises")
        .iter()
        .find(|e| e["id"] == id)
        .unwrap_or_else(|| panic!("manifest entry {id}"))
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
        .unwrap_or_else(|| panic!("profile {id}"))
}

fn parsed(id: &str) -> Exercise {
    let bytes = std::fs::read(exercise_dir().join(format!("{id}.mid"))).expect("MIDI asset");
    parse_midi(&bytes, id, None).expect("MIDI parses")
}

fn pos(bar: u32, eighths: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(eighths), 2),
        note,
        channel: 9,
    }
}

fn snare_set(brief: &[&[u32]]) -> BTreeSet<OnsetKey> {
    brief
        .iter()
        .enumerate()
        .flat_map(|(i, bar)| bar.iter().map(move |e| pos(i as u32 + 1, *e, SNARE)))
        .collect()
}

fn expected_set(id: &str) -> BTreeSet<OnsetKey> {
    match id {
        A => snare_set(BRIEF_A),
        B => snare_set(BRIEF_B),
        C => {
            let mut set = snare_set(BRIEF_C);
            for bar in 1..=4u32 {
                for beat in 0..4u32 {
                    set.insert(pos(bar, beat * 2, HAT));
                }
                for beat in [0u32, 2] {
                    set.insert(pos(bar, beat * 2, KICK));
                }
            }
            set
        }
        other => panic!("unknown {other}"),
    }
}

#[test]
fn stage4_bridge_events_profiles_and_velocity_layers() {
    let manifest_ids: Vec<String> = manifest()["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect();
    let ids: Vec<&str> = manifest_ids.iter().map(String::as_str).collect();
    let catalogue = profiles();
    validate_catalogue(&ids, &catalogue.profiles).expect("catalogue profiles valid");

    for id in [A, B, C] {
        let p = profile(id);
        validate_profile(&p).expect("profile valid");
        assert_eq!(p.role, LearningRole::Teaching, "{id} role");
        let ex = parsed(id);
        let ev = MusicalEvidence::from_exercise(&ex);
        assert_eq!(ev.key_set(), expected_set(id), "{id} reconstructed events");
        assert_eq!(
            reconcile_with_midi(&p, &ev),
            Vec::new(),
            "{id} profile reconciles"
        );
        assert_eq!((ex.meter_numerator, ex.meter_denominator), (4, 4));
        assert!((ex.tempo_bpm - 60.0).abs() < 0.01);
        assert_eq!(ex.end_tick, 4 * 4 * u64::from(ex.ticks_per_beat));
        assert_eq!(
            entry(id)["note_count"].as_u64().unwrap() as usize,
            ex.hits.len()
        );
    }

    // A and B: the quarter pulse is unchanged, and the soft layer is isolated.
    for (id, brief) in [(A, BRIEF_A), (B, BRIEF_B)] {
        let ex = parsed(id);
        for bar in 1..=4u32 {
            let pulse: Vec<_> = ex
                .hits
                .iter()
                .filter(|h| {
                    (h.tick / 1920) as u32 + 1 == bar && h.note == SNARE && h.velocity == 80
                })
                .collect();
            assert_eq!(pulse.len(), 4, "{id} bar {bar} keeps four tap pulses");
            assert!(pulse.iter().all(|h| h.hand != Hand::Unknown));
        }
        let ghosts: Vec<_> = ex.hits.iter().filter(|h| h.velocity == 45).collect();
        assert_eq!(
            ghosts.len(),
            brief.iter().map(|b| b.len() - 4).sum::<usize>(),
            "{id} ghost count"
        );
        assert!(ghosts.iter().all(|h| h.note == SNARE));
        let patterns: BTreeSet<Vec<u32>> = (1..=4u32)
            .map(|bar| {
                ex.hits
                    .iter()
                    .filter(|h| (h.tick / 1920) as u32 + 1 == bar && h.velocity == 45)
                    .map(|h| (h.tick % 1920 / 240) as u32)
                    .collect()
            })
            .collect();
        assert_eq!(patterns.len(), 4, "{id} ghost positions change each bar");
    }
    // B adds exactly one ghost per bar over A.
    let a_set = MusicalEvidence::from_exercise(&parsed(A)).key_set();
    let b_events = parsed(B);
    let b_ghosts: BTreeSet<OnsetKey> = b_events
        .hits
        .iter()
        .filter(|h| h.velocity == 45)
        .map(|h| OnsetKey {
            bar: (h.tick / 1920) as u32 + 1,
            offset: QuarterPosition::new(h.tick % 1920 / 240, 2),
            note: SNARE,
            channel: 9,
        })
        .collect();
    let a_ghosts: BTreeSet<OnsetKey> = parsed(A)
        .hits
        .iter()
        .filter(|h| h.velocity == 45)
        .map(|h| OnsetKey {
            bar: (h.tick / 1920) as u32 + 1,
            offset: QuarterPosition::new(h.tick % 1920 / 240, 2),
            note: SNARE,
            channel: 9,
        })
        .collect();
    assert_eq!(b_ghosts.len(), 8);
    assert_eq!(a_ghosts.len(), 4);
    assert_eq!(
        a_set.iter().filter(|k| k.note == SNARE).count() + 4,
        b_events.hits.iter().filter(|h| h.note == SNARE).count()
    );

    // C: fixed system repeats every bar; the reading line matches S04 B.
    let ex = parsed(C);
    let ev = MusicalEvidence::from_exercise(&ex);
    let c_set = ev.key_set();
    let s04: BTreeSet<OnsetKey> =
        MusicalEvidence::from_exercise(&parsed("s04_eighth_displacement_placement")).key_set();
    let c_reading: BTreeSet<OnsetKey> = c_set.iter().copied().filter(|k| k.note == SNARE).collect();
    assert_eq!(c_reading, s04, "C keeps the S04 B reading line");
    let hat: BTreeSet<OnsetKey> = c_set.iter().copied().filter(|k| k.note == HAT).collect();
    let kick: BTreeSet<OnsetKey> = c_set.iter().copied().filter(|k| k.note == KICK).collect();
    assert_eq!(hat.len(), 16);
    assert_eq!(kick.len(), 8);
    for bar in 1..=4u32 {
        for beat in 0..4u32 {
            assert!(
                hat.contains(&pos(bar, beat * 2, HAT)),
                "hat bar {bar} beat {beat}"
            );
        }
        for beat in [0u32, 2] {
            assert!(kick.contains(&pos(bar, beat * 2, KICK)), "kick bar {bar}");
        }
    }
    let c_ghosts: Vec<_> = ex
        .hits
        .iter()
        .filter(|h| h.note == SNARE && h.velocity == 45)
        .collect();
    assert_eq!(c_ghosts.len(), 4, "four offbeat reading strokes are soft");
    for ghost in &c_ghosts {
        assert_eq!(ghost.hand, Hand::L);
        assert!((ghost.tick % 480) != 0, "ghost is off the quarter grid");
    }
    assert!(
        ex.hits
            .iter()
            .filter(|h| h.note == 42)
            .all(|h| h.hand == Hand::R && h.velocity == 80)
    );
    assert!(
        ex.hits
            .iter()
            .filter(|h| h.note == 36)
            .all(|h| h.hand == Hand::Unknown && h.velocity == 90)
    );
    let p = profile(C);
    assert_eq!(p.fixed_limbs, vec![Limb::Rf, Limb::Rh]);
    assert_eq!(p.reading_limb, Some(Limb::Lh));

    // Timing-only alternative: authored ghost (45) and tap (80) strokes carry
    // explicit dynamic intent, and without velocity evidence (no calibrated
    // pad) dynamics reports Unavailable instead of a failure. Timing stays the
    // only graded demand for these studies.
    let ex_a = parsed(A);
    let ghost = ex_a
        .hits
        .iter()
        .find(|h| h.velocity == 45)
        .expect("ghost stroke");
    let tap = ex_a
        .hits
        .iter()
        .find(|h| h.velocity == 80)
        .expect("tap stroke");
    assert_eq!(
        intent_from_authored_velocity(ghost.velocity),
        DynamicIntent::Ghost
    );
    assert_eq!(
        intent_from_authored_velocity(tap.velocity),
        DynamicIntent::Tap
    );
    let thresholds = DynamicsThresholds::default();
    let ghost_outcome = assess(ghost.velocity, DynamicIntent::Ghost, None, &thresholds);
    let tap_outcome = assess(tap.velocity, DynamicIntent::Tap, None, &thresholds);
    assert_eq!(ghost_outcome, DynamicOutcome::Unavailable);
    assert_eq!(tap_outcome, DynamicOutcome::Unavailable);
    assert!(!ghost_outcome.is_dynamic_failure());
    let summary = summarize(&[ghost_outcome, tap_outcome]);
    assert!(summary.unavailable);
    assert_eq!((summary.passed, summary.failed), (0, 0));
    assert_eq!(summary.accuracy, None);

    // Failing mutations: a ghost moved onto the beat is rejected by
    // reconcile_with_midi, and a foot limb on snare is rejected.
    let mut wrong = snare_set(BRIEF_A);
    wrong.remove(&pos(1, 1, SNARE));
    wrong.insert(pos(1, 2, SNARE));
    assert_ne!(
        wrong,
        expected_set(A),
        "moved ghost mutations must change the brief set"
    );
    let mut wrong_evidence = MusicalEvidence::from_exercise(&parsed(A));
    for onset in &mut wrong_evidence.onsets {
        if onset.bar == 1 && onset.note == SNARE && onset.offset == QuarterPosition::new(1, 2) {
            onset.offset = QuarterPosition::new(3, 2);
        }
    }
    let ghost_errors = reconcile_with_midi(&profile(A), &wrong_evidence);
    assert!(
        ghost_errors
            .iter()
            .any(|e| matches!(e, MusicalProfileError::UnexpectedOnset { .. }))
            && ghost_errors
                .iter()
                .any(|e| matches!(e, MusicalProfileError::ExpectedEventMissing { .. })),
        "moved ghost rejected by reconcile_with_midi: {ghost_errors:?}"
    );
    let mut bad_profile = profile(A);
    for assignment in &mut bad_profile.limb_assignments {
        if assignment.event.bar == 1
            && assignment.event.offset.numerator == 1
            && assignment.event.offset.denominator == 2
        {
            assignment.limb = Limb::Rf;
        }
    }
    let errors = reconcile_with_midi(&bad_profile, &MusicalEvidence::from_exercise(&parsed(A)));
    assert!(
        errors.iter().any(|e| matches!(
            e,
            MusicalProfileError::StickingDisagreesWithLimb { .. }
                | MusicalProfileError::FootLimbOnHandInstrument { .. }
        )),
        "foot limb on snare rejected: {errors:?}"
    );

    // Assessment S04 stays excluded from stage 4 teaching lists and dispositions.
    let map: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("stage-map.json")).unwrap(),
    )
    .unwrap();
    let stage4 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 4)
        .unwrap();
    for list in ["first_teaching_ids", "consolidation_application_ids"] {
        assert!(
            !stage4[list]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "s04_eighth_displacement_assessment")
        );
    }
    for id in [A, B, C] {
        let assigned = map["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .unwrap();
        assert_eq!(assigned["stage"], 4, "{id} assigned to stage 4");
    }
}
