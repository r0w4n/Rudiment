import { readFileSync } from 'node:fs';
import { expect as baseExpect, test as baseTest, type Page } from '@playwright/test';

export interface ManifestExercise {
  id: string;
  title: string;
  difficulty: string;
  exercise_type: string;
  meter: string;
  bars: number;
  starting_bpm: number;
  note_count: number;
  instruments?: string[];
  pas_number?: number;
  pas_learning_order?: number;
}

// The built-in catalogue is data, not a test constant: read the same embedded
// manifest the app serves so adding an exercise cannot leave stale counts
// behind across the browser specs.
export const BUILTIN_MANIFEST = JSON.parse(readFileSync('web/public/exercises/rudiments/manifest.json', 'utf8')) as {
  schema_version: number;
  exercises: ManifestExercise[];
};

const AUTHORING_PROFILES = JSON.parse(
  readFileSync('web/public/exercises/rudiments/authoring-profiles.json', 'utf8'),
) as { profiles: Array<{ exercise_id: string; role: string }> };

// Assessment-only probes stay in the versioned manifest for placement/Coach
// evidence but are excluded from normal library browsing (issue #729).
export const ASSESSMENT_EXERCISE_IDS = new Set(
  AUTHORING_PROFILES.profiles.filter((profile) => profile.role === 'assessment').map((profile) => profile.exercise_id),
);

export const BUILTIN_MANIFEST_EXERCISE_COUNT = BUILTIN_MANIFEST.exercises.length;

export const BUILTIN_EXERCISES = BUILTIN_MANIFEST.exercises.filter((entry) => !ASSESSMENT_EXERCISE_IDS.has(entry.id));

export const BUILTIN_EXERCISE_COUNT = BUILTIN_EXERCISES.length;

// Mirrors the app's library instrument facet (`builtin_instruments` in
// web/src/library_filters.rs): each exercise belongs to exactly one canonical
// kit label. The library compares the whole label, so a filter for
// "Snare, Kick" must not also match an exercise that adds a hi-hat.
export function builtinInstruments(entry: ManifestExercise): string {
  const available = new Set(entry.instruments ?? []);
  const parts: string[] = [];
  if (available.has('snare')) parts.push('Snare');
  if (available.has('closed hi-hat') || available.has('pedal hi-hat')) parts.push('Hi-hat');
  if (available.has('kick')) parts.push('Kick');
  if (available.has('high tom') || available.has('mid tom') || available.has('floor tom')) parts.push('Toms');
  return parts.length > 0 ? parts.join(', ') : 'Snare';
}

export function builtinExerciseCount(
  filter: { difficulty?: string; exerciseType?: string; instrumentFacet?: string } = {},
) {
  return BUILTIN_EXERCISES.filter(
    (entry) =>
      (filter.difficulty === undefined || entry.difficulty === filter.difficulty) &&
      (filter.exerciseType === undefined || entry.exercise_type === filter.exerciseType) &&
      (filter.instrumentFacet === undefined || builtinInstruments(entry) === filter.instrumentFacet),
  ).length;
}

// The library's result-count label: "N of TOTAL exercises". Pass a total only
// when the list also contains personal imports.
export function libraryResultCount(matching: number, total = BUILTIN_EXERCISE_COUNT) {
  return `${matching} of ${total} exercises`;
}

// Booting the WASM application is not the behaviour under test, but it is
// the slowest first paint in the suite: on a loaded runner it has exceeded
// the 7 s interaction timeout, which then reported a missing control instead
// of a slow boot (Quality assurance runs 50883432185, 50890492543 and
// 51020492002 on the WebKit engine). Wait for the mounted workspace with a
// boot budget before any test touches a control. This is a readiness
// condition, not a sleep, and it does not change the interaction timeout for
// the assertions that follow.
export const BOOT_TIMEOUT_MS = 20_000;

