//! Live feedback projection shared by the practice surfaces.
//!
//! The authoritative projection is merged in place and serialized at most
//! once per visual commit. This module owns the projection and presenter
//! state only; App still owns the scoring ledger, transport lifecycle and
//! frame scheduling that feed it.

use leptos::prelude::*;
use rudiment_core::practice::{BarSequence, GapCycle};
use rudiment_core::precision::project_judgement;
use rudiment_core::{
    DEFAULT_MATCH_MS, Instrument, Judgement, ScoringFeedback, TempoChange, beat_at_elapsed_ms,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};
use wasm_bindgen::JsValue;

use crate::LIVE_UNMATCHED_FEEDBACK_LIMIT;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct LiveJudgement {
    pub(super) expected_id: Option<String>,
    #[serde(default)]
    pub(super) iteration: Option<usize>,
    pub(super) expected_beat: Option<f64>,
    pub(super) actual_beat: Option<f64>,
    pub(super) instrument: Instrument,
    pub(super) judgement: Judgement,
    pub(super) error_ms: f64,
    pub(super) excellent: bool,
    pub(super) note_score: f64,
    pub(super) event_id: Option<String>,
    #[serde(default)]
    pub(super) confirmed: bool,
    /// Whether the owning attempt's gap cycle withholds visual timing
    /// feedback at this judgement's notated position (D5). Classified by
    /// the attempt that produced the judgement at creation time, so a
    /// successor launch can never re-label an outgoing attempt's drained
    /// tail. Display-only: canonical scoring and history are untouched.
    #[serde(default)]
    pub(super) suppressed: bool,
}

pub(super) fn display_expected_id(id: &str) -> String {
    id.rsplit_once("-loop")
        .filter(|(_, repetition)| repetition.parse::<u8>().is_ok())
        .map(|(base, _)| base.to_string())
        .unwrap_or_else(|| id.to_string())
}

/// The owning attempt's frozen gap classification context (D5): the cycle
/// plus the executed bars performed before the attempt's timeline. Bound at
/// creation so drained handoff feedback can never be re-labelled by a
/// successor with a different scope or carry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct GapFeedbackContext {
    pub(super) cycle: GapCycle,
    pub(super) bar_origin: usize,
}

pub(super) fn live_feedback_from_scoring(
    feedback: &[ScoringFeedback],
    sequence: &BarSequence,
    bpm: f64,
    tempo_map: &[TempoChange],
    origin_ms: f64,
    latency_ms: f64,
    gap: GapFeedbackContext,
) -> Vec<LiveJudgement> {
    feedback
        .iter()
        .enumerate()
        .map(|(index, feedback)| {
            let result = &feedback.result;
            let expanded_id = result.expected_id.as_deref();
            let actual_timeline_beat = result.actual_timestamp_ms.map(|timestamp| {
                beat_at_elapsed_ms(timestamp - latency_ms - origin_ms, bpm, tempo_map)
            });
            let iteration = expanded_id
                .and_then(|id| id.rsplit_once("-loop"))
                .and_then(|(_, suffix)| suffix.parse::<usize>().ok())
                .and_then(|value| value.checked_sub(1))
                .or_else(|| {
                    actual_timeline_beat.map(|beat| {
                        ((beat - sequence.origin()).max(0.0) / sequence.length()).floor() as usize
                    })
                });
            // The suppression preference matches where the feedback paints:
            // the expected position, falling back to the actual one for
            // unmatched strikes. Unmappable positions stay visible.
            let display_beat = result
                .expected_beat
                .map(|beat| sequence.display_beat(beat))
                .or_else(|| {
                    actual_timeline_beat
                        .map(|beat| sequence.display_beat(beat.max(sequence.origin())))
                });
            LiveJudgement {
                expected_id: expanded_id.map(display_expected_id),
                iteration,
                expected_beat: result.expected_beat.map(|beat| sequence.display_beat(beat)),
                actual_beat: actual_timeline_beat
                    .map(|beat| sequence.display_beat(beat.max(sequence.origin()))),
                instrument: result.instrument,
                judgement: result.judgement,
                error_ms: result.error_ms.unwrap_or(0.0),
                excellent: result.excellent,
                note_score: result.note_score,
                event_id: Some(format!(
                    "{}:{}:{}",
                    expanded_id.unwrap_or("unmatched"),
                    result
                        .actual_timestamp_ms
                        .map(|value| format!("{value:.3}"))
                        .unwrap_or_else(|| "none".into()),
                    index
                )),
                confirmed: feedback.confirmed,
                suppressed: display_beat.is_some_and(|display_beat| {
                    gap.cycle.suppresses_display_beat(
                        gap.bar_origin,
                        sequence.bars(),
                        sequence.bar_beats(),
                        iteration.unwrap_or(0),
                        display_beat,
                    )
                }),
            }
        })
        .collect()
}

