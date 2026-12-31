//! Regression coverage for issue #812: Flam (PAS20) and Drag (PAS31) must
//! engrave their offbeat principals on the same beats the scorer evaluates.
//!
//! The chosen representation preserves the authored offbeat timing: notation,
//! metronome, playback and scoring all agree on 1&, 2& and 3& in every bar.

use rudiment_core::{Exercise, ExpectedHit, InputSource, ObservedHit, parse_midi, score_session};
use std::path::{Path, PathBuf};

const BAR: f64 = 4.0;
const EPSILON: f64 = 0.001;

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}

fn parsed(id: &str) -> Exercise {
    let bytes = std::fs::read(exercise_dir().join(format!("{id}.mid"))).expect("MIDI asset");
    parse_midi(&bytes, id, None).expect("MIDI parses")
}

fn principal_for_grace(hits: &[ExpectedHit], index: usize) -> Option<&ExpectedHit> {
    let grace = &hits[index];
    hits.iter().skip(index + 1).find(|candidate| {
        !candidate.grace && candidate.beat > grace.beat && candidate.beat - grace.beat <= 0.25
    })
}

fn displayed_beat(hits: &[ExpectedHit], index: usize) -> f64 {
    let hit = &hits[index];
    if hit.grace {
        let principal = principal_for_grace(hits, index).expect("grace has a principal");
        principal.notation_beat + (hit.beat - principal.beat)
    } else {
        hit.notation_beat
    }
}

fn observed(hits: &[ExpectedHit], displayed: bool) -> Vec<ObservedHit> {
    hits.iter()
        .enumerate()
        .map(|(index, hit)| {
            let beat = if displayed {
                displayed_beat(hits, index)
            } else {
                hit.beat
            };
            ObservedHit {
                timestamp_ms: beat * 1000.0,
                instrument: hit.instrument,
                articulation: hit.articulation,
                velocity: hit.velocity,
                source: InputSource::Midi,
                raw_note: Some(hit.note),
                raw_channel: Some(hit.channel),
            }
        })
        .collect()
}

fn assert_replay_scores_100(exercise: &Exercise, displayed: bool) {
    let hits = observed(&exercise.hits, displayed);
    let summary = score_session(&exercise.hits, &hits, 60.0, 0.0, 0.0);
    assert_eq!(
        summary.score,
        Some(100.0),
        "score for displayed={displayed}"
    );
    assert_eq!(summary.missed, 0, "missed for displayed={displayed}");
    assert_eq!(summary.extras, 0, "extras for displayed={displayed}");
    assert_eq!(summary.wrong_instrument, 0);
    let principals = exercise.hits.iter().filter(|hit| !hit.grace).count();
    let ornaments = exercise.hits.iter().filter(|hit| hit.grace).count();
    assert_eq!(summary.expected, principals);
    assert_eq!(summary.matched, principals);
    assert_eq!(summary.ornament_expected, ornaments);
    assert_eq!(summary.ornament_detected, ornaments);
}

fn assert_offbeat_exercise(id: &str, graces_per_principal: usize, expected_graces: usize) {
    let exercise = parsed(id);
    let hits = &exercise.hits;
    let principals: Vec<&ExpectedHit> = hits.iter().filter(|hit| !hit.grace).collect();
    let graces: Vec<&ExpectedHit> = hits.iter().filter(|hit| hit.grace).collect();
    assert_eq!(
        principals.len(),
        12,
        "{id} has three principals in each of four bars"
    );
    assert_eq!(graces.len(), expected_graces, "{id} grace count");

    for bar in 0..4_i32 {
        let bar_start = f64::from(bar) * BAR;
        let bar_principals: Vec<&ExpectedHit> = principals
            .iter()
            .copied()
            .filter(|hit| hit.beat >= bar_start && hit.beat < bar_start + BAR)
            .collect();
        assert_eq!(bar_principals.len(), 3, "{id} bar {} principals", bar + 1);
        let authored = [0.5, 1.5, 2.5];
        for (principal, offset) in bar_principals.iter().zip(authored) {
            let expected = bar_start + offset;
            assert!(
                (principal.beat - expected).abs() < EPSILON,
                "{id} bar {} authored beat {} vs {expected}",
                bar + 1,
                principal.beat
            );
            assert!(
                (principal.notation_beat - expected).abs() < EPSILON,
                "{id} bar {} notation beat {} vs {expected}",
                bar + 1,
                principal.notation_beat
            );
            assert!(
                principal.notation_beat.rem_euclid(BAR) > 0.2,
                "{id} bar {} must not print a principal on beat 1",
                bar + 1
            );
        }
        let opening_rest = bar_principals[0].notation_beat - bar_start;
        assert!(
            (opening_rest - 0.5).abs() < EPSILON,
            "{id} bar {} opens with an eighth rest before the and-of-1 principal",
            bar + 1
        );
        for principal in bar_principals {
            let attached = hits
                .iter()
                .enumerate()
                .filter(|(index, hit)| {
                    hit.grace
                        && principal_for_grace(hits, *index)
                            .is_some_and(|candidate| std::ptr::eq(candidate, principal))
                        && (hit.notation_beat - principal.notation_beat).abs() < EPSILON
                })
                .count();
            assert_eq!(
                attached,
                graces_per_principal,
                "{id} bar {} principal at {} has its grace(s) attached",
                bar + 1,
                principal.beat
            );
        }
    }

    assert_replay_scores_100(&exercise, true);
    assert_replay_scores_100(&exercise, false);
}

#[test]
fn flam_and_drag_preserve_offbeat_principals_and_grace_attachment() {
    assert_offbeat_exercise("pas20_flam", 1, 12);
    assert_offbeat_exercise("pas31_drag", 2, 24);
}

#[test]
fn on_beat_control_keeps_phase_zero_and_scores_100() {
    let exercise = parsed("f01_singles_quarters");
    let first = exercise.hits.first().expect("hits");
    assert!(!first.grace);
    assert!(first.notation_beat.rem_euclid(BAR) < EPSILON);
    for hit in &exercise.hits {
        assert!(
            (hit.notation_beat - hit.beat).abs() < EPSILON,
            "on-beat control keeps authored beat {} vs notation {}",
            hit.beat,
            hit.notation_beat
        );
    }
    assert_replay_scores_100(&exercise, true);
    assert_replay_scores_100(&exercise, false);
}
