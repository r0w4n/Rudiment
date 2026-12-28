import type { Page } from '@playwright/test';
import { fixedExerciseTest as test, expect, selectDisplayMode } from './fixtures';

async function setNotationTheme(page: Page, theme: 'dark' | 'light') {
  await page.getByRole('button', { name: 'Open settings' }).click();
  const dark = page.locator('#settings-dialog').getByLabel('Dark notation');
  if (theme === 'dark') {
    await dark.check();
  } else {
    await dark.uncheck();
  }
  await expect(dark).toBeChecked({ checked: theme === 'dark' });
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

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
];

// Diagnostic extras beyond the policy's explanation codes: the error fallback
// and the remaining recovery classes, all rendered from real typed guidance.
const previewExtras = ['Fallback', 'NoRequiredNotes', 'NoAttributableMatches', 'TooFewMatchedNotes'];
const allPreviewCodes = [...previews.map((preview) => preview.code), ...previewExtras];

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
  const expectedCodes = allPreviewCodes;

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
  const expectedCodes = allPreviewCodes;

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

// Coach C04: the error fallback keeps the facts, the single next action and
// the actual conditions visible instead of leaving the player without a step.
test('Coach fallback preview reports what happened, the action and the actual conditions', async ({
  page,
}) => {
  await page.goto('/?coach-preview=Fallback');
  await expect(page.locator('.adaptive-status')).toHaveText(
    'Holding the current practice conditions at this boundary. · 60 BPM',
  );
  await expect(page.locator('.coach-guidance')).toHaveText(
    'No hits received for 4 required notes. Check the kit, then retry.',
  );
  const success = page.locator('.coach-guidance-success');
  await expect(success).toContainText(
    'Recovery: check the kit input. The next attempt stays on the full selection at 60 BPM with the click.',
  );
  await expect(success).toContainText('No progress is recorded until this is resolved.');
});

// Each missing prerequisite gets its own recovery action, rendered from the
// same typed guidance as a live attempt. The first three classes stop progress;
// a short but real match keeps the ordinary measure and only asks for a check.
test('Coach recovery previews offer a distinct action for each missing prerequisite', async ({
  page,
}) => {
  const cases = [
    {
      code: 'NoRequiredNotes',
      action: 'Choose a bar with notes, or edit the selection.',
      stopsProgress: true,
    },
    {
      code: 'NoAttributableMatches',
      action: 'Check the detected instrument and mapping, then retry.',
      stopsProgress: true,
    },
    {
      code: 'TooFewMatchedNotes',
      action: 'Check the note count for this bar, then retry.',
      stopsProgress: false,
    },
  ];
  for (const { code, action, stopsProgress } of cases) {
    await page.goto(`/?coach-preview=${code}`);
    await expect(page.locator('.coach-guidance'), code).toContainText(action);
    const success = page.locator('.coach-guidance-success');
    if (stopsProgress) {
      await expect(success, code).toContainText(
        'No progress is recorded until this is resolved.',
      );
    } else {
      await expect(success, code).not.toContainText('No progress');
    }
  }
});

// The guidance lines are instructional text in the transport, so they must
// stay legible and inside the viewport in every supported presentation:
// compact phone portrait (where they take their own row), phone landscape and
// desktop, in both notation themes, under reduced motion and in both score
// views. Both a recovery and the error fallback are exercised.
test('Coach guidance stays visible and unclipped across sizes, themes, motion and views', async ({
  page,
}) => {
  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'phone-portrait', width: 390, height: 844 },
    { name: 'phone-landscape', width: 844, height: 390 },
  ];

  for (const preview of ['InputMissing', 'Fallback'] as const) {
    await page.goto(`/?coach-preview=${preview}`);
    for (const theme of ['dark', 'light'] as const) {
      await page.setViewportSize({ width: 1440, height: 900 });
      await setNotationTheme(page, theme);
      for (const mode of ['Notation', 'Highway'] as const) {
        await selectDisplayMode(page, mode);
        for (const motion of ['no-preference', 'reduce'] as const) {
          await page.emulateMedia({ reducedMotion: motion });
          for (const size of viewports) {
            await page.setViewportSize({ width: size.width, height: size.height });
            const context = `${preview} ${theme} ${mode} ${motion} ${size.name}`;
            const lines = {
              guidance: page.locator('.coach-guidance'),
              success: page.locator('.coach-guidance-success'),
            };
            for (const [name, line] of Object.entries(lines)) {
              await expect(line, `${context}: ${name} visible`).toBeVisible();
              const layout = await line.evaluate((element) => {
                const bounds = element.getBoundingClientRect();
                return {
                  left: bounds.left,
                  right: bounds.right,
                  top: bounds.top,
                  bottom: bounds.bottom,
                  clippedX: element.scrollWidth > element.clientWidth + 1,
                  clippedY: element.scrollHeight > element.clientHeight + 1,
                  horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
                };
              });
              expect(layout.left, `${context}: ${name} starts on screen`).toBeGreaterThanOrEqual(-1);
              expect(layout.right, `${context}: ${name} ends on screen`).toBeLessThanOrEqual(
                size.width + 1,
              );
              expect(layout.top, `${context}: ${name} starts in the viewport`).toBeGreaterThanOrEqual(
                -1,
              );
              // Long guidance may extend the page vertically; it must never be
              // clipped or force horizontal scrolling.
              expect(layout.clippedX, `${context}: ${name} not horizontally clipped`).toBe(false);
              expect(layout.clippedY, `${context}: ${name} not vertically clipped`).toBe(false);
              expect(layout.horizontalOverflow, `${context}: no horizontal overflow`).toBe(false);
            }
          }
        }
      }
    }
  }
  await page.emulateMedia({ reducedMotion: null });
});
