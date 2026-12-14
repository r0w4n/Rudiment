import { test, expect, onboardingTest } from './fixtures';
import type { Page } from '@playwright/test';

// Issue 391: local multi-user profiles. Personal data lives in a per-player
// database; MIDI configuration stays installation-wide. These tests seed the
// stores directly so they exercise the startup ordering and isolation rules
// without depending on a long UI setup sequence.

const DB_VERSION = 3;
const STORES = ['sessions', 'sessionDetails', 'settings', 'imports', 'profiles'];

type Seed = {
  settings?: Record<string, unknown>;
  registry?: Record<string, unknown>;
  settingsEntries?: { key: string; value: unknown }[];
  sessions?: Record<string, unknown>[];
  sessionDetails?: Record<string, unknown>[];
  imports?: Record<string, unknown>[];
};

async function seedDatabase(page: Page, name: string, seed: Seed) {
  await page.goto('/__player-profiles-seed');
  await page.evaluate(async ({ name, seed, version, stores }) => {
    await new Promise<void>((resolve, reject) => {
      const request = indexedDB.open(name, version);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('sessionDetails')) db.createObjectStore('sessionDetails', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
        if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
        if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
      };
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const db = request.result;
        const tx = db.transaction(stores, 'readwrite');
        if (seed.settings) tx.objectStore('settings').put({ key: 'app', value: seed.settings });
        if (seed.registry) tx.objectStore('settings').put({ key: 'profileRegistry', value: seed.registry });
        for (const entry of seed.settingsEntries ?? []) tx.objectStore('settings').put(entry);
        for (const record of seed.sessions ?? []) tx.objectStore('sessions').put(record);
        for (const record of seed.sessionDetails ?? []) tx.objectStore('sessionDetails').put(record);
        for (const record of seed.imports ?? []) tx.objectStore('imports').put(record);
        tx.oncomplete = () => { db.close(); resolve(); };
        tx.onerror = () => reject(tx.error);
        tx.onabort = () => reject(tx.error);
      };
    });
  }, { name, seed, version: DB_VERSION, stores: STORES });
}

async function readStore(page: Page, database: string, store: string, key?: string) {
  return page.evaluate(([database, store, key]) => new Promise<unknown>((resolve, reject) => {
    const request = indexedDB.open(database);
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const db = request.result;
      const tx = db.transaction(store, 'readonly');
      const read = key === undefined ? tx.objectStore(store).getAll() : tx.objectStore(store).get(key);
      read.onerror = () => reject(read.error);
      read.onsuccess = () => { db.close(); resolve(read.result); };
    };
  }), [database, store, key] as const);
}

async function readSettings(page: Page, database: string) {
  return (await readStore(page, database, 'settings', 'app')) as { value?: Record<string, unknown> } | undefined;
}

async function currentTempo(page: Page) {
  const popover = page.locator('#metronome-popover');
  if (!(await popover.isVisible())) await page.locator('#visual-metronome').click();
  const value = await popover.getByLabel('Tempo in BPM').inputValue();
  if (await popover.isVisible()) await popover.getByLabel('Close metronome settings').click();
  return value;
}

// Once a profile is active its own onboarding preference applies, so specs
// that drive the workspace after selecting a player opt out for each profile.
async function skipOnboardingForProfiles(page: Page, ids: string[]) {
  await page.addInitScript(profileIds => {
    for (const id of profileIds) localStorage.setItem(`rudiment-profile-${id}:rudiment-onboarding-skipped`, 'true');
  }, ids);
}

