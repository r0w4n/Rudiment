//! Conservative musical-pattern equivalence and evidence aggregation.
//!
//! A pattern is derived from *expected* parsed musical content, never from a
//! performer's errors: relative note positions, instrument, articulation,
//! sticking, accents and dynamics. Equivalence is exact. Similar-looking bars
//! are not merged, and a bar without a signature is never assumed equivalent.
//!
//! Evidence is aggregated per attempt and per bar, keeping the original bar
//! position and attempt identity. Loop repetitions inside one attempt are one
//! occurrence, not independent evidence, and a pattern that deteriorates late
//! in a long repeated sequence is flagged rather than averaged away.

use crate::Exercise;
use crate::practice::{beats_per_bar, source_bar};

use super::observation::{BarPattern, BarRange, MusicalPattern, PatternNote, PatternSignature};
use super::state::{AttemptRecord, BarFailureRecord, BarTimingRecord, LearningState};

/// Resolution used to compare relative note positions: one millionth of a
/// beat. It is far finer than any notated subdivision and exactly reproducible.
const POSITION_SCALE: f64 = 1_000_000.0;

/// Build the exact expected-content pattern of one source bar.
///
/// Rests are preserved as gaps in the note offsets, the meter is part of the
/// identity, and missing metadata (for example unknown sticking or unspecified
/// articulation) stays an explicit value so it only matches the same missing
/// value in another bar.
pub fn musical_pattern(exercise: &Exercise, bar: usize) -> MusicalPattern {
    let bar_beats = beats_per_bar(exercise);
    let bar_start = bar as f64 * bar_beats;
    let mut notes = exercise
        .hits
        .iter()
        .filter(|hit| source_bar(hit, bar_beats) == bar)
        .map(|hit| PatternNote {
            offset_micro_beats: ((hit.notation_beat - bar_start) * POSITION_SCALE).round() as i64,
            instrument: hit.instrument,
            articulation: hit.articulation,
            accent: hit.accent,
            velocity: hit.velocity,
            hand: hit.hand,
        })
        .collect::<Vec<_>>();
    notes.sort();
    MusicalPattern {
        meter_numerator: exercise.meter_numerator,
        meter_denominator: exercise.meter_denominator,
        bar_micro_beats: (bar_beats * POSITION_SCALE).round() as i64,
        notes,
    }
}

/// Expected-content signatures for the requested source bars.
///
/// Repeated bars in a loop are listed once: the pattern belongs to the bar, not
/// to a particular repetition.
pub fn bar_patterns(exercise: &Exercise, bars: &[usize]) -> Vec<BarPattern> {
    let mut seen = std::collections::BTreeSet::new();
    bars.iter()
        .copied()
        .filter(|bar| seen.insert(*bar))
        .map(|bar| BarPattern {
            bar,
            signature: PatternSignature::Musical(musical_pattern(exercise, bar)),
        })
        .collect()
}

/// Look up the signature of each bar.
pub fn pattern_map(patterns: &[BarPattern]) -> std::collections::BTreeMap<usize, PatternSignature> {
    patterns
        .iter()
        .map(|pattern| (pattern.bar, pattern.signature.clone()))
        .collect()
}

/// Bounded failure/timing weight per source bar from aggregated occurrences.
///
/// It only answers "does this bar carry settled evidence at all?", which keeps
/// a transition claim from resting on one weak bar beside a clean one. It is
/// not a difficulty score and never asserts a cause.
fn bar_failure_scores(groups: &[PatternEvidenceGroup]) -> std::collections::BTreeMap<usize, usize> {
    let mut scores = std::collections::BTreeMap::new();
    for group in groups {
        for occurrence in &group.occurrences {
            *scores.entry(occurrence.bar).or_insert(0) += occurrence.failure_score();
        }
    }
    scores
}

/// One observed occurrence of a pattern: one bar in one attempt.
///
/// A loop that performed the bar several times inside the same attempt is
/// still one occurrence; the attempt's bar evidence is already folded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatternOccurrence {
    pub attempt: u64,
    pub bar: usize,
    /// Zero-based position of the bar in the performed sequence.
    pub position: usize,
    pub failed_required: usize,
    pub wrong_instrument: usize,
    pub extra: usize,
    pub timing_errors: usize,
    pub mean_abs_error_ms: Option<f64>,
}

