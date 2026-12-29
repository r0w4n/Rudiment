use leptos::prelude::*;
use rudiment_core::learning::{
    AttemptObservation, BarObservation, BarPattern, CanonicalAttemptResult, DiagnosisChoice,
    DiagnosisOutcome, DiagnosisPolicy, DiagnosisRecommendation, LearningState, MetronomeSupport,
    NoteTimingOutcome, NoteTimingRecord, PracticeConditions, PracticeMode,
};
use rudiment_core::{
    HitResult, IncrementalScorer, Instrument, Judgement, SessionSummary, TempoChange,
    elapsed_ms_at_beat, summary_from_results,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Facts about one transport run that turn its settled summary into
/// independent per-repetition attempts (#444).
///
/// A looped run scores every musical repetition in one continuous ledger.
/// Diagnosis must see each repetition as its own settled attempt, so this
/// context partitions that ledger on the expected-note timeline. It never
/// re-scores: each partition is the same canonical summary arithmetic over the
/// results the authoritative scorer already produced, so a scoring tail stays
/// owned by the repetition whose expected note it belongs to.
#[derive(Debug, Clone)]
pub(super) struct RepetitionDiagnosisContext {
    pub(super) exercise: String,
    pub(super) content_hash: String,
    pub(super) selected_track: usize,
    pub(super) performed_bars: Vec<usize>,
    pub(super) patterns: Vec<BarPattern>,
    pub(super) conditions: PracticeConditions,
    pub(super) bar_beats: f64,
    pub(super) sequence_origin: f64,
    pub(super) sequence_length: f64,
    pub(super) expected_per_repetition: usize,
    pub(super) origin_ms: f64,
    pub(super) bpm: f64,
    pub(super) tempo_map: Vec<TempoChange>,
}

impl RepetitionDiagnosisContext {
    /// Zero-based repetition of one expected timeline beat.
    pub(super) fn repetition_of_beat(&self, beat: f64) -> Option<usize> {
        if !beat.is_finite() || self.sequence_length <= 0.0 {
            return None;
        }
        let relative = beat - self.sequence_origin;
        if relative < -0.000_001 {
            return None;
        }
        Some((relative.max(0.0) / self.sequence_length).floor() as usize)
    }

    /// Performance-time bounds of one repetition, on the same origin the
    /// scorer used.
    pub(super) fn repetition_bounds_ms(&self, repetition: usize) -> (f64, f64) {
        let start = self.sequence_origin + repetition as f64 * self.sequence_length;
        let end = start + self.sequence_length;
        (
            self.origin_ms + elapsed_ms_at_beat(start, self.bpm, &self.tempo_map),
            self.origin_ms + elapsed_ms_at_beat(end, self.bpm, &self.tempo_map),
        )
    }

    /// Repetition that owns an unaddressed hit (extra or wrong instrument) at
    /// a performance time. These carry no expected beat, so the performed
    /// timeline is the only honest owner.
    pub(super) fn repetition_of_time(&self, time_ms: f64, repetitions: usize) -> usize {
        if repetitions == 0 || !time_ms.is_finite() {
            return 0;
        }
        for repetition in 0..repetitions {
            if time_ms < self.repetition_bounds_ms(repetition).1 {
                return repetition;
            }
        }
        repetitions - 1
    }

    /// The canonical summary of one repetition inside a longer run.
    pub(super) fn summary_for(
        &self,
        summary: &SessionSummary,
        repetition: usize,
        repetitions: usize,
    ) -> SessionSummary {
        if repetitions == 0 {
            return summary_from_results(0, Vec::new());
        }
        let repetition = repetition.min(repetitions - 1);
        let mut grouped: Vec<Vec<HitResult>> = vec![Vec::new(); repetitions];
        for result in &summary.results {
            let index = match result.expected_beat {
                Some(beat) => self
                    .repetition_of_beat(beat)
                    .unwrap_or(0)
                    .min(repetitions - 1),
                None => result
                    .actual_timestamp_ms
                    .or(result.observed_ms)
                    .map(|time| self.repetition_of_time(time, repetitions))
                    .unwrap_or(repetitions - 1),
            };
            grouped[index].push(result.clone());
        }
        summary_from_results(
            self.expected_per_repetition,
            std::mem::take(&mut grouped[repetition]),
        )
    }

    /// Fully attributed attempt observation for one repetition.
    pub(super) fn observation(&self, attempt: u64, summary: &SessionSummary) -> AttemptObservation {
        let mut observation = diagnosis_observation(
            attempt,
            &self.exercise,
            &self.performed_bars,
            self.conditions,
            self.bar_beats,
            summary,
        );
        observation.content_hash = self.content_hash.clone();
        observation.selected_track = self.selected_track;
        observation.patterns = self.patterns.clone();
        observation
    }
}

/// Per-repetition diagnosis of a continuous ordinary-practice run.
///
/// It reads the authoritative scorer; it never owns a second ledger. A
/// repetition is consumed only once its scoring tail has settled
/// (`target + 2 * match` behind the scorer watermark), so a boundary hit or a
/// late delivery cannot be attributed to the following repetition.
pub(super) struct ContinuousRepetitionDiagnosis {
    pub(super) context: RepetitionDiagnosisContext,
    pub(super) next: usize,
    pub(super) match_ms: f64,
}

impl ContinuousRepetitionDiagnosis {
    pub(super) fn settled(
        &mut self,
        scorer: &IncrementalScorer,
        repetitions: usize,
    ) -> Vec<SessionSummary> {
        let watermark = scorer.watermark_ms();
        if !watermark.is_finite() {
            return Vec::new();
        }
        let mut count = 0;
        while self.next + count < repetitions {
            let (_, end_ms) = self.context.repetition_bounds_ms(self.next + count);
            if watermark < end_ms + 2.0 * self.match_ms {
                break;
            }
            count += 1;
        }
        if count == 0 {
            return Vec::new();
        }
        let summary = scorer.summary();
        let mut settled = Vec::with_capacity(count);
        for _ in 0..count {
            settled.push(self.context.summary_for(&summary, self.next, repetitions));
            self.next += 1;
        }
        settled
    }

    /// Every repetition still outstanding after the run's final settlement.
    pub(super) fn remaining(
        &mut self,
        summary: &SessionSummary,
        repetitions: usize,
    ) -> Vec<SessionSummary> {
        let mut remaining = Vec::new();
        while self.next < repetitions {
            remaining.push(self.context.summary_for(summary, self.next, repetitions));
            self.next += 1;
        }
        remaining
    }
}

/// UI signals for a surfaced diagnosis prompt.
pub(super) struct DiagnosisPromptSignals<'a> {
    pub(super) prompt: &'a RwSignal<Option<DiagnosisRecommendation>>,
    pub(super) dismissed: &'a RwSignal<Option<String>>,
    pub(super) run_dismissed: &'a RwSignal<Option<String>>,
    /// The Coach boundary (#770): the diagnosis is a pedagogical prompt, so
    /// ordinary practice with Coach off must neither collect attempts for it
    /// nor surface a focused-work offer.
    pub(super) coach: &'a RwSignal<bool>,
}

