import { test, expect, onboardingTest } from './fixtures';
import type { Page } from '@playwright/test';

// Issue 764: arrival with several profiles must be blank until the player
// registry has loaded, then show the who's-playing modal with no exercise
// content visible underneath until a player is selected.

const DB_VERSION = 5;
const STORES = ['sessions', 'sessionDetails', 'settings', 'imports', 'profiles', 'warmUpSessions'];

async function seedDatabase(page: Page, name: string, seed: { registry?: Record<string, unknown> }) {
  await page.goto('/__player-profiles-seed');
  await page.evaluate(
    async ({ name, seed, version, stores }) => {
      await new Promise<void>((resolve, reject) => {
        const request = indexedDB.open(name, version);
        request.onupgradeneeded = () => {
          const db = request.result;
          if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
          if (!db.objectStoreNames.contains('sessionDetails'))
            db.createObjectStore('sessionDetails', { keyPath: 'id' });
          if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
          if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
          if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
          if (!db.objectStoreNames.contains('warmUpSessions'))
            db.createObjectStore('warmUpSessions', { keyPath: 'id' });
          const lessons = db.objectStoreNames.contains('coachLessons')
            ? request.transaction!.objectStore('coachLessons')
            : db.createObjectStore('coachLessons', { keyPath: 'lesson_id' });
          if (!lessons.indexNames.contains('completed_at_ms'))
            lessons.createIndex('completed_at_ms', 'completed_at_ms');
          if (!lessons.indexNames.contains('attempt_id'))
            lessons.createIndex('attempt_id', 'attempt_id', { unique: true });
        };
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const db = request.result;
          const tx = db.transaction(stores, 'readwrite');
          if (seed.registry) tx.objectStore('settings').put({ key: 'profileRegistry', value: seed.registry });
          tx.oncomplete = () => {
            db.close();
            resolve();
          };
          tx.onerror = () => reject(tx.error);
          tx.onabort = () => reject(tx.error);
        };
      });
    },
    { name, seed, version: DB_VERSION, stores: STORES },
  );
}

// A connected kit that is already configured, so the player picker is the
// first blocking page once the registry has loaded.
async function mockReadyMidi(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'startup-kit',
      name: 'Startup Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as null | ((event: unknown) => void),
      onstatechange: null,
      open: async () => input,
      close: async () => input,
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
    };
    localStorage.setItem('rudiment-midi-input', 'startup-kit');
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
  });
}

const registry = {
  version: 1,
  multiUser: true,
  profiles: [
    { id: 'a', name: 'Rowan' },
    { id: 'b', name: 'Sam' },
  ],
};

onboardingTest(
  'arrival stays blank before the player picker and shows no exercise content until selection',
  async ({ page }) => {
    await seedDatabase(page, 'rudiment', { registry });
    await seedDatabase(page, 'rudiment-profile-a', {});
    await seedDatabase(page, 'rudiment-profile-b', {});
    await mockReadyMidi(page);
    await page.addInitScript(() => {
      const probe = { violations: [] as string[] };
      (window as any).__arrivalProbe = probe;
      // Delay the registry read so the pre-selection arrival state is observable.
      let rudiment: any;
      Object.defineProperty(window, 'rudiment', {
        configurable: true,
        get: () => rudiment,
        set: (next) => {
          const load = next.loadProfileRegistry.bind(next);
          next.loadProfileRegistry = async () => {
            await new Promise((resolve) => setTimeout(resolve, 300));
            return load();
          };
          rudiment = next;
        },
      });
      // Record any visible workspace or notation content that appears before the picker.
      const selectors = ['#view-toggle', '.workspace', '.exercise-heading', '#score-card', '.practice-controls'];
      const visible = (element: Element | null) =>
        element !== null && getComputedStyle(element).display !== 'none' && element.getClientRects().length > 0;
      const scan = () => {
        const picker = document.getElementById('profile-picker');
        if (visible(picker)) return;
        if (document.querySelector('#notation svg') !== null) probe.violations.push('#notation svg');
        for (const selector of selectors) {
          if (visible(document.querySelector(selector))) probe.violations.push(selector);
        }
      };
      new MutationObserver(scan).observe(document, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ['class'],
      });
    });
    await page.goto('/');

    // While the delayed registry resolves, arrival is blank: no workspace or
    // notation is visible and no exercise notation has been rendered.
    await expect(page.locator('#notation svg')).toHaveCount(0);
    const picker = page.locator('#profile-picker');
    await expect(picker).toBeVisible();
    await expect(page.locator('main.app')).toHaveClass(/hidden/);
    await expect(page.locator('#view-toggle')).toBeHidden();
    await expect(page.locator('.exercise-heading')).toBeHidden();
    expect(await page.locator('#notation svg').count()).toBe(0);
    expect(await page.evaluate(() => (window as any).__arrivalProbe.violations)).toEqual([]);

    // After selection the chosen player's workspace and notation load normally.
    const reload = page.waitForEvent('load');
    await picker.getByRole('button', { name: 'Rowan', exact: true }).click();
    await reload;
    await expect(page.locator('#view-toggle')).toBeVisible();
    await expect(page.locator('#notation svg')).toBeVisible();
  },
);
