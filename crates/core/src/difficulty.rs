//! Explainable MIDI difficulty features and per-skill composites (issue #498).
//!
//! The hand-assigned Beginner/Intermediate/Advanced bands are useful for the
//! library, but they are not enough to order exercises inside a learning
//! pathway. This module derives a *feature vector* from the note data of any
//! parsed [`Exercise`] - built-in, generated, imported or song-derived - and
//! then turns that vector into an explainable composite per [`SkillTag`].
//!
//! Design rules:
//!
//! * Difficulty is never collapsed into one universal scalar. Each skill area
//!   gets its own composite and the contributing features are retained.
//! * Features are measured at a fixed reference tempo so that an authored
//!   `starting_bpm` or a tempo benchmark cannot masquerade as note difficulty.
//!   Tempo benchmarks stay in [`crate::metadata::TempoBenchmarks`].
//! * The computation is deterministic and web-independent: it only reads the
//!   parsed note data, meter and tempo of an [`Exercise`].
//! * Existing hand bands are *compared* with the derived ordering by
//!   [`calibrate`]; they are never rewritten by this module.

use crate::metadata::SkillTag;
use crate::practice::{beats_per_bar, total_bars};
use crate::{Exercise, ExpectedHit, Instrument};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Version of the stored difficulty profile record.
pub const DIFFICULTY_SCHEMA_VERSION: u16 = 1;

/// Tempo at which note difficulty is measured when the caller does not choose
/// one. It is deliberately independent of the exercise's authored tempo.
pub const DEFAULT_REFERENCE_BPM: f64 = 120.0;

/// One measurable property of the note data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DifficultyFeature {
    /// Average sounding onsets per second at the reference tempo.
    Density,
    /// Highest onsets-per-second count in any one-second window.
    PeakDensity,
    /// Deepest regular subdivision denominator observed within a beat.
    SubdivisionDepth,
    /// Number of distinct non-power-of-two groupings (triplets, quintuplets...).
    OddGroupings,
    /// Share of onsets that do not fall on an integer beat.
    OffbeatOnsetShare,
    /// Share of bars with no onset on the downbeat.
    OmittedDownbeatShare,
    /// Share of accents that are displaced from an integer beat.
    DisplacedAccentShare,
    /// Distinct limbs (left/right hand, foot, unlabelled hand) used.
    LimbCount,
    /// Share of onsets that sound at the same instant as another onset.
    SimultaneousHitShare,
    /// Distinct rhythmic patterns played by different limbs.
    IndependentPatterns,
    /// Share of consecutive hand-labelled strokes that alternate hands.
    StickingAlternation,
    /// Longest run of consecutive strokes on the same hand.
    LongestSameHandRun,
    /// Flam (single grace + principal) events per second.
    FlamDensity,
    /// Drag (multiple graces + principal) events per second.
    DragDensity,
    /// Velocity range across ordinary strokes, normalised to 0-1.
    VelocitySpread,
    /// Accent versus ghost velocity contrast, normalised to 0-1.
    AccentGhostContrast,
    /// Shannon entropy of the bar patterns, in bits.
    PatternEntropy,
    /// Share of bars whose pattern repeats an earlier bar.
    RepetitionShare,
    /// Detected phrase length in bars.
    PhraseLength,
    /// Consistency of the most repetitive limb's bar pattern: the ostinato
    /// anchor's load.
    OstinatoLoad,
    /// Variation of the least repetitive limb's bar pattern: the reading
    /// line's load.
    ReadingLineLoad,
}

impl DifficultyFeature {
    /// Every feature in stable declaration order.
    pub const ALL: [Self; 21] = [
        Self::Density,
        Self::PeakDensity,
        Self::SubdivisionDepth,
        Self::OddGroupings,
        Self::OffbeatOnsetShare,
        Self::OmittedDownbeatShare,
        Self::DisplacedAccentShare,
        Self::LimbCount,
        Self::SimultaneousHitShare,
        Self::IndependentPatterns,
        Self::StickingAlternation,
        Self::LongestSameHandRun,
        Self::FlamDensity,
        Self::DragDensity,
        Self::VelocitySpread,
        Self::AccentGhostContrast,
        Self::PatternEntropy,
        Self::RepetitionShare,
        Self::PhraseLength,
        Self::OstinatoLoad,
        Self::ReadingLineLoad,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Density => "density",
            Self::PeakDensity => "peak-density",
            Self::SubdivisionDepth => "subdivision-depth",
            Self::OddGroupings => "odd-groupings",
            Self::OffbeatOnsetShare => "offbeat-onset-share",
            Self::OmittedDownbeatShare => "omitted-downbeat-share",
            Self::DisplacedAccentShare => "displaced-accent-share",
            Self::LimbCount => "limb-count",
            Self::SimultaneousHitShare => "simultaneous-hit-share",
            Self::IndependentPatterns => "independent-patterns",
            Self::StickingAlternation => "sticking-alternation",
            Self::LongestSameHandRun => "longest-same-hand-run",
            Self::FlamDensity => "flam-density",
            Self::DragDensity => "drag-density",
            Self::VelocitySpread => "velocity-spread",
            Self::AccentGhostContrast => "accent-ghost-contrast",
            Self::PatternEntropy => "pattern-entropy",
            Self::RepetitionShare => "repetition-share",
            Self::PhraseLength => "phrase-length",
            Self::OstinatoLoad => "ostinato-load",
            Self::ReadingLineLoad => "reading-line-load",
        }
    }
}

/// The computed feature vector for one exercise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DifficultyFeatures {
    pub density: f64,
    pub peak_density: f64,
    pub subdivision_depth: u8,
    pub odd_groupings: u8,
    pub offbeat_onset_share: f64,
    pub omitted_downbeat_share: f64,
    pub displaced_accent_share: f64,
    pub limb_count: u8,
    pub simultaneous_hit_share: f64,
    pub independent_patterns: u8,
    pub sticking_alternation: f64,
    pub longest_same_hand_run: u8,
    pub flam_density: f64,
    pub drag_density: f64,
    pub velocity_spread: f64,
    pub accent_ghost_contrast: f64,
    pub pattern_entropy: f64,
    pub repetition_share: f64,
    pub phrase_length: u32,
    /// Consistency of the most repetitive limb's bar pattern.
    pub ostinato_load: f64,
    /// Variation of the least repetitive limb's bar pattern.
    pub reading_line_load: f64,
}

