#![allow(dead_code)]
//! Coach C10 (issue 589): the dated clue from the player's last eligible
//! MIDI Performance of the complete exercise, shown on Coach entry.
//!
//! This module is the single decision owner. It is pure: it selects a
//! candidate from compact history rows plus a small set of already-read
//! per-hit source verdicts, and formats the player-facing text. The browser
//! layer only supplies the inputs (current exercise identity, tempo,
//! tolerance, latency, scoring version and a "now" timestamp) and the lazily
//! reduced detail verdicts — never a formatted string.
//!
//! What "eligible" means here, and why:
//!
//! * **Trustworthy material identity.** Only a non-empty `exercise_hash` that
//!   equals the current exercise's hash matches. A title alone never
//!   identifies material, so a renamed or re-imported exercise can never
//!   surface another exercise's section as a clue, and legacy rows saved
//!   before hashes existed (empty hash) are never cited.
//! * **Comparable conditions.** Tempo, tolerance and scoring version must
//!   match the current settings as closely as the existing same-tempo
//!   comparison does, and the recorded latency offset must be within
//!   [`CLUE_LATENCY_MATCH_MS`] of the current setting — a run timed under a
//!   materially different latency correction is not comparable evidence.
//! * **A complete run, not a section.** A record is only citable when its
//!   expected hit count equals one complete pass over the whole exercise.
//!   The stored schema has no bar-selection or loop field, so this is the
//!   only available completeness signal; a selection or loop that happens to
//!   expand to the same count cannot be distinguished and is a documented
//!   limitation of the stored rows, not of this selection rule.
//! * **Actually MIDI, start to finish.** The compact row's session-level
//!   input flag can hide a live edit (the source can change per hit), so a
//!   candidate is only cited after its stored per-hit detail confirms every
//!   observed hit is MIDI. The verdicts are supplied by the browser layer,
//!   which reads at most [`CLUE_DETAIL_READ_LIMIT`] candidate details per
//!   entry and never at startup for this feature; an unread or unverifiable
//!   detail stays unverified and the fresh plan is used instead.
//! * **Recent, not best.** Only the latest eligible run (by `ended_at`, then
//!   id) is cited, and only within [`CLUE_MAX_AGE_DAYS`] days. A personal
//!   best never outranks the last comparable run, and no mastery, drift or
//!   progression claim is made from the row.
//!
//! The clue occupies a single optional slot beside the C03 plan; a
//! higher-priority Coach lesson takes that slot whenever one exists (the
//! lesson store is a later slice — see `coach_ui::coach_status_view`).

use crate::AppMode;
use crate::coach_status::splash_bpm;
use crate::records::SessionRecord;
use rudiment_core::{InputSource, ObservedHit};

/// How recent a stored Performance must be to be cited. A row older than
/// this is stale: conditions and the player change, so it is not used.
pub(super) const CLUE_MAX_AGE_DAYS: i64 = 28;
/// The recorded latency offset must be within this many milliseconds of the
/// current setting for the timing evidence to be comparable.
pub(super) const CLUE_LATENCY_MATCH_MS: f64 = 1.0;
/// At most this many candidate per-hit details are read on one Coach entry.
pub(super) const CLUE_DETAIL_READ_LIMIT: usize = 3;

/// Everything the decision needs about the current practice context. All
/// fields are deterministic inputs; "now" is supplied by the caller so the
/// selection is fully testable without a clock.
pub(super) struct CoachClueContext {
    /// Current exercise `content_hash`; empty means "no trustworthy
    /// identity", which disables the clue entirely.
    pub(super) exercise_hash: String,
    /// Expected hit count of one complete pass over the whole exercise
    /// (`expanded_sequence_scoring_hits(.., 1).len()` for the all-bars
    /// sequence).
    pub(super) expected_hits: usize,
    pub(super) bpm: f64,
    pub(super) scoring_version: String,
    pub(super) tolerance_ms: f64,
    pub(super) latency_ms: f64,
    /// Current time as a UTC RFC 3339 string, in the same shape the app
    /// writes to `ended_at`.
    pub(super) now_iso: String,
}

