import { fixedExerciseTest as test, expect, onboardingTest } from './fixtures';
import type { Page } from '@playwright/test';

// Issue 391: local multi-user profiles. Personal data lives in a per-player
// database; MIDI configuration stays installation-wide. These tests seed the
// stores directly so they exercise the startup ordering and isolation rules
// without depending on a long UI setup sequence.

const DB_VERSION = 5;
const STORES = ['sessions', 'sessionDetails', 'settings', 'imports', 'profiles', 'warmUpSessions'];

type Seed = {
  settings?: Record<string, unknown>;
  registry?: Record<string, unknown>;
  settingsEntries?: { key: string; value: unknown }[];
  sessions?: Record<string, unknown>[];
  sessionDetails?: Record<string, unknown>[];
  imports?: Record<string, unknown>[];
  warmUpSessions?: Record<string, unknown>[];
};

async function seedDatabase(page: Page, name: string, seed: Seed) {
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
          // DB version 5 adds the compact Coach lesson store; seed the full
          // schema so the first-player migration can copy every store.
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
          if (seed.settings) tx.objectStore('settings').put({ key: 'app', value: seed.settings });
          if (seed.registry) tx.objectStore('settings').put({ key: 'profileRegistry', value: seed.registry });
          for (const entry of seed.settingsEntries ?? []) tx.objectStore('settings').put(entry);
          for (const record of seed.sessions ?? []) tx.objectStore('sessions').put(record);
          for (const record of seed.sessionDetails ?? []) tx.objectStore('sessionDetails').put(record);
          for (const record of seed.imports ?? []) tx.objectStore('imports').put(record);
          for (const record of seed.warmUpSessions ?? []) tx.objectStore('warmUpSessions').put(record);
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

async function readStore(page: Page, database: string, store: string, key?: string) {
  return page.evaluate(
    ([database, store, key]) =>
      new Promise<unknown>((resolve, reject) => {
        const request = indexedDB.open(database);
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const db = request.result;
          const tx = db.transaction(store, 'readonly');
          const read = key === undefined ? tx.objectStore(store).getAll() : tx.objectStore(store).get(key);
          read.onerror = () => reject(read.error);
          read.onsuccess = () => {
            db.close();
            resolve(read.result);
          };
        };
      }),
    [database, store, key] as const,
  );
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

function c10PerformanceRecord(id: string, missed: number) {
  const expected = 32;
  return {
    id,
    endedAt: new Date(Date.now() - 60_000).toISOString(),
    exerciseId: 'single-paradiddle',
    exerciseTitle: 'Single Paradiddle',
    exerciseHash: 'bfe7cb6da2132783fbad28a45a43aaaa392dd914c7e3d6ee11756db811bb5f49',
    bpm: 60,
    inputMode: 'midi',
    scoringVersion: 'v5',
    toleranceMs: 60,
    latencyMs: 0,
    summary: {
      score: 90,
      matched: expected - missed,
      expected,
      missed,
      extras: 0,
      wrong_instrument: 0,
      mean_abs_error_ms: 20,
      signed_mean_error_ms: -8,
      timing_consistency_ms: 10,
      scoring_version: 'v5',
      results: [],
    },
    observed: Array.from({ length: expected - missed }, () => ({
      timestamp_ms: 1000,
      instrument: 'snare',
      velocity: 100,
      source: 'midi',
      raw_note: 38,
      raw_channel: 9,
    })),
    schemaVersion: 2,
    mode: 'performance',
  };
}

// Once a profile is active its own onboarding preference applies, so specs
// that drive the workspace after selecting a player opt out for each profile.
async function skipOnboardingForProfiles(page: Page, ids: string[]) {
  await page.addInitScript((profileIds) => {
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
      onmidimessage: null as null | ((event: unknown) => void),
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      dispatch: (data: number[]) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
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
    Object.assign(window, { __startupMidiInput: input });
  });
}

const registry = (names: [string, string][]) => ({
  version: 1,
  multiUser: true,
  profiles: names.map(([id, name]) => ({ id, name })),
});

// Issue #630: after migration the base database holds only shared MIDI
// configuration, in either of two legitimate shapes. Migration commits the
// sparse global record carved out of the single-user settings, while a
// settings save issued after the handover may write the populated record of
// normalised global defaults. The contract is therefore checked key by key
// against this independent allowlist instead of by an exact object
// comparison, which rejected the populated shape under load.
const GLOBAL_SETTING_KEYS = ['latencyMs', 'onTimeMs', 'excellentMs', 'snareNote', 'snareChannel', 'midiBindings'];

function expectSharedSettingsRecord(value: Record<string, unknown> | undefined, latencyMs: unknown) {
  expect(value, 'the shared settings record must exist').toBeTruthy();
  const unexpected = Object.keys(value!).filter((key) => !GLOBAL_SETTING_KEYS.includes(key));
  // A whole-object diff would bury the offending keys; name them instead.
  expect(unexpected, 'personal or unknown keys leaked into the shared settings record').toEqual([]);
  expect(value!.latencyMs, 'the shared latency calibration must survive migration').toBe(latencyMs);
}

// The positive and negative controls for expectSharedSettingsRecord. The
// populated fixture is the record captured from the flaky run in #630, which
// the previous exact comparison `toEqual({ latencyMs: 6 })` rejected even
// though every key in it is a shared setting.
test('the shared-settings check accepts only global records', () => {
  const sparse = { latencyMs: 6 };
  const populated = {
    latencyMs: 6,
    excellentMs: 20,
    onTimeMs: 60,
    snareChannel: 10,
    snareNote: 38,
    midiBindings: [
      { instrument: 'kick', note: 36, channel: 10, articulation: 'center' },
      { instrument: 'snare', note: 38, channel: 10, articulation: 'center' },
      { instrument: 'closed_hat', note: 42, channel: 10, articulation: 'closed' },
      { instrument: 'open_hat', note: 46, channel: 10, articulation: 'open' },
    ],
  };
  for (const shared of [sparse, populated]) {
    expect(() => expectSharedSettingsRecord(shared, 6), JSON.stringify(shared)).not.toThrow();
  }
  // The original assertion demonstrably fails on the captured record.
  expect(() => expect(populated).toEqual({ latencyMs: 6 })).toThrow();
  // A missing record, a missing or changed latency, either personal key (a
  // falsy metronome must not slip through a truthiness check) and an unknown
  // key are all rejected.
  const rejections: [string, Record<string, unknown> | undefined][] = [
    ['a missing record', undefined],
    ['a missing latency', { onTimeMs: 60 }],
    ['a changed latency', { latencyMs: 5 }],
    ['a personal tempo', { latencyMs: 6, bpm: 123 }],
    ['a personal metronome', { latencyMs: 6, metronome: false }],
    ['an unknown key', { latencyMs: 6, mystery: true }],
  ];
  for (const [name, record] of rejections) {
    expect(() => expectSharedSettingsRecord(record, 6), `${name} must be rejected`).toThrow();
  }
});

test('players is the first settings section in single-user and multi-user setups', async ({ page }) => {
  // Single-user: the section that can enable multi-user still leads the menu.
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  const sections = page.locator('#settings-dialog .drawer-scroll > section');
  await expect(sections.first()).toHaveAttribute('id', 'players-settings');
  await expect(sections.first().getByRole('button', { name: 'Enable multi-user' })).toBeVisible();
  await page.locator('#settings-close').click();

  // Multi-user: Settings keeps the switch-user entry point, while adding,
  // renaming and deleting live in the chooser itself.
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {});
  await seedDatabase(page, 'rudiment-profile-b', {});
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(sections.first()).toHaveAttribute('id', 'players-settings');
  await expect(sections.first().getByRole('button', { name: 'Switch user' })).toBeVisible();
  await expect(sections.first().getByRole('button', { name: 'Add player' })).toHaveCount(0);
  await expect(sections.first().getByRole('button', { name: 'Rename Rowan' })).toHaveCount(0);
  await expect(sections.first().getByRole('button', { name: 'Delete Sam' })).toHaveCount(0);

  // The Settings entry point reopens the chooser, where management lives.
  await sections.first().getByRole('button', { name: 'Switch user' }).click();
  const picker = page.locator('#profile-picker');
  await expect(picker).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Add player' })).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Rename Rowan' })).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Delete Sam' })).toHaveCount(0);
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
  const profileDb = databases.find((database) => database.name?.startsWith('rudiment-profile-'))?.name;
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
    { value?: { profiles: { id: string; name: string }[] } } | undefined;
  const rowanId = migrated?.value?.profiles.find((profile) => profile.name === 'Rowan')?.id;
  expect(rowanId).toBeTruthy();

  // A second player keeps the installation usable after the deletion.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Switch user' }).click();
  await page.locator('#profile-picker').getByRole('button', { name: 'Add player' }).click();
  await page.locator('#profile-name-input').fill('Sam');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Add player', exact: true }).click();
  await expect(page.locator('#profile-picker').getByRole('button', { name: 'Rename Sam' })).toBeVisible();

  // Deleting the active player reloads into the remaining single user, so wait
  // for that navigation before reading the databases again.
  const deleteReload = page.waitForEvent('load');
  await page.locator('#profile-picker').getByRole('button', { name: 'Rename Rowan' }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
  await deleteReload;
  await expect(page.getByRole('button', { name: 'Open settings' })).toBeVisible();
  await expect
    .poll(async () => (await page.evaluate(() => indexedDB.databases())).map((database) => database.name))
    .not.toContain(`rudiment-profile-${rowanId}`);

  // Nothing of the migrated player survives in the shared database either.
  expect(await readStore(page, 'rudiment', 'sessions')).toHaveLength(0);
  expect(await readStore(page, 'rudiment', 'settings', 'practiceTime')).toBeUndefined();
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(5);
});

