import type { Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { openApp, test, expect, setCountIn } from './fixtures';

// Issue 848: the transport carries exactly two controls - an icon-only
// Restart and one contextual primary action (Start/Pause/Resume). Coach is a
// quiet observer, not a session mode, and the separate Stop button is gone.

const startButton = (page: Page) => page.locator('.start-button');
const restartButton = (page: Page) => page.locator('.restart-button');

const idleDiagnostics = (page: Page) =>
  page.evaluate(() => {
    const diagnostics = (window as any).rudiment.audioDiagnostics();
    return { activeRun: diagnostics.activeRun, scheduledVoices: diagnostics.scheduledVoices };
  });

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('the transport shows two controls and Reset stays icon-only with an accessible label', async ({ page }) => {
  await openApp(page);
  await expect(restartButton(page)).toBeVisible();
  await expect(restartButton(page)).toHaveAccessibleName('Reset toggles auto-reset. Auto-reset is off');
  // Icon-only: the accessible name comes from the label, not visible text.
  await expect(restartButton(page)).not.toContainText('Restart');
  await expect(restartButton(page).locator('svg.lucide')).toHaveCount(1);
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveCount(0);
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  // No separate Stop control and no duplicate playback actions.
  await expect(page.getByRole('button', { name: /Stop/ })).toHaveCount(0);
  await expect(page.locator('.stop-button')).toHaveCount(0);
});

test('the two controls stay on one row without clipping at narrow mobile portrait widths', async ({ page }) => {
  await openApp(page);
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
          left: bounds.left,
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
    expect(layout.buttons, `${size.name}: exactly two controls`).toHaveLength(2);
    for (const button of layout.buttons) {
      expect(button.clipped, `${size.name}: ${button.label} content not clipped`).toBe(false);
      expect(button.height, `${size.name}: ${button.label} touch height`).toBeGreaterThanOrEqual(40);
      expect(button.right, `${size.name}: ${button.label} visible`).toBeLessThanOrEqual(size.width + 1);
    }
    const [restart, start] = layout.buttons;
    expect(start.width, `${size.name}: primary action stays prominent`).toBeGreaterThan(restart.width);
    expect(Math.abs(restart.top - start.top), `${size.name}: controls share one row`).toBeLessThan(4);
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: 'artifacts/transport-mobile-portrait.png', fullPage: true });
});

test('transport and restart keep their accessible names consistent with their content', async ({ page }) => {
  await openApp(page);
  // Regression guard for the axe label-content-name-mismatch rule: the
  // icon-only restart has no visible text to contradict its accessible label.
  const results = await new AxeBuilder({ page }).withRules(['label-content-name-mismatch']).analyze();
  expect(
    results.violations.map((violation) => ({
      id: violation.id,
      nodes: violation.nodes.map((node) => node.target.join(' ')),
    })),
  ).toEqual([]);
});

// Issue 212: clicking a practice control leaves focus on it, so a following
// Space must run the practice shortcut (Start when idle) instead of the
// native activation that would re-activate the clicked control.
test('Space after clicking a practice control starts practice without re-activating it', async ({ page }) => {
  await openApp(page);
  const toggle = restartButton(page);
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Space');
  // Practice starts: the primary action becomes Pause...
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  // ...the pointer-focused toggle was not activated a second time: its
  // auto-reset-armed class remains while practice is running...
  await expect(toggle).toHaveClass(/auto-reset-armed/);
  // ...and handling the shortcut never scrolls the page.
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
});

// Blocking overlays and browser-modified shortcuts must never reach the
// global practice shortcuts: Space behind onboarding cannot start hidden
// playback, and Ctrl/Meta/Alt combinations stay native to the browser.
test('global shortcuts stay inert behind onboarding and with browser modifiers', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('rudiment-onboarding-skipped', 'false'));
  await openApp(page);
  await expect(page.locator('#onboarding')).toBeVisible();
  await page.keyboard.press('Space');
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);

  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await page.keyboard.press('Control+Space');
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
});

// Issue 212: deliberate keyboard navigation keeps native button activation.
test('Space on a keyboard-focused control activates it natively without starting practice', async ({ page }) => {
  await openApp(page);
  const toggle = restartButton(page);
  await toggle.focus();
  await page.keyboard.press('Space');
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  // The practice shortcut did not fire: playback stays idle.
  await expect(startButton(page)).toContainText(/Start (practice|performance)/);
  await expect.poll(() => idleDiagnostics(page)).toStrictEqual({ activeRun: false, scheduledVoices: 0 });
});