// A configured, connected kit. MIDI setup is already resolved, so in
// multi-user mode the player picker must be the first blocking page.
async function mockReadyMidi(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'startup-kit',
      name: 'Startup Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null,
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

const registry = (names: [string, string][]) => ({
  version: 1,
  multiUser: true,
  profiles: names.map(([id, name]) => ({ id, name })),
});

test('existing single-user data migrates into the first profile and MIDI settings stay global', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { bpm: 111, latencyMs: 12, snareNote: 40, metronome: true },
    settingsEntries: [
      { key: 'favourites', value: { builtin: ['rudiment-single-stroke'], personal: [] } },
      { key: 'practiceTime', value: 600000 },
    ],
    sessions: [{ id: 'old-session', endedAt: 1, score: 90 }],
    sessionDetails: [{ id: 'old-session', results: [{ note: 38, deltaMs: 3 }] }],
    imports: [{ hash: 'old-import', name: 'Old.mid', bytes: [1, 2], metadata: {}, schemaVersion: 1 }],
  });
  await page.goto('/');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Enable multi-user' }).click();
  await page.locator('#profile-name-input').fill('Rowan');
  // Enabling migrates and reloads the app as the named player; wait for that
  // navigation explicitly so the following reads cannot race it.
  const reload = page.waitForEvent('load');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Enable', exact: true }).click();
  await reload;
  await expect(page.getByRole('button', { name: 'Open settings' })).toBeVisible();
  await expect.poll(async () => (await readSettings(page, 'rudiment'))?.value?.bpm).toBeUndefined();
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(12);
  expect((await readSettings(page, 'rudiment'))?.value?.snareNote).toBe(40);

  const databases = await page.evaluate(() => indexedDB.databases());
  const profileDb = databases.find(database => database.name?.startsWith('rudiment-profile-'))?.name;
  expect(profileDb).toBeTruthy();
  await expect.poll(async () => (await readSettings(page, profileDb!))?.value?.bpm).toBe(111);
  expect(await readStore(page, profileDb!, 'sessions')).toHaveLength(1);
  expect(await readStore(page, profileDb!, 'sessionDetails')).toHaveLength(1);
  expect(await readStore(page, profileDb!, 'imports')).toHaveLength(1);
  expect(await readStore(page, profileDb!, 'settings', 'favourites')).toEqual({
    key: 'favourites',
    value: { builtin: ['rudiment-single-stroke'], personal: [] },
  });
  expect(await readStore(page, profileDb!, 'settings', 'practiceTime')).toEqual({ key: 'practiceTime', value: 600000 });
  // The handover moves the originals instead of duplicating them, so a later
  // profile deletion cannot leave the migrated player's data behind.
  expect(await readStore(page, 'rudiment', 'sessions')).toHaveLength(0);
  expect(await readStore(page, 'rudiment', 'sessionDetails')).toHaveLength(0);
  expect(await readStore(page, 'rudiment', 'imports')).toHaveLength(0);
  expect(await readStore(page, 'rudiment', 'settings', 'favourites')).toBeUndefined();
  expect(await readStore(page, 'rudiment', 'settings', 'practiceTime')).toBeUndefined();
  expect(await currentTempo(page)).toBe('111');
});

test('deleting a migrated player removes their database and leaves no personal copies behind', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { bpm: 100, latencyMs: 5 },
    settingsEntries: [{ key: 'practiceTime', value: 300000 }],
    sessions: [{ id: 'migrated-session', endedAt: 1, score: 80 }],
  });
  await page.goto('/');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Enable multi-user' }).click();
  await page.locator('#profile-name-input').fill('Rowan');
  const reload = page.waitForEvent('load');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Enable', exact: true }).click();
  await reload;
  await expect(page.getByRole('button', { name: 'Open settings' })).toBeVisible();

  const migrated = (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as
    | { value?: { profiles: { id: string; name: string }[] } }
    | undefined;
  const rowanId = migrated?.value?.profiles.find(profile => profile.name === 'Rowan')?.id;
  expect(rowanId).toBeTruthy();

  // A second player keeps the installation usable after the deletion.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Add player' }).click();
  await page.locator('#profile-name-input').fill('Sam');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Add player', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Rename Sam' })).toBeVisible();

  await page.getByRole('button', { name: 'Delete Rowan' }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
  await expect
    .poll(async () => (await page.evaluate(() => indexedDB.databases())).map(database => database.name))
    .not.toContain(`rudiment-profile-${rowanId}`);

  // Nothing of the migrated player survives in the shared database either.
  expect(await readStore(page, 'rudiment', 'sessions')).toHaveLength(0);
  expect(await readStore(page, 'rudiment', 'settings', 'practiceTime')).toBeUndefined();
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(5);
});

