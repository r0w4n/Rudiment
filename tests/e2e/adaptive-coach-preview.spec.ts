import { test, expect, selectDisplayMode } from './fixtures';

// Diagnostic-only Coach explanation preview: `?coach-preview=<Code>` feeds a
// decision produced by the real learning policy into the ordinary status and
// splash rendering. The exact reason text is the policy's own summary (plus
// the upcoming tempo when the summary does not state one), so this covers
// every constructible ExplanationCode deterministically without driving game
// play. Adding a code changes the Rust catalogue and this expected list must
// be updated deliberately; the app's data attribute makes a silent addition
// fail.
const previews = [
  {
    code: 'Familiarising',
    reason: 'Familiarisation: 3 attempt(s) before progression is assessed; feedback stays normal. · 60 BPM',
  },
  {
    code: 'InputMissing',
    reason: 'No hits received: check the kit before retrying. · 60 BPM',
  },
  {
    code: 'EvidenceInsufficient',
    reason: 'Not enough comparable settled evidence yet: repeating without changing difficulty. · 60 BPM',
  },
  {
    code: 'SustainedSuccess',
    reason: 'Consistent success: consolidating; at most one difficulty dimension changes. · 60 BPM',
  },
  {
    code: 'MasteryUnderConditions',
    reason: 'Competence demonstrated at the supported maximum; consolidating. · 60 BPM',
  },
  {
    code: 'ConditionBoundaryHold',
    reason:
      'Practice conditions changed at this boundary: repeating at stable conditions until comparable evidence exists. · 60 BPM',
  },
  {
    code: 'SupportAdded',
    reason: '3 difficult attempts: adding metronome support before changing tempo. · 60 BPM',
  },
  {
    code: 'SupportRemoved',
    reason: '3 consistent attempts: removing metronome support at the same tempo. · 60 BPM',
  },
  {
    code: 'TempoAdvanced',
    reason:
      'Accepted evidence at 100% mean accuracy: advancing to 65 BPM; practice tolerance holds across the tempo change.',
  },
  {
    code: 'TempoReduced',
    reason: 'Difficult attempts: reducing tempo to 55 BPM after exhausting support and precision options.',
  },
  {
    code: 'PrecisionAdjusted',
    reason: 'Consistent success: consolidating; at most one difficulty dimension changes. · 60 BPM',
  },
  {
    code: 'PolicyHold',
    reason: 'Difficult attempts: holding at stable conditions instead of repeating a tempo reduction. · 60 BPM',
  },
  {
    code: 'Complete',
    reason: 'Competence demonstrated under the current conditions at the supported maximum. · 60 BPM',
  },
  {
    code: 'Fallback',
    reason: 'Holding the current practice conditions at this boundary. · 60 BPM',
  },
];

const phaseNames = [
  'Inactive',
  'Assessment',
  'Bar practice',
  'Consolidation',
  'Acceleration',
  'Deceleration',
  'Reassessment',
  'Progress check',
];

test('Coach preview renders the exact policy reason for every explanation code', async ({ page }) => {
  const expectedCodes = previews.map((preview) => preview.code);

  for (const { code, reason } of previews) {
    await page.goto(`/?coach-preview=${code}`);

    // The app publishes its full catalogue, so a newly added code fails here
    // instead of passing silently.
    await expect(page.locator('[data-coach-preview-codes]')).toHaveAttribute(
      'data-coach-preview-codes',
      expectedCodes.join(','),
    );
    await expect(page.locator('.adaptive-status')).toHaveText(reason);
    // Both guidance lines are polite status regions, so a meaningful change is
    // announced without a per-hit live region.
    await expect(page.locator('.coach-guidance')).toHaveAttribute('role', 'status');
    await expect(page.locator('.coach-guidance-success')).toHaveAttribute('role', 'status');
    await expect(page.locator('.adaptive-splash-heading')).toHaveText(reason);
    await expect(page.locator('.adaptive-splash-detail')).toBeEmpty();

    expect(reason.length).toBeGreaterThan(0);
    for (const name of phaseNames) {
      expect(reason).not.toContain(name);
    }
  }
});

// Characterisation for the Coach status extraction: one fixed explanation is
// asserted in both score display modes, including the single visible status
// line and the published preview code. Switching between Notation and Highway
// must not duplicate or change the Coach status.
test('Coach preview keeps one exact status across both score display modes', async ({ page }) => {
  const fixed = previews[0];
  const expectedCodes = previews.map((preview) => preview.code);

  await page.goto(`/?coach-preview=${fixed.code}`);
  const status = page.locator('.adaptive-status');
  const previewCodes = page.locator('[data-coach-preview-codes]');

  await expect(previewCodes).toHaveAttribute('data-coach-preview-codes', expectedCodes.join(','));
  await expect(previewCodes).toHaveText(expectedCodes.join(','));
  await expect(status).toHaveCount(1);
  await expect(status).toHaveText(fixed.reason);

  await selectDisplayMode(page, 'Notation');
  await expect(status).toHaveCount(1);
  await expect(status).toHaveText(fixed.reason);

  await selectDisplayMode(page, 'Highway');
  await expect(status).toHaveCount(1);
  await expect(status).toHaveText(fixed.reason);
});

// The rejected-decision fallback is a real render path, not just a unit test:
// the preview shows what happened, the one recovery action and the actual
// scope/tempo the next attempt would use.
test('Coach preview renders the rejected-decision fallback with scope and tempo', async ({ page }) => {
  await page.goto('/?coach-preview=Fallback');
  await expect(page.locator('.adaptive-status')).toHaveText(
    'Holding the current practice conditions at this boundary. · 60 BPM',
  );
  await expect(page.locator('.coach-guidance')).toHaveText(
    'No hits received for 4 required notes. Check the kit, then retry.',
  );
  await expect(page.locator('.coach-guidance-success')).toContainText(
    'Next attempt: the full selection at 60 BPM with the click.',
  );
  await expect(page.locator('.coach-guidance-success')).toContainText(
    'No progress is recorded until this is resolved.',
  );
  await expect(page.locator('.adaptive-splash-heading')).toHaveText(
    'Holding the current practice conditions at this boundary. · 60 BPM',
  );
});
