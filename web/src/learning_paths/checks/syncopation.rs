use super::syncopation::{OnBeatReadingClass, classify_on_beat_reading};
use rudiment_core::difficulty::DifficultyFeatures;

#[test]
fn syncopation_view_is_tagged_metadata_with_content_grouped_stages() {
    let definition = path(SYNCOPATION_ID).expect("syncopation pathway exists");
    let stage_ids: Vec<&str> = definition.stages.iter().map(|stage| stage.id).collect();
    assert_eq!(
        stage_ids,
        [
            "syncopation-on-beat-omissions",
            "syncopation-strong-beat-omissions",
            "syncopation-sparse-offbeats",
            "syncopation-offbeats",
            "syncopation-rests",
            "syncopation-displacement",
            "syncopation-sixteenths",
            "syncopation-mixed-phrases",
            "syncopation-kit-voices"
        ]
    );
    let steps = path_steps(SYNCOPATION_ID).expect("steps resolve");
    assert!(!steps.is_empty());
    assert!(steps.iter().all(|step| step.stage_index < 9));

    let features = |step: &PathStep| {
        &catalogue_entry(step.exercise_id)
            .expect("catalogued")
            .metadata
            .difficulty
            .as_ref()
            .expect("difficulty features")
            .features
    };

    // Every member trains syncopation, and the *view* is ordered by that
    // skill's composite (the pool's metadata, not a private list). Stage
    // grouping regroups the view, so order is asserted before grouping.
    for step in &steps {
        let entry = catalogue_entry(step.exercise_id).expect("catalogued");
        assert!(
            entry
                .metadata
                .skill_weight(SkillTag::Syncopation)
                .is_some_and(|weight| weight >= 20),
            "{} does not train syncopation",
            step.exercise_id
        );
    }
    let view_scores: Vec<u8> = view_entries(&definition.view)
        .iter()
        .map(|entry| composite_key(entry, SkillTag::Syncopation).1)
        .collect();
    assert!(
        view_scores.windows(2).all(|window| window[0] <= window[1]),
        "{view_scores:?}"
    );

    let stage = |index: usize| -> Vec<&PathStep> {
        steps
            .iter()
            .filter(|step| step.stage_index == index)
            .collect()
    };
    // Stage 0: on-beat quarter reading with weak-beat omissions. The authored
    // entries resolve here in reading order, and none is a continuous quarter
    // pulse (f01) or a generic groove. `s02_strong_beat_omission` shares this
    // stage because its measured features are identical to S01's placement
    // entry: both have the same attack count per bar and no omitted downbeat.
    let on_beat = stage(0);
    assert_eq!(
        on_beat
            .iter()
            .map(|step| step.exercise_id)
            .collect::<Vec<_>>(),
        [
            "s01_on_beat_omission",
            "s01_on_beat_omission_placement",
            "s02_strong_beat_omission"
        ]
    );
    for step in &on_beat {
        let features = features(step);
        assert_eq!(features.offbeat_onset_share, 0.0, "{}", step.exercise_id);
        assert_eq!(features.omitted_downbeat_share, 0.0, "{}", step.exercise_id);
        assert!(features.density < 2.0, "{}", step.exercise_id);
        assert!(features.limb_count <= 2, "{}", step.exercise_id);
        assert!(features.pattern_entropy >= 1.0, "{}", step.exercise_id);
        assert_eq!(
            classify_on_beat_reading(features),
            Some(OnBeatReadingClass::WeakBeatOmission),
            "{}",
            step.exercise_id
        );
    }

    // Stage 1: one strong-beat omission. The single silent bar downbeat is
    // intentional, the entry is not a PAS rudiment, and it is not selected by
    // requiring half the bars to omit beat 1.
    let strong = stage(1);
    assert_eq!(
        strong
            .iter()
            .map(|step| step.exercise_id)
            .collect::<Vec<_>>(),
        ["s02_downbeat_omission"]
    );
    for step in &strong {
        let features = features(step);
        assert!(step.pas_number.is_none(), "{}", step.exercise_id);
        assert_eq!(features.offbeat_onset_share, 0.0, "{}", step.exercise_id);
        assert!(
            features.omitted_downbeat_share > 0.0
                && features.omitted_downbeat_share < 0.5,
            "{} omits one downbeat, not half the bars: {}",
            step.exercise_id,
            features.omitted_downbeat_share
        );
        assert!(features.density < 2.0, "{}", step.exercise_id);
        assert!(features.limb_count <= 2, "{}", step.exercise_id);
        assert_eq!(
            classify_on_beat_reading(features),
            Some(OnBeatReadingClass::StrongBeatOmission),
            "{}",
            step.exercise_id
        );
    }

    // Stage 2: the first isolated offbeats. Two eighth offbeats sit in
    // separate bars while the quarter pulse stays the anchor, so the offbeat
    // share stays below the dense stage's 0.5 floor. The S04 displacement
    // pair follows #571 B: A delays one quarter to its adjacent eighth, B
    // delays a second quarter in a distinct bar. The assessment is excluded
    // from the teaching view.
    let sparse = stage(2);
    assert_eq!(
        sparse
            .iter()
            .map(|step| step.exercise_id)
            .collect::<Vec<_>>(),
        [
            "s03_isolated_offbeat",
            "s03_isolated_offbeat_placement",
            "s04_eighth_displacement",
            "s04_eighth_displacement_placement"
        ]
    );
    for step in &sparse {
        let features = features(step);
        assert!(
            features.offbeat_onset_share > 0.0 && features.offbeat_onset_share <= 0.5,
            "{} must stay below the dense offbeat floor, got {}",
            step.exercise_id,
            features.offbeat_onset_share
        );
        assert_eq!(features.omitted_downbeat_share, 0.0, "{}", step.exercise_id);
        assert_eq!(features.displaced_accent_share, 0.0, "{}", step.exercise_id);
        assert!(features.subdivision_depth <= 2, "{}", step.exercise_id);
        assert!(features.limb_count <= 2, "{}", step.exercise_id);
        assert!(features.density <= 2.0, "{}", step.exercise_id);
        assert_eq!(
            classify_on_beat_reading(features),
            Some(OnBeatReadingClass::SparseOffbeat),
            "{}",
            step.exercise_id
        );
    }
    // The two displacement studies really add offbeats: A has three and B four
    // eighth positions, and the assessment never enters this stage.
    let offbeat_share = |id: &str| {
        let step = steps
            .iter()
            .find(|step| step.exercise_id == id)
            .unwrap_or_else(|| panic!("{id} is a pathway step"));
        features(step).offbeat_onset_share
    };
    assert_eq!(offbeat_share("s04_eighth_displacement"), 0.1875);
    assert_eq!(offbeat_share("s04_eighth_displacement_placement"), 0.25);
    assert!(
        !steps
            .iter()
            .any(|step| step.exercise_id == "s04_eighth_displacement_assessment"),
        "assessment material stays out of the teaching pathway"
    );

    // Stage 3: offbeat onsets read against the still-present on-beat
    // pulse, with no rest or displacement content yet.
    let offbeats = stage(3);
    assert!(!offbeats.is_empty());
    for step in &offbeats {
        let features = features(step);
        assert!(
            features.offbeat_onset_share >= 0.5 && features.offbeat_onset_share <= 0.8,
            "{} must mix on-beat and offbeat onsets, got {}",
            step.exercise_id,
            features.offbeat_onset_share
        );
        assert_eq!(features.omitted_downbeat_share, 0.0, "{}", step.exercise_id);
        assert_eq!(features.displaced_accent_share, 0.0, "{}", step.exercise_id);
        assert!(features.subdivision_depth <= 4, "{}", step.exercise_id);
        assert!(features.limb_count <= 2, "{}", step.exercise_id);
    }

    // Stage 4: the rest/omitted-downbeat content the non-PAS pool lacks,
    // supplied by pinned PAS rudiments.
    let rests = stage(4);
    assert!(!rests.is_empty(), "the rests stage must not be empty");
    for step in &rests {
        let features = features(step);
        assert!(
            features.omitted_downbeat_share >= 0.5,
            "{} is in the rests stage without omitted downbeats",
            step.exercise_id
        );
        assert_eq!(features.displaced_accent_share, 0.0, "{}", step.exercise_id);
        assert!(features.limb_count <= 2, "{}", step.exercise_id);
    }
    let rest_ids: Vec<&str> = rests.iter().map(|step| step.exercise_id).collect();
    assert!(rest_ids.contains(&"pas32_single_drag_tap"), "{rest_ids:?}");
    assert!(rest_ids.contains(&"pas34_lesson_25"), "{rest_ids:?}");

    // Stage 5: accent displacement fundamentals on two hands.
    let displacement = stage(5);
    assert!(!displacement.is_empty());
    for step in &displacement {
        let features = features(step);
        assert!(
            features.displaced_accent_share >= 0.5,
            "{} is in the displacement stage without displaced accents",
            step.exercise_id
        );
        assert_eq!(features.omitted_downbeat_share, 0.0, "{}", step.exercise_id);
    }
    let displacement_ids: Vec<&str> = displacement.iter().map(|step| step.exercise_id).collect();
    assert!(
        displacement_ids.contains(&"f11_accent_displacement_eighths"),
        "{displacement_ids:?}"
    );
    assert!(
        displacement_ids.contains(&"f12_accent_displacement_sixteenths"),
        "{displacement_ids:?}"
    );

    // Stage 6: sixteenth-note placements on two hands.
    let sixteenths = stage(6);
    assert!(!sixteenths.is_empty());
    for step in &sixteenths {
        let features = features(step);
        assert!(
            features.subdivision_depth >= 6,
            "{} is in the sixteenth stage below sixteenth depth",
            step.exercise_id
        );
        assert!(features.limb_count <= 2, "{}", step.exercise_id);
    }

    // Stage 7: mixed phrases combining rests with displaced accents.
    let mixed = stage(7);
    assert!(!mixed.is_empty());
    for step in &mixed {
        let features = features(step);
        assert!(
            features.omitted_downbeat_share >= 0.5,
            "{} is in the mixed stage without omitted downbeats",
            step.exercise_id
        );
        assert!(features.limb_count <= 2, "{}", step.exercise_id);
    }

    // Stage 8: transfer to kit voices, which adds limbs and reuses the
    // groove fundamentals rather than duplicating them under new IDs.
    let kit = stage(8);
    assert!(!kit.is_empty());
    for step in &kit {
        assert!(
            features(step).limb_count >= 3,
            "{} is in the kit stage without a third limb",
            step.exercise_id
        );
    }
    let kit_ids: Vec<&str> = kit.iter().map(|step| step.exercise_id).collect();
    for reused in [
        "f14_basic_groove_quarters",
        "f15_basic_groove_eighths",
        "f16_basic_groove_moving_kick",
        "f17_groove_and_fill",
    ] {
        assert!(kit_ids.contains(&reused), "{reused}: {kit_ids:?}");
    }
}

