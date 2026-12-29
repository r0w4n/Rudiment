//! Reproducible matched-assessment comparison (#729).
//!
//! The authoring schema checks that an assessment names a teaching or
//! consolidation reference with the same primary dimension, meter and grid.
//! This module adds the deterministic musical comparison: equal structural and
//! surface counts, bounded local-clustering tolerance, separate total
//! difficulty measurement, and reading-line novelty. It is a reviewer aid and
//! regression oracle; it does not generate teaching content or award evidence.

use std::collections::{BTreeMap, BTreeSet};

use crate::Exercise;
use crate::authoring::{ExerciseAuthoringProfile, LearningRole, LineRole, Meter};
use crate::authoring_validation::{
    MusicalEvidence, OnsetKey, QuarterPosition, ordered_reading_fingerprint,
};
use crate::difficulty::DifficultyProfile;
use crate::metadata::SkillTag;

/// Exposure of an assessment form from saved history. A matching current-scoring
/// result is Known; any matching stale/incomplete record or an unidentifiable
/// history record is Uncertain; only an untouched form is Unseen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeExposure {
    Unseen,
    Uncertain,
    Known,
}

/// Deterministic exposure classification over `(exercise_id, content_hash,
/// scoring_version, score)` observations. Prior results are preserved as
/// history and are never deleted or reset by an assessment.
pub fn historical_probe_exposure<'a>(
    exercise_id: &str,
    content_hash: &str,
    history: impl IntoIterator<Item = (&'a str, &'a str, &'a str, Option<f64>)>,
) -> ProbeExposure {
    let mut uncertain = false;
    for (record_id, record_hash, scoring_version, score) in history {
        let id_match = record_id == exercise_id;
        let hash_match = !content_hash.is_empty() && record_hash == content_hash;
        if id_match || hash_match {
            if scoring_version == crate::SCORING_VERSION && score.is_some() {
                return ProbeExposure::Known;
            }
            uncertain = true;
        } else if record_id.is_empty() && record_hash.is_empty() {
            uncertain = true;
        }
    }
    if uncertain {
        ProbeExposure::Uncertain
    } else {
        ProbeExposure::Unseen
    }
}

/// Explicit tolerances for a matched pair. Counts, rests, simultaneous limbs,
/// dynamics and fixed system are exact; only local clustering and the
/// diagnostic total difficulty may vary inside these small bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchedTolerances {
    pub max_peak_attacks_per_beat_delta: u32,
    pub max_peak_attacks_per_bar_delta: u32,
    pub max_bar_density_range_delta: u32,
    pub max_total_difficulty_delta: f64,
}

pub const DEFAULT_TOLERANCES: MatchedTolerances = MatchedTolerances {
    max_peak_attacks_per_beat_delta: 1,
    max_peak_attacks_per_bar_delta: 1,
    max_bar_density_range_delta: 1,
    max_total_difficulty_delta: 10.0,
};

