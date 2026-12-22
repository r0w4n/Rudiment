//! Live feedback projection shared by the practice surfaces.
//!
//! The authoritative projection is merged in place and serialized at most
//! once per visual commit. This module owns the projection and presenter
//! state only; App still owns the scoring ledger, transport lifecycle and
//! frame scheduling that feed it.

use leptos::prelude::*;
use rudiment_core::practice::BarSequence;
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
}

pub(super) fn display_expected_id(id: &str) -> String {
    id.rsplit_once("-loop")
        .filter(|(_, repetition)| repetition.parse::<u8>().is_ok())
        .map(|(base, _)| base.to_string())
        .unwrap_or_else(|| id.to_string())
}

pub(super) fn live_feedback_from_scoring(
    feedback: &[ScoringFeedback],
    sequence: &BarSequence,
    bpm: f64,
    tempo_map: &[TempoChange],
    origin_ms: f64,
    latency_ms: f64,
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
            LiveJudgement {
                expected_id: expanded_id.map(display_expected_id),
                iteration: expanded_id
                    .and_then(|id| id.rsplit_once("-loop"))
                    .and_then(|(_, suffix)| suffix.parse::<usize>().ok())
                    .and_then(|value| value.checked_sub(1))
                    .or_else(|| {
                        actual_timeline_beat.map(|beat| {
                            ((beat - sequence.origin()).max(0.0) / sequence.length()).floor()
                                as usize
                        })
                    }),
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