impl PatternOccurrence {
    /// A bounded failure score used only to compare early and late
    /// occurrences. It is evidence weight, not a diagnosis.
    pub fn failure_score(&self) -> usize {
        self.failed_required + self.wrong_instrument + self.extra + self.timing_errors
    }
}

/// Comparable evidence for equivalent bars.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternEvidenceGroup {
    pub exercise: String,
    pub content_hash: String,
    pub signature: PatternSignature,
    /// Source bars that carried this signature, in ascending order.
    pub bars: Vec<usize>,
    /// One entry per bar per attempt, in attempt/performance order.
    pub occurrences: Vec<PatternOccurrence>,
    /// Distinct attempts that performed the pattern.
    pub attempts: usize,
    /// Distinct attempts in which at least one occurrence failed.
    pub failing_attempts: usize,
    pub failed_required: usize,
    pub wrong_instrument: usize,
    pub timing_errors: usize,
    /// The pattern failed materially more in the later half of a long
    /// repeated sequence. This warns against assuming one bar resolves
    /// endurance; it does not establish the cause.
    pub late_deterioration: bool,
}

impl PatternEvidenceGroup {
    /// Total observed occurrences, including clean ones.
    pub fn occurrences_count(&self) -> usize {
        self.occurrences.len()
    }

    /// Whether the same pattern was actually observed in more than one bar.
    pub fn repeats_across_bars(&self) -> bool {
        self.bars.len() >= 2
    }
}

/// Aggregate comparable attempts into conservative pattern evidence.
///
/// Callers pass only settled, comparable attempts (same exercise, material,
/// track and conditions). The aggregation keeps attempt identity and original
/// bar position, counts one occurrence per bar per attempt, and flags a
/// deteriorating late sequence.
pub fn aggregate_pattern_evidence(attempts: &[AttemptRecord]) -> Vec<PatternEvidenceGroup> {
    use std::collections::{BTreeMap, BTreeSet};

    struct Accumulator {
        exercise: String,
        content_hash: String,
        bars: BTreeSet<usize>,
        occurrences: Vec<PatternOccurrence>,
        attempts: BTreeSet<u64>,
        failing_attempts: BTreeSet<u64>,
        failed_required: usize,
        wrong_instrument: usize,
        timing_errors: usize,
    }

    // Material identity participates in the key: equal note content in two
    // different exercises or tracks is not the same practice evidence.
    let mut groups: BTreeMap<(String, String, PatternSignature), Accumulator> = BTreeMap::new();
    for attempt in attempts {
        let failures: BTreeMap<usize, &BarFailureRecord> = attempt
            .bar_failures
            .iter()
            .map(|failure| (failure.bar, failure))
            .collect();
        let timing: BTreeMap<usize, &BarTimingRecord> = attempt
            .bar_timing
            .iter()
            .map(|record| (record.bar, record))
            .collect();
        for pattern in &attempt.patterns {
            let position = attempt
                .performed_bars
                .iter()
                .position(|bar| *bar == pattern.bar)
                .unwrap_or(0);
            let failure = failures.get(&pattern.bar);
            let timing = timing.get(&pattern.bar);
            let occurrence = PatternOccurrence {
                attempt: attempt.attempt,
                bar: pattern.bar,
                position,
                failed_required: failure.map_or(0, |failure| failure.failed_required),
                wrong_instrument: failure.map_or(0, |failure| failure.wrong_instrument),
                extra: failure.map_or(0, |failure| failure.extra),
                timing_errors: timing.map_or(0, |timing| timing.timing_errors()),
                mean_abs_error_ms: timing.map(|timing| timing.mean_abs_error_ms),
            };
            let entry = groups
                .entry((
                    attempt.exercise.clone(),
                    attempt.content_hash.clone(),
                    pattern.signature.clone(),
                ))
                .or_insert_with(|| Accumulator {
                    exercise: attempt.exercise.clone(),
                    content_hash: attempt.content_hash.clone(),
                    bars: BTreeSet::new(),
                    occurrences: Vec::new(),
                    attempts: BTreeSet::new(),
                    failing_attempts: BTreeSet::new(),
                    failed_required: 0,
                    wrong_instrument: 0,
                    timing_errors: 0,
                });
            entry.bars.insert(pattern.bar);
            entry.attempts.insert(attempt.attempt);
            entry.failed_required += occurrence.failed_required;
            entry.wrong_instrument += occurrence.wrong_instrument;
            entry.timing_errors += occurrence.timing_errors;
            if occurrence.failure_score() > 0 {
                entry.failing_attempts.insert(attempt.attempt);
            }
            entry.occurrences.push(occurrence);
        }
    }

    let mut result = groups
        .into_iter()
        .map(|((_, _, signature), mut entry)| {
            entry
                .occurrences
                .sort_by_key(|occurrence| (occurrence.attempt, occurrence.position));
            let late_deterioration = deteriorates_late(&entry.occurrences);
            PatternEvidenceGroup {
                exercise: entry.exercise,
                content_hash: entry.content_hash,
                signature,
                bars: entry.bars.into_iter().collect(),
                attempts: entry.attempts.len(),
                failing_attempts: entry.failing_attempts.len(),
                failed_required: entry.failed_required,
                wrong_instrument: entry.wrong_instrument,
                timing_errors: entry.timing_errors,
                occurrences: entry.occurrences,
                late_deterioration,
            }
        })
        .collect::<Vec<_>>();
    result.sort_by(|a, b| {
        b.failed_required
            .cmp(&a.failed_required)
            .then_with(|| b.timing_errors.cmp(&a.timing_errors))
            .then_with(|| a.signature.cmp(&b.signature))
    });
    result
}

