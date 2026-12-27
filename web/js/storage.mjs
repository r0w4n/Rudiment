// Storage, profiles and history: IndexedDB ownership, per-player isolation,
// the profile transition locks/write queues, favourites, session history,
// practice time and the storage-backed preferences. The bridge supplies the
// platform bits it still owns (stopping audio, downloads and MIDI preference
// cleanup) so this module never imports bridge.js.

import { openDB } from 'idb';
import { estimateDetailBytes, joinSessionRecord, splitSessionRecord } from './session-history.mjs';
import { mergeSessionRecord, parseHistoryExport } from './history-import.mjs';
import {
  coachLessonWriteDisposition,
  normalizeCoachLesson,
  retainCoachLessons,
} from './coach-history.mjs';

export function createStorage({ stopAudio, downloadJson, clearMidiPreference }) {
const DB_NAME = 'rudiment';
const DB_VERSION = 5;
function upgradeStores(db, _oldVersion, _newVersion, transaction) {
  if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
  // Per-hit detail (observed hits and the full result list) is large and is
  // not needed to render history. It lives beside the compact session record
  // so startup loads only the index; export rejoins it and nothing is lost.
  if (!db.objectStoreNames.contains('sessionDetails')) db.createObjectStore('sessionDetails', { keyPath: 'id' });
  if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
  if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
  if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
  // Warm-up history stays separate from ordinary sessions so generated
  // warm-ups never reach exercise high scores, mastery or learning paths.
  if (!db.objectStoreNames.contains('warmUpSessions')) db.createObjectStore('warmUpSessions', { keyPath: 'id' });
  const lessons = db.objectStoreNames.contains('coachLessons')
    ? transaction.objectStore('coachLessons')
    : db.createObjectStore('coachLessons', { keyPath: 'lesson_id' });
  if (!lessons.indexNames.contains('completed_at_ms')) lessons.createIndex('completed_at_ms', 'completed_at_ms');
  if (!lessons.indexNames.contains('attempt_id')) lessons.createIndex('attempt_id', 'attempt_id', { unique: true });
}
// The `rudiment` database always owns installation-wide data: the MIDI device
// profiles and, in multi-user mode, the MIDI settings plus the profile
// registry. In single-user mode it keeps every existing store exactly as
// before, so an upgrade is invisible. Each local player then gets an
// independent database for personal settings, history and imports.
const dbPromise = openDB(DB_NAME, DB_VERSION, { upgrade: upgradeStores });

// ---- Local player profiles (issue 391) -------------------------------------
// Global: MIDI device configuration and MIDI-related calibration settings.
// Per profile: everything else (settings, adaptive state, history, stats,
// favourites, practice time and imported files).
const PROFILE_REGISTRY_KEY = 'profileRegistry';
const PROFILE_DB_PREFIX = 'rudiment-profile-';
const ACTIVE_PROFILE_SESSION_KEY = 'rudiment-active-profile';
const PROFILE_MIRROR_KEY = 'rudiment-profiles';
const GLOBAL_SETTING_KEYS = new Set(['latencyMs', 'onTimeMs', 'excellentMs', 'snareNote', 'snareChannel', 'midiBindings']);
const PERSONAL_LOCAL_KEYS = ['rudiment-visualisation', 'rudiment-notation-theme', 'rudiment-onboarding-skipped', 'rudiment-library-filters'];
const readSessionProfile = () => { try { return sessionStorage.getItem(ACTIVE_PROFILE_SESSION_KEY); } catch { return null; } };
const writeSessionProfile = id => { try { if (id) sessionStorage.setItem(ACTIVE_PROFILE_SESSION_KEY, id); else sessionStorage.removeItem(ACTIVE_PROFILE_SESSION_KEY); } catch { /* storage optional */ } };
const readProfileMirror = () => { try { return JSON.parse(localStorage.getItem(PROFILE_MIRROR_KEY) || 'null'); } catch { return null; } };
function writeProfileMirror(registry) {
  try {
    if (registry?.multiUser) localStorage.setItem(PROFILE_MIRROR_KEY, JSON.stringify({ multiUser: true, profiles: registry.profiles }));
    else localStorage.removeItem(PROFILE_MIRROR_KEY);
  } catch { /* storage optional */ }
}
// A synchronous mirror makes per-profile localStorage preferences available
// during the first render, before IndexedDB has answered.
const bootMirror = readProfileMirror();
const profiles = {
  registry: bootMirror ? { multiUser: true, profiles: bootMirror.profiles || [] } : null,
  multiUser: Boolean(bootMirror?.multiUser),
  activeId: readSessionProfile(),
  ready: null,
};
if (profiles.multiUser) {
  const list = profiles.registry.profiles;
  if (list.length === 1) profiles.activeId = list[0].id;
  else if (!list.some(profile => profile.id === profiles.activeId)) profiles.activeId = null;
}
// Before a player is chosen there is no active profile, so personal keys must
// not fall back to the legacy single-user entries: those belong to whichever
// player existed before multi-user mode and would leak one player's choices
// into the shared startup screen. A dedicated pending namespace keeps the
// pre-selection setup independent of every player.
const personalLocalKey = name => {
  if (!profiles.multiUser) return name;
  if (profiles.activeId) return `${PROFILE_DB_PREFIX}${profiles.activeId}:${name}`;
  return `${PROFILE_DB_PREFIX}pending:${name}`;
};
let profileDbPromise = null;
let profileDbOwner = null;
const profileDb = id => openDB(`${PROFILE_DB_PREFIX}${id}`, DB_VERSION, { upgrade: upgradeStores });
// Reuse the open database only for the profile it was opened for; a stale tab
// that discovers another player under the lock must not keep writing to the
// previous choice's database.
function activeProfileDb(id) {
  if (profileDbOwner !== id || !profileDbPromise) {
    if (profileDbPromise && profileDbOwner !== id) {
      profileDbPromise.then(db => { try { db.close(); } catch { /* already closed */ } }).catch(() => {});
    }
    profileDbPromise = profileDb(id);
    profileDbOwner = id;
  }
  return profileDbPromise;
}
profiles.ready = (async () => {
  try {
    let registry = (await (await dbPromise).get('settings', PROFILE_REGISTRY_KEY))?.value || null;
    if (!registry?.multiUser) {
      profiles.registry = null; profiles.multiUser = false; profiles.activeId = null;
      writeProfileMirror(null);
      return;
    }
    registry = await reconcileProfileRegistry(registry);
    profiles.registry = registry; profiles.multiUser = true;
    writeProfileMirror(registry);
    const list = registry.profiles || [];
    let id = profiles.activeId;
    if (list.length === 1) id = list[0].id;
    if (!id || !list.some(profile => profile.id === id)) {
      profiles.activeId = null; writeSessionProfile(null);
      return;
    }
    profiles.activeId = id;
    profileDbPromise = profileDb(id);
    profileDbOwner = id;
    await profileDbPromise;
    // The choice is one-shot: it survives only the reload that loads this
    // player's data, so the next fresh launch asks again instead of silently
    // reopening the previous player.
    writeSessionProfile(null);
  } catch {
    // A damaged registry falls back to the existing single-user stores rather
    // than making the app unusable; no personal data is discarded.
    profiles.registry = null; profiles.multiUser = false; profiles.activeId = null;
  }
})();
// ---- Profile write coordination --------------------------------------------
// Migration, deletion and switching must not overlap personal writes. A
// same-tab gate stops new writes while a transition owns the stores, and a Web
// Lock (where the browser supports it) extends the same guarantee to other
// tabs: ordinary personal writes take it shared, transitions take it
// exclusive. Without Web Locks the in-tab gate still protects this page.
const PROFILE_DATA_LOCK = 'rudiment-profile-data';
let profileTransitionGate = null;
let profileTransition = Promise.resolve();
function withProfileLock(mode, task) {
  const locks = globalThis.navigator?.locks;
  if (locks?.request) return locks.request(PROFILE_DATA_LOCK, { mode }, task);
  return task();
}
function runProfileTransition(task) {
  const run = profileTransition.then(task, task);
  profileTransition = run.catch(() => {});
  return run;
}
function beginProfileTransitionGate() {
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  profileTransitionGate = gate;
  return () => {
    if (profileTransitionGate === gate) profileTransitionGate = null;
    release();
  };
}
const waitForProfileTransition = gate => (gate ? gate : Promise.resolve());
// Every independent personal write is tracked so a switch or migration can
// settle it before reloading, and so its rejection is reported instead of
// being lost behind a reload.
const pendingPersonalWrites = new Set();
const personalWriteErrors = [];
function trackPersonalWrite(promise) {
  const tracked = Promise.resolve(promise)
    .catch(error => { personalWriteErrors.push(error); })
    .finally(() => pendingPersonalWrites.delete(tracked));
  pendingPersonalWrites.add(tracked);
  return promise;
}
async function settlePersonalWrites() {
  while (pendingPersonalWrites.size) await Promise.all([...pendingPersonalWrites]);
  const error = personalWriteErrors.shift();
  personalWriteErrors.length = 0;
  if (error && error.name !== 'ProfileRequiredError') throw error;
}
// Personal data lives in the active profile database. While the player picker
// is blocking there is no active profile, so personal reads are empty and
// writes are ignored instead of leaking into another player's stores.
async function dataDb() {
  await profiles.ready;
  if (!profiles.multiUser) return dbPromise;
  if (!profiles.activeId || !profileDbPromise) return null;
  return profileDbPromise;
}
// Another tab may enable multi-user (and migrate the shared record) after this
// tab booted. The cached boot state would then classify personal writes as
// shared, so every personal write re-reads the authoritative registry while it
// holds the shared lock and routes from that, never from the cache alone.
async function authoritativeProfile(requireActive = true) {
  await profiles.ready;
  const db = await dbPromise;
  const registryValue = (await db.get('settings', PROFILE_REGISTRY_KEY))?.value || null;
  if (!registryValue?.multiUser) {
    profiles.registry = null;
    profiles.multiUser = false;
    profiles.activeId = null;
    profileDbPromise = null;
    profileDbOwner = null;
    writeProfileMirror(null);
    return { multiUser: false, activeId: null, db };
  }
  const list = registryValue.profiles || [];
  let activeId = profiles.activeId;
  // Only a tab that booted in single-user mode may adopt the sole remaining
  // profile without an explicit selection: that is the migration case. A tab
  // that booted multi-user keeps an explicit null as "no owner".
  if (!profiles.multiUser && list.length === 1) activeId = list[0].id;
  profiles.registry = registryValue;
  profiles.multiUser = true;
  writeProfileMirror(registryValue);
  if (!activeId || !list.some(profile => profile.id === activeId)) {
    // Pre-selection setup may still persist installation-wide settings, but a
    // personal write has no owner: callers that write personal data report
    // this instead of falling back to the shared record.
    if (requireActive) {
      const error = new Error('Choose a player before saving.');
      error.name = 'ProfileRequiredError';
      throw error;
    }
    return { multiUser: true, activeId: null, db: null };
  }
  profiles.activeId = activeId;
  return { multiUser: true, activeId, db: await activeProfileDb(activeId) };
}
function withDataStore(store, mode, task) {
  // Capture the gate at call time: writes issued before a transition may
  // finish, while writes issued after it wait for the new profile state.
  const gate = profileTransitionGate;
  const run = async () => {
    await waitForProfileTransition(gate);
    const promise = await dataDb();
    if (!promise) return undefined;
    const db = await promise, tx = db.transaction(store, mode);
    const result = await task(tx.store);
    await tx.done;
    return result;
  };
  if (mode !== 'readwrite') return run();
  return trackPersonalWrite(
    (async () => {
      await waitForProfileTransition(gate);
      return withProfileLock('shared', async () => {
        // Re-read the registry under the lock: a concurrent tab may have
        // migrated this installation to multi-user since boot.
        const routing = await authoritativeProfile();
        const tx = routing.db.transaction(store, mode);
        const result = await task(tx.store);
        await tx.done;
        return result;
      });
    })(),
  );
}
const registry = async () => {
  await profiles.ready;
  return (await (await dbPromise).get('settings', PROFILE_REGISTRY_KEY))?.value || null;
};
async function saveRegistry(value) {
  const db = await dbPromise;
  await db.put('settings', { key: PROFILE_REGISTRY_KEY, value });
  profiles.registry = value; profiles.multiUser = Boolean(value?.multiUser);
  writeProfileMirror(value);
  return value;
}
const newProfileId = () => (globalThis.crypto?.randomUUID?.() || `player-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`);
function splitSettings(value, multiUser = profiles.multiUser) {
  if (!multiUser) return { global: value, personal: null };
  const global = {}, personal = {};
  for (const [key, entry] of Object.entries(value || {})) (GLOBAL_SETTING_KEYS.has(key) ? global : personal)[key] = entry;
  return { global, personal };
}
// Settings writes are serialised. Autosave, last-import bookkeeping and reset
// all touch the same record, and overlapping read-modify-write transactions
// could otherwise commit an older snapshot over a newer one. Each operation
// resolves only after its IndexedDB transaction completes, and a rejection is
// propagated to the caller instead of being reported as success.
let settingsWrites=Promise.resolve();
function queueSettingsWrite(task){
  const write=settingsWrites.then(task,task);
  settingsWrites=write.catch(()=>{});
  return write;
}
async function writeStore(dbPromiseValue,store,mutate){
  const db=await dbPromiseValue,tx=db.transaction(store,'readwrite');
  try{await mutate(tx.store);}catch(error){
    // Settle the transaction before rethrowing so its abort cannot surface
    // later as an unhandled rejection.
    try{tx.abort();}catch{}
    await tx.done.catch(()=>{});
    throw error;
  }
  await tx.done;
}
function saveSettings(value){
  const gate=profileTransitionGate;
  return trackPersonalWrite(queueSettingsWrite(async()=>{
    await waitForProfileTransition(gate);
    await profiles.ready;
    await withProfileLock('shared',async()=>{
      // The split is decided from the authoritative registry inside the lock,
      // not from this tab's boot-time view (issue #631). Before a player is
      // chosen only the installation-wide part can be persisted.
      const routing=await authoritativeProfile(false);
      const {global,personal}=splitSettings(value,routing.multiUser);
      await writeStore(dbPromise,'settings',store=>store.put({key:'app',value:global}));
      if(personal&&routing.activeId){
        await writeStore(routing.db,'settings',store=>store.put({key:'app',value:personal}));
      }
    });
  }));
}
async function loadSettings(){
  await profiles.ready;
  const db=await dbPromise;
  const global=(await db.get('settings','app'))?.value||{};
  if(!profiles.multiUser||!profiles.activeId||!profileDbPromise)return global;
  const personal=(await (await profileDbPromise).get('settings','app'))?.value||{};
  // Only installation-wide keys come from the shared record; a stale base
  // value for a personal key can never shadow the profile's own value.
  const merged={...personal};
  for(const key of GLOBAL_SETTING_KEYS)if(key in global)merged[key]=global[key];
  return merged;
}
function saveLastImport(hash){
  // Last-import bookkeeping shares the single `app` settings record with
  // autosave, so it must join the same serialised queue instead of racing it.
  const gate=profileTransitionGate;
  return trackPersonalWrite(queueSettingsWrite(async()=>{
    await waitForProfileTransition(gate);
    await profiles.ready;
    await withProfileLock('shared',async()=>{
      const routing=await authoritativeProfile();
      const db=routing.db,tx=db.transaction('settings','readwrite');
      const current=await tx.store.get('app');
      await tx.store.put({key:'app',value:{...(current?.value||{}),lastImportHash:hash||null}});
      await tx.done;
    });
  }));
}
// Favourite exercises persist in the settings store (issue 117): built-in
// entries keep their stable catalogue IDs, personal imports their content
// hash, so a favourite survives reloads and retired entries are pruned on
// load by the application.
async function loadFavourites(){return (await withDataStore('settings','readonly',store=>store.get('favourites')))?.value||{builtin:[],personal:[]};}
async function saveFavourites(value){return withDataStore('settings','readwrite',store=>store.put({key:'favourites',value}));}
const put = async (store, value) => withDataStore(store, 'readwrite', objectStore => objectStore.put(value));
const all = async store => (await withDataStore(store, 'readonly', objectStore => objectStore.getAll())) || [];
// Session history is stored in two parts: the compact record used by every
// view, and the per-hit detail used by export. Splitting on write keeps a
// reload from materialising every observed hit and result in memory; it never
// discards them, and legacy records that still carry the detail inline keep
// working because export falls back to their embedded fields.
const sessionStores = ['sessions', 'sessionDetails'];
function saveSession(record) {
  const { session, detail } = splitSessionRecord(record);
  const gate = profileTransitionGate;
  return trackPersonalWrite((async () => {
    await waitForProfileTransition(gate);
    return withProfileLock('shared', async () => {
      const routing = await authoritativeProfile();
      const db = routing.db, tx = db.transaction(sessionStores, 'readwrite');
      await tx.objectStore('sessions').put(session);
      await tx.objectStore('sessionDetails').put(detail);
      await tx.done;
    });
  })());
}
async function loadSessionDetail(id) {
  // C10 asks for one candidate at Coach entry, not the whole history at
  // startup. Read its split detail and compact row in one profile-scoped
  // transaction; older records that still carry detail inline remain
  // verifiable without materialising any other session.
  const gate = profileTransitionGate;
  await waitForProfileTransition(gate);
  const promise = await dataDb();
  if (!promise) return undefined;
  const db = await promise, tx = db.transaction(sessionStores, 'readonly');
  const detail = await tx.objectStore('sessionDetails').get(id);
  const session = await tx.objectStore('sessions').get(id);
  await tx.done;
  if (!session) return undefined;
  return {
    id: session.id,
    endedAt: session.endedAt,
    observed: detail?.observed || session.observed || [],
    results: detail?.results || session.summary?.results || [],
  };
}
const COACH_HISTORY_EPOCH_KEY = 'coachHistoryEpoch';
async function pruneCoachLessonsInStore(store, nowMs = Date.now()) {
  const allLessons = await store.getAll();
  const retained = retainCoachLessons(allLessons, nowMs);
  const retainedIds = new Set(retained.map(record => record.lesson_id));
  for (const record of allLessons) {
    if (!retainedIds.has(record.lesson_id)) await store.delete(record.lesson_id);
  }
  return retained;
}
function getCoachHistoryContext() {
  const gate = profileTransitionGate;
  return waitForProfileTransition(gate).then(() => withProfileLock('shared', async () => {
    const routing = await authoritativeProfile(false);
    if (!routing?.db) return null;
    const saved = await routing.db.get('settings', COACH_HISTORY_EPOCH_KEY);
    return {
      profile_id: routing.multiUser ? routing.activeId : 'single-user',
      history_epoch: Number.isSafeInteger(saved?.value) && saved.value >= 0 ? saved.value : 0,
    };
  }));
}
function saveCoachLesson(value) {
  const lesson = normalizeCoachLesson(value);
  const gate = profileTransitionGate;
  return trackPersonalWrite((async () => {
    await waitForProfileTransition(gate);
    return withProfileLock('shared', async () => {
      const routing = await authoritativeProfile();
      const tx = routing.db.transaction(['coachLessons', 'settings'], 'readwrite');
      const lessons = tx.objectStore('coachLessons');
      try {
        const profileId = routing.multiUser ? routing.activeId : 'single-user';
        if (lesson.profile_id !== profileId) {
          await tx.done;
          return { saved: false, profileMismatch: true };
        }
        const savedEpoch = await tx.objectStore('settings').get(COACH_HISTORY_EPOCH_KEY);
        const currentEpoch = Number.isSafeInteger(savedEpoch?.value) && savedEpoch.value >= 0 ? savedEpoch.value : 0;
        if (lesson.history_epoch !== currentEpoch) {
          await tx.done;
          return { saved: false, stale: true };
        }
        const attemptLessonId = await lessons.index('attempt_id').getKey(lesson.attempt_id);
        const existing = await lessons.get(lesson.lesson_id);
        const disposition = coachLessonWriteDisposition(existing, attemptLessonId, lesson);
        if (disposition.kind !== 'save') {
          await tx.done;
          return { saved: false, duplicate: disposition.kind === 'duplicate', stale: disposition.kind === 'stale', conflict: disposition.kind === 'attempt-conflict' };
        }
        await lessons.put(lesson);
        const retained = await pruneCoachLessonsInStore(lessons);
        const retainedIds = new Set(retained.map(record => record.lesson_id));
        await tx.done;
        return {
          saved: retainedIds.has(lesson.lesson_id),
          expired: !retainedIds.has(lesson.lesson_id),
        };
      } catch (error) {
        try { tx.abort(); } catch { /* already settled */ }
        await tx.done.catch(() => {});
        throw error;
      }
    });
  })());
}
function loadLatestCoachLesson(material) {
  if (!material || typeof material !== 'object') return Promise.resolve(null);
  // Cleanup reads only bounded compact Coach summaries and runs on a history
  // lookup, never on the MIDI/render path. The store is capped after each save
  // as well, so the fallback cannot materialize a raw hit stream.
  return withDataStore('coachLessons', 'readwrite', async store => {
    const retained = await pruneCoachLessonsInStore(store);
    for (const lesson of retained) {
      const identity = lesson.material;
      if (
        identity.exercise_id === material.exercise_id
        && identity.content_hash === material.content_hash
        && identity.track === material.track
        && Array.isArray(material.source_bars)
        && identity.source_bars.length === material.source_bars.length
        && identity.source_bars.every((bar, index) => bar === material.source_bars[index])
      ) return lesson;
    }
    return null;
  });
}
function clearCoachHistory() {
  return runProfileTransition(async () => {
    const release = beginProfileTransitionGate();
    const writesAtBoundary = [...pendingPersonalWrites];
    try {
      // Wait only for writes that started before the gate. Later saves capture
      // the gate and cannot run until the epoch has advanced and the clear is
      // committed, so a late terminal callback cannot resurrect forgotten data.
      await Promise.all(writesAtBoundary);
      return await withProfileLock('exclusive', async () => {
        const routing = await authoritativeProfile(false);
        if (!routing?.db) return { cleared: false, profileRequired: routing?.multiUser === true };
        const tx = routing.db.transaction(['coachLessons', 'settings'], 'readwrite');
        const saved = await tx.objectStore('settings').get(COACH_HISTORY_EPOCH_KEY);
        const currentEpoch = Number.isSafeInteger(saved?.value) && saved.value >= 0 ? saved.value : 0;
        const nextEpoch = currentEpoch + 1;
        await tx.objectStore('coachLessons').clear();
        await tx.objectStore('settings').put({ key: COACH_HISTORY_EPOCH_KEY, value: nextEpoch });
        await tx.done;
        return { cleared: true, epoch: nextEpoch };
      });
    } finally {
      release();
    }
  });
}
// Warm-up history is a compact, separate record: the same per-profile database
// scoping applies, but nothing here is joined into exercise history or stats.
function saveWarmUpSession(record) {
  return put('warmUpSessions', record);
}
function loadWarmUpSessions() {
  return all('warmUpSessions');
}
// Startup reads sessions in key-ordered pages instead of getAll, so a legacy
// record that still carries its per-hit detail inline is deserialised one page
// at a time and never all at once. The stats are a deterministic proxy (the
// documented per-hit weights) for how much inline detail was held at peak; they
// are diagnostics only and never affect what is stored.
const sessionLoadStats = { pages: 0, records: 0, peakRecords: 0, detailBytes: 0, peakDetailBytes: 0, finished: false };
async function loadSessionPage(afterId, limit) {
  const promise = await dataDb();
  if (!promise) return [];
  const db = await promise, tx = db.transaction('sessions', 'readonly');
  const range = afterId == null ? undefined : IDBKeyRange.lowerBound(afterId, true);
  const page = [];
  let cursor = await tx.store.openCursor(range);
  while (cursor && page.length < limit) {
    page.push(cursor.value);
    cursor = await cursor.continue();
  }
  await tx.done;
  const detailBytes = page.reduce((sum, record) => sum + estimateDetailBytes(record), 0);
  sessionLoadStats.pages += 1;
  sessionLoadStats.records += page.length;
  sessionLoadStats.peakRecords = Math.max(sessionLoadStats.peakRecords, page.length);
  sessionLoadStats.detailBytes += detailBytes;
  sessionLoadStats.peakDetailBytes = Math.max(sessionLoadStats.peakDetailBytes, detailBytes);
  if (page.length < limit) sessionLoadStats.finished = true;
  return page;
}
async function exportHistory() {
  const promise = await dataDb();
  if (!promise) return;
  const db = await promise, tx = db.transaction(sessionStores, 'readonly');
  const sessions = await tx.objectStore('sessions').getAll();
  const details = await tx.objectStore('sessionDetails').getAll();
  await tx.done;
  const byId = new Map(details.map(detail => [detail.id, detail]));
  const records = sessions.map(session => joinSessionRecord(session, byId.get(session.id)));
  downloadJson(JSON.stringify(records, null, 2), 'rudiment-history.json');
}
// Issue 463, sequencing step 1: importing an export merges immutable session
// facts by id (see history-import.mjs) instead of replacing the local store.
// The file is fully validated before the first write, and the whole merge is
// one IndexedDB transaction that joins the normal personal-write coordination.
const HISTORY_IMPORT_MAX_BYTES = 16 * 1024 * 1024;
function chooseJsonFile() {
  return new Promise(resolve => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.json,application/json';
    input.onchange = () => resolve(input.files?.[0] || null);
    input.click();
  });
}
async function importHistory() {
  const file = await chooseJsonFile();
  if (!file) return null;
  if (file.size > HISTORY_IMPORT_MAX_BYTES) {
    throw new Error(`History files larger than ${HISTORY_IMPORT_MAX_BYTES / 1024 / 1024} MB are not supported.`);
  }
  const parsed = parseHistoryExport(await file.text());
  const gate = profileTransitionGate;
  return trackPersonalWrite((async () => {
    await waitForProfileTransition(gate);
    return withProfileLock('shared', async () => {
      const routing = await authoritativeProfile(false);
      if (!routing.db) {
        const error = new Error('Choose a player before importing history.');
        error.name = 'ProfileRequiredError';
        throw error;
      }
      const db = routing.db, tx = db.transaction(sessionStores, 'readwrite');
      const sessions = tx.objectStore('sessions'), details = tx.objectStore('sessionDetails');
      let added = 0, updated = 0, unchanged = 0;
      for (const record of parsed.records) {
        const existing = await sessions.get(record.id);
        const existingFull = existing ? joinSessionRecord(existing, await details.get(record.id)) : null;
        const { record: winner, action } = mergeSessionRecord(existingFull, record);
        if (action === 'added') added += 1;
        else if (action === 'updated') updated += 1;
        else { unchanged += 1; continue; }
        const { session, detail } = splitSessionRecord(winner);
        await sessions.put(session);
        await details.put(detail);
      }
      await tx.done;
      return { added, updated, unchanged, fileName: file.name, schemaVersion: parsed.schemaVersion };
    });
  })());
}
// Practice duration is wall-clock time only while the musical transport is
// playing. Checkpoints are persisted independently of completed performances,
// so an interrupted run still contributes without re-counting on resume.
const practiceTime={
  since:null,timer:null,pending:0,error:null,writes:Promise.resolve(),
  checkpoint(){
    if(this.since===null)return;
    const now=performance.now();this.pending+=Math.max(0,now-this.since);this.since=now;
    this.writes=this.writes.catch(()=>{}).then(()=>withProfileLock('shared',async()=>{
      const increment=this.pending;if(!increment)return;
      const routing=await authoritativeProfile(false);
      if(!routing?.db){this.pending-=increment;this.error=null;return;}
      const db=routing.db,tx=db.transaction('settings','readwrite');
      const saved=await tx.store.get('practiceTime');
      const total=Number(saved?.value)||0;
      await tx.store.put({key:'practiceTime',value:total+increment});await tx.done;
      this.pending-=increment;this.error=null;
    })).catch(error=>{this.error=error;});
  },
  // iPadOS Safari commits IndexedDB readwrite transactions on the main
  // thread's schedule, so a 5 s cadence put one on that schedule during
  // otherwise idle playback; an iPad field report of lock-step playhead
  // hitches matched that periodic signature. stop() (pause, navigation,
  // visibility change, pagehide) still persists immediately, so only a hard
  // crash can lose up to 30 s of wall-clock duration — a counter, not scored
  // history. Desktop WebKit pacing measurements do not reproduce the hitch,
  // so on-device confirmation is still required.
  start(){if(this.since!==null)return;this.since=performance.now();this.timer=setInterval(()=>this.checkpoint(),30000);},
  stop(){if(this.since===null)return;this.checkpoint();this.since=null;clearInterval(this.timer);this.timer=null;},
  async read(){if(this.since!==null)this.checkpoint();await this.writes;if(this.error)throw this.error;const routing=await authoritativeProfile(false);if(!routing?.db)return 0;return Number((await routing.db.get('settings','practiceTime'))?.value)||0;},
  async clearHistory(){this.stop();await this.writes;if(this.error)throw this.error;const routing=await authoritativeProfile(false);if(!routing?.db)return;const db=routing.db,tx=db.transaction(['sessions','sessionDetails','warmUpSessions','settings'],'readwrite');await tx.objectStore('sessions').clear();await tx.objectStore('sessionDetails').clear();await tx.objectStore('warmUpSessions').clear();await tx.objectStore('settings').delete('practiceTime');await tx.done;}
};
document.addEventListener('visibilitychange',()=>{if(document.visibilityState==='hidden')practiceTime.stop();});
window.addEventListener('pagehide',()=>practiceTime.stop());
function savedHighwayMode(){try{return localStorage.getItem(personalLocalKey('rudiment-visualisation'))==='highway';}catch{return false;}}
function saveHighwayMode(selected){try{localStorage.setItem(personalLocalKey('rudiment-visualisation'),selected?'highway':'notation');}catch{/* Storage is optional. */}}
function savedNotationTheme(){try{return localStorage.getItem(personalLocalKey('rudiment-notation-theme'))!=='light';}catch{return true;}}
// First-run onboarding opt-out. Only a checked "Don't show me this again" is
// persisted; an unchecked dismissal stays session-only, so the flag's absence
// means onboarding should be offered again next session.
function savedOnboardingSkip(){try{return localStorage.getItem(personalLocalKey('rudiment-onboarding-skipped'))==='true';}catch{return false;}}
function saveOnboardingSkip(skip){try{localStorage.setItem(personalLocalKey('rudiment-onboarding-skipped'),skip?'true':'false');}catch{/* Storage is optional. */}}
function saveNotationTheme(dark){try{localStorage.setItem(personalLocalKey('rudiment-notation-theme'),dark?'dark':'light');}catch{/* Storage is optional. */}}
// Library filter selections persist in local storage (issue 117 feedback): a
// JSON object or `null` when the filters are cleared back to their defaults.
function savedLibraryFilters(){try{return JSON.parse(localStorage.getItem(personalLocalKey('rudiment-library-filters'))||'null');}catch{return null;}}
function saveLibraryFilters(value){try{const key=personalLocalKey('rudiment-library-filters');if(value==null){localStorage.removeItem(key);}else{localStorage.setItem(key,JSON.stringify(value));}}catch{/* Storage is optional. */}}
function registrySnapshot(value){
  const list=value?.profiles||[];
  // activeId is runtime state: report only a player the bridge has actually
  // loaded. Inferring one for a lone profile would let the UI close the picker
  // while personal writes still have no database to land in.
  const activeId=profiles.activeId||null;
  return {multiUser:Boolean(value?.multiUser),profiles:list.map(({id,name})=>({id,name})),activeId,needsSelection:Boolean(value?.multiUser)&&list.length>1&&!activeId};
}
async function loadProfileRegistry(){
  await profiles.ready;
  return registrySnapshot(await registry());
}
// Persist everything the outgoing player may still have queued before the page
// is replaced. Practice time is checkpointed first, then the settings queue and
// every independent personal write is allowed to settle; a failure is reported
// instead of being hidden behind the reload.
async function flushPersonalState(){
  try{practiceTime.stop();}catch{/* optional */}
  try{stopAudio();}catch{/* optional */}
  await settingsWrites;
  await practiceTime.writes;
  if(practiceTime.error)throw practiceTime.error;
  await settlePersonalWrites();
}
async function selectProfile(id){
  const list=profiles.registry?.profiles||[];
  if(!list.some(profile=>profile.id===id))return false;
  await flushPersonalState();
  writeSessionProfile(id);location.reload();
  return true;
}
async function switchUser(){await flushPersonalState();writeSessionProfile(null);location.reload();}
// A blocked IndexedDB delete request cannot be cancelled, so a late success
// still finalises the registry instead of leaving an orphaned player entry.
function deleteProfileDatabase(name,onLateSuccess){
  return new Promise((resolve,reject)=>{
    const request=indexedDB.deleteDatabase(name);
    let blocked=false;
    request.onerror=()=>reject(request.error||new Error(`Could not delete ${name}.`));
    request.onblocked=()=>{blocked=true;reject(new Error('Close Rudiment in other tabs, then delete the player again.'));};
    request.onsuccess=()=>{if(blocked){onLateSuccess?.();}else{resolve();}};
  });
}
async function finalizeDeletedProfile(id){
  try{
    const current=await registry();
    if(!current?.multiUser||!current.profiles.some(profile=>profile.id===id))return;
    await saveRegistry({...current,profiles:current.profiles.filter(profile=>profile.id!==id)});
    if(profiles.activeId===id){profiles.activeId=null;writeSessionProfile(null);}
    try{for(const key of PERSONAL_LOCAL_KEYS)localStorage.removeItem(`${PROFILE_DB_PREFIX}${id}:${key}`);}catch{/* Storage is optional. */}
  }catch{/* Best effort; startup reconciliation also handles an orphaned entry. */}
}
// A blocked deletion can finish after this tab closes. Prune registry entries
// whose database is genuinely gone so the picker never offers a player with no
// data behind it; when every database is missing keep the registry untouched
// rather than discarding it on incomplete information.
async function reconcileProfileRegistry(value){
  if(!value?.multiUser||!globalThis.indexedDB?.databases)return value;
  let names;
  try{names=new Set((await indexedDB.databases()).map(database=>database.name));}catch{return value;}
  const kept=value.profiles.filter(profile=>names.has(`${PROFILE_DB_PREFIX}${profile.id}`));
  if(kept.length===value.profiles.length||kept.length===0)return value;
  const next={...value,profiles:kept};
  try{
    const db=await dbPromise;
    await db.put('settings',{key:PROFILE_REGISTRY_KEY,value:next});
    for(const profile of value.profiles){
      if(kept.some(entry=>entry.id===profile.id))continue;
      for(const key of PERSONAL_LOCAL_KEYS)localStorage.removeItem(`${PROFILE_DB_PREFIX}${profile.id}:${key}`);
    }
  }catch{return value;}
  return next;
}
async function copyStore(source,target,store){
  const values=await source.getAll(store);
  if(values.length){
    const tx=target.transaction(store,'readwrite');
    for(const value of values)tx.store.put(value);
    await tx.done;
  }
  if(await target.count(store)<values.length)throw new Error(`Could not copy ${store}.`);
  return values.length;
}
// Stop the outgoing session and block new personal writes, then let every
// already-issued write settle before a transition takes the exclusive lock.
async function beginProfileHandover(){
  try{practiceTime.stop();}catch{/* optional */}
  try{stopAudio();}catch{/* optional */}
  await settingsWrites;
  await practiceTime.writes;
  if(practiceTime.error)throw practiceTime.error;
  const release=beginProfileTransitionGate();
  await Promise.all([...pendingPersonalWrites]);
  return release;
}
function enableMultiUser(name){
  // Concurrent attempts (including from another tab through the Web Lock)
  // serialise; the second one sees the installed registry and does nothing.
  return runProfileTransition(async()=>{
    await profiles.ready;
    const existing=await registry();
    if(existing?.multiUser)return registrySnapshot(existing);
    const release=await beginProfileHandover();
    try{
      return await withProfileLock('exclusive',async()=>{
        const current=await registry();
        if(current?.multiUser)return registrySnapshot(current);
        const db=await dbPromise;
        const id=newProfileId();
        const target=await profileDb(id);
        const migratedStores=['sessions','sessionDetails','warmUpSessions','imports','coachLessons'];
        let handedOver=false;
        try{
          for(const store of migratedStores)await copyStore(db,target,store);
          const migratedCoachLessons=await target.getAll('coachLessons');
          if(migratedCoachLessons.length){
            const lessons=target.transaction('coachLessons','readwrite');
            for(const record of migratedCoachLessons)await lessons.store.put({...record,profile_id:id});
            await lessons.done;
          }
          const app=(await db.get('settings','app'))?.value||{};
          // The migration always starts from a single-user record, so split it
          // explicitly instead of relying on the mode-sensitive splitSettings.
          const globalSettings={},personalSettings={};
          for(const [key,value] of Object.entries(app))(GLOBAL_SETTING_KEYS.has(key)?globalSettings:personalSettings)[key]=value;
          await target.put('settings',{key:'app',value:personalSettings});
          for(const key of ['favourites','practiceTime',COACH_HISTORY_EPOCH_KEY]){
            const saved=await db.get('settings',key);
            if(saved)await target.put('settings',saved);
          }
          // Copy personal localStorage preferences only after confirming each
          // one. A storage failure aborts before any source data is cleared.
          const migratedLocal=[];
          for(const key of PERSONAL_LOCAL_KEYS){
            const saved=localStorage.getItem(key);
            if(saved===null)continue;
            const migratedKey=`${PROFILE_DB_PREFIX}${id}:${key}`;
            localStorage.setItem(migratedKey,saved);
            if(localStorage.getItem(migratedKey)!==saved)throw new Error(`Could not migrate ${key}.`);
            migratedLocal.push(key);
          }
          target.close();
          const value={version:1,multiUser:true,profiles:[{id,name}]};
          // The copy above is committed and verified, so the handover is one
          // atomic main-database transaction: install the registry, keep only
          // shared MIDI settings and remove the personal originals. A failure
          // leaves the single-user data untouched.
          const tx=db.transaction([...migratedStores,'settings'],'readwrite');
          for(const store of migratedStores)await tx.objectStore(store).clear();
          await tx.objectStore('settings').put({key:'app',value:globalSettings});
          for(const key of ['favourites','practiceTime',COACH_HISTORY_EPOCH_KEY])await tx.objectStore('settings').delete(key);
          await tx.objectStore('settings').put({key:PROFILE_REGISTRY_KEY,value});
          await tx.done;
          handedOver=true;
          profiles.registry=value;profiles.multiUser=true;writeProfileMirror(value);
          profiles.activeId=id;writeSessionProfile(id);
          for(const key of migratedLocal){try{localStorage.removeItem(key);}catch{/* keep the duplicate rather than lose it */}}
          return registrySnapshot(value);
        }catch(error){
          try{target.close();}catch{/* already closed */}
          if(!handedOver){
            // The source is untouched; discard the unreferenced partial copy.
            try{await deleteProfileDatabase(`${PROFILE_DB_PREFIX}${id}`);}catch{/* retry later */}
          }
          throw error;
        }
      });
    }finally{release();}
  });
}
async function addProfile(name){
  const current=await registry();
  if(!current?.multiUser)return null;
  const id=newProfileId();
  const db=await profileDb(id);db.close();
  await saveRegistry({...current,profiles:[...current.profiles,{id,name}]});
  return loadProfileRegistry();
}
async function renameProfile(id,name){
  const current=await registry();
  if(!current?.multiUser)return null;
  await saveRegistry({...current,profiles:current.profiles.map(profile=>profile.id===id?{...profile,name}:profile)});
  return loadProfileRegistry();
}
function deleteProfile(id){
  return runProfileTransition(async()=>{
    const current=await registry();
    if(!current?.multiUser||!current.profiles.some(profile=>profile.id===id))return registrySnapshot(current);
    if(current.profiles.length<=1)throw new Error('The last player cannot be deleted.');
    const release=await beginProfileHandover();
    try{
      return await withProfileLock('exclusive',async()=>{
        const latest=await registry();
        if(!latest?.multiUser||!latest.profiles.some(profile=>profile.id===id))return registrySnapshot(latest);
        if(latest.profiles.length<=1)throw new Error('The last player cannot be deleted.');
        const wasActive=profiles.activeId===id;
        // Release this tab's connection first so the database can actually be
        // removed. The registry and preferences stay untouched until the real
        // deletion result is known.
        if(wasActive&&profileDbPromise){
          try{(await profileDbPromise).close();}catch{/* already closed */}
          profileDbPromise=null;profileDbOwner=null;
        }
        try{
          await deleteProfileDatabase(`${PROFILE_DB_PREFIX}${id}`,()=>{finalizeDeletedProfile(id);});
        }catch(error){
          // Keep the active player usable after a blocked/failed deletion. The
          // native request stays pending and is finalised if it later succeeds.
          if(wasActive){
            profileDbPromise=profileDb(id);profileDbOwner=id;
            try{await profileDbPromise;}catch{profileDbPromise=null;profileDbOwner=null;}
          }
          throw error;
        }
        try{for(const key of PERSONAL_LOCAL_KEYS)localStorage.removeItem(`${PROFILE_DB_PREFIX}${id}:${key}`);}catch{/* Storage is optional. */}
        const remaining=latest.profiles.filter(profile=>profile.id!==id);
        await saveRegistry({...latest,profiles:remaining});
        if(wasActive){profiles.activeId=null;writeSessionProfile(null);}
        // Never activate a player here without reloading: settings,
        // favourites and onboarding were already read for the previous state,
        // so a later save would overwrite the remaining player's data. The
        // chooser keeps blocking until a card is selected (selectProfile
        // reloads), even when only one player is left.
        return loadProfileRegistry();
      });
    }finally{release();}
  });
}

  async function resetLocalSetup(){
    await queueSettingsWrite(async()=>{const db=await dbPromise,tx=db.transaction(['settings','profiles'],'readwrite');await tx.objectStore('settings').delete('app');await tx.objectStore('profiles').clear();await tx.done;if(profiles.multiUser&&profiles.activeId&&profileDbPromise){try{await writeStore(profileDbPromise,'settings',store=>store.delete('app'));}catch{/* optional */}}});
    clearMidiPreference();
    try{localStorage.removeItem(personalLocalKey('rudiment-onboarding-skipped'));localStorage.removeItem(personalLocalKey('rudiment-visualisation'));localStorage.removeItem(personalLocalKey('rudiment-notation-theme'));localStorage.removeItem(personalLocalKey('rudiment-library-filters'));}catch{/* Storage is optional. */}
  }

  // The bridge's public storage surface. Each entry keeps the signature,
  // promise shape and key order the window.rudiment object had before the
  // extraction; profile and import semantics stay distinct.
  function loadSessions(){return all('sessions');}
  function setPracticeActive(active){return active?practiceTime.start():practiceTime.stop();}
  function loadPracticeTime(){return practiceTime.read();}
  function clearHistory(){return practiceTime.clearHistory();}
  async function saveProfile(profile){const db=await dbPromise;return db.put('profiles',profile);}
  async function loadProfiles(){const db=await dbPromise;return db.getAll('profiles');}
  function saveImport(hash,name,bytes,metadata){return put('imports',{hash,name,bytes:Array.from(bytes),metadata,schemaVersion:1});}
  function loadImports(){return all('imports');}
  function loadImport(hash){return withDataStore('imports','readonly',store=>store.get(hash));}
  function deleteImport(hash){return withDataStore('imports','readwrite',store=>store.delete(hash));}

  return {
    withDataStore,
    savedHighwayMode, saveHighwayMode, savedNotationTheme, saveNotationTheme,
    savedOnboardingSkip, saveOnboardingSkip, savedLibraryFilters, saveLibraryFilters,
    saveSession, loadSessions, loadSessionPage, sessionLoadStats,
    loadSessionDetail, saveWarmUpSession, loadWarmUpSessions,
    getCoachHistoryContext, saveCoachLesson, loadLatestCoachLesson, clearCoachHistory,
    clearHistory, setPracticeActive, loadPracticeTime,
    saveSettings, loadSettings, saveProfile, loadProfiles,
    loadProfileRegistry, selectProfile, switchUser, enableMultiUser, addProfile, renameProfile, deleteProfile,
    resetLocalSetup,
    saveImport, loadImports, loadImport, deleteImport,
    saveLastImport, loadFavourites, saveFavourites, exportHistory, importHistory,
  };
}
