use super::{
    FeatureBound, GROOVE_ID, LearningPathDefinition, LearningStageDefinition, OrderingRule,
    PoolView, SelectionRule, SkillTag, StageSelector, WeightedSkillTag,
};
use rudiment_core::difficulty::DifficultyFeature;

/// Content bounds for the groove backbeat stage: the quarter-note hi-hat
/// foundation, where kick, snare and hat state the backbeat together. Eighth
/// subdivisions belong to the steady-hi-hat stage.
static GROOVE_BACKBEAT_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 1.0),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.5),
];

/// Content bounds for the groove steady-hi-hat stage: a continuous eighth-note
/// hat while the kick stays on the beat. The offbeat bound keeps the moving-kick
/// exercises in the next stage; the limb bound keeps the four-limb capstones
/// later still.
static GROOVE_STEADY_HAT_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::SubdivisionDepth, 2.0),
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.35),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_most(DifficultyFeature::OddGroupings, 0.0),
];

/// Content bounds for the groove kick-placement stage: the kick leaves the
/// downbeat while the hat keeps moving, read across three limbs. Dynamic
/// accents are deliberately excluded here so this stage varies placement
/// only; accent and ghost contrast is the next stage's principal dimension.
/// The coincident-hat and straight-eighth bounds keep fill bars and sixteenth
/// or triplet feels out of this stage: they drop hat coincidences or change the
/// subdivision, which belong to stages 5 and 6.
static GROOVE_KICK_VARIATION_BOUNDS: [FeatureBound; 5] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.35),
    FeatureBound::at_most(DifficultyFeature::AccentGhostContrast, 0.1),
    FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.7),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 2.0),
];

/// Content bounds for the groove dynamics stage: authored accent/ghost
/// contrast inside a one-bar groove. This is the stage where MIDI velocity is
/// assessed, and the canonical difficulty vector records that position through
/// `accent-ghost-contrast` and `velocity-spread`. Multi-bar fills and longer
/// phrases apply the same dynamic vocabulary over a phrase structure and are
/// claimed by the fills stage instead.
static GROOVE_DYNAMICS_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_least(DifficultyFeature::AccentGhostContrast, 0.2),
    FeatureBound::at_most(DifficultyFeature::PhraseLength, 1.0),
];

/// Content bounds for the fills and multi-bar phrases stage: straight-grid
/// material whose phrase extends beyond one bar. Odd groupings (shuffle and
/// advanced triplet/sextuplet material) are left to the contrasting-feels
/// stage.
static GROOVE_FILLS_AND_PHRASES_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_least(DifficultyFeature::PhraseLength, 2.0),
    FeatureBound::at_most(DifficultyFeature::OddGroupings, 0.0),
];

/// Content bounds for the contrasting-feels stage: sixteenth and triplet
/// subdivisions, including the four-limb advanced concert capstone.
static GROOVE_CONTRASTING_FEELS_BOUNDS: [FeatureBound; 1] = [FeatureBound::at_least(
    DifficultyFeature::SubdivisionDepth,
    3.0,
)];

