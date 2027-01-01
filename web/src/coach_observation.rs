use rudiment_core::learning::{
    AttemptObservation, BarObservation, CanonicalAttemptResult, MetronomeSupport,
    NoteTimingOutcome, NoteTimingRecord, PracticeConditions,
};
use rudiment_core::{HitResult, Instrument, Judgement, SessionSummary};
use std::collections::BTreeMap;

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
#[allow(dead_code)]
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
#[cfg(test)]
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
#[cfg(test)]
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
