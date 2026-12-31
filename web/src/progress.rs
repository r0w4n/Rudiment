//! Progress calculations for history, warm-ups and result views.
use crate::learning_paths;
use crate::records::{SessionRecord, WarmUpSessionRecord};
use rudiment_core::{Judgement, SessionSummary};
pub(super) fn format_practice_time(milliseconds: f64) -> String {
    let minutes = (milliseconds.max(0.0) / 60_000.0).floor() as u64;
    let hours = minutes / 60;
    let remaining = minutes % 60;
    match (hours, remaining) {
        (0, 1) => "1 minute".into(),
        (0, _) => format!("{remaining} minutes"),
        (1, 0) => "1 hour".into(),
        (_, 0) => format!("{hours} hours"),
        (1, 1) => "1 hour 1 minute".into(),
        (1, _) => format!("1 hour {remaining} minutes"),
        (_, 1) => format!("{hours} hours 1 minute"),
        _ => format!("{hours} hours {remaining} minutes"),
    }
}
pub(super) fn timing_hit_counts(summary: &SessionSummary) -> (usize, usize, usize, usize) {
    let perfect = summary
        .results
        .iter()
        .filter(|hit| hit.excellent || hit.judgement == Judgement::Perfect)
        .count();
    let good = summary
        .results
        .iter()
        .filter(|hit| {
            hit.judgement == Judgement::Good
                || (hit.judgement == Judgement::OnTime && !hit.excellent)
        })
        .count();
    let early = summary
        .results
        .iter()
        .filter(|hit| hit.judgement == Judgement::Early)
        .count();
    let late = summary
        .results
        .iter()
        .filter(|hit| hit.judgement == Judgement::Late)
        .count();
    (perfect, good, early, late)
}
pub(super) fn percentage(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        100.0 * count as f64 / total as f64
    }
}
pub(super) fn display_score(score: Option<f64>) -> String {
    score
        .map(|value| format!("{value:.0}"))
        .unwrap_or_else(|| "—".into())
}
/// Saved performances are comparable only at the same tempo: the interface
/// exposes whole BPM values, so half a BPM is a safe equality margin for the
/// stored floating-point tempo.
pub(super) fn same_tempo(left: f64, right: f64) -> bool {
    (left - right).abs() < 0.5
}
/// Human-readable view of the timing diagnostics that the scoring engine
/// already records for matched hits. `None` when no matched hit has a timing
/// error (for example an empty or fully missed run), so nothing is invented.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TimingDiagnostic {
    pub(super) average_ms: f64,
    pub(super) consistency_ms: Option<f64>,
}
impl TimingDiagnostic {
    pub(super) fn average_label(self) -> String {
        // Negative error means the hit was early; positive means late.
        if self.average_ms < -0.5 {
            format!("{:.0} ms early on average", self.average_ms.abs())
        } else if self.average_ms > 0.5 {
            format!("{:.0} ms late on average", self.average_ms)
        } else {
            "on time on average".into()
        }
    }

    pub(super) fn consistency_label(self) -> Option<String> {
        self.consistency_ms
            .filter(|value| value.is_finite())
            .map(|value| format!("±{value:.0} ms spread"))
    }
}

pub(super) fn timing_diagnostic(summary: &SessionSummary) -> Option<TimingDiagnostic> {
    let average_ms = summary
        .signed_mean_error_ms
        .filter(|value| value.is_finite())?;
    Some(TimingDiagnostic {
        average_ms,
        consistency_ms: summary.timing_consistency_ms,
    })
}

pub(super) fn is_new_high_score(current: &SessionRecord, history: &[SessionRecord]) -> bool {
    let Some(score) = current.summary.score else {
        return false;
    };
    history
        .iter()
        .filter(|session| {
            session.id != current.id
                && exercise_hash_matches(&session.exercise_hash, &current.exercise_hash)
                && session.scoring_version == current.scoring_version
                && same_tempo(session.bpm, current.bpm)
        })
        .filter_map(|session| session.summary.score)
        .max_by(f64::total_cmp)
        .is_some_and(|previous_best| score > previous_best)
}

/// Best persisted achievement for one exercise at one tempo (issue 279): the
/// highest eligible recorded gold stars, whether that star level was reached by
/// a white mastery performance, and the personal-best high score. Weaker later
/// sessions never reduce it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct BestAchievement {
    pub(super) stars: u8,
    pub(super) mastery: bool,
    pub(super) score: Option<f64>,
}

