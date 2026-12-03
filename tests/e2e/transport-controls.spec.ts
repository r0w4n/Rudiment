import type { Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { test, expect } from './fixtures';

// Issue 138: the transport carries exactly three controls - an icon-only
// Restart, the Adaptive training toggle and one contextual primary action
// (Start/Pause/Resume). The separate Stop button is gone: leaving adaptive
// training is the toggle itself, and playback cleanup keeps living in the
// existing Reset/pause lifecycle rather than a second halt control.

const startButton = (page: Page) => page.locator('.start-button');
const restartButton = (page: Page) => page.locator('.restart-button');
const adaptiveToggle = (page: Page) => page.getByRole('button', { name: 'Adaptive training' });

const idleDiagnostics = (page: Page) =>
  page.evaluate(() => {
    const diagnostics = (window as any).rudiment.audioDiagnostics();
    return { activeRun: diagnostics.activeRun, scheduledVoices: diagnostics.scheduledVoices };
  });

const sessionActive = (page: Page) =>
  page.locator('#loop-control-trigger').evaluate((element) => (element as HTMLButtonElement).disabled);

const toggleStyle = (page: Page) =>
  adaptiveToggle(page).evaluate((element) => {
    const style = getComputedStyle(element);
    return {
      background: style.backgroundImage,
      colour: style.color,
      border: style.borderColor,
    };
  });

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('the transport shows exactly three controls and Restart is icon-only', async ({ page }) => {
  await page.goto('/');
  await expect(restartButton(page)).toBeVisible();
  await expect(restartButton(page)).toHaveAccessibleName('Restart practice');
  // Icon-only: the accessible name comes from the label, not visible text.
  await expect(restartButton(page)).not.toContainText('Restart');
  await expect(restartButton(page).locator('svg.lucide')).toHaveCount(1);
  await expect(adaptiveToggle(page)).toBeVisible();
  await expect(adaptiveToggle(page)).toHaveAttribute('aria-pressed', 'false');
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  // No separate Stop control and no duplicate playback actions.
  await expect(page.getByRole('button', { name: /Stop/ })).toHaveCount(0);
  await expect(page.locator('.stop-button')).toHaveCount(0);
});

test('the three controls stay on one row without clipping at narrow mobile portrait widths', async ({ page }) => {
  await page.goto('/');
  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'tablet-landscape', width: 915, height: 412 },
    { name: 'tablet-portrait', width: 768, height: 1024 },
    { name: 'mobile-portrait', width: 390, height: 844 },
    { name: 'small-mobile-portrait', width: 320, height: 568 },
  ];
  for (const size of viewports) {
    await page.setViewportSize({ width: size.width, height: size.height });
    const layout = await page.locator('.transport').evaluate((element) => {
      const transport = element.getBoundingClientRect();
      const buttons = [...element.querySelectorAll('button')].map((button) => {
        const bounds = button.getBoundingClientRect();
        return {
          top: bounds.top,
          right: bounds.right,
          width: bounds.width,
          height: bounds.height,
          clipped: button.scrollWidth > button.clientWidth + 1,
          label: button.getAttribute('aria-label') ?? button.textContent ?? 'unknown',
        };
      });
      return {
        transportBottom: transport.bottom,
        transportRight: transport.right,
        buttons,
        scrollWidth: document.documentElement.scrollWidth,
      };
    });
    expect(layout.transportBottom, `${size.name}: transport fully on screen`).toBeLessThanOrEqual(size.height);
    expect(layout.transportRight, `${size.name}: no transport overflow`).toBeLessThanOrEqual(size.width + 1);
    expect(layout.scrollWidth, `${size.name}: document does not overflow`).toBeLessThanOrEqual(size.width + 1);
    expect(layout.buttons, `${size.name}: exactly three controls`).toHaveLength(3);
    for (const button of layout.buttons) {
      expect(button.clipped, `${size.name}: ${button.label} content not clipped`).toBe(false);
      expect(button.height, `${size.name}: ${button.label} touch height`).toBeGreaterThanOrEqual(40);
      expect(button.right, `${size.name}: ${button.label} visible`).toBeLessThanOrEqual(size.width + 1);
    }
    const [restart, adaptive, start] = layout.buttons;
    expect(start.width, `${size.name}: primary action stays prominent`).toBeGreaterThan(adaptive.width);
    expect(Math.abs(restart.top - start.top), `${size.name}: controls share one row`).toBeLessThan(4);
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: 'artifacts/transport-mobile-portrait.png', fullPage: true });
});

