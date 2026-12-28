//! Catalogue coordination, boundary and wording checks for slice #714.
//!
//! Covers W02's intentional long-run boundaries and release tail, the separate
//! GM 36 / GM 44 targets and visible setup guidance for W08 and W12, and the
//! corrected G04/G05/F08-F10 wording.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile};
use rudiment_core::{
    Articulation, Exercise, Hand, InputSource, Instrument, ObservedHit, parse_midi, score_session,
};
use std::path::{Path, PathBuf};

const W02: &str = "w02_hand_count_pyramid";
const W08: &str = "w08_advanced_coordination_pyramid";
const W12: &str = "w12_advanced_warmup";
const KICK: u8 = 36;
const PEDAL_HAT: u8 = 44;

fn project_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn exercise_dir() -> PathBuf {
    project_dir().join("public/exercises/rudiments")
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
        &std::fs::read_to_string(exercise_dir().join("authoring-profiles.json"))
            .expect("authoring profiles"),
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
    let data = std::fs::read(exercise_dir().join(format!("{id}.mid"))).expect("MIDI asset");
    parse_midi(&data, id, None).expect("MIDI parses")
}

#[test]
fn w02_documents_and_preserves_its_barline_run_and_release_tail() {
    let exercise = parsed(W02);
    let mut ticks_and_hands: Vec<(u64, Hand)> = exercise
        .hits
        .iter()
        .map(|hit| (hit.tick, hit.hand))
        .collect();
    ticks_and_hands.sort_by_key(|(tick, _)| *tick);
    assert_eq!(ticks_and_hands.len(), 288, "18 bars of sixteenths");

    // Sixteen consecutive left strokes start on 2& of bar 9 and continue
    // through the second sixteenth of beat 2 in bar 10.
    let bar_starts: Vec<u64> = (0..18).map(|bar| bar * 4 * 480).collect();
    let left_start = bar_starts[8] + 720;
    let left_end = bar_starts[9] + 600;
    let left_run: Vec<u64> = ticks_and_hands
        .iter()
        .filter(|(tick, hand)| *hand == Hand::L && *tick >= left_start && *tick <= left_end)
        .map(|(tick, _)| *tick)
        .collect();
    assert_eq!(left_run.len(), 16, "16 left strokes cross bars 9-10");
    assert_eq!(
        left_run,
        (0..16)
            .map(|step| left_start + step * 120)
            .collect::<Vec<_>>()
    );

    // Bar 9 opens with six rights, then the left run enters; bar 10 finishes
    // the left run, then rights take over on 2&.
    let bar9: Vec<Hand> = ticks_and_hands
        .iter()
        .filter(|(tick, _)| *tick >= bar_starts[8] && *tick < bar_starts[9])
        .map(|(_, hand)| *hand)
        .collect();
    assert_eq!(
        bar9.iter().filter(|hand| **hand == Hand::R).count(),
        6,
        "bar 9 opens with six right strokes"
    );
    let bar10: Vec<Hand> = ticks_and_hands
        .iter()
        .filter(|(tick, _)| *tick >= bar_starts[9] && *tick < bar_starts[10])
        .map(|(_, hand)| *hand)
        .collect();
    assert_eq!(
        bar10[..6],
        [Hand::L; 6],
        "bar 10 starts with the final six left strokes"
    );
    assert_eq!(
        hit_hand(&exercise, bar_starts[9] + 720),
        Hand::R,
        "right hand takes over on 2& of bar 10"
    );

    // Bar 18 closes with nine consecutive right strokes from beat 2 through
    // beat 4, followed by the written L-R-L release tail.
    let final_right_start = bar_starts[17] + 480;
    let final_right_end = bar_starts[17] + 1440;
    let final_rights: Vec<u64> = ticks_and_hands
        .iter()
        .filter(|(tick, hand)| {
            *hand == Hand::R && *tick >= final_right_start && *tick <= final_right_end
        })
        .map(|(tick, _)| *tick)
        .collect();
    assert_eq!(final_rights.len(), 9, "nine consecutive right strokes");
    assert_eq!(
        final_rights,
        (0..9)
            .map(|step| final_right_start + step * 120)
            .collect::<Vec<_>>()
    );
    let tail: Vec<(u64, Hand)> = ticks_and_hands
        .iter()
        .copied()
        .filter(|(tick, _)| *tick > final_right_end)
        .collect();
    assert_eq!(
        tail,
        vec![
            (bar_starts[17] + 1560, Hand::L),
            (bar_starts[17] + 1680, Hand::R),
            (bar_starts[17] + 1800, Hand::L),
        ],
        "release tail is L-R-L"
    );

    let w02 = manifest_entry(W02);
    let cue = w02["practice_cue"]
        .as_str()
        .expect("W02 practice cue is visible");
    assert!(cue.contains("16 consecutive"));
    assert!(cue.contains("bar 10"));
    assert!(cue.contains("nine consecutive"));
    assert!(cue.contains("L-R-L"));
}

