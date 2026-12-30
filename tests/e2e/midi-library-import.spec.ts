// Split from rudiment.spec.ts by feature area (issue 461).
import { BUILTIN_EXERCISE_COUNT, expandLibraryFilters, test, expect } from './fixtures';
import { setTempo } from './rudiment-helpers';

test('dropping a MIDI file supersedes a pending automatic path load', async ({ page }) => {
  let releaseStartupFetch!: () => void;
  let reportStartupFetch!: () => void;
  const heldFetch = new Promise<void>((resolve) => {
    releaseStartupFetch = resolve;
  });
  const startupFetch = new Promise<void>((resolve) => {
    reportStartupFetch = resolve;
  });
  await page.goto('/');
  await page.locator('#loop-control-trigger').click();
  await page.getByRole('dialog', { name: 'Loop count' }).getByRole('button', { name: '4 LOOPS' }).click();
  await page.locator('#learning-paths-trigger').click();
  await page
    .getByRole('dialog', { name: 'Learning paths' })
    .getByRole('button', { name: 'Continue Foundations → Advanced' })
    .click();
  await expect
    .poll(async () =>
      page.evaluate(async () => {
        const settings = await (window as any).rudiment.loadSettings();
        return [settings.activePathway, settings.loops];
      }),
    )
    .toEqual(['foundations', 4]);
  await page.route('**/public/exercises/rudiments/f01_singles_quarters.mid', async (route) => {
    reportStartupFetch();
    await heldFetch;
    await route.continue();
  });
  await page.reload();
  await startupFetch;
  await expect(page.locator('#loop-control-trigger')).toHaveAttribute('aria-label', 'Loops: 1/4 LOOPS');
  const bytes = await page.evaluate(async () => {
    const response = await fetch('public/exercises/quarter-note-reference.mid');
    return Array.from(new Uint8Array(await response.arrayBuffer()));
  });
  await page.locator('#score-card').evaluate((element, fileBytes) => {
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(
      new File([new Uint8Array(fileBytes)], 'quarter-note-reference.mid', {
        type: 'audio/midi',
      }),
    );
    element.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer }));
  }, bytes);
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(page.locator('#loop-control-trigger')).toHaveAttribute('aria-label', 'Loops: 1/4 LOOPS');
  releaseStartupFetch();
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(page.locator('#loop-control-trigger')).toHaveAttribute('aria-label', 'Loops: 1/4 LOOPS');
});

