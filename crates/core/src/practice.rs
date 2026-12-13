//! Platform-independent practice execution primitives.
//!
//! This module owns bar selection, sequencing and repetition configuration
//! shared by manual and adaptive practice. It knows nothing about the browser,
//! Tone.Transport scheduling, rendering or scoring policy.
//!
//! [`BarSequence`] normalises a selection against an exercise,
//! [`Repetition`] centralises configured loop semantics, and the expansion
//! helpers produce the timeline hits and tempo map for one scheduled chunk.
//! Transport scheduling, count-in choices and audio timing stay in the
//! browser integration layer.

use crate::{Exercise, ExpectedHit, TempoChange};

pub fn beats_per_bar(exercise: &Exercise) -> f64 {
    exercise.meter_numerator as f64 * 4.0 / exercise.meter_denominator.max(1) as f64
}
pub fn exercise_beats(exercise: &Exercise) -> f64 {
    let last = exercise.hits.iter().map(|hit| hit.beat).fold(0.0, f64::max);
    let bar_beats = beats_per_bar(exercise);
    ((last + 0.001) / bar_beats).ceil().max(1.0) * bar_beats
}
#[derive(Debug, Clone, PartialEq)]
pub struct BarSequence {
    pub bars: Vec<usize>,
    pub bar_beats: f64,
    pub origin: f64,
    pub total_bars: usize,
}

impl BarSequence {
    pub fn new(exercise: &Exercise, selected: &[usize]) -> Self {
        let bar_beats = beats_per_bar(exercise);
        let count = (exercise_beats(exercise) / bar_beats).ceil().max(1.0) as usize;
        let mut bars = selected
            .iter()
            .copied()
            .filter(|bar| *bar < count)
            .collect::<Vec<_>>();
        bars.sort_unstable();
        bars.dedup();
        if bars.is_empty() {
            bars = (0..count).collect();
        }
        let origin = bars[0] as f64 * bar_beats;
        Self {
            bars,
            bar_beats,
            origin,
            total_bars: count,
        }
    }

    pub fn length(&self) -> f64 {
        self.bars.len() as f64 * self.bar_beats
    }