impl Default for DifficultyFeatures {
    fn default() -> Self {
        Self {
            density: 0.0,
            peak_density: 0.0,
            subdivision_depth: 0,
            odd_groupings: 0,
            offbeat_onset_share: 0.0,
            omitted_downbeat_share: 0.0,
            displaced_accent_share: 0.0,
            limb_count: 0,
            simultaneous_hit_share: 0.0,
            independent_patterns: 0,
            sticking_alternation: 0.0,
            longest_same_hand_run: 0,
            flam_density: 0.0,
            drag_density: 0.0,
            velocity_spread: 0.0,
            accent_ghost_contrast: 0.0,
            pattern_entropy: 0.0,
            repetition_share: 0.0,
            phrase_length: 0,
            ostinato_load: 0.0,
            reading_line_load: 0.0,
        }
    }
}

impl DifficultyFeatures {
    pub fn value(&self, feature: DifficultyFeature) -> f64 {
        match feature {
            DifficultyFeature::Density => self.density,
            DifficultyFeature::PeakDensity => self.peak_density,
            DifficultyFeature::SubdivisionDepth => f64::from(self.subdivision_depth),
            DifficultyFeature::OddGroupings => f64::from(self.odd_groupings),
            DifficultyFeature::OffbeatOnsetShare => self.offbeat_onset_share,
            DifficultyFeature::OmittedDownbeatShare => self.omitted_downbeat_share,
            DifficultyFeature::DisplacedAccentShare => self.displaced_accent_share,
            DifficultyFeature::LimbCount => f64::from(self.limb_count),
            DifficultyFeature::SimultaneousHitShare => self.simultaneous_hit_share,
            DifficultyFeature::IndependentPatterns => f64::from(self.independent_patterns),
            DifficultyFeature::StickingAlternation => self.sticking_alternation,
            DifficultyFeature::LongestSameHandRun => f64::from(self.longest_same_hand_run),
            DifficultyFeature::FlamDensity => self.flam_density,
            DifficultyFeature::DragDensity => self.drag_density,
            DifficultyFeature::VelocitySpread => self.velocity_spread,
            DifficultyFeature::AccentGhostContrast => self.accent_ghost_contrast,
            DifficultyFeature::PatternEntropy => self.pattern_entropy,
            DifficultyFeature::RepetitionShare => self.repetition_share,
            DifficultyFeature::PhraseLength => f64::from(self.phrase_length),
            DifficultyFeature::OstinatoLoad => self.ostinato_load,
            DifficultyFeature::ReadingLineLoad => self.reading_line_load,
        }
    }

    /// Map one raw feature into a bounded 0-1 scale used by the composites.
    /// The bounds are documented difficulty saturation points, not learner
    /// scores.
    pub fn normalized(&self, feature: DifficultyFeature) -> f64 {
        let value = match feature {
            DifficultyFeature::Density => self.density / 12.0,
            DifficultyFeature::PeakDensity => self.peak_density / 20.0,
            DifficultyFeature::SubdivisionDepth => (f64::from(self.subdivision_depth) - 1.0) / 11.0,
            DifficultyFeature::OddGroupings => f64::from(self.odd_groupings) / 3.0,
            DifficultyFeature::OffbeatOnsetShare => self.offbeat_onset_share,
            DifficultyFeature::OmittedDownbeatShare => self.omitted_downbeat_share,
            DifficultyFeature::DisplacedAccentShare => self.displaced_accent_share,
            DifficultyFeature::LimbCount => (f64::from(self.limb_count) - 1.0) / 3.0,
            DifficultyFeature::SimultaneousHitShare => self.simultaneous_hit_share,
            DifficultyFeature::IndependentPatterns => {
                (f64::from(self.independent_patterns) - 1.0) / 3.0
            }
            DifficultyFeature::StickingAlternation => self.sticking_alternation,
            DifficultyFeature::LongestSameHandRun => {
                (f64::from(self.longest_same_hand_run) - 1.0) / 8.0
            }
            DifficultyFeature::FlamDensity => self.flam_density / 2.0,
            DifficultyFeature::DragDensity => self.drag_density,
            DifficultyFeature::VelocitySpread => self.velocity_spread,
            DifficultyFeature::AccentGhostContrast => self.accent_ghost_contrast,
            DifficultyFeature::PatternEntropy => self.pattern_entropy / 3.0,
            DifficultyFeature::RepetitionShare => self.repetition_share,
            DifficultyFeature::PhraseLength => f64::from(self.phrase_length) / 16.0,
            DifficultyFeature::OstinatoLoad => self.ostinato_load,
            DifficultyFeature::ReadingLineLoad => self.reading_line_load,
        };
        value.clamp(0.0, 1.0)
    }
}

/// One feature's contribution to a skill composite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureContribution {
    pub feature: DifficultyFeature,
    pub weight: f64,
    /// The feature mapped onto its documented 0-1 scale.
    pub normalized_value: f64,
}

impl FeatureContribution {
    /// Contribution to the weighted mean (weight times normalised value).
    pub fn weighted_value(&self) -> f64 {
        self.weight * self.normalized_value
    }
}

/// Explainable composite for one skill area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillComposite {
    pub skill: SkillTag,
    /// 0-100 explanatory index. It is not a learner-visible score or a
    /// proficiency measure.
    pub score: u8,
    pub contributions: Vec<FeatureContribution>,
}

impl SkillComposite {
    /// Contributions ordered by their weighted value, strongest first.
    pub fn ranked_contributions(&self) -> Vec<&FeatureContribution> {
        let mut ranked: Vec<&FeatureContribution> = self.contributions.iter().collect();
        ranked.sort_by(|left, right| {
            right
                .weighted_value()
                .total_cmp(&left.weighted_value())
                .then_with(|| left.feature.cmp(&right.feature))
        });
        ranked
    }
}

/// The stored difficulty profile: the feature vector measured at a reference
/// tempo. Per-skill composites are derived from it deterministically by
/// [`DifficultyProfile::composites`], so metadata does not duplicate weights
/// and normalised values for every skill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DifficultyProfile {
    pub schema_version: u16,
    /// Tempo the note features were measured at.
    pub reference_bpm: f64,
    pub features: DifficultyFeatures,
}

impl DifficultyProfile {
    /// All per-skill composites, in canonical skill order.
    pub fn composites(&self) -> Vec<SkillComposite> {
        SkillTag::ALL
            .into_iter()
            .map(|skill| composite(&self.features, skill))
            .collect()
    }

    pub fn composite(&self, skill: SkillTag) -> SkillComposite {
        composite(&self.features, skill)
    }

    /// Diagnostic mean of the skill composites, used *only* for calibration
    /// against the hand bands. It is deliberately not stored as a difficulty
    /// scalar.
    pub fn calibration_index(&self) -> f64 {
        let composites = self.composites();
        if composites.is_empty() {
            return 0.0;
        }
        composites
            .iter()
            .map(|composite| f64::from(composite.score))
            .sum::<f64>()
            / composites.len() as f64
    }

