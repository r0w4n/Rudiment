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

// Issue 297: metronome, MIDI drum and latency controls left the global
// Settings drawer. These helpers drive the same persisted controls through
// their contextual surfaces (the metronome popover) without depending on
// which drawer happens to be open in a given test.
export async function setCountIn(page: Page, value: string) {
  await page.locator('#metronome-popover .metronome-count-in select').evaluate((select, next) => {
    (select as HTMLSelectElement).value = next;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  }, value);
}

export async function openLatencyCalibration(page: Page) {
  // The drawer stays in the DOM (translated off-screen) when closed, so check
  // its open class rather than layout visibility.
  if (await page.locator('#settings-dialog.open').count()) {
    await page.getByRole('button', { name: 'Close settings' }).first().click();
    await page.waitForFunction(() => !document.querySelector('#settings-dialog')?.classList.contains('open'));
  }
  if (!(await page.locator('#metronome-popover').isVisible())) {
    await page.locator('#visual-metronome').click();
  }
  const details = page.locator('#metronome-popover details.metronome-latency');
  if (!(await details.evaluate((element) => (element as HTMLDetailsElement).open))) {
    await details.locator('summary').click();
  }
  return details;
}

export async function setLatencyOffset(page: Page, value: string) {
  await page.locator('#metronome-popover details.metronome-latency input[type=range]').evaluate((input, next) => {
    (input as HTMLInputElement).value = next;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  }, value);
}

// Advanced playhead diagnostics are collapsed by default each time Settings
// opens (issue 297), so tests that toggle them must expand the disclosure.
export async function expandDiagnostics(page: Page) {
  const details = page.locator('#diagnostics-settings');
  if (!(await details.evaluate((element) => (element as HTMLDetailsElement).open))) {
    await details.locator('summary').click();
  }
}