onboardingTest(
  'the player picker is shown before the app on a fresh launch with several profiles',
  async ({ page }) => {
    await seedDatabase(page, 'rudiment', {
      settings: { latencyMs: 7 },
      registry: registry([
        ['a', 'Rowan'],
        ['b', 'Sam'],
      ]),
    });
    // The registry is only meaningful for players whose database exists; the
    // startup reconciliation prunes an entry whose database is gone.
    await seedDatabase(page, 'rudiment-profile-a', {});
    await seedDatabase(page, 'rudiment-profile-b', {});
    await mockReadyMidi(page);
    await page.goto('/');

    // Deliberately unmasked: no legacy single-user onboarding preference exists,
    // so the shared MIDI readiness alone must let the picker through.
    expect(await page.evaluate(() => localStorage.getItem('rudiment-onboarding-skipped'))).toBeNull();
    const picker = page.locator('#profile-picker');
    await expect(picker).toBeVisible();
    await expect(page.locator('#onboarding')).toBeHidden();
    await expect(picker.getByRole('button', { name: 'Rowan', exact: true })).toBeVisible();
    await expect(picker.getByRole('button', { name: 'Sam', exact: true })).toBeVisible();
    expect(await page.locator('main.app').evaluate((element) => (element as HTMLElement).inert)).toBe(true);
  },
);

