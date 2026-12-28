/// Stable stage IDs and golden boundaries of the pre-migration Foundations
/// sequence. Duplicated on purpose: the snapshot must not read the production
/// stage definitions it is checking.
const LEGACY_FOUNDATIONS_STAGES: [(&str, usize); 3] = [
    ("foundations-beginner", 14),
    ("foundations-intermediate", 13),
    ("foundations-advanced", 3),
];

#[test]
fn foundations_view_preserves_the_legacy_stage_membership_and_order() {
    let steps = path_steps(FOUNDATIONS_ID).expect("steps resolve");
    let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
    assert_eq!(resolved, LEGACY_FOUNDATIONS_ORDER);
    // Golden stage boundaries: 14, 13, 3, keyed by the stable stage IDs.
    let indices: Vec<usize> = steps.iter().map(|step| step.stage_index).collect();
    assert!(indices.windows(2).all(|window| window[0] <= window[1]));
    let mut grouped: Vec<(&str, usize)> = Vec::new();
    for step in &steps {
        match grouped.last_mut() {
            Some((stage_id, count)) if *stage_id == step.stage_id => *count += 1,
            _ => grouped.push((step.stage_id.as_str(), 1)),
        }
    }
    assert_eq!(grouped, LEGACY_FOUNDATIONS_STAGES);
}

#[test]
fn foundations_path_is_a_curated_beginner_to_advanced_sequence() {
    let definition = path(FOUNDATIONS_ID).expect("foundations path exists");
    assert_eq!(definition.title, "Foundations → Advanced");
    assert_eq!(definition.stages.len(), 3);
    assert_eq!(definition.stages[0].title, "Foundations");
    assert_eq!(definition.stages[1].title, "Developing");
    assert_eq!(definition.stages[2].title, "Advanced");
    // Foundations is a positive curated view, not "every non-PAS entry": the
    // same canonical list supplies membership and order.
    assert_eq!(definition.view.selection.source, PoolSource::Curated);
    assert_eq!(definition.view.curated_order, LEGACY_FOUNDATIONS_ORDER);

    let steps = path_steps(FOUNDATIONS_ID).expect("steps resolve");
    assert_eq!(
        steps.len(),
        30,
        "all 17 fundamentals + startup paradiddle + 12 routines"
    );
    assert_eq!(steps[0].exercise_id, "f01_singles_quarters");
    assert_eq!(steps.last().unwrap().exercise_id, "w12_advanced_warmup");
    assert_eq!(steps.last().unwrap().stage_id, "foundations-advanced");
    assert!(steps.iter().all(|step| step.pas_number.is_none()));
    // The advanced stage contains only Advanced-labelled capstones.
    for step in steps.iter().filter(|step| step.stage_index == 2) {
        assert_eq!(
            catalogue_entry(step.exercise_id).unwrap().difficulty,
            Difficulty::Advanced
        );
    }
}

#[test]
fn foundations_practises_sixteenth_doubles_before_the_singles_to_doubles_transition() {
    let steps = path_steps(FOUNDATIONS_ID).unwrap();
    let position = |exercise_id: &str| {
        steps
            .iter()
            .position(|step| step.exercise_id == exercise_id)
            .unwrap_or_else(|| panic!("{exercise_id} missing from Foundations"))
    };
    // One new dimension at a time: singles across subdivisions, then
    // doubles from eighths to sixteenths, then the combined transition.
    let eighth_singles = position("f02_singles_eighths");
    let sixteenth_singles = position("f04_singles_sixteenths");
    let eighth_doubles = position("f05_doubles_eighths");
    let sixteenth_doubles = position("f06_doubles_sixteenths");
    let transition = position("w09_singles_to_doubles");
    assert!(eighth_singles < sixteenth_singles);
    assert!(sixteenth_singles < eighth_doubles);
    assert_eq!(sixteenth_doubles, eighth_doubles + 1);
    assert_eq!(transition, sixteenth_doubles + 1);
    assert_eq!(steps[sixteenth_doubles].stage_id, "foundations-beginner");

    // Moving a step between stages never changes exercise identity, so a
    // saved achievement still counts at the bridge's new position.
    let bridge_completed = vec![record("saved", "f06_doubles_sixteenths", 99.0)];
    assert_eq!(
        step_status(&steps[sixteenth_doubles], &bridge_completed),
        StepStatus::Completed
    );

    // An incomplete bridge is recommended in order, and completing it
    // advances to the singles→doubles transition.
    let mut history: Vec<SessionRecord> = steps[..sixteenth_doubles]
        .iter()
        .enumerate()
        .map(|(index, step)| record(&format!("r{index}"), step.exercise_id, 99.0))
        .collect();
    assert_eq!(
        next_recommended_step(FOUNDATIONS_ID, &history)
            .unwrap()
            .exercise_id,
        "f06_doubles_sixteenths"
    );
    history.push(record("bridge", "f06_doubles_sixteenths", 99.0));
    assert_eq!(
        next_recommended_step(FOUNDATIONS_ID, &history)
            .unwrap()
            .exercise_id,
        "w09_singles_to_doubles"
    );
}