/// Selects the best-ever achievement for the exercise of `current` from the
/// saved history at the same tempo. Eligibility mirrors the authoritative
/// `learning_paths::best_gold_stars` selector — only scored performances under
/// the current scoring version earn persistent stars — while identity follows
/// the same canonical rules as `learning_paths::same_exercise`, so personal
/// imports and the legacy paradiddle alias stay scoped to their own
/// exercise. Stars and scores from another tempo are not comparable and are
/// excluded from this result-view comparison; the saved history itself is
/// untouched. Mastery stays a distinct flag: a white mastery performance is
/// never flattened into a plain gold-star level, and a mastery at the best
/// star level keeps the white display even when another session reached the
/// same level without it.
pub(super) fn best_achievement(
    current: &SessionRecord,
    history: &[SessionRecord],
) -> BestAchievement {
    let mut best = BestAchievement {
        stars: 0,
        mastery: false,
        score: None,
    };
    for session in history {
        if !learning_paths::eligible_for_best(session)
            || !learning_paths::same_exercise(session, current)
            || !same_tempo(session.bpm, current.bpm)
        {
            continue;
        }
        let stars = session.stars();
        if stars > best.stars {
            best.stars = stars;
            best.mastery = session.mastery();
        } else if stars == best.stars {
            best.mastery = best.mastery || session.mastery();
        }
        if session
            .summary
            .score
            .is_some_and(|score| best.score.is_none_or(|record| score > record))
        {
            best.score = session.summary.score;
        }
    }
    best
}

pub(super) fn is_white_mastery(summary: &SessionSummary) -> bool {
    let expected_results = summary
        .results
        .iter()
        .filter(|result| result.expected_id.is_some())
        .collect::<Vec<_>>();
    is_white_mastery_from(
        summary,
        expected_results.len(),
        expected_results.iter().all(|result| {
            matches!(
                result.judgement,
                Judgement::Perfect | Judgement::Good | Judgement::OnTime
            )
        }),
    )
}

/// The mastery predicate over already-folded counts, for callers that do not
/// retain the per-hit results.
pub(super) fn is_white_mastery_from(
    summary: &SessionSummary,
    expected_results: usize,
    all_expected_clean: bool,
) -> bool {
    summary.expected > 0
        && expected_results == summary.expected
        && summary.missed == 0
        && summary.extras == 0
        && summary.wrong_instrument == 0
        && all_expected_clean
}

pub(super) fn achievement_copy(session: &SessionRecord) -> (String, String) {
    if session.mastery() {
        (
            format!("Timing complete at {} BPM", session.bpm as i64),
            "Timing only; sticking and dynamics are not verified.".into(),
        )
    } else {
        match session.stars() {
            3 => (
                format!("Timing complete at {} BPM", session.bpm as i64),
                "Strong timing; sticking and dynamics not verified.".into(),
            ),
            2 => (
                "Good timing.".into(),
                "You're on the right track. Keep it up!".into(),
            ),
            1 => (
                "Good start!".into(),
                "Keep building timing consistency.".into(),
            ),
            _ => (
                "Keep going!".into(),
                "Every focused attempt moves you forward.".into(),
            ),
        }
    }
}

/// The startup paradiddle was recorded before issue 122 under a placeholder
/// hash instead of the canonical manifest asset hash. Treat it as an alias of
/// the canonical identity so previously recorded sessions and high scores keep
/// applying to the same exercise (non-destructive compatibility).
pub(super) const LEGACY_PARADIDDLE_HASH: &str = "builtin-paradiddle-v1";
pub(super) const CANONICAL_PARADIDDLE_HASH: &str =
    "bfe7cb6da2132783fbad28a45a43aaaa392dd914c7e3d6ee11756db811bb5f49";

pub(super) fn exercise_hash_matches(left: &str, right: &str) -> bool {
    left == right
        || (left == CANONICAL_PARADIDDLE_HASH && right == LEGACY_PARADIDDLE_HASH)
        || (left == LEGACY_PARADIDDLE_HASH && right == CANONICAL_PARADIDDLE_HASH)
}

