//! Z01 stage mapping and gap register checks (issue #716).
//!
//! The checked-in JSON mapping is the editorial source of truth. This test
//! validates it against the manifest/profiles, rejects missing, duplicate,
//! stale and invalid entries, proves warm-ups/repeats/tags cannot fill new
//! outcomes, and regenerates the readable matrix with:
//! `UPDATE_STAGE_MAP=1 cargo test -p rudiment-web --locked --test stage_map`.

use rudiment_core::metadata::SkillTag;
use rudiment_core::parse_midi;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const STAGE_KEYS: [&str; 6] = [
    "g01-to-g02-phrase-expansion",
    "l03-nested-cycles",
    "s04-matched-reference",
    "w09-hand-changes-despite-phrase-length-1",
    "g04-recovery",
    "advanced-ensemble-gap",
];

fn project_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}
fn exercise_dir() -> PathBuf {
    project_dir().join("public/exercises/rudiments")
}
fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("JSON readable"))
        .expect("valid JSON")
}
fn manifest() -> Value {
    read_json(&exercise_dir().join("manifest.json"))
}
fn profiles() -> Value {
    read_json(&exercise_dir().join("authoring-profiles.json"))
}
fn stage_map() -> Value {
    read_json(&exercise_dir().join("stage-map.json"))
}

fn entry<'a>(manifest: &'a Value, id: &str) -> &'a Value {
    manifest["exercises"]
        .as_array()
        .expect("exercises")
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("manifest entry {id} exists"))
}

fn profile<'a>(profiles: &'a Value, id: &str) -> Option<&'a Value> {
    profiles["profiles"]
        .as_array()
        .expect("profiles")
        .iter()
        .find(|profile| profile["exercise_id"] == id)
}