fn hit_hand(exercise: &Exercise, tick: u64) -> Hand {
    exercise
        .hits
        .iter()
        .find(|hit| hit.tick == tick)
        .unwrap_or_else(|| panic!("hit at tick {tick}"))
        .hand
}

fn assert_separate_kick_and_pedal_targets(id: &str, bars: std::ops::RangeInclusive<u32>) {
    let exercise = parsed(id);
    for bar in bars {
        let bar_start = u64::from(bar - 1) * 4 * 480;
        let bar_hits: Vec<_> = exercise
            .hits
            .iter()
            .filter(|hit| hit.tick >= bar_start && hit.tick < bar_start + 4 * 480)
            .collect();
        let kick_targets: Vec<_> = bar_hits
            .iter()
            .filter(|hit| hit.note == KICK)
            .map(|hit| hit.tick - bar_start)
            .collect();
        assert_eq!(
            kick_targets,
            vec![0, 480, 960, 1440],
            "{id} bar {bar} GM 36 bass drum targets on beats 1-4"
        );
        for hit in bar_hits.iter().filter(|hit| hit.note == KICK) {
            assert_eq!(hit.instrument, Instrument::Kick);
            assert_eq!(hit.articulation, Articulation::Center);
            assert_eq!(hit.hand, Hand::Unknown, "{id} F kick is not a hand");
        }

        let pedal_targets: Vec<_> = bar_hits
            .iter()
            .filter(|hit| hit.note == PEDAL_HAT)
            .map(|hit| hit.tick - bar_start)
            .collect();
        assert_eq!(
            pedal_targets,
            vec![480, 1440],
            "{id} bar {bar} GM 44 hi-hat pedal targets on beats 2 and 4"
        );
        for hit in bar_hits.iter().filter(|hit| hit.note == PEDAL_HAT) {
            assert_eq!(hit.instrument, Instrument::ClosedHat);
            assert_eq!(hit.articulation, Articulation::Pedal);
            assert_eq!(hit.hand, Hand::Unknown, "{id} F pedal is not a hand");
        }
    }
}

#[test]
fn w08_and_w12_keep_bass_drum_and_pedal_hat_as_separate_targets() {
    let w08 = manifest_entry(W08);
    let cue = w08["practice_cue"]
        .as_str()
        .expect("W08 practice cue is visible");
    for phrase in [
        "conventional setup",
        "GM 36 is the bass drum",
        "GM 44 is the hi-hat pedal",
        "separate targets",
        "Mirrored setups are welcome",
        "never identifies which foot",
        "does not measure which foot",
    ] {
        assert!(cue.contains(phrase), "W08 cue missing {phrase:?}");
    }
    assert_separate_kick_and_pedal_targets(W08, 1..=18);

    let w12 = manifest_entry(W12);
    let cue = w12["practice_cue"]
        .as_str()
        .expect("W12 practice cue is visible");
    for phrase in [
        "conventional setup",
        "GM 36 (bass drum)",
        "GM 44 (hi-hat pedal)",
        "separate simultaneous targets",
        "Mirrored setups are welcome",
        "never identifies which foot",
        "does not measure which foot",
    ] {
        assert!(cue.contains(phrase), "W12 cue missing {phrase:?}");
    }
    assert_separate_kick_and_pedal_targets(W12, 17..=20);
}

fn observed(
    beat: f64,
    instrument: Instrument,
    articulation: Articulation,
    note: u8,
) -> ObservedHit {
    ObservedHit {
        timestamp_ms: beat * 1_000.0,
        instrument,
        articulation,
        velocity: 100,
        source: InputSource::Demo,
        raw_note: Some(note),
        raw_channel: Some(9),
    }
}