    pub fn display_beat(&self, beat: f64) -> f64 {
        let within = (beat - self.origin).rem_euclid(self.length());
        let index = ((within / self.bar_beats).floor() as usize).min(self.bars.len() - 1);
        self.bars[index] as f64 * self.bar_beats + within - index as f64 * self.bar_beats
    }
}
pub fn expected_notes_per_bar(exercise: &Exercise) -> Vec<usize> {
    let bar_beats = beats_per_bar(exercise);
    let total_bars = (exercise_beats(exercise) / bar_beats).ceil().max(1.0) as usize;
    let mut counts = vec![0usize; total_bars];
    for hit in &exercise.hits {
        if let Some(count) = counts.get_mut(source_bar(hit, bar_beats)) {
            *count += 1;
        }
    }
    counts
}
pub fn legacy_selected_bars(exercise: &Exercise, start: usize, end: usize) -> Vec<usize> {
    let count = (exercise_beats(exercise) / beats_per_bar(exercise))
        .ceil()
        .max(1.0) as usize;
    let start = start.min(count - 1);
    let end = end.min(count - 1).max(start);
    if start == 0 && end + 1 == count {
        Vec::new()
    } else {
        (start..=end).collect()
    }
}
pub fn expanded_tempo_map(exercise: &Exercise, loops: u8) -> Vec<TempoChange> {
    let length = exercise_beats(exercise);
    (0..loops)
        .flat_map(|repetition| {
            exercise
                .tempo_map
                .iter()
                .filter(|change| change.beat < length)
                .cloned()
                .map(move |mut change| {
                    change.beat += repetition as f64 * length;
                    change.tick += (repetition as f64 * length * exercise.ticks_per_beat as f64)
                        .round() as u64;
                    change
                })
        })
        .collect()
}
pub fn scaled_tempo_map(exercise: &Exercise, loops: u8, bpm: f64) -> Vec<TempoChange> {
    let scale = bpm / exercise.tempo_bpm.max(1.0);
    expanded_tempo_map(exercise, loops)
        .into_iter()
        .map(|mut change| {
            change.bpm *= scale;
            change
        })
        .collect()
}
pub fn expanded_sequence_tempo_map(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
) -> Vec<TempoChange> {
    let mut result = Vec::new();
    for repetition in 0..loops {
        for (index, bar) in sequence.bars.iter().enumerate() {
            let source_start = *bar as f64 * sequence.bar_beats;
            let timeline_start = sequence.origin
                + repetition as f64 * sequence.length()
                + index as f64 * sequence.bar_beats;
            let first_after = exercise
                .tempo_map
                .partition_point(|change| change.beat <= source_start + 0.000_001);
            let start_bpm = first_after
                .checked_sub(1)
                .map(|index| exercise.tempo_map[index].bpm)
                .unwrap_or(exercise.tempo_bpm);
            let changes = std::iter::once((timeline_start, start_bpm)).chain(
                exercise.tempo_map[first_after..]
                    .iter()
                    .take_while(|change| {
                        change.beat < source_start + sequence.bar_beats - 0.000_001
                    })
                    .map(|change| (timeline_start + change.beat - source_start, change.bpm)),
            );
            for (beat, bpm) in changes {
                if result
                    .last()
                    .is_none_or(|last: &TempoChange| (last.bpm - bpm).abs() > 0.000_001)
                {
                    result.push(TempoChange {
                        tick: (beat * exercise.ticks_per_beat as f64).round() as u64,
                        beat,
                        bpm,
                    });
                }
            }
        }
    }
    result
}
pub fn retime_tempo_map(
    existing: &[TempoChange],
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
    beat: f64,
    bpm: f64,
) -> Vec<TempoChange> {
    let source = expanded_sequence_tempo_map(exercise, sequence, loops);
    let scale = bpm / exercise.tempo_bpm.max(1.0);
    let source_current = source
        .iter()
        .take_while(|change| change.beat <= beat + 0.000_001)
        .last()
        .map(|change| change.bpm)
        .unwrap_or(exercise.tempo_bpm);
    let mut result = existing
        .iter()
        .filter(|change| change.beat < beat - 0.000_001)
        .cloned()
        .collect::<Vec<_>>();
    result.push(TempoChange {
        tick: (beat.max(0.0) * exercise.ticks_per_beat as f64).round() as u64,
        beat: beat.max(0.0),
        bpm: source_current * scale,
    });
    result.extend(
        source
            .into_iter()
            .filter(|change| change.beat > beat + 0.000_001)
            .map(|mut change| {
                change.bpm *= scale;
                change
            }),
    );
    result
}
pub fn source_bar(hit: &ExpectedHit, bar_beats: f64) -> usize {
    ((hit.notation_beat + 0.000_001) / bar_beats)
        .floor()
        .max(0.0) as usize
}
pub fn expanded_sequence_hits(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
) -> Vec<ExpectedHit> {
    let mut source_by_bar = vec![Vec::new(); sequence.bars.last().copied().unwrap_or(0) + 1];
    for hit in &exercise.hits {
        let bar = source_bar(hit, sequence.bar_beats);
        if let Some(hits) = source_by_bar.get_mut(bar) {
            hits.push(hit);
        }
    }
    let mut result = Vec::new();
    for repetition in 0..loops {
        for (index, bar) in sequence.bars.iter().enumerate() {
            let source_start = *bar as f64 * sequence.bar_beats;
            let timeline_start = sequence.origin
                + repetition as f64 * sequence.length()
                + index as f64 * sequence.bar_beats;
            for hit in &source_by_bar[*bar] {
                let mut copy = (*hit).clone();
                copy.id = format!("{}-loop{}", copy.id, repetition + 1);
                copy.beat = timeline_start + hit.beat - source_start;
                result.push(copy);
            }
        }
    }
    result.sort_by(|left, right| left.beat.total_cmp(&right.beat));
    result
}
pub fn hits_in_bar(expected: &[ExpectedHit], start_beat: f64, end_beat: f64) -> Vec<ExpectedHit> {
    expected
        .iter()
        .filter(|hit| hit.beat >= start_beat && hit.beat < end_beat)
        .cloned()
        .collect()
}
pub fn repeat_bar_segment(offset: f64, bar_beats: f64, total_beats: f64) -> (f64, f64) {
    let start = (offset.max(0.0) / bar_beats).floor() * bar_beats;
    (start, (start + bar_beats).min(total_beats))
}

/// Iterations scheduled ahead for an endless loop setting. The transport
/// relaunches the next chunk at the boundary.
pub const CONTINUOUS_LOOP_CHUNK: u8 = 240;

/// Configured repetition of a practice run.
///
/// `loops == 0` is the persisted endless setting; the transport schedules one
/// bounded chunk at a time and relaunches it. Keeping this rule here prevents
/// each caller from re-deriving it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repetition {
    configured: u8,
}

impl Repetition {
    pub fn from_setting(loops: u8) -> Self {
        Self { configured: loops }
    }

    pub fn configured(self) -> u8 {
        self.configured
    }

