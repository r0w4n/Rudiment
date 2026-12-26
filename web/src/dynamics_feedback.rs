//! Feedback-only presentation for authored accent and ghost attempts.

use rudiment_core::dynamics::{DynamicsAttemptAssessment, DynamicsContrast, assess_attempt};
use rudiment_core::{ExpectedHit, HitResult, InputSource, ObservedHit};

use crate::catalogue::builtin_catalogue;

/// Build the optional line shown in the completed performance summary.
///
/// Catalogue identity is the provenance boundary because MIDI imports can
/// carry velocity-derived accent flags. The core assessment still requires
/// matched MIDI observations and usable same-pad evidence.
pub(super) fn attempt_feedback_line(
    exercise_id: &str,
    input_source: InputSource,
    expected: &[ExpectedHit],
    results: &[HitResult],
    observed: &[ObservedHit],
) -> Option<String> {
    if input_source != InputSource::Midi || !is_authored_builtin(exercise_id) {
        return None;
    }
    let assessment = assess_attempt(expected, results, observed, true)?;
    assessment_line(assessment)
}

fn is_authored_builtin(exercise_id: &str) -> bool {
    builtin_catalogue()
        .iter()
        .any(|exercise| exercise.id == exercise_id)
}

fn assessment_line(assessment: DynamicsAttemptAssessment) -> Option<String> {
    let mut lines = Vec::with_capacity(2);
    if let Some(outcome) = assessment.accents
        && let Some(line) = accent_line(outcome)
    {
        lines.push(line);
    }
    if let Some(outcome) = assessment.ghosts
        && let Some(line) = ghost_line(outcome)
    {
        lines.push(line);
    }
    (!lines.is_empty()).then(|| lines.join(" "))
}

fn accent_line(outcome: DynamicsContrast) -> Option<&'static str> {
    match outcome {
        DynamicsContrast::Clear => Some("Accents showed clear velocity contrast with taps."),
        DynamicsContrast::Close => {
            Some("Accent and tap velocities were close. Keep the accents and play the taps softer.")
        }
        DynamicsContrast::Reversed => Some("Accent velocities were below tap velocities."),
        DynamicsContrast::Mixed => Some("Accent contrast varied between pads."),
        DynamicsContrast::Unavailable => None,
    }
}

fn ghost_line(outcome: DynamicsContrast) -> Option<&'static str> {
    match outcome {
        DynamicsContrast::Clear => Some("Ghosts showed clear velocity contrast with taps."),
        DynamicsContrast::Close => {
            Some("Ghost and tap velocities were close. Keep the ghosts softer than taps.")
        }
        DynamicsContrast::Reversed => Some("Ghost velocities were above tap velocities."),
        DynamicsContrast::Mixed => Some("Ghost contrast varied between pads."),
        DynamicsContrast::Unavailable => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_evidence_does_not_create_a_verdict_line() {
        assert_eq!(
            assessment_line(DynamicsAttemptAssessment {
                accents: Some(DynamicsContrast::Unavailable),
                ghosts: None,
            }),
            None
        );
    }

    #[test]
    fn close_contrast_line_stays_factual_and_feedback_only() {
        assert_eq!(
            assessment_line(DynamicsAttemptAssessment {
                accents: Some(DynamicsContrast::Close),
                ghosts: None,
            })
            .as_deref(),
            Some(
                "Accent and tap velocities were close. Keep the accents and play the taps softer."
            )
        );
    }

    #[test]
    fn ghost_feedback_names_only_the_measured_tap_contrast() {
        assert_eq!(
            assessment_line(DynamicsAttemptAssessment {
                accents: None,
                ghosts: Some(DynamicsContrast::Clear),
            })
            .as_deref(),
            Some("Ghosts showed clear velocity contrast with taps.")
        );
        assert_eq!(
            assessment_line(DynamicsAttemptAssessment {
                accents: None,
                ghosts: Some(DynamicsContrast::Reversed),
            })
            .as_deref(),
            Some("Ghost velocities were above tap velocities.")
        );
    }

    #[test]
    fn only_authored_catalogue_midi_is_eligible_for_feedback() {
        assert!(is_authored_builtin("single-paradiddle"));
        assert!(!is_authored_builtin("import-0123456789ab"));
        assert_eq!(
            attempt_feedback_line("single-paradiddle", InputSource::Demo, &[], &[], &[]),
            None
        );
        assert_eq!(
            attempt_feedback_line("import-0123456789ab", InputSource::Midi, &[], &[], &[]),
            None
        );
    }
}
