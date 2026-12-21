import { test, expect } from './fixtures';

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
    reason:
      'Familiarisation: 3 attempt(s) before progression is assessed; feedback stays normal. · 60 BPM',
  },
  {
    code: 'EvidenceInsufficient',
    reason:
      'Not enough comparable settled evidence yet: repeating without changing difficulty. · 60 BPM',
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
    reason:
      'Difficult attempts: reducing tempo to 55 BPM after exhausting support and precision options.',
  },
  {
    code: 'PrecisionAdjusted',
    reason: 'Consistent success: consolidating; at most one difficulty dimension changes. · 60 BPM',
  },
  {
    code: 'PolicyHold',
    reason:
      'Difficult attempts: holding at stable conditions instead of repeating a tempo reduction. · 60 BPM',
  },
  {
    code: 'Complete',
    reason:
      'Competence demonstrated under the current conditions at the supported maximum. · 60 BPM',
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

test('Coach preview renders the exact policy reason for every explanation code', async ({
  page,
}) => {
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
    await expect(page.locator('.adaptive-splash-heading')).toHaveText(reason);
    await expect(page.locator('.adaptive-splash-detail')).toBeEmpty();

    expect(reason.length).toBeGreaterThan(0);
    for (const name of phaseNames) {
      expect(reason).not.toContain(name);
    }
  }
});