/// Merge a scoring update into the authoritative projection in place and
/// report whether the projection changed. The update is keyed: expected
/// judgements by (expected id, iteration) and unmatched strikes by event id,
/// so a hit only rewrites the entries it produced.
pub(super) fn merge_live_feedback(
    current: &mut Vec<LiveJudgement>,
    update: Vec<LiveJudgement>,
) -> bool {
    // Every update carries the complete current provisional projection. Keep
    // only its final value for each key, then replace matching confirmed
    // values in one pass. Repeated retain calls made a burst of provisional
    // invalid strikes quadratic before any renderer work began.
    let mut expected_keys = HashSet::new();
    let mut event_keys = HashSet::new();
    let mut replacement = update
        .into_iter()
        .rev()
        .filter(|judgement| {
            if let Some(expected_id) = &judgement.expected_id {
                expected_keys.insert((expected_id.clone(), judgement.iteration))
            } else if let Some(event_id) = &judgement.event_id {
                event_keys.insert(event_id.clone())
            } else {
                true
            }
        })
        .collect::<Vec<_>>();
    replacement.reverse();
    // Content changes whenever entries are replaced, removed or appended.
    // Track that while the keyed sets are already built instead of
    // re-comparing whole projections afterwards.
    let mut changed = !replacement.is_empty();
    current.retain(|judgement| {
        let keep = judgement.confirmed
            && if let Some(expected_id) = &judgement.expected_id {
                !expected_keys.contains(&(expected_id.clone(), judgement.iteration))
            } else if let Some(event_id) = &judgement.event_id {
                !event_keys.contains(event_id)
            } else {
                true
            };
        if !keep {
            changed = true;
        }
        keep
    });
    current.extend(replacement);
    // The scorer retains every confirmed invalid hit for the authoritative
    // summary. Only bound the visual projection: thousands of overlapping
    // unmatched markers are no longer readable and would make a long
    // continuous practice session progressively more expensive to render.
    let unmatched = current
        .iter()
        .filter(|judgement| judgement.expected_id.is_none())
        .count();
    let mut discard = unmatched.saturating_sub(LIVE_UNMATCHED_FEEDBACK_LIMIT);
    changed |= discard > 0;
    current.retain(|judgement| {
        if judgement.expected_id.is_none() && discard > 0 {
            discard -= 1;
            false
        } else {
            true
        }
    });
    changed
}

/// Remove judgements whose event id is listed in `ids`, reporting whether the
/// projection changed (issue 278 A). The boundary drain's settled tail
/// feedback belongs to the outgoing attempt; once its summary is complete the
/// repeated attempt must begin unjudged, while judgements the successor
/// itself produced (different event ids, including re-judgements of the same
/// notes) survive untouched.
pub(super) fn remove_drained_events(visible: &mut Vec<LiveJudgement>, ids: &[String]) -> bool {
    if ids.is_empty() {
        return false;
    }
    let before = visible.len();
    visible.retain(|judgement| {
        judgement
            .event_id
            .as_ref()
            .is_none_or(|event_id| !ids.contains(event_id))
    });
    before != visible.len()
}

