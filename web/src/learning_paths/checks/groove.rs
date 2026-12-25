#[test]
fn groove_view_is_tagged_pool_content_with_six_content_stages() {
    let definition = path(GROOVE_ID).expect("groove path exists");
    validate_pathway(definition).expect("committed groove view is valid");
    assert_eq!(definition.stages.len(), 6);
    let steps = path_steps(GROOVE_ID).expect("steps resolve");
    assert!(!steps.is_empty());

    // Pool membership, not a private list: every step carries the primary
    // tag and the canonical metadata/difficulty vector the pathway reads.
    for step in &steps {
        let entry = catalogue_entry(step.exercise_id).expect("catalogued");
        assert!(
            entry
                .metadata
                .skill_weight(SkillTag::Groove)
                .is_some_and(|weight| weight >= 20),
            "{} is not groove tagged",
            step.exercise_id
        );
        assert!(!entry.metadata.skill_tags.is_empty());
        assert!(entry.metadata.difficulty.is_some());
        assert!(!entry.metadata.prerequisites.is_empty());
        let tempo = entry.metadata.tempo_benchmarks;
        assert!(tempo.foundation > 0);
        assert!(tempo.foundation <= tempo.gig_ready);
        assert!(tempo.gig_ready <= tempo.stretch);
        assert!(entry.pas_number.is_none());
    }

    fn features(step: &PathStep) -> &'static rudiment_core::difficulty::DifficultyFeatures {
        &catalogue_entry(step.exercise_id)
            .expect("catalogued")
            .metadata
            .difficulty
            .as_ref()
            .expect("profiled")
            .features
    }

    // Stages are grouped by content: quarter-note backbeat, steady eighth
    // hat with the kick on the beat, kick placement variation, snare dynamics,
    // fills and multi-bar phrases, then contrasting feels.
    let by_stage = |index: usize| -> Vec<&PathStep> {
        steps
            .iter()
            .filter(|step| step.stage_index == index)
            .collect()
    };
    let backbeat = by_stage(0);
    let steady_hat = by_stage(1);
    let kick_variation = by_stage(2);
    let dynamics = by_stage(3);
    let fills = by_stage(4);
    let feels = by_stage(5);
    for stage in [
        &backbeat,
        &steady_hat,
        &kick_variation,
        &dynamics,
        &fills,
        &feels,
    ] {
        assert!(!stage.is_empty(), "every groove stage has content");
    }
    for step in &backbeat {
        assert!(
            features(step).subdivision_depth <= 1,
            "{}",
            step.exercise_id
        );
        assert!(
            features(step).simultaneous_hit_share >= 0.5,
            "{}",
            step.exercise_id
        );
    }
    for step in &steady_hat {
        assert!(
            features(step).subdivision_depth >= 2,
            "{}",
            step.exercise_id
        );
        assert!(
            features(step).offbeat_onset_share <= 0.35,
            "{}",
            step.exercise_id
        );
        assert!(features(step).limb_count <= 3, "{}", step.exercise_id);
        assert_eq!(features(step).odd_groupings, 0, "{}", step.exercise_id);
    }
    for step in &kick_variation {
        assert!(
            features(step).offbeat_onset_share >= 0.35,
            "{}",
            step.exercise_id
        );
        // Placement varies before dynamics: no accent/ghost contrast yet.
        assert!(
            features(step).accent_ghost_contrast <= 0.1,
            "{}",
            step.exercise_id
        );
        assert!(features(step).limb_count >= 3, "{}", step.exercise_id);
        assert!(
            features(step).simultaneous_hit_share >= 0.7,
            "{}",
            step.exercise_id
        );
        assert!(features(step).subdivision_depth <= 2, "{}", step.exercise_id);
    }
    for step in &dynamics {
        assert!(
            features(step).accent_ghost_contrast >= 0.2,
            "{}",
            step.exercise_id
        );
        assert!(features(step).phrase_length <= 1, "{}", step.exercise_id);
    }
    for step in &fills {
        assert!(features(step).phrase_length >= 2, "{}", step.exercise_id);
        assert_eq!(features(step).odd_groupings, 0, "{}", step.exercise_id);
    }
    for step in &feels {
        assert!(
            features(step).subdivision_depth >= 3,
            "{}",
            step.exercise_id
        );
    }

    // One principal dimension at a time: kick placement raises the offbeat
    // share over the steady-hat stage, and dynamics raise accent/ghost
    // contrast over the placement stage.
    let mean = |stage: &[&PathStep], feature: DifficultyFeature| -> f64 {
        stage
            .iter()
            .map(|step| features(step).value(feature))
            .sum::<f64>()
            / stage.len() as f64
    };
    assert!(
        mean(&kick_variation, DifficultyFeature::OffbeatOnsetShare)
            > mean(&steady_hat, DifficultyFeature::OffbeatOnsetShare)
    );
    assert!(
        mean(&dynamics, DifficultyFeature::AccentGhostContrast)
            > mean(&kick_variation, DifficultyFeature::AccentGhostContrast)
    );
    assert!(
        mean(&fills, DifficultyFeature::PhraseLength)
            > mean(&dynamics, DifficultyFeature::PhraseLength)
    );
    assert!(
        mean(&feels, DifficultyFeature::SubdivisionDepth)
            > mean(&fills, DifficultyFeature::SubdivisionDepth)
    );

    // Stage ordering follows the groove composite, with one explicit,
    // reasoned exception: fills and phrases add phrase structure and fill
    // density rather than another rise in the groove composite's per-onset
    // axes. The fills composite and calibration index still rise there, and
    // the contrasting-feels composite rises again afterwards.
    let composite_mean = |stage: &[&PathStep], skill: SkillTag| -> f64 {
        stage
            .iter()
            .map(|step| {
                f64::from(
                    catalogue_entry(step.exercise_id)
                        .unwrap()
                        .metadata
                        .difficulty
                        .as_ref()
                        .unwrap()
                        .composite(skill)
                        .score,
                )
            })
            .sum::<f64>()
            / stage.len() as f64
    };
    let means = [
        composite_mean(&backbeat, SkillTag::Groove),
        composite_mean(&steady_hat, SkillTag::Groove),
        composite_mean(&kick_variation, SkillTag::Groove),
        composite_mean(&dynamics, SkillTag::Groove),
        composite_mean(&fills, SkillTag::Groove),
        composite_mean(&feels, SkillTag::Groove),
    ];
    let exceptions: Vec<_> = definition
        .stages
        .iter()
        .map(|stage| stage.focus_exception)
        .collect();
    assert!(exceptions[4].is_some_and(|reason| !reason.trim().is_empty()));
    assert!(
        exceptions
            .iter()
            .enumerate()
            .all(|(index, reason)| index == 4 || reason.is_none()),
        "only the fills stage departs from the groove composite: {exceptions:?}"
    );
    assert!(
        means
            .windows(2)
            .enumerate()
            .all(|(index, pair)| index == 3 || pair[0] < pair[1]),
        "groove stage composites must rise except at the declared fills exception: {means:?}"
    );
    assert!(
        means[3] > means[4],
        "the exception is specifically the fills dip: {means:?}"
    );
    assert!(composite_mean(&fills, SkillTag::Fills) > composite_mean(&dynamics, SkillTag::Fills));
    assert!(means[5] > means[4], "contrasting feels rise over fills");
}