test('the player picker blocks keyboard and MIDI starts until a player is selected', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {});
  await seedDatabase(page, 'rudiment-profile-b', {});
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');

  const picker = page.locator('#profile-picker');
  await expect(picker).toBeVisible();
  const start = page.locator('.start-button');
  const dispatchMidi = () =>
    page.evaluate(() =>
      (window as unknown as { __startupMidiInput: { dispatch(data: number[]): void } }).__startupMidiInput.dispatch([
        0x99, 38, 108,
      ]),
    );
  await expect
    .poll(() => page.evaluate(() => typeof (window as any).__startupMidiInput.onmidimessage))
    .toBe('function');

  // Neither a keyboard shortcut nor a physical drum may start a hidden run
  // (playback, count-in or performance session) behind the blocking picker.
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press(' ');
  await dispatchMidi();
  await page.waitForTimeout(250);
  await expect(start).toHaveAttribute('aria-label', /Start (practice|performance)/);
  await expect(page.locator('.result-backdrop')).toBeHidden();

  await picker.getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect(picker).toBeHidden();
  await expect(start).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => typeof (window as any).__startupMidiInput.onmidimessage))
    .toBe('function');

  // After choosing a player, the MIDI drum start works again...
  await dispatchMidi();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.keyboard.press('r');
  await expect(start).toHaveAttribute('aria-label', /Start (practice|performance)/);
  // ...and so does the Space shortcut.
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

onboardingTest(
  'the picker is first on a multi-player cold start without MIDI, then the selected player gets setup',
  async ({ page }) => {
    await seedDatabase(page, 'rudiment', {
      settings: { latencyMs: 7 },
      registry: registry([
        ['a', 'Rowan'],
        ['b', 'Sam'],
      ]),
    });
    await seedDatabase(page, 'rudiment-profile-a', {});
    await seedDatabase(page, 'rudiment-profile-b', {});
    await skipOnboardingForProfiles(page, ['a', 'b']);
    await page.addInitScript(() => {
      Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: () => new Promise(() => {}) });
    });
    await page.goto('/');

    await expect(page.locator('#profile-picker')).toBeVisible();
    await expect(page.locator('#onboarding')).toBeHidden();
    await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
    await expect(page.locator('#onboarding')).toBeVisible({ timeout: 3000 });
    await expect(page.locator('#profile-picker')).toBeHidden();
  },
);

onboardingTest('selecting a player with onboarding not skipped opens their onboarding', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {});
  await seedDatabase(page, 'rudiment-profile-b', {});
  await mockReadyMidi(page);
  await page.goto('/');

  await expect(page.locator('#profile-picker')).toBeVisible();
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('#profile-picker')).toBeHidden();
});

test('selecting a player with onboarding skipped goes straight to the workspace', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {});
  await seedDatabase(page, 'rudiment-profile-b', {});
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');

  await expect(page.locator('#profile-picker')).toBeVisible();
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect(page.locator('#profile-picker')).toBeHidden();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('main.app')).toBeVisible();
});

onboardingTest('single-player startup keeps its onboarding-first flow', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('#profile-picker')).toBeHidden();
});

test('selecting a player loads only that player data and survives a reload', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 7 },
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-b', {
    settings: { bpm: 144 },
    sessions: [{ id: 'sam-session', endedAt: 2, score: 77 }],
    warmUpSessions: [
      {
        id: 'sam-warm-up',
        endedAt: '2026-01-02T00:00:00Z',
        score: 77,
        bpm: 144,
        difficulty: 'Intermediate',
        exerciseIds: ['f01_singles_quarters'],
      },
    ],
  });
  await seedDatabase(page, 'rudiment-profile-a', {
    settings: { bpm: 88 },
    sessions: [{ id: 'rowan-session', endedAt: 1, score: 99 }],
    warmUpSessions: [
      {
        id: 'rowan-warm-up',
        endedAt: '2026-01-01T00:00:00Z',
        score: 99,
        bpm: 88,
        difficulty: 'Beginner',
        exerciseIds: ['f02_singles_eighths'],
      },
    ],
  });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');

  await page.locator('#profile-picker').getByRole('button', { name: 'Sam', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('144');
  expect(await readStore(page, 'rudiment-profile-a', 'sessions')).toHaveLength(1);
  expect(await readStore(page, 'rudiment-profile-b', 'sessions')).toHaveLength(1);
  expect(await readStore(page, 'rudiment-profile-a', 'warmUpSessions')).toHaveLength(1);
  expect(await readStore(page, 'rudiment-profile-b', 'warmUpSessions')).toHaveLength(1);

  // A fresh launch asks again, and choosing the same player restores the same
  // persisted data.
  await page.reload();
  await expect(page.locator('#profile-picker')).toBeVisible();
  await page.locator('#profile-picker').getByRole('button', { name: 'Sam', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('144');
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(7);
});

test('switch user returns to the blocking picker and does not attribute the session to the next player', async ({
  page,
}) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 90 } });
  await seedDatabase(page, 'rudiment-profile-b', { settings: { bpm: 130 } });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('90');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Switch user' }).click();
  await expect(page.locator('#profile-picker')).toBeVisible();
  await page.locator('#profile-picker').getByRole('button', { name: 'Sam', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('130');
});

