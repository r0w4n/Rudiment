import { expect, test } from './fixtures';

// Issue 117: the library is a single unified vertically scrolling list of
// built-ins and personal imports with search, combinable filters, a compact
// source filter, result counts, empty states and local favourites that
// persist in IndexedDB across the whole catalogue.

const FAVOURITE_SEED = {
  builtin: ['06_single_paradiddle', 'f01_singles_quarters'],
  personal: ['fav-import-1'],
};

// Seeds one saved import plus favourite state before the app opens the
// database, so persistence can be verified independently of import UI flows.
async function seedFavourites(page: import('@playwright/test').Page) {
  await page.addInitScript(async () => {
    // Seeding must happen once: a reload re-runs init scripts, which would
    // otherwise overwrite the favourites state the test is verifying.
    if (localStorage.getItem('rudiment-test-seeded')) return;
    localStorage.setItem('rudiment-test-seeded', 'true');
    const bytes = Array.from(new Uint8Array(await (await fetch('public/exercises/quarter-note-reference.mid')).arrayBuffer()));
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
        value: { builtin: ['06_single_paradiddle', 'f01_singles_quarters'], personal: ['fav-import-1'] },
      });
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
    });
    database.close();
  });
}

async function openLibrary(page: import('@playwright/test').Page) {
  await page.getByRole('button', { name: /MIDI library/ }).click();
  const library = page.getByRole('dialog', { name: 'MIDI library' });
  await expect(library).toBeVisible();
  return library;
}

test('search narrows the list, updates counts, shows empty states and resets', async ({ page }) => {
  await page.goto('/');
  const library = await openLibrary(page);
  // No pagination anywhere: thirty built-ins render in one scrolling list.
  await expect(library.getByText(/Page \d+ of/)).toHaveCount(0);
  await expect(library.locator('.bundled-entry')).toHaveCount(30);
  await expect(library.locator('.library-result-count')).toHaveText('30 of 30 exercises');

  const search = library.getByLabel('Search exercises');
  await search.fill('paradiddle');
  await expect(library.locator('.bundled-entry')).toHaveCount(4);
  await expect(library.locator('.library-result-count')).toHaveText('4 of 30 exercises');
  // Free typing (including j and r, previously dialog shortcuts) works.
  await search.fill('');
  await page.keyboard.type('roll');
  await expect(library.locator('.bundled-entry')).toHaveCount(4);
  await expect(library.locator('.library-result-count')).toHaveText('4 of 30 exercises');

  await search.fill('zzz-no-match');
  await expect(library.locator('.library-empty-state')).toContainText('No matching exercises');
  await expect(library.locator('.library-result-count')).toHaveText('0 of 30 exercises');

  await library.getByRole('button', { name: 'Reset library filters' }).click();
  await expect(search).toHaveValue('');
  await expect(library.locator('.bundled-entry')).toHaveCount(30);
  await expect(library.locator('.library-result-count')).toHaveText('30 of 30 exercises');

  // Keyboard access: a favourite star can be toggled without a pointer.
  const firstStar = library.locator('.bundled-entry').first().locator('.library-favourite');
  await firstStar.focus();
  await page.keyboard.press('Enter');
  await expect(firstStar).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Enter');
  await expect(firstStar).toHaveAttribute('aria-pressed', 'false');
});