test('built-in and personal MIDI import paths remain distinct and broken files explain failure', async ({ page }) => {
  await page.goto('/');
  const libraryTrigger = page.locator('#midi-library-trigger');
  const libraryDialog = page.getByRole('dialog', { name: 'Exercise library' });
  await libraryTrigger.click();
  await expect(libraryDialog.getByRole('button', { name: 'Import MIDI' })).toBeVisible();
  await expect(libraryDialog.getByRole('button', { name: 'Close exercise library' })).toBeFocused();
  await expect(page.getByRole('button', { name: 'Delete Single Paradiddle.mid' })).toHaveCount(0);
  await libraryDialog
    .locator('.bundled-entry .library-load')
    .filter({ hasText: 'Single Paradiddle - startup' })
    .click();
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');
  await expect(page.locator('.score-note')).toHaveCount(32);
  await expect(page.locator('#notation')).toContainText('R');
  await expect(page.locator('#notation')).toContainText('L');
  await expect(page.locator('.warning-row')).toHaveCount(0);
  await expect(page.locator('.score-meta .file-details')).toHaveCount(0);
  await expect(page.locator('.score-file-info')).toHaveCount(0);
  await libraryTrigger.click();
  const currentFile = libraryDialog.getByLabel('Current file information');
  await expect(currentFile).toContainText('Single Paradiddle');
  await expect(currentFile).toContainText('1 playable drum track');
  await expect(currentFile.getByLabel('Drum track')).toBeHidden();
  await libraryDialog.getByRole('button', { name: 'Close exercise library' }).click();

  const quarterChooser = page.waitForEvent('filechooser');
  await libraryTrigger.click();
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await expect(libraryDialog).toBeVisible();
  await (await quarterChooser).setFiles('web/public/exercises/quarter-note-reference.mid');
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.getByText('quarter-note-reference', { exact: true }).first()).toBeVisible();
  await expect(page.getByText('MIDI imported — review sticking and press Start', { exact: true })).toHaveCount(0);
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(page.locator('.warning-row')).toHaveCount(0);
  await expect(page.locator('.score-meta .file-details')).toHaveCount(0);
  await libraryTrigger.click();
  const importedFile = libraryDialog.getByLabel('Current file information');
  await expect(importedFile).toContainText('quarter-note-reference');
  await expect(importedFile).toContainText('1 playable drum track');
  await expect(importedFile.getByLabel('Drum track')).toBeHidden();
  await libraryDialog.getByLabel('Current file information').waitFor({ state: 'visible' });
  await expect(libraryDialog.getByRole('button', { name: /File information/ })).toHaveCount(0);
  await libraryDialog.getByRole('button', { name: 'Close exercise library' }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          new Promise<number>((resolve, reject) => {
            const request = indexedDB.open('rudiment');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
              const count = request.result.transaction('imports').objectStore('imports').count();
              count.onerror = () => reject(count.error);
              count.onsuccess = () => resolve(count.result);
            };
          }),
      ),
    )
    .toBeGreaterThanOrEqual(1);
  await libraryTrigger.click();
  await expandLibraryFilters(page);
  await libraryDialog.getByLabel('Exercise source').selectOption('Your imports');
  await expect(libraryDialog.locator('.personal-library-card .library-load')).toContainText(
    'quarter-note-reference.mid',
  );
  await expandLibraryFilters(page);
  await libraryDialog.getByLabel('Exercise source').selectOption('All');
  await expect(libraryDialog.locator('.bundled-entry .library-load')).toHaveCount(BUILTIN_EXERCISE_COUNT);
  await expect(libraryDialog.locator('.personal-library-card .library-load')).toHaveCount(1);
  await page.locator('.library-backdrop').click({ position: { x: 5, y: 5 } });
  await expect(libraryDialog).toHaveCount(0);
  await libraryTrigger.click();
  await libraryDialog
    .locator('.bundled-entry .library-load')
    .filter({ hasText: 'Single Paradiddle - startup' })
    .click();
  await expect(page.locator('.score-note')).toHaveCount(32);
  await expect(libraryDialog).toHaveCount(0);
  await libraryTrigger.click();
  await libraryDialog.locator('.personal-library-card .library-load').click();
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(libraryDialog).toHaveCount(0);
  await page.reload();
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          new Promise<number>((resolve, reject) => {
            const request = indexedDB.open('rudiment');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
              const count = request.result.transaction('imports').objectStore('imports').count();
              count.onerror = () => reject(count.error);
              count.onsuccess = () => resolve(count.result);
            };
          }),
      ),
    )
    .toBeGreaterThanOrEqual(1);
  await libraryTrigger.click();
  const deleteImport = libraryDialog.getByRole('button', { name: 'Delete quarter-note-reference.mid' });
  await deleteImport.click();
  const deleteDialog = page.getByRole('alertdialog', { name: 'Delete MIDI file?' });
  await expect(deleteDialog).toBeVisible();
  await expect(deleteDialog).toContainText('quarter-note-reference.mid');
  await expect(deleteDialog.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await deleteDialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(deleteDialog).toHaveCount(0);
  await expect(deleteImport).toBeFocused();
  await expect(libraryDialog.locator('.personal-library-card .library-load')).toContainText(
    'quarter-note-reference.mid',
  );
  await deleteImport.click();
  await expect(deleteDialog).toBeVisible();
  await expect(deleteDialog.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(deleteDialog).toHaveCount(0);
  await expect(deleteImport).toBeFocused();
  await deleteImport.click();
  await expect(deleteDialog).toBeVisible();
  await deleteDialog.getByRole('button', { name: 'Delete file' }).click();
  await expandLibraryFilters(page);
  await libraryDialog.getByLabel('Exercise source').selectOption('Your imports');
  await expect(libraryDialog.getByText('No personal imports yet')).toBeVisible();
  await expect(libraryTrigger).toContainText(String(BUILTIN_EXERCISE_COUNT));
  await libraryDialog.getByRole('button', { name: 'Close exercise library' }).click();

  const chooserPromise = page.waitForEvent('filechooser');
  await libraryTrigger.click();
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await expect(libraryDialog).toBeVisible();
  const chooser = await chooserPromise;
  await chooser.setFiles({ name: 'broken.mid', mimeType: 'audio/midi', buffer: Buffer.from('not-midi') });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.error-row')).toContainText(/malformed|truncated/i);
});