#[test]
fn syncopation_later_stages_exceed_the_earlier_stages() {
    let definition = path(SYNCOPATION_ID).expect("syncopation pathway exists");
    let steps = steps_of(definition);
    let stage_mean = |index: usize| -> f64 {
        let scores: Vec<f64> = steps
            .iter()
            .filter(|step| step.stage_index == index)
            .filter_map(|step| {
                let profile = catalogue_entry(step.exercise_id)?
                    .metadata
                    .difficulty
                    .as_ref()?;
                Some(f64::from(profile.composite(SkillTag::Syncopation).score))
            })
            .collect();
        assert!(!scores.is_empty(), "stage {index} has no scored steps");
        scores.iter().sum::<f64>() / scores.len() as f64
    };
    let early_max = (0..5).map(stage_mean).fold(0.0, f64::max);
    for index in 5..8 {
        let stage = &definition.stages[index];
        let mean = stage_mean(index);
        assert!(
            mean > early_max || stage.focus_exception.is_some(),
            "{} composite {mean} does not exceed the earlier stages' {early_max}",
            stage.id
        );
        if let Some(reason) = stage.focus_exception {
            assert!(!reason.trim().is_empty(), "{} exception is empty", stage.id);
        }
    }
    // Even with the documented kit-transfer dip, the second half is
    // harder overall than the first.
    let half = |range: std::ops::Range<usize>| -> f64 {
        let values: Vec<f64> = range.map(stage_mean).collect();
        values.iter().sum::<f64>() / values.len() as f64
    };
    assert!(
        half(5..8) > half(0..5),
        "the later stages must exceed the earlier stages overall"
    );
}