/// Keyed, revisioned presentation state for the live feedback projection.
///
/// The authoritative projection stays in the `live` signal and is merged in
/// place: a scored hit never clones the current-loop vector, never re-compares
/// whole projections and never serializes it. Every mutation marks the state
/// dirty, and the serialized notation projection is produced at most once per
/// visual commit - by the transport frame's feedback turn or by an explicit
/// flush on pause - instead of once per hit. Confirmation ticks and hits
/// therefore share the same single commit in a frame.
pub(super) struct FeedbackPresenter {
    live: RwSignal<Vec<LiveJudgement>>,
    /// Monotonic counter bumped whenever the projection content changes.
    revision: Cell<u64>,
    /// Whether the projection changed since the last visual commit.
    dirty: Cell<bool>,
    /// Optional display-only projection (adaptive precision, issue 209)
    /// applied when the projection is serialized for feedback. It never
    /// mutates the stored canonical judgements.
    projector: FeedbackProjector,
}

/// Practice-only visible feedback projection for adaptive precision
/// (issue 209). Applied only while Adaptive mode is on, and only to the
/// display/feedback payloads: the canonical `SessionSummary`, scores, stars,
/// high scores and progression always keep the fixed scoring. Matched
/// in-window hits collapse Perfect/Good into a single visible Good within
/// the current adaptive tolerance; everything else keeps its canonical
/// judgement.
#[allow(dead_code)]
pub(super) fn project_live_for_display(
    entries: &[LiveJudgement],
    tolerance_ms: f64,
) -> Vec<LiveJudgement> {
    entries
        .iter()
        .map(|entry| {
            let mut projected = entry.clone();
            projected.judgement = project_judgement(
                entry.judgement,
                entry.error_ms,
                tolerance_ms,
                DEFAULT_MATCH_MS,
            );
            // Perfect collapses into the combined Good category in the
            // practice projection only.
            if projected.judgement == Judgement::Good && entry.judgement == Judgement::Perfect {
                projected.excellent = false;
            }
            projected
        })
        .collect()
}

type FeedbackProjector = RefCell<Option<Rc<dyn Fn(&[LiveJudgement]) -> Vec<LiveJudgement>>>>;

impl FeedbackPresenter {
    pub(super) fn new(live: RwSignal<Vec<LiveJudgement>>) -> Self {
        Self {
            live,
            revision: Cell::new(0),
            dirty: true.into(),
            projector: RefCell::new(None),
        }
    }

    /// Install the adaptive-precision display projector (issue 209). Dormant
    /// (identity) unless adaptive mode is on with a valid tolerance.
    pub(super) fn set_projector(
        &self,
        projector: impl Fn(&[LiveJudgement]) -> Vec<LiveJudgement> + 'static,
    ) {
        *self.projector.borrow_mut() = Some(Rc::new(projector));
    }

    /// Replace the projection wholesale (loop, attempt and run resets keep
    /// the existing clear semantics of the previous behaviour).
    pub(super) fn replace(&self, entries: Vec<LiveJudgement>) {
        self.live.set(entries);
        self.bump();
    }

    /// Merge one scoring update in place. `post` applies the caller's
    /// loop-iteration filter after the keyed merge and reports whether it
    /// removed anything. No presentation work happens here.
    pub(super) fn merge(
        &self,
        update: Vec<LiveJudgement>,
        post: impl FnOnce(&mut Vec<LiveJudgement>) -> bool,
    ) -> bool {
        if update.is_empty() {
            return false;
        }
        let mut changed = false;
        self.live.update(|visible| {
            changed = merge_live_feedback(visible, update);
            changed |= post(visible);
        });
        if changed {
            self.bump();
        }
        changed
    }