#[test]
fn kick_variation_bridge_orders_addition_then_displacement_before_moving_kick() {
    let steps = path_steps(GROOVE_ID).expect("steps resolve");
    let index = |id: &str| {
        steps
            .iter()
            .position(|step| step.exercise_id == id)
            .unwrap_or_else(|| panic!("{id} is a Groove step"))
    };
    let steady_hat = index("f15_basic_groove_eighths");
    let addition = index("g01_kick_variation_bridge");
    let displacement = index("g01_kick_variation_bridge_displaced");
    let moving_kick = index("f16_basic_groove_moving_kick");

    // Each bridge entry resolves exactly once through the real selectors.
    for id in [
        "g01_kick_variation_bridge",
        "g01_kick_variation_bridge_displaced",
    ] {
        assert_eq!(
            steps.iter().filter(|step| step.exercise_id == id).count(),
            1,
            "{id} resolves once"
        );
    }

    // The bridge follows f15 and precedes f16, with A before B even if their
    // composite scores tie.
    assert!(
        steady_hat < addition && addition < displacement && displacement < moving_kick,
        "kick bridge order: f15={steady_hat} A={addition} B={displacement} f16={moving_kick}"
    );
    assert_eq!(steps[steady_hat].stage_index, 1);
    assert_eq!(steps[addition].stage_index, 2);
    assert_eq!(steps[displacement].stage_index, 2);
    assert_eq!(steps[moving_kick].stage_index, 2);

    // The composite already rises A < B < f16; `family_order` additionally
    // keeps A and B adjacent and in authored order if their scores ever tie.
    let composite = |id: &str| {
        catalogue_entry(id)
            .expect("catalogued")
            .metadata
            .difficulty
            .as_ref()
            .expect("profiled")
            .composite(SkillTag::Groove)
            .score
    };
    assert!(composite("g01_kick_variation_bridge") < composite("g01_kick_variation_bridge_displaced"));
    assert!(
        composite("g01_kick_variation_bridge_displaced")
            < composite("f16_basic_groove_moving_kick")
    );
}