onboardingTest('the player picker is shown before the app on a fresh launch with several profiles', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 7 },
    registry: registry([['a', 'Rowan'], ['b', 'Sam']]),
  });
  await mockReadyMidi(page);
  await page.goto('/');

  // Deliberately unmasked: no legacy single-user onboarding preference exists,
  // so the shared MIDI readiness alone must let the picker through.
  expect(await page.evaluate(() => localStorage.getItem('rudiment-onboarding-skipped'))).toBeNull();
  const picker = page.locator('#profile-picker');
  await expect(picker).toBeVisible();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(picker.getByRole('button', { name: 'Rowan' })).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Sam' })).toBeVisible();
  expect(await page.locator('main.app').evaluate(element => (element as HTMLElement).inert)).toBe(true);
});

onboardingTest('MIDI setup precedes the picker when no kit is ready', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 7 },
    registry: registry([['a', 'Rowan'], ['b', 'Sam']]),
  });
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: () => new Promise(() => {}) });
  });
  await page.goto('/');

  // No usable MIDI input: setup is the first blocking page, and the picker
  // stays hidden behind it.
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('#profile-picker')).toBeHidden();
  // Continuing without MIDI still resolves setup and reveals the picker.
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#profile-picker')).toBeVisible();
  await expect(page.locator('#onboarding')).toBeHidden();
});

test('selecting a player loads only that player data and survives a reload', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 7 },
    registry: registry([['a', 'Rowan'], ['b', 'Sam']]),
  });
  await seedDatabase(page, 'rudiment-profile-b', { settings: { bpm: 144 }, sessions: [{ id: 'sam-session', endedAt: 2, score: 77 }] });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 88 }, sessions: [{ id: 'rowan-session', endedAt: 1, score: 99 }] });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');

  await page.locator('#profile-picker').getByRole('button', { name: 'Sam' }).click();
  await expect.poll(async () => currentTempo(page)).toBe('144');
  expect(await readStore(page, 'rudiment-profile-a', 'sessions')).toHaveLength(1);
  expect(await readStore(page, 'rudiment-profile-b', 'sessions')).toHaveLength(1);

  // A fresh launch asks again, and choosing the same player restores the same
  // persisted data.
  await page.reload();
  await expect(page.locator('#profile-picker')).toBeVisible();
  await page.locator('#profile-picker').getByRole('button', { name: 'Sam' }).click();
  await expect.poll(async () => currentTempo(page)).toBe('144');
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(7);
});

test('switch user returns to the blocking picker and does not attribute the session to the next player', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([['a', 'Rowan'], ['b', 'Sam']]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 90 } });
  await seedDatabase(page, 'rudiment-profile-b', { settings: { bpm: 130 } });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan' }).click();
  await expect.poll(async () => currentTempo(page)).toBe('90');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Switch user' }).click();
  await expect(page.locator('#profile-picker')).toBeVisible();
  await page.locator('#profile-picker').getByRole('button', { name: 'Sam' }).click();
  await expect.poll(async () => currentTempo(page)).toBe('130');
});

test('profiles can be added, renamed and deleted without affecting the others or MIDI settings', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 9 },
    registry: registry([['a', 'Rowan']]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 101 } });
  await skipOnboardingForProfiles(page, ['a']);
  await mockReadyMidi(page);
  await page.goto('/');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Add player' }).click();
  await page.locator('#profile-name-input').fill('Sam');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Add player', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Rename Sam' })).toBeVisible();
  const afterAdd = (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as
    | { value?: { profiles: { id: string; name: string }[] } }
    | undefined;
  const samId = afterAdd?.value?.profiles.find(profile => profile.name === 'Sam')?.id;
  expect(samId).toBeTruthy();

  await page.getByRole('button', { name: 'Rename Sam' }).click();
  await page.locator('#profile-name-input').fill('Sammy');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Save name' }).click();
  await expect(page.getByRole('button', { name: 'Rename Sammy' })).toBeVisible();

  await page.getByRole('button', { name: 'Delete Sammy' }).click();
  await expect(page.locator('#profile-dialog')).toContainText('permanently removes');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
  await expect(page.getByRole('button', { name: 'Rename Sammy' })).toHaveCount(0);

  // Deletion really removed the player's database rather than only hiding it.
  const databases = (await page.evaluate(() => indexedDB.databases())).map(database => database.name);
  expect(databases).not.toContain(`rudiment-profile-${samId}`);
  expect(databases).toContain('rudiment-profile-a');
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(9);
  expect((await readSettings(page, 'rudiment-profile-a'))?.value?.bpm).toBe(101);
});