#[test]
fn foundations_introduces_skills_before_the_exercises_that_combine_them() {
    let steps = path_steps(FOUNDATIONS_ID).unwrap();
    let position = |exercise_id: &str| {
        steps
            .iter()
            .position(|step| step.exercise_id == exercise_id)
            .unwrap_or_else(|| panic!("{exercise_id} missing from Foundations"))
    };

    // `single-paradiddle` is the first exercise whose MIDI is accented
    // (110 on the first note of each group against 80 taps), so accent
    // control is introduced with `f11` *before* the accented paradiddle
    // rather than only being visited afterwards.
    assert!(
        position("f11_accent_displacement_eighths") < position("single-paradiddle"),
        "accent control precedes the first accented exercise"
    );

    // The beginner subdivision pyramid only contains quarter, eighth and
    // sixteenth bars. It recaps the subdivisions already learned in the
    // beginner stage before `f03` introduces triplets, and long before the
    // full pyramid combines triplets with everything else.
    let beginner_subdivision = position("w03_beginner_subdivision_pyramid");
    assert!(beginner_subdivision < position("f03_singles_triplets"));
    assert!(beginner_subdivision < position("w04_full_subdivision_pyramid"));
}

#[test]
fn foundations_excludes_synthetic_specialists_from_every_resolution() {
    let catalogue = specialist_test_catalogue();
    // The synthetic records are valid metadata and inserted around the legacy
    // entries (before the first, between the ends, after the last).
    let metadata: Vec<_> = catalogue
        .iter()
        .map(|entry| entry.metadata.clone())
        .collect();
    rudiment_core::metadata::validate_catalogue(&metadata).expect("test catalogue is valid");
    let catalogue_ids: Vec<&str> = catalogue.iter().map(|entry| entry.id.as_str()).collect();
    let position = |id: &str| {
        catalogue_ids
            .iter()
            .position(|candidate| *candidate == id)
            .unwrap_or_else(|| panic!("{id} missing from the test catalogue"))
    };
    let legacy_positions: Vec<usize> = LEGACY_FOUNDATIONS_ORDER
        .iter()
        .map(|id| position(id))
        .collect();
    let first_legacy = *legacy_positions.iter().min().unwrap();
    let last_legacy = *legacy_positions.iter().max().unwrap();
    assert!(position(SYNTHETIC_SPECIALIST_IDS[0]) < first_legacy);
    assert!(position(SYNTHETIC_SPECIALIST_IDS[1]) > first_legacy);
    assert!(position(SYNTHETIC_SPECIALIST_IDS[1]) < last_legacy);
    assert!(position(SYNTHETIC_SPECIALIST_IDS[2]) > last_legacy);

    let definition = path(FOUNDATIONS_ID).expect("foundations path exists");
    let steps = steps_of_in(definition, catalogue);
    let ids: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
    assert_eq!(ids, LEGACY_FOUNDATIONS_ORDER);

    for specialist in SYNTHETIC_SPECIALIST_IDS {
        // A valid profiled specialist survives loading and selection. It is a
        // real pool entry, but the curated Foundations view never admits it.
        let profiled = catalogue_entry_in(catalogue, specialist)
            .and_then(|entry| entry.authoring_profile.as_ref())
            .expect("specialist has an authoring profile");
        rudiment_core::authoring::validate_profile(profiled).expect("specialist profile is valid");
        assert!(
            !ids.contains(&specialist),
            "{specialist} leaked into Foundations: {ids:?}"
        );
        // It remains a real library entry in the test catalogue, but is never
        // added to the shipped one...
        assert!(catalogue_entry_in(catalogue, specialist).is_some());
        assert!(catalogue_entry(specialist).is_none());
        // ...and equipment filtering cannot reintroduce it either, whether
        // every item or only the pad fallback is available.
        let pad_only = [Equipment::PracticePad];
        for available in [ALL_EQUIPMENT.as_slice(), pad_only.as_slice()] {
            let equipped = steps_with_equipment(definition, available, catalogue);
            assert!(
                !equipped.iter().any(|step| step.exercise_id == specialist),
                "{specialist} leaked into equipment-filtered Foundations"
            );
        }
    }

    // Completing the whole Foundations view leaves no recommendation, even
    // though the synthetic specialists exist in the same catalogue.
    let history: Vec<SessionRecord> = steps
        .iter()
        .enumerate()
        .map(|(index, step)| record(&format!("f{index}"), step.exercise_id, 99.0))
        .collect();
    assert!(
        next_recommended_step_of_in(definition, &history, &ALL_EQUIPMENT, catalogue).is_none()
    );
    let progress = progress_of_in(definition, &history, catalogue);
    assert_eq!(progress.completed_steps, progress.total_steps);
}