test('C10 never publishes a pending clue across player handover', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__c10DetailReads = [];
    const original = IDBObjectStore.prototype.get;
    IDBObjectStore.prototype.get = function (this: IDBObjectStore, ...args: any[]) {
      if (this.name === 'sessionDetails') {
        (window as any).__c10DetailReads.push(String(args[0]));
      }
      return original.apply(this, args as [IDBValidKey | IDBKeyRange]);
    };
  });
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {
    settings: { bpm: 60 },
    sessions: [c10PerformanceRecord('rowan-c10', 2)],
  });
  await seedDatabase(page, 'rudiment-profile-b', {
    settings: { bpm: 60 },
    sessions: [c10PerformanceRecord('sam-c10', 1)],
  });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  const picker = page.locator('#profile-picker');
  await picker.getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('60');
  expect(await page.evaluate(() => (window as any).__c10DetailReads)).toEqual([]);

  // Hold Rowan's detail promise while switching. The stale completion must
  // not survive the profile transition or be attributed to Sam.
  await page.evaluate(() => {
    const rudiment = (window as any).rudiment;
    const loadDetail = rudiment.loadSessionDetail.bind(rudiment);
    rudiment.loadSessionDetail = (id: string) => {
      (window as any).__c10PendingDetailId = id;
      return new Promise((resolve) => {
        (window as any).__releaseC10Detail = async () => resolve(await loadDetail(id));
      });
    };
  });
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__c10PendingDetailId)).toBe('rowan-c10');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Switch user' }).click();
  await expect(picker).toBeVisible();
  await picker.getByRole('button', { name: 'Sam', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('60');
  await page.getByRole('button', { name: 'Coach' }).click();

  await expect(page.locator('.coach-clue')).toHaveText(
    'Last MIDI performance at 60 BPM · 1 miss. Let’s check the full run.',
  );
  expect(await page.evaluate(() => (window as any).__c10DetailReads)).toEqual(['sam-c10']);
  expect(await page.locator('.coach-clue')).not.toContainText('2 misses');
});

test('switching waits for a pending session save and keeps it with the outgoing player', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 90 } });
  await seedDatabase(page, 'rudiment-profile-b', { settings: { bpm: 130 } });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('90');

  // Start a history write and switch immediately: the outgoing write must
  // settle in Rowan's database before Sam's data is loaded, never after.
  const switched = page.waitForEvent('load');
  await page
    .evaluate(async () => {
      const rudiment = (window as unknown as { rudiment: Record<string, (...args: unknown[]) => Promise<unknown>> })
        .rudiment;
      void rudiment.saveSession({ id: 'pending-session', bpm: 90, summary: { score: 88 } });
      await rudiment.selectProfile('b');
    })
    .catch(() => {
      // The switch replaces the page, so the evaluation can be torn down
      // before it resolves.
    });
  await switched;
  await expect.poll(async () => currentTempo(page)).toBe('130');
  expect(
    ((await readStore(page, 'rudiment-profile-a', 'sessions')) as { id: string }[]).map((session) => session.id),
  ).toEqual(['pending-session']);
  expect(await readStore(page, 'rudiment-profile-b', 'sessions')).toHaveLength(0);
});

// Characterisation for the storage extraction (issue 606): a favourite and a
// session issued immediately before a handover must land exactly once in the
// outgoing player's stores (with per-hit detail), never in the incoming one,
// while installation-wide MIDI preferences stay shared.
test('a handover keeps pending personal writes with the outgoing player and shares MIDI settings', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 12 },
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 90 } });
  await seedDatabase(page, 'rudiment-profile-b', { settings: { bpm: 130 } });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('90');

  const favourite = { builtin: ['rudiment-single-stroke'], personal: ['handover-import'] };
  const record = {
    id: 'handover-session',
    endedAt: 3,
    bpm: 90,
    summary: { score: 88, results: [{ note: 38, deltaMs: 2 }] },
    observed: [{ note: 38, velocity: 100 }],
  };
  const switched = page.waitForEvent('load');
  await page
    .evaluate(
      async ({ favourite, record }) => {
        const rudiment = (
          window as unknown as {
            rudiment: Record<string, (...args: unknown[]) => Promise<unknown> | unknown>;
          }
        ).rudiment;
        // Issue the writes and hand over without waiting for them: the
        // transition must settle them against the outgoing player.
        void rudiment.saveFavourites(favourite);
        void rudiment.saveSession(record);
        await rudiment.selectProfile('b');
      },
      { favourite, record },
    )
    .catch(() => {
      // The switch replaces the page, so the evaluation can be torn down
      // before it resolves.
    });
  await switched;
  await expect.poll(async () => currentTempo(page)).toBe('130');

  // Nothing leaks into the incoming player's database.
  expect(await readStore(page, 'rudiment-profile-b', 'settings', 'favourites')).toBeUndefined();
  expect(await readStore(page, 'rudiment-profile-b', 'sessions')).toHaveLength(0);
  expect(await readStore(page, 'rudiment-profile-b', 'sessionDetails')).toHaveLength(0);

  // Installation-wide MIDI configuration is shared, not moved per player.
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(12);
  expect(await page.evaluate(() => localStorage.getItem('rudiment-midi-input'))).toBe('startup-kit');

  // Returning to the outgoing player finds both writes exactly once.
  const back = page.waitForEvent('load');
  await page
    .evaluate(() =>
      (window as unknown as { rudiment: { selectProfile: (id: string) => Promise<boolean> } }).rudiment.selectProfile(
        'a',
      ),
    )
    .catch(() => {});
  await back;
  await expect.poll(async () => currentTempo(page)).toBe('90');
  expect(await readStore(page, 'rudiment-profile-a', 'settings', 'favourites')).toEqual({
    key: 'favourites',
    value: favourite,
  });
  expect(
    ((await readStore(page, 'rudiment-profile-a', 'sessions')) as { id: string }[]).map((session) => session.id),
  ).toEqual(['handover-session']);
  const details = (await readStore(page, 'rudiment-profile-a', 'sessionDetails')) as {
    id: string;
    observed: unknown[];
    results: unknown[];
  }[];
  expect(details).toHaveLength(1);
  expect(details[0].id).toBe('handover-session');
  expect(details[0].observed).toEqual(record.observed);
  expect(details[0].results).toEqual(record.summary.results);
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
  await page.getByRole('button', { name: 'Switch user' }).click();
  const picker = page.locator('#profile-picker');
  await picker.getByRole('button', { name: 'Add player' }).click();
  await page.locator('#profile-name-input').fill('Sam');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Add player', exact: true }).click();
  await expect(picker.getByRole('button', { name: 'Rename Sam' })).toBeVisible();
  const afterAdd = (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as
    { value?: { profiles: { id: string; name: string }[] } } | undefined;
  const samId = afterAdd?.value?.profiles.find((profile) => profile.name === 'Sam')?.id;
  expect(samId).toBeTruthy();

  await picker.getByRole('button', { name: 'Rename Sam' }).click();
  await page.locator('#profile-name-input').fill('Sammy');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Save name' }).click();
  await expect(picker.getByRole('button', { name: 'Rename Sammy' })).toBeVisible();

  await picker.getByRole('button', { name: 'Rename Sammy' }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(page.locator('#profile-dialog')).toContainText('permanently removes');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
  await expect(picker.getByRole('button', { name: 'Rename Sammy' })).toHaveCount(0);

  // Deletion really removed the player's database rather than only hiding it.
  const databases = (await page.evaluate(() => indexedDB.databases())).map((database) => database.name);
  expect(databases).not.toContain(`rudiment-profile-${samId}`);
  expect(databases).toContain('rudiment-profile-a');
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(9);
  expect((await readSettings(page, 'rudiment-profile-a'))?.value?.bpm).toBe(101);
});