/// A short summary of repeated patterns, retained for policies that only need
/// the strongest groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatedPattern {
    pub key: PatternSignature,
    pub bars: Vec<usize>,
    pub failed_required: usize,
    pub wrong_instrument: usize,
}

/// Group repeated musical patterns conservatively.
///
/// Only bars whose expected-content signatures are equal are equivalent; a bar
/// without a signature is never grouped. Groups are ordered by accumulated
/// failure evidence, then by signature.
pub fn repeated_pattern_groups(state: &LearningState) -> Vec<RepeatedPattern> {
    aggregate_pattern_evidence(state.attempts())
        .into_iter()
        .filter(PatternEvidenceGroup::repeats_across_bars)
        .map(|group| RepeatedPattern {
            key: group.signature,
            bars: group.bars,
            failed_required: group.failed_required,
            wrong_instrument: group.wrong_instrument,
        })
        .collect()
}

/// Whether failures concentrate in the later half of a long sequence.
///
/// Two independent views must agree before the flag is raised: the second half
/// of all occurrences and, for a single long attempt, the second half of that
/// attempt's bars. A short sequence is never called a deterioration.
fn deteriorates_late(occurrences: &[PatternOccurrence]) -> bool {
    fn second_half_worse(occurrences: &[PatternOccurrence]) -> bool {
        if occurrences.len() < 4 {
            return false;
        }
        let mid = occurrences.len() / 2;
        let first: usize = occurrences[..mid]
            .iter()
            .map(PatternOccurrence::failure_score)
            .sum();
        let second: usize = occurrences[mid..]
            .iter()
            .map(PatternOccurrence::failure_score)
            .sum();
        second > 0 && second >= first.saturating_mul(2)
    }

    if second_half_worse(occurrences) {
        return true;
    }
    let mut by_attempt: std::collections::BTreeMap<u64, Vec<PatternOccurrence>> =
        std::collections::BTreeMap::new();
    for occurrence in occurrences {
        by_attempt
            .entry(occurrence.attempt)
            .or_default()
            .push(*occurrence);
    }
    by_attempt
        .values()
        .any(|attempt| second_half_worse(attempt))
}

/// What the evidence locates, not why it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalisationKind {
    /// The same expected pattern failed in several equivalent bars.
    RepeatedPattern,
    /// Failures sit where two different patterns adjoin.
    Transition,
    /// A contiguous weak area without pattern evidence.
    Persistent,
}

/// Evidence-backed localisation of one practice area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaLocalisation {
    pub kind: LocalisationKind,
    /// Contiguous section to practise.
    pub range: BarRange,
    pub pattern: Option<PatternSignature>,
    /// Other source bars carrying the same pattern.
    pub equivalent_bars: Vec<usize>,
    pub entry_transition: bool,
    pub exit_transition: bool,
    pub late_deterioration: bool,
}