#[derive(Debug, Clone, PartialEq)]
pub struct AssessmentMetrics {
    pub bars: u32,
    pub meter: Meter,
    pub subdivisions_per_beat: u8,
    pub total_attacks: usize,
    pub reading_attacks: usize,
    pub offbeat_reading_attacks: usize,
    pub reading_rests: usize,
    pub simultaneous_attack_events: usize,
    pub max_simultaneous_limbs: usize,
    pub distinct_velocities: usize,
    pub min_velocity: u8,
    pub max_velocity: u8,
    /// Local clustering, kept separate from total difficulty.
    pub peak_attacks_per_beat: u32,
    pub peak_attacks_per_bar: u32,
    pub bar_density_range: u32,
    /// Diagnostic mean of the per-skill difficulty composites.
    pub total_difficulty: f64,
    /// Per-skill composite scores in canonical skill order.
    pub skill_composites: Vec<(SkillTag, u8)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchedAssessmentViolation {
    ReferenceRoleNotTeachingOrConsolidation {
        role: LearningRole,
    },
    AssessmentRoleRequired {
        role: LearningRole,
    },
    AssessmentReferenceMissing,
    AssessmentReferenceDiffers {
        expected: String,
        found: String,
    },
    PrimaryDimensionDiffers,
    MeterDiffers,
    GridDiffers,
    BarsDiffer {
        reference: u32,
        assessment: u32,
    },
    TempoDiffers {
        reference: f64,
        assessment: f64,
    },
    FixedSystemDiffers,
    FixedDimensionsDiffer,
    AttackCountDiffers {
        reference: usize,
        assessment: usize,
    },
    ReadingAttackCountDiffers {
        reference: usize,
        assessment: usize,
    },
    OffbeatCountDiffers {
        reference: usize,
        assessment: usize,
    },
    ReadingRestCountDiffers {
        reference: usize,
        assessment: usize,
    },
    SimultaneousCountDiffers {
        reference: usize,
        assessment: usize,
    },
    SimultaneousLimbCountDiffers {
        reference: usize,
        assessment: usize,
    },
    VelocityProfileDiffers {
        reference: String,
        assessment: String,
    },
    LocalClusteringOutOfTolerance {
        metric: &'static str,
        reference: u32,
        assessment: u32,
        tolerance: u32,
    },
    TotalDifficultyOutOfTolerance {
        reference: f64,
        assessment: f64,
        tolerance: f64,
    },
    CopiedReadingLine,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchedAssessmentReport {
    pub reference_id: String,
    pub assessment_id: String,
    pub reference: AssessmentMetrics,
    pub assessment: AssessmentMetrics,
    pub tolerances: MatchedTolerances,
    pub reference_reading_fingerprint: Vec<(u32, QuarterPosition)>,
    pub assessment_reading_fingerprint: Vec<(u32, QuarterPosition)>,
    pub violations: Vec<MatchedAssessmentViolation>,
}

impl MatchedAssessmentReport {
    pub fn is_equal_demand(&self) -> bool {
        self.violations.is_empty()
    }
}

fn bar_count(exercise: &Exercise) -> u32 {
    if exercise.ticks_per_beat == 0
        || exercise.meter_denominator == 0
        || exercise.meter_numerator == 0
    {
        return 0;
    }
    let bar_ticks = u64::from(exercise.ticks_per_beat) * 4 * u64::from(exercise.meter_numerator)
        / u64::from(exercise.meter_denominator);
    exercise.end_tick.checked_div(bar_ticks).unwrap_or(0) as u32
}

fn reading_keys(profile: &ExerciseAuthoringProfile) -> BTreeSet<OnsetKey> {
    profile
        .expected_attacks
        .iter()
        .filter(|attack| attack.line == LineRole::Reading)
        .map(|attack| OnsetKey {
            bar: attack.event.bar,
            offset: QuarterPosition::from_beat_offset(attack.event.offset, profile.meter),
            note: attack.event.note,
            channel: 9,
        })
        .collect()
}

fn beat_index(position: QuarterPosition) -> u32 {
    (position.numerator() / position.denominator()) as u32
}

fn is_offbeat(position: QuarterPosition) -> bool {
    !position.numerator().is_multiple_of(position.denominator())
}

pub fn metrics(
    profile: &ExerciseAuthoringProfile,
    exercise: &Exercise,
    difficulty: &DifficultyProfile,
) -> AssessmentMetrics {
    let bars = bar_count(exercise);
    let mut per_beat: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut per_bar: BTreeMap<u32, u32> = BTreeMap::new();
    let mut per_onset: BTreeMap<(u32, QuarterPosition), BTreeSet<&'static str>> = BTreeMap::new();
    let mut reading_attacks = 0;
    let mut offbeat_reading = 0;
    for attack in &profile.expected_attacks {
        let position = QuarterPosition::from_beat_offset(attack.event.offset, profile.meter);
        *per_beat
            .entry((attack.event.bar, beat_index(position)))
            .or_default() += 1;
        *per_bar.entry(attack.event.bar).or_default() += 1;
        let limb = profile
            .limb_assignments
            .iter()
            .find(|assignment| {
                assignment.event.bar == attack.event.bar
                    && assignment.event.note == attack.event.note
                    && QuarterPosition::from_beat_offset(assignment.event.offset, profile.meter)
                        == position
            })
            .map(|assignment| match assignment.limb {
                crate::authoring::Limb::Rh => "RH",
                crate::authoring::Limb::Lh => "LH",
                crate::authoring::Limb::Rf => "RF",
                crate::authoring::Limb::Lf => "LF",
            })
            .unwrap_or("unknown");
        per_onset
            .entry((attack.event.bar, position))
            .or_default()
            .insert(limb);
        if attack.line == LineRole::Reading {
            reading_attacks += 1;
            if is_offbeat(position) {
                offbeat_reading += 1;
            }
        }
    }
    let peak_attacks_per_beat = per_beat.values().copied().max().unwrap_or(0);
    let peak_attacks_per_bar = per_bar.values().copied().max().unwrap_or(0);
    let min_attacks_per_bar = (1..=bars)
        .map(|bar| per_bar.get(&bar).copied().unwrap_or(0))
        .min()
        .unwrap_or(0);
    let max_attacks_per_bar = (1..=bars)
        .map(|bar| per_bar.get(&bar).copied().unwrap_or(0))
        .max()
        .unwrap_or(0);
    let simultaneous_attack_events = per_onset
        .values()
        .filter(|limbs| limbs.len() > 1)
        .map(|limbs| limbs.len())
        .sum();
    let max_simultaneous_limbs = per_onset
        .values()
        .map(|limbs| limbs.len())
        .max()
        .unwrap_or(0);
    let reading_rests = profile
        .expected_silences
        .iter()
        .filter(|silence| silence.line == LineRole::Reading)
        .count();
    let mut velocities: Vec<u8> = exercise.hits.iter().map(|hit| hit.velocity).collect();
    velocities.sort_unstable();
    velocities.dedup();
    let composites = difficulty.composites();
    let skill_composites = composites
        .iter()
        .map(|composite| (composite.skill, composite.score))
        .collect();
    AssessmentMetrics {
        bars,
        meter: profile.meter,
        subdivisions_per_beat: profile.grid.subdivisions_per_beat,
        total_attacks: profile.expected_attacks.len(),
        reading_attacks,
        offbeat_reading_attacks: offbeat_reading,
        reading_rests,
        simultaneous_attack_events,
        max_simultaneous_limbs,
        distinct_velocities: velocities.len(),
        min_velocity: velocities.first().copied().unwrap_or(0),
        max_velocity: velocities.last().copied().unwrap_or(0),
        peak_attacks_per_beat,
        peak_attacks_per_bar,
        bar_density_range: max_attacks_per_bar - min_attacks_per_bar,
        total_difficulty: difficulty.calibration_index(),
        skill_composites,
    }
}

pub fn compare_matched_assessment(
    reference_profile: &ExerciseAuthoringProfile,
    reference_exercise: &Exercise,
    reference_difficulty: &DifficultyProfile,
    assessment_profile: &ExerciseAuthoringProfile,
    assessment_exercise: &Exercise,
    assessment_difficulty: &DifficultyProfile,
    tolerances: MatchedTolerances,
) -> MatchedAssessmentReport {
    let mut violations = Vec::new();
    if reference_profile.role == LearningRole::Assessment {
        violations.push(
            MatchedAssessmentViolation::ReferenceRoleNotTeachingOrConsolidation {
                role: reference_profile.role,
            },
        );
    }
    if assessment_profile.role != LearningRole::Assessment {
        violations.push(MatchedAssessmentViolation::AssessmentRoleRequired {
            role: assessment_profile.role,
        });
    }
    match &assessment_profile.assessment_reference {
        None => violations.push(MatchedAssessmentViolation::AssessmentReferenceMissing),
        Some(found) if found != &reference_profile.exercise_id => {
            violations.push(MatchedAssessmentViolation::AssessmentReferenceDiffers {
                expected: reference_profile.exercise_id.clone(),
                found: found.clone(),
            })
        }
        Some(_) => {}
    }
    if assessment_profile.primary_dimension != reference_profile.primary_dimension {
        violations.push(MatchedAssessmentViolation::PrimaryDimensionDiffers);
    }
    if assessment_profile.meter != reference_profile.meter {
        violations.push(MatchedAssessmentViolation::MeterDiffers);
    }
    if assessment_profile.grid != reference_profile.grid {
        violations.push(MatchedAssessmentViolation::GridDiffers);
    }
    if assessment_profile.system_id != reference_profile.system_id
        || assessment_profile.fixed_limbs != reference_profile.fixed_limbs
        || assessment_profile.reading_limb != reference_profile.reading_limb
    {
        violations.push(MatchedAssessmentViolation::FixedSystemDiffers);
    }
    if assessment_profile.fixed_dimensions != reference_profile.fixed_dimensions {
        violations.push(MatchedAssessmentViolation::FixedDimensionsDiffer);
    }
    if (reference_exercise.tempo_bpm - assessment_exercise.tempo_bpm).abs() > 0.01 {
        violations.push(MatchedAssessmentViolation::TempoDiffers {
            reference: reference_exercise.tempo_bpm,
            assessment: assessment_exercise.tempo_bpm,
        });
    }

    let reference = metrics(reference_profile, reference_exercise, reference_difficulty);
    let assessment = metrics(
        assessment_profile,
        assessment_exercise,
        assessment_difficulty,
    );
    if reference.bars != assessment.bars {
        violations.push(MatchedAssessmentViolation::BarsDiffer {
            reference: reference.bars,
            assessment: assessment.bars,
        });
    }
    if reference.total_attacks != assessment.total_attacks {
        violations.push(MatchedAssessmentViolation::AttackCountDiffers {
            reference: reference.total_attacks,
            assessment: assessment.total_attacks,
        });
    }
    if reference.reading_attacks != assessment.reading_attacks {
        violations.push(MatchedAssessmentViolation::ReadingAttackCountDiffers {
            reference: reference.reading_attacks,
            assessment: assessment.reading_attacks,
        });
    }
    if reference.offbeat_reading_attacks != assessment.offbeat_reading_attacks {
        violations.push(MatchedAssessmentViolation::OffbeatCountDiffers {
            reference: reference.offbeat_reading_attacks,
            assessment: assessment.offbeat_reading_attacks,
        });
    }
    if reference.reading_rests != assessment.reading_rests {
        violations.push(MatchedAssessmentViolation::ReadingRestCountDiffers {
            reference: reference.reading_rests,
            assessment: assessment.reading_rests,
        });
    }
    if reference.simultaneous_attack_events != assessment.simultaneous_attack_events {
        violations.push(MatchedAssessmentViolation::SimultaneousCountDiffers {
            reference: reference.simultaneous_attack_events,
            assessment: assessment.simultaneous_attack_events,
        });
    }
    if reference.max_simultaneous_limbs != assessment.max_simultaneous_limbs {
        violations.push(MatchedAssessmentViolation::SimultaneousLimbCountDiffers {
            reference: reference.max_simultaneous_limbs,
            assessment: assessment.max_simultaneous_limbs,
        });
    }
    let velocity_profile = |m: &AssessmentMetrics| {
        format!(
            "{} levels {}..{}",
            m.distinct_velocities, m.min_velocity, m.max_velocity
        )
    };
    if velocity_profile(&reference) != velocity_profile(&assessment) {
        violations.push(MatchedAssessmentViolation::VelocityProfileDiffers {
            reference: velocity_profile(&reference),
            assessment: velocity_profile(&assessment),
        });
    }
    for (metric, ref_value, assessment_value, tolerance) in [
        (
            "peak_attacks_per_beat",
            reference.peak_attacks_per_beat,
            assessment.peak_attacks_per_beat,
            tolerances.max_peak_attacks_per_beat_delta,
        ),
        (
            "peak_attacks_per_bar",
            reference.peak_attacks_per_bar,
            assessment.peak_attacks_per_bar,
            tolerances.max_peak_attacks_per_bar_delta,
        ),
        (
            "bar_density_range",
            reference.bar_density_range,
            assessment.bar_density_range,
            tolerances.max_bar_density_range_delta,
        ),
    ] {
        if ref_value.abs_diff(assessment_value) > tolerance {
            violations.push(MatchedAssessmentViolation::LocalClusteringOutOfTolerance {
                metric,
                reference: ref_value,
                assessment: assessment_value,
                tolerance,
            });
        }
    }
    if (reference.total_difficulty - assessment.total_difficulty).abs()
        > tolerances.max_total_difficulty_delta
    {
        violations.push(MatchedAssessmentViolation::TotalDifficultyOutOfTolerance {
            reference: reference.total_difficulty,
            assessment: assessment.total_difficulty,
            tolerance: tolerances.max_total_difficulty_delta,
        });
    }

    let reference_evidence = MusicalEvidence::from_exercise(reference_exercise);
    let assessment_evidence = MusicalEvidence::from_exercise(assessment_exercise);
    let reference_reading_fingerprint =
        ordered_reading_fingerprint(&reference_evidence, &reading_keys(reference_profile));
    let assessment_reading_fingerprint =
        ordered_reading_fingerprint(&assessment_evidence, &reading_keys(assessment_profile));
    if reference_reading_fingerprint == assessment_reading_fingerprint {
        violations.push(MatchedAssessmentViolation::CopiedReadingLine);
    }

    MatchedAssessmentReport {
        reference_id: reference_profile.exercise_id.clone(),
        assessment_id: assessment_profile.exercise_id.clone(),
        reference,
        assessment,
        tolerances,
        reference_reading_fingerprint,
        assessment_reading_fingerprint,
        violations,
    }
}

/// A paired bar-region edit. `removed` and `added` are the reading positions
/// that differ from the common parent inside that bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarEdit {
    pub bar: u32,
    pub removed: Vec<QuarterPosition>,
    pub added: Vec<QuarterPosition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarRegionComparison {
    pub reference_bars: Vec<u32>,
    pub assessment_bars: Vec<u32>,
    pub reference_edits: Vec<BarEdit>,
    pub assessment_edits: Vec<BarEdit>,
    pub violations: Vec<String>,
}

impl BarRegionComparison {
    pub fn matches(&self) -> bool {
        self.violations.is_empty()
    }
}

fn reading_positions_in_bar(
    profile: &ExerciseAuthoringProfile,
    bar: u32,
) -> BTreeSet<QuarterPosition> {
    profile
        .expected_attacks
        .iter()
        .filter(|attack| attack.line == LineRole::Reading && attack.event.bar == bar)
        .map(|attack| QuarterPosition::from_beat_offset(attack.event.offset, profile.meter))
        .collect()
}

/// Compare paired changed-bar regions against a shared parent. Used for S04:
/// assessment bars 2 and 4 against reference bars 1 and 3 relative to
/// `s03_isolated_offbeat_placement`. Every paired edit must match exactly.
pub fn compare_bar_regions(
    parent: &ExerciseAuthoringProfile,
    reference: &ExerciseAuthoringProfile,
    assessment: &ExerciseAuthoringProfile,
    reference_bars: &[u32],
    assessment_bars: &[u32],
) -> BarRegionComparison {
    let mut violations = Vec::new();
    if reference_bars.len() != assessment_bars.len() || reference_bars.is_empty() {
        violations.push("paired bar-region lists must have the same non-zero length".into());
    }
    let edit = |profile: &ExerciseAuthoringProfile, bar: u32| -> BarEdit {
        let parent_set = reading_positions_in_bar(parent, bar);
        let target_set = reading_positions_in_bar(profile, bar);
        BarEdit {
            bar,
            removed: parent_set.difference(&target_set).copied().collect(),
            added: target_set.difference(&parent_set).copied().collect(),
        }
    };
    let reference_edits: Vec<BarEdit> = reference_bars
        .iter()
        .map(|bar| edit(reference, *bar))
        .collect();
    let assessment_edits: Vec<BarEdit> = assessment_bars
        .iter()
        .map(|bar| edit(assessment, *bar))
        .collect();
    for (index, (reference_edit, assessment_edit)) in
        reference_edits.iter().zip(&assessment_edits).enumerate()
    {
        if reference_edit.removed != assessment_edit.removed
            || reference_edit.added != assessment_edit.added
        {
            violations.push(format!(
                "bar-region pair {index}: reference bar {} edit {:?} -> {:?} differs from assessment bar {} edit {:?} -> {:?}",
                reference_edit.bar,
                reference_edit.removed,
                reference_edit.added,
                assessment_edit.bar,
                assessment_edit.removed,
                assessment_edit.added
            ));
        }
        if reference_edit.removed.is_empty() && reference_edit.added.is_empty() {
            violations.push(format!(
                "reference bar {} makes no change from the common parent",
                reference_edit.bar
            ));
        }
        if assessment_edit.removed.is_empty() && assessment_edit.added.is_empty() {
            violations.push(format!(
                "assessment bar {} makes no change from the common parent",
                assessment_edit.bar
            ));
        }
        let added_offbeats = |edit: &BarEdit| {
            edit.added
                .iter()
                .filter(|position| is_offbeat(**position))
                .count()
        };
        if added_offbeats(reference_edit) != added_offbeats(assessment_edit) {
            violations.push(format!(
                "bar-region pair {index}: added offbeat count differs"
            ));
        }
    }
    BarRegionComparison {
        reference_bars: reference_bars.to_vec(),
        assessment_bars: assessment_bars.to_vec(),
        reference_edits,
        assessment_edits,
        violations,
    }
}
