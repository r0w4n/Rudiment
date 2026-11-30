import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

type Box = { top: number; bottom: number; left: number; right: number; width: number; height: number };

type Layout = {
  viewport: { width: number; height: number };
  scrollHeight: number;
  card: Box | null;
  meta: Box | null;
  notation: Box | null;
  transport: Box | null;
  badge: Box | null;
  badgeTopEdgeHittable: boolean | null;
  badgeCount: string | null;
};

// Geometry of the practice workspace plus badge hit-testing at the badge's own
// top edge: `elementFromPoint` must resolve into the badge there, which fails
// whenever any ancestor clips or covers it (the reported landscape defect).
const layout = (page: Page): Promise<Layout> =>
  page.evaluate(() => {
    const box = (selector: string): Box | null => {
      const element = document.querySelector(selector);
      if (!element) return null;
      const rect = element.getBoundingClientRect();
      return {
        top: rect.top,
        bottom: rect.bottom,
        left: rect.left,
        right: rect.right,
        width: rect.width,
        height: rect.height,
      };
    };
    const badge = document.querySelector('.library-count');
    const badgeBox = badge?.getBoundingClientRect() ?? null;
    const badgeTopEdgeHittable =
      badge && badgeBox
        ? (() => {
            const hit = document.elementFromPoint(badgeBox.left + badgeBox.width / 2, badgeBox.top + 1);
            return hit !== null && (hit === badge || badge.contains(hit) || hit.contains(badge));
          })()
        : null;
    return {
      viewport: { width: window.innerWidth, height: window.innerHeight },
      scrollHeight: document.documentElement.scrollHeight,
      card: box('#score-card'),
      meta: box('.score-meta'),
      notation: box('#notation'),
      transport: box('.transport'),
      badge: badgeBox,
      badgeTopEdgeHittable,
      badgeCount: badge?.textContent ?? null,
    };
  });

// The welcome hint lives in app settings (IndexedDB), so dismiss it through the
// UI and undo the focus-loss scroll the browser performs when it disappears.
const dismissWelcomeHint = async (page: Page) => {
  const dismiss = page.getByRole('button', { name: 'Got it, dismiss welcome hint' });
  await dismiss.click();
  await page.evaluate(() => document.documentElement.scrollTo(0, 0));
  await expect(page.locator('.welcome')).toHaveClass(/hidden/);
};

const PHONE_LANDSCAPE = [
  { name: '844x390', width: 844, height: 390 },
  { name: '915x412', width: 915, height: 412 },
];
const PHONE_PORTRAIT = { name: '390x844', width: 390, height: 844 };
const TABLET = { name: '768x1024', width: 768, height: 1024 };
const DESKTOP = { name: '1440x900', width: 1440, height: 900 };

test('score header sits near the top of short phone landscape viewports', async ({ page }) => {
  await page.goto('/');
  await page.locator('#score-card').waitFor();
  await dismissWelcomeHint(page);

  for (const size of PHONE_LANDSCAPE) {
    await test.step(size.name, async () => {
      await page.setViewportSize({ width: size.width, height: size.height });
      const state = await layout(page);
      // Only the small workspace inset may remain between the viewport top and
      // the score header: no reserved welcome row when the hint is dismissed.
      expect(state.card!.top, 'score header hugs the usable viewport top').toBeLessThanOrEqual(16);
      // The recovered height flows into the notation area, which fills the
      // flexible middle row instead of a fixed slice.
      expect(state.notation!.height, 'notation keeps the recovered vertical space').toBeGreaterThan(220);
      // Controls stay usable without page overflow or overlap.
      expect(state.transport!.top, 'transport starts below the score card').toBeGreaterThanOrEqual(
        state.card!.bottom - 1,
      );
      expect(state.transport!.bottom, 'transport fully on screen').toBeLessThanOrEqual(state.viewport.height);
      expect(state.scrollHeight, 'no vertical page overflow').toBeLessThanOrEqual(state.viewport.height);
    });
  }
});

test('library count badge stays fully visible across viewports', async ({ page }) => {
  await page.goto('/');
  await page.locator('#score-card').waitFor();
  await dismissWelcomeHint(page);

  for (const size of [...PHONE_LANDSCAPE, PHONE_PORTRAIT, TABLET, DESKTOP]) {
    await test.step(size.name, async () => {
      await page.setViewportSize({ width: size.width, height: size.height });
      const state = await layout(page);
      expect(state.badge, 'library count badge rendered').not.toBeNull();
      expect(state.badgeCount, 'badge shows the exercise count').not.toBe('');
      expect(state.badgeTopEdgeHittable, `badge top edge is hit-testable at ${size.name}`).toBe(true);
      expect(state.badge!.top, `badge top edge on screen at ${size.name}`).toBeGreaterThanOrEqual(0);
      expect(state.badge!.top, `badge top edge not above the score card at ${size.name}`).toBeGreaterThanOrEqual(
        state.card!.top - 1,
      );
      expect(state.badge!.right, `badge inside the card horizontally at ${size.name}`).toBeLessThanOrEqual(
        state.card!.right + 1,
      );
    });
  }
});

test('rotating between landscape and portrait keeps the workspace free of overlap', async ({ page }) => {
  await page.goto('/');
  await page.locator('#score-card').waitFor();
  await dismissWelcomeHint(page);

  await page.setViewportSize({ width: 844, height: 390 });
  await page.setViewportSize(PHONE_PORTRAIT);
  let state = await layout(page);
  expect(state.card!.top, 'portrait header near the top').toBeLessThanOrEqual(20);
  expect(state.scrollHeight, 'portrait has no vertical page overflow').toBeLessThanOrEqual(state.viewport.height);
  expect(state.transport!.bottom, 'portrait transport fully on screen').toBeLessThanOrEqual(state.viewport.height);

  await page.setViewportSize({ width: 844, height: 390 });
  state = await layout(page);
  expect(state.card!.top, 'landscape header near the top after rotation').toBeLessThanOrEqual(16);
  expect(state.transport!.bottom, 'landscape transport fully on screen').toBeLessThanOrEqual(state.viewport.height);
  expect(state.badgeTopEdgeHittable, 'badge still unclipped after rotation').toBe(true);
});

test('visible welcome hint keeps a compact landscape header without overlap', async ({ page }) => {
  await page.setViewportSize({ width: 844, height: 390 });
  await page.goto('/');
  await page.locator('#score-card').waitFor();
  const state = await layout(page);
  const welcomeTop = await page.locator('.welcome').evaluate((element) => element.getBoundingClientRect().bottom);
  expect(state.card!.top - welcomeTop, 'no dead space between hint and header').toBeLessThanOrEqual(10);
  expect(state.transport!.bottom, 'transport fully on screen').toBeLessThanOrEqual(state.viewport.height);
  expect(state.scrollHeight, 'no vertical page overflow').toBeLessThanOrEqual(state.viewport.height);
});
