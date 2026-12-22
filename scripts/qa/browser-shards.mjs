// Measured-duration shard plan for the Chrome browser correctness suite.
//
// Playwright's own `--shard` cuts the suite into contiguous slices by test
// count, which ignores that a few specs cost several times the median. This
// module partitions the registered browser specs across a fixed number of
// shards with a deterministic longest-processing-time-first pass, so the
// slowest file is never stacked with the next slowest ones.
//
// The weights are measured seconds of Chrome test time on the hosted
// two-worker CI runner (Quality assurance run 51164673242, 2026-12-22, both
// shards of the first sharded run). They
// only influence balance, never correctness: an unlisted spec receives the
// median weight, and every registered spec is assigned exactly once
// regardless of its weight. Refresh the table when re-balancing:
//   node scripts/qa/browser-shards.mjs --weights quality-results/browser-report.json
import { readFileSync } from 'node:fs';
import { browserSuites } from './suites.mjs';

// The number of Chrome shards. The workflow matrix and the aggregate are
// pinned to this value by tests/unit/browser-sharding.test.mjs.
export const chromeShardCount = 3;

const chromeProject = 'desktop-chrome';
const webkitProject = 'desktop-webkit';

export const browserProjects = { chrome: chromeProject, webkit: webkitProject };

const measuredChromeSeconds = {
  'tests/e2e/adaptive-bar-practice-entry.spec.ts': 71.7,
  'tests/e2e/adaptive-coach-preview.spec.ts': 11.4,
  'tests/e2e/adaptive-continuity.spec.ts': 65.5,
  'tests/e2e/adaptive-count-in.spec.ts': 73.2,
  'tests/e2e/adaptive-handoff-dense.spec.ts': 226.4,
  'tests/e2e/adaptive-learning-session.spec.ts': 32.3,
  'tests/e2e/adaptive-legend.spec.ts': 6.1,
  'tests/e2e/adaptive-remediation-feedback-reset.spec.ts': 22.2,
  'tests/e2e/adaptive-remediation-focus.spec.ts': 41.5,
  'tests/e2e/adaptive-reset.spec.ts': 38.6,
  'tests/e2e/adaptive-restart-scroll.spec.ts': 59.3,
  'tests/e2e/adaptive-session-modes.spec.ts': 27.1,
  'tests/e2e/adaptive-wrong-instrument.spec.ts': 36.2,
  'tests/e2e/bar-progress-footer.spec.ts': 10.5,
  'tests/e2e/calibration-ordinal.spec.ts': 41.8,
  'tests/e2e/coach-timing-cue.spec.ts': 27.9,
  'tests/e2e/diagnosis-repetition.spec.ts': 25.3,
  'tests/e2e/exercise-reset.spec.ts': 12.2,
  'tests/e2e/feedback-audio.spec.ts': 21.6,
  'tests/e2e/highway-disable-diagnostics.spec.ts': 12.4,
  'tests/e2e/keyboard-kit.spec.ts': 5.7,
  'tests/e2e/kit-mapping.spec.ts': 12.8,
  'tests/e2e/learning-path-announcement.spec.ts': 111.6,
  'tests/e2e/learning-paths.spec.ts': 42.4,
  'tests/e2e/library-search-favourites.spec.ts': 21.2,
  'tests/e2e/loops-repetition.spec.ts': 54.8,
  'tests/e2e/metronome-default-tempo.spec.ts': 11.2,
  'tests/e2e/metronome-header-layout.spec.ts': 18.3,
  'tests/e2e/metronome-tempo-display.spec.ts': 18.4,
  'tests/e2e/metronome-visuals.spec.ts': 48.7,
  'tests/e2e/midi-devices.spec.ts': 23.4,
  'tests/e2e/midi-diagnostics-gating.spec.ts': 6.9,
  'tests/e2e/midi-library-import.spec.ts': 35.5,
  'tests/e2e/midi-startup.spec.ts': 18.2,
  'tests/e2e/modal-dismissal.spec.ts': 7.8,
  'tests/e2e/notation-playhead.spec.ts': 28.1,
  'tests/e2e/notation-spacing.spec.ts': 5.3,
  'tests/e2e/performance-correctness.spec.ts': 34.3,
  'tests/e2e/player-profiles.spec.ts': 54.8,
  'tests/e2e/playhead-diagnostics.spec.ts': 28.8,
  'tests/e2e/playhead-projection.spec.ts': 7.8,
  'tests/e2e/playhead-system-bounds.spec.ts': 3.3,
  'tests/e2e/practice-workspace.spec.ts': 17.9,
  'tests/e2e/precision-projection.spec.ts': 6.4,
  'tests/e2e/presentation.spec.ts': 77.6,
  'tests/e2e/responsive-landscape.spec.ts': 4.3,
  'tests/e2e/responsive-layout.spec.ts': 46.6,
  'tests/e2e/result-best-stars.spec.ts': 6.6,
  'tests/e2e/results-input.spec.ts': 65.6,
  'tests/e2e/scoring-persistence.spec.ts': 19.0,
  'tests/e2e/selection-library.spec.ts': 51.1,
  'tests/e2e/server.spec.ts': 0.0,
  'tests/e2e/session-history.spec.ts': 25.2,
  'tests/e2e/settings-persistence.spec.ts': 14.8,
  'tests/e2e/stats-recent-layout.spec.ts': 6.2,
  'tests/e2e/sticking-system-clearance.spec.ts': 8.0,
  'tests/e2e/transport-controls.spec.ts': 15.6,
  'tests/e2e/transport-metronome.spec.ts': 63.0,
  'tests/e2e/visibility-recovery.spec.ts': 8.9,
  'tests/e2e/wake-lock.spec.ts': 9.7,
  'tests/e2e/warm-up.spec.ts': 50.1,
};

