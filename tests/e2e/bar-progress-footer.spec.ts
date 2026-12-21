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
  // the count-in has handed over to the scored bar, pairing each distinct
  // value with the authoritative transport beat read in the same frame. The
  // assertion is tempo-relative (updates per beat), not wall-clock: a starved
  // frame slows the transport read and the update count together, while a
  // 10 Hz throttle still produces far fewer distinct values per beat.
  const samples = await page.evaluate(
    () =>
      new Promise<{ beat: number; v: number }[]>(resolve => {
        const line = document.querySelector('.timeline i');
        if (!(line instanceof HTMLElement)) {
          resolve([]);
          return;
        }
        const read = () => {
          const matrix = /matrix\(([-\d.]+)/.exec(getComputedStyle(line).transform);
          return matrix ? Number.parseFloat(matrix[1]) : -1;
        };
        const collected: { beat: number; v: number }[] = [];
        let startedAt = 0;
        let started = false;
        let last = -1;
        const tick = () => {
          const value = read();
          const beat = (window as any).rudiment?.currentAudioBeat?.();
          if (!started && value > 0.001 && Number.isFinite(beat)) {
            started = true;
            startedAt = performance.now();
          }
          if (started && Number.isFinite(beat) && value !== last) {
            collected.push({ beat, v: value });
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

  expect(samples.length).toBeGreaterThan(5);
  const first = samples[0]!;
  const last = samples.at(-1)!;
  const beats = last.beat - first.beat;
  expect(beats, 'the transport advances while sampling').toBeGreaterThan(0.5);
  const bpm = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm);
  // A 10 Hz throttle yields 10 * 60 / bpm distinct values per beat. Require
  // 1.5x that, so the removed throttle still fails while a loaded 20 Hz frame
  // cadence passes. The former 30 Hz tick sits at 3x.
  const updatesPerBeat = (samples.length - 1) / beats;
  expect(updatesPerBeat).toBeGreaterThan((1.5 * 10 * 60) / bpm);
  // Within one bar at a constant BPM the line moves forward monotonically.
  const rising = samples.slice(1).every((sample, index) => sample.v >= samples[index]!.v);
  expect(rising).toBe(true);
});
