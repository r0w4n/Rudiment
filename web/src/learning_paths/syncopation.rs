use super::{
    FeatureBound, LearningPathDefinition, LearningStageDefinition, OrderingRule, PoolExclude,
    PoolPin, PoolView, SYNCOPATION_ID, SelectionRule, SkillTag, StageSelector, WeightedSkillTag,
};
use rudiment_core::difficulty::{DifficultyFeature, DifficultyFeatures};

/// Content bounds for the Syncopation entry stage: mixed on-beat/offbeat
/// reading (at least half the onsets offbeat, but never all of them, so the
/// on-beat pulse stays present as the anchor), two-hand snare content, no
/// rests, no displaced accents and no deep subdivision yet.
static SYNCOPATION_OFFBEAT_BOUNDS: [FeatureBound; 6] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.8),
    FeatureBound::at_most(DifficultyFeature::OmittedDownbeatShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::DisplacedAccentShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 4.0),
];

/// Content bounds for the on-beat omission entry: quarter-grid material on two
/// hands where the pulse is still entirely on the beat, but some attacks are
/// missing (density below a continuous quarter pulse at the reference tempo).
/// At least two distinct bar patterns separate a deliberate omission from a
/// uniform pulse such as f01. No downbeat is omitted and no offbeat is added,
/// so the objective stays "count through a weak-beat silence".
static SYNCOPATION_ON_BEAT_OMISSION_BOUNDS: [FeatureBound; 5] = [
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::OmittedDownbeatShare, 0.0),
    // Strictly below the two onsets per second of continuous quarters at the
    // 120 BPM feature reference; the exact value is rounded to six decimals.
    FeatureBound::at_most(DifficultyFeature::Density, 1.999),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
    FeatureBound::at_least(DifficultyFeature::PatternEntropy, 1.0),
];

/// Content bounds for the first strong-beat omission: quarter-grid material on
/// two hands with no offbeat and no displaced accent, where exactly one bar
/// downbeat is silent. The lower bound is above zero (a downbeat is really
/// missing) and the upper bound stays below half the bars, so the PAS
/// rest-bearing material in the later rests stage is not claimed here. It does
/// not require PAS technique or a majority of omitted downbeats.
static SYNCOPATION_STRONG_BEAT_OMISSION_BOUNDS: [FeatureBound; 7] = [
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.0),
    FeatureBound::at_least(DifficultyFeature::OmittedDownbeatShare, 0.000001),
    FeatureBound::at_most(DifficultyFeature::OmittedDownbeatShare, 0.499),
    FeatureBound::at_most(DifficultyFeature::Density, 1.999),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
    FeatureBound::at_least(DifficultyFeature::PatternEntropy, 1.0),
    FeatureBound::at_most(DifficultyFeature::DisplacedAccentShare, 0.0),
];

/// Content bounds for the first isolated offbeats: the quarter pulse stays
/// audible while a couple of eighth offbeats appear in separate bars. The
/// offbeat share is above zero but at most half, so this stays below the dense
/// offbeat stage's existing 0.5 floor, and the shallow subdivision and density
/// bounds keep continuous eighths and multi-limb groove material out.
static SYNCOPATION_SPARSE_OFFBEAT_BOUNDS: [FeatureBound; 7] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.000001),
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::OmittedDownbeatShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::DisplacedAccentShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 2.0),
    FeatureBound::at_most(DifficultyFeature::Density, 2.0),
];

/// The ordered families of on-beat reading content.
///
/// The order is the intended teaching order and is deliberately extensible:
/// a new family appends at the end, so existing stage selectors and their
/// membership never depend on a branch that has not been authored yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OnBeatReadingClass {
    /// A weak beat (2 or 4 in 4/4) is silent while the pulse continues.
    WeakBeatOmission,
    /// A strong beat, including the downbeat, is silent.
    StrongBeatOmission,
    /// Isolated offbeats appear between the on-beat anchors.
    SparseOffbeat,
}

impl OnBeatReadingClass {
    /// Every class in teaching order. Adding a class appends here.
    pub const ORDERED: [Self; 3] = [
        Self::WeakBeatOmission,
        Self::StrongBeatOmission,
        Self::SparseOffbeat,
    ];

    pub const fn rank(self) -> usize {
        match self {
            Self::WeakBeatOmission => 0,
            Self::StrongBeatOmission => 1,
            Self::SparseOffbeat => 2,
        }
    }
}

/// Classify an exercise's measured features into the first matching on-beat
/// reading family, or `None` when it is not on-beat reading material.
///
/// The checks are ordered most-specific first: an offbeat entry is never
/// re-labelled as an omission just because it also has gaps, and a strong-beat
/// omission outranks a weak one.
pub fn classify_on_beat_reading(features: &DifficultyFeatures) -> Option<OnBeatReadingClass> {
    if features.offbeat_onset_share > 0.0 {
        (features.offbeat_onset_share <= 0.5).then_some(OnBeatReadingClass::SparseOffbeat)
    } else if features.omitted_downbeat_share > 0.0 {
        Some(OnBeatReadingClass::StrongBeatOmission)
    } else if features.density < 2.0 && features.limb_count <= 2 {
        Some(OnBeatReadingClass::WeakBeatOmission)
    } else {
        None
    }
}

