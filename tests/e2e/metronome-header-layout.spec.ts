import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

type Box = { left: number; right: number; top: number; bottom: number; width: number; height: number };

// Geometry of the score header: the metronome trigger, the library/stats/
// settings group and the alignment the streamlined header gives each of them.
const headerGeometry = (page: Page) =>
  page.evaluate(() => {
    const box = (element: Element): Box => {
      const rect = element.getBoundingClientRect();
      return {
        left: rect.left,
        right: rect.right,
        top: rect.top,
        bottom: rect.bottom,
        width: rect.width,
        height: rect.height,
      };
    };
    const meta = document.querySelector<HTMLElement>('.score-meta')!;
    const metronome = document.querySelector<HTMLElement>('#visual-metronome')!;
    const context = metronome.closest<HTMLElement>('.metronome-context')!;
    const controls = [
      ...document.querySelectorAll<HTMLElement>(
        '#view-toggle,#learning-paths-trigger,#midi-library-trigger,#stats-trigger,.settings-trigger',
      ),
    ].map(box);
    return {
      meta: box(meta),
      metronome: box(metronome),
      controls,
      metronomeJustify: getComputedStyle(context).justifySelf,
      horizontalOverflow:
        document.documentElement.scrollWidth > window.innerWidth || document.body.scrollWidth > window.innerWidth,
    };
  });

const srgbLuminance = (channel: number) => {
  const value = channel / 255;
  return value <= 0.04045 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
};

const wcagContrast = (foreground: [number, number, number], background: [number, number, number]) => {
  const luminance = (rgb: [number, number, number]) =>
    0.2126 * srgbLuminance(rgb[0]) + 0.7152 * srgbLuminance(rgb[1]) + 0.0722 * srgbLuminance(rgb[2]);
  const lighter = Math.max(luminance(foreground), luminance(background));
  const darker = Math.min(luminance(foreground), luminance(background));
  return (lighter + 0.05) / (darker + 0.05);
};

test('mobile portrait left-aligns the metronome with the action group on the right', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const layout = await headerGeometry(page);

  expect(layout.metronomeJustify, 'mobile metronome alignment').toBe('start');
  expect(layout.horizontalOverflow, 'mobile horizontal overflow').toBe(false);
  // The metronome starts at the header's left content edge (padding only).
  expect(layout.metronome.left - layout.meta.left, 'metronome gap to header left edge').toBeLessThanOrEqual(20);
  // Library, stats and settings stay grouped on the right, settings furthest.
  const rightmost = Math.max(...layout.controls.map((control) => control.right));
  expect(rightmost, 'settings group hugs the header right edge').toBeGreaterThan(layout.meta.right - 60);
  expect(
    layout.controls.every((control) => control.left > layout.metronome.right),
    'metronome clear of the action group',
  ).toBe(true);
  // 44px touch targets survive the realignment.
  expect(
    layout.controls.every((control) => control.height >= 40),
    'action touch target height',
  ).toBe(true);
});

test('narrow tablet keeps the left alignment while desktop stays centred', async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 900 });
  await page.goto('/');
  expect((await headerGeometry(page)).metronomeJustify, 'narrow viewport metronome alignment').toBe('start');

  await page.setViewportSize({ width: 1440, height: 900 });
  const desktop = await headerGeometry(page);
  expect(desktop.metronomeJustify, 'desktop metronome alignment').toBe('center');
  expect(desktop.horizontalOverflow, 'desktop horizontal overflow').toBe(false);
});

