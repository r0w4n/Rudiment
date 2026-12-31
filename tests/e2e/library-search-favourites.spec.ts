import { readFile } from 'node:fs/promises';
import {
  ASSESSMENT_EXERCISE_IDS,
  BUILTIN_EXERCISE_COUNT,
  builtinExerciseCount,
  expandLibraryFilters,
  expect,
  FILTERS_TOGGLE_NAME,
  libraryResultCount,
  test,
} from './fixtures';

const BEGINNER_TECHNICAL_COUNT = builtinExerciseCount({ difficulty: 'Beginner', exerciseType: 'Technical Exercise' });
const BEGINNER_TECHNICAL_SNARE_KICK_COUNT = builtinExerciseCount({
  difficulty: 'Beginner',
  exerciseType: 'Technical Exercise',
  instrumentFacet: 'Snare, Kick',
});
// L03 adds a closed hi-hat, so those two beginner technical studies sit in the
// wider kit facet instead of vanishing from the instrument filter.
const BEGINNER_TECHNICAL_SNARE_HIHAT_KICK_COUNT = builtinExerciseCount({
  difficulty: 'Beginner',
  exerciseType: 'Technical Exercise',
  instrumentFacet: 'Snare, Hi-hat, Kick',
});

// Issue 117: the library is a single unified vertically scrolling list of
// built-ins and personal imports with search, combinable filters (collapsible
// into a compact panel behind a Filters toggle, collapsed on every open),
// result counts, empty states and local favourites that persist in IndexedDB
// across the whole catalogue. Filter selections persist in local storage.

const FAVOURITE_SEED = {
  builtin: ['single-paradiddle', 'f01_singles_quarters'],
  personal: ['fav-import-1'],
};

// Seeds one saved import plus favourite state before the app opens the
// database, so persistence can be verified independently of import UI flows.
async function seedFavourites(page: import('@playwright/test').Page) {
  // Playwright does not await async init scripts before starting the app.
  // Commit the fixture on a same-origin page with no app scripts first.
  const fixturePath = '/__rudiment-test-storage__';
  await page.route(
    `**${fixturePath}`,
    (route) => route.fulfill({ contentType: 'text/html', body: '<!doctype html>' }),
    { times: 1 },
  );
  await page.goto(fixturePath);
  await page.evaluate(async (favourites) => {
    const response = await fetch('/public/exercises/quarter-note-reference.mid');
    if (!response.ok) throw new Error(`Could not fetch MIDI fixture: ${response.status}`);
    const bytes = Array.from(new Uint8Array(await response.arrayBuffer()));
    const database = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('rudiment', 2);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
        if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
        if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
      };
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    await new Promise<void>((resolve, reject) => {
      const transaction = database.transaction(['imports', 'settings'], 'readwrite');
      transaction.objectStore('imports').put({ hash: 'fav-import-1', name: 'Imported Favourite.mid', bytes });
      transaction.objectStore('settings').put({
        key: 'favourites',
        value: favourites,
      });
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
    });
    database.close();
  }, FAVOURITE_SEED);
}

async function openLibrary(page: import('@playwright/test').Page) {
  await page.getByRole('button', { name: /Exercise library/ }).click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await expect(library).toBeVisible();
  return library;
}

async function selectStartupParadiddle(page: import('@playwright/test').Page) {
  const library = await openLibrary(page);
  await library.locator('.bundled-entry .library-load').filter({ hasText: 'Single Paradiddle - startup' }).click();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');
}

