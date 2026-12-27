import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';
import { selectLoops, setTempo } from './rudiment-helpers';

// Coach is a transport toggle (issue 138): selecting it is
// independent of playback, and Start then opens an adaptive session. These
// tests cover the toggle, mode persistence across pause/restart, legacy
// persisted settings and the responsive transport.
//
// Observable proxy for "an adaptive session is active": the loop control and
// individual bar checkboxes are disabled only while an adaptive session owns
// the run. Standard performance sessions keep them enabled.

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

const sessionActive = (page: Page) =>
  page.locator('#loop-control-trigger').evaluate((element) => (element as HTMLButtonElement).disabled);

test('transport exposes the Adaptive toggle and settings keeps configuration without the persisted toggle', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Coach' })).toBeVisible();
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Reset toggles auto-reset/ })).toBeVisible();

  await page.getByRole('button', { name: 'Open settings' }).click();
  const dialog = page.locator('#settings-dialog');
  await expect(dialog.getByLabel('Enable adaptive learning')).toHaveCount(0);
  // Adaptive configuration parameters remain available.
  await expect(dialog.getByText(/Failures before slowing/)).toBeVisible();
  await expect(dialog.getByText(/Minimum BPM/)).toBeVisible();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
});

test('a legacy saved adaptive toggle is ignored and Start Performance stays standard', async ({ page }) => {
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
      const db = request.result;
      const tx = db.transaction('settings', 'readwrite');
      tx.objectStore('settings').put({
        key: 'app',
        value: { adaptiveEnabled: true, bpm: 96 },
      });
      tx.oncomplete = () => db.close();
    };
  });
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('96 BPM');

  await disableCountIn(page);
  await expect(page.locator('.settings-drawer.open, #settings-drawer.open')).toHaveCount(0);
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 5_000 }).toBe(false);
  // No adaptive tempo change while the standard session runs.
  await page.waitForTimeout(1_500);
  await expect(page.locator('.visual-metronome-label')).toHaveText('96 BPM');
  await expect(page.locator('.bar-checkboxes input').first()).toBeEnabled();
});

test('the Adaptive toggle engages the adaptive engine and Restart, Pause and Resume keep the mode', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await expect(page.locator('.settings-drawer.open, #settings-drawer.open')).toHaveCount(0);

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);

  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  expect(await sessionActive(page)).toBe(true);
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);

  // Restart keeps the adaptive session mode instead of switching implicitly.
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
});

// Minimal SMF: 8 bars of 4/4 quarter notes (snare, channel 10) at 120 BPM.
function eightBarMidi(): Buffer {
  const ppq = 480;
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const varLen = (value: number): number[] => {
    if (value < 128) return [value];
    const bytes = [value & 0x7f];
    let rest = value >> 7;
    while (rest > 0) {
      bytes.unshift((rest & 0x7f) | 0x80);
      rest >>= 7;
    }
    return bytes;
  };
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  let position = 0;
  for (let bar = 0; bar < 8; bar += 1) {
    for (let note = 0; note < 4; note += 1) {
      const tick = (bar * 4 + note) * ppq;
      track.push(...varLen(Math.max(0, tick - position)), 0x99, 38, 100);
      track.push(...varLen(240), 0x89, 38, 0);
      position = tick + 240;
    }
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

test('leaving an adaptive session via the library keeps the Adaptive toggle for the next Start', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await expect(page.locator('.settings-drawer.open, #settings-drawer.open')).toHaveCount(0);

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);

  // Abandon the session through the MIDI library (a navigation stop path);
  // the toggle is independent of playback, so it stays selected and the next
  // Start opens a fresh adaptive session on the imported exercise.
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name: 'eight-bars.mid', mimeType: 'audio/midi', buffer: eightBarMidi() });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.getByText('eight-bars', { exact: true }).first()).toBeVisible();

  await expect(page.getByRole('button', { name: 'Coach' })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);

  // Switching the toggle off during an active Coach attempt stops and resets
  // it (issue 563) instead of letting it continue uncoached.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveAttribute(
    'aria-pressed',
    'false',
  );
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(await sessionActive(page)).toBe(false);

  // While idle the toggle only changes the setting: it never starts playback.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(await sessionActive(page)).toBe(false);
});

const transportActive = (page: Page) =>
  page.evaluate(() => (window as any).rudiment?.audioDiagnostics?.().activeRun ?? false);