test('enabling multi-user settles pending writes and concurrent attempts create one profile', async ({ page }) => {
  await seedDatabase(page, 'rudiment', { settings: { latencyMs: 6 } });
  await mockReadyMidi(page);
  await page.goto('/');

  // Startup snapshots the normalised in-memory settings through the real
  // save path on a 300 ms debounce while the page is still single-user
  // (#630). That write is not the race under test, but if it lands while the
  // race below is in flight it replaces the pending personal values with the
  // in-memory defaults and the migration hands those over instead. Wait for
  // its observable result - a settled settings record carrying startup keys
  // beyond the seeded one - before issuing the pending write, so only the
  // intentional race can write from here on.
  await expect.poll(async () => Object.keys((await readSettings(page, 'rudiment'))?.value ?? {})).toContain('bpm');

  await page.evaluate(async () => {
    const rudiment = (window as unknown as { rudiment: Record<string, (...args: unknown[]) => Promise<unknown>> })
      .rudiment;
    // A settings autosave is still pending when migration starts, and two
    // enable attempts race: both the pending personal data and a single
    // profile must survive.
    const write = rudiment.saveSettings({ bpm: 123, latencyMs: 6, metronome: false });
    const first = rudiment.enableMultiUser('Rowan');
    const second = rudiment.enableMultiUser('Sam');
    await Promise.all([write, first, second]);
  });

  const saved = (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as
    { value?: { profiles: { id: string; name: string }[] } } | undefined;
  expect(saved?.value?.profiles).toHaveLength(1);
  expect(saved?.value?.profiles[0].name).toBe('Rowan');
  // Read the profile database through the registry entry's id so the checks
  // cover the database the registry actually references.
  const rowanId = saved?.value?.profiles[0].id;
  expect(rowanId).toBeTruthy();
  const profileDb = `rudiment-profile-${rowanId}`;
  expect((await readSettings(page, profileDb))?.value).toMatchObject({ bpm: 123, metronome: false });
  // The base database keeps only shared MIDI settings: the migration commits
  // the sparse global record, and a save issued after the handover may write
  // the populated one. Either way every key must be global and the shared
  // latency must survive, so a personal or unknown key is reported instead of
  // hiding behind an exact object comparison (#630).
  expectSharedSettingsRecord((await readSettings(page, 'rudiment'))?.value, 6);
});

test('a blocked deletion keeps the player until the request can finish', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 9 },
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 101 } });
  await seedDatabase(page, 'rudiment-profile-b', { settings: { bpm: 120 } });
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  await page.locator('#profile-picker').getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect.poll(async () => currentTempo(page)).toBe('101');

  // Hold the other player's database open so the native delete is blocked.
  await page.evaluate(
    () =>
      new Promise<void>((resolve, reject) => {
        const request = indexedDB.open('rudiment-profile-b');
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          (window as unknown as { blockingProfileDb: IDBDatabase }).blockingProfileDb = request.result;
          resolve();
        };
      }),
  );

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Switch user' }).click();
  await page.locator('#profile-picker').getByRole('button', { name: 'Rename Sam' }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
  await expect(page.locator('#profile-picker .error-row')).toContainText('Close Rudiment in other tabs');
  expect(
    (
      (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as { value?: { profiles: { id: string }[] } }
    ).value?.profiles.map((profile) => profile.id),
  ).toEqual(['a', 'b']);

  // Releasing the connection lets the already-requested deletion finish, so
  // the registry must not keep an orphaned player entry.
  await page.evaluate(() => (window as unknown as { blockingProfileDb: IDBDatabase }).blockingProfileDb.close());
  await expect
    .poll(async () =>
      (
        (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as { value?: { profiles: { id: string }[] } }
      ).value?.profiles.map((profile) => profile.id),
    )
    .toEqual(['a']);
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(9);
  expect((await readSettings(page, 'rudiment-profile-a'))?.value?.bpm).toBe(101);
});

test('profile mutations return the runtime registry, including after deleting the active player', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 4 },
    registry: registry([['a', 'Rowan']]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 101 } });
  await skipOnboardingForProfiles(page, ['a']);
  await mockReadyMidi(page);
  await page.goto('/');

  const result = await page.evaluate(async () => {
    const rudiment = (
      window as unknown as {
        rudiment: Record<
          string,
          (
            ...args: unknown[]
          ) => Promise<{ profiles: { id: string; name: string }[]; activeId: string | null; needsSelection: boolean }>
        >;
      }
    ).rudiment;
    const sam = await rudiment.addProfile('Sam');
    const alex = await rudiment.addProfile('Alex');
    const renamed = await rudiment.renameProfile('a', 'Rowan R.');
    const deleted = await rudiment.deleteProfile('a');
    return { sam, alex, renamed, deleted };
  });

  expect(result.sam.activeId).toBe('a');
  expect(result.alex.activeId).toBe('a');
  expect(result.renamed.profiles.find((profile) => profile.id === 'a')?.name).toBe('Rowan R.');
  // Two players remain, so the deleted active player leaves no active choice.
  expect(result.deleted.activeId).toBeNull();
  expect(result.deleted.needsSelection).toBe(true);
  expect(result.deleted.profiles).toHaveLength(2);
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(4);
});