// Issue 144 (revised after preview review): the reported artifact is not
// .adaptive-status alone. Both auxiliary transport children - the adaptive
// status line and the timing-key legend - are button-shaped bordered pills,
// and as grid children of the fixed-height transport they auto-placed into an
// implicit second row that rendered as a clipped, unreachable outline
// extending below the viewport directly beneath the icon-only Restart
// control. This reproduced on tablet and desktop in the idle state (timing
// key) and during adaptive sessions (status line), at every non-compact
// size. The fix moves both elements into their own rows below the transport
// inside .practice-controls, so nothing can wrap into an invisible second
// row at any viewport or state and the transport still sits directly beneath
// the notation.
test('no control or legend renders clipped beneath Restart at any viewport', async ({ page }) => {
  await page.goto('/');
  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'tablet-portrait', width: 768, height: 1024 },
    { name: 'mobile-portrait', width: 390, height: 844 },
    { name: 'compact-landscape', width: 915, height: 412 },
  ];
  for (const size of viewports) {
    await page.setViewportSize({ width: size.width, height: size.height });
    const layout = await page.evaluate(() => ({
      viewport: { width: innerWidth, height: innerHeight },
      parts: [...document.querySelectorAll('.practice-controls > *')].map((element) => {
        const bounds = element.getBoundingClientRect();
        return {
          name: element.className,
          top: bounds.top,
          bottom: bounds.bottom,
          display: getComputedStyle(element).display,
        };
      }),
      transportRows: getComputedStyle(document.querySelector('.transport')!).gridTemplateRows.trim().split(/\s+/)
        .length,
    }));
    for (const part of layout.parts) {
      expect(part.bottom, `${size.name}: ${part.name} stays fully on screen`).toBeLessThanOrEqual(
        layout.viewport.height + 1,
      );
      expect(part.top, `${size.name}: ${part.name} starts on screen`).toBeGreaterThanOrEqual(-1);
    }
    expect(layout.transportRows, `${size.name}: transport keeps a single grid row`).toBe(1);
    // The idle legend must be genuinely visible where the layout shows it.
    const key = layout.parts.find((part) => part.name.includes('timing-key'));
    if (size.width > 700 && size.height > 600) {
      expect(key && key.display !== 'none', `${size.name}: timing key legend rendered`).toBe(true);
    }
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.screenshot({ path: 'artifacts/controls-desktop-idle.png' });
});

test('adaptive session feedback stays visible and unclipped during practice', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  await adaptiveToggle(page).click();
  await startButton(page).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  const viewports = [
    { name: 'mobile-portrait', width: 390, height: 844 },
    { name: 'tablet-portrait', width: 768, height: 1024 },
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'compact-landscape', width: 915, height: 412 },
  ];
  for (const size of viewports) {
    await page.setViewportSize({ width: size.width, height: size.height });
    const state = await page.evaluate(() => {
      const status = document.querySelector('.adaptive-status');
      const bounds = status?.getBoundingClientRect();
      return {
        viewportHeight: innerHeight,
        statusDisplay: status ? getComputedStyle(status).display : 'absent',
        statusTop: bounds?.top ?? -1,
        statusBottom: bounds?.bottom ?? -1,
        transportRows: getComputedStyle(document.querySelector('.transport')!).gridTemplateRows.trim().split(/\s+/)
          .length,
        parts: [...document.querySelectorAll('.practice-controls > *')].map(
          (element) => element.getBoundingClientRect().bottom,
        ),
      };
    });
    // The adaptive phase feedback is preserved in a visible location at every
    // size instead of being hidden or clipped.
    expect(state.statusDisplay, `${size.name}: adaptive status rendered`).not.toBe('none');
    expect(state.statusTop, `${size.name}: adaptive status starts on screen`).toBeGreaterThanOrEqual(-1);
    expect(state.statusBottom, `${size.name}: adaptive status fully on screen`).toBeLessThanOrEqual(
      state.viewportHeight + 1,
    );
    expect(state.transportRows, `${size.name}: no second transport row beneath Restart`).toBe(1);
    for (const [index, bottom] of state.parts.entries()) {
      expect(bottom, `${size.name}: controls row ${index} fully on screen`).toBeLessThanOrEqual(
        state.viewportHeight + 1,
      );
    }
    await expect(restartButton(page)).toBeVisible();
    await expect(adaptiveToggle(page)).toBeVisible();
    await expect(startButton(page)).toBeVisible();
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.screenshot({ path: 'artifacts/controls-desktop-adaptive.png' });
});

test('the Adaptive toggle changes only the training mode, not playback', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  await expect(adaptiveToggle(page)).toHaveAttribute('aria-pressed', 'false');
  const inactiveStyle = await toggleStyle(page);
  await adaptiveToggle(page).click();
  await expect(adaptiveToggle(page)).toHaveAttribute('aria-pressed', 'true');
  // The on/off states are clearly distinguishable, not just an ARIA attribute.
  const activeStyle = await toggleStyle(page);
  expect(activeStyle).not.toEqual(inactiveStyle);
  // No implicit start: playback stays idle and no audio is scheduled.
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect.poll(() => idleDiagnostics(page)).toStrictEqual({ activeRun: false, scheduledVoices: 0 });
  await adaptiveToggle(page).click();
  await expect(adaptiveToggle(page)).toHaveAttribute('aria-pressed', 'false');
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect.poll(() => idleDiagnostics(page)).toStrictEqual({ activeRun: false, scheduledVoices: 0 });
});

test('switching Adaptive off mid-session continues as normal practice without a reset', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const bpmLabel = page.locator('.visual-metronome-label');
  await adaptiveToggle(page).click();
  await startButton(page).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  const bpmDuringSession = await bpmLabel.textContent();
  // Leave adaptive training while the session is still running.
  await adaptiveToggle(page).click();
  await expect(adaptiveToggle(page)).toHaveAttribute('aria-pressed', 'false');
  await expect.poll(() => sessionActive(page)).toBe(false);
  // Playback keeps running at the same tempo - no jump, reset or halt.
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(bpmLabel).toHaveText(bpmDuringSession!);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // Restart after the switch runs a standard practice session again.
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  expect(await sessionActive(page)).toBe(false);
});

test('toggle and restart keep their accessible names consistent with their content', async ({ page }) => {
  await page.goto('/');
  await expect(adaptiveToggle(page)).toBeVisible();
  // Regression guard for the axe label-content-name-mismatch rule: the
  // adaptive toggle names itself "Adaptive training" while showing "Adaptive",
  // and the icon-only restart has no visible text to contradict its label.
  const results = await new AxeBuilder({ page }).withRules(['label-content-name-mismatch']).analyze();
  expect(
    results.violations.map((violation) => ({
      id: violation.id,
      nodes: violation.nodes.map((node) => node.target.join(' ')),
    })),
  ).toEqual([]);
});