/// Record settled repetition summaries as independent diagnosis attempts.
///
/// One attempt id, one `LearningState` record and at most one policy decision
/// per repetition: a long loop session therefore produces exactly one
/// observation per completed musical repetition, never one per transport chunk
/// and never a duplicate for the same repetition.
pub(super) fn record_repetition_summaries(
    state: &Rc<RefCell<LearningState>>,
    policy: &Rc<RefCell<DiagnosisPolicy>>,
    attempt_counter: &Rc<Cell<u64>>,
    signals: &DiagnosisPromptSignals,
    context: &RepetitionDiagnosisContext,
    summaries: &[SessionSummary],
    consult_policy: bool,
) {
    if summaries.is_empty() || !signals.coach.get_untracked() {
        return;
    }
    let mut state = state.borrow_mut();
    let mut policy = policy.borrow_mut();
    for summary in summaries {
        let attempt = attempt_counter.get() + 1;
        attempt_counter.set(attempt);
        let observation = context.observation(attempt, summary);
        state.record(&observation, 0);
        if !consult_policy {
            continue;
        }
        if let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &observation, PracticeMode::Practice)
        {
            if diagnosis_prompt_suppressed(
                &recommendation,
                signals.dismissed.get_untracked().as_deref(),
                signals.run_dismissed.get_untracked().as_deref(),
            ) {
                policy.choose(DiagnosisChoice::Dismiss, &recommendation);
            } else {
                signals.prompt.set(Some(recommendation));
            }
        }
    }
}

