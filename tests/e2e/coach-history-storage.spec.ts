import { expect, test } from './fixtures';
import type { Page } from '@playwright/test';

type CoachLesson = {
  schema_version: number;
  lesson_id: string;
  attempt_id: string;
  profile_id: string;
  history_epoch: number;
  completed_at_ms: number;
  day_id: string;
  material: {
    exercise_id: string;
    content_hash: string;
    track: number;
    source_bars: number[];
  };
  tempo: { target_bpm: number; actual_bpm: number; tempo_map_hash: string };
  support: {
    metronome: boolean;
    subdivision: number;
    support_state: string;
    cue_state: string;
    focused_eighth_click: boolean | null;
  };
  input: { input_class: string; setup_revision: string };
  scoring: {
    version: string;
    window_version: string;
    windows: { excellent_ms: number; good_ms: number; match_ms: number };
  };
  evidence: {
    expected_count: number;
    matched_count: number;
    missed_count: number;
    extra_count: number;
    wrong_instrument_count: number;
    on_time_count: number;
    distinct_onset_count: number;
    onset_span_ms: number;
    signed_movement_ms: number;
    spread_ms: number;
  };
  target: { bar: number; beat: number; voice: string } | null;
  intervention: string | null;
  baseline: {
    status: string;
    expected_count: number;
    matched_count: number;
    missed_count: number;
    signed_movement_ms: number;
    target_signed_error_ms: number | null;
    spread_ms: number;
  } | null;
  focus: { bar: number; beat: number; voice: string } | null;
  retest: {
    status: string;
    expected_count: number | null;
    matched_count: number | null;
    missed_count: number | null;
    signed_movement_ms: number | null;
    target_signed_error_ms: number | null;
    spread_ms: number | null;
  } | null;
};

function lesson(
  lessonId: string,
  attemptId: string,
  completedAt = Date.now() - 1_000,
  profileId = 'single-user',
): CoachLesson {
  return {
    schema_version: 1,
    lesson_id: lessonId,
    attempt_id: attemptId,
    profile_id: profileId,
    history_epoch: 0,
    completed_at_ms: completedAt,
    day_id: new Date(completedAt).toISOString().slice(0, 10),
    material: { exercise_id: 'groove-1', content_hash: 'sha256:abc', track: 2, source_bars: [0, 4, 1] },
    tempo: { target_bpm: 80, actual_bpm: 76, tempo_map_hash: 'tempo-a' },
    support: {
      metronome: true,
      subdivision: 2,
      support_state: 'audible',
      cue_state: 'shown',
      focused_eighth_click: null,
    },
    input: { input_class: 'midi', setup_revision: 'kit-a' },
    scoring: {
      version: 'v4',
      window_version: 'windows-2',
      windows: { excellent_ms: 20, good_ms: 45, match_ms: 90 },
    },
    evidence: {
      expected_count: 16,
      matched_count: 14,
      missed_count: 2,
      extra_count: 0,
      wrong_instrument_count: 0,
      on_time_count: 11,
      distinct_onset_count: 14,
      onset_span_ms: 7200,
      signed_movement_ms: -8.5,
      spread_ms: 5.25,
    },
    target: { bar: 4, beat: 2.5, voice: 'snare' },
    intervention: 'eighth-click',
    baseline: {
      status: 'observed',
      expected_count: 16,
      matched_count: 14,
      missed_count: 2,
      signed_movement_ms: -8.5,
      target_signed_error_ms: null,
      spread_ms: 5.25,
    },
    focus: { bar: 4, beat: 2.5, voice: 'snare' },
    retest: {
      status: 'unavailable',
      expected_count: null,
      matched_count: null,
      missed_count: null,
      signed_movement_ms: null,
      target_signed_error_ms: null,
      spread_ms: null,
    },
  };
}