test('search narrows the list, updates counts, shows empty states and resets', async ({ page }) => {
  await page.goto('/');
  const library = await openLibrary(page);
  // No pagination anywhere: the whole built-in catalogue renders in one scrolling list.
  await expect(library.getByText(/Page \d+ of/)).toHaveCount(0);
  await expect(library.locator('.bundled-entry')).toHaveCount(BUILTIN_EXERCISE_COUNT);
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(BUILTIN_EXERCISE_COUNT));

  const search = library.getByLabel('Search exercises');
  await search.fill('paradiddle');
  await expect(library.locator('.bundled-entry')).toHaveCount(13);
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(13));
  // Free typing (including j and r, previously dialog shortcuts) works.
  await search.fill('');
  await page.keyboard.type('roll');
  await expect(library.locator('.bundled-entry')).toHaveCount(15);
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(15));

  await search.fill('zzz-no-match');
  await expect(library.locator('.library-empty-state')).toContainText('No matching exercises');
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(0));

  // Clear all (inside the collapsible filter panel) restores the full list.
  await expandLibraryFilters(page);
  await library.getByRole('button', { name: 'Clear all library filters' }).click();
  await expect(search).toHaveValue('');
  await expect(library.locator('.bundled-entry')).toHaveCount(BUILTIN_EXERCISE_COUNT);
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(BUILTIN_EXERCISE_COUNT));

  // Keyboard access: a favourite star can be toggled without a pointer.
  const firstStar = library.locator('.bundled-entry').first().locator('.library-favourite');
  await firstStar.focus();
  await page.keyboard.press('Enter');
  await expect(firstStar).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Enter');
  await expect(firstStar).toHaveAttribute('aria-pressed', 'false');
});

// Issue 133: Playwright's synthesized keystrokes insert text even when the
// app's keydown handler calls preventDefault(), so the spy below is needed to
// catch the real-browser symptom: the shortcut guard swallowed "r" typed into
// the search field. Enter's prevent_default() is intentional (it stops implicit
// navigation before the field blurs), so the spy tracks only r/R.
test('search accepts r/R while focused and Enter dismisses the keyboard without resetting', async ({ page }) => {
  await page.addInitScript(() => {
    const consumed: string[] = [];
    (window as unknown as Record<string, unknown>).__consumedSearchKeys = consumed;
    const preventDefault = KeyboardEvent.prototype.preventDefault;
    KeyboardEvent.prototype.preventDefault = function (this: KeyboardEvent) {
      const target = this.target;
      if (
        this.type === 'keydown' &&
        target instanceof HTMLElement &&
        target.classList.contains('library-search') &&
        (this.key === 'r' || this.key === 'R')
      ) {
        consumed.push(this.key);
      }
      return preventDefault.call(this);
    };
  });
  await page.goto('/');
  const library = await openLibrary(page);
  const search = library.getByLabel('Search exercises');

  // Every letter of "triple" lands in the field, including the r after t,
  // and filtering keeps working.
  await search.click();
  await page.keyboard.type('triple');
  await expect(search).toHaveValue('triple');
  await expect(library.locator('.bundled-entry').filter({ hasText: 'Triple Stroke Roll' })).toHaveCount(1);
  await expect(library.locator('.library-result-count')).toContainText(`of ${BUILTIN_EXERCISE_COUNT} exercises`);

  // Lowercase r mid-word and uppercase R both insert normally.
  await search.fill('');
  await page.keyboard.type('Roll');
  await expect(search).toHaveValue('Roll');
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(15));
  expect(
    await page.evaluate(() => (window as unknown as { __consumedSearchKeys: string[] }).__consumedSearchKeys),
  ).toEqual([]);

  // Enter (or the keyboard's Search/Go action) retains the query and the
  // filtered results, releases input focus so the on-screen keyboard closes,
  // and neither navigates away nor resets the search.
  await search.press('Enter');
  await expect(search).not.toBeFocused();
  await expect(search).toHaveValue('Roll');
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(15));
  await expect(library).toBeVisible();
  expect(
    await page.evaluate(() => (window as unknown as { __consumedSearchKeys: string[] }).__consumedSearchKeys),
  ).toEqual([]);
});

