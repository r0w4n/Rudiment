use std::path::PathBuf;

fn manifest() -> serde_json::Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments/manifest.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("manifest")).expect("valid manifest")
}

#[test]
fn every_pas_exercise_has_a_practice_note() {
    let manifest = manifest();
    for entry in manifest["exercises"].as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        if !id.starts_with("pas") {
            continue;
        }
        if id == "pas35_single_dragadiddle" {
            continue;
        }
        let cue = entry["practice_cue"].as_str().unwrap_or("");
        assert!(!cue.trim().is_empty(), "{id} missing practice note");
        assert!(cue.contains("BPM"), "{id} achieved tempo");
        assert!(
            cue.contains("timing only") || cue.contains("stars assess"),
            "{id} timing only"
        );
        assert!(cue.contains("Optional checklist"), "{id} checklist");
    }
}

#[test]
fn pas19_practice_note_mentions_three_left_join() {
    let manifest = manifest();
    let entry = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "pas19_single_paradiddle_diddle")
        .unwrap();
    let cue = entry["practice_cue"].as_str().unwrap();
    assert!(cue.contains("three consecutive lefts"));
}
