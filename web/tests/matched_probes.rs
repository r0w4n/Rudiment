//! Reproducible matched-assessment checks for Z06a (#729).
//!
//! Three original assessment-only probes and S04 are compared against their
//! teaching/consolidation references using literal parsed MIDI and the
//! deterministic comparison module: exact structural/surface counts, explicit
//! clustering tolerance, separate total difficulty, novel reading fingerprints,
//! S04 paired bar-region edits, and rejection of copied lines and harder
//! mutations.

use rudiment_core::authoring::{
    AuthoringCatalogue, LearningRole, LineRole, SequenceKind, validate_catalogue, validate_profile,
    validate_sequence,
};
use rudiment_core::authoring_validation::{MusicalEvidence, QuarterPosition, reconcile_with_midi};
use rudiment_core::difficulty::DifficultyProfile;
use rudiment_core::matched_assessment::{
    DEFAULT_TOLERANCES, MatchedAssessmentViolation, ProbeExposure, compare_bar_regions,
    compare_matched_assessment, historical_probe_exposure,
};
use rudiment_core::{Exercise, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const PULSE_REF: &str = "s01_on_beat_omission";
const PULSE_PROBE: &str = "s01_pulse_omission_assessment";
const GHOST_REF: &str = "g03_ghost_groove_1and";
const GHOST_PROBE: &str = "g03_backbeat_ghost_control_assessment";
const FOOT_REF: &str = "l04_pedal_foot_independence";
const FOOT_PROBE: &str = "l04_independent_foot_transfer_assessment";
const S04_PARENT: &str = "s03_isolated_offbeat_placement";
const S04_REF: &str = "s04_eighth_displacement_placement";
const S04_PROBE: &str = "s04_eighth_displacement_assessment";

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}
fn manifest() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("manifest.json")).unwrap())
        .unwrap()
}
fn stage_map() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("stage-map.json")).unwrap())
        .unwrap()
}
fn profiles() -> AuthoringCatalogue {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("authoring-profiles.json")).unwrap(),
    )
    .unwrap()
}
fn profile(
    catalogue: &AuthoringCatalogue,
    id: &str,
) -> rudiment_core::authoring::ExerciseAuthoringProfile {
    catalogue
        .profiles
        .iter()
        .find(|p| p.exercise_id == id)
        .unwrap()
        .clone()
}
fn parsed(id: &str) -> Exercise {
    parse_midi(
        &std::fs::read(exercise_dir().join(format!("{id}.mid"))).unwrap(),
        id,
        None,
    )
    .unwrap()
}
fn manifest_entry(id: &str) -> serde_json::Value {
    manifest()["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap()
        .clone()
}
fn difficulty(id: &str) -> DifficultyProfile {
    let entry = manifest_entry(id);
    serde_json::from_value(entry["metadata"]["difficulty"].clone()).expect("difficulty profile")
}

fn compare_pair(
    catalogue: &AuthoringCatalogue,
    reference: &str,
    probe: &str,
) -> rudiment_core::matched_assessment::MatchedAssessmentReport {
    let reference_profile = profile(catalogue, reference);
    let probe_profile = profile(catalogue, probe);
    let reference_ex = parsed(reference);
    let probe_ex = parsed(probe);
    let reference_diff = difficulty(reference);
    let probe_diff = difficulty(probe);
    assert_eq!(
        reconcile_with_midi(
            &reference_profile,
            &MusicalEvidence::from_exercise(&reference_ex)
        ),
        Vec::new(),
        "{reference} reconciles"
    );
    assert_eq!(
        reconcile_with_midi(&probe_profile, &MusicalEvidence::from_exercise(&probe_ex)),
        Vec::new(),
        "{probe} reconciles"
    );
    compare_matched_assessment(
        &reference_profile,
        &reference_ex,
        &reference_diff,
        &probe_profile,
        &probe_ex,
        &probe_diff,
        DEFAULT_TOLERANCES,
    )
}

#[test]
fn matched_probes_are_equal_demand_original_and_separate_from_cycles_and_browsing() {
    let catalogue = profiles();
    let manifest = manifest();
    let ids: Vec<&str> = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    validate_catalogue(&ids, &catalogue.profiles).expect("catalogue profiles validate");
    assert_eq!(ids.len(), 127);
    let assessment_ids: BTreeSet<&str> = catalogue
        .profiles
        .iter()
        .filter(|p| p.role == LearningRole::Assessment)
        .map(|p| p.exercise_id.as_str())
        .collect();
    assert_eq!(
        assessment_ids,
        [PULSE_PROBE, GHOST_PROBE, FOOT_PROBE, S04_PROBE]
            .into_iter()
            .collect()
    );

    // Each new probe is original assessment-only material with an explicit
    // teaching/consolidation reference and no learner prerequisite.
    for (probe, reference) in [
        (PULSE_PROBE, PULSE_REF),
        (GHOST_PROBE, GHOST_REF),
        (FOOT_PROBE, FOOT_REF),
    ] {
        let p = profile(&catalogue, probe);
        assert_eq!(p.role, LearningRole::Assessment);
        assert_eq!(p.assessment_reference.as_deref(), Some(reference));
        assert_eq!(p.progression_parent, None);
        assert_eq!(p.expected_parent_edit, None);
        assert_eq!(p.learner_prerequisite, None);
        assert!(
            p.declared_patterns
                .iter()
                .all(|pattern| pattern.repeats >= 2)
        );
        validate_profile(&p).expect("probe profile valid");
        let r = profile(&catalogue, reference);
        assert_ne!(r.role, LearningRole::Assessment);
        assert_eq!(r.assessment_reference, None);
        assert_eq!(p.primary_dimension, r.primary_dimension);
        assert_eq!(p.meter, r.meter);
        assert_eq!(p.grid, r.grid);
        assert_eq!(p.fixed_dimensions, r.fixed_dimensions);
        assert_eq!(p.system_id, r.system_id);
        assert_eq!(p.fixed_limbs, r.fixed_limbs);
        assert_eq!(p.reading_limb, r.reading_limb);
        let entry = manifest_entry(probe);
        assert!(entry["provenance"].as_str().unwrap().contains("original"));
        assert!(
            entry["metadata"]["prerequisites"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            entry["metadata"]["equipment"]["fallback"]["equipment"],
            serde_json::json!(["practice-pad"])
        );
        assert!(!entry["sha256"].as_str().unwrap().is_empty());
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        let ex = parsed(probe);
        assert_eq!(entry["sha256"].as_str().unwrap(), ex.content_hash);
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            ex.hits.len()
        );
        let evidence = MusicalEvidence::from_exercise(&ex);
        assert_eq!(reconcile_with_midi(&p, &evidence), Vec::new());
        let reading: BTreeSet<_> = p
            .expected_attacks
            .iter()
            .filter(|a| a.line == LineRole::Reading)
            .map(|a| a.event.clone())
            .collect();
        assert_eq!(
            reading.len(),
            p.expected_attacks
                .iter()
                .filter(|a| a.line == LineRole::Reading)
                .count()
        );
        let ex_reading: BTreeSet<_> = evidence.onsets.iter().map(|o| o.key()).collect();
        assert!(ex_reading.len() >= reading.len());
    }

    // Reproducible pair comparisons: exact structural and surface counts,
    // bounded clustering, total difficulty and novel reading fingerprints.
    for (
        reference,
        probe,
        expected_attacks,
        expected_reading,
        expected_offbeat,
        expected_rests,
        expected_simultaneous,
        expected_limbs,
    ) in [
        (
            PULSE_REF,
            PULSE_PROBE,
            14usize,
            14usize,
            0usize,
            2usize,
            0usize,
            1usize,
        ),
        (GHOST_REF, GHOST_PROBE, 104, 24, 8, 0, 80, 2),
        (FOOT_REF, FOOT_PROBE, 46, 14, 0, 2, 42, 4),
    ] {
        let report = compare_pair(&catalogue, reference, probe);
        assert!(
            report.is_equal_demand(),
            "{probe} equal demand: {:?}",
            report.violations
        );
        assert_eq!(report.violations, Vec::new());
        assert_eq!(report.reference.total_attacks, expected_attacks);
        assert_eq!(report.assessment.total_attacks, expected_attacks);
        assert_eq!(report.reference.reading_attacks, expected_reading);
        assert_eq!(report.assessment.reading_attacks, expected_reading);
        assert_eq!(report.reference.offbeat_reading_attacks, expected_offbeat);
        assert_eq!(report.assessment.offbeat_reading_attacks, expected_offbeat);
        assert_eq!(report.reference.reading_rests, expected_rests);
        assert_eq!(report.assessment.reading_rests, expected_rests);
        assert_eq!(
            report.reference.simultaneous_attack_events,
            expected_simultaneous
        );
        assert_eq!(
            report.assessment.simultaneous_attack_events,
            expected_simultaneous
        );
        assert_eq!(report.reference.max_simultaneous_limbs, expected_limbs);
        assert_eq!(report.assessment.max_simultaneous_limbs, expected_limbs);
        assert_eq!(report.reference.bars, report.assessment.bars);
        assert_eq!(
            report.reference.reading_attacks,
            report
                .reference
                .total_attacks
                .min(report.reference.reading_attacks)
        );
        assert_eq!(
            report.reference.subdivisions_per_beat,
            profile(&catalogue, reference).grid.subdivisions_per_beat
        );
        assert_ne!(
            report.reference_reading_fingerprint,
            report.assessment_reading_fingerprint
        );
        assert!(
            (report.reference.total_difficulty - report.assessment.total_difficulty).abs()
                <= DEFAULT_TOLERANCES.max_total_difficulty_delta
        );
        assert_eq!(report.tolerances, DEFAULT_TOLERANCES);
        assert!(report.tolerances.max_peak_attacks_per_beat_delta <= 1);
        assert!(report.tolerances.max_peak_attacks_per_bar_delta <= 1);
        assert!(report.tolerances.max_bar_density_range_delta <= 1);
    }
    // Explicit count checks for the three probe forms.
    let pulse = compare_pair(&catalogue, PULSE_REF, PULSE_PROBE);
    assert_eq!(pulse.reference.bars, 4);
    assert_eq!(pulse.reference.distinct_velocities, 1);
    assert_eq!(pulse.reference.peak_attacks_per_beat, 1);
    assert_eq!(pulse.reference.peak_attacks_per_bar, 4);
    assert_eq!(pulse.reference.bar_density_range, 1);
    let ghost = compare_pair(&catalogue, GHOST_REF, GHOST_PROBE);
    assert_eq!(ghost.reference.bars, 8);
    assert_eq!(ghost.reference.distinct_velocities, 3);
    assert_eq!(ghost.reference.min_velocity, 45);
    assert_eq!(ghost.reference.max_velocity, 90);
    assert_eq!(ghost.reference.peak_attacks_per_beat, 4);
    assert_eq!(ghost.reference.peak_attacks_per_bar, 13);
    let foot = compare_pair(&catalogue, FOOT_REF, FOOT_PROBE);
    assert_eq!(foot.reference.bars, 4);
    assert_eq!(foot.reference.distinct_velocities, 2);
    assert_eq!(foot.reference.peak_attacks_per_beat, 4);
    assert_eq!(foot.reference.peak_attacks_per_bar, 12);
    assert_eq!(foot.reference.bar_density_range, 1);
    assert_eq!(foot.reference.skill_composites.len(), 7);

    // S04 comparison: full equal demand, a distinct reading fingerprint, and
    // changed assessment bars 2 and 4 matching reference bars 1 and 3 relative
    // to the shared parent s03_isolated_offbeat_placement.
    let s04 = compare_pair(&catalogue, S04_REF, S04_PROBE);
    assert!(
        s04.is_equal_demand(),
        "S04 equal demand: {:?}",
        s04.violations
    );
    assert_eq!(s04.reference.total_attacks, 16);
    assert_eq!(s04.reference.reading_attacks, 16);
    assert_eq!(s04.reference.offbeat_reading_attacks, 4);
    assert_eq!(s04.reference.reading_rests, 4);
    assert_eq!(s04.reference.simultaneous_attack_events, 0);
    assert_eq!(s04.reference.max_simultaneous_limbs, 1);
    assert_eq!(s04.reference.peak_attacks_per_beat, 2);
    assert_eq!(s04.reference.peak_attacks_per_bar, 5);
    assert_eq!(s04.reference.bar_density_range, 2);
    assert_ne!(
        s04.reference_reading_fingerprint,
        s04.assessment_reading_fingerprint
    );
    let parent = profile(&catalogue, S04_PARENT);
    let s04_ref = profile(&catalogue, S04_REF);
    let s04_probe = profile(&catalogue, S04_PROBE);
    let regions = compare_bar_regions(&parent, &s04_ref, &s04_probe, &[1, 3], &[2, 4]);
    assert!(
        regions.matches(),
        "S04 bar regions: {:?}",
        regions.violations
    );
    assert_eq!(regions.reference_bars, vec![1, 3]);
    assert_eq!(regions.assessment_bars, vec![2, 4]);
    let quarter_two = QuarterPosition::new(2, 1);
    let offbeat_five_halves = QuarterPosition::new(5, 2);
    for edit in regions
        .reference_edits
        .iter()
        .chain(&regions.assessment_edits)
    {
        assert_eq!(
            edit.removed,
            vec![quarter_two],
            "bar {} removes quarter beat 3",
            edit.bar
        );
        assert_eq!(
            edit.added,
            vec![offbeat_five_halves],
            "bar {} adds 3&",
            edit.bar
        );
    }
    // A wrong-region pairing is rejected.
    let wrong_regions = compare_bar_regions(&parent, &s04_ref, &s04_probe, &[1, 3], &[1, 2]);
    assert!(!wrong_regions.matches());

    // Reject a copied reading line (the reference itself relabelled as probe).
    let ref_pulse = profile(&catalogue, PULSE_REF);
    let mut copied = ref_pulse.clone();
    copied.role = LearningRole::Assessment;
    copied.assessment_reference = Some(PULSE_REF.into());
    let copied_report = compare_matched_assessment(
        &ref_pulse,
        &parsed(PULSE_REF),
        &difficulty(PULSE_REF),
        &copied,
        &parsed(PULSE_REF),
        &difficulty(PULSE_REF),
        DEFAULT_TOLERANCES,
    );
    assert_eq!(
        copied_report.violations,
        vec![MatchedAssessmentViolation::CopiedReadingLine]
    );

    // Reject a materially harder mutation: extra attacks and offbeats.
    let mut harder = profile(&catalogue, PULSE_PROBE);
    harder
        .expected_attacks
        .push(rudiment_core::authoring::ExpectedAttack {
            event: rudiment_core::authoring::EventRef::new(
                1,
                rudiment_core::authoring::BeatOffset::new(1, 2),
                38,
            ),
            line: LineRole::Reading,
        });
    harder
        .expected_attacks
        .push(rudiment_core::authoring::ExpectedAttack {
            event: rudiment_core::authoring::EventRef::new(
                3,
                rudiment_core::authoring::BeatOffset::new(1, 2),
                38,
            ),
            line: LineRole::Reading,
        });
    let harder_report = compare_matched_assessment(
        &ref_pulse,
        &parsed(PULSE_REF),
        &difficulty(PULSE_REF),
        &harder,
        &parsed(PULSE_PROBE),
        &difficulty(PULSE_PROBE),
        DEFAULT_TOLERANCES,
    );
    assert!(!harder_report.is_equal_demand());
    assert!(
        harder_report
            .violations
            .iter()
            .any(|v| matches!(v, MatchedAssessmentViolation::AttackCountDiffers { .. }))
    );
    assert!(
        harder_report
            .violations
            .iter()
            .any(|v| matches!(v, MatchedAssessmentViolation::OffbeatCountDiffers { .. }))
    );

    // Reject a clustering mutation beyond the ±1 tolerance while keeping counts
    // unchanged: three attacks concentrate into one beat (peak 3 vs 1).
    let mut clustered = profile(&catalogue, PULSE_PROBE);
    let mut moved = 0;
    for attack in clustered.expected_attacks.iter_mut() {
        if attack.event.bar == 2 && attack.event.offset.numerator != 1 && moved < 3 {
            attack.event.offset = rudiment_core::authoring::BeatOffset::new(1, 1);
            moved += 1;
        }
    }
    assert_eq!(moved, 3);
    let cluster_report = compare_matched_assessment(
        &ref_pulse,
        &parsed(PULSE_REF),
        &difficulty(PULSE_REF),
        &clustered,
        &parsed(PULSE_PROBE),
        &difficulty(PULSE_PROBE),
        DEFAULT_TOLERANCES,
    );
    assert!(
        cluster_report.violations.iter().any(|v| matches!(
            v,
            MatchedAssessmentViolation::LocalClusteringOutOfTolerance {
                metric: "peak_attacks_per_beat",
                ..
            }
        )),
        "{cluster_report:?}"
    );

    // Exclusion from teaching, prerequisite and recommendation sequences; no
    // teaching manifest prerequisites reference an assessment.
    let profiles = catalogue.profiles;
    for probe in [PULSE_PROBE, GHOST_PROBE, FOOT_PROBE, S04_PROBE] {
        for kind in [
            SequenceKind::Teaching,
            SequenceKind::Prerequisite,
            SequenceKind::Recommendation,
        ] {
            assert!(
                validate_sequence(&profiles, &[probe], kind).is_err(),
                "{probe} excluded from {kind:?}"
            );
        }
        for entry in manifest["exercises"].as_array().unwrap() {
            let prereqs = entry["metadata"]["prerequisites"]
                .as_array()
                .map(|a| a.to_vec())
                .unwrap_or_default();
            assert!(
                !prereqs.iter().any(|id| id == probe),
                "{} must not depend on {probe}",
                entry["id"]
            );
        }
    }

    // Stage map: assessment dispositions are held out, never primary, and the
    // special case records the probe bank.
    let map = stage_map();
    for probe in [PULSE_PROBE, GHOST_PROBE, FOOT_PROBE, S04_PROBE] {
        let assignment = map["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == probe)
            .unwrap();
        assert_eq!(assignment["disposition"], "held_out_probe", "{probe}");
        assert_eq!(assignment["role"], "assessment_probe", "{probe}");
    }
    let special = map["special_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["key"] == "matched-assessment-probes")
        .unwrap();
    for probe in [PULSE_PROBE, GHOST_PROBE, FOOT_PROBE, S04_PROBE] {
        assert!(
            special["ids"]
                .as_array()
                .unwrap()
                .iter()
                .any(|id| id == probe)
        );
    }
    assert!(
        special["description"]
            .as_str()
            .unwrap()
            .contains("known or uncertain")
    );
}

#[test]
fn historical_exposure_is_known_or_uncertain_never_automatic_unseen() {
    // Minimal exposure observations; unrelated session fields are not part of
    // the deterministic comparison.
    let empty = historical_probe_exposure(PULSE_PROBE, "hash-probe", []);
    assert_eq!(empty, ProbeExposure::Unseen);
    let known = historical_probe_exposure(
        PULSE_PROBE,
        "hash-probe",
        [(
            PULSE_PROBE,
            "hash-probe",
            rudiment_core::SCORING_VERSION,
            Some(90.0),
        )],
    );
    assert_eq!(known, ProbeExposure::Known);
    let stale = historical_probe_exposure(
        PULSE_PROBE,
        "hash-probe",
        [(PULSE_PROBE, "hash-probe", "v-old", Some(90.0))],
    );
    assert_eq!(stale, ProbeExposure::Uncertain);
    let hash_known = historical_probe_exposure(
        "other-id",
        "hash-probe",
        [(
            "renamed-id",
            "hash-probe",
            rudiment_core::SCORING_VERSION,
            Some(80.0),
        )],
    );
    assert_eq!(hash_known, ProbeExposure::Known);
    let unknown_history = historical_probe_exposure(
        PULSE_PROBE,
        "hash-probe",
        [("", "", rudiment_core::SCORING_VERSION, Some(50.0))],
    );
    assert_eq!(unknown_history, ProbeExposure::Uncertain);
    let unrelated = historical_probe_exposure(
        PULSE_PROBE,
        "hash-probe",
        [(
            "f01_singles_quarters",
            "hash-other",
            rudiment_core::SCORING_VERSION,
            Some(100.0),
        )],
    );
    assert_eq!(unrelated, ProbeExposure::Unseen);
    // A stale matching record is uncertain even when later unrelated history has
    // a current score.
    let mixed = historical_probe_exposure(
        PULSE_PROBE,
        "hash-probe",
        [
            (
                "f01_singles_quarters",
                "hash-other",
                rudiment_core::SCORING_VERSION,
                Some(100.0),
            ),
            (PULSE_PROBE, "hash-probe", "v-old", Some(90.0)),
        ],
    );
    assert_eq!(mixed, ProbeExposure::Uncertain);
}