async function seedDatabase(page: Page, name: string, seed: {
  registry?: unknown;
  coachLessons?: CoachLesson[];
  settingsEntries?: { key: string; value: unknown }[];
}) {
  await page.goto('/__coach-history-seed');
  await page.evaluate(async ({ name, seed }) => {
    await new Promise<void>((resolve, reject) => {
      const request = indexedDB.open(name, 5);
      request.onupgradeneeded = () => {
        const db = request.result;
        const stores = request.transaction!;
        if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('sessionDetails')) db.createObjectStore('sessionDetails', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
        if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
        if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('warmUpSessions')) db.createObjectStore('warmUpSessions', { keyPath: 'id' });
        const lessons = db.objectStoreNames.contains('coachLessons')
          ? stores.objectStore('coachLessons')
          : db.createObjectStore('coachLessons', { keyPath: 'lesson_id' });
        if (!lessons.indexNames.contains('completed_at_ms')) lessons.createIndex('completed_at_ms', 'completed_at_ms');
        if (!lessons.indexNames.contains('attempt_id')) lessons.createIndex('attempt_id', 'attempt_id', { unique: true });
      };
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const db = request.result;
        const tx = db.transaction(['settings', 'coachLessons'], 'readwrite');
        for (const entry of seed.settingsEntries ?? []) tx.objectStore('settings').put(entry);
        for (const record of seed.coachLessons ?? []) tx.objectStore('coachLessons').put(record);
        tx.oncomplete = () => { db.close(); resolve(); };
        tx.onerror = () => reject(tx.error);
        tx.onabort = () => reject(tx.error);
      };
    });
  }, { name, seed });
}

async function readStore(page: Page, database: string, store: string) {
  return page.evaluate(([database, store]) => new Promise<unknown[]>((resolve, reject) => {
    const request = indexedDB.open(database);
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const db = request.result;
      const tx = db.transaction(store, 'readonly');
      const read = tx.objectStore(store).getAll();
      read.onerror = () => reject(read.error);
      read.onsuccess = () => { db.close(); resolve(read.result); };
    };
  }), [database, store] as const);
}

async function skipOnboarding(page: Page, ids: string[]) {
  await page.addInitScript(profileIds => {
    for (const id of profileIds) localStorage.setItem(`rudiment-profile-${id}:rudiment-onboarding-skipped`, 'true');
  }, ids);
}

test('Coach forgetting is independent from Performance clear and blocks late callback resurrection', async ({ page }) => {
  await page.goto('/');
  const result = await page.evaluate(async record => {
    const api = (window as unknown as { rudiment: Record<string, (...args: unknown[]) => Promise<any>> }).rudiment;
    const context = await api.getCoachHistoryContext();
    const current = { ...record, ...context };
    const first = await api.saveCoachLesson(current);
    const duplicate = await api.saveCoachLesson(current);
    await api.saveSession({ id: 'performance-survives-coach-forget', summary: { score: 91 } });
    await api.clearHistory();
    const afterPerformanceClear = await api.loadLatestCoachLesson(current.material);
    const newPerformance = { id: 'performance-survives-coach-forget', summary: { score: 91 } };
    await api.saveSession(newPerformance);
    const forgotten = await api.clearCoachHistory();
    const late = await api.saveCoachLesson(current);
    return {
      first,
      duplicate,
      afterPerformanceClear: afterPerformanceClear?.lesson_id,
      forgotten,
      late,
      epoch: (await api.getCoachHistoryContext())?.history_epoch,
      latest: await api.loadLatestCoachLesson(current.material),
      performance: await api.loadSessions(),
    };
  }, lesson('lesson-single', 'attempt-single'));

  expect(result.first).toEqual({ saved: true, expired: false });
  expect(result.duplicate).toMatchObject({ saved: false, duplicate: true });
  expect(result.afterPerformanceClear).toBe('lesson-single');
  expect(result.forgotten).toEqual({ cleared: true, epoch: 1 });
  expect(result.late).toEqual({ saved: false, stale: true });
  expect(result.epoch).toBe(1);
  expect(result.latest).toBeNull();
  expect(result.performance.map((record: { id: string }) => record.id)).toEqual(['performance-survives-coach-forget']);
});