/// Metronome support active for an attempt, in the diagnosis policy's terms.
pub(super) fn diagnosis_metronome_support(metronome: bool, subdivision: u8) -> MetronomeSupport {
    if !metronome {
        MetronomeSupport::Off
    } else if subdivision > 1 {
        MetronomeSupport::Subdivision
    } else {
        MetronomeSupport::Click
    }
}

/// The metronome support and exact subdivision captured at launch.
pub(super) type AttemptClick = (MetronomeSupport, u8);

/// The metronome conditions an attempt actually ran with.
///
/// A drained attempt keeps the value captured at its own launch; support
/// applied while its seamless successor is already playing must not be
/// attributed to it. An ordinary attempt uses its own launched conditions.
pub(super) fn attempt_metronome_support(
    drained: Option<AttemptClick>,
    launched: AttemptClick,
) -> AttemptClick {
    drained.unwrap_or(launched)
}

/// Maps timeline beats back to source bars for diagnosis.
///
/// `expected_beat` is a timeline beat from the expanded sequence, not a source
/// beat. The playback layer expands the selection onto a contiguous timeline
/// starting at the first performed bar, so the timeline bar maps back through
/// the performed sequence: `position = timeline_bar - first`, then
/// `performed[position % performed.len()]` for loops.
pub(super) struct DiagnosisBarMap<'a> {
    bar_beats: f64,
    performed_bars: &'a [usize],
}

impl<'a> DiagnosisBarMap<'a> {
    pub(super) fn new(bar_beats: f64, performed_bars: &'a [usize]) -> Option<Self> {
        if !bar_beats.is_finite() || bar_beats <= 0.0 || performed_bars.is_empty() {
            return None;
        }
        Some(Self {
            bar_beats,
            performed_bars,
        })
    }

    pub(super) fn source_bar(&self, beat: f64) -> Option<usize> {
        if !beat.is_finite() {
            return None;
        }
        let timeline_bar = (beat.max(0.0) / self.bar_beats).floor() as usize;
        let first = *self.performed_bars.first()?;
        let position = timeline_bar.checked_sub(first)?;
        self.performed_bars
            .get(position % self.performed_bars.len())
            .copied()
    }
}

/// Signed mean timing error of the selected target note in the settled
/// original-selection check. Whole-run movement is not evidence of the
/// target's own direction, so only hits matched to that expected note count.
pub(super) fn target_signed_error_ms(
    exercise: &rudiment_core::Exercise,
    performed_bars: &[usize],
    summary: &SessionSummary,
    target: rudiment_core::learning::RepeatedTimingTarget,
) -> Option<f64> {
    let bar_beats = rudiment_core::practice::beats_per_bar(exercise);
    let bar_map = DiagnosisBarMap::new(bar_beats, performed_bars)?;
    let source_order: BTreeMap<&str, usize> = exercise
        .hits
        .iter()
        .enumerate()
        .map(|(index, hit)| (hit.id.as_str(), index))
        .collect();
    let mut sum = 0.0;
    let mut count = 0usize;
    for result in &summary.results {
        if !matches!(
            result.judgement,
            Judgement::Perfect
                | Judgement::Good
                | Judgement::OnTime
                | Judgement::Early
                | Judgement::Late
        ) {
            continue;
        }
        let Some(error) = result.error_ms.filter(|error| error.is_finite()) else {
            continue;
        };
        let Some(beat) = result.expected_beat else {
            continue;
        };
        let Some(bar) = bar_map.source_bar(beat) else {
            continue;
        };
        if bar != target.bar || result.instrument != target.instrument {
            continue;
        }
        let beat = beat.max(0.0);
        let offset = beat - (beat / bar_beats).floor() * bar_beats;
        if (offset * 1_000_000.0).round() as i64 != target.offset_micro_beats {
            continue;
        }
        let Some(expected_id) = result
            .expected_id
            .as_deref()
            .map(crate::live_feedback::display_expected_id)
        else {
            continue;
        };
        if source_order.get(expected_id.as_str()) != Some(&target.authored_order) {
            continue;
        }
        sum += error;
        count += 1;
    }
    (count > 0).then_some(sum / count as f64)
}