test('competing bundled loads deliver only the newest callback', async ({ page }) => {
  await page.goto('/');
  const calls = await page.evaluate(async () => {
    type Deferred = { resolve: (response: Response) => void; reject: (error: Error) => void };
    const deferred = new Map<string, Deferred>();
    const originalFetch = window.fetch;
    window.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (!url.includes('deferred-')) return originalFetch(input, init);
      return new Promise<Response>((resolve, reject) => deferred.set(url, { resolve, reject }));
    }) as typeof window.fetch;
    const calls: Array<Record<string, unknown>> = [];
    const record =
      (label: string) =>
      (bytes: Uint8Array, name: string, error: string, saveToLibrary?: boolean, builtinId?: string) =>
        calls.push({
          label,
          bytes: Array.from(bytes),
          name,
          error,
          saveToLibrary: saveToLibrary ?? null,
          builtinId: builtinId ?? null,
        });
    try {
      const older = (window as any).rudiment.loadBundled(
        '/deferred-older.mid',
        record('older'),
        true,
        'Older name',
        'older-id',
      );
      const newer = (window as any).rudiment.loadBundled(
        '/deferred-newer.mid',
        record('newer'),
        true,
        'Newer name',
        'newer-id',
      );
      deferred.get('/deferred-newer.mid')!.resolve(new Response(new Uint8Array([3, 2, 1])));
      await newer;
      deferred.get('/deferred-older.mid')!.resolve(new Response(new Uint8Array([9, 9])));
      await older;
      return calls;
    } finally {
      window.fetch = originalFetch;
    }
  });
  // Every competing display load shares one generation: the superseded older
  // response must not call back at all, while the newest keeps its exact
  // bytes, display name, built-in ID and save flag.
  expect(calls).toEqual([
    { label: 'newer', bytes: [3, 2, 1], name: 'Newer name', error: '', saveToLibrary: true, builtinId: 'newer-id' },
  ]);
});

test('an obsolete bundled load rejection is not reported after a newer load', async ({ page }) => {
  await page.goto('/');
  const calls = await page.evaluate(async () => {
    type Deferred = { resolve: (response: Response) => void; reject: (error: Error) => void };
    const deferred = new Map<string, Deferred>();
    const originalFetch = window.fetch;
    window.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (!url.includes('deferred-')) return originalFetch(input, init);
      return new Promise<Response>((resolve, reject) => deferred.set(url, { resolve, reject }));
    }) as typeof window.fetch;
    const calls: Array<Record<string, unknown>> = [];
    const record =
      (label: string) =>
      (bytes: Uint8Array, name: string, error: string, saveToLibrary?: boolean, builtinId?: string) =>
        calls.push({
          label,
          bytes: Array.from(bytes),
          name,
          error,
          saveToLibrary: saveToLibrary ?? null,
          builtinId: builtinId ?? null,
        });
    try {
      const older = (window as any).rudiment.loadBundled(
        '/deferred-rejected.mid',
        record('older'),
        false,
        'Older name',
        'older-id',
      );
      const newer = (window as any).rudiment.loadBundled(
        '/deferred-resolved.mid',
        record('newer'),
        false,
        'Newer name',
        'newer-id',
      );
      deferred.get('/deferred-resolved.mid')!.resolve(new Response(new Uint8Array([7])));
      await newer;
      deferred.get('/deferred-rejected.mid')!.reject(new Error('network down'));
      await older;
      return calls;
    } finally {
      window.fetch = originalFetch;
    }
  });
  expect(calls).toEqual([
    { label: 'newer', bytes: [7], name: 'Newer name', error: '', saveToLibrary: false, builtinId: 'newer-id' },
  ]);
});

