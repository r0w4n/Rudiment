//! Tempo and limb-load calibration checks (issue #715).
//!
//! Recomputes the committed per-ID table from the manifest and tracked MIDI,
//! checks boundary rates and grace intervals, checks supported tempo limits
//! and monotonic benchmarks, and proves PAS33 grace strokes survive parsing
//! and canonical scoring.

use rudiment_core::practice::{TEMPO_MAX_BPM, TEMPO_MIN_BPM, Tempo};
use rudiment_core::tempo_load::{
    TEMPO_LOAD_METHOD, TEMPO_LOAD_SCHEMA_VERSION, TempoLoadRow, TempoLoadTable, row,
};
use rudiment_core::{InputSource, ObservedHit, parse_midi, score_session};
use std::path::{Path, PathBuf};

const BENCHMARKS: [&str; 3] = ["foundation", "gig_ready", "stretch"];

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

fn entry(id: &str) -> serde_json::Value {
    manifest()["exercises"]
        .as_array()
        .expect("exercises")
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("manifest entry {id} exists"))
        .clone()
}

fn parsed(id: &str) -> rudiment_core::Exercise {
    let path = exercise_dir().join(format!("{id}.mid"));
    parse_midi(&std::fs::read(path).expect("MIDI asset"), id, None).expect("MIDI parses")
}

fn recompute_table() -> TempoLoadTable {
    let manifest = manifest();
    let mut rows = Vec::new();
    for entry in manifest["exercises"].as_array().expect("exercises") {
        let id = entry["id"].as_str().expect("id");
        let difficulty = entry["difficulty"].as_str().expect("difficulty");
        let exercise = parsed(id);
        for benchmark in BENCHMARKS {
            let bpm = entry["metadata"]["tempo_benchmarks"][benchmark]
                .as_u64()
                .expect("benchmark bpm") as u16;
            rows.push(row(&exercise, id, difficulty, benchmark, bpm));
        }
    }
    TempoLoadTable {
        schema_version: TEMPO_LOAD_SCHEMA_VERSION,
        method: TEMPO_LOAD_METHOD.to_string(),
        rows,
    }
}

fn table_json(table: &TempoLoadTable) -> String {
    format!(
        "{}\n",
        serde_json::to_string_pretty(table).expect("table serialises")
    )
}