pub(super) fn empty_bar_observation(bar: usize) -> BarObservation {
    BarObservation {
        bar,
        expected: 0,
        perfect: 0,
        good: 0,
        early: 0,
        late: 0,
        missed: 0,
        extra: 0,
        wrong_instrument: 0,
        matched_errors_ms: Vec::new(),
    }
}

pub(super) fn record_bar_judgement(entry: &mut BarObservation, judgement: Judgement) {
    entry.expected += 1;
    match judgement {
        Judgement::Perfect => entry.perfect += 1,
        Judgement::Good | Judgement::OnTime => entry.good += 1,
        Judgement::Early => entry.early += 1,
        Judgement::Late => entry.late += 1,
        Judgement::Missed => entry.missed += 1,
        Judgement::Extra => entry.extra += 1,
        Judgement::WrongInstrument => entry.wrong_instrument += 1,
    }
}

/// Per-note matched timing outcomes with expected note identity (#677).
///
/// Only canonically matched hits participate: a matched hit carries the
/// expected note's instrument and timeline beat, so the source bar (through
/// the same mapping the bar grouping uses) and the within-bar position are
/// the original expected note identity, never the performer's strike. A
/// canonically confirmed miss retains the expected note's location. Extras
/// and wrong-instrument results never create note-location evidence. Ordered
/// maps keep the output deterministic under any input enumeration order.
pub(super) fn diagnosis_note_timing(
    results: &[rudiment_core::HitResult],
    bar_beats: f64,
    performed_bars: &[usize],
) -> Vec<NoteTimingRecord> {
    note_timing_with_authored_order(results, bar_beats, performed_bars, None)
}

pub(super) fn note_timing_with_authored_order(
    results: &[HitResult],
    bar_beats: f64,
    performed_bars: &[usize],
    source_order: Option<&BTreeMap<String, usize>>,
) -> Vec<NoteTimingRecord> {
    type NoteKey = (usize, i64, Instrument, String, NoteTimingOutcome);
    type NoteAggregate = (u32, usize);
    let Some(bar_map) = DiagnosisBarMap::new(bar_beats, performed_bars) else {
        return Vec::new();
    };
    let mut notes: BTreeMap<NoteKey, NoteAggregate> = BTreeMap::new();
    for (result_index, result) in results.iter().enumerate() {
        let outcome = match result.judgement {
            Judgement::Late => NoteTimingOutcome::Late,
            Judgement::Early => NoteTimingOutcome::Early,
            Judgement::Perfect | Judgement::Good | Judgement::OnTime => NoteTimingOutcome::OnTime,
            Judgement::Missed => NoteTimingOutcome::Missed,
            Judgement::Extra | Judgement::WrongInstrument => continue,
        };
        let Some((bar, offset_micro_beats)) = result.expected_beat.and_then(|beat| {
            let beat = beat.max(0.0);
            let bar = bar_map.source_bar(beat)?;
            let offset = beat - (beat / bar_beats).floor() * bar_beats;
            Some((bar, (offset * 1_000_000.0).round() as i64))
        }) else {
            continue;
        };
        let expected_id = result
            .expected_id
            .as_deref()
            .map(crate::live_feedback::display_expected_id)
            .unwrap_or_else(|| format!("unidentified-{result_index}"));
        let authored_order = match source_order {
            Some(order) => {
                let Some(&index) = order.get(&expected_id) else {
                    continue;
                };
                index
            }
            None => result_index,
        };
        let entry = notes
            .entry((
                bar,
                offset_micro_beats,
                result.instrument,
                expected_id,
                outcome,
            ))
            .or_insert((0, authored_order));
        entry.0 += 1;
        entry.1 = entry.1.min(authored_order);
    }
    notes
        .into_iter()
        .map(
            |(
                (bar, offset_micro_beats, instrument, _expected_id, outcome),
                (count, authored_order),
            )| {
                NoteTimingRecord {
                    bar,
                    offset_micro_beats,
                    instrument,
                    outcome,
                    count,
                    authored_order,
                }
            },
        )
        .collect()
}