    pub fn is_continuous(self) -> bool {
        self.configured == 0
    }

    /// Iterations to schedule in one transport chunk.
    pub fn scheduled_iterations(self) -> u8 {
        if self.is_continuous() {
            CONTINUOUS_LOOP_CHUNK
        } else {
            self.configured
        }
    }

    /// Combined loop progress/count readout. `iteration` is the zero-based
    /// visible loop index, so the first pass reads "1/1 LOOPS" and the final
    /// configured pass reads "N/N LOOPS". Endless mode shows an infinity
    /// total while the index keeps incrementing.
    pub fn label(self, iteration: usize) -> String {
        if self.is_continuous() {
            format!("{}/\u{221e} LOOPS", iteration + 1)
        } else {
            format!("{}/{} LOOPS", iteration + 1, self.configured)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paradiddle;

    fn exercise() -> Exercise {
        paradiddle()
    }

    #[test]
    fn selection_is_normalised_to_score_order() {
        let sequence = BarSequence::new(&exercise(), &[3, 1, 2, 9]);
        assert_eq!(sequence.bars, vec![1, 2, 3]);
        assert_eq!(sequence.total_bars, 4);
        assert!((sequence.origin - 4.0).abs() < f64::EPSILON);
        assert!((sequence.length() - 12.0).abs() < f64::EPSILON);
    }

    #[test]
    fn empty_selection_means_the_whole_exercise() {
        let sequence = BarSequence::new(&exercise(), &[]);
        assert_eq!(sequence.bars, vec![0, 1, 2, 3]);
    }

    #[test]
    fn legacy_range_migrates_to_individual_bars() {
        let exercise = exercise();
        assert_eq!(legacy_selected_bars(&exercise, 1, 2), vec![1, 2]);
        assert!(legacy_selected_bars(&exercise, 0, usize::MAX).is_empty());
    }

    #[test]
    fn continuous_repetition_schedules_a_bounded_chunk() {
        let continuous = Repetition::from_setting(0);
        assert!(continuous.is_continuous());
        assert_eq!(continuous.scheduled_iterations(), CONTINUOUS_LOOP_CHUNK);
        assert_eq!(continuous.label(2), "3/\u{221e} LOOPS");
        let fixed = Repetition::from_setting(4);
        assert!(!fixed.is_continuous());
        assert_eq!(fixed.scheduled_iterations(), 4);
        assert_eq!(fixed.label(3), "4/4 LOOPS");
    }

    #[test]
    fn expanded_hits_repeat_selected_bars_in_timeline_order() {
        let exercise = exercise();
        let sequence = BarSequence::new(&exercise, &[1, 2]);
        let hits = expanded_sequence_hits(&exercise, &sequence, 2);
        assert!(!hits.is_empty());
        assert!(hits.windows(2).all(|pair| pair[0].beat <= pair[1].beat));
        assert!(hits.iter().any(|hit| hit.id.ends_with("-loop2")));
        assert!(hits.iter().all(|hit| hit.beat >= sequence.origin));
    }

    #[test]
    fn expanded_tempo_map_follows_the_selected_bars() {
        let exercise = exercise();
        let sequence = BarSequence::new(&exercise, &[2]);
        let tempo = expanded_sequence_tempo_map(&exercise, &sequence, 2);
        assert!(!tempo.is_empty());
        assert!(tempo.iter().all(|change| change.beat >= sequence.origin));
    }

    #[test]
    fn retime_keeps_history_and_retimes_the_future() {
        let exercise = exercise();
        let sequence = BarSequence::new(&exercise, &[0]);
        let original = scaled_tempo_map(&exercise, 1, 60.0);
        let changed = retime_tempo_map(&original, &exercise, &sequence, 1, 4.0, 120.0);
        assert!(!changed.is_empty());
        assert!(changed.windows(2).all(|pair| pair[0].beat <= pair[1].beat));
    }

    #[test]
    fn bar_attempt_segments_stay_within_the_run() {
        let expected =
            expanded_sequence_hits(&exercise(), &BarSequence::new(&exercise(), &[0, 1]), 1);
        let segment = hits_in_bar(&expected, 0.0, 4.0);
        assert!(!segment.is_empty());
        assert!(segment.iter().all(|hit| hit.beat < 4.0));
        let (start, end) = repeat_bar_segment(3.5, 4.0, 8.0);
        assert_eq!((start, end), (0.0, 4.0));
        let (start, end) = repeat_bar_segment(5.0, 4.0, 8.0);
        assert_eq!((start, end), (4.0, 8.0));
    }
}
