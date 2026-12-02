import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 127: repeating a bar in adaptive guided practice must not open an
// audible pause before the next downbeat. The successor attempt adopts the
// still-running transport, so consecutive downbeats stay exactly one bar
// duration apart: at a fixed 60 BPM in 4/4, exactly four seconds.
//
// The deterministic observable is the bridge's metronome click schedule log
// (exposed through audioDiagnostics): each entry records the performance time
// at which a grid click sounds, on the same output-clock basis for every
// attempt, so spacing measures the audible boundary, not main-thread jitter.
//
// With no input the drummer misses every note, so each bar attempt fails and
// the adaptive engine repeats the same bar. The shipped default slows the
// tempo only after three consecutive failures, so the first three attempts
// stay at 60 BPM and both measured gaps must be one bar duration.

interface ClickScheduleEntry {
  performanceTime: number;
  beat: number;
}

interface AudioDiagnostics {
  continuationAdoptions: number;
  metronomeClickSchedule: ClickScheduleEntry[];
}

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('repeated failing adaptive bars keep consecutive downbeats one bar duration apart', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);

  await page.getByRole('button', { name: 'Start adaptive training' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Three attempts (one initial, two repeated) take about 4 s each plus the
  // late-delivery tail; two adoptions prove the successor attempts continued
  // the running transport instead of restarting it.
  await expect
    .poll(
      () =>
        page.evaluate(
          () => (window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }).rudiment.audioDiagnostics()
            .continuationAdoptions,
        ),
      { timeout: 40_000, intervals: [500] },
    )
    .toBeGreaterThanOrEqual(2);

  const downbeats = await page.evaluate(() => {
    const diagnostics = (
      window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }
    ).rudiment.audioDiagnostics();
    return diagnostics.metronomeClickSchedule
      .filter((entry) => Number.isInteger(entry.beat) && entry.beat >= 0 && entry.beat % 4 === 0)
      .sort((a, b) => a.performanceTime - b.performanceTime)
      .map((entry) => entry.performanceTime);
  });

  // One initial downbeat plus at least two repeated ones.
  expect(downbeats.length).toBeGreaterThanOrEqual(3);
  const gaps = downbeats.slice(1).map((time, index) => time - downbeats[index]);
  for (const [index, gap] of gaps.entries()) {
    // 60 BPM in 4/4 = exactly 4000 ms between consecutive downbeats. The old
    // behaviour stopped the transport for the scoring tail and relaunched it,
    // which opened a gap of roughly 4.3 s; the tolerance below rejects that
    // while absorbing scheduler correlation noise.
    expect(
      Math.abs(gap - 4_000),
      `gap ${index + 1}: ${gap.toFixed(1)} ms between downbeats ${index + 1} and ${index + 2}`,
    ).toBeLessThanOrEqual(45);
  }
});