    /// Primary skill according to the composite with the highest score.
    pub fn dominant_skill(&self) -> Option<SkillTag> {
        self.composites()
            .into_iter()
            .max_by(|left, right| {
                left.score
                    .cmp(&right.score)
                    .then_with(|| right.skill.cmp(&left.skill))
            })
            .map(|composite| composite.skill)
    }
}

const SYNCOPATION_WEIGHTS: &[(DifficultyFeature, f64)] = &[
    (DifficultyFeature::OffbeatOnsetShare, 3.0),
    (DifficultyFeature::OmittedDownbeatShare, 2.0),
    (DifficultyFeature::DisplacedAccentShare, 2.0),
    (DifficultyFeature::SubdivisionDepth, 0.5),
    (DifficultyFeature::PatternEntropy, 0.5),
];

const LIMB_INDEPENDENCE_WEIGHTS: &[(DifficultyFeature, f64)] = &[
    (DifficultyFeature::IndependentPatterns, 3.0),
    (DifficultyFeature::LimbCount, 2.0),
    (DifficultyFeature::SimultaneousHitShare, 2.0),
    (DifficultyFeature::StickingAlternation, 1.0),
];

const GROOVE_WEIGHTS: &[(DifficultyFeature, f64)] = &[
    (DifficultyFeature::Density, 2.0),
    (DifficultyFeature::VelocitySpread, 1.5),
    (DifficultyFeature::AccentGhostContrast, 1.5),
    (DifficultyFeature::OffbeatOnsetShare, 1.0),
    (DifficultyFeature::RepetitionShare, 1.0),
];

const RUDIMENTS_WEIGHTS: &[(DifficultyFeature, f64)] = &[
    (DifficultyFeature::SubdivisionDepth, 1.5),
    (DifficultyFeature::StickingAlternation, 2.0),
    (DifficultyFeature::FlamDensity, 1.5),
    (DifficultyFeature::DragDensity, 1.5),
    (DifficultyFeature::LongestSameHandRun, 1.0),
];

const READING_WEIGHTS: &[(DifficultyFeature, f64)] = &[
    (DifficultyFeature::SubdivisionDepth, 2.0),
    (DifficultyFeature::PatternEntropy, 2.0),
    (DifficultyFeature::OddGroupings, 1.0),
    (DifficultyFeature::PhraseLength, 1.0),
];

const FOOT_TECHNIQUE_WEIGHTS: &[(DifficultyFeature, f64)] = &[
    (DifficultyFeature::LimbCount, 1.0),
    (DifficultyFeature::SimultaneousHitShare, 2.0),
    (DifficultyFeature::IndependentPatterns, 1.0),
    (DifficultyFeature::Density, 1.0),
];

const FILLS_WEIGHTS: &[(DifficultyFeature, f64)] = &[
    (DifficultyFeature::Density, 2.0),
    (DifficultyFeature::PeakDensity, 1.0),
    (DifficultyFeature::PatternEntropy, 1.5),
    (DifficultyFeature::VelocitySpread, 1.0),
];

fn weights_for(skill: SkillTag) -> &'static [(DifficultyFeature, f64)] {
    match skill {
        SkillTag::Rudiments => RUDIMENTS_WEIGHTS,
        SkillTag::Syncopation => SYNCOPATION_WEIGHTS,
        SkillTag::LimbIndependence => LIMB_INDEPENDENCE_WEIGHTS,
        SkillTag::Groove => GROOVE_WEIGHTS,
        SkillTag::Reading => READING_WEIGHTS,
        SkillTag::FootTechnique => FOOT_TECHNIQUE_WEIGHTS,
        SkillTag::Fills => FILLS_WEIGHTS,
    }
}