test('difficulty, type and instrument filters combine and facet filters exclude unknown imports', async ({ page }) => {
  await page.goto('/');
  const library = await openLibrary(page);
  await library.getByLabel('Exercise type').selectOption('Foundations');
  await library.getByLabel('Exercise difficulty').selectOption('Beginner');
  await expect(library.locator('.library-result-count')).toHaveText('9 of 30 exercises');
  await library.getByLabel('Exercise instruments').selectOption('Snare, Kick');
  await expect(library.locator('.bundled-entry')).toHaveCount(2);
  await expect(library.locator('.bundled-entry').first()).toContainText('Singles with Kick');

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
  const library = await openLibrary(page);
  // The unified list holds 30 built-ins plus the seeded import.
  await expect(library.locator('.personal-library-card')).toHaveCount(1);
  await expect(library.locator('.library-result-count')).toHaveText('31 of 31 exercises');

  // Seeded built-in favourites render pre-starred.
  const paradiddle = library.locator('.bundled-entry').filter({ hasText: 'Single Paradiddle' }).first();
  await expect(paradiddle.locator('.library-favourite')).toHaveAttribute('aria-pressed', 'true');

  // Toggling a new favourite updates state without closing the library or
  // starting playback.
  const eighths = library.locator('.bundled-entry').filter({ hasText: 'Singles — Eighths' });
  await expect(eighths.locator('.library-favourite')).toHaveAttribute('aria-pressed', 'false');
  await eighths.locator('.library-favourite').click();
  await expect(eighths.locator('.library-favourite')).toHaveAttribute('aria-pressed', 'true');
  await expect(library).toBeVisible();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle');

  // The favourites-only toggle is the cross-catalogue view: starred built-ins
  // and starred imports listed together.
  const favouritesOnly = library.getByLabel('Favourites only');
  await favouritesOnly.check();
  await expect(library.locator('.bundled-entry')).toHaveCount(3);
  await expect(library.locator('.personal-library-card')).toHaveCount(1);
  await expect(library.locator('.personal-library-card')).toContainText('Imported Favourite.mid');
  await expect(library.locator('.library-result-count')).toHaveText('4 of 31 exercises');

  // Unstarring inside the favourites view shrinks the list immediately.
  await library.locator('.bundled-entry').filter({ hasText: 'Singles — Quarters' }).locator('.library-favourite').click();
  await expect(library.locator('.bundled-entry')).toHaveCount(2);
  await expect(library.locator('.library-result-count')).toHaveText('3 of 31 exercises');

  // Favourites persist across reloads through IndexedDB. The save is an
  // async write per toggle, so wait for it to land before reloading.
  await expect.poll(() => page.evaluate(() => new Promise<string[]>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const get = request.result.transaction('settings').objectStore('settings').get('favourites');
      get.onerror = () => reject(get.error);
      get.onsuccess = () => resolve((get.result?.value?.builtin ?? []) as string[]);
    };
  }))).toEqual(['06_single_paradiddle', 'f02_singles_eighths']);
  await page.reload();
  const reloaded = await openLibrary(page);
  await reloaded.getByLabel('Favourites only').check();
  await expect(reloaded.locator('.bundled-entry')).toHaveCount(2);
  await expect(reloaded.locator('.bundled-entry').filter({ hasText: 'Singles — Eighths' })).toHaveCount(1);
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
  await library.getByLabel('Favourites only').check();
  await expect(library.locator('.personal-library-card')).toHaveCount(0);
  await expect(library.locator('.library-result-count')).toHaveText('2 of 30 exercises');
  await expect.poll(() => page.evaluate(() => new Promise<Record<string, unknown> | undefined>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const get = request.result.transaction('settings').objectStore('settings').get('favourites');
      get.onerror = () => reject(get.error);
      get.onsuccess = () => resolve(get.result?.value);
    };
  }))).toMatchObject({ personal: [] });
});

test('the library shows no horizontal overflow in iPad portrait and landscape', async ({ page }) => {
  await page.setViewportSize({ width: 768, height: 1024 });
  await page.goto('/');
  let library = await openLibrary(page);
  await expect(library.locator('.bundled-entry').first()).toBeVisible();
  await expect.poll(() => page.evaluate(() => ({
    page: document.documentElement.scrollWidth <= document.documentElement.clientWidth,
    modal: (() => {
      const modal = document.querySelector('#midi-library-dialog');
      return modal ? modal.scrollWidth <= modal.clientWidth + 1 : false;
    })(),
  }))).toMatchObject({ page: true, modal: true });

  await page.setViewportSize({ width: 1024, height: 768 });
  await page.goto('/');
  library = await openLibrary(page);
  await expect(library.locator('.bundled-entry').first()).toBeVisible();
  await expect.poll(() => page.evaluate(() => ({
    page: document.documentElement.scrollWidth <= document.documentElement.clientWidth,
    modal: (() => {
      const modal = document.querySelector('#midi-library-dialog');
      return modal ? modal.scrollWidth <= modal.clientWidth + 1 : false;
    })(),
  }))).toMatchObject({ page: true, modal: true });
});