#[test]
fn kick_phrase_studies_follow_the_bridge_with_the_shorter_period_first() {
    let steps = path_steps(GROOVE_ID).expect("steps resolve");
    let index = |id: &str| {
        steps
            .iter()
            .position(|step| step.exercise_id == id)
            .unwrap_or_else(|| panic!("{id} is a Groove step"))
    };
    let displacement = index("g01_kick_variation_bridge_displaced");
    let alternating = index("g02_kick_phrase_alternating");
    let pairing = index("g02_kick_phrase_pairing");

    for id in ["g02_kick_phrase_alternating", "g02_kick_phrase_pairing"] {
        assert_eq!(
            steps.iter().filter(|step| step.exercise_id == id).count(),
            1,
            "{id} resolves once"
        );
    }
    assert!(
        displacement < alternating && alternating < pairing,
        "phrase order: bridge B={displacement} ABAB={alternating} AABB={pairing}"
    );
    assert_eq!(steps[alternating].stage_index, 2);
    assert_eq!(steps[pairing].stage_index, 2);

    // The measured phrase length doubles; the groove composite does not see
    // phrase length, so `family_order` is what keeps the shorter period first.
    let feature = |id: &str| {
        catalogue_entry(id)
            .expect("catalogued")
            .metadata
            .difficulty
            .as_ref()
            .expect("profiled")
            .features
            .phrase_length
    };
    assert_eq!(feature("g02_kick_phrase_alternating"), 2);
    assert_eq!(feature("g02_kick_phrase_pairing"), 4);
}

