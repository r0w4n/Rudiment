use super::{
    FOUNDATIONS_ID, LearningPathDefinition, LearningStageDefinition, OrderingRule, PoolView,
    SelectionRule, SkillTag, StageSelector,
};

/// The curated Foundations sequence, preserved exactly from the previous
/// hand-maintained definition so the migration is not learner-visible.
pub(super) const FOUNDATIONS_ORDER: [&str; 30] = [
    // Foundations stage.
    "f01_singles_quarters",
    "f02_singles_eighths",
    "f04_singles_sixteenths",
    "f05_doubles_eighths",
    "f06_doubles_sixteenths",
    "w09_singles_to_doubles",
    "f11_accent_displacement_eighths",
    "single-paradiddle",
    "w01_eight_on_a_hand",
    "f07_singles_kick_quarters",
    "f08_singles_kick_eighths",
    "f14_basic_groove_quarters",
    "f15_basic_groove_eighths",
    "w10_beginner_warmup",
    // Developing stage.
    "w03_beginner_subdivision_pyramid",
    "f03_singles_triplets",
    "f09_singles_kick_triplets",
    "f10_singles_kick_sixteenths",
    "f12_accent_displacement_sixteenths",
    "f13_accent_ghost_control",
    "f16_basic_groove_moving_kick",
    "f17_groove_and_fill",
    "w02_hand_count_pyramid",
    "w06_beginner_coordination_pyramid",
    "w04_full_subdivision_pyramid",
    "w07_full_coordination_pyramid",
    "w11_intermediate_warmup",
    // Advanced stage.
    "w05_advanced_subdivision_pyramid",
    "w08_advanced_coordination_pyramid",
    "w12_advanced_warmup",
];

pub(super) fn foundations_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: FOUNDATIONS_ID,
        title: "Foundations → Advanced",
        description: "A curated progression through every fundamentals, groove and routine \
             exercise, from first singles to the advanced capstones.",
        view: PoolView {
            // Membership is the curated Foundations sequence itself, so the
            // same list is the single source for both members and order. A
            // larger specialist pool cannot silently expand the curriculum.
            selection: SelectionRule::curated(),
            ordering: OrderingRule::Curated,
            pins: Vec::new(),
            excludes: Vec::new(),
            family_order: Vec::new(),
            curated_order: FOUNDATIONS_ORDER.to_vec(),
            stage_programme: None,
        },
        stages: vec![
            LearningStageDefinition {
                id: "foundations-beginner",
                title: "Foundations",
                selector: StageSelector::Take(Some(14)),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "foundations-intermediate",
                title: "Developing",
                selector: StageSelector::Take(Some(13)),
                focus_skill: Some(SkillTag::Reading),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "foundations-advanced",
                title: "Advanced",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
        ],
    }
}
