import type { Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { test, expect } from './fixtures';

// Issue 125: the transport gains a dedicated Stop button. Stop is a general
// transport control - not an adaptive-training exit: it halts any active
// playback (running, paused, count-in) and any adaptive session, clears the
// transient playback and training state and returns to the idle,
// non-adaptive state. Loaded exercises, preferences and historical results
// survive, and Adaptive Training must be started explicitly again.

const startButton = (page: Page) => page.locator('.start-button');
const stopButton = (page: Page) => page.getByRole('button', { name: /^Stop/ });

const idleDiagnostics = (page: Page) =>
  page.evaluate(() => {
    const diagnostics = (window as any).rudiment.audioDiagnostics();
    return { activeRun: diagnostics.activeRun, scheduledVoices: diagnostics.scheduledVoices };
  });

const sessionActive = (page: Page) =>
  page.locator('#loop-control-trigger').evaluate((element) => (element as HTMLButtonElement).disabled);

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('Stop is inline with the transport controls on desktop and tablet layouts', async ({ page }) => {
  await page.goto('/');
  await expect(stopButton(page)).toBeVisible();
  await expect(stopButton(page)).toContainText('Stop');
  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'tablet-landscape', width: 915, height: 412 },
    { name: 'tablet-portrait', width: 768, height: 1024 },
  ];
  for (const size of viewports) {
    await page.setViewportSize({ width: size.width, height: size.height });
    const layout = await page.locator('.transport').evaluate((element) => {
      const transport = element.getBoundingClientRect();
      const stop = element.querySelector('.stop-button')!.getBoundingClientRect();
      const start = element.querySelector('.start-button')!.getBoundingClientRect();
      return {
        transportBottom: transport.bottom,
        transportRight: transport.right,
        stopRight: stop.right,
        stopWidth: stop.width,
        stopHeight: stop.height,
        sameRow: Math.abs(stop.top - start.top) < 4,
        scrollWidth: document.documentElement.scrollWidth,
      };
    });
    expect(layout.transportBottom, `${size.name}: transport fully on screen`).toBeLessThanOrEqual(size.height);
    expect(layout.transportRight, `${size.name}: no transport overflow`).toBeLessThanOrEqual(size.width + 1);
    expect(layout.stopRight, `${size.name}: stop visible`).toBeLessThanOrEqual(size.width + 1);
    expect(layout.stopWidth, `${size.name}: stop has width`).toBeGreaterThan(30);
    expect(layout.stopHeight, `${size.name}: stop has height`).toBeGreaterThan(30);
    expect(layout.sameRow, `${size.name}: stop shares the transport row`).toBe(true);
    expect(layout.scrollWidth, `${size.name}: document does not overflow`).toBeLessThanOrEqual(size.width + 1);
  }
});

test('Stop halts standard playback, returns to idle and the next Play runs again', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  await startButton(page).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await stopButton(page).click();
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect.poll(() => idleDiagnostics(page)).toStrictEqual({ activeRun: false, scheduledVoices: 0 });
  expect(await sessionActive(page)).toBe(false);
  // Play after Stop starts ordinary non-adaptive playback again.
  await startButton(page).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  expect(await sessionActive(page)).toBe(false);
});

test('Stop works from paused playback while Pause and Restart keep their semantics', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  await startButton(page).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await stopButton(page).click();
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect.poll(() => idleDiagnostics(page)).toStrictEqual({ activeRun: false, scheduledVoices: 0 });
  // Pause/Resume and Restart still behave as before the stop.
  await startButton(page).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('Stop ends an adaptive session; the next Play is standard and adaptive restarts explicitly', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const bpmLabel = page.locator('.visual-metronome-label');
  await page.getByRole('button', { name: 'Start adaptive training' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await stopButton(page).click();
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect.poll(() => sessionActive(page)).toBe(false);
  // The adaptive tempo/progression state is rolled back to the pre-session value.
  await expect(bpmLabel).toHaveText('60 BPM');
  // Subsequent Play does not resume adaptive training.
  await startButton(page).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  expect(await sessionActive(page)).toBe(false);
  await page.getByRole('button', { name: /Pause/ }).click();
  // Adaptive Training must be started explicitly again.
  await page.getByRole('button', { name: 'Start adaptive training' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
});

test('Stop during the metronome count-in returns to idle without leaving audio scheduled', async ({ page }) => {
  await page.goto('/');
  // Default count-in of one bar: stop while the count-in is still running.
  await startButton(page).click();
  await stopButton(page).click();
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect.poll(() => idleDiagnostics(page)).toStrictEqual({ activeRun: false, scheduledVoices: 0 });
});

test('Stop keeps its visible text inside its accessible name', async ({ page }) => {
  await page.goto('/');
  await expect(stopButton(page)).toBeVisible();
  // Regression for the axe label-content-name-mismatch failure: adjacent
  // label/subtitle text nodes concatenate in the visible text, so a space
  // node is required for the visible words to be part of the accessible name.
  const results = await new AxeBuilder({ page }).withRules(['label-content-name-mismatch']).analyze();
  expect(
    results.violations.map((violation) => ({
      id: violation.id,
      nodes: violation.nodes.map((node) => node.target.join(' ')),
    })),
  ).toEqual([]);
});