/// Localise a persistent weak area using expected patterns and bounded
/// evidence.
///
/// * A weakness spanning an adjoining pair of different patterns becomes the
///   adjacent two-bar transition (never a spliced non-contiguous selection).
/// * A weakness inside one repeated pattern becomes one representative
///   contiguous section; identical bars are not queued one after another.
/// * Without pattern evidence the original contiguous area is kept.
///
/// `context_bars` is only applied to the final range, and only onto performed
/// bars. The result is descriptive: it does not assert a cause.
pub fn localise_practice_area(
    area: super::mechanisms::PersistentPracticeArea,
    performed: &[usize],
    patterns: &[BarPattern],
    groups: &[PatternEvidenceGroup],
    max_bars: usize,
    context_bars: usize,
) -> AreaLocalisation {
    use std::collections::BTreeSet;

    let map = pattern_map(patterns);
    let performed_set: BTreeSet<usize> = performed.iter().copied().collect();
    if performed_set.is_empty() {
        return AreaLocalisation {
            kind: LocalisationKind::Persistent,
            range: area.range,
            pattern: None,
            equivalent_bars: Vec::new(),
            entry_transition: false,
            exit_transition: false,
            late_deterioration: false,
        };
    }
    let selection_start = *performed_set.iter().next().unwrap();
    let selection_end = *performed_set.iter().next_back().unwrap();
    let max_bars = max_bars.max(1);

    // Settled evidence per bar, from the same aggregated occurrences that the
    // pattern groups already carry. Bounded counts only, never raw errors.
    let bar_evidence = bar_failure_scores(groups);

    // Transition candidate: an adjoining pair of different patterns. It only
    // qualifies when *both* bars show failures or timing errors, so one weak bar
    // beside a clean one is never sold as a boundary problem.
    let mut transition: Option<(usize, usize)> = None;
    for bar in area.range.bars() {
        for neighbour in [bar.saturating_sub(1), bar + 1] {
            if neighbour == bar
                || !performed_set.contains(&neighbour)
                || !performed_set.contains(&bar)
            {
                continue;
            }
            let Some(left) = map.get(&bar.min(neighbour)) else {
                continue;
            };
            let Some(right) = map.get(&bar.max(neighbour)) else {
                continue;
            };
            if left == right {
                continue;
            }
            let pair = (bar.min(neighbour), bar.max(neighbour));
            let both_sides_have_evidence = bar_evidence.get(&pair.0).copied().unwrap_or(0) > 0
                && bar_evidence.get(&pair.1).copied().unwrap_or(0) > 0;
            if !both_sides_have_evidence {
                continue;
            }
            // Prefer a pair fully inside the weak area, then the earliest.
            let fully_inside = area.range.contains(pair.0) && area.range.contains(pair.1);
            let better = transition.is_none_or(|current| {
                let current_inside =
                    area.range.contains(current.0) && area.range.contains(current.1);
                (fully_inside && !current_inside)
                    || (fully_inside == current_inside && pair < current)
            });
            if better {
                transition = Some(pair);
            }
        }
    }

    // Repeated-pattern candidate: all weak bars carry one signature that also
    // occurs in another bar. Practise one representative contiguous section.
    let mut signatures = area
        .range
        .bars()
        .filter_map(|bar| map.get(&bar).cloned())
        .collect::<Vec<_>>();
    signatures.dedup();
    let repeated = if let [signature] = signatures.as_slice()
        && let Some(group) = groups
            .iter()
            .find(|group| &group.signature == signature && group.repeats_across_bars())
    {
        // Failures spread over several occurrences of the same expected
        // pattern are within-pattern evidence, not a boundary coincidence.
        let fails_in_several_bars = group
            .occurrences
            .iter()
            .filter(|occurrence| occurrence.failure_score() > 0)
            .map(|occurrence| occurrence.bar)
            .collect::<BTreeSet<_>>()
            .len()
            >= 2;
        let representative = group
            .occurrences
            .iter()
            .max_by_key(|occurrence| (occurrence.failure_score(), occurrence.position))
            .map(|occurrence| occurrence.bar)
            .unwrap_or(area.range.start);
        let mut range = BarRange::new(representative, representative);
        // A representative section is normally at most two equivalent bars:
        // enough to be musical, not every identical bar in succession. A
        // pattern that deteriorates late may need the longer contiguous run to
        // expose endurance, bounded by the configured section limit.
        let representative_cap = if group.late_deterioration {
            max_bars
        } else {
            max_bars.min(2)
        };
        while range.len() < representative_cap {
            let next = range.end + 1;
            let previous = range.start.checked_sub(1);
            let next_equivalent =
                performed_set.contains(&next) && map.get(&next) == Some(signature);
            let previous_equivalent = previous.is_some_and(|bar| {
                performed_set.contains(&bar) && map.get(&bar) == Some(signature)
            });
            if next_equivalent {
                range.end = next;
            } else if previous_equivalent {
                range.start = previous.unwrap();
            } else if group.late_deterioration && performed_set.contains(&next) {
                // The identical occurrence is not contiguous, but endurance
                // evidence should still exercise a contiguous passage rather
                // than a single bar. Ordinary adjacent context is safe.
                range.end = next;
            } else if group.late_deterioration
                && previous.is_some_and(|bar| performed_set.contains(&bar))
            {
                range.start = previous.unwrap();
            } else {
                break;
            }
        }
        Some((
            AreaLocalisation {
                kind: LocalisationKind::RepeatedPattern,
                range,
                pattern: Some(signature.clone()),
                equivalent_bars: group.bars.clone(),
                entry_transition: false,
                exit_transition: false,
                late_deterioration: group.late_deterioration,
            },
            fails_in_several_bars,
        ))
    } else {
        None
    };

    // A repeated pattern that fails in several of its occurrences outranks a
    // single boundary coincidence; otherwise an evidence-backed transition wins.
    if let Some((localisation, fails_in_several_bars)) = repeated
        && (transition.is_none() || fails_in_several_bars)
    {
        return localisation;
    }
    if let Some((start, end)) = transition {
        // The adjoining pair is already the musical context of a transition;
        // widening it would turn a two-bar diagnosis back into a vague area.
        let range = BarRange::new(start, end).capped(max_bars);
        return AreaLocalisation {
            kind: LocalisationKind::Transition,
            range,
            pattern: None,
            equivalent_bars: Vec::new(),
            entry_transition: start <= selection_start,
            exit_transition: end >= selection_end,
            late_deterioration: false,
        };
    }

    AreaLocalisation {
        kind: LocalisationKind::Persistent,
        range: area
            .range
            .capped(max_bars)
            .expand_within(&performed_set, context_bars),
        pattern: None,
        equivalent_bars: Vec::new(),
        entry_transition: area.range.start <= selection_start,
        exit_transition: area.range.end >= selection_end,
        late_deterioration: false,
    }
}