test('toggling Coach during a running attempt stops and resets Performance and Practice', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);

  // A standard Performance attempt: turning Coach on resets it instead of
  // continuing under the changed coaching state.
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await expect(page.locator('.start-button')).toHaveAttribute('aria-label', /^Start practice/);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(await sessionActive(page)).toBe(false);
  await expect.poll(() => transportActive(page)).toBe(false);
  await expect(page.locator('#result-dialog')).not.toBeVisible();

  // Explicit Start opens a fresh Coach session; turning Coach off resets it.
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveAttribute(
    'aria-pressed',
    'false',
  );
  await expect(page.locator('.start-button')).toHaveAttribute(
    'aria-label',
    /^Start performance/,
  );
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(await sessionActive(page)).toBe(false);
  await expect.poll(() => transportActive(page)).toBe(false);

  // Practice mode (a multi-loop selection) resets on the same toggle too.
  await selectLoops(page, '2');
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.start-button')).toHaveAttribute('aria-label', /^Start practice/);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(await sessionActive(page)).toBe(false);
  await expect.poll(() => transportActive(page)).toBe(false);

  // The next explicit Start is a fresh attempt using the new Coach setting,
  // with the normal count-in behaviour.
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
});

test('toggling Coach during count-in or a paused attempt stops and resets it', async ({
  page,
}) => {
  await page.goto('/');
  // A slow tempo and a two-bar count-in leave plenty of time to observe the
  // count-in phase deterministically.
  await setTempo(page, '60');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  const currentBeat = () =>
    page.evaluate(() => (window as any).rudiment.currentAudioBeat() as number);

  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(currentBeat, { timeout: 5_000 }).toBeLessThan(-1);
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.start-button')).toHaveAttribute('aria-label', /^Start practice/);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(await sessionActive(page)).toBe(false);
  await expect.poll(() => transportActive(page)).toBe(false);

  // The same reset applies to a paused attempt.
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(currentBeat, { timeout: 5_000 }).toBeLessThan(-1);
  await expect.poll(currentBeat, { timeout: 20_000 }).toBeGreaterThanOrEqual(0);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  expect(await sessionActive(page)).toBe(true);
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveAttribute(
    'aria-pressed',
    'false',
  );
  await expect(page.locator('.start-button')).toHaveAttribute(
    'aria-label',
    /^Start performance/,
  );
  await expect(page.getByRole('button', { name: /Pause|Resume/ })).toHaveCount(0);
  expect(await sessionActive(page)).toBe(false);
  await expect.poll(() => transportActive(page)).toBe(false);
});

test('transport stays reachable and unclipped across viewports and notation themes', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Coach' })).toBeVisible();
  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'tablet-landscape', width: 915, height: 412 },
    { name: 'phone-landscape', width: 844, height: 390 },
    { name: 'tablet-portrait', width: 768, height: 1024 },
    { name: 'phone-portrait', width: 390, height: 844 },
  ];
  for (const theme of ['light', 'dark']) {
    for (const size of viewports) {
      await page.setViewportSize({ width: size.width, height: size.height });
      const layout = await page.evaluate(() => {
        const transport = document.querySelector('.transport')!.getBoundingClientRect();
        const adaptive = document.querySelector('.adaptive-button')!.getBoundingClientRect();
        return {
          transportBottom: transport.bottom,
          transportRight: transport.right,
          adaptive: { width: adaptive.width, height: adaptive.height, right: adaptive.right },
          scrollWidth: document.documentElement.scrollWidth,
          innerWidth: window.innerWidth,
        };
      });
      expect(layout.transportBottom, `${theme} ${size.name}: transport fully on screen`).toBeLessThanOrEqual(
        size.height,
      );
      expect(layout.transportRight, `${theme} ${size.name}: no horizontal overflow`).toBeLessThanOrEqual(
        size.width + 1,
      );
      expect(layout.scrollWidth, `${theme} ${size.name}: document does not overflow`).toBeLessThanOrEqual(
        size.width + 1,
      );
      expect(layout.adaptive.width, `${theme} ${size.name}: adaptive button has width`).toBeGreaterThan(50);
      expect(layout.adaptive.height, `${theme} ${size.name}: adaptive button has height`).toBeGreaterThan(30);
      expect(layout.adaptive.right, `${theme} ${size.name}: adaptive button visible`).toBeLessThanOrEqual(
        size.width + 1,
      );
      await expect(page.getByRole('button', { name: 'Coach' })).toBeVisible();
      if (size.name === 'desktop') {
        if (theme === 'light') {
          // Switch the only themed surface (the notation) to light, reload-free.
          await page.getByRole('button', { name: 'Open settings' }).click();
          await page.locator('#settings-dialog').getByLabel('Dark notation').uncheck();
          await page.getByRole('button', { name: 'Close settings' }).first().click();
        } else {
          await page.getByRole('button', { name: 'Open settings' }).click();
          await page.locator('#settings-dialog').getByLabel('Dark notation').check();
          await page.getByRole('button', { name: 'Close settings' }).first().click();
        }
      }
    }
  }
});