#[test]
fn curated_selection_resolves_synthetic_specialists_through_the_same_mechanism() {
    let catalogue = specialist_test_catalogue();
    for specialist in SYNTHETIC_SPECIALIST_IDS {
        let definition = curated_fixture("fixture-specialist", &[specialist]);
        validate_pathway_in(&definition, catalogue).expect("fixture view is valid");
        let steps = steps_of_in(&definition, catalogue);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].exercise_id, specialist);
        // The same resolution path recommends it...
        assert_eq!(
            next_recommended_step_of_in(&definition, &[], &ALL_EQUIPMENT, catalogue)
                .expect("specialist is recommended")
                .exercise_id,
            specialist
        );
        // ...and equipment filtering keeps it through the pad fallback.
        let equipped = steps_with_equipment(&definition, &[Equipment::PracticePad], catalogue);
        assert_eq!(equipped.len(), 1);
        assert_eq!(equipped[0].exercise_id, specialist);
    }

    // The actual specialist view (Syncopation) keeps all three as well.
    let syncopation = path(SYNCOPATION_ID).expect("syncopation path exists");
    let specialist_ids: Vec<&str> = steps_of_in(syncopation, catalogue)
        .iter()
        .map(|step| step.exercise_id)
        .collect();
    for specialist in SYNTHETIC_SPECIALIST_IDS {
        assert!(
            specialist_ids.contains(&specialist),
            "{specialist} missing from the specialist view: {specialist_ids:?}"
        );
    }
}

#[test]
fn curated_membership_fails_on_missing_or_duplicated_ids() {
    let mut seen = std::collections::HashSet::new();
    for exercise_id in foundations::FOUNDATIONS_ORDER {
        assert!(
            seen.insert(exercise_id),
            "duplicate Foundations curated id {exercise_id}"
        );
        assert!(
            catalogue_entry(exercise_id).is_some(),
            "missing Foundations curated id {exercise_id}"
        );
    }

    let duplicate =
        curated_fixture("fixture-duplicate", &["single-paradiddle", "single-paradiddle"]);
    let errors = validate_pathway(&duplicate).expect_err("duplicate curated id rejected");
    assert!(errors.contains(&PathwayError::DuplicateCuratedExercise {
        path_id: "fixture-duplicate",
        exercise_id: "single-paradiddle",
    }));

    let missing = curated_fixture("fixture-missing", &["not-in-the-catalogue"]);
    let errors = validate_pathway(&missing).expect_err("unknown curated id rejected");
    assert!(errors.contains(&PathwayError::UnknownCuratedExercise {
        path_id: "fixture-missing",
        exercise_id: "not-in-the-catalogue",
    }));
}

#[test]
fn a_completed_shared_exercise_keeps_identity_progress_and_next_recommendation() {
    let steps = path_steps(FOUNDATIONS_ID).expect("foundations steps");
    let shared = "single-paradiddle";
    let position = steps
        .iter()
        .position(|step| step.exercise_id == shared)
        .expect("shared exercise is in Foundations");
    let history: Vec<SessionRecord> = steps[..=position]
        .iter()
        .enumerate()
        .map(|(index, step)| record(&format!("r{index}"), step.exercise_id, 99.0))
        .collect();

    // Identity and completion are retained at the same position.
    let after = path_steps(FOUNDATIONS_ID).expect("foundations steps");
    assert_eq!(after[position].exercise_id, shared);
    assert_eq!(
        step_status(&after[position], &history),
        StepStatus::Completed
    );
    // Progress includes it and the next recommendation is the following step.
    let progress = path_progress(FOUNDATIONS_ID, &history).expect("progress");
    assert_eq!(progress.completed_steps, position + 1);
    assert_eq!(
        next_recommended_step(FOUNDATIONS_ID, &history)
            .expect("next step remains")
            .position,
        position + 1
    );
    // The same saved result completes it in the specialist pathway too.
    let syncopation = path_steps(SYNCOPATION_ID).expect("syncopation steps");
    let shared_step = syncopation
        .iter()
        .find(|step| step.exercise_id == shared)
        .expect("shared exercise is in Syncopation");
    assert_eq!(step_status(shared_step, &history), StepStatus::Completed);
}