#[test]
fn groove_dynamics_stage_records_velocity_assessment_in_metadata() {
    let steps = path_steps(GROOVE_ID).expect("steps resolve");
    let dynamics: Vec<&PathStep> = steps.iter().filter(|step| step.stage_index == 3).collect();
    assert!(!dynamics.is_empty());
    let mut techniques = std::collections::BTreeSet::new();
    for step in &dynamics {
        let entry = catalogue_entry(step.exercise_id).expect("catalogued");
        let profile = entry
            .metadata
            .difficulty
            .as_ref()
            .expect("canonical difficulty vector");
        // Velocity assessment lives in the canonical difficulty vector,
        // not only in prose: both dynamic features are present and
        // non-zero, and they contribute to the groove composite.
        assert!(
            profile.features.velocity_spread > 0.0,
            "{}",
            step.exercise_id
        );
        assert!(
            profile.features.accent_ghost_contrast > 0.0,
            "{}",
            step.exercise_id
        );
        let contributions = profile.composite(SkillTag::Groove).contributions;
        for feature in [
            DifficultyFeature::VelocitySpread,
            DifficultyFeature::AccentGhostContrast,
        ] {
            let contribution = contributions
                .iter()
                .find(|item| item.feature == feature)
                .unwrap_or_else(|| panic!("{} lacks {feature:?}", step.exercise_id));
            assert!(contribution.weight > 0.0);
            assert!(contribution.normalized_value > 0.0);
        }
        techniques.extend(entry.metadata.technique_tags.iter().map(String::as_str));
    }
    // Both halves of the dynamic dimension are represented: accent
    // placement and ghost-note control.
    assert!(techniques.contains("accents"), "{techniques:?}");
    assert!(techniques.contains("ghost notes"), "{techniques:?}");
}

#[test]
fn ghost_groove_studies_resolve_to_the_dynamics_stage() {
    let steps = path_steps(GROOVE_ID).expect("steps resolve");
    let index = |id: &str| {
        steps
            .iter()
            .position(|step| step.exercise_id == id)
            .unwrap_or_else(|| panic!("{id} is a Groove step"))
    };
    let single = index("g03_ghost_groove_1and");
    let double = index("g03_ghost_groove_1and_3and");

    for id in ["g03_ghost_groove_1and", "g03_ghost_groove_1and_3and"] {
        assert_eq!(
            steps.iter().filter(|step| step.exercise_id == id).count(),
            1,
            "{id} resolves once"
        );
    }
    assert!(single < double, "the 8-ghost study comes before the 16-ghost one");
    assert_eq!(steps[single].stage_index, 3);
    assert_eq!(steps[double].stage_index, 3);

    // The offbeat share alone would let the kick-placement selector claim
    // these: the ghost exercises keep the steady kick but add offbeat snare
    // strokes. Their velocity contrast is what moves them to dynamics.
    // Assert both sides of the boundary: above the placement stage's 0.1
    // ceiling (so the kick branch cannot take them) and at or above the
    // dynamics stage's 0.2 floor (so they land there even without that
    // branch).
    for id in ["g03_ghost_groove_1and", "g03_ghost_groove_1and_3and"] {
        let features = &catalogue_entry(id)
            .expect("catalogued")
            .metadata
            .difficulty
            .as_ref()
            .expect("profiled")
            .features;
        assert!(
            features.offbeat_onset_share >= 0.35,
            "{id} offbeat share {:?}",
            features.offbeat_onset_share
        );
        assert!(
            features.accent_ghost_contrast > 0.1,
            "{id} contrast {:?}",
            features.accent_ghost_contrast
        );
        assert!(
            features.accent_ghost_contrast >= 0.2,
            "{id} contrast {:?}",
            features.accent_ghost_contrast
        );
    }
}

#[test]
fn groove_reuses_foundations_exercises_with_shared_mastery() {
    let exercise = path_steps(GROOVE_ID)
        .expect("groove steps")
        .into_iter()
        .map(|step| step.exercise_id)
        .find(|exercise_id| {
            path_steps(FOUNDATIONS_ID)
                .expect("foundations steps")
                .iter()
                .any(|foundation| foundation.exercise_id == *exercise_id)
        })
        .expect("expected at least one reused exercise");
    let history = vec![record("done", exercise, 99.0)];
    for path_id in [FOUNDATIONS_ID, SYNCOPATION_ID, GROOVE_ID] {
        let step = path_steps(path_id)
            .expect("steps")
            .into_iter()
            .find(|step| step.exercise_id == exercise)
            .expect("exercise is a step in every reusing path");
        assert_eq!(step_status(&step, &history), StepStatus::Completed);
    }
}