/// The Groove pathway (issues #478, #479 and #480).
///
/// Groove is musical application, not a preparatory drill: it consumes
/// prerequisites from the limb-independence and syncopation paths. It is a
/// metadata view over the shared pool, so one saved result completes an
/// exercise in Groove, Foundations and Syncopation alike. Membership is the
/// weighted `groove` tag, ordering is that skill's composite, and stages are
/// grouped by content, each adding one principal dimension:
///
/// 1. the quarter-note backbeat foundation, where the limbs state the pulse
///    together;
/// 2. the steady eighth-note hi-hat while the kick stays on the beat;
/// 3. kick placement variation across three limbs, without dynamic accents;
/// 4. snare dynamics: accents and ghost notes, where velocity is assessed;
/// 5. fills and multi-bar phrases that resolve into the groove without losing
///    the pulse;
/// 6. contrasting feels: straight sixteenths, triplet shuffle and the advanced
///    four-limb concert capstone, distinguished by canonical `styles:*` tags.
///
/// The accent/ghost control exercise keeps its rudiment/syncopation ownership
/// and gains a weighted `groove` tag rather than being duplicated under a new
/// ID; the fill exercise and the advanced warm-up are reused rather than
/// excluded, so fill vocabulary and four-limb accents join the later stages.
pub(super) fn groove_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: GROOVE_ID,
        title: "Groove",
        description: "Backbeat foundation, steady hi-hat, kick placement, snare dynamics, \
             fills and phrases, and contrasting feels applied over the shared exercise pool.",
        view: PoolView {
            selection: SelectionRule::non_pas()
                .requiring(WeightedSkillTag::new(SkillTag::Groove, 20)),
            ordering: OrderingRule::Composite(SkillTag::Groove),
            pins: Vec::new(),
            excludes: Vec::new(),
            // Authored families keep their progression order even when the
            // groove composite scores an extended variant backwards: the kick
            // family keeps G01 A, G01 B, then the two G02 phrase studies; the
            // ghost family keeps the 8-ghost study before the 16-ghost one;
            // the fill family keeps the one-bar fill before the two-bar
            // transition; the contrasting-feel family keeps straight sixteenths
            // before triplet shuffle and the advanced warm-up capstone last.
            family_order: vec![
                &[
                    "g01_kick_variation_bridge",
                    "g01_kick_variation_bridge_displaced",
                    "g02_kick_phrase_alternating",
                    "g02_kick_phrase_pairing",
                    "g03_ghost_groove_1and",
                    "g03_ghost_groove_1and_3and",
                ],
                &["g04_fill_transition_1bar", "g04_transition_two_bar_phrase"],
                &[
                    "g05_sixteenth_funk_groove",
                    "g05_shuffle_groove_jazz",
                    "w12_advanced_warmup",
                ],
            ],
            curated_order: Vec::new(),
            stage_programme: None,
        },
        stages: vec![
            LearningStageDefinition {
                id: "groove-backbeat",
                title: "Backbeat foundation",
                selector: StageSelector::Features(&GROOVE_BACKBEAT_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "groove-steady-hat",
                title: "Steady hi-hat",
                selector: StageSelector::Features(&GROOVE_STEADY_HAT_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "groove-kick-variation",
                title: "Kick placement variation",
                selector: StageSelector::Features(&GROOVE_KICK_VARIATION_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "groove-dynamics",
                title: "Snare accents and ghost notes",
                selector: StageSelector::Features(&GROOVE_DYNAMICS_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "groove-fills-and-phrases",
                title: "Fills and multi-bar phrases",
                selector: StageSelector::Features(&GROOVE_FILLS_AND_PHRASES_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: Some(
                    "Fills and multi-bar phrases add phrase structure and fill density \
                     rather than another rise in the groove composite's per-onset density \
                     and dynamic axes; their fills composite and calibration index rise.",
                ),
            },
            LearningStageDefinition {
                id: "groove-contrasting-feels",
                title: "Contrasting feels",
                selector: StageSelector::Features(&GROOVE_CONTRASTING_FEELS_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning_paths::{catalogue_entry, path_steps, steps_of};

    const GHOST_STUDIES: [&str; 2] = ["g03_ghost_groove_1and", "g03_ghost_groove_1and_3and"];
    const FILL_STUDIES: [&str; 2] = ["g04_fill_transition_1bar", "g04_transition_two_bar_phrase"];
    const FEEL_STUDIES: [&str; 2] = ["g05_sixteenth_funk_groove", "g05_shuffle_groove_jazz"];

    fn ghost_stage_ids(stages: Vec<LearningStageDefinition>) -> Vec<(&'static str, String)> {
        let definition = LearningPathDefinition {
            stages,
            ..groove_definition()
        };
        let steps = steps_of(&definition);
        GHOST_STUDIES
            .into_iter()
            .map(|id| {
                let step = steps
                    .iter()
                    .find(|step| step.exercise_id == id)
                    .unwrap_or_else(|| panic!("{id} resolves"));
                (id, step.stage_id.to_string())
            })
            .collect()
    }

    #[test]
    fn ghost_studies_land_in_dynamics_with_and_without_the_kick_branch() {
        let expected: Vec<(&str, String)> = GHOST_STUDIES
            .into_iter()
            .map(|id| (id, "groove-dynamics".to_string()))
            .collect();

        // The real pathway: the kick-placement stage is present but cannot
        // claim the ghosts because their dynamic contrast exceeds its 0.1
        // ceiling.
        assert_eq!(ghost_stage_ids(groove_definition().stages), expected);

        // Without the kick branch entirely, the dynamics bound still claims
        // both studies, so their placement does not depend on that branch.
        let without_kick: Vec<LearningStageDefinition> = groove_definition()
            .stages
            .into_iter()
            .filter(|stage| stage.id != "groove-kick-variation")
            .collect();
        assert_eq!(ghost_stage_ids(without_kick), expected);
    }

    #[test]
    fn fills_and_feels_families_keep_their_authored_order_within_their_stages() {
        let steps = path_steps(GROOVE_ID).expect("groove steps");
        let index = |id: &str| {
            steps
                .iter()
                .position(|step| step.exercise_id == id)
                .unwrap_or_else(|| panic!("{id} is a Groove step"))
        };
        let features = |id: &str| {
            catalogue_entry(id)
                .expect("catalogued")
                .metadata
                .difficulty
                .as_ref()
                .expect("profiled")
                .features
                .clone()
        };

        // The fills composite rises from B to A even though the groove
        // composite ranks the two-bar transition ahead of the one-bar fill.
        assert!(
            features("g04_fill_transition_1bar").phrase_length
                < features("g04_transition_two_bar_phrase").phrase_length
        );
        assert!(index("g04_fill_transition_1bar") < index("g04_transition_two_bar_phrase"));
        assert_eq!(
            steps[index("g04_fill_transition_1bar")].stage_id,
            "groove-fills-and-phrases"
        );
        assert_eq!(
            steps[index("g04_transition_two_bar_phrase")].stage_id,
            "groove-fills-and-phrases"
        );
        assert_eq!(
            FILL_STUDIES.map(index),
            [
                index("g04_fill_transition_1bar"),
                index("g04_transition_two_bar_phrase")
            ]
        );

        // Straight sixteenths precede triplet shuffle, and the four-limb
        // advanced warm-up remains the capstone of the contrasting-feels stage.
        assert!(index("g05_sixteenth_funk_groove") < index("g05_shuffle_groove_jazz"));
        assert!(index("g05_shuffle_groove_jazz") < index("w12_advanced_warmup"));
        for id in FEEL_STUDIES
            .into_iter()
            .chain(std::iter::once("w12_advanced_warmup"))
        {
            assert_eq!(
                steps[index(id)].stage_id,
                "groove-contrasting-feels",
                "{id}"
            );
        }
        assert!(
            features("g05_shuffle_groove_jazz").odd_groupings >= 1,
            "the shuffle uses the triplet grid"
        );
    }

    #[test]
    fn contrasting_feels_stage_uses_canonical_style_tags() {
        use rudiment_core::metadata::StyleTag;
        let entries: Vec<_> = FEEL_STUDIES
            .into_iter()
            .map(|id| catalogue_entry(id).expect("catalogued"))
            .collect();
        assert_eq!(entries[0].metadata.style_tags, vec![StyleTag::Funk]);
        assert_eq!(entries[1].metadata.style_tags, vec![StyleTag::Jazz]);
        // The straight-eighth foundation keeps its rock/funk idiom, so the
        // triplet shuffle's jazz tag supplies a genuine contrast.
        let foundation = catalogue_entry("f15_basic_groove_eighths").expect("catalogued");
        assert!(foundation.metadata.style_tags.contains(&StyleTag::Rock));
        assert!(!entries[1].metadata.style_tags.contains(&StyleTag::Rock));
    }

    #[test]
    fn fills_stage_declared_exception_matches_the_fills_composite_rise() {
        let definition = groove_definition();
        let fills_stage = definition
            .stages
            .iter()
            .find(|stage| stage.id == "groove-fills-and-phrases")
            .expect("fills stage");
        assert!(
            fills_stage
                .focus_exception
                .is_some_and(|reason| reason.contains("fills composite")),
            "the groove-composite dip must be explained explicitly"
        );
        let steps = steps_of(&definition);
        let mean = |stage_id: &str, skill: SkillTag| -> f64 {
            let profiles: Vec<_> = steps
                .iter()
                .filter(|step| step.stage_id == stage_id)
                .filter_map(|step| {
                    catalogue_entry(step.exercise_id)?
                        .metadata
                        .difficulty
                        .as_ref()
                })
                .collect();
            assert!(!profiles.is_empty());
            profiles
                .iter()
                .map(|profile| f64::from(profile.composite(skill).score))
                .sum::<f64>()
                / profiles.len() as f64
        };
        assert!(
            mean("groove-fills-and-phrases", SkillTag::Fills)
                > mean("groove-dynamics", SkillTag::Fills)
        );
        assert!(
            mean("groove-contrasting-feels", SkillTag::Groove)
                > mean("groove-fills-and-phrases", SkillTag::Groove)
        );
    }
}