    /// Serialize the projection once per visual commit, or report that
    /// nothing changed since the previous one. Unchanged feedback is neither
    /// cloned nor serialized again, whatever the hit rate.
    pub(super) fn take_commit(&self) -> Option<JsValue> {
        if !self.dirty.get() {
            return None;
        }
        self.dirty.set(false);
        let projection = self.live.read_untracked();
        let projection = match &*self.projector.borrow() {
            Some(project) => project(&projection),
            None => projection.clone(),
        };
        Some(serde_wasm_bindgen::to_value(&projection).unwrap_or(JsValue::NULL))
    }

    pub(super) fn mark_dirty(&self) {
        self.dirty.set(true);
    }

    /// Remove judgements by event id, keyed and in place (issue 278 A). The
    /// drained boundary ledger merges the outgoing attempt's settled tail
    /// feedback into the successor's projection so a boundary hit stays
    /// briefly visible; once the outgoing attempt's summary is complete those
    /// judgements belong to the previous attempt and must not persist as
    /// stale feedback into the repeated one. Entries the successor itself
    /// re-judged carry different event ids and survive.
    pub(super) fn remove_event_ids(&self, ids: &[String]) -> bool {
        let mut changed = false;
        self.live.update(|visible| {
            changed = remove_drained_events(visible, ids);
        });
        if changed {
            self.bump();
        }
        changed
    }

    pub(super) fn mark_clean(&self) {
        self.dirty.set(false);
    }

