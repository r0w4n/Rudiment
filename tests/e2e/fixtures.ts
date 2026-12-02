import { expect as baseExpect, test as baseTest, type Page } from '@playwright/test';

// Since issue #100 the Highway/Notation selector is an icon-only toggle in the
// score header, grouped with the workspace action buttons on the right. The
// toggle's accessible name is
// always "Switch to <other view>", so only click it when it currently offers
// the wanted mode.
export async function selectDisplayMode(page: Page, mode: 'Highway' | 'Notation') {
  const toggle = page.locator('#view-toggle');
  if ((await toggle.getAttribute('aria-label')) !== `Switch to ${mode}`) {
    // Already showing the requested view; the toggle always offers the other one.
    return;
  }
  await toggle.click();
  await baseExpect(toggle).toHaveAttribute('aria-label', `Switch to ${mode === 'Highway' ? 'Notation' : 'Highway'}`);
}

// Most specs exercise practice flows on an opted-out profile so the first-run
// onboarding page does not cover the workspace. The dedicated onboarding spec
// covers the fresh-profile flow itself.
export const test = baseTest.extend({
  page: async ({ page }, use) => {
    await page.addInitScript(() => {
      localStorage.setItem('rudiment-onboarding-skipped', 'true');
    });
    await use(page);
  },
});

// Issue 117 feedback: the library's combinable filters collapse behind a
// compact Filters toggle that shows the number of active filters. Expanding
// the panel reveals the existing controls without resetting any selection.
export const FILTERS_TOGGLE_NAME = /^Filters( \(\d+\))?$/;

export async function expandLibraryFilters(page: Page) {
  const toggle = page.getByRole('button', { name: FILTERS_TOGGLE_NAME });
  // Idempotent: an already expanded panel is left open, so repeated calls in
  // one test never collapse it accidentally.
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') {
    await toggle.click();
  }
  await baseExpect(page.locator('#library-filter-panel')).toBeVisible();
  return toggle;
}

export { baseExpect as expect };
