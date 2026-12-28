use super::{
    FeatureBound, LIMB_INDEPENDENCE_ID, LearningPathDefinition, LearningStageDefinition,
    OrderingRule, PoolExclude, PoolView, SelectionRule, SkillTag, StageSelector, WeightedSkillTag,
};
use rudiment_core::difficulty::DifficultyFeature;

/// Content bounds for the single-reader entry: one limb reads a changing
/// quarter line over a fixed quarter-note pulse, so every reading onset is
/// shared with the anchor and no offbeat or deeper subdivision appears yet.
/// The reading limb may be a hand (L01) or a foot (L02, the role transfer),
/// but only one limb reads. The simultaneous floor keeps it distinct from a
/// bare single-limb reading line.
static LIMB_INDEPENDENCE_SINGLE_READER_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.0),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.9),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 1.0),
];

/// Content bounds for the limb-independence ostinato stage: on-beat-dominant
/// material where the foot ostinato lands together with the hand line, read on
/// at most three limbs at a shallow subdivision. The simultaneous-hit bound is
/// what makes it an ostinato stage rather than a free reading exercise; the
/// subdivision bound keeps the denser coordination pyramids in later stages.
static LIMB_INDEPENDENCE_OSTINATO_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.4),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 2.0),
];

/// The Limb Independence pathway (issue #475 stages 1-2, issue #476 stages
/// 3-4, issue #477 stages 5-6).
///
/// It is a metadata view over the shared pool, not a private exercise list.
/// Membership is the pool's weighted `limb-independence` tag, ordering is that
/// skill's composite, and only pedagogical exceptions are explicit. Stages are
/// grouped by content:
///
/// 1. a single limb reading a changing quarter line against a quarter-note
///    pulse, so every reading onset is shared with the anchor; the hand reads
///    first and the foot takes the same line as a role transfer;
/// 2. an on-beat foot ostinato under a hand line, where the limbs strike
///    together and isolated offbeats may enter the reader;
/// 3. the same setup with the reading line moving off the beat while a
///    simultaneous anchor remains;
/// 4. the offbeat line spread across three alternating limbs;
/// 5. the sustained three-limb coordination pyramids, with a stronger ostinato
///    anchor and a longer reading line;
/// 6. the fourth limb joining as a pedal hi-hat, still striking together;
/// 7. four independent limbs over a displaced, advanced ostinato.
///
/// Each stage adds one principal dimension: one reader against the quarter
/// anchor, then reading independence, then a third alternating limb, then a
/// sustained pyramid, then a pedal fourth limb, then displacement over the
/// advanced ostinato.
///
/// Groove fundamentals are excluded because they are musical application, not
/// preparatory drills.
///
/// Equipment requirements and their non-pedal fallback come from each
/// exercise's canonical metadata (`EquipmentProfile`), so stages five and six
/// gate on the learner's setup without a pathway-local flag.
///
/// `ostinato_load` and `reading_line_load` in each exercise's canonical
/// difficulty profile record the two structures separately, so a fixed anchor
/// and a moving reading line are distinguishable instead of collapsing into
/// one coordination score.
/// Content bounds for the limb-independence reading stage: the reading line
/// moves off the beat while the same three-limb setup is kept. The simultaneous
/// floor keeps a coupled anchor in this stage; fully alternating limbs are the
/// next stage. Deeper four-limb coordination belongs to later stages.
static LIMB_INDEPENDENCE_READING_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.5),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.3),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the limb-independence third-limb stage: the offbeat line
/// is played across three limbs with little simultaneous striking, so the
/// second and third limbs alternate independently instead of tracking an
/// anchor.
static LIMB_INDEPENDENCE_THIRD_LIMB_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.4),
    FeatureBound::at_most(DifficultyFeature::SimultaneousHitShare, 0.3),
    FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the limb-independence coordination-pyramid stage: the
/// sustained three-limb pyramids. Their phrase length and reading-line load
/// exceed the earlier warm-ups while a strong ostinato anchor (≥ 0.9) remains,
/// and a fourth limb is still reserved for the pedal stages.
static LIMB_INDEPENDENCE_PYRAMID_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::SubdivisionDepth, 4.0),
    FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_least(DifficultyFeature::OstinatoLoad, 0.9),
];

