//! Input setup identity for active and draining Coach scoring ledgers.

/// Input/setup identity associated with the scoring ledger currently in flight.
/// A resumed transport keeps the same ledger, so its contamination must also
/// survive resume; only a genuinely fresh attempt may clear it.
#[derive(Clone, Copy, Default)]
pub(super) struct InputSetupEvidence {
    revision: u64,
    contaminated: bool,
}

impl InputSetupEvidence {
    pub(super) fn launch(mut self, revision: u64, resuming: bool) -> Self {
        if !resuming {
            self.revision = revision;
            self.contaminated = false;
        }
        self
    }

    pub(super) fn mark_changed(mut self) -> Self {
        self.contaminated = true;
        self
    }
    #[cfg(test)]
    pub(super) fn revision(self) -> Option<u64> {
        (!self.contaminated).then_some(self.revision)
    }
}

/// A setup change can affect both the running successor and an outgoing scorer
/// still settling on its frames. Neither ledger may be treated as a clean pass.
pub(super) fn invalidate_input_setup_ledgers(
    active: &mut InputSetupEvidence,
    draining: Option<&mut InputSetupEvidence>,
) {
    *active = active.mark_changed();
    if let Some(draining) = draining {
        *draining = draining.mark_changed();
    }
}

pub(super) fn input_setup_change_invalidates_attempt(phase: &str) -> bool {
    matches!(phase, "starting" | "count_in" | "running" | "paused")
}

#[cfg(test)]
mod input_setup_evidence_tests {
    use super::{
        InputSetupEvidence, input_setup_change_invalidates_attempt, invalidate_input_setup_ledgers,
    };
    use rudiment_core::learning::{MetronomeSupport, PracticeConditions};

    #[test]
    fn mixed_setup_evidence_survives_pause_and_resume_until_a_fresh_attempt() {
        let mut evidence = InputSetupEvidence::default().launch(10, false);
        assert_eq!(evidence.revision(), Some(10));

        evidence = evidence.mark_changed();
        assert_eq!(evidence.revision(), None);

        // Resume uses the existing scorer/ledger. A new live setup cannot
        // relabel its accumulated observations as a clean pass.
        evidence = evidence.launch(20, true);
        assert_eq!(evidence.revision(), None);
        let mut resumed_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        resumed_conditions.input_revision = evidence.revision();
        let mut clean_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        clean_conditions.input_revision = Some(20);
        assert!(!resumed_conditions.comparable_with(clean_conditions));

        // A port/mapping change made during the paused interval contaminates
        // the same retained ledger too; resume must not clear either change.
        evidence = evidence.mark_changed();
        evidence = evidence.launch(30, true);
        assert_eq!(evidence.revision(), None);
        let mut later_clean_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        later_clean_conditions.input_revision = Some(30);
        assert!(!resumed_conditions.comparable_with(later_clean_conditions));

        // Only a new scorer may establish a fresh setup identity.
        evidence = evidence.launch(30, false);
        assert_eq!(evidence.revision(), Some(30));
    }

    #[test]
    fn setup_changes_while_paused_invalidate_the_retained_attempt() {
        assert!(input_setup_change_invalidates_attempt("paused"));
        assert!(input_setup_change_invalidates_attempt("running"));
        assert!(!input_setup_change_invalidates_attempt("finished"));
    }

    #[test]
    fn setup_change_during_unsettled_handoff_invalidates_both_scoring_ledgers() {
        let mut outgoing = InputSetupEvidence::default().launch(10, false);
        // The outgoing scorer still has unsettled expected notes when its
        // successor starts. Launching the successor must not overwrite A.
        let mut successor = outgoing.launch(20, false);
        assert_eq!(outgoing.revision(), Some(10));
        assert_eq!(successor.revision(), Some(20));
        invalidate_input_setup_ledgers(&mut successor, Some(&mut outgoing));
        assert_eq!(outgoing.revision(), None);
        assert_eq!(successor.revision(), None);
        let mut drained_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        drained_conditions.input_revision = outgoing.revision();
        let mut clean_a = drained_conditions;
        clean_a.input_revision = Some(10);
        assert!(!drained_conditions.comparable_with(clean_a));
        // Switching back to A cannot restore the invalidated drain, but a
        // genuinely fresh attempt can use A for later comparisons.
        invalidate_input_setup_ledgers(&mut successor, Some(&mut outgoing));
        assert_eq!(outgoing.revision(), None);
        assert_eq!(successor.launch(10, false).revision(), Some(10));
    }
}