export async function openApp(page: Page, path = '/') {
  await page.goto(path);
  await baseExpect(page.locator('#view-toggle')).toBeVisible({ timeout: BOOT_TIMEOUT_MS });
}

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
// covers the fresh-profile flow itself. Specs that need the onboarding
// calibration surface can either use `onboardingTest` or set
// `test.use({ skipOnboarding: false })`.
export const test = baseTest.extend<{
  preserveAutomaticStartup: boolean;
  skipOnboarding: boolean;
}>({
  preserveAutomaticStartup: [true, { option: true }],
  skipOnboarding: [true, { option: true }],
  page: async ({ page, preserveAutomaticStartup, skipOnboarding }, use) => {
    if (skipOnboarding) {
      await page.addInitScript(() => {
        localStorage.setItem('rudiment-onboarding-skipped', 'true');
      });
    }
    if (!preserveAutomaticStartup) {
      await page.addInitScript(() => {
        const observer = new MutationObserver(() => {
          const workspace = document.querySelector<HTMLElement>('main.app');
          if (workspace) {
            observer.disconnect();
            setTimeout(() => {
              workspace.dispatchEvent(new KeyboardEvent('keydown', { key: 'F24', bubbles: true }));
            }, 0);
          }
        });
        observer.observe(document, { childList: true, subtree: true });
      });
    }
    await use(page);
  },
});

export const startupTest = test.extend({
  preserveAutomaticStartup: true,
});

export const fixedExerciseTest = test.extend({
  preserveAutomaticStartup: false,
});

// A page without the opted-out profile: first-run onboarding stays visible.
export const onboardingTest = baseTest;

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

// The workspace performs one boot render of its default exercise once the
// player registry resolves. On a loaded CI runner that render can land
// AFTER a spec's own synchronous renderScore/updateScore call, silently
// replacing the spec's exercise before geometry is read (issue #834:
// probes measured the snare-only default — "expected 5 onsets, received 8",
// a missing closed_hat staff key, and a notehead halo whose reuse check
// saw a replaced node). Specs that drive the notation renderer directly
// wait for that one-shot boot render first, so their own render is the
// last writer of #notation.
export async function waitForWorkspaceBootRender(page: Page): Promise<void> {
  await baseExpect(page.locator('#notation svg .score-note').first()).toBeAttached();
}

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

// Issue 345: latency calibration lives only on the startup onboarding/MIDI
// setup surface. These helpers drive that surface instead of the removed
// metronome-popover copy.
export async function openLatencyCalibration(page: Page) {
  const onboarding = page.locator('#onboarding');
  if (!(await onboarding.isVisible())) {
    throw new Error(
      'openLatencyCalibration needs the onboarding surface: use onboardingTest or test.use({ skipOnboarding: false })',
    );
  }
  return page.locator('.onboarding-calibration');
}

export async function setLatencyOffset(page: Page, value: string) {
  await page.locator('.onboarding-calibration input[type=range]').evaluate((input, next) => {
    (input as HTMLInputElement).value = next;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  }, value);
}

// Issue 811: the shared modal shell has exactly one scroll region — its body.
// Nothing inside the dialog may add another scroller; the fixed header stays
// outside the scrolling content.
export async function expectSingleScrollRegion(page: Page) {
  const nested = await page.evaluate(() => {
    const dialog = document.getElementById('learning-paths-dialog');
    if (!dialog) return null;
    return Array.from(dialog.querySelectorAll<HTMLElement>('*'))
      .filter((element) => {
        const style = getComputedStyle(element);
        return (['overflowX', 'overflowY'] as const).some((axis) => style[axis] === 'auto' || style[axis] === 'scroll');
      })
      .map((element) => element.id || element.className || element.tagName);
  });
  baseExpect(nested).toEqual(['learning-paths-body']);
}

// Advanced playhead diagnostics are collapsed by default each time Settings
// opens (issue 297), so tests that toggle them must expand the disclosure.
export async function expandDiagnostics(page: Page) {
  const details = page.locator('#diagnostics-settings');
  if (!(await details.evaluate((element) => (element as HTMLDetailsElement).open))) {
    await details.locator('summary').click();
  }
}