impl BarRange {
    /// Expand by `context_bars` on each side, but only onto performed bars.
    pub fn expand_within(
        self,
        performed: &std::collections::BTreeSet<usize>,
        context_bars: usize,
    ) -> Self {
        let mut start = self.start;
        let mut end = self.end;
        for _ in 0..context_bars {
            match start.checked_sub(1) {
                Some(previous) if performed.contains(&previous) => start = previous,
                _ => break,
            }
        }
        for _ in 0..context_bars {
            let next = end + 1;
            if performed.contains(&next) {
                end = next;
            } else {
                break;
            }
        }
        Self { start, end }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{
        BarObservation, CanonicalAttemptResult, MetronomeSupport, PracticeConditions,
    };
    use crate::learning::state::AttemptRecord;
    use crate::{Articulation, ExpectedHit, Hand, Instrument};

    fn hit(beat: f64, instrument: Instrument, hand: Hand) -> ExpectedHit {
        ExpectedHit {
            id: format!("{beat}-{instrument:?}-{hand:?}"),
            tick: (beat * 480.0).round() as u64,
            beat,
            notation_beat: beat,
            raw_duration_ticks: None,
            notation_duration_beats: 0.25,
            instrument,
            articulation: Articulation::Center,
            velocity: 100,
            accent: false,
            grace: false,
            hand,
            channel: 9,
            note: 38,
        }
    }

    fn exercise(hits: Vec<ExpectedHit>) -> Exercise {
        Exercise {
            id: "patterns".into(),
            title: "Patterns".into(),
            content_hash: "hash".into(),
            schema_version: 2,
            ticks_per_beat: 480,
            tempo_bpm: 60.0,
            tempo_map: Vec::new(),
            end_tick: 0,
            meter_numerator: 4,
            meter_denominator: 4,
            hits,
            track_names: vec!["Drums".into()],
            playable_tracks: Vec::new(),
            selected_track: 0,
            warnings: Vec::new(),
        }
    }

    fn sixteenths(bar: usize, instrument: Instrument, hand: Hand) -> Vec<ExpectedHit> {
        (0..4)
            .map(|index| hit(bar as f64 * 4.0 + index as f64 * 0.25, instrument, hand))
            .collect()
    }

    fn conditions() -> PracticeConditions {
        PracticeConditions::new(60.0, MetronomeSupport::Off, 60.0, 100.0)
    }

    fn record(
        attempt: u64,
        performed: Vec<usize>,
        patterns: Vec<BarPattern>,
        failures: Vec<(usize, usize)>,
        timing: Vec<(usize, usize)>,
    ) -> AttemptRecord {
        AttemptRecord {
            attempt,
            exercise: "patterns".into(),
            content_hash: "hash".into(),
            selected_track: 0,
            performed_bars: performed,
            conditions: conditions(),
            canonical: CanonicalAttemptResult::default(),
            sustained_drift: false,
            familiarisation: false,
            progression_eligible: true,
            bar_failures: failures
                .into_iter()
                .map(|(bar, failed_required)| BarFailureRecord {
                    bar,
                    failed_required,
                    wrong_instrument: 0,
                    extra: 0,
                })
                .collect(),
            bar_timing: timing
                .into_iter()
                .map(|(bar, timing_errors)| BarTimingRecord {
                    bar,
                    matched: 4,
                    early: timing_errors,
                    late: 0,
                    mean_abs_error_ms: 20.0,
                })
                .collect(),
            note_timing: Vec::new(),
            patterns,
            outcome: super::super::observation::AttemptOutcome::Completed,
        }
    }

    #[test]
    fn identical_repeated_sixteenth_bars_are_equivalent() {
        let exercise = exercise(
            [
                sixteenths(0, Instrument::Snare, Hand::R),
                sixteenths(1, Instrument::Snare, Hand::R),
            ]
            .concat(),
        );
        let first = PatternSignature::Musical(musical_pattern(&exercise, 0));
        let second = PatternSignature::Musical(musical_pattern(&exercise, 1));
        assert_eq!(first, second);
        let patterns = bar_patterns(&exercise, &[0, 1]);
        assert_eq!(patterns.len(), 2);
        assert_eq!(patterns[0].signature, patterns[1].signature);
    }

    #[test]
    fn eighth_to_sixteenth_boundary_is_a_transition_not_equivalence() {
        let mut hits = Vec::new();
        for index in 0..4 {
            hits.push(hit(
                2.0 * 4.0 + index as f64 * 0.5,
                Instrument::Snare,
                Hand::R,
            ));
        }
        hits.extend(
            (0..4).map(|index| hit(3.0 * 4.0 + index as f64 * 0.25, Instrument::Snare, Hand::R)),
        );
        let exercise = exercise(hits);
        let patterns = bar_patterns(&exercise, &[0, 1, 2, 3]);
        assert_ne!(
            patterns[2].signature, patterns[3].signature,
            "eighths and sixteenths are different subdivisions"
        );
        // Settled evidence on both sides of the boundary is what makes this a
        // transition rather than a single weak bar.
        let groups = aggregate_pattern_evidence(&[record(
            1,
            vec![0, 1, 2, 3],
            patterns.clone(),
            vec![(2, 2), (3, 2)],
            Vec::new(),
        )]);
        let localisation =
            localise_practice_area(area(3, 3), &[0, 1, 2, 3], &patterns, &groups, 4, 0);
        assert_eq!(localisation.kind, LocalisationKind::Transition);
        assert_eq!(localisation.range, BarRange::new(2, 3));
    }

    #[test]
    fn similar_but_different_content_is_never_equivalent() {
        let base = sixteenths(0, Instrument::Snare, Hand::R);
        let mut different_sticking = base.clone();
        different_sticking[1].hand = Hand::L;
        let mut different_instrument = base.clone();
        different_instrument[2].instrument = Instrument::Tom1;
        let mut different_rhythm = base.clone();
        different_rhythm[3].notation_beat += 0.125;
        let mut different_accent = base.clone();
        different_accent[0].accent = true;
        let mut different_dynamics = base.clone();
        different_dynamics[0].velocity = 40;

        let reference = musical_pattern(&exercise(base), 0);
        for hits in [
            different_sticking,
            different_instrument,
            different_rhythm,
            different_accent,
            different_dynamics,
        ] {
            assert_ne!(
                reference,
                musical_pattern(&exercise(hits), 0),
                "the same note count must not imply equivalence"
            );
        }
    }

    #[test]
    fn rests_meter_and_missing_metadata_are_respected() {
        // A rest before the first note shifts every relative position.
        let shifted = vec![hit(1.0, Instrument::Snare, Hand::R)];
        let at_start = vec![hit(0.0, Instrument::Snare, Hand::R)];
        assert_ne!(
            musical_pattern(&exercise(shifted), 0),
            musical_pattern(&exercise(at_start), 0),
        );

        // Same notes, different meter: the bar identity differs.
        let mut three_four = exercise(vec![hit(0.0, Instrument::Snare, Hand::R)]);
        three_four.meter_numerator = 3;
        let mut six_eight = exercise(vec![hit(0.0, Instrument::Snare, Hand::R)]);
        six_eight.meter_numerator = 6;
        six_eight.meter_denominator = 8;
        assert_ne!(
            musical_pattern(&three_four, 0),
            musical_pattern(&six_eight, 0),
        );

        // Unknown sticking is not the same as explicit sticking.
        assert_ne!(
            musical_pattern(
                &exercise(vec![hit(0.0, Instrument::Snare, Hand::Unknown)]),
                0
            ),
            musical_pattern(&exercise(vec![hit(0.0, Instrument::Snare, Hand::R)]), 0),
        );
    }

    #[test]
    fn aggregation_counts_attempts_not_loop_repetitions() {
        // The performed sequence loops the same bar; bar evidence is folded
        // once per attempt, so there is one occurrence, not two.
        let record = record(
            1,
            vec![0, 0],
            vec![BarPattern::new(0, 7)],
            vec![(0, 2)],
            Vec::new(),
        );
        let groups = aggregate_pattern_evidence(&[record]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].occurrences_count(), 1);
        assert_eq!(groups[0].attempts, 1);
        assert_eq!(groups[0].failed_required, 2);
    }