fn validate_stage_map(map: &Value, manifest: &Value, profiles: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    if map["schema_version"] != 1 {
        errors.push("schema_version must be 1".into());
    }
    let objects = manifest["exercises"].as_array().expect("exercises");
    let manifest_ids: BTreeSet<&str> = objects
        .iter()
        .map(|entry| entry["id"].as_str().expect("id"))
        .collect();
    let profiles_by_id: BTreeMap<&str, &Value> = profiles["profiles"]
        .as_array()
        .expect("profiles")
        .iter()
        .map(|profile| (profile["exercise_id"].as_str().expect("id"), profile))
        .collect();

    // Stage definitions: exactly 0..=10, unique keys and non-empty outcomes.
    let stages = map["stages"].as_array().expect("stages array");
    let expected_stages: Vec<u64> = (0..=10).collect();
    let actual_stages: Vec<u64> = stages
        .iter()
        .map(|stage| stage["stage"].as_u64().expect("stage number"))
        .collect();
    if actual_stages != expected_stages {
        errors.push(format!(
            "stages must be exactly 0..=10, found {actual_stages:?}"
        ));
    }
    let mut stage_keys = BTreeSet::new();
    let mut all_focus_tags = BTreeSet::new();
    let mut outcome_keys_by_stage: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
    for stage in stages {
        let number = stage["stage"].as_u64().expect("stage number");
        let key = stage["key"].as_str().unwrap_or("");
        if key.is_empty() || !stage_keys.insert(key.to_string()) {
            errors.push(format!("stage {number} has missing or duplicate key"));
        }
        let mut outcomes = BTreeSet::new();
        for outcome in stage["observable_outcomes"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let outcome_key = outcome["key"].as_str().unwrap_or("");
            let statement = outcome["statement"].as_str().unwrap_or("");
            if outcome_key.is_empty()
                || statement.is_empty()
                || !outcomes.insert(outcome_key.to_string())
            {
                errors.push(format!("stage {number} has invalid/duplicate outcome"));
            }
        }
        if outcomes.is_empty() {
            errors.push(format!("stage {number} has no observable outcome"));
        }
        outcome_keys_by_stage.insert(number, outcomes);
        let tags = stage["focus_skill_tags"].as_array().expect("focus tags");
        if tags.is_empty() {
            errors.push(format!("stage {number} has no focus skill tags"));
        }
        for tag in tags {
            all_focus_tags.insert(tag.as_str().unwrap_or("").to_string());
        }
        let evidence = stage["evidence"].as_array().expect("evidence");
        if evidence.is_empty() || evidence.iter().any(|e| e.as_str().unwrap_or("").is_empty()) {
            errors.push(format!("stage {number} needs non-empty evidence"));
        }
        let unseen = stage["unseen_evidence"].as_bool().unwrap_or(false);
        let missing = stage["missing_outcomes"]
            .as_array()
            .expect("missing outcomes");
        if unseen && missing.is_empty() {
            errors.push(format!(
                "stage {number} flags unseen evidence without a gap"
            ));
        }
        if missing.iter().any(|m| m.as_str().unwrap_or("").is_empty()) {
            errors.push(format!("stage {number} has an empty missing outcome"));
        }
        let budget = stage["minimum_budget"].as_object().expect("budget object");
        for field in [
            "first_teaching",
            "consolidation_application",
            "primary_ids",
            "families",
        ] {
            if budget.get(field).and_then(Value::as_u64).is_none() {
                errors.push(format!("stage {number} missing budget {field}"));
            }
        }
        for list_name in ["first_teaching_ids", "consolidation_application_ids"] {
            let ids = stage[list_name].as_array().expect("stage id list");
            let mut seen = BTreeSet::new();
            for id in ids {
                let id = id.as_str().unwrap_or("");
                if !seen.insert(id) {
                    errors.push(format!("stage {number} duplicates {list_name} entry {id}"));
                }
            }
        }
    }
    for skill in SkillTag::ALL {
        if !all_focus_tags.contains(skill.as_str()) {
            errors.push(format!(
                "stage map does not cover skill tag {}",
                skill.as_str()
            ));
        }
    }

    // Assignments: every canonical ID exactly once; missing, duplicate or stale
    // entries fail; primary assignments need a real stage outcome and cannot be
    // warm-ups or held-out assessments.
    let assignments = map["assignments"].as_array().expect("assignments");
    let mut assigned_ids = BTreeSet::new();
    let mut primary_by_id: BTreeMap<&str, (u64, &str)> = BTreeMap::new();
    let mut primary_counts: BTreeMap<(u64, &str), Vec<&str>> = BTreeMap::new();
    for assignment in assignments {
        let id = assignment["id"].as_str().unwrap_or("");
        if !manifest_ids.contains(id) {
            errors.push(format!("stale assignment id {id}"));
            continue;
        }
        if !assigned_ids.insert(id.to_string()) {
            errors.push(format!("duplicate assignment id {id}"));
            continue;
        }
        let disposition = assignment["disposition"].as_str().unwrap_or("");
        let reason = assignment["reason"].as_str().unwrap_or("");
        if reason.is_empty() {
            errors.push(format!("{id} assignment has no reason"));
        }
        if assignment["family"].as_str().unwrap_or("").is_empty() {
            errors.push(format!("{id} assignment has no family"));
        }
        match disposition {
            "primary" => {
                let Some(stage) = assignment["stage"].as_u64() else {
                    errors.push(format!("{id} primary assignment has no stage"));
                    continue;
                };
                let role = assignment["role"].as_str().unwrap_or("");
                if role != "first_teaching" && role != "consolidation_application" {
                    errors.push(format!("{id} primary assignment has invalid role {role}"));
                }
                let outcome_key = assignment["outcome_key"].as_str().unwrap_or("");
                if !outcome_keys_by_stage
                    .get(&stage)
                    .is_some_and(|keys| keys.contains(outcome_key))
                {
                    errors.push(format!(
                        "{id} primary assignment has no matching stage outcome"
                    ));
                }
                let ex = entry(manifest, id);
                if ex["exercise_type"] == "Warm-up" {
                    errors.push(format!("warm-up {id} cannot fill a primary stage outcome"));
                }
                if profiles_by_id
                    .get(id)
                    .is_some_and(|profile| profile["role"] == "assessment")
                {
                    errors.push(format!(
                        "held-out assessment {id} cannot be primary coverage"
                    ));
                }
                primary_by_id.insert(id, (stage, role));
                primary_counts.entry((stage, role)).or_default().push(id);
            }
            "optional_extension" | "held_out_probe" | "exclusion" => {}
            other => errors.push(format!("{id} has invalid disposition {other}")),
        }
    }
    for id in &manifest_ids {
        if !assigned_ids.contains(*id) {
            errors.push(format!("missing assignment for {id}"));
        }
    }
    for stage in stages {
        let number = stage["stage"].as_u64().expect("stage number");
        for (role, list_name) in [
            ("first_teaching", "first_teaching_ids"),
            ("consolidation_application", "consolidation_application_ids"),
        ] {
            let expected: BTreeSet<&str> = primary_counts
                .get(&(number, role))
                .into_iter()
                .flatten()
                .copied()
                .collect();
            let listed: BTreeSet<&str> = stage[list_name]
                .as_array()
                .expect("list")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            if expected != listed {
                errors.push(format!(
                    "stage {number} {list_name} does not match primary assignments"
                ));
            }
        }
    }

    // Revisits are separate from primary coverage.
    let mut occurrence_keys = BTreeSet::new();
    for revisit in map["revisits"].as_array().expect("revisits") {
        let id = revisit["id"].as_str().unwrap_or("");
        if !manifest_ids.contains(id) {
            errors.push(format!("revisit references unknown id {id}"));
            continue;
        }
        let Some((primary_stage, _)) = primary_by_id.get(id) else {
            errors.push(format!("revisit id {id} has no primary assignment"));
            continue;
        };
        if revisit["primary_stage"].as_u64() != Some(*primary_stage) {
            errors.push(format!(
                "revisit {id} primary_stage disagrees with primary assignment"
            ));
        }
        if revisit["stage"].as_u64().is_none_or(|stage| stage > 10) {
            errors.push(format!("revisit {id} has invalid stage"));
        }
        let occurrence = revisit["occurrence_key"].as_str().unwrap_or("");
        if occurrence.is_empty() || !occurrence_keys.insert(occurrence.to_string()) {
            errors.push(format!(
                "revisit {id} has missing or duplicate occurrence key"
            ));
        }
        if revisit["objective"].as_str().unwrap_or("").is_empty()
            || revisit["changed_demand"].as_str().unwrap_or("").is_empty()
        {
            errors.push(format!("revisit {id} needs objective and changed demand"));
        }
    }

    let mut case_keys = BTreeSet::new();
    for case in map["special_cases"].as_array().expect("special cases") {
        let key = case["key"].as_str().unwrap_or("");
        if key.is_empty() || !case_keys.insert(key.to_string()) {
            errors.push("special case key missing or duplicate".into());
        }
        if case["description"].as_str().unwrap_or("").is_empty() {
            errors.push(format!("special case {key} has no description"));
        }
        for id in case["ids"].as_array().expect("case ids") {
            let id = id.as_str().unwrap_or("");
            if !manifest_ids.contains(id) {
                errors.push(format!("special case {key} references unknown id {id}"));
            }
        }
    }
    if map["dependencies"].as_array().is_none_or(|v| v.is_empty()) {
        errors.push("dependencies must be recorded".into());
    }
    if map["scope_limits"].as_array().is_none_or(|v| v.is_empty()) {
        errors.push("scope limits must be recorded".into());
    }
    if map["downstream_minimum_budgets"]
        .as_object()
        .is_none_or(|v| v.len() != 11)
    {
        errors.push("downstream minimum budgets must cover all 11 stages".into());
    }
    errors
}

