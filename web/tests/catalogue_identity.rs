//! Catalogue-wide musical identity checks (#858 E1 / issue #869).
//!
//! #858 reported five groups whose normalized note events are identical:
//! F02/F05, F04/F06, PAS01/PAS06, PAS17/PAS19 and PAS24/PAS25. Those
//! comparisons normalized note-on/off ticks, pitches, velocities and
//! durations, but omitted the MIDI lyric sticking markers. The tracked files
//! do carry R/L lyric events, so the five groups differ by sticking. This test
//! keeps a full-event fingerprint (including parsed sticking) over the whole
//! catalogue and pins the five sticking-only distinctions so a future edit
//! cannot silently turn them into true duplicates.

use rudiment_core::authoring_validation::QuarterPosition;
use rudiment_core::{Exercise, Hand, parse_midi};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// PAS04 deliberately keeps the same hand-pulse MIDI as F02: it is the
/// optional, unscored technique lesson plus a clearly named hand-pulse timing
/// study (#813/#837), not a claim to teach a distinct rebounded motion from
/// its scored timing asset. Its manifest metadata must keep that rationale
/// visible; any other full duplicate is rejected.
const DOCUMENTED_EQUIVALENT_GROUP: [&str; 2] =
    ["f02_singles_eighths", "pas04_multiple_bounce_roll"];

const STICKING_ONLY_IDENTITY_GROUPS: [(&str, &str); 5] = [
    ("f02_singles_eighths", "f05_doubles_eighths"),
    ("f04_singles_sixteenths", "f06_doubles_sixteenths"),
    ("pas01_single_stroke_roll", "pas06_double_stroke_open_roll"),
    ("pas17_double_paradiddle", "pas19_single_paradiddle_diddle"),
    ("pas24_flam_paradiddle", "pas25_single_flammed_mill"),
];

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}

struct CatalogueEntry {
    id: String,
    exercise: Exercise,
    technique_lesson: bool,
    has_unscored_drill: bool,
}

fn catalogue() -> Vec<CatalogueEntry> {
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("manifest.json")).expect("manifest"),
    )
    .expect("valid manifest");
    manifest["exercises"]
        .as_array()
        .expect("manifest exercises")
        .iter()
        .map(|entry| {
            let id = entry["id"]
                .as_str()
                .expect("stable exercise id")
                .to_string();
            let file = entry["asset_path"]
                .as_str()
                .expect("asset path")
                .rsplit('/')
                .next()
                .expect("file name");
            let bytes = std::fs::read(exercise_dir().join(file))
                .unwrap_or_else(|error| panic!("read {id} MIDI: {error}"));
            let exercise = parse_midi(&bytes, &id, None)
                .unwrap_or_else(|error| panic!("parse {id} MIDI: {error}"));
            let technique_lesson = entry["technique_lesson"].as_bool().unwrap_or(false);
            let has_unscored_drill = entry["unscored_drill"]
                .as_str()
                .is_some_and(|drill| !drill.trim().is_empty());
            CatalogueEntry {
                id,
                exercise,
                technique_lesson,
                has_unscored_drill,
            }
        })
        .collect()
}

fn hand_label(hand: Hand) -> &'static str {
    match hand {
        Hand::R => "R",
        Hand::L => "L",
        Hand::Unknown => "F-or-missing",
    }
}

/// Canonical sorted event list. When `include_sticking` is false only the
/// notes, timing, channel, velocity and duration are compared (the #858
/// note-event normalization); when true the parsed sticking marker is part of
/// identity too. Rational quarter positions normalize away PPQ differences.
fn canonical_events(exercise: &Exercise, include_sticking: bool) -> Vec<String> {
    let mut events: Vec<String> = exercise
        .hits
        .iter()
        .map(|hit| {
            let position = QuarterPosition::from_ticks(hit.tick, exercise.ticks_per_beat);
            let duration = hit
                .raw_duration_ticks
                .map(|ticks| {
                    QuarterPosition::from_ticks(ticks, exercise.ticks_per_beat).to_string()
                })
                .unwrap_or_else(|| "none".to_string());
            let sticking = if include_sticking {
                hand_label(hit.hand)
            } else {
                ""
            };
            format!(
                "{position}:note{}:channel{}:velocity{}:duration{}:sticking{}",
                hit.note, hit.channel, hit.velocity, duration, sticking
            )
        })
        .collect();
    events.sort();
    events
}

fn entry<'a>(entries: &'a [CatalogueEntry], id: &str) -> &'a CatalogueEntry {
    entries
        .iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("manifest entry {id} exists"))
}

#[test]
fn no_two_catalogue_entries_share_a_full_musical_fingerprint() {
    let entries = catalogue();
    let mut seen: BTreeMap<Vec<String>, Vec<String>> = BTreeMap::new();
    for entry in &entries {
        seen.entry(canonical_events(&entry.exercise, true))
            .or_default()
            .push(entry.id.clone());
    }
    for ids in seen.values().filter(|ids| ids.len() > 1) {
        let documented_equivalent = DOCUMENTED_EQUIVALENT_GROUP
            .iter()
            .all(|expected| ids.iter().any(|id| id == expected))
            && ids.len() == DOCUMENTED_EQUIVALENT_GROUP.len();
        assert!(
            documented_equivalent,
            "catalogue contains an undocumented exact full-event duplicate (including sticking): {ids:?}"
        );
        let pas04 = entry(&entries, "pas04_multiple_bounce_roll");
        assert!(
            pas04.technique_lesson && pas04.has_unscored_drill,
            "the documented F02/PAS04 equivalence must keep the unscored technique lesson rationale"
        );
    }
}

#[test]
fn five_note_event_identity_groups_are_distinguished_by_sticking() {
    let entries = catalogue();
    for (left_id, right_id) in STICKING_ONLY_IDENTITY_GROUPS {
        let left = entry(&entries, left_id);
        let right = entry(&entries, right_id);
        assert_eq!(
            canonical_events(&left.exercise, false),
            canonical_events(&right.exercise, false),
            "{left_id} and {right_id} should have the same note-event fingerprint"
        );
        assert_ne!(
            canonical_events(&left.exercise, true),
            canonical_events(&right.exercise, true),
            "{left_id} and {right_id} must differ by sticking, not be exact duplicates"
        );
        let left_hands: Vec<Hand> = left.exercise.hits.iter().map(|hit| hit.hand).collect();
        let right_hands: Vec<Hand> = right.exercise.hits.iter().map(|hit| hit.hand).collect();
        assert_ne!(
            left_hands, right_hands,
            "{left_id} and {right_id} sticking sequences must differ"
        );
        assert!(
            left_hands
                .iter()
                .chain(right_hands.iter())
                .all(|hand| *hand != Hand::Unknown),
            "{left_id} and {right_id} must carry explicit R/L sticking for every stroke"
        );
    }
}
