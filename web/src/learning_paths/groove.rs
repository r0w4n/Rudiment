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

/// The Groove pathway (issue #478 stages 1-2, issue #479 stages 3-4).
///
/// Groove is musical application, not a preparatory drill: it consumes
/// prerequisites from the limb-independence and syncopation paths. It is a
/// metadata view over the shared pool, so one saved result completes an
/// exercise in Groove, Foundations and Syncopation alike. Membership is the
/// weighted `groove` tag, ordering is that skill's composite, and only
/// pedagogical exceptions are explicit. Stages are grouped by content, each
/// adding one principal dimension:
///
/// 1. the quarter-note backbeat foundation, where the limbs state the pulse
///    together;
/// 2. the steady eighth-note hi-hat while the kick stays on the beat;
/// 3. kick placement variation across three limbs, without dynamic accents;
/// 4. snare dynamics: accents and ghost notes, where velocity is assessed.
///
/// The accent/ghost control exercise keeps its rudiment/syncopation ownership
/// and gains a weighted `groove` tag rather than being duplicated under a new
/// ID; the advanced warm-up is reused as the four-limb accent capstone.
/// Content bounds for the groove steady-hi-hat stage: a continuous eighth-note
/// hat while the kick stays on the beat. The offbeat bound keeps the moving-kick
/// exercises in the next stage; the limb bound keeps the four-limb capstones
/// later still.
static GROOVE_STEADY_HAT_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::SubdivisionDepth, 2.0),
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.35),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the groove kick-placement stage: the kick leaves the
/// downbeat while the hat keeps moving, read across three limbs. Dynamic
/// accents are deliberately excluded here so this stage varies placement
/// only; accent and ghost contrast is the next stage's principal dimension.
static GROOVE_KICK_VARIATION_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.35),
    FeatureBound::at_most(DifficultyFeature::AccentGhostContrast, 0.1),
    FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the groove dynamics stage: authored accent/ghost
/// contrast. This is the stage where MIDI velocity is assessed, and the
/// canonical difficulty vector records that position through
/// `accent-ghost-contrast` and `velocity-spread`.
static GROOVE_DYNAMICS_BOUNDS: [FeatureBound; 1] = [FeatureBound::at_least(
    DifficultyFeature::AccentGhostContrast,
    0.2,
)];

pub(super) fn groove_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: GROOVE_ID,
        title: "Groove",
        description: "Backbeat foundation, steady hi-hat, kick placement and snare dynamics, \
             applied over the shared exercise pool.",
        view: PoolView {
            selection: SelectionRule::non_pas()
                .requiring(WeightedSkillTag::new(SkillTag::Groove, 20)),
            ordering: OrderingRule::Composite(SkillTag::Groove),
            pins: Vec::new(),
            excludes: Vec::new(),
            // The kick family keeps its authored order even when the groove
            // composite scores entries backwards: the two one-bar G01 patterns
            // first, then the G02 phrase studies with the shorter exact kick
            // period before the longer one.
            family_order: vec![
                "g01_kick_variation_bridge",
                "g01_kick_variation_bridge_displaced",
                "g02_kick_phrase_alternating",
                "g02_kick_phrase_pairing",
            ],
            curated_order: Vec::new(),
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
        ],
    }
}
