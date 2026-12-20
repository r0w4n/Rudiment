import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue #93: the bar-progress footer above the transport controls must not
// waste vertical space, and its progress line must advance continuously with
// the musical clock instead of stepping at coarse timer-update boundaries.

const footerGeometry = (page: Page) =>
  page.evaluate(() => {
    const footer = document.querySelector('.position-row');
    const transport = document.querySelector('.transport');
    const card = document.querySelector('.score-card');
    const timeline = document.querySelector('.timeline i');
    if (!(footer instanceof HTMLElement) || !(transport instanceof HTMLElement)) return null;
    const footerBox = footer.getBoundingClientRect();
    const transportBox = transport.getBoundingClientRect();
    return {
      footerHeight: footer.getBoundingClientRect().height,
      computedHeight: getComputedStyle(footer).height,
      footerBottom: footerBox.bottom,
      transportTop: transportBox.top,
      gapToControls: transportBox.top - footerBox.bottom,
      cardTrackHeights: card ? getComputedStyle(card).gridTemplateRows : '',
      timelineTransform: timeline ? getComputedStyle(timeline).transform : '',
    };
  });

test('bar-progress footer is thin and leaves no dead band above the transport controls', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await expect(page.locator('.position-row')).toBeVisible();
  const geometry = await footerGeometry(page);
  expect(geometry).not.toBeNull();
  expect(geometry!.computedHeight).toBe('30px');
  expect(geometry!.gapToControls).toBeLessThanOrEqual(20);
  // The bar indicator itself stays legible inside the thinner footer.
  expect(geometry!.timelineTransform).not.toBe('none');
});

test('footer stays thin and unclipped on small landscape viewports', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 520 });
  await page.goto('/');
  await expect(page.locator('.position-row')).toBeVisible();
  const geometry = await footerGeometry(page);
  expect(geometry!.computedHeight).toBe('26px');
  expect(geometry!.gapToControls).toBeLessThanOrEqual(20);
});

test('footer stays thin on a narrow mobile viewport', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await expect(page.locator('.position-row')).toBeVisible();
  const geometry = await footerGeometry(page);
  expect(geometry!.computedHeight).toBe('30px');
  expect(geometry!.gapToControls).toBeLessThanOrEqual(20);
});

test('progress line advances on the transport clock between timer-boundary steps', async ({ page }) => {
  test.setTimeout(45_000);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Sample the composited progress-line transform on animation frames once
  // the count-in has handed over to the scored bar. Distinct value gaps must
  // track the ~30 Hz transport tick, not the former 10 Hz throttle (100 ms).
  const samples = await page.evaluate(
    () =>
      new Promise<{ t: number; v: number }[]>(resolve => {
        const line = document.querySelector('.timeline i');
        if (!(line instanceof HTMLElement)) {
          resolve([]);
          return;
        }
        const read = () => {
          const matrix = /matrix\(([-\d.]+)/.exec(getComputedStyle(line).transform);
          return matrix ? Number.parseFloat(matrix[1]) : -1;
        };
        const collected: { t: number; v: number }[] = [];
        let startedAt = 0;
        let started = false;
        let last = -1;
        const tick = () => {
          const value = read();
          if (!started && value > 0.001) {
            started = true;
            startedAt = performance.now();
          }
          if (started && value !== last) {
            collected.push({ t: performance.now() - startedAt, v: value });
            last = value;
          }
          if (started && performance.now() - startedAt > 2000) {
            resolve(collected);
            return;
          }
          requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
      }),
  );

  expect(samples.length).toBeGreaterThan(20);
  const gaps = samples
    .slice(1)
    .map((sample, index) => sample.t - samples[index]!.t)
    .sort((a, b) => a - b);
  // The transport publishes the progress line at ~30 Hz, so the typical
  // distinct-value interval is ~33 ms; the former 10 Hz throttle sat at
  // ~100 ms. Judge the median rather than the maximum: a starved frame under
  // CI load is a scheduling stall, not a throttle regression, and must not
  // decide this assertion. A real throttle still fails because most intervals
  // grow, not just one.
  const medianGap = gaps[Math.floor(gaps.length / 2)]!;
  expect(medianGap).toBeLessThan(45);
  // Within one bar at a constant BPM the line moves forward monotonically.
  const rising = samples.slice(1).every((sample, index) => sample.v >= samples[index]!.v);
  expect(rising).toBe(true);
});