test('wide layouts centre the metronome on the full header regardless of the action group', async ({ page }) => {
  await page.goto('/');
  const widths = [701, 768, 900, 1024, 1280, 1440];
  for (const width of widths) {
    await page.setViewportSize({ width, height: 900 });
    const layout = await headerGeometry(page);
    const metaCentre = (layout.meta.left + layout.meta.right) / 2;
    const metronomeCentre = (layout.metronome.left + layout.metronome.right) / 2;
    expect(Math.abs(metronomeCentre - metaCentre), `${width}px metronome centre`).toBeLessThanOrEqual(1);
    expect(layout.horizontalOverflow, `${width}px horizontal overflow`).toBe(false);
    // Centring must not come at the cost of overlapping the action group.
    expect(layout.metronome.right, `${width}px metronome/action overlap`).toBeLessThanOrEqual(
      Math.min(...layout.controls.map((control) => control.left)),
    );
  }

  // A wider right-hand action group must not drag the metronome off-centre.
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => {
    document.querySelector<HTMLElement>('.score-actions')!.style.minWidth = '420px';
  });
  const widened = await headerGeometry(page);
  const metaCentre = (widened.meta.left + widened.meta.right) / 2;
  const metronomeCentre = (widened.metronome.left + widened.metronome.right) / 2;
  expect(Math.abs(metronomeCentre - metaCentre), 'metronome centre with a wider action group').toBeLessThanOrEqual(1);
  expect(widened.horizontalOverflow, 'widened action group horizontal overflow').toBe(false);
  await page.evaluate(() => {
    document.querySelector<HTMLElement>('.score-actions')!.style.minWidth = '';
  });

  // Rotating/resizing between narrow and wide keeps the left alignment on the
  // narrow layout and returns to the centred one without overflow.
  await page.setViewportSize({ width: 390, height: 844 });
  const portrait = await headerGeometry(page);
  expect(portrait.metronomeJustify, 'portrait metronome alignment').toBe('start');
  expect(portrait.horizontalOverflow, 'portrait horizontal overflow').toBe(false);
  await page.setViewportSize({ width: 844, height: 390 });
  const landscape = await headerGeometry(page);
  expect(landscape.horizontalOverflow, 'landscape horizontal overflow').toBe(false);
  expect(
    Math.abs(
      (landscape.metronome.left + landscape.metronome.right) / 2 - (landscape.meta.left + landscape.meta.right) / 2,
    ),
    'landscape metronome centre',
  ).toBeLessThanOrEqual(1);
});

// Issue 268 removed the sweep: the beat lights are the metronome's whole
// pulse display, so the dark-theme contrast requirement now applies to the
// accent dot's amber border and the light theme keeps the original faint dot
// fill.

const channels = (value: string): [number, number, number] =>
  value.match(/\d+/g)!.slice(0, 3).map(Number) as [number, number, number];

test('dark score mode keeps the accented first beat light clearly visible', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await expect(page.locator('#score-card')).toHaveClass(/notation-dark/);

  const { accent, background } = await page.evaluate(() => ({
    accent: getComputedStyle(
      document.querySelector<HTMLElement>('#visual-metronome .visual-metronome-beat-group:first-child .visual-metronome-beat')!,
      '::before',
    ).borderTopColor,
    background: getComputedStyle(document.querySelector<HTMLElement>('#score-card')!).backgroundColor,
  }));
  const contrast = wcagContrast(channels(accent), channels(background));
  expect(contrast, `dark accent ${accent} on ${background}`).toBeGreaterThanOrEqual(3);
});

test('light score mode keeps the original faint beat dot fill', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Dark notation').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#score-card')).not.toHaveClass(/notation-dark/);

  const fill = await page.evaluate(
    () =>
      getComputedStyle(document.querySelector<HTMLElement>('#visual-metronome .visual-metronome-beat-group:nth-child(2) .visual-metronome-beat')!, '::before')
        .backgroundColor,
  );
  expect(fill).toBe('rgba(152, 163, 157, 0.333)');
});

test('the metronome popover stays on-screen when the trigger is left-aligned', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await expect(popover).toBeVisible();
  const fits = await popover.evaluate((element) => {
    const box = element.getBoundingClientRect();
    return box.left >= 0 && box.right <= window.innerWidth && box.top >= 0 && box.bottom <= window.innerHeight;
  });
  expect(fits, 'metronome popover clipped by the viewport').toBe(true);
});

// Issue 295: all settings surfaces share the approved raised dark overlay.
// The metronome leads with its tempo section; the bar popover uses the same
// surface. The light-surface tokens must not return on these panels.
const RAISED_SURFACE = 'rgb(27, 37, 33)'; // --surface-raised: #1b2521