fn composite(features: &DifficultyFeatures, skill: SkillTag) -> SkillComposite {
    let contributions: Vec<FeatureContribution> = weights_for(skill)
        .iter()
        .map(|(feature, weight)| FeatureContribution {
            feature: *feature,
            weight: *weight,
            normalized_value: features.normalized(*feature),
        })
        .collect();
    let total_weight: f64 = contributions.iter().map(|item| item.weight).sum();
    let weighted: f64 = contributions
        .iter()
        .map(FeatureContribution::weighted_value)
        .sum();
    let score = if total_weight > 0.0 {
        ((weighted / total_weight) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    } else {
        0
    };
    SkillComposite {
        skill,
        score,
        contributions,
    }
}

/// Compute the difficulty profile of any parsed exercise.
///
/// The same function serves built-in, parametric, imported and song-derived
/// material because it only depends on [`Exercise`], never on the catalogue.
pub fn compute(exercise: &Exercise, reference_bpm: f64) -> DifficultyProfile {
    let reference_bpm = if reference_bpm.is_finite() && reference_bpm > 0.0 {
        reference_bpm
    } else {
        DEFAULT_REFERENCE_BPM
    };
    let features = features(exercise, reference_bpm);
    DifficultyProfile {
        schema_version: DIFFICULTY_SCHEMA_VERSION,
        reference_bpm,
        features,
    }
}

/// Compute a profile at the default reference tempo.
pub fn compute_default(exercise: &Exercise) -> DifficultyProfile {
    compute(exercise, DEFAULT_REFERENCE_BPM)
}

fn features(exercise: &Exercise, reference_bpm: f64) -> DifficultyFeatures {
    let hits = &exercise.hits;
    if hits.is_empty() {
        return DifficultyFeatures::default();
    }
    let bar_beats = beats_per_bar(exercise).max(1.0);
    let bars = total_bars(exercise);
    let beats_per_second = reference_bpm / 60.0;
    let seconds = (bars as f64 * bar_beats / beats_per_second).max(1e-6);

    let sounding: Vec<&ExpectedHit> = hits.iter().filter(|hit| !hit.grace).collect();
    let onset_beats: Vec<f64> = sounding.iter().map(|hit| hit.beat).collect();

    let density = sounding.len() as f64 / seconds;
    let peak_density = peak_density(&onset_beats, beats_per_second);

    let mut subdivision_depth = 0u8;
    let mut odd_groupings = BTreeSet::new();
    for hit in &sounding {
        let position = hit.beat - hit.beat.floor();
        if let Some(denominator) = subdivision_denominator(position) {
            subdivision_depth = subdivision_depth.max(denominator);
            if !denominator.is_power_of_two() {
                odd_groupings.insert(denominator);
            }
        }
    }

    let offbeat = onset_beats
        .iter()
        .filter(|beat| !is_integer_beat(**beat))
        .count();
    let offbeat_onset_share = ratio(offbeat, onset_beats.len());

    let omitted_downbeats = (0..bars)
        .filter(|bar| {
            let start = *bar as f64 * bar_beats;
            !onset_beats.iter().any(|beat| (beat - start).abs() <= 1e-6)
        })
        .count();
    let omitted_downbeat_share = ratio(omitted_downbeats, bars);

    let accents: Vec<&ExpectedHit> = sounding.iter().copied().filter(|hit| hit.accent).collect();
    let displaced_accents = accents
        .iter()
        .filter(|hit| !is_integer_beat(hit.beat))
        .count();
    let displaced_accent_share = ratio(displaced_accents, accents.len());

    let mut limb_patterns: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for hit in &sounding {
        limb_patterns
            .entry(limb_key(hit))
            .or_default()
            .push(round3(hit.beat));
    }
    let limb_count = limb_patterns.len();
    let independent_patterns = limb_patterns
        .values()
        .map(|positions| {
            positions
                .iter()
                .map(|beat| format!("{beat:.3}"))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<BTreeSet<_>>()
        .len();

    let mut simultaneous = 0usize;
    let mut groups: BTreeMap<i64, usize> = BTreeMap::new();
    for hit in &sounding {
        *groups
            .entry((hit.beat * 1_000_000.0).round() as i64)
            .or_default() += 1;
    }
    for count in groups.values() {
        if *count > 1 {
            simultaneous += *count;
        }
    }
    let simultaneous_hit_share = ratio(simultaneous, sounding.len());

    let (sticking_alternation, longest_same_hand_run) = sticking(&sounding);
    let (flams, drags) = flam_and_drag_counts(hits);
    let flam_density = flams as f64 / seconds;
    let drag_density = drags as f64 / seconds;

    let velocities: Vec<u8> = sounding.iter().map(|hit| hit.velocity).collect();
    let velocity_spread = match (velocities.iter().min(), velocities.iter().max()) {
        (Some(min), Some(max)) => f64::from(max - min) / 127.0,
        _ => 0.0,
    };
    let accent_ghost_contrast = accent_contrast(&sounding);

    let bar_tokens = bar_tokens(hits, bars, bar_beats);
    let (pattern_entropy, repetition_share) = entropy_and_repetition(&bar_tokens);
    let phrase_length = phrase_length(&bar_tokens);
    let (ostinato_load, reading_line_load) = ostinato_and_reading_load(&sounding, bars, bar_beats);

    DifficultyFeatures {
        density: round6(density),
        peak_density: round6(peak_density),
        subdivision_depth,
        odd_groupings: odd_groupings.len() as u8,
        offbeat_onset_share: round6(offbeat_onset_share),
        omitted_downbeat_share: round6(omitted_downbeat_share),
        displaced_accent_share: round6(displaced_accent_share),
        limb_count: limb_count as u8,
        simultaneous_hit_share: round6(simultaneous_hit_share),
        independent_patterns: independent_patterns as u8,
        sticking_alternation: round6(sticking_alternation),
        longest_same_hand_run: longest_same_hand_run as u8,
        flam_density: round6(flam_density),
        drag_density: round6(drag_density),
        velocity_spread: round6(velocity_spread),
        accent_ghost_contrast: round6(accent_ghost_contrast),
        pattern_entropy: round6(pattern_entropy),
        repetition_share: round6(repetition_share),
        phrase_length,
        ostinato_load: round6(ostinato_load),
        reading_line_load: round6(reading_line_load),
    }
}

fn peak_density(beats: &[f64], beats_per_second: f64) -> f64 {
    if beats.is_empty() {
        return 0.0;
    }
    let mut sorted = beats.to_vec();
    sorted.sort_by(f64::total_cmp);
    let window = beats_per_second;
    let mut best = 0usize;
    let mut end = 0usize;
    for start in 0..sorted.len() {
        if end < start {
            end = start;
        }
        while end < sorted.len() && sorted[end] < sorted[start] + window {
            end += 1;
        }
        best = best.max(end - start);
    }
    best as f64
}

fn subdivision_denominator(position: f64) -> Option<u8> {
    const DENOMINATORS: [u8; 8] = [1, 2, 3, 4, 6, 8, 12, 16];
    DENOMINATORS.into_iter().find(|denominator| {
        let scaled = position * f64::from(*denominator);
        (scaled - scaled.round()).abs() <= 1e-6
    })
}

fn is_integer_beat(beat: f64) -> bool {
    let fraction = beat - beat.round();
    fraction.abs() <= 1e-6
}

fn limb_key(hit: &ExpectedHit) -> String {
    match hit.instrument {
        Instrument::Kick => "foot".into(),
        Instrument::PedalHat => "foot".into(),
        _ => match hit.hand {
            crate::Hand::L => "left-hand".into(),
            crate::Hand::R => "right-hand".into(),
            crate::Hand::Unknown => "hand".into(),
        },
    }
}

fn sticking(hits: &[&ExpectedHit]) -> (f64, usize) {
    let labelled: Vec<crate::Hand> = hits
        .iter()
        .filter(|hit| matches!(hit.hand, crate::Hand::L | crate::Hand::R))
        .map(|hit| hit.hand)
        .collect();
    if labelled.len() < 2 {
        return (0.0, labelled.len());
    }
    let mut alternating = 0usize;
    let mut longest_run = 1usize;
    let mut run = 1usize;
    for pair in labelled.windows(2) {
        if pair[0] != pair[1] {
            alternating += 1;
            run = 1;
        } else {
            run += 1;
            longest_run = longest_run.max(run);
        }
    }
    (
        alternating as f64 / (labelled.len() - 1) as f64,
        longest_run,
    )
}

/// Count flams (one grace before a principal) and drags (two or more graces
/// before a principal) on the same instrument.
///
/// Each grace is assigned to exactly one principal: the nearest following
/// principal on the same instrument within a quarter-beat window. A grace
/// that could otherwise be counted against more than one principal is only
/// counted against the first one it precedes.
fn flam_and_drag_counts(hits: &[ExpectedHit]) -> (usize, usize) {
    let mut flams = 0usize;
    let mut drags = 0usize;
    let principals: Vec<&ExpectedHit> = hits.iter().filter(|hit| !hit.grace).collect();
    // Assign every grace to at most one principal.
    let mut grace_counts = vec![0usize; principals.len()];
    for grace in hits.iter().filter(|hit| hit.grace) {
        let mut best: Option<usize> = None;
        let mut best_delta = 0.0f64;
        for (index, principal) in principals.iter().enumerate() {
            if principal.instrument != grace.instrument {
                continue;
            }
            let delta = principal.beat - grace.beat;
            if (0.0..=0.25).contains(&delta) && (best.is_none() || delta < best_delta) {
                best = Some(index);
                best_delta = delta;
            }
        }
        if let Some(index) = best {
            grace_counts[index] += 1;
        }
    }
    for count in grace_counts {
        match count {
            0 => {}
            1 => flams += 1,
            _ => drags += 1,
        }
    }
    (flams, drags)
}

fn accent_contrast(hits: &[&ExpectedHit]) -> f64 {
    // Group strokes by authored dynamic layer instead of requiring an accent
    // stroke. A tap/ghost groove has no accent, so comparing accents with
    // everything else would report zero contrast even though its ghost layer
    // is clearly softer than its ordinary strokes. The ghost threshold is the
    // same built-in convention the dynamics assessment uses.
    let mut layers: BTreeMap<u8, Vec<f64>> = BTreeMap::new();
    for hit in hits {
        let layer = if hit.velocity <= crate::dynamics::AUTHORED_GHOST_VELOCITY {
            0
        } else if hit.accent {
            2
        } else {
            1
        };
        layers
            .entry(layer)
            .or_default()
            .push(f64::from(hit.velocity));
    }
    let means: Vec<f64> = layers
        .values()
        .map(|values| values.iter().sum::<f64>() / values.len() as f64)
        .collect();
    let Some(min) = means.iter().copied().reduce(f64::min) else {
        return 0.0;
    };
    let max = means.iter().copied().reduce(f64::max).unwrap_or(min);
    ((max - min) / 127.0).clamp(0.0, 1.0)
}

/// Ostinato load versus reading-line load.
///
/// Each limb's bar-by-bar pattern is reduced to a token. A limb whose token
/// repeats across bars is an ostinato anchor; a limb whose token changes is a
/// reading line. The ostinato load is the highest repetition share, the
/// reading-line load the highest variation share. A fixed foot under a moving
/// hand therefore scores high on both, while a fully repeating exercise scores
/// high only on the ostinato.
fn ostinato_and_reading_load(hits: &[&ExpectedHit], bars: usize, bar_beats: f64) -> (f64, f64) {
    if hits.is_empty() || bars == 0 {
        return (0.0, 0.0);
    }
    let mut per_limb: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    for hit in hits {
        let bar = ((hit.beat / bar_beats).floor().max(0.0)) as usize;
        if bar >= bars {
            continue;
        }
        let position = hit.beat - bar as f64 * bar_beats;
        per_limb
            .entry(limb_key(hit))
            .or_insert_with(|| vec![Vec::new(); bars])[bar]
            .push(format!("{position:.3}:{:?}", hit.instrument));
    }
    let mut ostinato = 0.0f64;
    let mut reading = 0.0f64;
    for tokens in per_limb.values() {
        let unique: BTreeSet<String> = tokens
            .iter()
            .map(|token| {
                let mut sorted = token.clone();
                sorted.sort();
                sorted.join("|")
            })
            .collect();
        let repetition = 1.0 - unique.len() as f64 / bars as f64;
        ostinato = ostinato.max(repetition);
        reading = reading.max(1.0 - repetition);
    }
    (ostinato, reading)
}

fn bar_tokens(hits: &[ExpectedHit], bars: usize, bar_beats: f64) -> Vec<String> {
    let mut tokens = vec![Vec::new(); bars];
    for hit in hits {
        let bar = ((hit.beat / bar_beats).floor().max(0.0)) as usize;
        if let Some(token) = tokens.get_mut(bar) {
            let position = hit.beat - bar as f64 * bar_beats;
            token.push(format!("{position:.3}:{:?}", hit.instrument));
        }
    }
    tokens
        .into_iter()
        .map(|mut token| {
            token.sort();
            token.join("|")
        })
        .collect()
}

fn entropy_and_repetition(bar_tokens: &[String]) -> (f64, f64) {
    if bar_tokens.is_empty() {
        return (0.0, 0.0);
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for token in bar_tokens {
        *counts.entry(token.as_str()).or_default() += 1;
    }
    let total = bar_tokens.len() as f64;
    let entropy = counts
        .values()
        .map(|count| {
            let probability = *count as f64 / total;
            -probability * probability.log2()
        })
        .sum();
    let repetition = 1.0 - counts.len() as f64 / total;
    (entropy, repetition)
}

fn phrase_length(bar_tokens: &[String]) -> u32 {
    let total = bar_tokens.len();
    if total == 0 {
        return 0;
    }
    for period in 1..=total {
        let matches = (period..total)
            .filter(|index| bar_tokens[*index] == bar_tokens[index - period])
            .count();
        let comparisons = total - period;
        if comparisons == 0 || matches as f64 / comparisons as f64 >= 0.8 {
            return period as u32;
        }
    }
    total as u32
}

fn ratio(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 / total as f64
    }
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn round6(value: f64) -> f64 {
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// One exercise supplied to the calibration comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct CalibrationSample {
    pub stable_id: String,
    /// Existing hand band as an ordinal: 1 Beginner, 2 Intermediate,
    /// 3 Advanced.
    pub hand_band: u8,
    /// PAS learning order, when the exercise is a PAS rudiment.
    pub pas_learning_order: Option<u32>,
    pub profile: DifficultyProfile,
}

/// An exercise whose derived band differs from its hand-assigned band.
#[derive(Debug, Clone, PartialEq)]
pub struct CalibrationDisagreement {
    pub stable_id: String,
    pub hand_band: u8,
    pub derived_band: u8,
    pub calibration_index: f64,
}

/// Comparison of derived ordering with the existing hand bands and PAS order.
#[derive(Debug, Clone, PartialEq)]
pub struct CalibrationReport {
    pub samples: usize,
    pub band_agreements: usize,
    pub disagreements: Vec<CalibrationDisagreement>,
    /// Spearman rank correlation between the calibration index and the hand
    /// band ordinal.
    pub band_correlation: f64,
    /// Spearman rank correlation between the calibration index and PAS
    /// learning order. Later PAS material (a larger order) is traditionally
    /// harder, so a positive value indicates the expected agreement.
    pub pas_order_correlation: Option<f64>,
}

/// Compare derived difficulty ordering with the existing hand bands and PAS
/// learning order.
///
/// The hand bands are never rewritten: disagreements are returned explicitly
/// for human review. The derived band is the rank tertile of
/// [`DifficultyProfile::calibration_index`], not a stored or learner-visible
/// difficulty.
pub fn calibrate(samples: &[CalibrationSample]) -> CalibrationReport {
    if samples.is_empty() {
        return CalibrationReport {
            samples: 0,
            band_agreements: 0,
            disagreements: Vec::new(),
            band_correlation: 0.0,
            pas_order_correlation: None,
        };
    }
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by(|left, right| {
        samples[*left]
            .profile
            .calibration_index()
            .total_cmp(&samples[*right].profile.calibration_index())
            .then_with(|| samples[*left].stable_id.cmp(&samples[*right].stable_id))
    });
    let mut derived_band = vec![1u8; samples.len()];
    let third = samples.len().div_ceil(3).max(1);
    for (rank, index) in order.into_iter().enumerate() {
        derived_band[index] = if rank < third {
            1
        } else if rank < third * 2 {
            2
        } else {
            3
        };
    }

    let mut disagreements = Vec::new();
    let mut band_agreements = 0usize;
    for (index, sample) in samples.iter().enumerate() {
        if derived_band[index] == sample.hand_band {
            band_agreements += 1;
        } else {
            disagreements.push(CalibrationDisagreement {
                stable_id: sample.stable_id.clone(),
                hand_band: sample.hand_band,
                derived_band: derived_band[index],
                calibration_index: sample.profile.calibration_index(),
            });
        }
    }
    disagreements.sort_by(|left, right| {
        left.calibration_index
            .total_cmp(&right.calibration_index)
            .then_with(|| left.stable_id.cmp(&right.stable_id))
    });

    let indices: Vec<f64> = samples
        .iter()
        .map(|sample| sample.profile.calibration_index())
        .collect();
    let bands: Vec<f64> = samples
        .iter()
        .map(|sample| f64::from(sample.hand_band))
        .collect();
    let band_correlation = spearman(&indices, &bands);
    let pas: Vec<(f64, f64)> = samples
        .iter()
        .filter_map(|sample| {
            sample
                .pas_learning_order
                .map(|order| (sample.profile.calibration_index(), f64::from(order)))
        })
        .collect();
    let pas_order_correlation = if pas.len() >= 2 {
        let left: Vec<f64> = pas.iter().map(|pair| pair.0).collect();
        let right: Vec<f64> = pas.iter().map(|pair| pair.1).collect();
        Some(spearman(&left, &right))
    } else {
        None
    };

    CalibrationReport {
        samples: samples.len(),
        band_agreements,
        disagreements,
        band_correlation,
        pas_order_correlation,
    }
}

fn spearman(left: &[f64], right: &[f64]) -> f64 {
    if left.len() < 2 || left.len() != right.len() {
        return 0.0;
    }
    let left_ranks = ranks(left);
    let right_ranks = ranks(right);
    let n = left.len() as f64;
    let sum: f64 = left_ranks
        .iter()
        .zip(&right_ranks)
        .map(|(a, b)| (a - b) * (a - b))
        .sum();
    let denominator = n * (n * n - 1.0);
    if denominator == 0.0 {
        0.0
    } else {
        1.0 - 6.0 * sum / denominator
    }
}

fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|left, right| values[*left].total_cmp(&values[*right]));
    let mut ranks = vec![0.0; values.len()];
    let mut start = 0usize;
    while start < order.len() {
        let mut end = start + 1;
        while end < order.len() && values[order[end]] == values[order[start]] {
            end += 1;
        }
        let average = (start + 1 + end) as f64 / 2.0;
        for index in &order[start..end] {
            ranks[*index] = average;
        }
        start = end;
    }
    ranks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Articulation, ExpectedHit, Hand, TempoChange};

    fn hit(beat: f64, instrument: Instrument, hand: Hand, velocity: u8) -> ExpectedHit {
        ExpectedHit {
            id: format!("n{beat}-{instrument:?}-{hand:?}"),
            tick: (beat * 480.0).round() as u64,
            beat,
            notation_beat: beat,
            raw_duration_ticks: Some(60),
            notation_duration_beats: 0.25,
            instrument,
            articulation: Articulation::Unspecified,
            velocity,
            accent: velocity >= 105,
            grace: false,
            hand,
            channel: 9,
            note: 38,
        }
    }

    fn exercise(id: &str, numerator: u8, denominator: u8, hits: Vec<ExpectedHit>) -> Exercise {
        Exercise {
            id: id.into(),
            title: id.into(),
            content_hash: format!("hash-{id}"),
            schema_version: 1,
            ticks_per_beat: 480,
            tempo_bpm: 90.0,
            tempo_map: vec![TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 90.0,
            }],
            end_tick: 0,
            meter_numerator: numerator,
            meter_denominator: denominator,
            hits,
            track_names: vec!["Drums".into()],
            playable_tracks: Vec::new(),
            selected_track: 0,
            warnings: Vec::new(),
        }
    }

    /// Encode a minimal single-track MIDI file from `(beat, GM note, velocity,
    /// hand label)` events so the feature tests exercise the real parser
    /// pipeline used by imported files.
    fn synthetic_midi(notes: &[(f64, u8, u8, Option<&str>)]) -> Vec<u8> {
        use midly::{
            Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
            num::{u4, u7, u15, u24, u28},
        };
        let ppq = 480u16;
        let mut events: Vec<(u64, usize, TrackEventKind<'static>)> = vec![
            (
                0,
                0,
                TrackEventKind::Meta(MetaMessage::Tempo(u24::new(500_000))),
            ),
            (
                0,
                1,
                TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)),
            ),
        ];
        for (index, (beat, key, velocity, hand)) in notes.iter().enumerate() {
            let tick = (beat * f64::from(ppq)).round() as u64;
            let sequence = index * 10;
            if let Some(hand) = hand {
                let text: &'static [u8] = match *hand {
                    "R" => b"R",
                    "L" => b"L",
                    _ => b"F",
                };
                events.push((
                    tick,
                    sequence,
                    TrackEventKind::Meta(MetaMessage::Lyric(text)),
                ));
            }
            events.push((
                tick,
                sequence + 1,
                TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(*key),
                        vel: u7::new(*velocity),
                    },
                },
            ));
            events.push((
                tick + 60,
                sequence + 2,
                TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOff {
                        key: u7::new(*key),
                        vel: u7::new(0),
                    },
                },
            ));
        }
        events.sort_by_key(|(tick, sequence, _)| (*tick, *sequence));
        let mut track = Vec::new();
        let mut previous = 0u64;
        for (tick, _, kind) in events {
            track.push(TrackEvent {
                delta: u28::new((tick - previous) as u32),
                kind,
            });
            previous = tick;
        }
        track.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(ppq))),
            tracks: vec![track],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).expect("synthetic MIDI writes");
        bytes
    }

    #[test]
    fn synthetic_midi_bytes_flow_through_the_parser_into_the_features() {
        let on_beat: Vec<(f64, u8, u8, Option<&str>)> = (0..8)
            .map(|beat| (beat as f64, 38, 90, Some("R")))
            .collect();
        let off_beat: Vec<(f64, u8, u8, Option<&str>)> = (0..8)
            .map(|beat| (beat as f64 + 0.5, 38, 90, Some("R")))
            .collect();
        let on = compute_default(
            &crate::parse_midi(&synthetic_midi(&on_beat), "on.mid", None).expect("parses"),
        );
        let off = compute_default(
            &crate::parse_midi(&synthetic_midi(&off_beat), "off.mid", None).expect("parses"),
        );
        assert_eq!(on.features.offbeat_onset_share, 0.0);
        assert_eq!(off.features.offbeat_onset_share, 1.0);

        let mut two_limbs = Vec::new();
        for beat in 0..8 {
            two_limbs.push((beat as f64, 38, 100, Some("R")));
            two_limbs.push((beat as f64 + 0.5, 36, 100, None));
        }
        let combined = compute_default(
            &crate::parse_midi(&synthetic_midi(&two_limbs), "limbs.mid", None).expect("parses"),
        );
        assert_eq!(on.features.limb_count, 1);
        assert!(combined.features.limb_count >= 2);
        assert!(combined.features.independent_patterns >= 2);
    }

    #[test]
    fn synthetic_midi_exposes_density_and_entropy_differences() {
        // Four bars of quarter notes versus four bars of sixteenth notes on the
        // same instrument: the parsed note data must show the density change.
        let sparse: Vec<(f64, u8, u8, Option<&str>)> = (0..16)
            .map(|beat| (beat as f64, 38, 90, Some("R")))
            .collect();
        let dense: Vec<(f64, u8, u8, Option<&str>)> = (0..64)
            .map(|sixteenth| (sixteenth as f64 / 4.0, 38, 90, Some("R")))
            .collect();
        let sparse = compute_default(
            &crate::parse_midi(&synthetic_midi(&sparse), "sparse.mid", None).expect("parses"),
        );
        let dense = compute_default(
            &crate::parse_midi(&synthetic_midi(&dense), "dense.mid", None).expect("parses"),
        );
        assert!(dense.features.density > sparse.features.density);
        assert!(dense.features.peak_density > sparse.features.peak_density);

        // Every bar identical versus a different pattern in each bar.
        let mut repetitive = Vec::new();
        let mut varied = Vec::new();
        for bar in 0..4 {
            for offset in [0.0, 1.0] {
                repetitive.push((bar as f64 * 4.0 + offset, 38, 90, Some("R")));
            }
            for step in 0..(bar + 1) {
                varied.push((bar as f64 * 4.0 + step as f64 * 0.5, 38, 90, Some("R")));
            }
        }
        let repetitive = compute_default(
            &crate::parse_midi(&synthetic_midi(&repetitive), "repetitive.mid", None)
                .expect("parses"),
        );
        let varied = compute_default(
            &crate::parse_midi(&synthetic_midi(&varied), "varied.mid", None).expect("parses"),
        );
        assert!(
            varied.features.pattern_entropy > repetitive.features.pattern_entropy,
            "varied {} vs repetitive {}",
            varied.features.pattern_entropy,
            repetitive.features.pattern_entropy
        );
        assert!(repetitive.features.repetition_share > varied.features.repetition_share);
    }

    /// Even eighths on every beat for four bars: on-beat, one hand, repetitive.
    fn on_beat() -> Exercise {
        let mut hits = Vec::new();
        for bar in 0..4 {
            for beat in 0..4 {
                hits.push(hit((bar * 4 + beat) as f64, Instrument::Snare, Hand::R, 90));
            }
        }
        exercise("on-beat", 4, 4, hits)
    }

    /// The same density displaced to the off-beats.
    fn off_beat() -> Exercise {
        let mut hits = Vec::new();
        for bar in 0..4 {
            for beat in 0..4 {
                hits.push(hit(
                    (bar * 4 + beat) as f64 + 0.5,
                    Instrument::Snare,
                    Hand::R,
                    90,
                ));
            }
        }
        exercise("off-beat", 4, 4, hits)
    }

    fn alternating_limbs() -> Exercise {
        let mut hits = Vec::new();
        for bar in 0..4 {
            for beat in 0..4 {
                hits.push(hit(
                    (bar * 4 + beat) as f64,
                    Instrument::Snare,
                    Hand::R,
                    100,
                ));
                hits.push(hit(
                    (bar * 4 + beat) as f64 + 0.5,
                    Instrument::Kick,
                    Hand::Unknown,
                    100,
                ));
            }
        }
        exercise("limbs", 4, 4, hits)
    }

    #[test]
    fn ornament_graces_are_counted_once() {
        // A grace 80 ticks before a principal must not be counted again
        // against a following principal 104 ticks after the grace.
        let mut hits = Vec::new();
        // grace at beat 0.0
        let mut grace = hit(0.0, Instrument::Snare, Hand::R, 80);
        grace.grace = true;
        hits.push(grace);
        // first principal at 1/6? We'll use 0.1667 beat (80 ticks at 480ppq = 1/6)
        let mut p1 = hit(1.0 / 6.0, Instrument::Snare, Hand::R, 100);
        p1.id = "p1".into();
        hits.push(p1);
        // second principal at 104 ticks = 0.2167 beat
        let mut p2 = hit(104.0 / 480.0, Instrument::Snare, Hand::R, 100);
        p2.id = "p2".into();
        hits.push(p2);
        let exercise = exercise("ornament-once", 4, 4, hits);
        let (flams, drags) = flam_and_drag_counts(&exercise.hits);
        assert_eq!((flams, drags), (1, 0));
    }

    #[test]
    fn computation_is_deterministic() {
        let first = compute_default(&alternating_limbs());
        let second = compute_default(&alternating_limbs());
        assert_eq!(first, second);
        assert_eq!(
            serde_json::to_string(&first).unwrap(),
            serde_json::to_string(&second).unwrap()
        );
    }

    #[test]
    fn on_beat_and_off_beat_are_distinguished() {
        let on = compute_default(&on_beat()).features;
        let off = compute_default(&off_beat()).features;
        assert_eq!(on.offbeat_onset_share, 0.0);
        assert_eq!(off.offbeat_onset_share, 1.0);
        assert_eq!(on.omitted_downbeat_share, 0.0);
        assert_eq!(off.omitted_downbeat_share, 1.0);
        let on_sync = compute_default(&on_beat())
            .composite(SkillTag::Syncopation)
            .score;
        let off_sync = compute_default(&off_beat())
            .composite(SkillTag::Syncopation)
            .score;
        assert!(
            off_sync > on_sync,
            "off-beat {off_sync} vs on-beat {on_sync}"
        );
    }

    #[test]
    fn ghost_contrast_is_measured_without_an_accent_stroke() {
        let uniform = [
            hit(0.0, Instrument::Snare, Hand::L, 80),
            hit(0.5, Instrument::Snare, Hand::L, 80),
        ];
        assert_eq!(accent_contrast(&uniform.iter().collect::<Vec<_>>()), 0.0);

        let with_ghost = [
            hit(0.0, Instrument::Snare, Hand::L, 80),
            hit(0.5, Instrument::Snare, Hand::L, 45),
        ];
        let ghost = accent_contrast(&with_ghost.iter().collect::<Vec<_>>());
        assert!(ghost > 0.2, "tap/ghost contrast {ghost}");

        // An accent/tap exercise keeps the contrast it had before ghosts were
        // recognised: the loudest layer is still compared with the softest.
        let accent_and_tap = [
            hit(0.0, Instrument::Snare, Hand::R, 110),
            hit(0.5, Instrument::Snare, Hand::R, 80),
        ];
        let accent = accent_contrast(&accent_and_tap.iter().collect::<Vec<_>>());
        assert!(
            (accent - 30.0 / 127.0).abs() < 1e-9,
            "accent contrast {accent}"
        );
    }

    #[test]
    fn one_limb_differs_from_independent_limbs() {
        let single = compute_default(&on_beat()).features;
        let multiple = compute_default(&alternating_limbs()).features;
        assert_eq!(single.limb_count, 1);
        assert_eq!(single.independent_patterns, 1);
        assert!(multiple.limb_count >= 2, "{multiple:?}");
        assert!(
            multiple.independent_patterns >= 2,
            "independent patterns: {multiple:?}"
        );
        let single_score = compute_default(&on_beat())
            .composite(SkillTag::LimbIndependence)
            .score;
        let multiple_score = compute_default(&alternating_limbs())
            .composite(SkillTag::LimbIndependence)
            .score;
        assert!(multiple_score > single_score);
    }

    #[test]
    fn sparse_and_dense_material_have_different_density() {
        let sparse = compute_default(&on_beat()).features;
        let mut dense_hits = Vec::new();
        for bar in 0..4 {
            for sixteenth in 0..16 {
                dense_hits.push(hit(
                    (bar * 16 + sixteenth) as f64 / 4.0,
                    Instrument::Snare,
                    Hand::R,
                    90,
                ));
            }
        }
        let dense = compute_default(&exercise("dense", 4, 4, dense_hits)).features;
        assert!(dense.density > sparse.density);
        assert!(dense.peak_density > sparse.peak_density);
    }

    #[test]
    fn repetitive_and_high_entropy_patterns_are_distinguished() {
        let repetitive = compute_default(&on_beat()).features;
        let mut varied_hits = Vec::new();
        for bar in 0..4 {
            for sixteenth in 0..16 {
                if (bar * 16 + sixteenth) % (bar + 2) == 0 || sixteenth % 3 == 0 {
                    varied_hits.push(hit(
                        (bar * 16 + sixteenth) as f64 / 4.0,
                        Instrument::Snare,
                        Hand::R,
                        90,
                    ));
                }
            }
        }
        let varied = compute_default(&exercise("varied", 4, 4, varied_hits)).features;
        assert!(
            varied.pattern_entropy > repetitive.pattern_entropy,
            "varied {} vs repetitive {}",
            varied.pattern_entropy,
            repetitive.pattern_entropy
        );
        assert!(repetitive.repetition_share > varied.repetition_share);
    }

    #[test]
    fn composites_are_bounded_and_explainable() {
        let profile = compute_default(&alternating_limbs());
        let composites = profile.composites();
        assert_eq!(composites.len(), SkillTag::ALL.len());
        for composite in &composites {
            assert!(composite.score <= 100);
            assert!(!composite.contributions.is_empty());
            let ranked = composite.ranked_contributions();
            assert!(ranked[0].weighted_value() >= ranked[ranked.len() - 1].weighted_value());
            for contribution in &composite.contributions {
                assert!((0.0..=1.0).contains(&contribution.normalized_value));
            }
        }
        assert!(profile.dominant_skill().is_some());
    }

    #[test]
    fn an_imported_midi_fixture_uses_the_same_path() {
        // A real MIDI file from the retired rudiment fixtures proves that the
        // parser output of imported material is scored by the same code.
        let exercise = crate::parse_midi(
            include_bytes!("../../../tests/fixtures/retired-rudiment-midi/08_flam_paradiddle.mid"),
            "08_flam_paradiddle.mid",
            None,
        )
        .expect("fixture parses");
        let profile = compute_default(&exercise);
        assert!(profile.features.density > 0.0);
        assert_eq!(profile.schema_version, DIFFICULTY_SCHEMA_VERSION);
        assert_eq!(profile, compute_default(&exercise));
    }

    #[test]
    fn calibration_lists_disagreements_instead_of_rebanding() {
        let sample =
            |id: &str, band: u8, pas: Option<u32>, exercise: &Exercise| CalibrationSample {
                stable_id: id.into(),
                hand_band: band,
                pas_learning_order: pas,
                profile: compute_default(exercise),
            };
        let samples = vec![
            sample("on-beat", 1, Some(1), &on_beat()),
            sample("off-beat", 3, Some(2), &off_beat()),
            sample("limbs", 2, Some(3), &alternating_limbs()),
        ];
        let report = calibrate(&samples);
        assert_eq!(report.samples, 3);
        assert_eq!(
            report.band_agreements + report.disagreements.len(),
            report.samples
        );
        assert!(report.band_correlation.is_finite());
        assert!(report.pas_order_correlation.is_some());
        // The hand bands are returned unchanged in the report.
        assert!(report.disagreements.iter().all(|item| {
            samples.iter().any(|sample| {
                sample.stable_id == item.stable_id && sample.hand_band == item.hand_band
            })
        }));
    }

    #[test]
    fn ostinato_and_reading_line_loads_distinguish_fixed_from_moving_limbs() {
        // A kick on every downbeat repeats in every bar; the hand line changes
        // shape each bar. The same exercise therefore carries a strong
        // ostinato anchor and a strong reading line.
        let mut mixed = Vec::new();
        for bar in 0..4 {
            mixed.push(hit(bar as f64 * 4.0, Instrument::Kick, Hand::Unknown, 90));
            for offset in 0..=bar {
                mixed.push(hit(
                    bar as f64 * 4.0 + offset as f64 * 0.5,
                    Instrument::Snare,
                    Hand::R,
                    90,
                ));
            }
        }
        let mixed = compute_default(&exercise("mixed", 4, 4, mixed)).features;
        assert!(mixed.ostinato_load >= 0.7, "{mixed:?}");
        assert!(mixed.reading_line_load >= 0.9, "{mixed:?}");

        // A fully repeating two-limb pattern has the same anchor but no moving
        // reading line.
        let mut repeating = Vec::new();
        for bar in 0..4 {
            repeating.push(hit(bar as f64 * 4.0, Instrument::Kick, Hand::Unknown, 90));
            repeating.push(hit(bar as f64 * 4.0, Instrument::Snare, Hand::R, 90));
            repeating.push(hit(bar as f64 * 4.0 + 2.0, Instrument::Snare, Hand::R, 90));
        }
        let repeating = compute_default(&exercise("repeating", 4, 4, repeating)).features;
        assert!(repeating.ostinato_load >= 0.7, "{repeating:?}");
        assert!(repeating.reading_line_load <= 0.3, "{repeating:?}");
        assert!(mixed.reading_line_load > repeating.reading_line_load);
    }
}