/// Group canonical hit results into per-bar observations for diagnosis.
///
/// Extra hits carry no expected beat and stay in the attempt-level canonical
/// counts.
pub(super) fn diagnosis_bar_observations(
    results: &[rudiment_core::HitResult],
    bar_beats: f64,
    performed_bars: &[usize],
) -> Vec<BarObservation> {
    let Some(bar_map) = DiagnosisBarMap::new(bar_beats, performed_bars) else {
        return Vec::new();
    };
    let mut bars: BTreeMap<usize, BarObservation> = BTreeMap::new();
    for result in results {
        let Some(bar) = result
            .expected_beat
            .and_then(|beat| bar_map.source_bar(beat))
        else {
            continue;
        };
        let entry = bars
            .entry(bar)
            .or_insert_with(|| empty_bar_observation(bar));
        record_bar_judgement(entry, result.judgement);
        if matches!(
            result.judgement,
            Judgement::Perfect
                | Judgement::Good
                | Judgement::OnTime
                | Judgement::Early
                | Judgement::Late
        ) && let Some(error) = result.error_ms
        {
            entry.matched_errors_ms.push(error);
        }
    }
    bars.into_values().collect()
}

/// Build the read-only attempt observation the diagnosis policy consumes.
pub(super) fn diagnosis_observation(
    attempt: u64,
    exercise: &str,
    performed_bars: &[usize],
    conditions: PracticeConditions,
    bar_beats: f64,
    summary: &SessionSummary,
) -> AttemptObservation {
    diagnosis_observation_with_order(
        attempt,
        exercise,
        performed_bars,
        conditions,
        bar_beats,
        summary,
        None,
    )
}

pub(super) fn diagnosis_observation_with_order(
    attempt: u64,
    exercise: &str,
    performed_bars: &[usize],
    conditions: PracticeConditions,
    bar_beats: f64,
    summary: &SessionSummary,
    source_order: Option<&BTreeMap<String, usize>>,
) -> AttemptObservation {
    let mut observation =
        AttemptObservation::new(attempt, exercise, performed_bars.to_vec(), conditions);
    observation.canonical =
        CanonicalAttemptResult::from_results(summary.expected, &summary.results);
    observation.bars = diagnosis_bar_observations(&summary.results, bar_beats, performed_bars);
    observation.note_timing =
        note_timing_with_authored_order(&summary.results, bar_beats, performed_bars, source_order);
    observation
}

/// Stable identity of a surfaced recommendation for persisted dismissal.
///
/// It mirrors the policy's own prompt key: the same exercise, section,
/// practice conditions and evidence digest never re-prompt after a dismissal,
/// while changed or worsening evidence produces a new key.
pub(super) fn diagnosis_prompt_key(recommendation: &DiagnosisRecommendation) -> String {
    let evidence = &recommendation.evidence;
    format!(
        "{}|{}|{}|{}|{}",
        diagnosis_recommendation_identity(recommendation),
        evidence.failing_attempts,
        evidence.failed_required,
        evidence.wrong_instrument,
        evidence.extra,
    )
}

/// The part of a recommendation's identity that does not grow with every
/// further failing repetition: exercise, suggested section and the conditions
/// the evidence was performed under.
///
/// During one continuous loop run the evidence counts increase monotonically
/// while the weakness itself is unchanged. Dismissal is therefore remembered
/// by this stable identity for the rest of the run, so dismissing a suggestion
/// and continuing to loop does not bring it straight back.
pub(super) fn diagnosis_recommendation_identity(
    recommendation: &DiagnosisRecommendation,
) -> String {
    let evidence = &recommendation.evidence;
    let conditions = evidence.conditions;
    let canonical = conditions.canonical;
    format!(
        "{}|{}|{}|{:.6}|{}|{:.9}|{:.9}|{:.6}|{:.6}|{:.6}",
        evidence.exercise,
        recommendation.range.start,
        recommendation.range.end,
        conditions.bpm,
        conditions.metronome.label(),
        conditions.practice_tolerance_ms,
        conditions.context_cap_ms,
        canonical.perfect_ms,
        canonical.good_ms,
        canonical.match_ms,
    )
}

/// Whether a surfaced recommendation is already dismissed.
///
/// The persisted key suppresses the exact evidence across reloads. The
/// run-scoped identity additionally suppresses the same section and conditions
/// while a continuous loop keeps producing more of the same evidence.
pub(super) fn diagnosis_prompt_suppressed(
    recommendation: &DiagnosisRecommendation,
    persisted: Option<&str>,
    run_dismissed: Option<&str>,
) -> bool {
    persisted == Some(diagnosis_prompt_key(recommendation).as_str())
        || run_dismissed == Some(diagnosis_recommendation_identity(recommendation).as_str())
}