test('MIDI file picker and drop preflight use the parser size boundary before reading', async ({ page }) => {
  await page.addInitScript(() => {
    const read = File.prototype.arrayBuffer;
    (window as any).__midiFileReads = [];
    File.prototype.arrayBuffer = function () {
      (window as any).__midiFileReads.push(this.name);
      return read.call(this);
    };
  });
  await page.goto('/');
  await page.getByRole('button', { name: /Exercise library/ }).click();
  await page.locator('.bundled-entry .library-load').filter({ hasText: 'Single Paradiddle - startup' }).click();
  await expect(page.locator('.score-note')).toHaveCount(32);
  const chooserPromise = page.waitForEvent('filechooser');
  await page.getByRole('button', { name: /Exercise library/ }).click();
  await page.getByRole('dialog', { name: 'Exercise library' }).getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooserPromise
  ).setFiles({ name: 'large-picker.mid', mimeType: 'audio/midi', buffer: Buffer.alloc(8 * 1024 * 1024 + 1) });
  await expect(page.locator('.error-row')).toContainText('Files larger than 8 MB are not supported.');
  expect(await page.evaluate(() => (window as any).__midiFileReads)).toEqual([]);

  const dropFile = async (size: number, name: string) =>
    page.locator('#score-card').evaluate(
      (element, file) => {
        const transfer = new DataTransfer();
        transfer.items.add(new File([new Uint8Array(file.size)], file.name, { type: 'audio/midi' }));
        element.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: transfer }));
      },
      { size, name },
    );
  await dropFile(8 * 1024 * 1024, 'at-limit.mid');
  await expect(page.locator('.error-row')).toContainText(/malformed|truncated/i);
  expect(await page.evaluate(() => (window as any).__midiFileReads)).toEqual(['at-limit.mid']);
  await dropFile(8 * 1024 * 1024 + 1, 'large-drop.mid');
  await expect(page.locator('.error-row')).toContainText('Files larger than 8 MB are not supported.');
  expect(await page.evaluate(() => (window as any).__midiFileReads)).toEqual(['at-limit.mid']);
  await expect(page.locator('.score-note')).toHaveCount(32);
});

