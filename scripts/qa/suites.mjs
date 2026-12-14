// Single source of truth for the test files the shared QA entry points run.
// `tests/unit/test-coverage-policy.test.mjs` reconciles this manifest with the
// files collected from `tests/e2e/` and `tests/unit/`, so a newly added suite
// cannot silently miss CI.

// Browser correctness suites executed by `qa:browser`.
export const browserSuites = [
  'tests/e2e/server.spec.ts',
  'tests/e2e/midi-startup.spec.ts',
  'tests/e2e/warm-up.spec.ts',
  'tests/e2e/rudiment.spec.ts',
  'tests/e2e/transport-controls.spec.ts',
  'tests/e2e/performance-correctness.spec.ts',
  'tests/e2e/notation-spacing.spec.ts',
  'tests/e2e/metronome-visuals.spec.ts',
  'tests/e2e/metronome-tempo-display.spec.ts',
  'tests/e2e/metronome-default-tempo.spec.ts',
  'tests/e2e/adaptive-continuity.spec.ts',
  'tests/e2e/learning-paths.spec.ts',
  // Issue 158: real-app handoff coverage must run in the executed browser
  // suite - dense on-time scoring across the boundary, deferred
  // scope/tempo adoption and the configured count-in successor.
  'tests/e2e/adaptive-handoff-dense.spec.ts',
  'tests/e2e/adaptive-count-in.spec.ts',
  // Issue #278: real-app regression coverage for adaptive bar remediation
  // - stale tail feedback reset on same-bar repeats, complete per-attempt
  // MIDI hit ownership across repeated boundaries, and coherent
  // highlight/footer/playhead/scoring advancement.
  'tests/e2e/adaptive-remediation-feedback-reset.spec.ts',
  // Issue #311: restored adaptive remediation focus coverage from the
  // temporary #305 exclusion - weak-bar emphasis after a failed whole-piece
  // attempt.
  'tests/e2e/adaptive-remediation-focus.spec.ts',
  'tests/e2e/presentation.spec.ts',
  'tests/e2e/wake-lock.spec.ts',
  // Issue 228 audit (F1): regression suites that previously ran only through a
  // local full `test:e2e`. They were measured on a clean, freshly built base
  // and added so kit mapping, adaptive session modes/transitions, library
  // search/favourites, responsive landscape, playhead/precision projection,
  // backgrounding recovery and the remaining adaptive suites have PR
  // protection.
  'tests/e2e/adaptive-bar-practice-entry.spec.ts',
  'tests/e2e/adaptive-legend.spec.ts',
  'tests/e2e/adaptive-reset.spec.ts',
  'tests/e2e/adaptive-restart-scroll.spec.ts',
  'tests/e2e/adaptive-session-modes.spec.ts',
  'tests/e2e/adaptive-wrong-instrument.spec.ts',
  'tests/e2e/bar-progress-footer.spec.ts',
  'tests/e2e/highway-disable-diagnostics.spec.ts',
  'tests/e2e/kit-mapping.spec.ts',
  'tests/e2e/library-search-favourites.spec.ts',
  'tests/e2e/metronome-header-layout.spec.ts',
  'tests/e2e/midi-diagnostics-gating.spec.ts',
  'tests/e2e/playhead-projection.spec.ts',
  'tests/e2e/playhead-system-bounds.spec.ts',
  'tests/e2e/precision-projection.spec.ts',
  'tests/e2e/responsive-landscape.spec.ts',
  // Issue 306: malformed saved settings, rejected/aborted writes, reload and
  // reset scope all run against the production IndexedDB paths.
  'tests/e2e/settings-persistence.spec.ts',
  'tests/e2e/stats-recent-layout.spec.ts',
  'tests/e2e/visibility-recovery.spec.ts',
  // Issue 305 reconciliation: these suites were collected by `test:e2e` but
  // missing from every CI gate. Five pass on a fresh build once the
  // learning-path announcement expectations were aligned with the current
  // result-summary labels (issue 279); their measured runtime is recorded in
  // docs/pr-check-test-audit.md.
  'tests/e2e/calibration-ordinal.spec.ts',
  'tests/e2e/keyboard-kit.spec.ts',
  'tests/e2e/learning-path-announcement.spec.ts',
  'tests/e2e/result-best-stars.spec.ts',
  'tests/e2e/sticking-system-clearance.spec.ts',
  // Issue 264: installable manifest and offline relaunch of the cached shell,
  // exercise library and samples.
  'tests/e2e/pwa.spec.ts',
];

// Suites run by their own QA check rather than `qa:browser`.
export const accessibilitySuites = ['tests/e2e/accessibility.spec.ts'];

// Underscore-prefixed specs are diagnostic reproductions, excluded from
// default collection by `playwright.config.ts` (`testIgnore`).
export const diagnosticSpecPattern = /\/_[^/]*\.spec\.ts$/;

// Temporary exclusions must name the owning issue and the observed failure.
// Remove an entry only when its owning issue restores the regression coverage.
export const temporaryBrowserExclusions = {};

// JavaScript unit test files executed by `qa:unit`.
export const jsUnitTests = [
  'tests/unit/highway-controller.test.mjs',
  'tests/unit/build-provenance.test.mjs',
  'tests/unit/frame-metrics.test.mjs',
  'tests/unit/service-worker.test.mjs',
  'tests/unit/tom2-derived-samples.test.mjs',
  'tests/unit/performance-compare.test.mjs',
  'tests/unit/session-history.test.mjs',
  'tests/unit/count-in-origin.test.mjs',
  'tests/unit/test-coverage-policy.test.mjs',
];