/// Content bounds for the limb-independence hi-hat-pedal stage: the fourth
/// limb joins as a pedal hi-hat while the hands and feet still strike together
/// often. Equipment requirements are pool metadata, not a pathway flag.
static LIMB_INDEPENDENCE_HI_HAT_PEDAL_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::LimbCount, 4.0),
    FeatureBound::at_least(DifficultyFeature::IndependentPatterns, 4.0),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.5),
];

/// Content bounds for the limb-independence advanced-ostinato stage: four
/// independent limbs with a strong repeating anchor and displaced accents, so
/// the ostinato survives while the reading line moves against it.
static LIMB_INDEPENDENCE_ADVANCED_OSTINATO_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::LimbCount, 4.0),
    FeatureBound::at_least(DifficultyFeature::IndependentPatterns, 4.0),
    FeatureBound::at_least(DifficultyFeature::OstinatoLoad, 0.9),
    FeatureBound::at_least(DifficultyFeature::DisplacedAccentShare, 0.5),
];

pub(super) fn limb_independence_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: LIMB_INDEPENDENCE_ID,
        title: "Limb Independence",
        description: "A fixed foot ostinato under a hand reading line, moving from a tracked \
             on-beat anchor to three alternating limbs and finally four independent patterns.",
        view: PoolView {
            selection: SelectionRule::non_pas()
                .requiring(WeightedSkillTag::new(SkillTag::LimbIndependence, 20)),
            ordering: OrderingRule::Composite(SkillTag::LimbIndependence),
            pins: Vec::new(),
            excludes: vec![
                PoolExclude {
                    exercise_id: "f14_basic_groove_quarters",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "f15_basic_groove_eighths",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "f16_basic_groove_moving_kick",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "f17_groove_and_fill",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g01_kick_variation_bridge",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g01_kick_variation_bridge_displaced",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g02_kick_phrase_alternating",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g02_kick_phrase_pairing",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g03_ghost_groove_1and",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g03_ghost_groove_1and_3and",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g04_fill_transition_1bar",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g04_transition_two_bar_phrase",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g05_sixteenth_funk_groove",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "g05_shuffle_groove_jazz",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
            ],
            // The offbeat variant lowers the simultaneous-hit share, so the
            // composite alone would show it before the entry it extends. Keep
            // the teaching family in its authored A-then-B order.
            family_order: vec![&["l03_three_limb_system", "l03_three_limb_system_offbeat"]],
            curated_order: Vec::new(),
            stage_programme: None,
        },
        stages: vec![
            LearningStageDefinition {
                id: "limb-independence-single-reader",
                title: "Single-limb reading",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_SINGLE_READER_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "limb-independence-ostinato",
                title: "On-beat ostinato",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_OSTINATO_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "limb-independence-reading",
                title: "Independent reading line",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_READING_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: Some(
                    "The reading line moves off the beat, so simultaneous hits fall even though limb independence rises; the composite therefore dips at the transfer from a tracked ostinato to an independent line.",
                ),
            },
            LearningStageDefinition {
                id: "limb-independence-third-limb",
                title: "Third alternating limb",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_THIRD_LIMB_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: Some(
                    "Little simultaneous striking remains once three limbs alternate independently, so the limb-independence composite dips even though the coordination demand rises; the composite weights simultaneous hits as difficulty.",
                ),
            },
            LearningStageDefinition {
                id: "limb-independence-pyramid",
                title: "Coordination pyramids",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_PYRAMID_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "limb-independence-hi-hat-pedal",
                title: "Hi-hat pedal coordination",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_HI_HAT_PEDAL_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "limb-independence-advanced-ostinato",
                title: "Advanced ostinato",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_ADVANCED_OSTINATO_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: Some(
                    "The displaced reading line lowers simultaneous striking and the limb-independence composite versus the pedal-coordination stage, even though the independent ostinato is harder; the composite weights simultaneous hits as difficulty.",
                ),
            },
        ],
    }
}