test('built-in entries display PAS rudiments in the manifest learning order', async ({ page }) => {
  await page.goto('/');
  const library = await openLibrary(page);
  await expect(library.locator('.bundled-entry')).toHaveCount(BUILTIN_EXERCISE_COUNT);
  const manifest = JSON.parse(await readFile('web/public/exercises/rudiments/manifest.json', 'utf8')) as {
    exercises: Array<{ id: string; title: string; pas_number?: number; pas_learning_order?: number }>;
  };
  const browsable = manifest.exercises.filter((entry) => !ASSESSMENT_EXERCISE_IDS.has(entry.id));
  const byTitle = new Map(browsable.map((entry) => [entry.title, entry]));
  const displayedTitles = await library.locator('.bundled-entry strong').allTextContents();
  expect(displayedTitles).toHaveLength(BUILTIN_EXERCISE_COUNT);
  const displayedIds = displayedTitles.map((title) => byTitle.get(title.trim())?.id);
  expect(displayedIds.every(Boolean)).toBe(true);
  // Fundamentals keep the front of the catalogue in their existing order,
  // then the PAS block follows the Vic Firth/John Wooton learning sequence
  // recorded in the manifest, then the startup paradiddle and the routines.
  const expected = [
    ...browsable.filter(
      (entry) => entry.pas_number === undefined && entry.id !== 'single-paradiddle' && !entry.id.startsWith('w'),
    ),
    ...browsable
      .filter((entry) => entry.pas_number !== undefined)
      .sort((left, right) => (left.pas_learning_order ?? 0) - (right.pas_learning_order ?? 0)),
    ...browsable.filter((entry) => entry.id === 'single-paradiddle'),
    ...browsable.filter((entry) => entry.id.startsWith('w')),
  ].map((entry) => entry.id);
  expect(displayedIds).toEqual(expected);

  // A filtered subset keeps the learning sequence's relative order: searching
  // for rolls must not fall back to PAS numerical order.
  await library.getByLabel('Search exercises').fill('roll');
  const filteredTitles = await library.locator('.bundled-entry strong').allTextContents();
  const filteredIds = filteredTitles.map((title) => byTitle.get(title.trim())?.id);
  const expectedOrder = browsable
    .filter((entry) => (entry.pas_learning_order ?? 0) > 0)
    .sort((left, right) => (left.pas_learning_order ?? 0) - (right.pas_learning_order ?? 0))
    .map((entry) => entry.id)
    .filter((id) => filteredIds.includes(id));
  expect(filteredIds).toEqual(expectedOrder);
  // The first three PAS entries remain the single stroke roll, multiple
  // bounce roll and double stroke open roll — not PAS numerical order.
  const firstPas = filteredIds.filter((id) => (id ?? '').startsWith('pas'));
  expect(firstPas.slice(0, 3)).toEqual([
    'pas01_single_stroke_roll',
    'pas04_multiple_bounce_roll',
    'pas06_double_stroke_open_roll',
  ]);
});

test('difficulty, type and instrument filters combine and facet filters exclude unknown imports', async ({ page }) => {
  await page.goto('/');
  const library = await openLibrary(page);
  await expandLibraryFilters(page);
  await library.getByLabel('Exercise type').selectOption('Technical Exercise');
  await library.getByLabel('Exercise difficulty').selectOption('Beginner');
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(BEGINNER_TECHNICAL_COUNT));
  await library.getByLabel('Exercise instruments').selectOption('Snare, Kick');
  await expect(library.locator('.bundled-entry')).toHaveCount(BEGINNER_TECHNICAL_SNARE_KICK_COUNT);
  await expect(library.locator('.bundled-entry').first()).toContainText('Singles with kick');

  // The L03 studies are not missing when this count drops: their closed
  // hi-hat moves them into the wider kit facet, where both still appear.
  await library.getByLabel('Exercise instruments').selectOption('Snare, Hi-hat, Kick');
  await expect(library.locator('.bundled-entry')).toHaveCount(BEGINNER_TECHNICAL_SNARE_HIHAT_KICK_COUNT);
  await expect(library.locator('.bundled-entry').filter({ hasText: 'Three-limb system' })).toHaveCount(2);

  // The compact source filter narrows the unified list, and facet selects are
  // disabled while only personal imports are shown (their difficulty/type are
  // unknown, so they never match a specific facet value).
  await library.getByLabel('Exercise source').selectOption('Your imports');
  await expect(library.getByLabel('Exercise type')).toBeDisabled();
  await expect(library.locator('.library-empty-state')).toContainText('No personal imports yet');
  await expect(library.locator('.library-result-count')).toHaveText('0 of 0 exercises');
});