/// The Syncopation pathway (issue #473 stages 1-3, issue #474 stages 4-6).
///
/// It is a metadata view, not a private exercise list: membership comes from
/// the shared pool's weighted `syncopation` tag, order from that skill's
/// composite difficulty, and only the pedagogical exceptions are explicit.
/// Stages are grouped by content (weak-beat omissions, a single strong-beat
/// omission, offbeat onsets, omitted downbeats, displaced accents, sixteenth
/// placements, mixed/displaced phrases, kit transfer) rather than by position,
/// so each stage's title matches what it teaches.
///
/// The entry stage keeps the issue's on-beat entry point as the pulse anchor:
/// it requires a mixed onset share (at least half offbeat, never all), because
/// outside the groove fundamentals the non-PAS syncopation pool has no purely
/// on-beat entry. That gap is recorded here rather than claimed as covered.
/// The non-PAS pool also has no rest-bearing entry, so PAS rudiments are
/// pinned for the rests stage; one exercise may serve several pathways and
/// mastery stays shared with PAS 40 and Foundations.
///
/// The on-beat omission stage now precedes it with authored reading entries:
/// a quarter pulse with a weak beat missing, the same silence moved to another
/// weak beat, and a silence moved onto strong beat 3. The strong-beat stage
/// follows with a single silent bar downbeat and a re-entry on beat 2; it is
/// bounded below half the bars so it does not duplicate the later rests stage
/// and needs no PAS rudiment. The sparse-offbeat stage then adds one or two
/// isolated eighth offbeats while the quarter anchor stays audible, before the
/// dense offbeat stage. [`OnBeatReadingClass`] records the ordered families
/// (weak omission, strong omission, sparse offbeat) so later stages can extend
/// the sequence without changing the current membership.
///
/// Stages four to six extend the same view instead of introducing a second
/// content list: sixteenth-note placements, the remaining mixed/displaced
/// phrases, and finally transfer to kit voices (the groove fundamentals and
/// kit warm-ups that add limbs). The kit stage deliberately records a
/// composite exception, because limb coordination rises while the
/// snare-centric syncopation composite falls.
/// Content bounds for the Syncopation rests stage: at least half of the bars
/// omit the downbeat (a rest or a tie across it), read on two hands without
/// displaced accents. Deeper sixteenth-note material is left to stage four.
static SYNCOPATION_REST_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::OmittedDownbeatShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 4.0),
    FeatureBound::at_most(DifficultyFeature::DisplacedAccentShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the Syncopation displacement stage: accents moved off
/// the beat on two hands, with the downbeat still present.
static SYNCOPATION_DISPLACEMENT_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::DisplacedAccentShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::OmittedDownbeatShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the sixteenth-placement stage: two-hand material at a
/// sixteenth-note or deeper subdivision, which is where syncopated sixteenth
/// cells, rolls and drag figures live.
static SYNCOPATION_SIXTEENTH_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_least(DifficultyFeature::SubdivisionDepth, 6.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the mixed/displaced phrase stage: the remaining two-hand
/// phrases that combine omitted downbeats with displaced accents (flams,
/// ratamacues, drags).
static SYNCOPATION_MIXED_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_least(DifficultyFeature::OmittedDownbeatShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the kit-transfer stage: exercises that add a third or
/// fourth limb, so the syncopated reading is applied across the kit rather
/// than isolated on the snare.
static SYNCOPATION_KIT_BOUNDS: [FeatureBound; 1] =
    [FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0)];

pub(super) fn syncopation_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: SYNCOPATION_ID,
        title: "Syncopation",
        description: "Offbeat onsets, rests and ties, then accent displacement against a \
             steady pulse, ordered by the syncopation difficulty composite.",
        view: PoolView {
            selection: SelectionRule::non_pas()
                .requiring(WeightedSkillTag::new(SkillTag::Syncopation, 20)),
            ordering: OrderingRule::Composite(SkillTag::Syncopation),
            pins: vec![
                PoolPin {
                    exercise_id: "pas16_single_paradiddle",
                    reason: "Accented paradiddle sticking over a mostly-offbeat subdivision; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas22_flam_tap",
                    reason: "Primary flam strokes fall off the downbeat, supplying the omitted-downbeat reading the non-PAS pool lacks; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas35_single_dragadiddle",
                    reason: "Dragadiddle places drags inside an offbeat pattern against a steady pulse; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas38_single_ratamacue",
                    reason: "Ratamacue phrasing omits downbeats, extending the rests and ties stage beyond the flam content; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas32_single_drag_tap",
                    reason: "Drag-tap places the principal stroke off the downbeat, giving a compact rest-reading entry; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas34_lesson_25",
                    reason: "Lesson 25 combines an omitted downbeat with a sixteenth-note drag cell; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas07_five_stroke_roll",
                    reason: "Five-stroke roll closes on an offbeat sixteenth, a sixteenth-placement figure; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas09_seven_stroke_roll",
                    reason: "Seven-stroke roll spreads a longer run across sixteenth placements; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas12_eleven_stroke_roll",
                    reason: "Eleven-stroke roll sustains sixteenth-note placement over a longer phrase; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas13_thirteen_stroke_roll",
                    reason: "Thirteen-stroke roll extends the sixteenth-placement run; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas14_fifteen_stroke_roll",
                    reason: "Fifteen-stroke roll is the longest sixteenth-placement roll in the pool; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas28_swiss_army_triplet",
                    reason: "Swiss army triplet mixes a flam with a displaced triplet inside sixteenth material; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas39_double_ratamacue",
                    reason: "Double ratamacue combines displaced drags with omitted downbeats; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas23_flamacue",
                    reason: "Flamacue mixes rests, flams and displaced accents in one phrase; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas24_flam_paradiddle",
                    reason: "Flam paradiddle displaces the accent across a rest-bearing phrase; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas25_single_flammed_mill",
                    reason: "Single flammed mill combines flams with a displaced accent; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas27_pataflafla",
                    reason: "Pataflafla is a displaced flam phrase with omitted downbeats; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas26_flam_paradiddle_diddle",
                    reason: "Flam paradiddle-diddle bridges flam phrasing with a partially displaced accent; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas29_inverted_flam_tap",
                    reason: "Inverted flam tap places the flam off the beat inside a rest-bearing phrase; shared with PAS 40.",
                },
            ],
            excludes: vec![PoolExclude {
                exercise_id: "s04_eighth_displacement_assessment",
                reason: "Assessment-only material: it is kept out of the teaching pathway and next-step selection.",
            }],
            family_order: Vec::new(),
            curated_order: Vec::new(),
            stage_programme: None,
        },
        stages: vec![
            LearningStageDefinition {
                id: "syncopation-on-beat-omissions",
                title: "On-beat omissions",
                // Quarter-note reading where a weak beat is silent: the pulse
                // stays on the beat, but the player must count through the gap.
                selector: StageSelector::Features(&SYNCOPATION_ON_BEAT_OMISSION_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-strong-beat-omissions",
                title: "Strong-beat omissions",
                // One bar downbeat is silent while the pulse continues. A
                // single omission in four bars is intentional: this stage does
                // not require the majority-downbeat rests of the later stage,
                // nor a PAS rudiment.
                selector: StageSelector::Features(&SYNCOPATION_STRONG_BEAT_OMISSION_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-sparse-offbeats",
                title: "Isolated offbeats",
                // The quarter anchor stays present while one or two isolated
                // eighth offbeats appear; bounded below the dense offbeat
                // stage's 0.5 floor so the pulse is never outnumbered.
                selector: StageSelector::Features(&SYNCOPATION_SPARSE_OFFBEAT_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: Some(
                    "Isolated offbeats introduce the first eighth subdivision while the quarter anchor stays audible; their syncopation composite is lower than the rest-driven strong-beat stage, but this is the intended next reading skill.",
                ),
            },
            LearningStageDefinition {
                id: "syncopation-offbeats",
                title: "Offbeat onsets",
                // Mixed on-beat/offbeat reading with no rests or displaced
                // accents yet: the on-beat pulse is still present as the
                // anchor while offbeats are introduced.
                selector: StageSelector::Features(&SYNCOPATION_OFFBEAT_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-rests",
                title: "Rests and ties",
                // Omitted downbeats are the measurable rest content; the
                // pinned PAS entries are the pool exercises that carry it.
                selector: StageSelector::Features(&SYNCOPATION_REST_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-displacement",
                title: "Accent displacement",
                selector: StageSelector::Features(&SYNCOPATION_DISPLACEMENT_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: Some(
                    "Stage three returns to two-hand accent displacement fundamentals after the rest-bearing PAS rudiments in stage two; their composite is higher, but this is the intended next reading skill.",
                ),
            },
            LearningStageDefinition {
                id: "syncopation-sixteenths",
                title: "Sixteenth placements",
                // Sixteenth-note cells, rolls and drag figures on two hands.
                selector: StageSelector::Features(&SYNCOPATION_SIXTEENTH_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-mixed-phrases",
                title: "Mixed and displaced phrases",
                // Flam, ratamacue and drag phrases that combine omitted
                // downbeats with displaced accents.
                selector: StageSelector::Features(&SYNCOPATION_MIXED_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: Some(
                    "Mixed flam and ratamacue phrases raise the syncopation composite but lower the all-skill calibration mean versus the preceding roll stage; the pathway focuses on syncopation, not on every skill at once.",
                ),
            },
            LearningStageDefinition {
                id: "syncopation-kit-voices",
                title: "Transfer to kit voices",
                // The syncopated reading applied across three or four limbs:
                // groove fundamentals and kit warm-ups, reusing existing IDs.
                selector: StageSelector::Features(&SYNCOPATION_KIT_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: Some(
                    "Kit transfer raises limb coordination while the snare-centric syncopation composite falls; the groove voices are reused for musical application, not scored as harder snare reading.",
                ),
            },
        ],
    }
}
