import { expect, onboardingTest } from './fixtures';
import type { Page } from '@playwright/test';

// Issue 764: arrival with several profiles must be blank until the player
// registry and initial MIDI state have loaded, then show the who's-playing
// modal with no exercise content visible underneath until a player is selected.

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
            if (seed.registry?.multiUser) {
              localStorage.setItem(
                'rudiment-profiles',
                JSON.stringify({ multiUser: true, profiles: seed.registry.profiles }),
              );
            }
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

// Once a player is active its own onboarding preference applies, so opt out
// for every seeded profile before asserting the workspace is usable.
async function skipOnboardingForProfiles(page: Page, ids: string[]) {
  await page.addInitScript((profileIds) => {
    for (const id of profileIds) localStorage.setItem(`rudiment-profile-${id}:rudiment-onboarding-skipped`, 'true');
  }, ids);
}

// A connected kit that is already configured, so the player picker is the
// first blocking page once the registry has loaded. A delay lets a test order
// MIDI discovery after the registry read.
async function mockReadyMidi(page: Page, delayMs = 0) {
  await page.addInitScript((delay) => {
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
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: async () => {
        if (delay > 0) await new Promise((resolve) => setTimeout(resolve, delay));
        return access;
      },
    });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
  }, delayMs);
}

// Record any visible onboarding, workspace or notation content that appears
// before the player picker is visible.
async function installArrivalProbe(page: Page) {
  await page.addInitScript(() => {
    const probe = { onboardingVisible: false, violations: [] as string[] };
    (window as any).__arrivalProbe = probe;
    const selectors = ['#view-toggle', '.workspace', '.exercise-heading', '#score-card', '.practice-controls'];
    const visible = (element: Element | null) =>
      element !== null && getComputedStyle(element).display !== 'none' && element.getClientRects().length > 0;
    const scan = () => {
      if (visible(document.getElementById('onboarding'))) probe.onboardingVisible = true;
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
    await skipOnboardingForProfiles(page, ['a', 'b']);
    await mockReadyMidi(page);
    await installArrivalProbe(page);
    await page.addInitScript(() => {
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
    expect(await page.evaluate(() => (window as any).__arrivalProbe)).toEqual({
      onboardingVisible: false,
      violations: [],
    });

    // After selection the chosen player's workspace and notation load normally.
    const reload = page.waitForEvent('load');
    await picker.getByRole('button', { name: 'Rowan', exact: true }).click();
    await reload;
    await expect(page.locator('#onboarding')).toBeHidden();
    await expect(page.locator('#profile-picker')).toBeHidden();
    await expect(page.locator('#view-toggle')).toBeVisible();
    await expect(page.locator('#notation svg')).toBeVisible();
  },
);

onboardingTest('arrival stays blank when the registry resolves before MIDI discovery', async ({ page }) => {
  await seedDatabase(page, 'rudiment', { registry });
  await seedDatabase(page, 'rudiment-profile-a', {});
  await seedDatabase(page, 'rudiment-profile-b', {});
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page, 300);
  await installArrivalProbe(page);
  await page.goto('/');

  // The registry resolves first, but arrival stays blank during MIDI
  // discovery and the shared MIDI setup page never flashes before the picker.
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('#profile-picker')).toBeVisible();
  await expect(page.locator('main.app')).toHaveClass(/hidden/);
  expect(await page.locator('#notation svg').count()).toBe(0);
  expect(await page.evaluate(() => (window as any).__arrivalProbe)).toEqual({
    onboardingVisible: false,
    violations: [],
  });
});

onboardingTest(
  'deleting one player in the pending picker keeps the workspace hidden until selection',
  async ({ page }) => {
    await seedDatabase(page, 'rudiment', { registry });
    await seedDatabase(page, 'rudiment-profile-a', {});
    await seedDatabase(page, 'rudiment-profile-b', {});
    await skipOnboardingForProfiles(page, ['a', 'b']);
    await mockReadyMidi(page);
    await page.goto('/');

    const picker = page.locator('#profile-picker');
    await expect(picker).toBeVisible();
    await picker.getByRole('button', { name: 'Rename Sam' }).click();
    await page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true }).click();
    await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
    await expect(page.locator('#profile-dialog')).toBeHidden();
    await expect(picker.getByRole('button', { name: 'Rename Sam' })).toHaveCount(0);

    // One profile remains, but no player has been chosen yet.
    await expect(picker).toBeVisible();
    await expect(page.locator('main.app')).toHaveClass(/hidden/);
    await expect(page.locator('#view-toggle')).toBeHidden();
    expect(await page.locator('#notation svg').count()).toBe(0);

    const reload = page.waitForEvent('load');
    await picker.getByRole('button', { name: 'Rowan', exact: true }).click();
    await reload;
    await expect(page.locator('#view-toggle')).toBeVisible();
    await expect(page.locator('#notation svg')).toBeVisible();
  },
);