test('settings popovers use the raised theme-aware surface with tempo first', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await expect(popover).toBeVisible();
  const metronome = await popover.evaluate((element) => {
    const rect = (target: Element) => {
      const box = target.getBoundingClientRect();
      return { left: box.left, right: box.right, top: box.top, bottom: box.bottom };
    };
    const pick = (selector: string) => rect(element.querySelector(selector)!);
    return {
      surface: getComputedStyle(element).backgroundColor,
      head: pick('.bar-selection-popover-head'),
      tempo: pick('.metronome-tempo'),
      toggle: pick('.metronome-enabled'),
      countIn: pick('.metronome-count-in'),
      subdivision: pick('.metronome-subdivision'),
      timbre: pick('.metronome-timbre'),
      volume: pick('.metronome-volume'),
      preview: pick('.inline-select button'),
    };
  });
  const closeTo = (value: number, expected: number) => Math.abs(value - expected) <= 1;
  const spansPanel = (row: { left: number; right: number }, label: string) => {
    expect(closeTo(row.left, metronome.head.left), `${label} starts at the panel's left edge`).toBe(true);
    expect(closeTo(row.right, metronome.head.right), `${label} spans to the panel's right edge`).toBe(true);
  };
  expect(metronome.surface, 'metronome popover surface').toBe(RAISED_SURFACE);
  // Approved layout (issue 295, guide §4.7.1): the title/close header row is
  // the top of the panel, the tempo section leads the controls, then a
  // full-width click toggle, a two-column count-in/subdivision row and
  // full-width timbre and volume rows.
  expect(metronome.head.top, 'header renders above the tempo section').toBeLessThan(metronome.tempo.top);
  expect(metronome.tempo.top, 'tempo section renders before the click toggle').toBeLessThan(metronome.toggle.top);
  spansPanel(metronome.toggle, 'click toggle');
  spansPanel(metronome.timbre, 'click timbre');
  spansPanel(metronome.volume, 'metronome volume');
  expect(metronome.countIn.top, 'count-in and subdivision share a row')
    .toBeLessThan(metronome.timbre.top);
  expect(closeTo(metronome.countIn.top, metronome.subdivision.top), 'count-in and subdivision share a row').toBe(true);
  expect(metronome.countIn.right, 'count-in sits left of subdivision without overlap')
    .toBeLessThanOrEqual(metronome.subdivision.left);
  expect(closeTo(metronome.subdivision.right, metronome.head.right), 'subdivision ends at the panel edge').toBe(true);
  expect(metronome.toggle.bottom, 'toggle row precedes the count-in row').toBeLessThanOrEqual(metronome.countIn.top);
  expect(metronome.timbre.top, 'timbre row follows the count-in row').toBeGreaterThanOrEqual(metronome.subdivision.bottom);
  expect(metronome.volume.top, 'volume row follows the timbre row').toBeGreaterThanOrEqual(metronome.timbre.bottom);
  // The reserved band keeps the bottom-right Preview clear of the volume row.
  expect(metronome.volume.bottom, 'Preview band clears the full-width volume row')
    .toBeLessThanOrEqual(metronome.preview.top);

  await popover.getByRole('button', { name: 'Close metronome settings' }).click();
  await page.locator('#bar-selection-trigger').click();
  const bars = page.locator('#bar-selection-popover');
  await expect(bars).toBeVisible();
  expect(
    await bars.evaluate((element) => getComputedStyle(element).backgroundColor),
    'bar-selection popover surface',
  ).toBe(RAISED_SURFACE);
});

// Owner revision (11 December 2026): the metronome popover heading keeps only
// the title and close action — no min–max range text — and the Preview action
// is anchored at the popover's bottom-right instead of the header row.
test('metronome popover drops the tempo range text and anchors Preview bottom-right', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await expect(popover).toBeVisible();

  const layout = await popover.evaluate((element) => {
    const box = (target: Element) => {
      const rect = target.getBoundingClientRect();
      return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
    };
    const preview = element.querySelector<HTMLElement>('.inline-select button')!;
    const timbreSelect = element.querySelector<HTMLElement>('.metronome-timbre select')!;
    return {
      popover: box(element),
      preview: box(preview),
      timbreSelect: box(timbreSelect),
      rangeCount: element.querySelectorAll('.metronome-tempo-range').length,
      tempoLabel: element.querySelector<HTMLElement>('.metronome-tempo-label')?.textContent,
      previewLabel: preview.textContent,
    };
  });

  expect(layout.rangeCount, 'tempo range text removed from the tempo heading').toBe(0);
  expect(layout.tempoLabel, 'tempo heading label').toBe('Tempo');
  expect(layout.previewLabel, 'preview action kept').toBe('Preview');
  // Preview sits below the timbre row, in the panel's bottom-right corner,
  // aligned with the 13px panel padding (+1px border).
  expect(layout.preview.top, 'preview below the timbre row').toBeGreaterThan(layout.timbreSelect.bottom);
  expect(layout.popover.right - layout.preview.right, 'preview hugs the right padding edge').toBeGreaterThanOrEqual(12);
  expect(layout.popover.right - layout.preview.right, 'preview hugs the right padding edge').toBeLessThanOrEqual(18);
  expect(layout.popover.bottom - layout.preview.bottom, 'preview hugs the bottom padding edge').toBeGreaterThanOrEqual(12);
  expect(layout.popover.bottom - layout.preview.bottom, 'preview hugs the bottom padding edge').toBeLessThanOrEqual(18);
  // It must stay inside the panel.
  expect(layout.preview.bottom, 'preview inside the panel').toBeLessThan(layout.popover.bottom);
});