pub(super) fn progress_sessions(
    current: &SessionRecord,
    history: &[SessionRecord],
) -> Vec<(String, f64)> {
    let mut matching = history
        .iter()
        .filter(|session| {
            learning_paths::same_exercise(session, current)
                && session.summary.score.is_some()
                && (session.ended_at.as_str(), session.id.as_str())
                    <= (current.ended_at.as_str(), current.id.as_str())
        })
        .collect::<Vec<_>>();
    matching.sort_by(|left, right| {
        left.ended_at
            .cmp(&right.ended_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut scores = matching
        .into_iter()
        .filter_map(|session| {
            session
                .summary
                .score
                .map(|score| (session.id.clone(), score))
        })
        .collect::<Vec<_>>();
    if !history.iter().any(|session| session.id == current.id)
        && let Some(score) = current.summary.score
    {
        scores.push((current.id.clone(), score));
    }
    scores
}

/// Chart entries for one completed run.
///
/// Warm-ups are transient generated exercises that never enter ordinary
/// history. Their chart instead reads the separate warm-up history, so
/// repeated sessions accumulate without affecting exercise high scores.
pub(super) fn progress_entries(
    current: &SessionRecord,
    history: &[SessionRecord],
) -> Vec<(String, f64)> {
    progress_sessions(current, history)
}

pub(super) fn sorted_warm_up_sessions(
    sessions: &[WarmUpSessionRecord],
) -> Vec<&WarmUpSessionRecord> {
    let mut ordered = sessions.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        left.ended_at
            .cmp(&right.ended_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    ordered
}

pub(super) fn warm_up_progress_entries(
    current: &SessionRecord,
    sessions: &[WarmUpSessionRecord],
) -> Vec<(String, f64)> {
    let Some(score) = current.summary.score else {
        return Vec::new();
    };
    let mut entries = sorted_warm_up_sessions(sessions)
        .into_iter()
        .filter(|session| {
            (session.ended_at.as_str(), session.id.as_str())
                <= (current.ended_at.as_str(), current.id.as_str())
        })
        .map(|session| (session.id.clone(), session.score))
        .collect::<Vec<_>>();
    if !entries.iter().any(|(id, _)| id == &current.id) {
        entries.push((current.id.clone(), score));
    }
    entries
}

/// Compares a warm-up with the recorded session immediately before it. A raw
/// score change is only presented as progress when tempo and exercise mix are
/// the same; otherwise the material difference is named instead.
pub(super) fn warm_up_comparison(
    current: &WarmUpSessionRecord,
    sessions: &[WarmUpSessionRecord],
) -> String {
    let ordered = sorted_warm_up_sessions(sessions);
    let Some(index) = ordered.iter().position(|session| session.id == current.id) else {
        return String::new();
    };
    let Some(previous) = index.checked_sub(1).and_then(|index| ordered.get(index)) else {
        return "First recorded warm-up. Your next session will appear here for comparison.".into();
    };
    if same_tempo(previous.bpm, current.bpm)
        && previous.exercise_ids == current.exercise_ids
        && previous.difficulty == current.difficulty
    {
        let delta = current.score - previous.score;
        if delta.abs() < 0.5 {
            "Same score as the previous warm-up.".into()
        } else {
            format!("{delta:+.0} points from the previous warm-up.")
        }
    } else {
        let mut differences = Vec::new();
        if !same_tempo(previous.bpm, current.bpm) {
            differences.push(format!(
                "tempo {:.0} → {:.0} BPM",
                previous.bpm, current.bpm
            ));
        }
        if previous.exercise_ids != current.exercise_ids {
            differences.push("exercise mix changed".into());
        }
        if previous.difficulty != current.difficulty {
            differences.push(format!(
                "difficulty {} → {}",
                previous.difficulty, current.difficulty
            ));
        }
        format!(
            "Not directly comparable with the previous warm-up ({}).",
            differences.join(", ")
        )
    }
}

pub(super) fn progress_chart_points(scores: &[f64]) -> Vec<(f64, f64)> {
    const LEFT: f64 = 48.0;
    const RIGHT: f64 = 712.0;
    const TOP: f64 = 14.0;
    const BOTTOM: f64 = 146.0;
    scores
        .iter()
        .enumerate()
        .map(|(index, score)| {
            let x = if scores.len() <= 1 {
                (LEFT + RIGHT) / 2.0
            } else {
                LEFT + (RIGHT - LEFT) * index as f64 / (scores.len() - 1) as f64
            };
            let y = BOTTOM - (BOTTOM - TOP) * score.clamp(0.0, 100.0) / 100.0;
            (x, y)
        })
        .collect()
}