test('favourites toggle with aria-pressed, persist after reload and span both catalogues', async ({ page }) => {
  await seedFavourites(page);
  await page.goto('/');
  await selectStartupParadiddle(page);
  const library = await openLibrary(page);
  // The unified list holds every built-in plus the seeded import.
  await expect(library.locator('.personal-library-card')).toHaveCount(1);
  await expect(library.locator('.library-result-count')).toHaveText(
    libraryResultCount(BUILTIN_EXERCISE_COUNT + 1, BUILTIN_EXERCISE_COUNT + 1),
  );

  // Seeded built-in favourites render pre-starred.
  const paradiddle = library.locator('.bundled-entry').filter({ hasText: 'Single Paradiddle - startup' }).first();
  await expect(paradiddle.locator('.library-favourite')).toHaveAttribute('aria-pressed', 'true');

  // Toggling a new favourite updates state without closing the library or
  // starting playback.
  const eighths = library
    .locator('.bundled-entry')
    .filter({ has: page.locator('strong', { hasText: /^Singles - eighths$/ }) });
  await expect(eighths.locator('.library-favourite')).toHaveAttribute('aria-pressed', 'false');
  await eighths.locator('.library-favourite').click();
  await expect(eighths.locator('.library-favourite')).toHaveAttribute('aria-pressed', 'true');
  await expect(library).toBeVisible();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');

  // The favourites-only toggle is the cross-catalogue view: starred built-ins
  // and starred imports listed together.
  await expandLibraryFilters(page);
  const favouritesOnly = library.getByLabel('Favourites only');
  await favouritesOnly.check();
  await expect(library.locator('.bundled-entry')).toHaveCount(3);
  await expect(library.locator('.personal-library-card')).toHaveCount(1);
  await expect(library.locator('.personal-library-card')).toContainText('Imported Favourite.mid');
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(4, BUILTIN_EXERCISE_COUNT + 1));

  // Unstarring inside the favourites view shrinks the list immediately.
  await library
    .locator('.bundled-entry')
    .filter({ hasText: 'Singles - quarters' })
    .locator('.library-favourite')
    .click();
  await expect(library.locator('.bundled-entry')).toHaveCount(2);
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(3, BUILTIN_EXERCISE_COUNT + 1));

  // Favourites persist across reloads through IndexedDB. The save is an
  // async write per toggle, so wait for it to land before reloading.
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          new Promise<string[]>((resolve, reject) => {
            const request = indexedDB.open('rudiment');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
              const get = request.result.transaction('settings').objectStore('settings').get('favourites');
              get.onerror = () => reject(get.error);
              get.onsuccess = () => resolve((get.result?.value?.builtin ?? []) as string[]);
            };
          }),
      ),
    )
    .toEqual(['single-paradiddle', 'f02_singles_eighths']);
  await page.reload();
  const reloaded = await openLibrary(page);
  // The favourites-only filter selection persisted in local storage, so the
  // reopened library is already filtered, collapsed, and the toggle shows one
  // active filter.
  await expect(reloaded.getByRole('button', { name: FILTERS_TOGGLE_NAME })).toHaveText('Filters (1)');
  await expect(reloaded.locator('#library-filter-panel')).toBeHidden();
  await expect(reloaded.locator('.bundled-entry')).toHaveCount(2);
  await expect(
    reloaded.locator('.bundled-entry').filter({ has: page.locator('strong', { hasText: /^Singles - eighths$/ }) }),
  ).toHaveCount(1);
  await expect(reloaded.locator('.personal-library-card')).toHaveCount(1);
});

test('deleting a starred import removes its favourite reference', async ({ page }) => {
  await seedFavourites(page);
  await page.goto('/');
  const library = await openLibrary(page);
  await library.getByRole('button', { name: 'Delete Imported Favourite.mid' }).click();
  const deleteDialog = page.getByRole('alertdialog', { name: 'Delete MIDI file?' });
  await expect(deleteDialog).toBeVisible();
  await deleteDialog.getByRole('button', { name: 'Delete file' }).click();
  await expandLibraryFilters(page);
  await library.getByLabel('Favourites only').check();
  await expect(library.locator('.personal-library-card')).toHaveCount(0);
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(2));
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          new Promise<Record<string, unknown> | undefined>((resolve, reject) => {
            const request = indexedDB.open('rudiment');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
              const get = request.result.transaction('settings').objectStore('settings').get('favourites');
              get.onerror = () => reject(get.error);
              get.onsuccess = () => resolve(get.result?.value);
            };
          }),
      ),
    )
    .toMatchObject({ personal: [] });
});

