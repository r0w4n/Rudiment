// Split from rudiment.spec.ts by feature area (issue 461).
import { BUILTIN_EXERCISE_COUNT, test, expect, setCountIn } from './fixtures';
import { setTempo } from './rudiment-helpers';
import type { Page } from '@playwright/test';

test('score header actions fit and preserve control order at mobile and desktop widths', async ({ page }) => {
  const widths = [320, 360, 375, 390, 430, 520, 1440];
  await page.goto('/');
  await expect(
    page.locator('.topbar #midi-library-trigger, .topbar #stats-trigger, .topbar .settings-trigger'),
  ).toHaveCount(0);

  for (const width of widths) {
    await page.setViewportSize({ width, height: 900 });
    const layout = await page.locator('.score-meta').evaluate((meta, width) => {
      const controls = [
        meta.querySelector<HTMLElement>('#view-toggle')!,
        meta.querySelector<HTMLElement>('#learning-paths-trigger')!,
        meta.querySelector<HTMLElement>('#midi-library-trigger')!,
        meta.querySelector<HTMLElement>('#stats-trigger')!,
        meta.querySelector<HTMLElement>('.settings-trigger')!,
      ].map((element) => element.getBoundingClientRect());
      const metronome = meta.querySelector<HTMLElement>('#visual-metronome')!.getBoundingClientRect();
      const bpmLabel = meta.querySelector<HTMLElement>('.visual-metronome-label')!;
      const bpmLabelBox = bpmLabel.getBoundingClientRect();
      const metaBox = meta.getBoundingClientRect();
      const overlaps = (a: DOMRect, b: DOMRect) =>
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
      return {
        horizontalOverflow: document.documentElement.scrollWidth > width || document.body.scrollWidth > width,
        controlsFit: controls.every(
          (box) =>
            box.left >= metaBox.left &&
            box.right <= metaBox.right &&
            box.top >= metaBox.top &&
            box.bottom <= metaBox.bottom,
        ),
        controlsOverlap: controls.some((box, index) => controls.slice(index + 1).some((other) => overlaps(box, other))),
        order: controls.map((box) => box.left),
        centerYs: controls.map((box) => (box.top + box.bottom) / 2),
        sizes: controls.map((box) => [box.width, box.height]),
        sourceOrder: [
          ...meta.querySelectorAll(
            '#midi-library-trigger,#learning-paths-trigger,#stats-trigger,.settings-trigger,#view-toggle',
          ),
        ].map((element) => element.getAttribute('aria-label')),
        separatedFromMetronome:
          Math.max(...controls.map((box) => box.right)) <= metronome.left ||
          metronome.right <= Math.min(...controls.map((box) => box.left)),
        bpmLabelVisible: bpmLabelBox.width > 0 && bpmLabelBox.height > 0,
        bpmLabelWithinMetronome:
          bpmLabelBox.left >= metronome.left &&
          bpmLabelBox.right <= metronome.right &&
          bpmLabelBox.top >= metronome.top &&
          bpmLabelBox.bottom <= metronome.bottom,
        bpmLabelText: bpmLabel.textContent,
      };
    }, width);

    expect(layout.horizontalOverflow, `${width}px has horizontal overflow`).toBe(false);
    expect(layout.controlsFit, `${width}px clips a score header control`).toBe(true);
    expect(layout.controlsOverlap, `${width}px overlaps score header controls`).toBe(false);
    expect(layout.separatedFromMetronome, `${width}px overlaps the metronome`).toBe(true);
    // Issue 211: the current BPM must stay visible next to the metronome at
    // every supported width, including the compact mobile header.
    expect(layout.bpmLabelVisible, `${width}px hides the BPM label`).toBe(true);
    expect(layout.bpmLabelWithinMetronome, `${width}px misplaces the BPM label`).toBe(true);
    expect(layout.bpmLabelText, `${width}px loses the BPM value`).toMatch(/^\d+ BPM$/);
    expect(layout.sourceOrder).toEqual([
      'Switch to Highway',
      'Learning Paths',
      `Exercise library · ${BUILTIN_EXERCISE_COUNT} exercises`,
      'Stats',
      'Open settings',
    ]);
    expect(layout.order, `${width}px changes score header control order`).toEqual(
      [...layout.order].sort((a, b) => a - b),
    );
    expect(
      Math.max(...layout.centerYs) - Math.min(...layout.centerYs),
      `${width}px unnecessarily wraps score header controls`,
    ).toBeLessThanOrEqual(1);
    expect(layout.sizes, `${width}px resizes score header controls`).toEqual([
      [44, 44],
      [44, 44],
      [44, 44],
      [44, 44],
      [44, 44],
    ]);
  }
});

test('the compact mobile metronome keeps the BPM label live when the tempo changes', async ({ page }) => {
  // Issue 211: the stacked mobile BPM label reads the same shared tempo
  // signal, so stepping the tempo in the metronome pop-up must update it.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const bpmLabel = page.locator('.visual-metronome-label');
  await expect(bpmLabel).toBeVisible();
  await expect(bpmLabel).toHaveText('60 BPM');
  await page.getByRole('button', { name: 'Metronome settings, 60 BPM' }).click();
  await expect(page.getByRole('button', { name: 'Increase tempo by 1 BPM' })).toBeVisible();
  await page.getByRole('button', { name: 'Increase tempo by 1 BPM' }).click();
  await expect(bpmLabel).toHaveText('61 BPM');
  await expect(page.locator('#visual-metronome')).toHaveAttribute('aria-label', 'Metronome settings, 61 BPM');
});