test('the chooser manages players in place: cancellation, refresh and immediate selection', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {});
  await seedDatabase(page, 'rudiment-profile-b', {});
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  const picker = page.locator('#profile-picker');
  await expect(picker).toBeVisible();

  // Cancelling each dialog leaves the chooser and the registry unchanged.
  await picker.getByRole('button', { name: 'Add player' }).click();
  await page.locator('#profile-name-input').fill('Alex');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Cancel' }).click();
  await expect(picker.getByRole('button', { name: 'Alex', exact: true })).toHaveCount(0);
  await expect(picker.getByRole('button', { name: 'Add player' })).toBeVisible();

  await picker.getByRole('button', { name: 'Rename Rowan' }).click();
  await page.locator('#profile-name-input').fill('Nope');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Cancel' }).click();
  await expect(picker.getByRole('button', { name: 'Rename Rowan' })).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Rename Nope' })).toHaveCount(0);

  await picker.getByRole('button', { name: 'Rename Sam' }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(page.locator('#profile-dialog')).toContainText('permanently removes');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Cancel' }).click();
  await expect(picker.getByRole('button', { name: 'Rename Sam' })).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Delete Sam' })).toHaveCount(0);

  // A newly added player appears immediately and can be chosen without
  // opening Settings; the selection persists across the reload.
  await picker.getByRole('button', { name: 'Add player' }).click();
  await page.locator('#profile-name-input').fill('Alex');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Add player', exact: true }).click();
  const alexCard = picker.getByRole('button', { name: 'Alex', exact: true });
  await expect(alexCard).toBeVisible();
  const alexId = (
    (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as {
      value?: { profiles: { id: string; name: string }[] };
    }
  ).value?.profiles.find((profile) => profile.name === 'Alex')?.id;
  expect(alexId).toBeTruthy();
  // Opt the new player out of first-run onboarding so the reload lands on the
  // workspace and proves the chooser routed to that player.
  await page.evaluate(
    (id) => localStorage.setItem(`rudiment-profile-${id}:rudiment-onboarding-skipped`, 'true'),
    alexId,
  );
  await alexCard.click();
  await expect(picker).toBeHidden();
  await expect(page.getByRole('button', { name: 'Open settings' })).toBeVisible();
});

test('deleting from the startup chooser keeps the remaining player rehydrated', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {
    settings: { bpm: 88 },
    settingsEntries: [{ key: 'favourites', value: { builtin: ['rudiment-single-stroke'], personal: [] } }],
  });
  await seedDatabase(page, 'rudiment-profile-b', {});
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  const picker = page.locator('#profile-picker');
  await expect(picker).toBeVisible();

  // No player is selected at startup. Deleting one must not advertise the
  // remaining player as active before their settings, favourites and
  // onboarding have been reloaded: the chooser keeps blocking instead.
  await picker.getByRole('button', { name: 'Rename Sam' }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true }).click();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
  await expect(picker.getByRole('button', { name: 'Back to practice' })).toHaveCount(0);
  await picker.getByRole('button', { name: 'Rowan', exact: true }).click();
  await expect(picker).toBeHidden();

  // Selecting the remaining player rehydrates their personal state.
  await expect.poll(async () => currentTempo(page)).toBe('88');
  const favourites = await page.evaluate(async () => {
    const rudiment = (window as unknown as { rudiment: { loadFavourites: () => Promise<unknown> } }).rudiment;
    return rudiment.loadFavourites();
  });
  expect(favourites).toEqual({ builtin: ['rudiment-single-stroke'], personal: [] });

  // A later personal save must carry the loaded settings rather than
  // overwriting them with startup defaults.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page
    .locator('#settings-dialog label.toggle-row', { hasText: 'Automatically show session statistics' })
    .getByRole('checkbox')
    .click();
  await page.locator('#settings-close').click();
  await expect.poll(async () => (await readSettings(page, 'rudiment-profile-a'))?.value?.bpm).toBe(88);
  expect(await readStore(page, 'rudiment-profile-a', 'settings', 'favourites')).toEqual({
    key: 'favourites',
    value: { builtin: ['rudiment-single-stroke'], personal: [] },
  });

  // A session saved from the workspace lands in the remaining player's
  // database instead of being silently dropped.
  await page.evaluate(async () => {
    const rudiment = (window as unknown as { rudiment: { saveSession: (record: unknown) => Promise<void> } }).rudiment;
    await rudiment.saveSession({ id: 'after-delete', endedAt: 1, summary: { score: 80 } });
  });
  await expect
    .poll(async () =>
      ((await readStore(page, 'rudiment-profile-a', 'sessions')) as { id: string }[]).map((session) => session.id),
    )
    .toEqual(['after-delete']);
});