#[test]
fn syncopation_display_order_defers_to_prerequisite_gating() {
    let definition = path(SYNCOPATION_ID).expect("syncopation pathway exists");
    // f13 is displayed in the offbeat stage but requires f12, which is
    // grouped later under displacement. The recommendation must not offer
    // f13 until its prerequisite is mastered.
    let history = vec![record("done", "single-paradiddle", 99.0)];
    let next = next_recommended_step_of(definition, &history, &ALL_EQUIPMENT)
        .expect("an incomplete step remains");
    assert_ne!(next.exercise_id, "f13_accent_ghost_control");
    assert_eq!(next.exercise_id, "pas16_single_paradiddle");

    let history = vec![
        record("done", "single-paradiddle", 99.0),
        record("prereq", "f12_accent_displacement_sixteenths", 99.0),
    ];
    let next = next_recommended_step_of(definition, &history, &ALL_EQUIPMENT)
        .expect("an incomplete step remains");
    assert_eq!(next.exercise_id, "f13_accent_ghost_control");
}

#[test]
fn syncopation_reuses_foundations_exercises_with_shared_mastery() {
    // Commit-time reuse, not a fixture: the syncopation view shares
    // exercises with Foundations, so one saved result completes them in
    // both pathways.
    let reused: Vec<&str> = path_steps(SYNCOPATION_ID)
        .expect("syncopation steps")
        .iter()
        .map(|step| step.exercise_id)
        .filter(|exercise_id| {
            path_steps(FOUNDATIONS_ID)
                .expect("foundations steps")
                .iter()
                .any(|foundation| foundation.exercise_id == *exercise_id)
        })
        .collect();
    assert!(!reused.is_empty(), "expected at least one reused exercise");
    let exercise = reused[0];
    // Prerequisites of the reused exercise are satisfied by its own
    // prerequisites, or none are required.
    let history = vec![record("done", exercise, 99.0)];
    for path_id in [FOUNDATIONS_ID, SYNCOPATION_ID] {
        let step = path_steps(path_id)
            .expect("steps")
            .into_iter()
            .find(|step| step.exercise_id == exercise)
            .expect("exercise is a step in both paths");
        assert_eq!(step_status(&step, &history), StepStatus::Completed);
    }

    // Pinned syncopation entries are reused from PAS 40, so the same
    // shared-mastery rule must hold there too.
    let pas_reused: Option<&str> = path_steps(SYNCOPATION_ID)
        .expect("syncopation steps")
        .iter()
        .map(|step| step.exercise_id)
        .find(|exercise_id| {
            path_steps(PAS_ID)
                .expect("pas steps")
                .iter()
                .any(|pas| pas.exercise_id == *exercise_id)
        });
    let pas_exercise = pas_reused.expect("expected at least one PAS-reused exercise");
    let history = vec![record("pas-done", pas_exercise, 99.0)];
    for path_id in [PAS_ID, SYNCOPATION_ID] {
        let step = path_steps(path_id)
            .expect("steps")
            .into_iter()
            .find(|step| step.exercise_id == pas_exercise)
            .expect("exercise is a step in both paths");
        assert_eq!(step_status(&step, &history), StepStatus::Completed);
    }
}