fn gap_rows(map: &Value) -> Vec<Value> {
    let mut rows = Vec::new();
    let assignments = map["assignments"].as_array().expect("assignments");
    for stage in map["stages"].as_array().expect("stages") {
        let number = stage["stage"].as_u64().expect("stage");
        let primary: Vec<&Value> = assignments
            .iter()
            .filter(|a| a["disposition"] == "primary" && a["stage"] == number)
            .collect();
        let first = primary
            .iter()
            .filter(|a| a["role"] == "first_teaching")
            .count();
        let cons = primary
            .iter()
            .filter(|a| a["role"] == "consolidation_application")
            .count();
        let families: BTreeSet<&str> = primary
            .iter()
            .filter_map(|a| a["family"].as_str())
            .collect();
        let budget = &stage["minimum_budget"];
        let min_primary = budget["primary_ids"].as_u64().unwrap_or(0) as usize;
        let min_first = budget["first_teaching"].as_u64().unwrap_or(0) as usize;
        let min_cons = budget["consolidation_application"].as_u64().unwrap_or(0) as usize;
        let min_families = budget["families"].as_u64().unwrap_or(0) as usize;
        let missing_outcomes = stage["missing_outcomes"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        let gap = primary.len() < min_primary
            || first < min_first
            || cons < min_cons
            || families.len() < min_families
            || stage["unseen_evidence"] == true
            || !missing_outcomes.is_empty();
        if gap {
            rows.push(json!({
                "stage": number,
                "key": stage["key"],
                "missing_primary_ids": min_primary.saturating_sub(primary.len()),
                "missing_first_teaching": min_first.saturating_sub(first),
                "missing_consolidation": min_cons.saturating_sub(cons),
                "missing_families": min_families.saturating_sub(families.len()),
                "actual_primary": primary.len(),
                "unseen_evidence": stage["unseen_evidence"],
                "missing_outcomes": missing_outcomes,
            }));
        }
    }
    rows
}

fn bar_evidence(entry: &Value) -> String {
    let id = entry["id"].as_str().expect("id");
    let path = exercise_dir().join(format!("{id}.mid"));
    let exercise =
        parse_midi(&std::fs::read(path).expect("MIDI asset"), id, None).expect("MIDI parses");
    let bars = entry["bars"].as_u64().expect("bars") as usize;
    let bar_ticks = u64::from(exercise.meter_numerator) * 4 * u64::from(exercise.ticks_per_beat)
        / u64::from(exercise.meter_denominator);
    let mut counts = vec![0usize; bars];
    for hit in &exercise.hits {
        let bar = (hit.tick / bar_ticks.max(1)) as usize;
        if let Some(count) = counts.get_mut(bar) {
            *count += 1;
        }
    }
    let features = &entry["metadata"]["difficulty"]["features"];
    format!(
        "{} bars; meter {}; notes/bar {:?}; phrase_length {}; repetition_share {:.3}",
        bars,
        entry["meter"].as_str().unwrap_or("?"),
        counts,
        features["phrase_length"].as_u64().unwrap_or(0),
        features["repetition_share"].as_f64().unwrap_or(0.0)
    )
}

fn cell(value: &str) -> String {
    value.replace('|', "\\|").replace('\n', " ")
}

fn stage_map_markdown(map: &Value, manifest: &Value, profiles: &Value) -> String {
    let mut out = String::new();
    out.push_str("# Exercise stage map and gap register\n\n");
    out.push_str(
        "Generated from `web/public/exercises/rudiments/stage-map.json`, the\n\
         manifest and authoring profiles by\n\
         `UPDATE_STAGE_MAP=1 cargo test -p rudiment-web --locked --test stage_map`.\n\
         Do not edit the matrix by hand; edit the JSON mapping and rerun.\n\n",
    );
    out.push_str("<!-- prettier-ignore-start -->\n\n");
    out.push_str("## Stage definitions (0–10)\n\n");
    out.push_str("| Stage | Key | Title | Observable outcomes | Focus skill tags | Evidence | First teaching | Consolidation / application | Unseen evidence | Missing outcomes |\n");
    out.push_str("| ---: | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for stage in map["stages"].as_array().expect("stages") {
        let outcomes = stage["observable_outcomes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| {
                format!(
                    "`{}`: {}",
                    o["key"].as_str().unwrap_or(""),
                    o["statement"].as_str().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let tags = stage["focus_skill_tags"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let evidence = stage["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; ");
        let first = stage["first_teaching_ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(|id| format!("`{id}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let cons = stage["consolidation_application_ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(|id| format!("`{id}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let missing = stage["missing_outcomes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; ");
        out.push_str(&format!(
            "| {} | `{}` | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            stage["stage"],
            stage["key"].as_str().unwrap_or(""),
            stage["title"].as_str().unwrap_or(""),
            cell(&outcomes),
            cell(&tags),
            cell(&evidence),
            if first.is_empty() {
                "—".into()
            } else {
                cell(&first)
            },
            if cons.is_empty() {
                "—".into()
            } else {
                cell(&cons)
            },
            stage["unseen_evidence"],
            if missing.is_empty() {
                "—".into()
            } else {
                cell(&missing)
            },
        ));
    }

    out.push_str("\n## Gap register against downstream minimum budgets\n\n");
    out.push_str("| Stage | Key | Actual primary | Missing primary IDs | Missing first teaching | Missing consolidation | Missing families | Unseen evidence | Missing outcomes |\n");
    out.push_str("| ---: | --- | ---: | ---: | ---: | ---: | ---: | --- | --- |\n");
    let gaps = gap_rows(map);
    for gap in &gaps {
        out.push_str(&format!(
            "| {} | `{}` | {} | {} | {} | {} | {} | {} | {} |\n",
            gap["stage"],
            gap["key"].as_str().unwrap_or(""),
            gap["actual_primary"],
            gap["missing_primary_ids"],
            gap["missing_first_teaching"],
            gap["missing_consolidation"],
            gap["missing_families"],
            gap["unseen_evidence"],
            cell(gap["missing_outcomes"].as_str().unwrap_or("")),
        ));
    }
    if gaps.is_empty() {
        out.push_str(
            "\nGap stages: none. Every stage 0–10 meets its recorded minimum budget; residual scope limits are listed under special cases.\n",
        );
    } else {
        out.push_str(&format!(
            "\nGap stages: {}. Every other stage meets its recorded minimum budget.\n",
            gaps.iter()
                .filter_map(|gap| gap["stage"].as_u64().map(|s| s.to_string()))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    out.push_str("\n## Special cases and revisits\n\n");
    for case in map["special_cases"].as_array().expect("special cases") {
        let ids = case["ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(|id| format!("`{id}`"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "- **`{}`** {}: {}\n",
            case["key"].as_str().unwrap_or(""),
            if ids.is_empty() {
                "(no IDs)".into()
            } else {
                ids
            },
            case["description"].as_str().unwrap_or("")
        ));
    }
    out.push_str("\nRevisits are listed separately from primary coverage:\n\n");
    out.push_str("| ID | Stage | Occurrence key | Primary stage | Objective | Changed demand |\n");
    out.push_str("| --- | ---: | --- | ---: | --- | --- |\n");
    for revisit in map["revisits"].as_array().expect("revisits") {
        out.push_str(&format!(
            "| `{}` | {} | `{}` | {} | {} | {} |\n",
            revisit["id"].as_str().unwrap_or(""),
            revisit["stage"],
            revisit["occurrence_key"].as_str().unwrap_or(""),
            revisit["primary_stage"],
            cell(revisit["objective"].as_str().unwrap_or("")),
            cell(revisit["changed_demand"].as_str().unwrap_or("")),
        ));
    }

    out.push_str("\n## Dependencies and scope limits\n\n");
    for dep in map["dependencies"].as_array().unwrap() {
        out.push_str(&format!("- {}\n", dep.as_str().unwrap_or("")));
    }
    out.push('\n');
    for limit in map["scope_limits"].as_array().unwrap() {
        out.push_str(&format!("- {}\n", limit.as_str().unwrap_or("")));
    }

    out.push_str("\n## Per-ID mapping matrix\n\n");
    out.push_str("| ID | Disposition | Stage | Role | Outcome key | Family | Difficulty | Skill tags | Styles | Required equipment | Learner prerequisites | Authoring parent | Implementation blocker | Starting BPM | Benchmarks | Bar evidence | Reason |\n");
    out.push_str("| --- | --- | ---: | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | ---: | --- | --- | --- |\n");
    let assignments: BTreeMap<&str, &Value> = map["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["id"].as_str().unwrap_or(""), a))
        .collect();
    for ex in manifest["exercises"].as_array().unwrap() {
        let id = ex["id"].as_str().expect("id");
        let assignment = assignments.get(id).expect("assignment");
        let metadata = &ex["metadata"];
        let tags = metadata["skill_tags"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["tag"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let styles = metadata["style_tags"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let equipment = metadata["equipment"]["required"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let prerequisites = metadata["prerequisites"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(|id| format!("`{id}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let parent = profile(profiles, id)
            .and_then(|p| p["progression_parent"].as_str())
            .map(|id| format!("`{id}`"))
            .unwrap_or_else(|| "—".into());
        let blocker = profile(profiles, id)
            .and_then(|p| p["implementation_blocker"].as_str())
            .unwrap_or("—");
        let bm = &metadata["tempo_benchmarks"];
        let benchmarks = format!("{}/{}/{}", bm["foundation"], bm["gig_ready"], bm["stretch"]);
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            id,
            assignment["disposition"].as_str().unwrap_or(""),
            assignment["stage"].as_u64().map(|s| s.to_string()).unwrap_or_else(|| "—".into()),
            assignment["role"].as_str().unwrap_or(""),
            assignment["outcome_key"].as_str().map(|k| format!("`{k}`")).unwrap_or_else(|| "—".into()),
            assignment["family"].as_str().unwrap_or(""),
            ex["difficulty"].as_str().unwrap_or(""),
            cell(&tags),
            cell(&styles),
            cell(&equipment),
            if prerequisites.is_empty() { "—".into() } else { cell(&prerequisites) },
            cell(&parent),
            cell(blocker),
            ex["starting_bpm"],
            benchmarks,
            cell(&bar_evidence(ex)),
            cell(assignment["reason"].as_str().unwrap_or("")),
        ));
    }
    out.push_str("<!-- prettier-ignore-end -->\n");
    out
}

#[test]
fn stage_map_is_valid_and_every_id_is_assigned_exactly_once() {
    let map = stage_map();
    let manifest = manifest();
    let profiles = profiles();
    let errors = validate_stage_map(&map, &manifest, &profiles);
    assert!(
        errors.is_empty(),
        "stage map validation errors: {errors:#?}"
    );
    let assignments = map["assignments"].as_array().unwrap();
    assert_eq!(
        assignments.len(),
        manifest["exercises"].as_array().unwrap().len()
    );
    let dispositions: BTreeSet<&str> = assignments
        .iter()
        .filter_map(|a| a["disposition"].as_str())
        .collect();
    assert!(dispositions.contains("primary"));
    assert!(dispositions.contains("optional_extension"));
    assert!(dispositions.contains("held_out_probe"));
    for warm in [
        "w10_beginner_warmup",
        "w11_intermediate_warmup",
        "w12_advanced_warmup",
    ] {
        let assignment = assignments
            .iter()
            .find(|a| a["id"] == warm)
            .expect("warm-up");
        assert_eq!(assignment["disposition"], "optional_extension");
    }
    let held = assignments
        .iter()
        .find(|a| a["id"] == "s04_eighth_displacement_assessment")
        .expect("S04 assessment");
    assert_eq!(held["disposition"], "held_out_probe");
    for id in [
        "pas01_single_stroke_roll",
        "f04_singles_sixteenths",
        "g01_kick_variation_bridge",
        "g02_kick_phrase_pairing",
    ] {
        assert_eq!(entry(&manifest, id)["id"], id);
    }
    let case_keys: BTreeSet<&str> = map["special_cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["key"].as_str())
        .collect();
    for key in STAGE_KEYS {
        assert!(case_keys.contains(key), "missing special case {key}");
    }
    let revisits: Vec<&str> = map["revisits"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    for id in [
        "g02_kick_phrase_alternating",
        "l03_three_limb_system",
        "g04_fill_transition_1bar",
        "w09_singles_to_doubles",
    ] {
        assert!(revisits.contains(&id), "missing revisit {id}");
    }
}

#[test]
fn stage_map_rejects_missing_duplicate_stale_tag_only_and_warmup_coverage() {
    let map = stage_map();
    let manifest = manifest();
    let profiles = profiles();
    let assignments = map["assignments"].as_array().unwrap();

    // Missing ID.
    let mut missing = map.clone();
    missing["assignments"].as_array_mut().unwrap().pop();
    let errors = validate_stage_map(&missing, &manifest, &profiles);
    assert!(errors.iter().any(|e| e.contains("missing assignment")));

    // Duplicate ID, including a repeat under another disposition.
    let mut duplicate = map.clone();
    duplicate["assignments"]
        .as_array_mut()
        .unwrap()
        .push(assignments[0].clone());
    let errors = validate_stage_map(&duplicate, &manifest, &profiles);
    assert!(errors.iter().any(|e| e.contains("duplicate assignment")));

    // Stale ID.
    let mut stale = map.clone();
    stale["assignments"].as_array_mut().unwrap()[0]["id"] = json!("not_a_canonical_id");
    let errors = validate_stage_map(&stale, &manifest, &profiles);
    assert!(errors.iter().any(|e| e.contains("stale assignment")));

    // Warm-up cannot fill a stage outcome, even with a tag present.
    let mut warm = map.clone();
    let warm_assignment = warm["assignments"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|a| a["id"] == "w10_beginner_warmup")
        .unwrap();
    warm_assignment["disposition"] = json!("primary");
    warm_assignment["stage"] = json!(0);
    warm_assignment["role"] = json!("consolidation_application");
    warm_assignment["outcome_key"] = json!("pulse-even-quarters");
    let errors = validate_stage_map(&warm, &manifest, &profiles);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("warm-up") && e.contains("cannot fill"))
    );

    // Tags alone / missing outcome key cannot occupy a stage outcome.
    let mut tag_only = map.clone();
    let tag_assignment = tag_only["assignments"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|a| a["id"] == "f02_singles_eighths")
        .unwrap();
    tag_assignment["outcome_key"] = json!("rudiments");
    let errors = validate_stage_map(&tag_only, &manifest, &profiles);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("no matching stage outcome"))
    );

    // Held-out assessment cannot become primary coverage.
    let mut assessment = map.clone();
    let held = assessment["assignments"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|a| a["id"] == "s04_eighth_displacement_assessment")
        .unwrap();
    held["disposition"] = json!("primary");
    held["role"] = json!("consolidation_application");
    let errors = validate_stage_map(&assessment, &manifest, &profiles);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("assessment") && e.contains("cannot be primary"))
    );
}

#[test]
fn gap_register_quantifies_missing_stages_and_other_stages_meet_budget() {
    let map = stage_map();
    let gaps = gap_rows(&map);
    assert!(
        gaps.is_empty(),
        "all stages meet their recorded minimum budgets after stage 10 publication"
    );
    // Every stage, including stage 10, now has primary coverage and both
    // budgets and named outcomes are satisfied by real primary IDs.
    let stage10_primary: Vec<&str> = map["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["disposition"] == "primary" && a["stage"] == 10)
        .filter_map(|a| a["id"].as_str())
        .collect();
    assert_eq!(stage10_primary.len(), 3);
    assert!(stage10_primary.contains(&"p10_straight_dynamic_fill_landing"));
    assert!(stage10_primary.contains(&"p10_compound_phrase_reading"));
    assert!(stage10_primary.contains(&"p10_swing_comping_recovery"));
    let stage10 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["stage"] == 10)
        .unwrap();
    assert_eq!(stage10["unseen_evidence"], false);
    assert!(stage10["missing_outcomes"].as_array().unwrap().is_empty());
    // Residual scope limits remain documented as a special case.
    let residual = map["special_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["key"] == "advanced-ensemble-gap")
        .unwrap();
    assert_eq!(residual["ids"].as_array().unwrap().len(), 3);
    assert!(
        residual["description"]
            .as_str()
            .unwrap()
            .contains("does not claim improvisation")
    );
}

#[test]
fn readable_matrix_is_generated_from_the_checked_in_mapping() {
    let map = stage_map();
    let manifest = manifest();
    let profiles = profiles();
    let expected = stage_map_markdown(&map, &manifest, &profiles);
    let path = project_dir().join("../docs/stage-map.md");
    if std::env::var_os("UPDATE_STAGE_MAP").is_some() {
        std::fs::write(&path, &expected).expect("write stage map matrix");
        return;
    }
    assert_eq!(
        std::fs::read_to_string(&path).expect("committed stage map matrix"),
        expected,
        "docs/stage-map.md is stale; rerun UPDATE_STAGE_MAP=1 cargo test -p rudiment-web --locked --test stage_map"
    );
    for phrase in [
        "## Stage definitions (0–10)",
        "## Gap register against downstream minimum budgets",
        "## Per-ID mapping matrix",
        "g01-to-g02-phrase-expansion",
        "l03-nested-cycles",
        "s04-matched-reference",
        "w09-hand-changes-despite-phrase-length-1",
        "g04-recovery",
        "advanced-ensemble-gap",
        "Learner prerequisites",
        "Authoring parent",
        "Implementation blocker",
        "Bar evidence",
    ] {
        assert!(expected.contains(phrase), "matrix missing {phrase:?}");
    }
    // Every one of the seven skill tags appears in the matrix/definitions.
    for skill in SkillTag::ALL {
        assert!(
            expected.contains(skill.as_str()),
            "matrix lacks tag {}",
            skill.as_str()
        );
    }
    // The outdated "all 30 non-PAS" claim is removed.
    let learning_paths = std::fs::read_to_string(project_dir().join("../docs/learning-paths.md"))
        .expect("learning paths doc");
    assert!(!learning_paths.contains("all 30 non-PAS catalogue"));
    assert!(learning_paths.contains("30-exercise Foundations subset"));
    assert!(learning_paths.contains("stage-map.json"));
}