test('score popovers stay inside the viewport and footer controls remain compact', async ({ page }) => {
  for (const viewport of [
    { width: 1280, height: 720 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    await page.goto('/');

    await page.getByRole('button', { name: /Exercise library/ }).click();
    const currentFile = page.getByLabel('Current file information');
    await expect(currentFile).toBeVisible();
    expect(
      await currentFile.evaluate((element) => {
        const rect = element.getBoundingClientRect();
        return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
      }),
    ).toBe(true);
    await page.getByRole('button', { name: 'Close exercise library' }).click();

    await page.getByLabel('Select bars').click();
    await expect(page.locator('#bar-selection-popover')).toBeVisible();
    await page.getByLabel('Bar 2', { exact: true }).check();
    await page.getByLabel('Bar 3', { exact: true }).check();
    await expect(page.locator('#bar-selection-popover')).toBeVisible();
    await expect(page.locator('.score-measure-number.selected-bar-number')).toHaveCount(2);
    expect(
      await page.locator('#bar-selection-popover').evaluate((element) => {
        const rect = element.getBoundingClientRect();
        return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
      }),
    ).toBe(true);
    await expect(page.locator('.practice-toolbar')).toHaveCount(0);
    await expect(page.locator('.mode-segment')).toHaveCount(0);

    await page.getByLabel('Close bar selection').click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.keyboard.press('Escape');
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.locator('#notation').click({ position: { x: 12, y: 12 } });
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.getByLabel('Select bars').click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.getByRole('button', { name: 'Open settings' }).click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByRole('button', { name: 'Close settings' }).first().click();
    await page.getByLabel('Select bars').click();
    await page.getByRole('button', { name: 'All bars' }).click();
    await page.getByLabel('Close bar selection').click();
    await expect(page.locator('.start-button')).toContainText('Start performance');
  }
});

test('metronome and bar popovers share dismissal and persisted settings', async ({ page }) => {
  for (const viewport of [
    { width: 1280, height: 720 },
    { width: 320, height: 568 },
    { width: 844, height: 390 },
  ]) {
    await page.setViewportSize(viewport);
    await page.goto('/');
    const trigger = page.locator('#visual-metronome');
    const popup = page.locator('#metronome-popover');
    await trigger.click();
    await expect(trigger).toHaveAttribute('aria-expanded', 'true');
    await expect(popup).toBeVisible();
    expect(
      await popup.evaluate((element) => ({
        overflow: element.scrollHeight - element.clientHeight,
        horizontalOverflow: element.scrollWidth - element.clientWidth,
      })),
    ).toEqual({ overflow: 0, horizontalOverflow: 0 });
    for (const control of ['Tempo in BPM', 'Count-in', 'Subdivision', 'Click timbre', 'Metronome volume']) {
      expect(
        await popup.getByLabel(control).evaluate((element) => {
          const bounds = element.getBoundingClientRect();
          const panel = element.closest('#metronome-popover')!.getBoundingClientRect();
          return (
            bounds.top >= panel.top &&
            bounds.bottom <= panel.bottom &&
            bounds.left >= panel.left &&
            bounds.right <= panel.right
          );
        }),
        `${control} is clipped at ${viewport.width}x${viewport.height}`,
      ).toBe(true);
    }
    const bounds = await popup.evaluate((element) => {
      const rect = element.getBoundingClientRect();
      return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
    });
    expect(bounds.left, JSON.stringify({ viewport, bounds })).toBeGreaterThanOrEqual(0);
    expect(bounds.right, JSON.stringify({ viewport, bounds })).toBeLessThanOrEqual(viewport.width);
    expect(bounds.top, JSON.stringify({ viewport, bounds })).toBeGreaterThanOrEqual(0);
    expect(bounds.bottom, JSON.stringify({ viewport, bounds })).toBeLessThanOrEqual(viewport.height);
    await popup.getByLabel('Tempo in BPM').fill('136');
    await popup.getByLabel('Count-in').selectOption('2');
    await popup.getByLabel('Subdivision').selectOption('2');
    await popup.getByLabel('Click timbre').selectOption('cowbell');
    await expect(popup).toBeVisible();
    await page.getByLabel('Select bars').click();
    await expect(popup).toBeHidden();
    await expect(page.locator('#bar-selection-popover')).toBeVisible();
    await trigger.click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.keyboard.press('Escape');
    await expect(popup).toBeHidden();
    await expect(trigger).toBeFocused();
    await trigger.click();
    await trigger.click();
    await expect(popup).toBeHidden();
    await trigger.click();
    await expect(popup).toBeVisible();
    await expect(popup.getByLabel('Tempo in BPM')).toHaveValue('136');
    await expect(popup.getByLabel('Count-in')).toHaveValue('2');
    await expect(popup.getByLabel('Subdivision')).toHaveValue('2');
    await expect(popup.getByLabel('Click timbre')).toHaveValue('cowbell');
    await popup.getByLabel('Tempo in BPM').fill('147');
    await popup.getByLabel('Count-in').selectOption('0');
    await popup.getByLabel('Subdivision').selectOption('6');
    await popup.getByLabel('Click timbre').selectOption('crisp');
    await page.getByLabel('Close metronome settings').click();
    await trigger.click();
    await expect(popup.getByLabel('Tempo in BPM')).toHaveValue('147');
    await expect(popup.getByLabel('Count-in')).toHaveValue('0');
    await expect(popup.getByLabel('Subdivision')).toHaveValue('6');
    await expect(popup.getByLabel('Click timbre')).toHaveValue('crisp');
    await page.getByLabel('Close metronome settings').click();
    await expect(trigger).toBeFocused();
    await page.getByRole('button', { name: /Exercise library/ }).click();
    await expect(page.getByRole('dialog', { name: 'Exercise library' })).toBeVisible();
    await expect(popup).toBeHidden();
    await page.getByRole('button', { name: 'Close exercise library' }).click();
    await expect(page.getByRole('button', { name: /Exercise library/ })).toBeFocused();
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            new Promise<number | undefined>((resolve, reject) => {
              const request = indexedDB.open('rudiment');
              request.onerror = () => reject(request.error);
              request.onsuccess = () => {
                const get = request.result.transaction('settings').objectStore('settings').get('app');
                get.onerror = () => reject(get.error);
                get.onsuccess = () => resolve(get.result?.value?.bpm);
              };
            }),
        ),
      )
      .toBe(147);
    await page.reload();
    await trigger.click();
    await expect(popup.getByLabel('Tempo in BPM')).toHaveValue('147');
    await expect(popup.getByLabel('Count-in')).toHaveValue('0');
    await expect(popup.getByLabel('Subdivision')).toHaveValue('6');
    await expect(popup.getByLabel('Click timbre')).toHaveValue('crisp');
  }
});