/// Normalised onset/instrument/dynamic fingerprint of a tracked MIDI asset.
fn onset_fingerprint(exercise_id: &str) -> std::collections::BTreeSet<(u64, u8, u8)> {
    let path = format!(
        "{}/public/exercises/rudiments/{}.mid",
        env!("CARGO_MANIFEST_DIR"),
        exercise_id
    );
    let bytes = std::fs::read(&path).expect("tracked built-in MIDI asset");
    let parsed = rudiment_core::parse_midi(&bytes, exercise_id, None).expect("MIDI parses");
    parsed
        .hits
        .iter()
        .map(|hit| {
            (
                (hit.beat * 1000.0).round() as u64,
                hit.instrument as u8,
                hit.velocity,
            )
        })
        .collect()
}

#[test]
fn no_groove_exercise_duplicates_a_preparatory_exercise_under_a_new_id() {
    // Every Groove exercise either reuses a preparatory ID verbatim or
    // introduces a distinct musical fingerprint. A content copy filed under a
    // new ID would split shared mastery and blur content ownership.
    let preparatory: std::collections::BTreeSet<&str> = [FOUNDATIONS_ID, PAS_ID, SYNCOPATION_ID, LIMB_INDEPENDENCE_ID]
        .into_iter()
        .flat_map(|path_id| path_steps(path_id).expect("preparatory path resolves"))
        .map(|step| step.exercise_id)
        .collect();
    let groove: Vec<&str> = path_steps(GROOVE_ID)
        .expect("groove steps")
        .into_iter()
        .map(|step| step.exercise_id)
        .collect();
    let fingerprints: std::collections::BTreeMap<&str, std::collections::BTreeSet<(u64, u8, u8)>> =
        groove
            .iter()
            .copied()
            .chain(preparatory.iter().copied())
            .map(|id| (id, onset_fingerprint(id)))
            .collect();

    for groove_id in &groove {
        for prep_id in &preparatory {
            if groove_id != prep_id {
                assert_ne!(
                    fingerprints[groove_id], fingerprints[prep_id],
                    "{groove_id} duplicates preparatory {prep_id} under a new ID"
                );
            }
        }
    }
    // Reuse is real: shared IDs appear in both the Groove view and the
    // preparatory views, rather than being re-authored under new IDs.
    assert!(
        groove.iter().any(|id| preparatory.contains(id)),
        "Groove reuses preparatory IDs"
    );
    // In particular, none of the new fill and contrasting-feel exercises
    // belong to the preparatory limb-independence path.
    let limb: std::collections::BTreeSet<&str> = path_steps(LIMB_INDEPENDENCE_ID)
        .expect("limb steps")
        .into_iter()
        .map(|step| step.exercise_id)
        .collect();
    for id in [
        "g04_fill_transition_1bar",
        "g04_transition_two_bar_phrase",
        "g05_sixteenth_funk_groove",
        "g05_shuffle_groove_jazz",
    ] {
        assert!(!limb.contains(id), "{id} is groove application, not a drill");
    }
}

#[test]
fn new_groove_exercises_share_mastery_with_syncopation() {
    for exercise in [
        "g04_fill_transition_1bar",
        "g04_transition_two_bar_phrase",
        "g05_sixteenth_funk_groove",
        "g05_shuffle_groove_jazz",
    ] {
        let history = vec![record("done", exercise, 99.0)];
        for path_id in [SYNCOPATION_ID, GROOVE_ID] {
            let step = path_steps(path_id)
                .expect("steps")
                .into_iter()
                .find(|step| step.exercise_id == exercise)
                .unwrap_or_else(|| panic!("{exercise} is a {path_id} step"));
            assert_eq!(step_status(&step, &history), StepStatus::Completed);
        }
    }
}