test('permission denial and narrow layout remain usable', async ({ page }) => {
  await page.clock.install();
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: async () => {
        throw new Error('Permission denied by user');
      },
    });
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  // A denied permission is a deliberate refusal: the app does not nag with
  // the startup setup page every session, but the setup stays available.
  await page.clock.fastForward(3_100);
  await expect(page.locator('#onboarding')).toBeHidden();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.locator('#onboarding .midi-state')).toContainText('MIDI error · Permission denied by user');
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await expect(page.locator('#onboarding')).toBeVisible();
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.getByRole('button', { name: 'Connect / rescan MIDI' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play snare hit' })).toHaveCount(0);
  await page.screenshot({ path: 'artifacts/narrow-practice.png', fullPage: true });
});

test('Pixel 8 Pro keeps practice controls on-screen in both orientations without permanent MIDI controls', async ({
  page,
}) => {
  await page.setViewportSize({ width: 448, height: 998 });
  await page.goto('/');
  await expect(page.locator('.topbar .status-pill')).toHaveCount(0);
  const portraitFits = await page.evaluate(() => ({
    pageFits: document.documentElement.scrollHeight <= innerHeight && document.body.scrollHeight <= innerHeight,
    controls: [...document.querySelectorAll('.score-card,.transport')].every((element) => {
      const box = element.getBoundingClientRect();
      return box.top >= 0 && box.bottom <= innerHeight;
    }),
    horizontalFits: document.documentElement.scrollWidth <= innerWidth && document.body.scrollWidth <= innerWidth,
  }));
  expect(portraitFits).toEqual({ pageFits: true, controls: true, horizontalFits: true });

  await page.setViewportSize({ width: 998, height: 448 });
  await expect.poll(() => page.locator('#notation svg').getAttribute('data-bars-per-line')).toBe('1');
  const layout = await page.evaluate(() => ({
    pageFits: document.documentElement.scrollHeight <= innerHeight && document.body.scrollHeight <= innerHeight,
    controls: [...document.querySelectorAll('.score-card,.transport')].every((element) => {
      const box = element.getBoundingClientRect();
      return box.top >= 0 && box.bottom <= innerHeight;
    }),
    horizontalFits: document.documentElement.scrollWidth <= innerWidth && document.body.scrollWidth <= innerWidth,
  }));
  expect(layout).toEqual({ pageFits: true, controls: true, horizontalFits: true });
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
});

test('long scores scroll inside their panel while all practice controls remain on-screen', async ({ page }) => {
  await page.setViewportSize({ width: 1536, height: 768 });
  await page.goto('/');
  await page.evaluate(() => {
    const hits = Array.from({ length: 320 }, (_, index) => ({
      beat: index,
      notation_beat: index,
      notation_duration_beats: 1,
      instrument: 'snare',
      articulation: 'center',
      note: 38,
      hand: index % 2 === 0 ? 'R' : 'L',
      accent: false,
    }));
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore({
      title: 'Long MIDI',
      meter_numerator: 4,
      meter_denominator: 4,
      hits,
    });
  });
  const layout = await page.evaluate(() => ({
    pageFits: document.documentElement.scrollHeight <= innerHeight && document.body.scrollHeight <= innerHeight,
    controls: [...document.querySelectorAll('.score-card,.transport')].every((element) => {
      const box = element.getBoundingClientRect();
      return box.top >= 0 && box.bottom <= innerHeight;
    }),
    scoreScrollsInternally:
      (document.querySelector('#notation') as HTMLElement).scrollHeight >
      (document.querySelector('#notation') as HTMLElement).clientHeight,
  }));
  expect(layout).toEqual({ pageFits: true, controls: true, scoreScrollsInternally: true });
});

// Issue 248: Reset preserves the tempo the user is practising at, whether it
// was set manually or reached through adaptive training. Selecting a
// different exercise still applies that exercise's own BPM.
async function disableCountInForRestartTempo(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('Restart after leaving Coach keeps the chosen tempo (issue 248)', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountInForRestartTempo(page);

  await setTempo(page, '90');

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveAttribute('aria-pressed', 'false');
  await expect(page.locator('.visual-metronome-label')).toHaveText('90 BPM');

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.visual-metronome-label')).toHaveText('90 BPM');
});

test('Restart with Adaptive Mode already off keeps the tempo set before it (issue 248)', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountInForRestartTempo(page);

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  // Each round sets a fresh tempo before Restart so the preserved value must
  // be the tempo the user practised at, not merely a stale label.
  for (const tempo of ['90', '75']) {
    await setTempo(page, tempo);
    await page.getByRole('button', { name: /Restart/ }).click();
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
    await expect(page.locator('.visual-metronome-label')).toHaveText(`${tempo} BPM`);
    await page.waitForTimeout(450);
  }
});