fn table_markdown(table: &TempoLoadTable) -> String {
    let mut out = String::new();
    out.push_str("# Tempo and limb-load calibration table\n\n");
    out.push_str(
        "Generated from the tracked manifest and MIDI by\n\
         `UPDATE_TEMPO_LIMB_LOAD=1 cargo test -p rudiment-web --locked --test tempo_limb_load`.\n\
         Do not edit the table by hand; edit the manifest, MIDI or generator and rerun.\n\n",
    );
    out.push_str("## Method\n\n");
    out.push_str(table.method.as_str());
    out.push_str("\n\n");
    out.push_str("## Per-ID table\n\n");
    out.push_str("| ID | Difficulty | Benchmark | Starting BPM | Target BPM | All sustained/s | All burst/s | RH sustained/s | RH burst/s | LH sustained/s | LH burst/s | Foot sustained/s | Foot burst/s | Hands sustained/s | Hands burst/s | Feet sustained/s | Feet burst/s | Shortest grace ms |\n");
    out.push_str("| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for row in &table.rows {
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {:.6} | {} |\n",
            row.id,
            row.difficulty,
            row.benchmark,
            row.starting_bpm,
            row.bpm,
            row.sustained_per_s.aggregate,
            row.burst_per_s.aggregate,
            row.sustained_per_s.rh,
            row.burst_per_s.rh,
            row.sustained_per_s.lh,
            row.burst_per_s.lh,
            row.sustained_per_s.foot,
            row.burst_per_s.foot,
            row.sustained_per_s.hands,
            row.burst_per_s.hands,
            row.sustained_per_s.feet,
            row.burst_per_s.feet,
            row.shortest_grace_interval_ms
                .map(|value| format!("{value:.6}"))
                .unwrap_or_else(|| "—".into()),
        ));
    }
    out.push_str(
        "\n## Beginner roll entry targets and retained exceptions\n\n\
         Before: PAS01 and PAS06 had no explicit beginner roll entry target and carried 60/80/100 BPM benchmarks; at stretch 100 BPM their eight attacks per beat ask for 13.333333 aggregate strokes/s, double F04's 6.666667 strokes/s at 100 BPM.\n\n\
         After: both keep the 60/80/100 BPM benchmarks (foundation must equal the authored 60 BPM MIDI tempo) and add an explicit beginner entry target of 60 BPM (8 aggregate strokes/s), slower preparatory use of F04/F06 at 60-100 BPM (4-6.666667 strokes/s), and a 45 BPM (6 strokes/s) fallback if 60 BPM is uneven. Reason code: `retained-benchmark-slower-roll-preparation`.\n\n\
         ## Grade, tempo and prerequisite review\n\n\
         - W09 vs F06: retain F06 Intermediate at 60/100/130 BPM for double-stroke technique at faster stretch; retain W09 Beginner at 60/80/100 BPM for the slower hand-pattern transition after F06. Reason code: `retained-w09-f06-technique-vs-transition`.\n\
         - F17 vs G04: retain F17 Intermediate at 60/100/130 BPM for the earlier Foundations tom-fill role; retain G04 Beginner at 60/80/100 BPM for the ghost-note and fill-resolution focus in Groove. Reason code: `retained-f17-g04-role-and-tempo`.\n\
         - F15 to G05 shuffle: retain both Beginner at 60/80/100 BPM; record the missing dedicated triplet-hat preparation between F15's straight eighths and G05's two-thirds-of-a-beat offbeat, with F03 Singles - triplets named as the bridge. Reason code: `retained-g05-shuffle-prep-gap`.\n\n\
         ## Limits\n\n\
         Supported transport tempo is 30-250 BPM. Shortest grace intervals are musical score targets, not a claim that electronic triggers or a fixed polling interval can resolve a fixed millisecond gap.\n",
    );
    out
}

fn find_row<'a>(table: &'a TempoLoadTable, id: &str, benchmark: &str) -> &'a TempoLoadRow {
    table
        .rows
        .iter()
        .find(|row| row.id == id && row.benchmark == benchmark)
        .unwrap_or_else(|| panic!("row {id}/{benchmark} exists"))
}

#[test]
fn committed_tempo_limb_load_table_is_reproducible_from_the_catalogue() {
    let table = recompute_table();
    assert_eq!(
        table.rows.len(),
        manifest()["exercises"].as_array().unwrap().len() * 3
    );
    let json_path = project_dir().join("../docs/tempo-limb-load.json");
    let md_path = project_dir().join("../docs/tempo-limb-load.md");
    let expected_json = table_json(&table);
    let expected_md = table_markdown(&table);
    if std::env::var_os("UPDATE_TEMPO_LIMB_LOAD").is_some() {
        std::fs::write(&json_path, &expected_json).expect("write JSON table");
        std::fs::write(&md_path, &expected_md).expect("write markdown table");
        return;
    }
    let actual_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).expect("committed JSON table"))
            .expect("valid JSON table");
    let expected_value: serde_json::Value =
        serde_json::from_str(&expected_json).expect("valid expected JSON");
    assert_eq!(
        actual_json, expected_value,
        "tempo/limb-load JSON table is fresh"
    );
    assert_eq!(
        std::fs::read_to_string(&md_path).expect("committed markdown table"),
        expected_md,
        "tempo/limb-load markdown table is fresh"
    );
}

