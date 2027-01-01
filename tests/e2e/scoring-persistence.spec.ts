// Split from rudiment.spec.ts by feature area (issue 461).
import { fixedExerciseTest as test, expect, setCountIn } from './fixtures';
import { setTempo } from './rudiment-helpers';

test('a keyboard hit dismisses Statistics without starting practice', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Stats' }).click();
  const stats = page.getByRole('dialog', { name: 'Performance history' });
  await expect(stats).toBeVisible();
  // The dialog moves focus on its next frame; wait for that before simulating
  // focus leaving the modal so a later deferred focus cannot race Space.
  await expect(page.locator('#stats-close')).toBeFocused();
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press('Space');
  await expect(stats).toBeVisible();
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await page.keyboard.press('Shift+Tab');
  await expect
    .poll(() => page.evaluate(() => document.querySelector('#stats-dialog')?.contains(document.activeElement) ?? false))
    .toBe(true);
  await page.keyboard.press('j');
  await expect(stats).toHaveCount(0);
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Stats' })).toBeFocused();
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('demo hits complete through scoring and persist locally', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByLabel('Coach observation').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise((resolve) => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
  });
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).not.toHaveCount(0);
  await expect(resultDialog.getByText('SESSION SAVED · LOCALLY')).toHaveCount(0);
  await expect(resultDialog.getByRole('heading', { name: 'Session Complete' })).toBeVisible();
  await expect(resultDialog.locator('.score-summary-card')).toBeVisible();
  await expect(resultDialog.locator('.new-high-score')).toBeHidden();
  const breakdown = resultDialog.locator('.breakdown-row');
  await expect(breakdown).toHaveCount(5);
  await expect(breakdown.first()).toContainText('/ 32');
  for (const [index, label] of ['Perfect', 'Good', 'Early', 'Late', 'Missed'].entries())
    await expect(breakdown.nth(index).locator('span')).toContainText(label);
  const legendColours = await page
    .locator('.timing-key i')
    .evaluateAll((elements) => elements.map((element) => getComputedStyle(element).backgroundColor));
  const resultColours = await breakdown
    .locator('span i')
    .evaluateAll((elements) => elements.map((element) => getComputedStyle(element).backgroundColor));
  expect(resultColours.slice(0, 4)).toEqual(legendColours.slice(0, 4));
  expect(resultColours[4]).toBe('rgb(255, 112, 104)'); // Contrast-adjusted red on the chart track.
  await expect(resultDialog.locator('.progress-chart')).toBeVisible();
  await expect(resultDialog.locator('.progress-point')).toHaveCount(1);
  await expect(resultDialog.locator('.progress-session-tick')).toHaveCount(1);
  await expect(resultDialog.locator('.progress-session-label')).toHaveCount(0);
  await expect(
    resultDialog.getByText(/Average offset|Mean absolute error|Timing variability|Focus for next time/i),
  ).toHaveCount(0);
  const resultModalLayout = await resultDialog.evaluate((element) => ({
    clientWidth: element.clientWidth,
    scrollWidth: element.scrollWidth,
    overflow: getComputedStyle(element).overflow,
  }));
  expect(resultModalLayout.scrollWidth).toBeLessThanOrEqual(resultModalLayout.clientWidth);
  expect(resultModalLayout.overflow).toBe('hidden');
  const resultCloseChrome = await resultDialog
    .getByRole('button', { name: 'Close session results' })
    .evaluate((element) => {
      const style = getComputedStyle(element);
      return {
        width: style.width,
        height: style.height,
        borderRadius: style.borderRadius,
        background: style.backgroundColor,
        borderColor: style.borderTopColor,
      };
    });
  await expect(resultDialog.getByText('Single Paradiddle · 240 BPM', { exact: true })).toBeVisible();
  await expect(page.locator('.workspace')).toBeVisible();
  const overlayBounds = await page.evaluate(() => {
    const overlay = document.querySelector('.result-backdrop')!.getBoundingClientRect();
    const modal = document.querySelector('.results-modal')!.getBoundingClientRect();
    return {
      viewport: { width: innerWidth, height: innerHeight },
      overlay: { x: overlay.x, y: overlay.y, width: overlay.width, height: overlay.height },
      modal: { x: modal.x, y: modal.y, width: modal.width, height: modal.height },
    };
  });
  expect(overlayBounds.overlay.x).toBe(0);
  expect(overlayBounds.overlay.y).toBe(0);
  expect(overlayBounds.overlay.width).toBe(overlayBounds.viewport.width);
  expect(overlayBounds.overlay.height).toBe(overlayBounds.viewport.height);
  expect(overlayBounds.modal.width).toBeLessThan(overlayBounds.viewport.width);
  expect(overlayBounds.modal.width / overlayBounds.viewport.width).toBeGreaterThanOrEqual(0.75);
  expect(overlayBounds.modal.width).toBeLessThanOrEqual(1200);
  for (const height of [900, 800, 700]) {
    await page.setViewportSize({ width: 1440, height });
    const layout = await resultDialog.evaluate((element) => {
      const modal = element.getBoundingClientRect();
      const header = element.querySelector('.summary-header')!.getBoundingClientRect();
      const content = element.querySelector<HTMLElement>('.summary-content')!;
      const chart = element.querySelector('.progress-chart')!.getBoundingClientRect();
      const card = element.querySelector('.progress-card')!.getBoundingClientRect();
      const actions = element.querySelector('.result-actions')!.getBoundingClientRect();
      return {
        modalTop: modal.top,
        modalBottom: modal.bottom,
        headerTop: header.top,
        contentFits: content.scrollHeight <= content.clientHeight,
        scrollHeight: content.scrollHeight,
        clientHeight: content.clientHeight,
        chartHeight: chart.height,
        chartWidth: chart.width,
        cardWidth: card.width,
        actionsBottom: actions.bottom,
      };
    });
    expect(layout.modalTop).toBeGreaterThanOrEqual(0);
    expect(layout.modalBottom).toBeLessThanOrEqual(height);
    expect(layout.headerTop).toBeGreaterThanOrEqual(layout.modalTop);
    console.log('LAYOUT', JSON.stringify(layout));
    expect(layout.contentFits).toBe(true);
    expect(layout.chartHeight).toBeGreaterThanOrEqual(150);
    expect(layout.chartHeight).toBeLessThanOrEqual(180);
    expect(layout.chartWidth).toBeGreaterThan(layout.cardWidth - 50);
    expect(layout.actionsBottom).toBeLessThan(layout.modalBottom);
  }
  await page.screenshot({ path: 'artifacts/completed-result.png', fullPage: true });
  await page.setViewportSize({ width: 412, height: 915 });
  const narrowResultLayout = await resultDialog.evaluate((element) => ({
    clientWidth: element.clientWidth,
    scrollWidth: element.scrollWidth,
    clientHeight: element.clientHeight,
    scrollHeight: element.scrollHeight,
    rect: element.getBoundingClientRect().toJSON(),
  }));
  expect(narrowResultLayout.scrollWidth).toBeLessThanOrEqual(narrowResultLayout.clientWidth);
  expect(narrowResultLayout.rect.x).toBeGreaterThanOrEqual(5);
  expect(narrowResultLayout.rect.right).toBeLessThanOrEqual(407);
  await expect(resultDialog.getByRole('button', { name: 'Perform again' })).toBeInViewport();
  await page.setViewportSize({ width: 412, height: 600 });
  const shortMobileContent = await resultDialog
    .locator('.summary-content')
    .evaluate((element) => element.scrollHeight > element.clientHeight);
  expect(shortMobileContent).toBe(true);
  await expect(resultDialog.getByRole('button', { name: 'Back to score' })).toBeInViewport();
  await expect(resultDialog.getByRole('button', { name: 'Perform again' })).toBeInViewport();
  await page.setViewportSize({ width: 2168, height: 522 });
  const shallowResultLayout = await resultDialog.evaluate((element) => {
    const modal = element.getBoundingClientRect();
    const header = element.querySelector('.summary-header')!.getBoundingClientRect();
    const content = element.querySelector<HTMLElement>('.summary-content')!;
    const actions = element.querySelector<HTMLElement>('.result-actions')!.getBoundingClientRect();
    return {
      clientHeight: element.clientHeight,
      scrollHeight: element.scrollHeight,
      clientWidth: element.clientWidth,
      scrollWidth: element.scrollWidth,
      contentScrolls: content.scrollHeight > content.clientHeight,
      headerFits: header.top >= modal.top && header.bottom <= modal.bottom,
      actionsFit: actions.top >= modal.top && actions.bottom <= modal.bottom,
    };
  });
  expect(shallowResultLayout.scrollHeight).toBeLessThanOrEqual(shallowResultLayout.clientHeight);
  expect(shallowResultLayout.scrollWidth).toBeLessThanOrEqual(shallowResultLayout.clientWidth);
  expect(shallowResultLayout.contentScrolls).toBe(true);
  expect(shallowResultLayout.headerFits).toBe(true);
  expect(shallowResultLayout.actionsFit).toBe(true);
  await page.setViewportSize({ width: 915, height: 412 });
  const landscapeResultLayout = await resultDialog.evaluate((element) => ({
    clientHeight: element.clientHeight,
    scrollHeight: element.scrollHeight,
    clientWidth: element.clientWidth,
    scrollWidth: element.scrollWidth,
  }));
  expect(landscapeResultLayout.scrollWidth).toBeLessThanOrEqual(landscapeResultLayout.clientWidth);
  await page.setViewportSize({ width: 1440, height: 900 });
  const pageUrl = page.url();
  await resultDialog.getByRole('button', { name: 'Close session results' }).click();
  await expect(page.locator('.result-backdrop')).toBeHidden();
  // The completed attempt's feedback stays on the score for review until the
  // next performance starts.
  await expect(page.locator('.score-note[data-judgement]')).not.toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(page.url()).toBe(pageUrl);
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.workspace')).toBeVisible();
  expect(page.url()).toBe(pageUrl);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Start performance/ })).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.getByRole('button', { name: /Pause/ }).click();
  await page.reload();
  await page.evaluate(() => window.scrollTo(0, 0));

  await page.reload();
  await page.getByRole('button', { name: /Exercise library/ }).click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await expect(library).toBeVisible();
  const libraryCloseChrome = await library
    .getByRole('button', { name: 'Close exercise library' })
    .evaluate((element) => {
      const style = getComputedStyle(element);
      return {
        width: style.width,
        height: style.height,
        borderRadius: style.borderRadius,
        background: style.backgroundColor,
        borderColor: style.borderTopColor,
      };
    });
  expect(resultCloseChrome).toEqual(libraryCloseChrome);
  await library.getByRole('button', { name: 'Close exercise library' }).click();
  await page.getByRole('button', { name: 'Stats' }).click();
  const stats = page.getByRole('dialog', { name: 'Performance history' });
  await expect(stats).toBeVisible();
  await expect(stats).toContainText('1');
  const statsMetrics = stats.locator('.stats-overview article');
  for (const [index, label] of ['PERFECT HITS', 'GOOD HITS', 'EARLY HITS', 'LATE HITS', 'MISSED NOTES'].entries())
    await expect(statsMetrics.nth(index + 3).locator('span')).toHaveText(label);
  await expect(stats.locator('.stats-recent')).toContainText(/\d+ perfect, \d+ good, \d+ early, \d+ late, \d+ missed/);
  await expect(page.getByRole('button', { name: 'Close statistics' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(stats).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Stats' })).toBeFocused();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByText('1 completed performance(s) stored only in this browser.')).toBeVisible();
});

test('progress chart uses persisted scores for the same exercise and tempo', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(
    async () =>
      new Promise<void>((resolve, reject) => {
        const request = indexedDB.open('rudiment');
        request.onupgradeneeded = () => {
          if (!request.result.objectStoreNames.contains('sessions'))
            request.result.createObjectStore('sessions', { keyPath: 'id' });
        };
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const db = request.result,
            transaction = db.transaction('sessions', 'readwrite'),
            store = transaction.objectStore('sessions');
          for (const [index, score] of [42, 58, 67].entries())
            store.put({
              id: `seed-${index}`,
              endedAt: `2026-11-10T18:0${index}:00Z`,
              exerciseId: 'single-paradiddle',
              exerciseTitle: 'Single Paradiddle',
              exerciseHash: 'builtin-paradiddle-v1',
              bpm: 240,
              inputMode: 'demo',
              scoringVersion: 'v5',
              toleranceMs: 60,
              latencyMs: 0,
              summary: {
                score,
                matched: 32,
                expected: 32,
                missed: 0,
                extras: 0,
                wrong_instrument: 0,
                mean_abs_error_ms: 20,
                signed_mean_error_ms: 0,
                timing_consistency_ms: 10,
                scoring_version: 'v5',
                results: [],
              },
              observed: [],
              schemaVersion: 1,
              mode: 'performance',
            });
          transaction.oncomplete = () => resolve();
          transaction.onerror = () => reject(transaction.error);
        };
      }),
  );
  await page.reload();
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise((resolve) => setTimeout(resolve, 165));
    for (let index = 0; index < 32; index++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
  });
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog.locator('.progress-point')).toHaveCount(4);
  await expect(resultDialog.locator('.progress-session-tick')).toHaveCount(4);
  await expect(resultDialog.locator('.progress-session-label')).toHaveCount(0);
  await expect(resultDialog.locator('.progress-line')).toHaveAttribute('points', /\s/);
  await expect(resultDialog.locator('.progress-point.latest')).toHaveCount(1);
  const currentScore = Number(await resultDialog.locator('.summary-score strong').textContent());
  if (currentScore > 67) await expect(resultDialog.locator('.new-high-score')).toBeVisible();
  else await expect(resultDialog.locator('.new-high-score')).toBeHidden();
});