    #[test]
    fn late_deterioration_is_flagged_in_a_long_repeated_sequence() {
        let patterns = vec![
            BarPattern::new(0, 7),
            BarPattern::new(4, 7),
            BarPattern::new(8, 7),
            BarPattern::new(12, 7),
        ];
        let record = record(
            1,
            vec![0, 4, 8, 12],
            patterns,
            vec![(8, 1), (12, 3)],
            Vec::new(),
        );
        let groups = aggregate_pattern_evidence(&[record]);
        assert!(groups[0].late_deterioration);
        assert_eq!(groups[0].bars, vec![0, 4, 8, 12]);
    }

    #[test]
    fn a_short_or_even_sequence_is_not_called_a_deterioration() {
        let record = record(
            1,
            vec![0, 4],
            vec![BarPattern::new(0, 7), BarPattern::new(4, 7)],
            vec![(4, 1)],
            Vec::new(),
        );
        assert!(!aggregate_pattern_evidence(&[record])[0].late_deterioration);
    }

    fn area(start: usize, end: usize) -> super::super::mechanisms::PersistentPracticeArea {
        super::super::mechanisms::PersistentPracticeArea {
            range: BarRange::new(start, end),
            failing_attempts: 3,
            failed_required: 6,
            wrong_instrument: 0,
            extra: 0,
            reason: super::super::mechanisms::PracticeAreaReason::RepeatedFailures,
        }
    }