test('the last player cannot be deleted and selecting the player returns to practice', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    settings: { latencyMs: 3 },
    registry: registry([['a', 'Rowan']]),
  });
  await seedDatabase(page, 'rudiment-profile-a', { settings: { bpm: 96 } });
  await skipOnboardingForProfiles(page, ['a']);
  await mockReadyMidi(page);
  await page.goto('/');

  // One player needs no chooser at startup, but Settings can reopen it.
  const picker = page.locator('#profile-picker');
  await expect(picker).toBeHidden();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Switch user' }).click();
  await expect(picker).toBeVisible();
  await expect(picker.getByRole('button', { name: 'Delete Rowan' })).toHaveCount(0);
  await picker.getByRole('button', { name: 'Rename Rowan' }).click();
  await expect(page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true })).toBeDisabled();
  await page.locator('#profile-dialog').getByRole('button', { name: 'Cancel' }).click();
  await expect(picker.getByRole('button', { name: 'Back to practice' })).toHaveCount(0);

  // Selecting the player is the route back to practice; no separate Back
  // button remains.
  await picker.locator('.player-card', { hasText: 'Rowan' }).click();
  await expect(picker).toBeHidden();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByRole('button', { name: 'Switch user' })).toBeVisible();
  expect((await readSettings(page, 'rudiment'))?.value?.latencyMs).toBe(3);
});

test('player tiles, add tile and management icons stay usable on mobile and desktop', async ({ page }) => {
  await seedDatabase(page, 'rudiment', {
    registry: registry([
      ['a', 'Rowan'],
      ['b', 'Sam'],
    ]),
  });
  await seedDatabase(page, 'rudiment-profile-a', {});
  await seedDatabase(page, 'rudiment-profile-b', {});
  await skipOnboardingForProfiles(page, ['a', 'b']);
  await mockReadyMidi(page);
  await page.goto('/');
  const picker = page.locator('#profile-picker');
  await expect(picker).toBeVisible();

  const viewports = [
    { width: 390, height: 844 },
    { width: 1280, height: 800 },
  ];
  for (const [index, viewport] of viewports.entries()) {
    await page.setViewportSize(viewport);
    const rowan = picker.getByRole('button', { name: /^Rowan/ });
    const rename = picker.getByRole('button', { name: 'Rename Rowan' });
    const add = picker.getByRole('button', { name: 'Add player' });
    await expect(rowan).toBeVisible();
    await expect(rename).toBeVisible();
    await expect(picker.getByRole('button', { name: 'Delete Sam' })).toHaveCount(0);
    await expect(add).toBeVisible();

    // Icon-only controls keep a full touch target at both sizes.
    const box = await rename.boundingBox();
    expect(box?.width ?? 0).toBeGreaterThanOrEqual(44);
    expect(box?.height ?? 0).toBeGreaterThanOrEqual(44);

    // The player card spans the tile, so its right edge is the tile's edge.
    const playerBox = await rowan.boundingBox();
    // Edit occupies the right-hand control position delete used to take.
    const entryRight = (playerBox?.x ?? 0) + (playerBox?.width ?? 0);
    const renameRight = (box?.x ?? 0) + (box?.width ?? 0);
    expect(entryRight - renameRight).toBeLessThan(20);

    // The add tile matches the player tiles in the same responsive grid.
    const addBox = await add.boundingBox();
    expect(Math.abs((playerBox?.width ?? 0) - (addBox?.width ?? 0))).toBeLessThan(2);

    // The same tile layout supports the full management flow at this size.
    await add.click();
    await page.locator('#profile-name-input').fill(`Alex ${index}`);
    await page.locator('#profile-dialog').getByRole('button', { name: 'Add player', exact: true }).click();
    await expect(picker.getByRole('button', { name: `Alex ${index}`, exact: true })).toBeVisible();

    await picker.getByRole('button', { name: `Rename Alex ${index}` }).click();
    await page.locator('#profile-name-input').fill(`Alex Renamed ${index}`);
    await page.locator('#profile-dialog').getByRole('button', { name: 'Save name' }).click();
    const renamed = picker.getByRole('button', { name: `Alex Renamed ${index}`, exact: true });
    await expect(renamed).toBeVisible();

    await picker.getByRole('button', { name: `Rename Alex Renamed ${index}` }).click();
    await page.locator('#profile-dialog').getByRole('button', { name: 'Delete', exact: true }).click();
    await page.locator('#profile-dialog').getByRole('button', { name: 'Delete player' }).click();
    await expect(renamed).toHaveCount(0);

    // Selecting a player leaves the chooser and returns to practice.
    await rowan.click();
    await expect(picker).toBeHidden();

    if (index < viewports.length - 1) {
      await page.getByRole('button', { name: 'Open settings' }).click();
      await page.getByRole('button', { name: 'Switch user' }).click();
      await expect(picker).toBeVisible();
    }
  }
});

