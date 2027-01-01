#![allow(dead_code)]

use crate::{AdaptiveDecision, AdaptivePhase, AdaptiveSplash};
use rudiment_core::learning::{DecisionGuidance, GuidanceAction};

#[derive(Debug, Clone, PartialEq)]
pub(super) struct AdaptiveStatus {
    pub(super) phase: AdaptivePhase,
    pub(super) bpm: f64,
    pub(super) bars: Vec<usize>,
    pub(super) explanation: String,
    /// Structured facts, the one next action and the success measure. A
    /// rejected policy decision still carries typed hold guidance, so this is
    /// `None` only for decisions built outside the adaptive session.
    pub(super) guidance: Option<DecisionGuidance>,
    /// Accuracy of the just-completed attempt, reported only for
    /// whole-selection attempts so bar and full-piece figures stay apart.
    pub(super) attempt_accuracy: Option<f64>,
    /// Tempo the just-completed attempt was performed at.
    pub(super) attempt_bpm: f64,
    /// Comparable improvement in percentage points versus the previous
    /// full-piece attempt at the same tempo, when meaningful.
    pub(super) improvement_points: Option<f64>,
    /// Accuracy of the diagnostic baseline when the decision concludes a
    /// diagnostic attempt (issue 241); the announcement pairs it with the
    /// attempt accuracy so both comparable original-tempo scores show.
    pub(super) baseline_accuracy: Option<f64>,
}

impl AdaptiveStatus {
    pub(super) fn from_decision(decision: &AdaptiveDecision) -> Self {
        Self {
            phase: decision.phase,
            bpm: decision.bpm,
            bars: decision.bars.clone(),
            explanation: decision.explanation.clone(),
            guidance: decision.guidance.clone(),
            attempt_accuracy: decision.attempt_accuracy,
            attempt_bpm: decision.attempt_bpm,
            improvement_points: decision.improvement_points,
            baseline_accuracy: decision.baseline_accuracy,
        }
    }

    /// The coach announcement for this decision: the learning policy's own
    /// reason text, never an internal phase name. A focused-bar decision says
    /// so in learner terms, and the upcoming tempo is appended only when the
    /// reason does not already state it.
    pub(super) fn reason(&self) -> String {
        let mut reason = match self.phase {
            AdaptivePhase::BarPractice => format!("Focused bars \u{2014} {}", self.explanation),
            _ => self.explanation.clone(),
        };
        if !reason.contains("BPM") {
            reason.push_str(&format!(" \u{00b7} {} BPM", splash_bpm(self.bpm)));
        }
        reason
    }

    /// The typed player-facing line: what happened and the single next action.
    /// It is rendered from structured fields, never by parsing [`Self::reason`].
    pub(super) fn guidance_text(&self) -> Option<String> {
        self.guidance.as_ref().map(DecisionGuidance::summary_text)
    }

    /// The quieter success measure: what will be re-checked, without
    /// promising that another pass will be promoted.
    pub(super) fn guidance_success(&self) -> Option<String> {
        self.guidance.as_ref().map(|guidance| {
            let conditions = guidance.conditions_text();
            let success = guidance.success_text();
            if conditions.is_empty() {
                success
            } else {
                format!("{conditions} {success}")
            }
        })
    }

    pub(super) fn retries_with_eighth_click(&self) -> bool {
        self.guidance
            .as_ref()
            .is_some_and(|guidance| guidance.action == GuidanceAction::RetryWithEighthClick)
    }

    pub(super) fn retry_button_label(&self) -> &'static str {
        if self.retries_with_eighth_click() {
            "Retry with eighth-note click"
        } else {
            "Retry Coach check"
        }
    }
}

/// Whole-number BPM formatting for the announcement: "80" or "77.5".
pub(super) fn splash_bpm(value: f64) -> String {
    if (value - value.round()).abs() < 0.05 {
        format!("{:.0}", value.round())
    } else {
        format!("{value:.1}")
    }
}