test('an existing version 2 database upgrades to version 5 and keeps its sessions', async ({ page }) => {
  await page.addInitScript(() => {
    const request = indexedDB.open('rudiment', 2);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
      if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
      if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
      if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
    };
    request.onsuccess = () => {
      const db = request.result,
        transaction = db.transaction('sessions', 'readwrite');
      transaction.objectStore('sessions').put({
        id: 'legacy-v2',
        endedAt: '2026-11-10T18:00:00Z',
        exerciseId: 'single-paradiddle',
        exerciseTitle: 'Single Paradiddle',
        exerciseHash: 'builtin-paradiddle-v1',
        bpm: 120,
        inputMode: 'demo',
        scoringVersion: 'v4',
        toleranceMs: 60,
        latencyMs: 0,
        summary: {
          score: 73,
          matched: 32,
          expected: 32,
          missed: 0,
          extras: 0,
          wrong_instrument: 0,
          mean_abs_error_ms: 20,
          signed_mean_error_ms: 0,
          timing_consistency_ms: 10,
          scoring_version: 'v4',
          results: [{ expected_id: 'a' }],
        },
        observed: [{ timestamp_ms: 10 }],
        schemaVersion: 1,
        mode: 'performance',
      });
      transaction.oncomplete = () => db.close();
    };
  });
  await page.goto('/');
  const stored = await page.evaluate(async () => {
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('rudiment');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    const version = db.version,
      stores = Array.from(db.objectStoreNames);
    const sessions = await new Promise<any[]>((resolve, reject) => {
      const request = db.transaction('sessions', 'readonly').objectStore('sessions').getAll();
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    db.close();
    return { version, stores, sessions };
  });
  expect(stored.version).toBe(5);
  expect(stored.stores).toContain('sessionDetails');
  expect(stored.stores).toContain('warmUpSessions');
  expect(stored.stores).toContain('coachLessons');
  const legacy = stored.sessions.find((session) => session.id === 'legacy-v2');
  expect(legacy?.observed).toEqual([{ timestamp_ms: 10 }]);
  expect(legacy?.summary.results).toEqual([{ expected_id: 'a' }]);
  await expect
    .poll(() =>
      page.evaluate(async () =>
        (await (window as any).rudiment.loadSessions()).some(
          (session: any) => session.id === 'legacy-v2' && session.summary.score === 73,
        ),
      ),
    )
    .toBe(true);
});