// PR #296 revision feedback: in short landscape viewports the full-width
// metronome rows grew the compact popover past the space below the trigger,
// so the viewport clamp translated it over the trigger and the popover then
// intercepted the trigger's own clicks (double-click no longer toggled).
// The popover must stay clear of its trigger and inside the viewport there.
test('compact metronome popover fits short landscape viewports without covering its trigger', async ({ page }) => {
  await page.setViewportSize({ width: 844, height: 390 });
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await expect(popover).toBeVisible();
  await expect(popover).toHaveClass(/metronome-compact/);
  const geometry = await popover.evaluate((element) => {
    const trigger = document.getElementById('visual-metronome')!;
    const box = element.getBoundingClientRect();
    const target = trigger.getBoundingClientRect();
    // The trigger's own centre must still hit the trigger, not the popover.
    const hit = document.elementFromPoint(target.left + target.width / 2, target.top + target.height / 2);
    return {
      fits: box.top >= 0 && box.left >= 0 && box.right <= window.innerWidth && box.bottom <= window.innerHeight,
      scrolls: element.scrollHeight - element.clientHeight,
      triggerHit: hit?.closest('#visual-metronome') != null,
      clearOfTrigger: box.top >= target.bottom,
    };
  });
  expect(geometry.fits, 'popover inside the landscape viewport').toBe(true);
  expect(geometry.scrolls, 'popover does not scroll internally').toBe(0);
  expect(geometry.clearOfTrigger, 'popover opens below the trigger').toBe(true);
  expect(geometry.triggerHit, 'trigger stays clickable while the popover is open').toBe(true);
  // The double-click toggle behaviour that regressed: the second trigger
  // click must close the popover instead of being swallowed by it.
  await page.locator('#visual-metronome').click();
  await expect(popover).toBeHidden();
});

test('compact metronome popover keeps the click mix and beat pattern reachable', async ({ page }) => {
  await page.setViewportSize({ width: 844, height: 390 });
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await expect(popover).toHaveClass(/metronome-compact/);
  const mixSummary = popover.locator('.metronome-mix > summary');
  const patternSummary = popover.locator('.metronome-pattern > summary');
  await expect(mixSummary).toBeVisible();
  await expect(patternSummary).toBeVisible();
  await patternSummary.click();
  await popover.getByRole('button', { name: 'Backbeat', exact: true }).click();
  await expect(popover.getByRole('button', { name: /2\s*Accent/ })).toBeVisible();
  const bounds = await popover.evaluate((element) => {
    const box = element.getBoundingClientRect();
    return {
      fits: box.top >= 0 && box.bottom <= window.innerHeight,
      scrolls: element.scrollHeight > element.clientHeight,
    };
  });
  expect(bounds.fits, 'expanded pattern stays inside the viewport').toBe(true);
  expect(bounds.scrolls, 'expanded pattern scrolls inside the popover').toBe(true);
  await mixSummary.click();
  await expect(popover.locator('.metronome-mix-grid')).toBeVisible();
});

// PR #296 revision feedback: media queries cannot observe CSS zoom, so at
// 200% zoom the full-size popover overflowed the effectively halved viewport.
// positionMetronomePopover mirrors the compact layout when the zoom-adjusted
// visible height is compact-sized; the geometry itself is asserted by the
// 200%-zoom test in rudiment.spec.ts, here the class switch is verified.
test('metronome popover applies the compact layout under 200% zoom', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto('/');
  await page.evaluate(() => { document.documentElement.style.zoom = '200%'; });
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await expect(popover).toBeVisible();
  await expect(popover).toHaveClass(/metronome-compact/);
  const fits = await popover.evaluate((element) => {
    const box = element.getBoundingClientRect();
    return box.top >= 0 && box.left >= 0 && box.right <= window.innerWidth && box.bottom <= window.innerHeight;
  });
  expect(fits, 'zoomed popover inside the visible viewport').toBe(true);
  await page.evaluate(() => { document.documentElement.style.zoom = ''; });
  await expect(popover).not.toHaveClass(/metronome-compact/);
});