test('metronome controls remain visible without scrolling at 200% zoom', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto('/');
  await page.evaluate(() => {
    document.documentElement.style.zoom = '200%';
  });
  await page.locator('#visual-metronome').click();
  const popup = page.locator('#metronome-popover');
  await expect.poll(() => popup.evaluate((element) => element.getBoundingClientRect().bottom)).toBeLessThanOrEqual(720);
  const geometry = await popup.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    return {
      left: rect.left,
      right: rect.right,
      top: rect.top,
      bottom: rect.bottom,
      overflow: element.scrollHeight - element.clientHeight,
      horizontalOverflow: element.scrollWidth - element.clientWidth,
    };
  });
  expect(geometry.left).toBeGreaterThanOrEqual(0);
  expect(geometry.right).toBeLessThanOrEqual(1280);
  expect(geometry.top).toBeGreaterThanOrEqual(0);
  expect(geometry.bottom).toBeLessThanOrEqual(720);
  expect(geometry.overflow).toBe(0);
  expect(geometry.horizontalOverflow).toBe(0);
  for (const control of ['Tempo in BPM', 'Count-in', 'Subdivision', 'Click timbre', 'Metronome volume']) {
    await expect(popup.getByLabel(control)).toBeInViewport();
  }
});

test('metronome preview errors remain visible without scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 568 });
  await page.route('**/audio/cowbell-accent.wav', (route) => route.abort());
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popup = page.locator('#metronome-popover');
  await popup.getByLabel('Click timbre').selectOption('cowbell');
  await popup.getByRole('button', { name: 'Preview' }).click();
  await expect(popup.locator('.metronome-preview-error')).toContainText('Metronome preview failed');
  await expect
    .poll(() =>
      popup.evaluate((element) => {
        const rect = element.getBoundingClientRect();
        return rect.top >= 0 && rect.bottom <= innerHeight && element.scrollHeight === element.clientHeight;
      }),
    )
    .toBe(true);
});

test('a large personal Exercise library scrolls in one list without pagination', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(async () => {
    const bytes = Array.from(
      new Uint8Array(await (await fetch('public/exercises/quarter-note-reference.mid')).arrayBuffer()),
    );
    const database = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('rudiment');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    await new Promise<void>((resolve, reject) => {
      const transaction = database.transaction('imports', 'readwrite');
      const store = transaction.objectStore('imports');
      for (let index = 1; index <= 13; index += 1) {
        store.put({ hash: `pagination-${index}`, name: `Exercise ${String(index).padStart(2, '0')}.mid`, bytes });
      }
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
    });
    database.close();
  });
  await page.reload();
  await page.getByRole('button', { name: /Exercise library/ }).click();
  const dialog = page.getByRole('dialog', { name: 'Exercise library' });
  await expandLibraryFilters(page);
  await dialog.getByLabel('Exercise source').selectOption('Your imports');
  // Every import renders in the single scrolling list; page controls are gone.
  await expect(dialog.locator('.personal-library-card')).toHaveCount(13);
  await expect(dialog.getByText(/Page \d+ of/)).toHaveCount(0);
  const list = dialog.locator('.library-page');
  await expect(list).toContainText('Exercise 13.mid');
  const body = dialog.locator('#midi-library-body');
  await expect.poll(() => body.evaluate((element) => element.scrollHeight > element.clientHeight)).toBe(true);
});

test('restoring the last MIDI exercise preserves the saved practice tempo', async ({ page }) => {
  await page.goto('/');
  const chooserPromise = page.waitForEvent('filechooser');
  await page.getByRole('button', { name: /Exercise library/ }).click();
  const libraryDialog = page.getByRole('dialog', { name: 'Exercise library' });
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await expect(libraryDialog).toBeVisible();
  await (await chooserPromise).setFiles('web/public/exercises/quarter-note-reference.mid');
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await setTempo(page, '137');
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          new Promise<number | undefined>((resolve, reject) => {
            const request = indexedDB.open('rudiment');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
              const get = request.result.transaction('settings').objectStore('settings').get('app');
              get.onerror = () => reject(get.error);
              get.onsuccess = () => resolve(get.result?.value?.bpm);
            };
          }),
      ),
    )
    .toBe(137);
  await page.reload();
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('137');
});