test('a stale second tab routes personal writes to the migrated player, not the shared record', async ({
  page,
  context,
}) => {
  await seedDatabase(page, 'rudiment', { settings: { latencyMs: 6 } });
  await mockReadyMidi(page);
  await page.goto('/');

  // Tab B boots while the installation is still single-user: it caches the
  // single-user routing before tab A ever enables multi-user.
  const staleB = await context.newPage();
  await staleB.goto('/');
  await expect(staleB.getByRole('button', { name: /Start practice/ })).toBeVisible();
  // Let the startup settings autosave settle in both tabs before the migration
  // and the stale write, so only the intentional write decides these values.
  for (const tab of [page, staleB]) {
    await expect.poll(async () => Object.keys((await readSettings(tab, 'rudiment'))?.value ?? {})).toContain('bpm');
  }

  // Tab A enables multi-user and migrates the single-user record.
  const rowanId = await page.evaluate(async () => {
    const result = await (
      window as unknown as {
        rudiment: { enableMultiUser: (name: string) => Promise<{ profiles: { id: string }[] }> };
      }
    ).rudiment.enableMultiUser('Rowan');
    return result.profiles[0].id;
  });
  const rowanDb = `rudiment-profile-${rowanId}`;
  await page.evaluate(
    (id) => localStorage.setItem(`rudiment-profile-${id}:rudiment-onboarding-skipped`, 'true'),
    rowanId,
  );
  // Wait until the stale tab can actually see the migrated registry before it
  // writes, so the test does not race the cross-tab IndexedDB commit.
  await expect
    .poll(
      async () => {
        const store = (await readStore(staleB, 'rudiment', 'settings', 'profileRegistry')) as
          { value?: { multiUser?: boolean } } | undefined;
        return store?.value?.multiUser;
      },
      { timeout: 15_000 },
    )
    .toBe(true);

  // Tab B still holds its boot-time view. Its personal writes must reach the
  // migrated player, never the shared settings record.
  await staleB.evaluate(async () => {
    const rudiment = (
      window as unknown as {
        rudiment: {
          saveFavourites: (value: unknown) => Promise<void>;
          setPracticeActive: (active: boolean) => void;
        };
      }
    ).rudiment;
    // Exercise practice-time tracking first so its autosave cannot overwrite
    // the intentional settings write below.
    rudiment.setPracticeActive(true);
    await new Promise((resolve) => setTimeout(resolve, 150));
    rudiment.setPracticeActive(false);
  });
  const savedSettings = await staleB.evaluate(async () => {
    const rudiment = (
      window as unknown as {
        rudiment: {
          saveSettings: (value: Record<string, unknown>) => Promise<void>;
          loadSettings: () => Promise<Record<string, unknown>>;
        };
      }
    ).rudiment;
    await rudiment.saveSettings({ bpm: 111, metronome: false, latencyMs: 6 });
    return rudiment.loadSettings();
  });
  await staleB.evaluate(async () => {
    const rudiment = (
      window as unknown as {
        rudiment: { saveFavourites: (value: unknown) => Promise<void> };
      }
    ).rudiment;
    await rudiment.saveFavourites({ builtin: ['rudiment-single-stroke'], personal: [] });
  });
  expect(savedSettings).toMatchObject({ bpm: 111, metronome: false });

  expectSharedSettingsRecord((await readSettings(page, 'rudiment'))?.value, 6);
  expect(await readStore(page, 'rudiment', 'settings', 'favourites')).toBeUndefined();
  expect(await readStore(page, 'rudiment', 'settings', 'practiceTime')).toBeUndefined();
  expect(await readStore(page, rowanDb, 'settings', 'favourites')).toEqual({
    key: 'favourites',
    value: { builtin: ['rudiment-single-stroke'], personal: [] },
  });

  // A second player is added. The stale tab keeps writing to the player it
  // already resolved under the lock, and the second player stays untouched.
  await page.evaluate(() =>
    (
      window as unknown as {
        rudiment: { addProfile: (name: string) => Promise<unknown> };
      }
    ).rudiment.addProfile('Sam'),
  );
  const registryValue = (await readStore(page, 'rudiment', 'settings', 'profileRegistry')) as {
    value?: { profiles: { id: string; name: string }[] };
  };
  const samId = registryValue.value?.profiles.find((profile) => profile.name === 'Sam')?.id;
  expect(samId).toBeTruthy();
  if (!samId) throw new Error('Sam profile was not created');
  await page.evaluate(
    (id) => localStorage.setItem(`rudiment-profile-${id}:rudiment-onboarding-skipped`, 'true'),
    samId,
  );
  await staleB.evaluate(() =>
    (
      window as unknown as {
        rudiment: { saveFavourites: (value: unknown) => Promise<void> };
      }
    ).rudiment.saveFavourites({ builtin: ['rudiment-double-stroke'], personal: [] }),
  );
  expect(await readStore(page, rowanDb, 'settings', 'favourites')).toEqual({
    key: 'favourites',
    value: { builtin: ['rudiment-double-stroke'], personal: [] },
  });
  expect(await readStore(page, `rudiment-profile-${samId}`, 'settings', 'favourites')).toBeUndefined();

  // A tab that never resolved a choice must reject a personal write visibly
  // instead of writing it into the shared record.
  const pickerTab = await context.newPage();
  await mockReadyMidi(pickerTab);
  await skipOnboardingForProfiles(pickerTab, [rowanId, samId]);
  await pickerTab.goto('/');
  await expect(pickerTab.locator('#profile-picker')).toBeVisible();
  const rejected = await pickerTab.evaluate(async () => {
    try {
      await (
        window as unknown as {
          rudiment: { saveFavourites: (value: unknown) => Promise<void> };
        }
      ).rudiment.saveFavourites({ builtin: ['rudiment-single-stroke'], personal: [] });
      return null;
    } catch (error) {
      return String(error);
    }
  });
  expect(rejected).toContain('Choose a player');
  expect(await readStore(page, `rudiment-profile-${samId}`, 'settings', 'favourites')).toBeUndefined();
  await pickerTab.close();

  // Reloading both tabs shows the migrated player's values, not a stale base
  // value shadowing them.
  await page.evaluate(async () => {
    await (
      window as unknown as { rudiment: { saveSettings: (value: Record<string, unknown>) => Promise<void> } }
    ).rudiment.saveSettings({ bpm: 111, metronome: false, latencyMs: 6 });
  });
  await new Promise((resolve) => setTimeout(resolve, 1000));
  await Promise.all([page.reload(), staleB.reload()]);
  for (const tab of [page, staleB]) {
    const picker = tab.locator('#profile-picker');
    if (await picker.isVisible().catch(() => false)) {
      await picker.getByRole('button', { name: 'Rowan', exact: true }).click();
    }
  }
  expectSharedSettingsRecord((await readSettings(page, 'rudiment'))?.value, 6);
  await staleB.close();
});