    fn bump(&self) {
        self.revision.set(self.revision.get() + 1);
        self.dirty.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rudiment_core::{
        Articulation, Exercise, ExpectedHit, Hand, Instrument, Judgement, ScoringFeedback,
    };

    fn exercise_with_bars(bars: usize) -> Exercise {
        let hits = (0..bars)
            .map(|bar| ExpectedHit {
                id: format!("h{bar}"),
                tick: (bar as f64 * 4.0 * 480.0) as u64,
                beat: bar as f64 * 4.0,
                notation_beat: bar as f64 * 4.0,
                raw_duration_ticks: None,
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: Articulation::Unspecified,
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::R,
                channel: 9,
                note: 38,
            })
            .collect();
        Exercise {
            id: "test".into(),
            title: "Test".into(),
            content_hash: "hash".into(),
            schema_version: 1,
            ticks_per_beat: 480,
            tempo_bpm: 60.0,
            tempo_map: Vec::new(),
            end_tick: 0,
            meter_numerator: 4,
            meter_denominator: 4,
            hits,
            track_names: vec![],
            playable_tracks: vec![],
            selected_track: 0,
            warnings: vec![],
        }
    }

    fn matched_hit(expected_beat: f64) -> ScoringFeedback {
        ScoringFeedback {
            result: rudiment_core::HitResult {
                expected_id: Some("note-1".into()),
                expected_beat: Some(expected_beat),
                expected_timestamp_ms: Some(expected_beat * 1000.0),
                observed_ms: Some(expected_beat * 1000.0),
                actual_timestamp_ms: Some(expected_beat * 1000.0),
                error_ms: Some(0.0),
                window_ms: 100.0,
                instrument: Instrument::Snare,
                midi_note: Some(38),
                judgement: Judgement::Perfect,
                excellent: true,
                note_score: 100.0,
                missed: false,
            },
            confirmed: true,
        }
    }

    #[test]
    fn practice_projection_changes_feedback_not_canonical_scoring_or_observation() {
        use rudiment_core::learning::{
            CanonicalAttemptResult, MetronomeSupport, PracticeConditions,
        };
        use rudiment_core::scoring::{ScoringConfig, score_session_with_config};
        use rudiment_core::{InputSource, ObservedHit};

        let exercise = exercise_with_bars(1);
        let observed = vec![ObservedHit {
            timestamp_ms: 45.0,
            instrument: Instrument::Snare,
            articulation: Articulation::Unspecified,
            velocity: 100,
            source: InputSource::Midi,
            raw_note: Some(38),
            raw_channel: Some(10),
        }];
        let summary = score_session_with_config(
            &exercise.hits,
            &observed,
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
        );
        assert_eq!(summary.results[0].judgement, Judgement::Good);
        let feedback = [ScoringFeedback {
            result: summary.results[0].clone(),
            confirmed: true,
        }];
        let sequence = BarSequence::new(&exercise, &[0]);
        let canonical_live = live_feedback_from_scoring(
            &feedback,
            &sequence,
            60.0,
            &[],
            0.0,
            0.0,
            GapFeedbackContext {
                cycle: GapCycle::default(),
                bar_origin: 0,
            },
        );
        let narrow_feedback = project_live_for_display(&canonical_live, 30.0);
        let wide_feedback = project_live_for_display(&canonical_live, 60.0);
        assert_eq!(narrow_feedback[0].judgement, Judgement::Late);
        assert_eq!(wide_feedback[0].judgement, Judgement::Good);

        let conditions = |practice_tolerance_ms| {
            PracticeConditions::new(60.0, MetronomeSupport::Off, practice_tolerance_ms, 100.0)
        };
        let narrow_observation = crate::coach_observation::diagnosis_observation(
            1,
            "test",
            &[0],
            conditions(30.0),
            4.0,
            &summary,
        );
        let wide_observation = crate::coach_observation::diagnosis_observation(
            1,
            "test",
            &[0],
            conditions(60.0),
            4.0,
            &summary,
        );
        assert_eq!(
            CanonicalAttemptResult::from_results(summary.expected, &summary.results),
            narrow_observation.canonical
        );
        assert_eq!(narrow_observation.canonical, wide_observation.canonical);
    }

    #[test]
    fn live_feedback_classification_binds_to_the_owning_attempt() {
        // Selected bars 2 and 5 of a 6-bar exercise in 4/4 at 60 BPM. The
        // cycle is 2/2 with hidden visual support.
        let exercise = exercise_with_bars(6);
        let sequence = BarSequence::new(&exercise, &[2, 5]);
        let gap = GapCycle {
            audible_bars: 2,
            quiet_bars: 2,
            enabled: true,
            ever_active: true,
            quiet_volume: 0.0,
            hide_visual: true,
        };
        // Expected beat 8.5 paints in source bar 2 (executed bar 0 -> audible);
        // 20.5 paints in source bar 5 (iteration 1 -> executed 3 -> quiet).
        let update = live_feedback_from_scoring(
            &[matched_hit(8.5), matched_hit(20.5)],
            &sequence,
            60.0,
            &[],
            0.0,
            0.0,
            GapFeedbackContext {
                cycle: gap,
                bar_origin: 0,
            },
        );
        assert_eq!(update.len(), 2);
        assert!(!update[0].suppressed);
        assert!(update[1].suppressed);
        // The classification is per entry and stable: quiet-audio practice
        // (hide option off) keeps the same position visible.
        let quiet_audio = GapCycle {
            hide_visual: false,
            ..gap
        };
        let update = live_feedback_from_scoring(
            &[matched_hit(20.5)],
            &sequence,
            60.0,
            &[],
            0.0,
            0.0,
            GapFeedbackContext {
                cycle: quiet_audio,
                bar_origin: 0,
            },
        );
        assert!(!update[0].suppressed);
        // A carried origin (resume after a chunk relaunch) shifts the
        // classification exactly like the click scheduler: with 3 executed
        // bars already performed in a 2/2 cycle, the position that was
        // audible at origin 0 is quiet now.
        let update = live_feedback_from_scoring(
            &[matched_hit(8.5)],
            &sequence,
            60.0,
            &[],
            0.0,
            0.0,
            GapFeedbackContext {
                cycle: gap,
                bar_origin: 3,
            },
        );
        assert!(update[0].suppressed);
    }
}