#[test]
fn roll_entry_and_grace_boundaries_match_the_score() {
    let table = recompute_table();

    for id in ["pas01_single_stroke_roll", "pas06_double_stroke_open_roll"] {
        let at_100 = find_row(&table, id, "stretch");
        assert_eq!(at_100.bpm, 100);
        assert!(
            (at_100.sustained_per_s.aggregate - 13.333333).abs() < 1e-5,
            "{id} PAS boundary: 8 attacks x 100/60 = 13.33 aggregate/s"
        );
        assert_eq!(at_100.sustained_per_s.foot, 0.0);
        let at_60 = find_row(&table, id, "foundation");
        assert_eq!(at_60.bpm, 60);
        assert!((at_60.sustained_per_s.aggregate - 8.0).abs() < 1e-6);
        let entry = entry(id);
        let cue = entry["practice_cue"].as_str().expect("roll cue");
        for phrase in [
            "Beginner roll entry target",
            "60 BPM",
            "F04",
            "F06",
            "45 BPM",
        ] {
            assert!(cue.contains(phrase), "{id} cue missing {phrase:?}");
        }
    }

    let pas33_at_160 = find_row(&table, "pas33_double_drag_tap", "stretch");
    assert_eq!(pas33_at_160.bpm, 160);
    assert_eq!(pas33_at_160.shortest_grace_interval_ms, Some(18.75));
    assert_eq!(
        find_row(&table, "f04_singles_sixteenths", "stretch")
            .sustained_per_s
            .aggregate,
        6.666667
    );
    assert_eq!(
        find_row(&table, "f06_doubles_sixteenths", "stretch")
            .sustained_per_s
            .aggregate,
        8.666667
    );
    let g05_funk_at_120 = find_row(&table, "g05_sixteenth_funk_groove", "stretch");
    assert_eq!(g05_funk_at_120.bpm, 120);
    assert_eq!(g05_funk_at_120.sustained_per_s.rh, 8.0);

    // PAS33 grace strokes are parsed as grace events and reported separately;
    // the principal pulse keeps full timing credit.
    let exercise = parsed("pas33_double_drag_tap");
    let grace_count = exercise.hits.iter().filter(|hit| hit.grace).count();
    assert_eq!(grace_count, 32, "PAS33 has 16 two-stroke grace clusters");
    let ms_per_beat = 60_000.0 / 160.0;
    let observed: Vec<ObservedHit> = exercise
        .hits
        .iter()
        .map(|hit| ObservedHit {
            timestamp_ms: hit.beat * ms_per_beat,
            instrument: hit.instrument,
            articulation: hit.articulation,
            velocity: hit.velocity,
            source: InputSource::Demo,
            raw_note: Some(hit.note),
            raw_channel: Some(hit.channel),
        })
        .collect();
    let scored = score_session(&exercise.hits, &observed, 160.0, 0.0, 0.0);
    let principals = exercise.hits.iter().filter(|hit| !hit.grace).count();
    assert_eq!(scored.expected, principals);
    assert_eq!(scored.matched, principals);
    assert_eq!(scored.missed, 0);
    assert_eq!(scored.extras, 0);
    assert_eq!(scored.score, Some(100.0));
    assert_eq!(scored.ornament_expected, grace_count);
    assert_eq!(scored.ornament_detected, grace_count);
}