    #[test]
    fn a_transition_selects_the_adjacent_contiguous_bars() {
        let patterns = vec![BarPattern::new(2, 1), BarPattern::new(3, 2)];
        let groups = aggregate_pattern_evidence(&[record(
            1,
            vec![0, 1, 2, 3, 4],
            patterns.clone(),
            vec![(2, 1), (3, 1)],
            Vec::new(),
        )]);
        let localisation =
            localise_practice_area(area(3, 3), &[0, 1, 2, 3, 4], &patterns, &groups, 4, 0);
        assert_eq!(localisation.kind, LocalisationKind::Transition);
        assert_eq!(localisation.range, BarRange::new(2, 3));
        assert!(!localisation.range.bars().any(|bar| bar == 4));
    }

    #[test]
    fn a_repeated_pattern_selects_one_representative_section() {
        let patterns = vec![
            BarPattern::new(0, 7),
            BarPattern::new(4, 7),
            BarPattern::new(8, 7),
        ];
        let groups = aggregate_pattern_evidence(&[record(
            1,
            vec![0, 4, 8],
            patterns.clone(),
            vec![(4, 3)],
            Vec::new(),
        )]);
        let localisation = localise_practice_area(area(0, 0), &[0, 4, 8], &patterns, &groups, 2, 0);
        assert_eq!(localisation.kind, LocalisationKind::RepeatedPattern);
        assert_eq!(localisation.equivalent_bars, vec![0, 4, 8]);
        assert!(
            localisation.range.len() <= 2,
            "equivalent bars are not queued one after another"
        );
    }