test('cancelling an import deletion keeps the favourite, saved bytes and selection', async ({ page }) => {
  await seedFavourites(page);
  await page.goto('/');
  await selectStartupParadiddle(page);
  let library = await openLibrary(page);
  // The seeded import is a favourite and the startup exercise is selected.
  await expect(library.locator('.personal-library-card .library-favourite')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');

  await library.getByRole('button', { name: 'Delete Imported Favourite.mid' }).click();
  const deleteDialog = page.getByRole('alertdialog', { name: 'Delete MIDI file?' });
  await expect(deleteDialog).toBeVisible();
  await deleteDialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(deleteDialog).toHaveCount(0);

  // Closing and reopening the library must not resurrect the cancelled dialog.
  await library.getByRole('button', { name: 'Close exercise library' }).click();
  library = await openLibrary(page);
  await expect(page.getByRole('alertdialog', { name: 'Delete MIDI file?' })).toHaveCount(0);
  // The favourite is unchanged and the saved import's bytes are still stored.
  await expect(library.locator('.personal-library-card .library-favourite')).toHaveAttribute('aria-pressed', 'true');
  const savedBytes = await page.evaluate(
    () =>
      new Promise<number[]>((resolve, reject) => {
        const request = indexedDB.open('rudiment');
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const get = request.result.transaction('imports').objectStore('imports').get('fav-import-1');
          get.onerror = () => reject(get.error);
          get.onsuccess = () => resolve(Array.from(get.result?.bytes as number[]));
        };
      }),
  );
  const fixtureBytes = Array.from(await readFile('web/public/exercises/quarter-note-reference.mid'));
  expect(savedBytes).toEqual(fixtureBytes);
  // The selected exercise is unchanged by the cancelled deletion.
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');
});

test('the library shows no horizontal overflow in iPad portrait and landscape', async ({ page }) => {
  await page.setViewportSize({ width: 768, height: 1024 });
  await page.goto('/');
  let library = await openLibrary(page);
  await expect(library.locator('.bundled-entry').first()).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(() => ({
        page: document.documentElement.scrollWidth <= document.documentElement.clientWidth,
        modal: (() => {
          const modal = document.querySelector('#midi-library-dialog');
          return modal ? modal.scrollWidth <= modal.clientWidth + 1 : false;
        })(),
      })),
    )
    .toMatchObject({ page: true, modal: true });

  await page.setViewportSize({ width: 1024, height: 768 });
  await page.goto('/');
  library = await openLibrary(page);
  await expect(library.locator('.bundled-entry').first()).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(() => ({
        page: document.documentElement.scrollWidth <= document.documentElement.clientWidth,
        modal: (() => {
          const modal = document.querySelector('#midi-library-dialog');
          return modal ? modal.scrollWidth <= modal.clientWidth + 1 : false;
        })(),
      })),
    )
    .toMatchObject({ page: true, modal: true });
});