#[test]
fn w02_and_w08_boundaries_collapse_simultaneous_hits_for_onset_rate() {
    let table = recompute_table();
    for (id, expected_benchmarks) in [
        (
            "w02_hand_count_pyramid",
            [("foundation", 60), ("gig_ready", 100), ("stretch", 130)],
        ),
        (
            "w08_advanced_coordination_pyramid",
            [("foundation", 60), ("gig_ready", 120), ("stretch", 160)],
        ),
    ] {
        let exercise = parsed(id);
        let duration_beats = exercise.end_tick as f64 / f64::from(exercise.ticks_per_beat);
        let unique_ticks = exercise
            .hits
            .iter()
            .map(|hit| hit.tick)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        for (benchmark, bpm) in expected_benchmarks {
            let row = find_row(&table, id, benchmark);
            assert_eq!(row.bpm, bpm);
            assert_eq!(row.starting_bpm, 60);
            let expected_rate = unique_ticks as f64 / (duration_beats * 60.0 / f64::from(bpm));
            assert!(
                (row.sustained_per_s.aggregate - expected_rate).abs() < 1e-5,
                "{id}/{benchmark} aggregate onset rate collapses simultaneous hits"
            );
            assert!(row.burst_per_s.aggregate >= row.sustained_per_s.aggregate);
            assert!(row.sustained_per_s.aggregate >= row.sustained_per_s.rh);
            assert!(row.sustained_per_s.aggregate >= row.sustained_per_s.lh);
            assert!(row.sustained_per_s.aggregate >= row.sustained_per_s.foot);
        }
    }
    assert_eq!(
        find_row(&table, "w02_hand_count_pyramid", "foundation")
            .sustained_per_s
            .aggregate,
        4.0
    );
    let w08_foundation = find_row(&table, "w08_advanced_coordination_pyramid", "foundation");
    assert!(
        w08_foundation.sustained_per_s.foot > 0.0,
        "W08 has foot targets"
    );
    assert!(w08_foundation.sustained_per_s.rh > 0.0);
    assert!(w08_foundation.sustained_per_s.lh > 0.0);
}

#[test]
fn benchmarks_are_monotonic_within_supported_tempos_and_review_notes_are_documented() {
    let table = recompute_table();
    for row in &table.rows {
        assert!(
            (TEMPO_MIN_BPM..=TEMPO_MAX_BPM).contains(&f64::from(row.bpm)),
            "{} {} BPM outside supported range",
            row.id,
            row.bpm
        );
        assert!(Tempo::new(f64::from(row.bpm)).is_some());
        assert!(row.starting_bpm <= row.bpm);
    }
    let manifest = manifest();
    for entry in manifest["exercises"].as_array().expect("exercises") {
        let id = entry["id"].as_str().expect("id");
        let benchmarks = &entry["metadata"]["tempo_benchmarks"];
        let foundation = benchmarks["foundation"].as_u64().expect("foundation") as u16;
        let gig_ready = benchmarks["gig_ready"].as_u64().expect("gig_ready") as u16;
        let stretch = benchmarks["stretch"].as_u64().expect("stretch") as u16;
        assert_eq!(
            foundation,
            entry["starting_bpm"].as_u64().expect("start") as u16
        );
        assert!(
            foundation < gig_ready && gig_ready < stretch,
            "{id} benchmarks ordered"
        );
        assert_eq!(find_row(&table, id, "foundation").bpm, foundation);
        assert_eq!(find_row(&table, id, "gig_ready").bpm, gig_ready);
        assert_eq!(find_row(&table, id, "stretch").bpm, stretch);
    }

    let docs = std::fs::read_to_string(project_dir().join("../docs/tempo-limb-load.md"))
        .expect("generated doc");
    for phrase in [
        "retained-benchmark-slower-roll-preparation",
        "retained-w09-f06-technique-vs-transition",
        "retained-f17-g04-role-and-tempo",
        "retained-g05-shuffle-prep-gap",
        "not a claim that electronic triggers or a fixed polling interval can resolve a fixed millisecond gap",
    ] {
        assert!(docs.contains(phrase), "tempo doc missing {phrase:?}");
    }
    let paths = std::fs::read_to_string(project_dir().join("../docs/learning-paths.md"))
        .expect("learning paths doc");
    for phrase in [
        "W09 vs F06",
        "F17 vs G04",
        "F15 to G05 shuffle",
        "no dedicated triplet closed-hat preparatory exercise",
        "Beginner roll entry",
    ] {
        assert!(
            paths.contains(phrase),
            "learning-paths doc missing {phrase:?}"
        );
    }
    let g05_cue = entry("g05_shuffle_groove_jazz")["practice_cue"]
        .as_str()
        .expect("G05 shuffle cue")
        .to_string();
    assert!(g05_cue.contains("F03 Singles - triplets"));
}