const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
};

export function specWeights(suites = browserSuites, measured = measuredChromeSeconds) {
  const known = suites.filter((spec) => Number.isFinite(measured[spec])).map((spec) => measured[spec]);
  const fallback = known.length ? median(known) : 1;
  const weights = {};
  for (const spec of suites) weights[spec] = Number.isFinite(measured[spec]) ? measured[spec] : fallback;
  return weights;
}

// Longest-processing-time-first: visit specs from heaviest to lightest and
// give each to the least loaded shard so far, breaking ties by shard index.
// Equal weights are ordered by spec path, so the assignment is a pure
// function of the suite set and the weights, independent of input order.
export function chromeShardPlan(suites = browserSuites, weights = specWeights(suites)) {
  const loads = Array.from({ length: chromeShardCount }, () => 0);
  const shards = Array.from({ length: chromeShardCount }, () => []);
  const ordered = suites
    .map((spec) => ({ spec, weight: weights[spec] }))
    .sort((a, b) => b.weight - a.weight || a.spec.localeCompare(b.spec));
  for (const { spec, weight } of ordered) {
    let target = 0;
    for (let shard = 1; shard < chromeShardCount; shard += 1) {
      if (loads[shard] < loads[target]) target = shard;
    }
    shards[target].push(spec);
    loads[target] += weight;
  }
  // Manifest order inside each shard keeps Playwright's file listing stable.
  for (const specs of shards) {
    const rank = new Map(suites.map((spec, index) => [spec, index]));
    specs.sort((a, b) => rank.get(a) - rank.get(b));
  }
  return shards.map((specs, index) => ({ shard: index + 1, specs, weight: loads[index] }));
}

// Shard indexes are 1-based, matching `--chrome-shard=<n>`.
export function chromeShardSpecs(shard, suites = browserSuites, weights = specWeights(suites)) {
  if (!Number.isInteger(shard) || shard < 1 || shard > chromeShardCount) {
    throw new Error(`Unknown Chrome shard ${JSON.stringify(shard)}; this checkout has ${chromeShardCount}.`);
  }
  return chromeShardPlan(suites, weights)[shard - 1].specs;
}

// A Playwright report nests one suite level per file and one more per
// `test.describe`, so the traversal must recurse (the checkout uses describe
// blocks in session-history and selection-library): a shallow walk would
// systematically under-weight exactly the files that grow describe blocks.
export function weightsFromReports(reports) {
  const seconds = {};
  const visit = (suite) => {
    for (const spec of suite.specs ?? []) {
      for (const testCase of spec.tests ?? []) {
        if (testCase.projectName !== chromeProject) continue;
        const duration = testCase.results.reduce((sum, result) => sum + (result.duration ?? 0), 0);
        seconds[suite.file] = (seconds[suite.file] ?? 0) + duration / 1000;
      }
    }
    for (const child of suite.suites ?? []) visit(child);
  };
  for (const report of reports) for (const suite of report.suites ?? []) visit(suite);
  return Object.fromEntries(Object.entries(seconds).map(([file, value]) => [`tests/e2e/${file}`, +value.toFixed(1)]));
}

if (process.argv[1] === import.meta.filename) {
  const flag = process.argv.indexOf('--weights');
  if (flag !== -1) {
    const reports = process.argv.slice(flag + 1).map((file) => JSON.parse(readFileSync(file, 'utf8')));
    console.log(JSON.stringify(weightsFromReports(reports), null, 2));
  } else {
    const plan = chromeShardPlan();
    for (const { shard, specs, weight } of plan) {
      console.log(`shard ${shard}/${chromeShardCount}: ${specs.length} specs, ~${weight.toFixed(0)} s of test time`);
      for (const spec of specs) console.log(`  ${spec}`);
    }
  }
}
