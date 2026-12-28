//! The pre-start Coach plan.
//!
//! Coach is a session mode, so the player should know what the upcoming
//! session will do before they commit to it. The plan is a pure projection of
//! the current selection, tempo and first objective: it owns no session state,
//! never starts playback and disappears with Coach itself.

use crate::coach_status::{displayed_bar_list, splash_bpm};

/// What the next Coach session will play, shown inline while Coach is on and
/// no session owns the run.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CoachPlan {
    /// Displayed 1-based bar selection, e.g. "Bars 2, 5" or "Bars 1–8".
    pub(super) bars: String,
    /// Whole-number tempo formatting shared with the Coach announcements.
    pub(super) bpm: String,
    /// The first listening objective, shown before a Coach session starts.
    pub(super) objective: &'static str,
}

impl CoachPlan {
    /// Build the plan from the sequence the transport would actually play.
    /// `bars` is already resolved (an empty user selection means every bar),
    /// so the plan can never disagree with the displayed run.
    pub(super) fn for_selection(bars: &[usize], total_bars: usize, bpm: f64) -> Self {
        let mut sorted = bars.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let all_bars = total_bars > 0
            && sorted.len() == total_bars
            && sorted.first() == Some(&0)
            && sorted.last() == Some(&(total_bars - 1));
        let bars = capitalize(&displayed_bar_list(&sorted));
        let objective = if all_bars {
            "Coach listens from the first hit. Play more to confirm, or focus a bar when offered."
        } else {
            "Coach listens from the first hit. Play more to confirm, or focus the selected bars when offered."
        };
        Self {
            bars,
            bpm: splash_bpm(bpm),
            objective,
        }
    }

    /// The compact headline: the exact displayed selection and current tempo.
    pub(super) fn headline(&self) -> String {
        format!("{} \u{00b7} {} BPM", self.bars, self.bpm)
    }

    /// The supporting line: Practice (not a starred performance) and the
    /// first objective.
    pub(super) fn detail(&self) -> String {
        format!("Practice, no stars. {}", self.objective)
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