impl AdaptiveSplash {
    /// The factual detail shared by every announcement: the completed
    /// whole-selection attempt's accuracy at its tempo plus a comparable
    /// improvement when one exists — factual data only, no praise.
    fn detail_from_status(status: &AdaptiveStatus) -> String {
        let Some(accuracy) = status.attempt_accuracy else {
            return String::new();
        };
        // Issue 241: a diagnostic result reports the two comparable
        // original-tempo scores beside each other with the signed
        // percentage-point change — factual even when performance has not
        // improved, so nothing improvement-shaped is claimed for an equal
        // or worse result.
        if let Some(baseline) = status.baseline_accuracy {
            let signed = status
                .improvement_points
                .map(|delta| format!(" ({delta:+.0} pp)"))
                .unwrap_or_default();
            return format!(
                "Baseline {:.0}% \u{2192} {:.0}% at {} BPM{signed}",
                baseline,
                accuracy,
                splash_bpm(status.attempt_bpm)
            );
        }
        let mut detail = format!(
            "{:.0}% accuracy at {} BPM",
            accuracy,
            splash_bpm(status.attempt_bpm)
        );
        if let Some(delta) = status.improvement_points {
            detail.push_str(&format!(" ({delta:+.0} pp)"));
        }
        detail
    }

    /// Build the announcement from the decision the controller returned for
    /// a completed attempt: "Bar practice · 72 BPM" over
    /// "65% accuracy at 80 BPM (+4 pp)" for whole-selection attempts, or the
    /// factual explanation for guided bar attempts, which keeps bar and
    /// full-piece scopes distinct.
    pub(super) fn from_status(status: &AdaptiveStatus) -> Self {
        Self {
            heading: status.reason(),
            detail: Self::detail_from_status(status),
        }
    }

    /// The entry announcement (issue 230) shown during the count-in that
    /// precedes the first attempt of a bar-practice episode: it names the
    /// upcoming remedial bars in the displayed numbering so the learner knows
    /// what will be repeated before the count-in starts, with the completed
    /// attempt's factual detail underneath.
    pub(super) fn bar_practice_entry(status: &AdaptiveStatus) -> Self {
        let accuracy = Self::detail_from_status(status);
        let bars = displayed_bar_list(&status.bars);
        Self {
            heading: status.reason(),
            detail: if accuracy.is_empty() {
                bars
            } else {
                format!("{bars} \u{00b7} {accuracy}")
            },
        }
    }

    /// The diagnostic-transition announcement (issue 241): the clear
    /// progress-check phrasing with the original target tempo, shown during
    /// the configured count-in before the full-piece attempt. No
    /// confirmation is required; the completed consolidation run's factual
    /// detail stays underneath.
    pub(super) fn diagnostic_entry(status: &AdaptiveStatus) -> Self {
        let accuracy = Self::detail_from_status(status);
        let target = format!("Target tempo check \u{00b7} {} BPM", splash_bpm(status.bpm));
        Self {
            heading: status.reason(),
            detail: if accuracy.is_empty() {
                target
            } else {
                format!("{target} \u{00b7} {accuracy}")
            },
        }
    }
}

/// Displayed (1-based) description of the announced bars: "bar 3" for a
/// single bar, "bars 3–5" for a consecutive span and "bars 1, 3–5" for a
/// mix of single bars and spans, always in ascending order.
pub(super) fn displayed_bar_list(bars: &[usize]) -> String {
    let mut sorted = bars.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for &bar in &sorted {
        match spans.last_mut() {
            Some((_, end)) if *end + 1 == bar => *end = bar,
            _ => spans.push((bar, bar)),
        }
    }
    let parts: Vec<String> = spans
        .iter()
        .map(|(start, end)| {
            if start == end {
                format!("{}", start + 1)
            } else {
                format!("{}\u{2013}{}", start + 1, end + 1)
            }
        })
        .collect();
    let noun = if sorted.len() == 1 { "bar" } else { "bars" };
    format!("{noun} {}", parts.join(", "))
}
