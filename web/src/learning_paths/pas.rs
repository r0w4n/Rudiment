use super::{
    Difficulty, LearningPathDefinition, LearningStageDefinition, OrderingRule, PAS_ID, PoolView,
    SelectionRule, SkillTag, StageSelector,
};

pub(super) fn pas_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: PAS_ID,
        title: "PAS 40",
        description: "All 40 PAS rudiments in the Vic Firth/John Wooton learning sequence \
             supplied with the catalogue.",
        view: PoolView {
            selection: SelectionRule::pas(),
            ordering: OrderingRule::Curated,
            pins: Vec::new(),
            excludes: Vec::new(),
            // Empty: the pool's library order already follows the manifest's
            // `pas_learning_order`, so no ID list is duplicated here.
            family_order: Vec::new(),
            curated_order: Vec::new(),
            stage_programme: None,
        },
        stages: vec![
            LearningStageDefinition {
                id: "pas-beginner",
                title: "Beginner",
                selector: StageSelector::HandBand(Difficulty::Beginner),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "pas-intermediate",
                title: "Intermediate",
                selector: StageSelector::HandBand(Difficulty::Intermediate),
                focus_skill: Some(SkillTag::Rudiments),
                // The hand band stays authoritative. The rudiments composite
                // dips slightly for the intermediate PAS rolls; the
                // disagreement is already recorded in
                // `docs/difficulty-calibration.md` for review.
                focus_exception: Some(
                    "Hand band is authoritative; PAS roll composites disagree (see difficulty-calibration.md).",
                ),
            },
            LearningStageDefinition {
                id: "pas-advanced",
                title: "Advanced",
                selector: StageSelector::HandBand(Difficulty::Advanced),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
        ],
    }
}
