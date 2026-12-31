#[test]
fn pas_view_preserves_the_legacy_stage_membership_and_order() {
    let steps = path_steps(PAS_ID).expect("steps resolve");
    let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
    assert_eq!(resolved, legacy_pas_order());
    let indices: Vec<usize> = steps.iter().map(|step| step.stage_index).collect();
    assert!(indices.windows(2).all(|window| window[0] <= window[1]));
    for step in &steps {
        let band = catalogue_entry(step.exercise_id).unwrap().difficulty;
        let expected = match band {
            Difficulty::Beginner => 0,
            Difficulty::Intermediate => 1,
            Difficulty::Advanced => 2,
        };
        assert_eq!(step.stage_index, expected);
    }
}

#[test]
fn pas_path_contains_exactly_40_rudiments_in_the_manifest_learning_order() {
    let definition = path(PAS_ID).expect("PAS path exists");
    assert_eq!(definition.title, "PAS 40");
    let steps = path_steps(PAS_ID).expect("steps resolve");
    assert_eq!(steps.len(), 40, "exactly 40 PAS rudiments");
    assert!(steps.iter().all(|step| step.pas_number.is_some()));

    // Direct comparison against the manifest learning order.
    let mut manifest: Vec<(u32, u32)> = builtin_catalogue()
        .iter()
        .filter_map(|entry| {
            entry
                .pas_number
                .zip(entry.pas_learning_order)
                .map(|(pas_number, learning_order)| (learning_order, pas_number))
        })
        .collect();
    manifest.sort_unstable();
    let manifest_numbers: Vec<u32> = manifest
        .into_iter()
        .map(|(_, pas_number)| pas_number)
        .collect();
    assert_eq!(
        steps
            .iter()
            .map(|step| step.pas_number.unwrap())
            .collect::<Vec<_>>(),
        manifest_numbers,
        "path follows pas_learning_order, not PAS numeric order"
    );
    // Official numbering is preserved: every PAS number 1..=40 appears.
    let numbers: std::collections::HashSet<u32> =
        steps.iter().filter_map(|step| step.pas_number).collect();
    assert_eq!(numbers.len(), 40);
    for pas_number in 1..=40u32 {
        assert!(numbers.contains(&pas_number), "missing PAS {pas_number}");
    }
    // Stages group beginner, intermediate and advanced entries.
    assert_eq!(definition.stages.len(), 3);
    assert_eq!(
        definition
            .stages
            .iter()
            .map(|stage| stage.id)
            .collect::<Vec<_>>(),
        ["pas-beginner", "pas-intermediate", "pas-advanced"]
    );
    // Golden stage split: 3 beginner, 15 intermediate, 22 advanced.
    let stage_counts: Vec<usize> = (0..3)
        .map(|index| steps.iter().filter(|step| step.stage_index == index).count())
        .collect();
    assert_eq!(stage_counts, [3, 15, 22]);
    for (stage_index, difficulty) in [
        Difficulty::Beginner,
        Difficulty::Intermediate,
        Difficulty::Advanced,
    ]
    .iter()
    .enumerate()
    {
        let stage_steps: Vec<&PathStep> = steps
            .iter()
            .filter(|step| step.stage_index == stage_index)
            .collect();
        assert!(!stage_steps.is_empty());
        for step in stage_steps {
            assert_eq!(
                catalogue_entry(step.exercise_id).unwrap().difficulty,
                *difficulty
            );
        }
    }
}

#[test]
fn pas_history_counts_from_the_existing_launch_flows() {
    // A saved PAS performance recorded through any launch flow keys to the
    // manifest's stable ID.
    let history = vec![
        record("r1", "pas01_single_stroke_roll", 99.0),
        record("r2", "pas04_multiple_bounce_roll", 99.0),
        record("r3", "pas06_double_stroke_open_roll", 99.0),
    ];
    let pas_progress = path_progress(PAS_ID, &history).unwrap();
    assert_eq!(pas_progress.completed_steps, 2);
    assert_eq!(pas_progress.total_steps, 39);
    assert_eq!(pas_progress.percent, 100.0 * 2.0 / 39.0);
    assert_eq!(
        next_recommended_step(PAS_ID, &history).unwrap().exercise_id,
        "pas16_single_paradiddle",
        "the first not-yet-3-star step in learning order is recommended"
    );
}