/// The reduced result of one lazy candidate-detail read. Only the verdict the
/// decision needs crosses this boundary — never the per-hit data itself, so
/// a bounded entry read cannot turn into per-hit storage.
///
/// `all_midi` is false whenever the detail is missing, unreadable or mixed:
/// an unverifiable row is never cited, in line with "if uncertain, use the
/// fresh plan".
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SessionDetailCheck {
    pub(super) session_id: String,
    /// The candidate's `ended_at`, captured with the verdict. A re-import
    /// that updates the same session id must re-verify before the row is
    /// cited again.
    pub(super) ended_at: String,
    pub(super) all_midi: bool,
}

impl SessionDetailCheck {
    /// Reduce one stored detail (`{ id, observed, ... }` from the
    /// `sessionDetails` store) to its verdict. `None` means there is no
    /// stored detail for the candidate.
    pub(super) fn from_detail(session_id: &str, ended_at: &str, observed: &[ObservedHit]) -> Self {
        Self {
            session_id: session_id.into(),
            ended_at: ended_at.into(),
            all_midi: !observed.is_empty()
                && observed.iter().all(|hit| hit.source == InputSource::Midi),
        }
    }

    /// Whether this verdict still applies to the given record. The session id
    /// pins the row and `ended_at` catches a same-id re-import, so a verdict
    /// can never be attached to a different row's content.
    pub(super) fn matches(&self, record: &SessionRecord) -> bool {
        self.session_id == record.id && self.ended_at == record.ended_at
    }
}

/// Whether a compact history row is citable for the current context. This is
/// the cheap, deterministic filter that runs over already-loaded rows; the
/// per-hit source verdict is checked separately because it needs a lazy
/// detail read.
pub(super) fn is_candidate(record: &SessionRecord, context: &CoachClueContext) -> bool {
    // Warm-ups and Practice runs never reach the sessions store (they are
    // persisted or dropped before this point), but the mode check keeps the
    // rule deterministic and self-contained rather than relying on that.
    record.mode == AppMode::Performance
        && record.input_mode == InputSource::Midi
        // Trustworthy identity: hash equality, never a title. An empty hash is
        // legacy data and earns no progression credit.
        && !record.exercise_hash.is_empty()
        && record.exercise_hash == context.exercise_hash
        && record.scoring_version == context.scoring_version
        && (record.bpm - context.bpm).abs() < 0.01
        && (record.tolerance_ms - context.tolerance_ms).abs() < 0.01
        && (record.latency_ms - context.latency_ms).abs() <= CLUE_LATENCY_MATCH_MS
        // Complete exercise only: the expected count of one full pass. A
        // section run (or a lower expected count from an older schema) is
        // never suggested as "the full run".
        && record.summary.expected == context.expected_hits
        && age_days(&record.ended_at, &context.now_iso).is_some_and(|age| {
            // A future stamp (device clock moved back) is not trustworthy
            // evidence either: treat it as unknown, like an unparseable one.
            (0..=CLUE_MAX_AGE_DAYS).contains(&age)
        })
}

/// The clue text for one verified record:
/// "Last MIDI performance at 70 BPM · 2 misses. Let's check the full run."
///
/// Only the miss count is reported. The row's signed mean is an offset, not
/// evidence of acceleration, and affected notes cannot be mapped safely
/// from a compact row, so the instruction names the full run instead of
/// claiming a weakness.
pub(super) fn clue_text(record: &SessionRecord) -> String {
    let misses = record.summary.missed;
    let miss_noun = if misses == 1 { "miss" } else { "misses" };
    format!(
        "Last MIDI performance at {} BPM \u{00b7} {} {}. Let's check the full run.",
        splash_bpm(record.bpm),
        misses,
        miss_noun
    )
}