    #[test]
    fn a_separated_repeated_pattern_is_not_reduced_to_a_transition() {
        // Production supplies a pattern for every performed bar. Bars 0 and 4
        // are the same expected pattern and bar 0 keeps failing; the clean
        // adjoining bar 1 must not turn this into a transition drill.
        let patterns = vec![
            BarPattern::new(0, 7),
            BarPattern::new(1, 8),
            BarPattern::new(2, 9),
            BarPattern::new(3, 10),
            BarPattern::new(4, 7),
        ];
        let groups = aggregate_pattern_evidence(&[record(
            1,
            vec![0, 1, 2, 3, 4],
            patterns.clone(),
            vec![(0, 3)],
            Vec::new(),
        )]);
        let localisation =
            localise_practice_area(area(0, 0), &[0, 1, 2, 3, 4], &patterns, &groups, 4, 0);
        assert_eq!(localisation.kind, LocalisationKind::RepeatedPattern);
        assert_eq!(localisation.equivalent_bars, vec![0, 4]);
        assert!(
            !localisation.range.contains(1),
            "a clean neighbour is not part of a transition drill"
        );
    }

    #[test]
    fn a_single_bar_failure_beside_a_clean_different_bar_is_not_a_transition() {
        let patterns = vec![
            BarPattern::new(0, 7),
            BarPattern::new(1, 8),
            BarPattern::new(2, 9),
        ];
        let groups = aggregate_pattern_evidence(&[record(
            1,
            vec![0, 1, 2],
            patterns.clone(),
            vec![(0, 2)],
            Vec::new(),
        )]);
        let localisation = localise_practice_area(area(0, 0), &[0, 1, 2], &patterns, &groups, 4, 0);
        assert_ne!(
            localisation.kind,
            LocalisationKind::Transition,
            "a boundary needs evidence on both sides, not one weak bar"
        );
    }

    #[test]
    fn late_deterioration_keeps_a_contiguous_passage_even_when_bars_are_separated() {
        let patterns = vec![
            BarPattern::new(0, 7),
            BarPattern::new(4, 7),
            BarPattern::new(8, 7),
            BarPattern::new(12, 7),
        ];
        let groups = aggregate_pattern_evidence(&[record(
            1,
            vec![0, 1, 4, 5, 8, 9, 12, 13],
            patterns.clone(),
            vec![(8, 1), (12, 3)],
            Vec::new(),
        )]);
        assert!(groups[0].late_deterioration);
        let localisation = localise_practice_area(
            area(12, 12),
            &[0, 1, 4, 5, 8, 9, 12, 13],
            &patterns,
            &groups,
            3,
            0,
        );
        assert_eq!(localisation.kind, LocalisationKind::RepeatedPattern);
        assert!(
            localisation.range.len() > 1,
            "late deterioration is not reduced to a single bar"
        );
    }

    #[test]
    fn one_loop_repetition_is_not_independent_pattern_evidence() {
        let record = record(
            1,
            vec![0, 0, 0],
            vec![BarPattern::new(0, 7)],
            vec![(0, 1)],
            Vec::new(),
        );
        let group = &aggregate_pattern_evidence(&[record])[0];
        assert_eq!(group.occurrences_count(), 1);
        assert_eq!(group.failing_attempts, 1);
    }

    #[test]
    fn bar_observation_timing_is_kept_as_a_bounded_summary() {
        // The state records counts and a mean, not the growing error list.
        let mut observation = super::super::observation::AttemptObservation::new(
            1,
            "patterns",
            vec![0],
            conditions(),
        );
        observation.bars = vec![BarObservation {
            bar: 0,
            expected: 2,
            perfect: 1,
            good: 0,
            early: 1,
            late: 0,
            missed: 0,
            extra: 0,
            wrong_instrument: 0,
            matched_errors_ms: vec![10.0, -30.0],
        }];
        let mut state = LearningState::new(8);
        state.record(&observation, 0);
        let timing = &state.attempts()[0].bar_timing[0];
        assert_eq!(timing.bar, 0);
        assert_eq!(timing.early, 1);
        assert_eq!(timing.mean_abs_error_ms, 20.0);
    }
}