fn assert_matching_targets_survive(id: &str, bar: u32) {
    let exercise = parsed(id);
    let bar_start = f64::from(bar - 1) * 4.0;
    let beat2 = bar_start + 1.0;
    let kick_expected = exercise
        .hits
        .iter()
        .find(|hit| hit.note == KICK && (hit.beat - beat2).abs() < 0.001)
        .unwrap_or_else(|| panic!("{id} bar {bar} beat 2 GM 36 target"))
        .clone();
    let pedal_expected = exercise
        .hits
        .iter()
        .find(|hit| hit.note == PEDAL_HAT && (hit.beat - beat2).abs() < 0.001)
        .unwrap_or_else(|| panic!("{id} bar {bar} beat 2 GM 44 target"))
        .clone();

    let kick_obs = observed(beat2, Instrument::Kick, Articulation::Center, KICK);
    let pedal_obs = observed(beat2, Instrument::PedalHat, Articulation::Pedal, PEDAL_HAT);

    let matched_kick = score_session(
        std::slice::from_ref(&kick_expected),
        std::slice::from_ref(&kick_obs),
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(
        matched_kick.matched, 1,
        "{id} bass drum target matches kick"
    );
    assert_eq!(matched_kick.wrong_instrument, 0);
    let matched_pedal = score_session(
        std::slice::from_ref(&pedal_expected),
        std::slice::from_ref(&pedal_obs),
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(
        matched_pedal.matched, 1,
        "{id} pedal target matches pedal hi-hat"
    );
    assert_eq!(matched_pedal.wrong_instrument, 0);

    let kick_as_pedal = score_session(
        std::slice::from_ref(&pedal_expected),
        &[kick_obs],
        60.0,
        0.0,
        0.0,
    );
    assert_eq!(kick_as_pedal.matched, 0);
    assert_eq!(kick_as_pedal.wrong_instrument, 1);
    let pedal_as_kick = score_session(&[kick_expected], &[pedal_obs], 60.0, 0.0, 0.0);
    assert_eq!(pedal_as_kick.matched, 0);
    assert_eq!(pedal_as_kick.wrong_instrument, 1);
}

#[test]
fn both_w08_and_w12_targets_survive_matching_without_cross_matching() {
    assert_matching_targets_survive(W08, 1);
    assert_matching_targets_survive(W08, 18);
    assert_matching_targets_survive(W12, 17);
    assert_matching_targets_survive(W12, 20);
}

#[test]
fn g04_g05_and_foundation_wording_matches_the_midi() {
    let g04_1 = manifest_entry("g04_fill_transition_1bar");
    let g04_1_desc = g04_1["description"].as_str().expect("description");
    assert!(g04_1_desc.contains("bars 4 and 8"));
    let g04_1_cue = g04_1["practice_cue"].as_str().expect("G04 1-bar cue");
    assert!(g04_1_cue.contains("single pass"));
    assert!(g04_1_cue.contains("looping"));
    assert!(g04_1_cue.contains("bar-8"));
    assert!(g04_1_cue.contains("bar 1"));

    let g04_2 = manifest_entry("g04_transition_two_bar_phrase");
    let g04_2_cue = g04_2["practice_cue"].as_str().expect("G04 2-bar cue");
    assert!(g04_2_cue.contains("single pass"));
    assert!(g04_2_cue.contains("looping"));
    assert!(g04_2_cue.contains("bar-7 pickup"));
    assert!(g04_2_cue.contains("bar-8 fill"));
    assert!(g04_2_cue.contains("bar-1 groove"));

    let g05 = manifest_entry("g05_shuffle_groove_jazz");
    let desc = g05["description"].as_str().expect("G05 description");
    assert!(desc.contains("long-short triplet shuffle"));
    assert!(desc.contains("two-thirds of the beat"));
    assert!(desc.contains("not a dotted-eighth spacing"));
    assert!(desc.contains("introductory shuffle subdivision"));
    let style_tags = g05["metadata"]["style_tags"]
        .as_array()
        .expect("style tags");
    assert!(style_tags.iter().any(|tag| tag == "jazz"));
    let g05_profile = profile("g05_shuffle_groove_jazz");
    assert!(g05_profile.learning_objective.contains("two-thirds"));
    let profiles_text =
        std::fs::read_to_string(exercise_dir().join("authoring-profiles.json")).expect("profiles");
    for stale in [
        "Swung dotted-eighth closed hat",
        "Four dotted-eighth closed-hat pairs",
        "(a dotted-eighth shuffle pair)",
    ] {
        assert!(
            !profiles_text.contains(stale),
            "stale G05 profile wording: {stale:?}"
        );
    }
    let manifest_text =
        std::fs::read_to_string(exercise_dir().join("manifest.json")).expect("manifest");
    assert!(!manifest_text.contains("swung dotted-eighth closed hats"));

    for (id, grid) in [
        ("f08_singles_kick_eighths", "eighth notes"),
        ("f09_singles_kick_triplets", "triplets"),
        ("f10_singles_kick_sixteenths", "sixteenth notes"),
    ] {
        let entry = manifest_entry(id);
        let desc = entry["description"].as_str().expect("description");
        assert!(
            desc.contains("kick on quarter-note attacks"),
            "{id} description names quarter-note kick"
        );
        assert!(
            desc.contains(grid),
            "{id} description names hand subdivision"
        );
    }
    let foundation = std::fs::read_to_string(project_dir().join("../docs/pathways-foundation.md"))
        .or_else(|_| std::fs::read_to_string(project_dir().join("docs/pathways-foundation.md")))
        .expect("pathways foundation doc");
    assert!(foundation.contains("kick on quarter-note attacks under alternately subdividing"));
    assert!(!foundation.contains("kick on eighths under alternating hands"));
    assert!(!foundation.contains("kick on triplets under alternating hands"));
    assert!(!foundation.contains("kick on sixteenths under alternating hands"));
    let learning_paths = std::fs::read_to_string(project_dir().join("../docs/learning-paths.md"))
        .or_else(|_| std::fs::read_to_string(project_dir().join("docs/learning-paths.md")))
        .expect("learning paths doc");
    assert!(!learning_paths.contains("dotted-eighth triplet hats"));
    assert!(learning_paths.contains("two-thirds of each beat"));
}