test('filters start collapsed, expose an active count, persist and clear', async ({ page }) => {
  await page.goto('/');
  await selectStartupParadiddle(page);
  const library = await openLibrary(page);
  const toggle = library.getByRole('button', { name: FILTERS_TOGGLE_NAME });
  const panel = library.locator('#library-filter-panel');

  // Collapsed by default on every open: the panel is hidden and the compact
  // row holds only the search field and toggle, leaving the list full height.
  await expect(toggle).toHaveText('Filters');
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(toggle).toHaveAttribute('aria-controls', 'library-filter-panel');
  await expect(panel).toBeHidden();
  await expect(library.getByLabel('Search exercises')).toBeVisible();
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(BUILTIN_EXERCISE_COUNT));

  // Expanding reveals the existing filter options without changing state and
  // without starting playback or closing the library.
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-expanded', 'true');
  await expect(panel).toBeVisible();
  await expect(library.getByLabel('Exercise type')).toBeVisible();
  await expect(library).toBeVisible();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');

  // Two active filters combine; the toggle shows the count even once the
  // panel collapses again, and collapsing never resets the selections.
  await library.getByLabel('Exercise type').selectOption('Technical Exercise');
  await library.getByLabel('Exercise difficulty').selectOption('Beginner');
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(BEGINNER_TECHNICAL_COUNT));
  await toggle.click();
  await expect(panel).toBeHidden();
  await expect(toggle).toHaveText('Filters (2)');
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(library.locator('.library-result-count')).toHaveText(libraryResultCount(BEGINNER_TECHNICAL_COUNT));

  // The selection persisted in local storage; after a reload the reopened
  // library is collapsed, still shows the active count and is already
  // filtered.
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('rudiment-library-filters')))
    .toContain('Technical Exercise');
  await page.reload();
  const reloaded = await openLibrary(page);
  const reloadedToggle = reloaded.getByRole('button', { name: FILTERS_TOGGLE_NAME });
  await expect(reloadedToggle).toHaveText('Filters (2)');
  await expect(reloadedToggle).toHaveAttribute('aria-expanded', 'false');
  await expect(reloaded.locator('#library-filter-panel')).toBeHidden();
  await expect(reloaded.locator('.library-result-count')).toHaveText(libraryResultCount(BEGINNER_TECHNICAL_COUNT));
  await reloadedToggle.click();
  await expect(reloaded.getByLabel('Exercise type')).toHaveValue('Technical Exercise');
  await expect(reloaded.getByLabel('Exercise difficulty')).toHaveValue('Beginner');

  // Clear all resets every selection and removes the persisted state.
  await reloaded.getByRole('button', { name: 'Clear all library filters' }).click();
  await expect(reloadedToggle).toHaveText('Filters');
  await expect(reloaded.getByLabel('Exercise type')).toHaveValue('All');
  await expect(reloaded.getByLabel('Exercise difficulty')).toHaveValue('All');
  await expect(reloaded.locator('.library-result-count')).toHaveText(libraryResultCount(BUILTIN_EXERCISE_COUNT));
  await expect.poll(() => page.evaluate(() => localStorage.getItem('rudiment-library-filters'))).toBeNull();
});

test('filtering keeps working while collapsed and the collapsed layout frees list space on iPad landscape', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await page.goto('/');
  const library = await openLibrary(page);
  const toggle = library.getByRole('button', { name: FILTERS_TOGGLE_NAME });
  const panel = library.locator('#library-filter-panel');

  // Collapsed default at iPad landscape: no panel, adequate touch target.
  await expect(panel).toBeHidden();
  await expect(toggle).toBeInViewport();
  const toggleBox = await toggle.boundingBox();
  expect(toggleBox).not.toBeNull();
  expect(toggleBox!.height).toBeGreaterThanOrEqual(40);

  // The list starts above where the hidden panel would sit and keeps most of
  // the modal height for scrolling.
  await expect(library.locator('.bundled-entry').first()).toBeInViewport();
  const barBox = await library.locator('.library-filter-bar').boundingBox();
  const listBox = await library.locator('.library-page').boundingBox();
  expect(barBox).not.toBeNull();
  expect(listBox).not.toBeNull();
  expect(listBox!.y).toBeGreaterThanOrEqual(barBox!.y);
  expect(listBox!.height).toBeGreaterThanOrEqual(300);

  // Filtering continues to work while the panel is collapsed: selections
  // made before collapsing still drive the list and its count.
  await expandLibraryFilters(page);
  await library.getByLabel('Exercise source').selectOption('Built-in');
  await library.getByLabel('Exercise difficulty').selectOption('Intermediate');
  await toggle.click();
  await expect(panel).toBeHidden();
  await expect(toggle).toHaveText('Filters (2)');
  await expect(library.locator('.library-result-count')).toHaveText(
    libraryResultCount(builtinExerciseCount({ difficulty: 'Intermediate' })),
  );
});