/// The full decision: the latest eligible, all-MIDI-verified Performance for
/// the current context, as player-facing text — or `None`, meaning the
/// ordinary C03/C04 fresh entry is used.
///
/// `checks` are the verdicts already reduced from lazy detail reads; a
/// candidate without a matching verified verdict is skipped rather than
/// cited unverified.
pub(super) fn clue<'a>(
    history: impl IntoIterator<Item = &'a SessionRecord>,
    checks: &[SessionDetailCheck],
    context: &CoachClueContext,
) -> Option<String> {
    // Latest first: recent beats best. The history signal is sorted
    // ascending by (ended_at, id), but the selection does not depend on that
    // — it picks the maximum itself.
    history
        .into_iter()
        .filter(|record| is_candidate(record, context))
        .filter(|record| {
            checks
                .iter()
                .any(|check| check.matches(record) && check.all_midi)
        })
        .max_by(|left, right| {
            left.ended_at
                .cmp(&right.ended_at)
                .then_with(|| left.id.cmp(&right.id))
        })
        .map(clue_text)
}

/// Whole days between two UTC RFC 3339 stamps; `None` when either stamp
/// cannot be parsed (treated as unknown, so never citable).
pub(super) fn age_days(ended_at: &str, now_iso: &str) -> Option<i64> {
    let elapsed = epoch_millis(now_iso)? - epoch_millis(ended_at)?;
    // A future stamp (device clock moved back) is not trustworthy evidence.
    if elapsed < 0 {
        return None;
    }
    // Stale if older than the full 28-day window; a row 28 days and one
    // hour old is already stale, not "28 days old".
    if elapsed > CLUE_MAX_AGE_DAYS * 86_400_000 {
        return None;
    }
    Some(elapsed / 86_400_000)
}

/// Parse a UTC RFC 3339 stamp ("2026-12-25T12:34:56", optional ".mmm" and
/// trailing "Z") into milliseconds since the Unix epoch, the two shapes the
/// app itself writes (`Date::toISOString`) and the test fixtures use. Any
/// other shape is `None`: an unparseable row is not trusted.
fn epoch_millis(stamp: &str) -> Option<i64> {
    let year: i64 = stamp.get(0..4)?.parse().ok()?;
    let month: i64 = stamp.get(5..7)?.parse().ok()?;
    let day: i64 = stamp.get(8..10)?.parse().ok()?;
    let hour: i64 = stamp.get(11..13)?.parse().ok()?;
    let minute: i64 = stamp.get(14..16)?.parse().ok()?;
    let second: i64 = stamp.get(17..19)?.parse().ok()?;
    let mut millis = 0i64;
    if let Some(rest) = stamp.get(19..)
        && let Some(fraction) = rest.strip_prefix('.')
    {
        let digits: &str = &fraction[..fraction
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(fraction.len())];
        // Pad or truncate to exactly three digits so ".5", ".50" and ".500"
        // all resolve to 500 ms, and longer fractions are truncated.
        let mut padded = String::from(digits);
        if padded.len() < 3 {
            padded.push_str(&"0".repeat(3 - padded.len()));
        } else if padded.len() > 3 {
            padded.truncate(3);
        }
        millis = padded.parse().unwrap_or(0);
    }
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    // Days from a civil date (Howard Hinnant's era-free formulation), valid
    // across the whole Gregorian range a browser clock can produce.
    let years = year - i64::from(month <= 2);
    let era = if years >= 0 { years } else { years - 399 } / 400;
    let year_of_era = years - era * 400;
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000 + millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_millis_matches_known_utc_dates() {
        assert_eq!(epoch_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            epoch_millis("2026-11-11T18:00:00Z"),
            Some(1_794_420_000_000)
        );
        assert_eq!(
            epoch_millis("2026-11-11T18:00:00.500Z"),
            Some(1_794_420_000_500)
        );
        assert_eq!(epoch_millis("not a stamp"), None);
        assert_eq!(epoch_millis("2026-13-01T00:00:00Z"), None);
    }
}