test('first-player migration moves Coach history and its epoch into the personal database', async ({ page }) => {
  const seeded = lesson('lesson-migrated', 'attempt-migrated');
  seeded.history_epoch = 4;
  await seedDatabase(page, 'rudiment', {
    settingsEntries: [{ key: 'coachHistoryEpoch', value: 4 }],
    coachLessons: [seeded],
  });
  await page.goto('/');
  const registry = await page.evaluate(async () => {
    const api = (window as unknown as { rudiment: Record<string, (...args: unknown[]) => Promise<any>> }).rudiment;
    return api.enableMultiUser('Rowan');
  });
  await page.reload();
  const result = await page.evaluate(async () => {
    const api = (window as unknown as { rudiment: Record<string, (...args: unknown[]) => Promise<any>> }).rudiment;
    const latest = await api.loadLatestCoachLesson({
      exercise_id: 'groove-1',
      content_hash: 'sha256:abc',
      track: 2,
      source_bars: [0, 4, 1],
    });
    return { latest, epoch: await api.getCoachHistoryContext() };
  });
  const profileId = registry.activeId as string;
  expect(profileId).toBeTruthy();
  expect(result.latest).toMatchObject({ lesson_id: 'lesson-migrated', profile_id: profileId, history_epoch: 4 });
  expect(result.epoch?.history_epoch).toBe(4);
  expect(await readStore(page, 'rudiment', 'coachLessons')).toEqual([]);
  expect(await readStore(page, `rudiment-profile-${profileId}`, 'coachLessons')).toHaveLength(1);
  expect(await readStore(page, 'rudiment', 'settings')).not.toContainEqual({ key: 'coachHistoryEpoch', value: 4 });

  await page.evaluate(id => {
    const api = (window as unknown as { rudiment: { addProfile(name: string): Promise<unknown>; deleteProfile(id: string): Promise<unknown> } }).rudiment;
    return api.addProfile('Sam').then(() => api.deleteProfile(id));
  }, profileId);
  await expect.poll(async () => page.evaluate(() => indexedDB.databases().then(dbs => dbs.map(db => db.name))))
    .not.toContain(`rudiment-profile-${profileId}`);
});

test('Coach lesson reads remain isolated when two players share one installation', async ({ page }) => {
  const profileRegistry = {
    version: 1,
    multiUser: true,
    profiles: [{ id: 'a', name: 'Rowan' }, { id: 'b', name: 'Sam' }],
  };
  const rowan = lesson('lesson-rowan', 'attempt-rowan', undefined, 'a');
  const sam = lesson('lesson-sam', 'attempt-sam', undefined, 'b');
  await seedDatabase(page, 'rudiment', { settingsEntries: [{ key: 'profileRegistry', value: profileRegistry }] });
  await seedDatabase(page, 'rudiment-profile-a', { coachLessons: [rowan] });
  await seedDatabase(page, 'rudiment-profile-b', { coachLessons: [sam] });
  await skipOnboarding(page, ['a', 'b']);
  // Seed the session's active player only on the first load; selectProfile
  // persists its own choice in sessionStorage, and a re-pinning init script
  // would resurrect Rowan after the switch to Sam reloads the app.
  await page.addInitScript(() => {
    if (!sessionStorage.getItem('rudiment-active-profile')) sessionStorage.setItem('rudiment-active-profile', 'a');
  });
  await page.goto('/');
  const material = rowan.material;
  const loadedForRowan = await page.evaluate(async materialArg => {
    const api = (window as unknown as { rudiment: { loadLatestCoachLesson(value: unknown): Promise<any> } }).rudiment;
    return (await api.loadLatestCoachLesson(materialArg))?.lesson_id ?? null;
  }, material);
  expect(loadedForRowan).toBe('lesson-rowan');
  const renamed = await page.evaluate(async () => {
    const api = (window as unknown as { rudiment: { renameProfile(id: string, name: string): Promise<any> } }).rudiment;
    return api.renameProfile('b', 'Sammy');
  });
  expect(renamed.profiles.find((profile: { id: string }) => profile.id === 'b')?.name).toBe('Sammy');

  const switched = page.waitForEvent('load');
  await page.evaluate(() =>
    (window as unknown as { rudiment: { selectProfile(id: string): Promise<boolean> } }).rudiment.selectProfile('b'),
  ).catch(() => {});
  await switched;
  const loadedForSam = await page.evaluate(async materialArg => {
    const api = (window as unknown as { rudiment: { loadLatestCoachLesson(value: unknown): Promise<any> } }).rudiment;
    return (await api.loadLatestCoachLesson(materialArg))?.lesson_id ?? null;
  }, material);
  expect(loadedForSam).toBe('lesson-sam');
  const lateOldProfileWrite = await page.evaluate(record => {
    const api = (window as unknown as { rudiment: { saveCoachLesson(value: unknown): Promise<unknown> } }).rudiment;
    return api.saveCoachLesson({ ...record, lesson_id: 'lesson-late-rowan', attempt_id: 'attempt-late-rowan' });
  }, rowan);
  expect(lateOldProfileWrite).toEqual({ saved: false, profileMismatch: true });
  expect(await readStore(page, 'rudiment-profile-a', 'coachLessons')).toHaveLength(1);
  expect(await readStore(page, 'rudiment-profile-b', 'coachLessons')).toHaveLength(1);
});