#[test]
fn on_beat_reading_classes_are_ordered_and_extensible() {
    // The declared order is complete and monotonic: adding a class appends it
    // rather than renumbering the existing ones.
    let ranks: Vec<usize> = OnBeatReadingClass::ORDERED
        .iter()
        .map(|class| class.rank())
        .collect();
    assert_eq!(
        ranks,
        (0..OnBeatReadingClass::ORDERED.len()).collect::<Vec<_>>()
    );
    assert_eq!(
        OnBeatReadingClass::ORDERED,
        [
            OnBeatReadingClass::WeakBeatOmission,
            OnBeatReadingClass::StrongBeatOmission,
            OnBeatReadingClass::SparseOffbeat,
        ]
    );

    let features = |offbeat: f64, omitted: f64, density: f64, limbs: u8| DifficultyFeatures {
        offbeat_onset_share: offbeat,
        omitted_downbeat_share: omitted,
        density,
        limb_count: limbs,
        ..DifficultyFeatures::default()
    };

    // Weak-omission entries (S01, and S02's beat-3 placement which has no
    // omitted downbeat) resolve on the first branch: no later class has to
    // exist for them to be classified.
    assert_eq!(
        classify_on_beat_reading(&features(0.0, 0.0, 1.75, 2)),
        Some(OnBeatReadingClass::WeakBeatOmission)
    );
    assert!(OnBeatReadingClass::ORDERED
        .contains(&OnBeatReadingClass::WeakBeatOmission));
    // A continuous quarter pulse (f01) and a generic groove are not on-beat
    // omission reading.
    assert_eq!(classify_on_beat_reading(&features(0.0, 0.0, 2.0, 2)), None);
    assert_eq!(classify_on_beat_reading(&features(0.0, 0.0, 4.0, 3)), None);
    // Later classes already have a place in the order without a stage yet.
    assert_eq!(
        classify_on_beat_reading(&features(0.0, 0.5, 1.0, 2)),
        Some(OnBeatReadingClass::StrongBeatOmission)
    );
    assert_eq!(
        classify_on_beat_reading(&features(0.25, 0.0, 1.0, 2)),
        Some(OnBeatReadingClass::SparseOffbeat)
    );
    // Dense offbeat material belongs to the existing offbeat stage, not to the
    // sparse-offbeat class.
    assert_eq!(classify_on_beat_reading(&features(0.75, 0.0, 1.0, 2)), None);

    // The S03 fixtures resolve as sparse offbeats with and without the
    // strong-omission family present: classification depends on this
    // exercise's own features, not on a sibling branch.
    let s03 = features(0.125, 0.0, 2.0, 2);
    assert_eq!(
        classify_on_beat_reading(&s03),
        Some(OnBeatReadingClass::SparseOffbeat)
    );
    let strong_omission = features(0.0, 0.25, 1.75, 2);
    assert_eq!(
        classify_on_beat_reading(&strong_omission),
        Some(OnBeatReadingClass::StrongBeatOmission)
    );
    assert_eq!(
        classify_on_beat_reading(&s03),
        Some(OnBeatReadingClass::SparseOffbeat)
    );
    // An offbeat entry is never relabelled as an omission, even when a
    // strong-beat silence also measures above zero.
    assert_eq!(
        classify_on_beat_reading(&features(0.125, 0.25, 2.0, 2)),
        Some(OnBeatReadingClass::SparseOffbeat)
    );
}
