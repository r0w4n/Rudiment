import * as Tone from 'tone';
import { WebMidi } from 'webmidi';
import { openDB } from 'idb';
import { Renderer, Stave, StaveNote, GraceNote, GraceNoteGroup, Voice, Formatter, Beam, Annotation, AnnotationVerticalJustify, Articulation, BarlineType, Dot, Fraction, Tuplet, Metrics, VexFlow } from 'vexflow';
import { createPresentationHost } from './presentation-host.mjs';
import { createHighwaySvg } from './highway-svg.mjs';
import { estimateDetailBytes, joinSessionRecord, splitSessionRecord } from './session-history.mjs';
import { countInOriginAudioTime, countInOriginNeedsReprojection } from './count-in-origin.mjs';
import { mergeSessionRecord, parseHistoryExport } from './history-import.mjs';
import { isSyncEventLog, materializeEventLog, parseSyncEventLog } from './sync-event-log.mjs';
import { SyncEngine } from './sync-engine.mjs';
import { RELAY_SET, RelayPool } from './nostr-relay.mjs';
import { passkeySupported } from './passkey.mjs';

const DB_NAME = 'rudiment';
const DB_VERSION = 4;
const STICKING_PLACEMENT = AnnotationVerticalJustify.BOTTOM;
const SYSTEM_MARK_BASELINE_CLEARANCE = 24;
const bridgeUrl = document.currentScript?.src || document.querySelector('script[src*="bridge.js"]')?.src || document.baseURI;
const publicAsset = path => new URL(path, bridgeUrl).toString();
// Build identity for the diagnostic drawer and HUD. Bump together with the
// bridge cache-busting query in web/index.html.
const BRIDGE_BUILD='20261210-1';
// Session-only diagnostic switches for the playhead-smoothness investigation.
// URL parameters seed them so existing links and browser tests keep working;
// the Settings drawer toggles them at runtime so iPad experiments do not
// require URL editing. Nothing here persists: a reload always restores normal
// operation, and diagnostic mode never alters scoring, saving or playback
// unless the switch itself says so (the scoring/UI tick, which is also the
// only switch that suppresses result saving).
const diagnosticsParams = new URLSearchParams(location.search);
const diagnosticsDefault = {
  referenceOverlay: diagnosticsParams.get('playhead-debug') === '1',
  visualFeedback: !['0','off','false'].includes((diagnosticsParams.get('visual-hits')||(diagnosticsParams.get('feedback')||'')).toLowerCase()),
  metronomeVisual: !['0','off','false'].includes((diagnosticsParams.get('metronome-animation')||'').toLowerCase()),
  metronomePulses: true,
  stateTick: true,
  autoScroll: true,
  // Disables the highway view entirely (renderer disposed, no updates) to
  // isolate its rendering overhead from the notation baseline.
  highwayDisabled: diagnosticsParams.get('highway-disable') === '1',
  perfCounters: globalThis.__RUDIMENT_PERF__===true,
};
const diagnostics = { ...diagnosticsDefault };
if(diagnostics.referenceOverlay)document.documentElement.dataset.playheadDebug='1';
function upgradeStores(db) {
  if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
  // Per-hit detail (observed hits and the full result list) is large and is
  // not needed to render history. It lives beside the compact session record
  // so startup loads only the index; export rejoins it and nothing is lost.
  if (!db.objectStoreNames.contains('sessionDetails')) db.createObjectStore('sessionDetails', { keyPath: 'id' });
  if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
  if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
  if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
  // Installation-wide sync state (issue 463): the append-only event log, the
  // passkey-derived identity and small bookkeeping records. It is deliberately
  // global, because one sync identity covers every local player profile.
  if (!db.objectStoreNames.contains('syncEvents')) db.createObjectStore('syncEvents', { keyPath: 'id' });
  if (!db.objectStoreNames.contains('syncIdentity')) db.createObjectStore('syncIdentity', { keyPath: 'key' });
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
const profileDb = id => openDB(`${PROFILE_DB_PREFIX}${id}`, DB_VERSION, { upgrade: upgradeStores });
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
  if (error) throw error;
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
      return withProfileLock('shared', run);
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
function splitSettings(value) {
  if (!profiles.multiUser) return { global: value, personal: null };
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
    const {global,personal}=splitSettings(value);
    await withProfileLock('shared',async()=>{
      await writeStore(dbPromise,'settings',store=>store.put({key:'app',value:global}));
      if(personal&&profiles.activeId&&profileDbPromise){
        await writeStore(profileDbPromise,'settings',store=>store.put({key:'app',value:personal}));
      }
    });
    queueSettingsForSync(personal ?? global, profiles.activeId);
  }));
}
async function loadSettings(){
  await profiles.ready;
  const db=await dbPromise;
  const global=(await db.get('settings','app'))?.value||{};
  if(!profiles.multiUser||!profiles.activeId||!profileDbPromise)return global;
  const personal=(await (await profileDbPromise).get('settings','app'))?.value||{};
  return {...personal,...global};
}
let midiLoadGeneration=0;
async function loadSavedImport(hash){const generation=++midiLoadGeneration;try{const item=await withDataStore('imports','readonly',store=>store.get(hash));if(generation!==midiLoadGeneration)return;if(!item)throw new Error('This MIDI file is no longer in the local library.');if(!midiFileCallback)throw new Error('MIDI import is not ready yet.');midiFileCallback(new Uint8Array(item.bytes),item.name,'',undefined,'');}catch(error){if(generation===midiLoadGeneration)throw error;}}
function saveLastImport(hash){
  // Last-import bookkeeping shares the single `app` settings record with
  // autosave, so it must join the same serialised queue instead of racing it.
  const gate=profileTransitionGate;
  return trackPersonalWrite(queueSettingsWrite(async()=>{
    await waitForProfileTransition(gate);
    const promise=await dataDb();
    if(!promise)return;
    const db=await promise,tx=db.transaction('settings','readwrite');
    const current=await tx.store.get('app');
    await tx.store.put({key:'app',value:{...(current?.value||{}),lastImportHash:hash||null}});
    await tx.done;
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
      const promise = await dataDb();
      if (!promise) return;
      const db = await promise, tx = db.transaction(sessionStores, 'readwrite');
      await tx.objectStore('sessions').put(session);
      await tx.objectStore('sessionDetails').put(detail);
      await tx.done;
      recordSessionForSync(record, profiles.activeId);
    });
  })());
}
async function loadSessionDetail(id) {
  return withDataStore('sessionDetails', 'readonly', store => store.get(id));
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
  const text = await file.text();
  let payload;
  try {
    payload = JSON.parse(text);
  } catch {
    throw new Error('This file is not valid JSON.');
  }
  // A sync event log is the append-only form of the same facts. Every event
  // type is merged through the shared event-log rules rather than refusing the
  // non-session ones, so import and sync agree on the resulting state.
  let parsed;
  let importedSyncEvents = null;
  if (isSyncEventLog(payload)) {
    const log = parseSyncEventLog(payload);
    parsed = { schemaVersion: log.schemaVersion, records: materializeEventLog(log.events).sessions };
    importedSyncEvents = log.events;
  } else {
    parsed = parseHistoryExport(text);
  }
  const gate = profileTransitionGate;
  return trackPersonalWrite((async () => {
    await waitForProfileTransition(gate);
    return withProfileLock('shared', async () => {
      const promise = await dataDb();
      if (!promise) throw new Error('Choose a player before importing history.');
      const db = await promise, tx = db.transaction(sessionStores, 'readwrite');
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
      if (importedSyncEvents) {
        try {
          await withSync(engine => engine.appendEvents(importedSyncEvents));
          await applySyncedState(materializeEventLog(importedSyncEvents));
        } catch { /* import already succeeded; sync retries in the background */ }
      }
      recordImportedSessionsForSync(parsed.records, profiles.activeId);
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
      const promise=await dataDb();if(!promise)return;
      const db=await promise,tx=db.transaction('settings','readwrite');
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
  async read(){if(this.since!==null)this.checkpoint();await this.writes;if(this.error)throw this.error;const promise=await dataDb();if(!promise)return 0;return Number((await (await promise).get('settings','practiceTime'))?.value)||0;},
  async clearHistory(){this.stop();await this.writes;if(this.error)throw this.error;const promise=await dataDb();if(!promise)return;const db=await promise,tx=db.transaction(['sessions','sessionDetails','settings'],'readwrite');await tx.objectStore('sessions').clear();await tx.objectStore('sessionDetails').clear();await tx.objectStore('settings').delete('practiceTime');await tx.done;}
};
document.addEventListener('visibilitychange',()=>{if(document.visibilityState==='hidden')practiceTime.stop();});
window.addEventListener('pagehide',()=>practiceTime.stop());
// Screen Wake Lock (issue 244): keep the display awake while the exercise
// view is open so hands-free practice is not interrupted by auto-lock. The
// browser may refuse or silently drop the lock (page hidden, low-power mode,
// unsupported browser, permission denial), so this stays defensive: requests
// are deduplicated, stale grants are released immediately, and a denial never
// starts a retry loop — reacquisition happens only on an explicit state
// change (visibility change or activation) while the exercise view is open.
// No artificial video/audio workaround is used and audio playback is
// untouched; an unsupported or denied lock must never affect practice.
const wakeLock={
  handle:null,generation:0,exerciseOpen:false,
  supported:typeof navigator!=='undefined'&&typeof navigator.wakeLock?.request==='function',
  request(){
    if(!this.supported||!this.exerciseOpen||this.handle)return;
    // Requests while hidden reject with NotAllowedError, so they are never issued.
    if(document.visibilityState!=='visible')return;
    const generation=++this.generation;
    let pending;
    try{pending=navigator.wakeLock.request('screen');}catch{pending=null;}
    if(!pending)return;
    pending.then(handle=>{
      // A stale grant (released, deactivated or hidden meanwhile) is handed
      // straight back instead of being adopted as the current lock.
      if(generation!==this.generation||!this.exerciseOpen||this.handle){handle.release?.().catch(()=>{});return;}
      this.handle=handle;
      handle.addEventListener('release',()=>{this.handle=null;},{once:true});
    }).catch(()=>{ /* Denied or unsupported: no retry loop. */ });
  },
  release(){
    this.generation++;
    const handle=this.handle;
    this.handle=null;
    if(handle)handle.release?.().catch(()=>{ /* already released: nothing to do. */ });
  },
  setActive(active){
    this.exerciseOpen=active;
    if(active)this.request();else this.release();
  }
};
document.addEventListener('visibilitychange',()=>{
  // Backgrounding always releases the lock (platform behaviour), so treat a
  // hidden page uniformly and let the release event clear any leftover
  // sentinel. Returning to an open exercise reacquires the lock when the
  // browser permits it.
  if(document.visibilityState==='hidden')wakeLock.release();
  else if(wakeLock.exerciseOpen)wakeLock.request();
});
window.addEventListener('pagehide',()=>wakeLock.release());
const clampVelocity = velocity => Math.max(1,Math.min(127,Number(velocity)||1));
const velocityGain = velocity => {
  const normalised=(clampVelocity(velocity)-1)/126;
  return .025+.975*Math.pow(normalised,1.7);
};
const velocityLayers = velocity => {
  const position=(clampVelocity(velocity)-1)/42;
  const lower=Math.min(3,Math.floor(position)),upper=Math.min(3,Math.ceil(position)),mix=position-lower;
  if(lower===upper)return [{index:lower,weight:1}];
  return [{index:lower,weight:Math.cos(mix*Math.PI/2)},{index:upper,weight:Math.sin(mix*Math.PI/2)}];
};
const audioErrorMessage = error => error instanceof Error ? error.message : String(error ?? 'Unknown audio error');
const metronomeSampleFiles = {
  woodblock: { accent:'audio/woodblock-accent.wav', regular:'audio/woodblock-regular.wav' },
  crisp: { accent:'audio/click-accent.wav', regular:'audio/click-regular.wav' },
  cowbell: { accent:'audio/cowbell-accent.wav', regular:'audio/cowbell-regular.wav' }
};
// Acoustic kit recordings from the same Virtuosity Drums mid-mic library as
// the snare, one entry per velocity zone (soft, medium, hard, accent). Crash,
// ride and pedal hi-hat exist only as three source zones, so their top zone
// repeats the hardest recording. tom2 (mid tom) is offline-derived from the
// tom1 (high tom) layers, pitch-shifted down four semitones; see ATTRIBUTION.md.
// The kick stays a single layer: the original deterministic synthesised thud
// (regenerate with scripts/generate-kick-sample.mjs), restored after the
// acoustic Virtuosity kick layers were rejected in audition (issue 140).
const drumLayerFiles = {
  kick: ['audio/kick.wav'],
  closed_hat: ['audio/closed-hat-soft.wav', 'audio/closed-hat-medium.wav', 'audio/closed-hat-hard.wav', 'audio/closed-hat-accent.wav'],
  open_hat: ['audio/open-hat-soft.wav', 'audio/open-hat-medium.wav', 'audio/open-hat-hard.wav', 'audio/open-hat-accent.wav'],
  pedal_hat: ['audio/pedal-hat-soft.wav', 'audio/pedal-hat-medium.wav', 'audio/pedal-hat-hard.wav', 'audio/pedal-hat-hard.wav'],
  tom1: ['audio/tom1-soft.wav', 'audio/tom1-medium.wav', 'audio/tom1-hard.wav', 'audio/tom1-accent.wav'],
  // Four velocity layers derived offline from the tom1 (high tom) layers,
  // pitch-shifted down four semitones (see ATTRIBUTION.md).
  tom2: ['audio/tom2-soft.wav', 'audio/tom2-medium.wav', 'audio/tom2-hard.wav', 'audio/tom2-accent.wav'],
  tom3: ['audio/tom3-soft.wav', 'audio/tom3-medium.wav', 'audio/tom3-hard.wav', 'audio/tom3-accent.wav'],
  crash: ['audio/crash-soft.wav', 'audio/crash-medium.wav', 'audio/crash-hard.wav', 'audio/crash-hard.wav'],
  ride: ['audio/ride-soft.wav', 'audio/ride-medium.wav', 'audio/ride-hard.wav', 'audio/ride-hard.wav'],
};
// Kit instruments whose percussion notation and classification are supported
// but for which the sound library currently has no sample. playDrum() leaves
// these silent (never substituting a snare sound). Every mapped kit
// instrument currently has samples, so this list stays empty; it remains the
// documented place where any future missing sample must be reported.
const unsupportedDrumSamples=[];
const metronomeSampleName = path => path.slice('audio/'.length,-'.wav'.length);
const PERFORMANCE_SAMPLE_CAP=4096;
// Presented-playhead projection: dispatch lateness tolerance. At 60 Hz a
// frame's callbacks are dispatched within a few ms of its timestamp; only a
// late (catch-up) frame whose vsync slot was missed exceeds this. See the
// transport frame comment in audio.start for the anchor trade-off.
const FRAME_DISPATCH_TOLERANCE_MS=10;
// Backward output-clock jitter a presented beat may absorb. getOutputTimestamp()
// updates its context/performance correlation at audio-callback cadence, so a
// callback whose performanceTime advanced marginally more than its contextTime
// correlates to a beat one or two milliseconds EARLIER than the previous
// frame's. Musical time never runs backwards within a run, so the presented
// projection clamps such jitter-sized steps to the last presented beat; a
// genuine reposition (loop restart, seek, restart) is far larger and passes
// through untouched.
const PRESENTED_JITTER_BEATS=.05;
const performanceProfile={
  enabled:globalThis.__RUDIMENT_PERF__===true,
  samples:new Map(),
  // Bounded history: endurance runs must not accumulate unbounded arrays whose
  // GC pauses skew the very timings being measured. Dropping the oldest
  // quarter once the cap is reached keeps recording amortised O(1); the cap
  // retains minutes of per-frame samples, far above the QA budgets' minimums.
  record(name,value){if(!this.enabled||!Number.isFinite(value))return;const values=this.samples.get(name)??[];if(values.length>=PERFORMANCE_SAMPLE_CAP)values.splice(0,PERFORMANCE_SAMPLE_CAP>>2);values.push(value);this.samples.set(name,values);},
  reset(){this.samples.clear();},
  snapshot(){return Object.fromEntries([...this.samples].map(([name,values])=>[name,[...values]]));}
};
// Tone's implicit "now" includes a 100 ms scheduler look-ahead. That is
// correct for scheduling clicks, but ahead of what the listener hears NOW.
// Read the same transport at the audio output's current context time instead.
function elapsedTransportBeats(run,now){
  const outputTime=audio.outputTime(now);
  // The output can still be playing the preceding run during look-ahead.
  if(outputTime<run.transportStart)return 0;
  const transport=Tone.getTransport();
  return transport.getTicksAtTime(outputTime)/transport.PPQ;
}
const transportBeat=(run,now=performance.now())=>run.offset+elapsedTransportBeats(run,now)-run.countBeats;
// The audible position of an adopted (continuation) successor's lead-in
// window (issue 158): the successor's beat axis pins beat 0 at its adopted
// boundary, so between the handoff and that boundary its raw axis reports
// the previous attempt's remaining tail as negative beats. The playhead
// projects those beats onto the previous bar's tail (main.rs continuation
// projection); the exposed audible clock must report the same continuous
// position, so a driver waiting on the transport beat can still dispatch a
// boundary hit at its actual audible time instead of at the successor's own
// axis. adoptTail is the previous attempt's remaining beats, so
// audible = raw + adoptTail continues the previous attempt's axis exactly.
const audibleBeat=(run,now=performance.now())=>{
  const raw=transportBeat(run,now);
  if(run.adoptTail>0&&raw<run.offset)return Math.min(run.totalBeats,run.adoptTail+raw);
  return Math.min(run.totalBeats,raw);
};
const presentation=createPresentationHost(()=>audio.activeRun?{beat:audibleBeat(audio.activeRun),tempoBpm:Tone.getTransport().bpm.value}:null,highwayError);
let highwayHandle=null,highwayObserver=null,highwaySelected=false;
function highwayError(error){
  highwayObserver?.disconnect();highwayObserver=null;highwayHandle=null;
  const message=document.getElementById('highway-error');
  if(message){message.textContent=`Highway unavailable: ${error instanceof Error?error.message:String(error)}. Switch to Notation to view this exercise.`;message.classList.remove('hidden');}
}
function mountHighway(){
  const viewport=document.getElementById('highway-timeline'),message=document.getElementById('highway-error');
  if(!viewport||highwayHandle||diagnostics.highwayDisabled)return;
  if(message){message.textContent='';message.classList.add('hidden');}
  try{
    highwayHandle=presentation.mount(createHighwaySvg(viewport,performanceProfile.enabled?value=>performanceProfile.record('highway_render_ms',value):null));
    const resize=()=>{const rect=viewport.getBoundingClientRect();highwayHandle?.resize({width:rect.width,height:rect.height});};
    highwayObserver=new ResizeObserver(resize);highwayObserver.observe(viewport);resize();
  }catch(error){highwayHandle?.dispose();highwayError(error);}
}
function setHighwayMode(selected){
  highwaySelected=selected;
  if(selected)mountHighway();
  else{highwayObserver?.disconnect();highwayObserver=null;highwayHandle?.dispose();highwayHandle=null;}
}
function highwayExerciseChanged(){
  presentation.exerciseChanged();
  if(highwaySelected&&!presentation.isActive())mountHighway();
}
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
function tempoAtBeat(beat,map,initialBpm){let bpm=initialBpm;for(const change of map){if(change.beat>beat)break;bpm=change.bpm;}return bpm;}
// Seconds elapsed on a run's transport timeline between transport beat 0 and
// the given transport beat, integrating the run's scheduled tempo segments
// (issue 127). The segments mirror the tempo events start() schedules on the
// transport, so boundary anchoring stays deterministic instead of sampling a
// boundary that has already passed.
function transportSecondsAtBeat(beats,segments){
  const sorted=segments.slice().sort((a,b)=>a.beat-b.beat);
  let seconds=0,previous=0,bpm=sorted.length?sorted[0].bpm:120;
  for(const segment of sorted){
    if(segment.beat>=beats)break;
    if(segment.beat<=previous)continue;
    seconds+=(segment.beat-previous)*60/bpm;previous=segment.beat;bpm=segment.bpm;
  }
  return seconds+(beats-previous)*60/bpm;
}
function transportPositionAtBeat(beat,meter){const bars=Math.floor(beat/meter),within=beat-bars*meter;return `${bars}:${within}:0`;}

function positionMetronomePopover(){
  const popup=document.getElementById('metronome-popover');
  if(!popup||popup.classList.contains('hidden'))return;
  popup.style.setProperty('--metronome-offset-y','0px');
  popup.style.setProperty('--metronome-offset-x','0px');
  const bounds=popup.getBoundingClientRect(),scale=bounds.width/popup.offsetWidth;
  // Media queries cannot observe CSS zoom: at 200% zoom a 720px-tall window
  // shows a ~360px viewport, yet max-height media queries keep seeing 720px
  // and the full-size popover then overflows the visible viewport. Mirror the
  // compact short-viewport layout with a class whenever the zoom-adjusted
  // visible height is compact-sized (the same 600px breakpoint the media
  // query uses). The class changes the laid-out size, so the clamping below
  // re-reads the geometry afterwards.
  const compact=Number.isFinite(scale)&&scale>0&&window.innerHeight/scale<=600;
  popup.classList.toggle('metronome-compact',compact);
  const fitted=compact?popup.getBoundingClientRect():bounds;
  const offset=Math.max(8-fitted.top,Math.min(0,window.innerHeight-8-fitted.bottom));
  popup.style.setProperty('--metronome-offset-y',`${offset/scale}px`);
  // The popover also anchors to fractional auto-column edges (the narrow
  // layouts right-align it to the metronome trigger), so its right edge can
  // land sub-pixel outside the viewport. Clamp horizontally with the same
  // 8px gutter the vertical clamp keeps.
  const xOffset=Math.max(8-fitted.left,Math.min(0,window.innerWidth-8-fitted.right));
  popup.style.setProperty('--metronome-offset-x',`${xOffset/scale}px`);
}
let metronomePopoverObserver;
document.addEventListener('click',event=>{
  if(!(event.target instanceof Element)||!event.target.closest('#visual-metronome'))return;
  requestAnimationFrame(()=>{
    const popup=document.getElementById('metronome-popover');
    if(popup&&!metronomePopoverObserver){
      metronomePopoverObserver=new ResizeObserver(positionMetronomePopover);
      metronomePopoverObserver.observe(popup);
    }
    positionMetronomePopover();
  });
});
window.addEventListener('resize',positionMetronomePopover);
// A glanceable drummer-style display: the LEDs show beat position and a
// stronger downbeat. Pulses are queued from the same Tone callback and output
// timestamp as the audible click, so there is no independent visual timer to
// drift. The pulse animations are PRE-ARMED at schedule time (the transport
// knows each beat ~100 ms ahead): each dot's animation and its glow child get
// a future WAAPI startTime. The transport frame observes pulse timestamps only
// while performance counters are enabled.
const visualMetronome = {
  pending: [], lastStep: null, lastDiagnosticStep: null, lastArmedStep: null, lastDisplayBeat: null,
  // Cached root handle. The F16 audit found the metronome ran a
  // document.getElementById query inside every animation frame (render) and
  // every pulse observation (pulse) - all inside the same callback batch as
  // the notation playhead commit. The root is a static practice-control node,
  // so it is cached with an isConnected guard (same staleness policy as the
  // beat dots) and re-queried only if the node was ever replaced. The
  // light-direction cache below likewise avoids a per-beat
  // effect.getTiming()/updateTiming round trip on the animation timeline.
  // None of this changes when anything is armed: all timing decisions still
  // use the authoritative schedule time.
  root: null,
  metronomeRoot(){
    if(!this.root||!this.root.isConnected)this.root=document.getElementById('visual-metronome');
    return this.root;
  },
  schedule(performanceTime,beat,meter,subdivision){
    // The two metronome switches are INDEPENDENT enables: the master
    // 'beat lights' controls labels and the current-dot highlight, while the
    // pulse sub-toggle enables its own elements even when the master is off.
    // Scheduling runs when either element is enabled.
    if(!(diagnostics.metronomeVisual||diagnostics.metronomePulses))return;
    const step=Math.round(beat*Math.max(1,subdivision));
    const event={performanceTime,beat,meter:Math.max(1,Math.round(meter)),step};
    // Visual arming is independent of the optional timestamp observation queue.
    if(diagnostics.metronomePulses&&performanceProfile.enabled)this.pending.push(event);
    if(step!==this.lastArmedStep){
      this.lastArmedStep=step;
      // Only integer beats arm the per-beat visuals. Subdivision steps must
      // not re-arm the beat dot's pulse: every re-seek slid the 180 ms pulse
      // forward to the latest sub-step's schedule time, so at subdivision 4
      // the pulse fired up to three quarters of a beat late and was
      // restarted mid-flight two to four times per beat.
      const onBeat=Number.isInteger(beat);
      // Optional per-channel arming-cost instrumentation, recorded only while
      // profiling is enabled: the F16 comparisons need labels/lights and
      // pulses scheduling separated from the audible beat and from
      // per-frame work, so each arming call is measured individually and can
      // be correlated with metronome_visual_jitter_ms and the audible click.
      if(diagnostics.metronomePulses&&onBeat){
        const pulseStart=performanceProfile.enabled?performance.now():0;
        this.armPulse(event);
        if(pulseStart)performanceProfile.record('metronome_pulse_arm_ms',performance.now()-pulseStart);
      }
      if(diagnostics.metronomeVisual&&onBeat){
        const lightStart=performanceProfile.enabled?performance.now():0;
        this.armLights(event);
        if(lightStart)performanceProfile.record('metronome_lights_arm_ms',performance.now()-lightStart);
      }
    }
  },
  armPulse(event){
    const root=this.metronomeRoot();if(!root)return;
    const dots=this.beatDots(root);
    const index=((Math.floor(event.beat)%event.meter)+event.meter)%event.meter;
    const dot=dots[index];if(!dot)return;
    // One animation per dot, re-used by seeking: a future startTime discards
    // any in-flight iteration and starts the keyframes exactly at the beat's
    // output time on the animation timeline.
    // Keep the neutral transform applied during lookahead and after the pulse.
    // Dropping the transform effect at these boundaries repaints distant tiles in WebKit.
    if(!dot.pulseAnimation){
      dot.pulseAnimation=dot.animate([
        {transform:'scale(1)'},
        {transform:index===0?'scale(1.9)':'scale(1.65)'},
        {transform:'scale(1)'}
      ],{duration:180,easing:'cubic-bezier(.2,.8,.2,1)',fill:'both'});
    }
    dot.pulseAnimation.startTime=event.performanceTime;
    // The glow is a permanently-mounted child with a static shadow; fading
    // its opacity replaces the previous per-beat inline box-shadow writes
    // and their repaints.
    const glow=dot.firstElementChild;
    if(glow&&!glow.glowAnimation){
      glow.glowAnimation=glow.animate([{opacity:0},{opacity:1,offset:.45},{opacity:0}],{duration:180,easing:'linear'});
    }
    if(glow)glow.glowAnimation.startTime=event.performanceTime;
  },
  beatDots(root){
    if(!this.dots?.[0]?.isConnected){
      this.dots=[...root.querySelectorAll('.visual-metronome-beats i')];
      this.lastLitIndex=null;
    }
    return this.dots;
  },
  armLights(event){
    const root=this.metronomeRoot();if(!root)return;
    const dots=this.beatDots(root);
    const index=((event.beat%event.meter)+event.meter)%event.meter;
    if(!dots[index]||index===this.lastLitIndex)return;
    if(this.lastLitIndex!=null)this.lightTransition(dots[this.lastLitIndex],false,event.performanceTime);
    this.lightTransition(dots[index],true,event.performanceTime);
    this.lastLitIndex=index;
  },
  lightTransition(dot,lit,startTime){
    // Only the opacity of a static highlight (including its shadow) changes.
    // Backwards fill holds the previous appearance during audio look-ahead.
    dot.classList.toggle('current',lit);
    if(!dot.lightAnimation){
      dot.lightAnimation=dot.lastElementChild.animate([{opacity:0},{opacity:1}],
        {duration:90,fill:'backwards'});
      dot.lightDirection=null;
    }
    // updateTiming allocates and revalidates the effect's timing on every
    // call; the direction only ever flips with the lit state, so skip the
    // write when it already matches. The startTime seek below is what puts
    // the animation on the audible timeline and always runs.
    const direction=lit?'normal':'reverse';
    if(dot.lightDirection!==direction){
      dot.lightAnimation.effect.updateTiming({direction});
      dot.lightDirection=direction;
    }
    dot.lightAnimation.startTime=startTime;
  },
  // The trigger's accessible name keeps the current tempo (the visible BPM
  // label is reactive) and adds the live transport state. During the count-in
  // it says "count-in" rather than an unexplained uppercase "COUNT IN".
  accessibleLabel(detail){
    const root=this.metronomeRoot();
    const bpm=root?.querySelector('.visual-metronome-label')?.textContent?.trim();
    return `Metronome settings${bpm?`, ${bpm}`:''}${detail?`, ${detail}`:''}`;
  },
  pulse(event){
    const root=this.metronomeRoot();if(!root)return;
    performanceProfile.record('metronome_visual_jitter_ms',performance.now()-event.performanceTime);
    // Publish scheduled and observed timing for profiling and browser tests.
    root.dataset.pulse=String(event.step);root.dataset.scheduledAt=String(event.performanceTime);
  },
  render(beat,meter,subdivision,now){
    if(diagnostics.metronomeVisual){
      const root=this.metronomeRoot();if(!root)return;
      meter=Math.max(1,Math.round(meter));
      const count=beat<0,beatInBar=((Math.floor(beat)%meter)+meter)%meter;
      const last=this.lastDisplayBeat;
      if(!last||last.count!==count||last.beatInBar!==beatInBar||last.meter!==meter){
        this.lastDisplayBeat={count,beatInBar,meter};
        if(!last)root.classList.add('active');
        if(!last||last.count!==count)root.classList.toggle('count-in',count);
        root.setAttribute('aria-label',this.accessibleLabel(`${count?'count-in':'PLAY'}, beat ${beatInBar+1} of ${meter}`));
      }
      if(performanceProfile.enabled){
        const step=Math.floor(beat*Math.max(1,subdivision));
        if(step!==this.lastDiagnosticStep){
          this.lastDiagnosticStep=step;
          root.dataset.step=String(step);
          if(root.dataset.beat!==String(beatInBar+1))root.dataset.beat=String(beatInBar+1);
        }
      }
    }
    while(diagnostics.metronomePulses&&this.pending.length&&this.pending[0].performanceTime<=now+8){
      const event=this.pending.shift();if(event.step!==this.lastStep){this.lastStep=event.step;this.pulse(event);}
    }
  },
  // Labels/current-dot teardown for the master switch alone.
  clearLabels(){
    const root=this.metronomeRoot();if(!root)return;
    root.classList.remove('count-in');
    root.classList.remove('active');
    this.lastDisplayBeat=null;this.lastDiagnosticStep=null;
    delete root.dataset.beat;delete root.dataset.step;
    if(this.dots)this.dots.forEach(dot=>{
      dot.classList.remove('current');
      dot.lightAnimation?.cancel();dot.lightAnimation=null;dot.lightDirection=null;
    });
    this.lastLitIndex=null;
    root.setAttribute('aria-label',this.accessibleLabel());
  },
  stop(){
    this.pending.length=0;this.lastStep=null;this.lastDiagnosticStep=null;this.lastArmedStep=null;this.lastDisplayBeat=null;this.dots=null;this.lastLitIndex=null;
    const root=this.metronomeRoot();if(!root)return;
    root.classList.remove('active','count-in');
    delete root.dataset.beat;delete root.dataset.step;delete root.dataset.pulse;delete root.dataset.scheduledAt;
    root.querySelectorAll('.visual-metronome-beats i').forEach(dot=>{
      dot.classList.remove('current');
      dot.pulseAnimation?.cancel();dot.pulseAnimation=null;
      dot.lightAnimation?.cancel();dot.lightAnimation=null;dot.lightDirection=null;
      const glow=dot.firstElementChild;
      glow?.glowAnimation?.cancel();if(glow)glow.glowAnimation=null;
    });
  },
  // Pause teardown: freeze the metronome's visual beat position instead of
  // clearing it. The currently highlighted dot keeps its 'current' class (the
  // cancelled highlight animation falls back to the CSS opacity, so the lit
  // dot - including the downbeat accent - stays illuminated), while the
  // compositor animations are released so nothing advances while the
  // transport is stopped. The next run's stop()/arming rebuilds the lit state
  // from actual playback timing; no beat is invented to restore the picture.
  freeze(){
    this.pending.length=0;this.lastStep=null;this.lastDiagnosticStep=null;this.lastArmedStep=null;this.lastDisplayBeat=null;this.dots=null;this.lastLitIndex=null;
    const root=this.metronomeRoot();if(!root)return;
    // Keep the frozen dot's 'current' class (the cancelled highlight falls
    // back to the CSS opacity, so the lit dot - including the downbeat
    // accent - stays illuminated), but drop the run classes exactly as a
    // pause always has: the BPM label returns to its inactive styling while
    // playback is stopped.
    delete root.dataset.beat;delete root.dataset.step;delete root.dataset.pulse;delete root.dataset.scheduledAt;
    root.classList.remove('active','count-in');
    root.querySelectorAll('.visual-metronome-beats i').forEach(dot=>{
      dot.pulseAnimation?.cancel();dot.pulseAnimation=null;
      dot.lightAnimation?.cancel();dot.lightAnimation=null;dot.lightDirection=null;
      const glow=dot.firstElementChild;
      glow?.glowAnimation?.cancel();if(glow)glow.glowAnimation=null;
    });
  }
};

// Deferred scoring/UI tick: the transport frame decides when scoring work is
// due, but the work itself runs as a separate macrotask instead of inside the
// animation-frame callback batch that the browser must follow with that
// frame's style, layout and paint steps. A zero-delay timeout is NOT a
// presentation fence: it typically lands after the dispatching frame's
// rendering steps, but it can be clamped or run directly before the next
// frame's callbacks, so scoring work still shares the interval between two
// rendering opportunities and can delay the next playhead commit. The
// deferral removes the tick from the same-frame callback batch; it does not
// and cannot guarantee an isolated budget. Scoring watermarks are monotonic,
// so when ticks queue up faster than they run, keeping only the newest
// pending tick cannot lose scoring state - the newer tick's advance subsumes
// everything the older one would have confirmed.
let pendingTick=null,pendingTickTimer=0;
function deferTick(fn){
  pendingTick=fn;
  if(!pendingTickTimer)pendingTickTimer=setTimeout(flushPendingTick,0);
}
function flushPendingTick(){
  if(pendingTickTimer){clearTimeout(pendingTickTimer);pendingTickTimer=0;}
  const fn=pendingTick;pendingTick=null;
  if(fn)fn();
}
// Deferred-tick cost, recorded into the HUD's preallocated ring so the
// measurement itself allocates nothing. Only collected while a diagnostic
// mode is active, per the project's opt-in profiling policy.
function recordTickDuration(ms){
  if(!(diagnostics.referenceOverlay||performanceProfile.enabled))return;
  playheadHud.ticks[playheadHud.tickIndex]=ms;
  playheadHud.tickIndex=(playheadHud.tickIndex+1)%PLAYHEAD_HUD_WINDOW;
  playheadHud.tickCount=Math.min(playheadHud.tickCount+1,PLAYHEAD_HUD_WINDOW);
}
// On-device readout for the playhead-smoothness investigation: live frame
// pacing and deferred-tick cost. Deliberately independent of the reference
// overlay: it samples the PRODUCTION transport frame's own cadence and is
// shown whenever any measurement mode is active (reference overlay or
// performance counters), so production pacing can be measured without the
// overlay's visual overhead distorting perception or the GPU load.
//
// The readout itself must not disturb what it measures: on the iPad the
// frame budget sits close to its edge, and an earlier version of this HUD
// visibly jittered playback by re-sorting copied arrays, filtering and
// spreading twice a second. Statistics are now computed from preallocated
// ring buffers in a single allocation-free pass, and the DOM text is only
// written when it changes. The thresholds are 60 Hz-aware: a frame that runs
// 18.5-24 ms is late for its vsync and visible as micro-jitter even though
// older p95/>25 ms gauges read clean.
const PLAYHEAD_HUD_WINDOW=128,PLAYHEAD_HUD_VSYNC_MS=18.5,PLAYHEAD_HUD_BUCKETS=132;
const playheadHud={
  element:null,lastPaint:0,lastText:'',
  frames:new Float64Array(PLAYHEAD_HUD_WINDOW),frameCount:0,frameIndex:0,
  ticks:new Float64Array(PLAYHEAD_HUD_WINDOW),tickCount:0,tickIndex:0,
  histogram:new Uint32Array(PLAYHEAD_HUD_BUCKETS),
  active(){return diagnostics.referenceOverlay||performanceProfile.enabled;},
  syncVisibility(){ if(this.active())this.show(); else this.hide(); },
  show(){
    if(this.element?.isConnected)return;
    this.element=document.createElement('div');
    this.element.className='playhead-debug-hud';
    this.element.setAttribute('aria-hidden','true');
    document.body.appendChild(this.element);
  },
  hide(){this.element?.remove();this.lastText='';},
  reset(){this.frameCount=0;this.frameIndex=0;this.tickCount=0;this.tickIndex=0;this.lastPaint=0;},
  sample(frameIntervalMs){
    this.frames[this.frameIndex]=frameIntervalMs;
    this.frameIndex=(this.frameIndex+1)%PLAYHEAD_HUD_WINDOW;
    this.frameCount=Math.min(this.frameCount+1,PLAYHEAD_HUD_WINDOW);
  },
  // Single allocation-free pass over a ring buffer: max, threshold counts and
  // a 0.5 ms histogram from which percentiles are read. The histogram array
  // is reused across calls; nothing here allocates on the measurement path.
  scan(values,count,index){
    this.histogram.fill(0);
    let max=0,overVsync=0,over25=0;
    for(let seen=0;seen<count;seen++){
      const position=(index+seen)%PLAYHEAD_HUD_WINDOW,value=values[position];
      if(value>max)max=value;
      if(value>PLAYHEAD_HUD_VSYNC_MS)overVsync++;
      if(value>25)over25++;
      this.histogram[value>=65.5?PLAYHEAD_HUD_BUCKETS-1:Math.min(PLAYHEAD_HUD_BUCKETS-1,Math.round(value*2))]++;
    }
    return {max,overVsync,over25,count};
  },
  percentileOf(scanResult,p){
    const total=scanResult.count;
    if(!total)return Number.NaN;
    let accumulated=0;
    for(let bucket=0;bucket<PLAYHEAD_HUD_BUCKETS;bucket++){
      accumulated+=this.histogram[bucket];
      if(accumulated>=total*p)return bucket/2;
    }
    return Number.NaN;
  },
  render(now){
    if(now-this.lastPaint<500)return;
    this.lastPaint=now;
    if(!this.element?.isConnected){
      // Self-healing creation so URL-seeded diagnostic pages get the HUD
      // without an explicit init call at module scope (TDZ ordering).
      if(!this.active())return;
      this.show();
    }
    const frameStats=this.scan(this.frames,this.frameCount,this.frameIndex);
    const frameP95=this.percentileOf(frameStats,.95);
    const frameP99=this.percentileOf(frameStats,.99);
    // Reuse the same histogram for the tick window.
    const tickStats=this.scan(this.ticks,this.tickCount,this.tickIndex);
    const tickP95=this.percentileOf(tickStats,.95);
    const fixed=value=>Number.isFinite(value)?value.toFixed(1):'—';
    const text=`build ${BRIDGE_BUILD} · rAF p95 ${fixed(frameP95)} / p99 ${fixed(frameP99)} / max ${fixed(frameStats.max)} ms · >${PLAYHEAD_HUD_VSYNC_MS} ms: ${frameStats.overVsync} · >25 ms: ${frameStats.over25} · tick p95 ${fixed(tickP95)} / max ${fixed(tickStats.max)} ms`;
    if(text!==this.lastText){this.lastText=text;this.element.textContent=text;}
  },
  snapshot(){
    const frameStats=this.scan(this.frames,this.frameCount,this.frameIndex);
    const frameP95=this.percentileOf(frameStats,.95);
    const frameP99=this.percentileOf(frameStats,.99);
    const tickStats=this.scan(this.ticks,this.tickCount,this.tickIndex);
    return {
      build:BRIDGE_BUILD,
      frame_p95:frameP95,
      frame_p99:frameP99,
      frame_max:frameStats.max,
      frame_over18_5:frameStats.overVsync,
      frame_over25:frameStats.over25,
      frame_n:frameStats.count,
      tick_p95:this.percentileOf(tickStats,.95),
      tick_max:tickStats.max,
      tick_n:tickStats.count,
    };
  },
};

// Maps a transport beat to the notated score beat shown to the user. Count-in
// beats are transport time, not playable exercise beats: for a later selected
// range they numerically overlap the preceding bar, so the playhead stays
// hidden (-1) until the selected playback offset begins.
function scoreBeatForDisplay(musicalBeat, offset, options){
  if(musicalBeat<offset)return -1;
  const rangeStart=Number(options.displayRangeStart)||0,rangeBeats=Math.max(.001,Number(options.displayRangeBeats)||options.exerciseBeats);
  const position=((musicalBeat-rangeStart)%rangeBeats+rangeBeats)%rangeBeats;
  const bars=options.displayBars,barIndex=Math.floor(position/options.meter);
  return Array.isArray(bars)&&bars.length?Number(bars[Math.min(barIndex,bars.length-1)])*options.meter+position-barIndex*options.meter:rangeStart+position;
}

// Tone.Transport is the single musical transport; source nodes use callback audio time.
const audio = {
  raw: null, snareGain: null, clickGain: null, master: null, buffers: [], buffersPromise: null, drumBuffers: {}, drumBuffersPromise: null, drumSampleErrors: {}, drumStarts: {kick:0,closed_hat:0,pedal_hat:0,open_hat:0}, openHatVoices:new Set(), metronomeBuffers: {}, metronomeBuffersPromise: null, metronomeSampleErrors: {}, layerGains: [], layerPeaks: [], sampleErrors: [], snareStarts: 0, lastSnareError: null, lastMetronomeError:null, voices:new Set(), scheduledVoices:new Set(), raf: 0, generation: 0, state: 'locked', activeRun:null, lastBeat:0,
  // Continuous adaptive attempts (issue 127): the transport click repeat's
  // event id (cleared when a successor adopts the still-running clock), how
  // many successor attempts adopted the running transport, and a bounded log
  // of the run grid's scheduled clicks for the boundary-continuity
  // diagnostics channel.
  clickRepeatId:null, continuationAdoptions:0, clickLog:[], referenceLog:[],
  preload() {
    this.state = 'loading';
    this.raw ??= Tone.getContext().rawContext;
    // Tone 15 wraps the native AudioContext with standardized-audio-context,
    // which exposes currentTime but omits the output timestamp and latency.
    // Limit access to the pinned wrapper's backing context to this adapter.
    this.outputContext ??= this.raw._nativeAudioContext ?? this.raw;
    if (!this.master) {
      this.master = this.raw.createGain(); this.master.gain.value = .84;
      this.snareGain = this.raw.createGain(); this.snareGain.gain.value = .72;
      this.clickGain = this.raw.createGain(); this.clickGain.gain.value = 1.08;
      const limiter = this.raw.createDynamicsCompressor(); limiter.threshold.value = -3; limiter.ratio.value = 12;
      this.snareGain.connect(this.master); this.clickGain.connect(this.master); this.master.connect(limiter); limiter.connect(this.raw.destination);
    }
    if(!this.buffersPromise){
      // PCM WAV avoids the optional AAC decoder used by several embedded Web
      // MIDI browsers while preserving the same four acoustic recordings.
      const urls = ['audio/snare-soft.wav','audio/snare-medium.wav','audio/snare-hard.wav','audio/snare-accent.wav'].map(publicAsset);
      // Sample loading must never hold the audio context or practice transport
      // hostage. Some Web MIDI wrapper browsers expose Web Audio but leave audio
      // decodeAudioData pending forever. Until an acoustic layer has decoded,
      // snare monitoring stays silent rather than substituting a generated sound.
      this.buffersPromise = Promise.all(urls.map(async (url,index) => {
        try {
          const response = await fetch(url); if (!response.ok) throw new Error(String(response.status));
          const buffer = await this.raw.decodeAudioData(await response.arrayBuffer());
          let peak = 0;
          for (let channel=0;channel<buffer.numberOfChannels;channel++) {
            const data=buffer.getChannelData(channel);
            for (let sample=0;sample<data.length;sample++) peak=Math.max(peak,Math.abs(data[sample]));
          }
          // The source recordings vary by almost 28 dB. Normalise their
          // transients after decoding so velocity changes timbre/dynamics
          // without making a successfully triggered layer sound missing.
          if (!Number.isFinite(peak) || peak < .00001) throw new Error('Decoded sample is silent');
          this.layerPeaks[index]=peak;
          this.layerGains[index]=peak>0?Math.min(24,Math.max(.5,.32/peak)):1;
          this.buffers[index]=buffer;
          return buffer;
        }
        catch(error) { this.sampleErrors[index]=audioErrorMessage(error); return null; }
      })).then(buffers => {
        this.buffers=buffers;
        this.updateSampleState();
        return buffers;
      });
    }
    if(!this.metronomeBuffersPromise){
      const entries=Object.entries(metronomeSampleFiles).flatMap(([,layers])=>
        Object.values(layers).map(path=>({name:metronomeSampleName(path),url:publicAsset(path)}))
      );
      this.metronomeBuffersPromise=Promise.all(entries.map(async({name,url})=>{
        try{
          const response=await fetch(url);if(!response.ok)throw new Error(String(response.status));
          const buffer=await this.raw.decodeAudioData(await response.arrayBuffer());
          let peak=0;
          for(let channel=0;channel<buffer.numberOfChannels;channel++){
            const data=buffer.getChannelData(channel);
            for(let sample=0;sample<data.length;sample++)peak=Math.max(peak,Math.abs(data[sample]));
          }
          if(!Number.isFinite(peak)||peak<.00001)throw new Error('Decoded sample is silent');
          return {name,buffer};
        }catch(error){
          this.metronomeSampleErrors[name]=audioErrorMessage(error);
          return {name,buffer:null};
        }
      })).then(entries=>{
        this.metronomeBuffers=Object.fromEntries(entries.map(({name,buffer})=>[name,buffer]));
        this.updateSampleState();
        return this.metronomeBuffers;
      });
    }
    if(!this.drumBuffersPromise){
      this.drumBuffersPromise=Promise.all(Object.entries(drumLayerFiles).map(async([name,paths])=>{
        const layers=await Promise.all(paths.map(async(path)=>{
          try{
            const response=await fetch(publicAsset(path));if(!response.ok)throw new Error(String(response.status));
            return await this.raw.decodeAudioData(await response.arrayBuffer());
          }catch(error){
            (this.drumSampleErrors[name]??=[]).push(audioErrorMessage(error));
            return null;
          }
        }));
        return [name,layers];
      })).then(entries=>{
        this.drumBuffers=Object.fromEntries(entries);
        this.updateSampleState();
        return this.drumBuffers;
      });
    }
    return Promise.all([this.buffersPromise,this.metronomeBuffersPromise,this.drumBuffersPromise]);
  },
  updateSampleState(){
    const drumsReady=this.buffers.some(Boolean)||Object.values(this.drumBuffers).some(layers=>layers?.some(Boolean)),metronomeReady=Object.values(this.metronomeBuffers).some(Boolean);
    this.state=drumsReady||metronomeReady?'ready':'unavailable';
  },
  async waitForMetronome(timbre){
    const layers=metronomeSampleFiles[timbre];
    if(!layers)throw new Error(`Unknown metronome preset: ${timbre}`);
    await this.metronomeBuffersPromise;
    const missing=Object.entries(layers).filter(([,path])=>!this.metronomeBuffers[metronomeSampleName(path)]);
    if(missing.length){
      const details=missing.map(([,path])=>`${metronomeSampleName(path)}: ${this.metronomeSampleErrors[metronomeSampleName(path)]||'sample unavailable'}`).join('; ');
      throw new Error(`Unable to load metronome samples (${details})`);
    }
    return true;
  },
  async ensure() {
    // Start/resume the context immediately while the Connect click still has
    // mobile browser user activation. MIDI permission UI may otherwise consume
    // that activation before the asynchronous sample decode has completed.
    const startPromise=Tone.start();
    this.preload();
    try { await startPromise; }
    catch(error) { this.state='locked'; this.lastSnareError=audioErrorMessage(error); throw error; }
    if(this.buffers.length||Object.keys(this.drumBuffers).length||Object.keys(this.metronomeBuffers).length)this.updateSampleState();
    return { state: this.state, sampleLayers: this.buffers.filter(Boolean).length, drumSampleCount:Object.values(this.drumBuffers).filter(layers=>layers?.some(Boolean)).length, drumLayerCount:Object.values(this.drumBuffers).reduce((sum,layers)=>sum+(layers?.filter(Boolean).length??0),0), metronomeSampleCount:Object.values(this.metronomeBuffers).filter(Boolean).length };
  },
  // Both projections use the same output-clock correlation. A fresh device
  // timestamp can trail the rendering clock by hundreds of milliseconds.
  // The last correlation source and its residual against the context-time
  // fallback are recorded for the playhead-projection diagnostic; assignments
  // only, so normal playback pays nothing beyond two field writes.
  outputTime(now) {
    const context=this.outputContext,time=context.getOutputTimestamp?.();
    const fallback=context.currentTime-(context.outputLatency||0);
    if(time&&time.performanceTime>0&&Number.isFinite(time.contextTime)&&time.contextTime>=0
      &&Math.abs(now-time.performanceTime)<1000){
      const correlated=time.contextTime+(now-time.performanceTime)/1000;
      this.lastOutputSource='correlated';
      this.lastOutputResidualMs=(correlated-fallback)*1000;
      return correlated;
    }
    this.lastOutputSource='fallback';
    this.lastOutputResidualMs=Number.NaN;
    return fallback;
  },
  perfAt(audioTime) {
    const now=performance.now();
    return now+(audioTime-this.outputTime(now))*1000;
  },
  playSnare(velocity = 105, when = null, articulation = 'center') {
    const profileStart=performanceProfile.enabled?performance.now():0;
    if (!this.raw || this.raw.state !== 'running') { this.state='locked'; return false; }
    if(Number(velocity)<=0)return false;
    const time = when ?? this.raw.currentTime, scheduled=time>this.raw.currentTime+.001, response=velocityGain(velocity);
    const layers=velocityLayers(velocity).filter(layer=>this.buffers[layer.index]);
    let started=0;
    if (layers.length) {
      for(const layer of layers){
        try {
          const source = this.raw.createBufferSource(), gain = this.raw.createGain(); source.buffer = this.buffers[layer.index];
          const articulationRate=articulation==='rim'?1.16:articulation==='snare_wires_off' ? .88 : 1;
          const articulationGain=articulation==='rim' ? .82 : articulation==='snare_wires_off' ? .72 : 1;
          source.playbackRate.value = articulationRate * (.99 + Math.random() * .02);
          gain.gain.value = (this.layerGains[layer.index]||1) * response * layer.weight * articulationGain;
          source.connect(gain); gain.connect(this.snareGain);this.voices.add(source);
          source.onended=()=>{this.voices.delete(source);this.scheduledVoices.delete(source);source.disconnect();gain.disconnect();};
          if(scheduled)this.scheduledVoices.add(source);
          source.start(time);started++;
        } catch(error) { this.lastSnareError=audioErrorMessage(error); }
      }
    }
    this.snareStarts+=started;
    performanceProfile.record('audio_scheduling_ms',performance.now()-profileStart);
    return started>0;
  },
  monitorSnare(velocity = 105) {
    if(Number(velocity)<=0)return false;
    if(this.playSnare(velocity))return true;
    // The context is already available, so a false result here only means the
    // acoustic layer is still loading or unavailable. Do not ask Tone to unlock
    // again for every hit while preloading is in flight.
    if(this.raw?.state==='running')return true;
    // A permission sheet, screen rotation or mobile power policy can suspend a
    // previously unlocked context. The Connect gesture has already authorised
    // audio, so make the sample graph ready for the next physical strike.
    // Auto-reconnected MIDI devices can deliver a hit before the user has
    // opened the connection panel. Create/resume the graph without replacing
    // that first strike with a generated sound.
    this.ensure().then(()=>this.playSnare(velocity)).catch(error=>{this.lastSnareError=audioErrorMessage(error);});
    return true;
  },
  chokeOpenHat(when = null) {
    const time=when??this.raw?.currentTime??0;
    for(const source of this.openHatVoices){
      try{source.stop(Math.max(time,(this.raw?.currentTime??time))+.012);}
      catch{/* A voice that has already ended is harmless. */}
    }
  },
  playDrum(instrument='snare',articulation='unspecified',velocity=105,when=null) {
    if(instrument==='snare')return this.playSnare(velocity,when,articulation);
    const canonical=instrument;
    if(!Object.hasOwn(drumLayerFiles,canonical))return false;
    if(!this.raw||this.raw.state!=='running'||Number(velocity)<=0)return false;
    const time=when??this.raw.currentTime;
    // A pedal strike closes the hats exactly like a closed-hat strike.
    if(canonical==='closed_hat'||canonical==='pedal_hat'||articulation==='closed'||articulation==='pedal')this.chokeOpenHat(time);
    const layers=this.drumBuffers[canonical];
    if(!layers?.some(Boolean))return false;
    // The four-zone cosine blend as the snare interpolates timbre and gain
    // across the acoustic velocity layers.
    const blend=layers.length===1?[{index:0,weight:1}]:velocityLayers(velocity).filter(layer=>layers[layer.index]);
    let started=0;
    try{
      for(const layer of blend){
        if(!layers[layer.index])continue;
        const source=this.raw.createBufferSource(),gain=this.raw.createGain(),scheduled=time>this.raw.currentTime+.001;
        source.buffer=layers[layer.index];
        source.playbackRate.value=.99+Math.random()*.02;
        gain.gain.value=velocityGain(velocity)*(canonical==='kick'?1.15:.82)*layer.weight;
        source.connect(gain);gain.connect(this.snareGain);
        this.voices.add(source);
        if(scheduled)this.scheduledVoices.add(source);
        if(canonical==='open_hat')this.openHatVoices.add(source);
        source.onended=()=>{this.voices.delete(source);this.scheduledVoices.delete(source);this.openHatVoices.delete(source);source.disconnect();gain.disconnect();};
        source.start(time);
        started++;
      }
    }catch(error){this.lastSnareError=audioErrorMessage(error);return false;}
    if(!started)return false;
    this.drumStarts[canonical]=(this.drumStarts[canonical]??0)+1;
    return true;
  },
  monitorDrum(instrument='snare',articulation='unspecified',velocity=105){
    if(Number(velocity)<=0)return false;
    if(this.playDrum(instrument,articulation,velocity))return true;
    if(this.raw?.state==='running')return true;
    this.ensure().then(()=>this.playDrum(instrument,articulation,velocity)).catch(error=>{this.lastSnareError=audioErrorMessage(error);});
    return true;
  },
  click(time, accent = false, timbre = 'woodblock', sink = null) {
    const profileStart=performanceProfile.enabled?performance.now():0;
    const samplePath=metronomeSampleFiles[timbre]?.[accent?'accent':'regular'];
    const sampleName=samplePath?metronomeSampleName(samplePath):`${timbre}-${accent?'accent':'regular'}`;
    const buffer=this.metronomeBuffers[sampleName];
    if(!buffer){this.lastMetronomeError=`Missing decoded sample: ${sampleName}`;return false;}
    try{
      const source=this.raw.createBufferSource();source.buffer=buffer;source.connect(this.clickGain);
      source.onended=()=>{this.voices.delete(source);this.scheduledVoices.delete(source);sink?.delete(source);source.disconnect();};
      this.voices.add(source);
      if(sink)sink.add(source);
      if(time>this.raw.currentTime+.001)this.scheduledVoices.add(source);
      source.start(time);
      performanceProfile.record('metronome_audio_scheduling_ms',performance.now()-profileStart);
      return true;
    }catch(error){
      this.lastMetronomeError=audioErrorMessage(error);
      performanceProfile.record('metronome_audio_scheduling_ms',performance.now()-profileStart);
      return false;
    }
  },
  // `freezeMetronome` keeps the metronome's visual beat position for a pause:
  // the currently illuminated beat light stays lit (frozen), while an explicit
  // stop, restart or completion still clears the indicator as before.
  stop(freezeMetronome=false) {
    // Settle any dispatched scoring tick before invalidating the run, so
    // pause, stop and completion never drop scoring state or feedback.
    flushPendingTick();
    if(this.activeRun){this.lastBeat=audibleBeat(this.activeRun);if(presentation.isActive())presentation.position(this.lastBeat,Tone.getTransport().bpm.value);}
    this.generation++; cancelAnimationFrame(this.raf); this.raf = 0;
    playheadDebug.pause();
    // Stop the old clock at the current audio time, not Tone.now() (which is
    // in the future). Otherwise an output-time read sees the previous run
    // through the look-ahead window during a restart or bar retry.
    const transport = Tone.getTransport(); transport.stop(this.raw?.currentTime??Tone.immediate()); transport.cancel(0); transport.seconds = 0; this.clickRepeatId=null;
    for(const source of this.scheduledVoices){
      try{source.stop();}
      catch(error){this.lastSnareError=audioErrorMessage(error);}
    }
    this.scheduledVoices.clear();
    this.activeRun=null;if(freezeMetronome)visualMetronome.freeze();else visualMetronome.stop();this.referenceLog.length=0;
  },
  setTempo(bpm) {
    const requested=Math.max(30,Math.min(250,Number(bpm)||60)),run=this.activeRun;
    if(!run)return false;
    run.tempoScale=requested/run.sourceBpm;
    const transport=Tone.getTransport(),elapsed=elapsedTransportBeats(run,performance.now());
    const rawBeat=run.offset+elapsed-run.countBeats,exerciseBeat=Math.max(run.offset,rawBeat);
    const value=tempoAtBeat(exerciseBeat,run.tempoMap,run.sourceBpm)*run.tempoScale;
    // The transport applies the new tempo one look-ahead into the future.
    // Measure the remaining count on the transport's own axis at that
    // effective time: the interval between the audible instant and the change
    // still elapses at the old tempo, so projecting from performance.now()
    // would place the first practice beat early by that interval's share of
    // the tempo difference.
    const changeTime=Tone.now();
    // Pre-practice is the transport's progress, not the clamped exercise beat:
    // a selection that starts after bar 0 keeps `rawBeat >= 0` throughout its
    // count-in even though the first practice beat has not sounded yet.
    const originAudioTime=countInOriginNeedsReprojection({elapsedBeats:elapsed,countBeats:run.countBeats,adopted:run.adopted})
      ?countInOriginAudioTime({changeTime,transportBeatsAtChange:transport.getTicksAtTime(changeTime)/transport.PPQ,countBeats:run.countBeats,bpm:value})
      : null;
    transport.bpm.setValueAtTime(value,changeTime);
    if(originAudioTime!==null){
      // Project that beat through the output clock (the same correlation the
      // transport advances on) instead of mixing a wall-clock read with
      // musical seconds: `originAudioTime` stays the authoritative audio
      // target, so a later origin reconciliation cannot rebase against a value
      // that no longer describes it.
      run.originAudioTime=originAudioTime;
      run.runPerformance=this.perfAt(originAudioTime);
      if(this.lastOutputSource==='correlated')run.originProvisional=false;
    }
    playheadDebug.setTempo(requested);
    return true;
  },
  async start(options, onFrame, onDone, onHandoff) {
    // Continuous adaptive attempts (issue 127): a successor attempt is
    // launched INTO the still-running transport slightly before the previous
    // attempt's musical boundary (the handoff below), so the successor's
    // first downbeat is scheduled before the transport dispatches it and
    // lands exactly on the boundary - no extra silence, count-in, transport
    // restart or frozen playhead. Adoption only continues the clock, while
    // the relaunching caller supplies the successor's own content options.
    // Scoring finalisation is deliberately decoupled: the previous attempt's
    // ledger is closed at the handoff, before the boundary (see the Rust
    // side), so playback scheduling never waits for a scoring tail.
    const previousRun=this.activeRun;
    let adopt=null;
    if(options.continuation&&previousRun&&!previousRun.superseded&&Tone.getTransport().state==='started'
      &&Number.isFinite(previousRun.boundaryPerf)&&previousRun.boundaryPerf>0){
      const boundaryBeats=previousRun.boundaryBeats;
      if(Number.isFinite(boundaryBeats)&&boundaryBeats>0)
        adopt={boundaryBeats,boundaryPerf:previousRun.boundaryPerf,transportStart:previousRun.transportStart};
    }
    // Invalidate the current run before audio decoding. A Stop/Restart action
    // while ensure() is pending increments generation again, preventing this
    // asynchronous start from reviving a session the user already stopped.
    if(!adopt)this.stop(); const generation = this.generation;
    try{
      await this.ensure();
      if(generation!==this.generation)return {cancelled:true,state:this.state};
      if(options.metronome)await this.waitForMetronome(options.timbre||'woodblock');
    }catch(error){
      if(generation!==this.generation)return {cancelled:true,state:this.state};
      // The adopted clock would otherwise keep running (and clicking) after
      // the failed successor launch.
      if(adopt)this.stop();
      throw error;
    }
    if(generation!==this.generation)return {cancelled:true,state:this.state};
    const transport = Tone.getTransport(), tempoMap=(options.tempoMap||[]).slice().sort((a,b)=>a.beat-b.beat),sourceBpm=options.sourceBpm||options.bpm,tempoScale=options.bpm/sourceBpm,offset = options.offsetBeat || 0,initialBpm=tempoAtBeat(offset,tempoMap,sourceBpm)*tempoScale;
    let countBeats = Math.max(0,Number.isFinite(Number(options.countInBeats))?Number(options.countInBeats):Number(options.countInBars||0)*options.meter);
    let transportStart=null,runPerformance=null,originAudioTime=null,originProvisional=false;
    if(adopt){
      // The successor's beat axis is pinned to the adopted transport: its
      // "count" is the transport's elapsed beats at the boundary, so
      // beat = offset + elapsed - countBeats places the successor's first
      // beat exactly on the boundary. This is a mapping, not an audible
      // count-in; no count-in clicks are scheduled for an adopted run.
      countBeats=adopt.boundaryBeats;
      transportStart=adopt.transportStart;
      runPerformance=adopt.boundaryPerf;
      this.continuationAdoptions++;
    }
    const remaining = Math.max(0, options.totalBeats - offset), scoringTailBeats=Math.max(0,Number(options.scoringTailBeats)||0);
    const countInSeconds=countBeats*60/initialBpm,subdivision = Math.max(1, options.subdivision || 1), interval = `${4*subdivision}n`;
    const referenceNotes=(options.referenceNotes||[]).filter(note=>Number.isFinite(Number(note.beat))&&Number(note.beat)>=offset-.000001&&Number(note.beat)<options.totalBeats-.000001&&Number(note.velocity)>0);
    this.activeRun={tempoMap,sourceBpm,tempoScale,offset,countBeats,totalBeats:options.totalBeats,runPerformance:0,referenceNoteCount:referenceNotes.length,metronome:options.metronome,timbre:options.timbre,boundaryBeats:countBeats+remaining,boundaryPerf:0,superseded:false,handoffFired:false,handoffMarginBeats:0,adoptTail:0,tempoSegments:[],originAudioTime:null,originProvisional:false,originSource:adopt?'adopted':null,adopted:Boolean(adopt),originCorrectionMs:0,originCorrectionResidualMs:Number.NaN};
    if(adopt)this.activeRun.adoptTail=Math.max(0,previousRun.totalBeats-previousRun.offset);
    transport.timeSignature = options.meter;
    // Establish the scheduled clock start before content scheduling so the
    // boundary's audio time (and every diagnostic schedule entry) can be
    // anchored to the same clock. Tone starts at Tone.now(), not
    // raw.currentTime; schedule setup may itself take several frames on a
    // dense exercise. A warm retry/resume already has audio buffered to the
    // output; count that delay towards look-ahead, retaining at least one
    // scheduler interval.
    if(!adopt){
      const clock=Tone.getContext();
      transportStart=options.immediate
        ?Math.max(this.raw.currentTime+clock.updateInterval,this.outputTime(performance.now())+clock.lookAhead)
        :Tone.now();
      // The first practice beat's audio time. The origin (performance time of
      // that beat) is projected from it below and, if the output-clock
      // correlation is not yet usable, reconciled once it becomes usable.
      originAudioTime=transportStart+countInSeconds;
      runPerformance=this.perfAt(originAudioTime);
      // getOutputTimestamp() is unusable for the first ~20 ms after the audio
      // context starts rendering, so perfAt() falls back to
      // currentTime - outputLatency. When output latency is not established
      // yet (the measured cold-start case) that projection misses it and the
      // correlation the playhead later uses, biasing every expected note early
      // (issue 347 F1). Mark only that origin provisional; the frame loop
      // re-projects it exactly once from the usable correlation. A fallback
      // that already knows the output latency is left alone: re-projecting it
      // would fold audio-clock startup lag into the scoring grid.
      originProvisional=this.lastOutputSource!=='correlated'
        &&!(this.outputContext?.outputLatency>0);
      transport.bpm.value = initialBpm;
      // Record provenance after pinning (the run object above predates it).
      this.activeRun.originAudioTime=originAudioTime;
      this.activeRun.originProvisional=originProvisional;
      this.activeRun.originSource=originProvisional?'fallback':'correlated';
    }
    this.activeRun.tempoSegments = adopt
      ? previousRun.tempoSegments.concat([{beat:adopt.boundaryBeats,bpm:initialBpm}])
      : [{beat:0,bpm:initialBpm}];
    // The exact audio/performance time of this attempt's musical boundary,
    // anchored to the scheduled clock instead of sampled when the boundary
    // has already passed: the successor attempt launched at the handoff uses
    // it as its scoring origin and beat mapping (issue 127).
    const boundaryAudioTime=transportStart+transportSecondsAtBeat(this.activeRun.boundaryBeats,this.activeRun.tempoSegments);
    this.activeRun.boundaryPerf=this.perfAt(boundaryAudioTime);
    // An adopted run must not reset the running transport's tempo to its own
    // initial value while the previous attempt's final beats are still
    // sounding: its tempo takes effect exactly at its first downbeat - the
    // adopted boundary (countBeats) - whose scheduled audio time comes from
    // the same segment story as this run's own boundary below. Scheduling at
    // this run's END instead would let the previous attempt's tempo run one
    // bar into this attempt, shifting every later boundary's scheduled time
    // away from the audible grid.
    if(adopt)transport.bpm.setValueAtTime(initialBpm,transportStart+transportSecondsAtBeat(countBeats,this.activeRun.tempoSegments));
    for(const change of tempoMap){
      if(change.beat<=offset)continue;
      const at=countBeats+change.beat-offset;
      this.activeRun.tempoSegments.push({beat:at,bpm:change.bpm*tempoScale});
      const position=transportPositionAtBeat(at,options.meter);
      transport.scheduleOnce(time=>{if(generation===this.generation)this.activeRun&&transport.bpm.setValueAtTime(change.bpm*this.activeRun.tempoScale,time);},position);
    }
    for(const note of referenceNotes){
      const at=countBeats+Number(note.beat)-offset;
      if(this.referenceLog.length>=512)this.referenceLog.shift();
      this.referenceLog.push({performanceTime:this.perfAt(transportStart+transportSecondsAtBeat(at,this.activeRun.tempoSegments)),beat:Number(note.beat),instrument:note.instrument??'snare'});
      const position=transportPositionAtBeat(at,options.meter);
      transport.scheduleOnce(time=>{if(generation===this.generation)this.playDrum(note.instrument??'snare',note.articulation??'unspecified',Math.max(1,Math.min(127,Math.round(Number(note.velocity)||1))),time);},position);
    }
    // The transport remains alive for the scoring late-delivery drain, but
    // that silent tail is not another musical bar and must not click. An
    // adaptive attempt (issue 127) keeps its grid audible through the musical
    // boundary so the successor attempt's first beats sound while its
    // scoring decision is still draining; the adopted successor clears this
    // repeat before scheduling its own continuation of the same grid.
    const clickLimit=options.continuationCandidate?countBeats+remaining+options.meter:options.totalBeats;
    const scheduleClick=(time,countIn=false)=>{
      if(generation!==this.generation)return;
      const transportBeat=transport.getTicksAtTime(time)/transport.PPQ;
      const beatStep=Math.round((countIn?transportBeat-countBeats:offset+transportBeat-countBeats)*subdivision);
      const beat=beatStep/subdivision;
      if(!countIn&&(beat<offset-.000001||beat>=clickLimit-.000001))return;
      const clickPerformance=this.perfAt(time);
      if(this.clickLog.length>=64)this.clickLog.shift();
      this.clickLog.push({performanceTime:clickPerformance,beat});
      visualMetronome.schedule(clickPerformance,beat,options.meter,subdivision);
      const barSteps=options.meter*subdivision;
      if(options.metronome)this.click(time,((beatStep%barSteps)+barSteps)%barSteps===0,options.timbre);
    };
    // Count-in uses its own grid. Practice resumes on the original exercise
    // grid, so a pause between beats never redefines the downbeat or shifts
    // subsequent clicks away from the written notes. An adopted run has no
    // count-in: its count is the adopted transport's elapsed beats at the
    // boundary, and its grid is a continuation of the previous attempt's.
    if(!adopt){
      const firstCountStep=Math.ceil(-countBeats*subdivision-.000001);
      for(let step=firstCountStep;step<0;step++){
        const position=transportPositionAtBeat(countBeats+step/subdivision,options.meter);
        transport.scheduleOnce(time=>scheduleClick(time,true),position);
      }
    }
    // Adaptive handoff (issue 127): slightly before this attempt's musical
    // boundary, hand the still-running transport to the successor attempt so
    // its first downbeat is scheduled before the transport dispatches it.
    // The margin covers Tone's look-ahead dispatch plus the successor's
    // launch work, and the transport callback backstops the rAF trigger when
    // animation frames stall. The Rust side closes the previous attempt's
    // scoring ledger at this handoff and launches the successor.
    if(options.continuationCandidate&&onHandoff){
      const boundaryBpm=tempoAtBeat(offset+remaining-.000001,tempoMap,sourceBpm)*tempoScale;
      const marginBeats=Math.max(
        Math.min(260*boundaryBpm/60000,options.meter*.75,remaining*.5),
        Tone.getContext().lookAhead*boundaryBpm/60+.06,
      );
      this.activeRun.handoffMarginBeats=marginBeats;
      transport.scheduleOnce(()=>{
        if(generation!==this.generation)return;
        const run=this.activeRun;
        if(!run||run.handoffFired)return;
        run.handoffFired=true;
        onHandoff();
      },transportPositionAtBeat(countBeats+remaining-marginBeats,options.meter));
    }
    const practiceStep=Math.ceil(offset*subdivision);
    const firstPracticeBeat=adopt
      // Start strictly beyond the adopted clock's look-ahead so no grid step
      // is ever clicked twice: steps the previous attempt's repeat already
      // scheduled into the audio output stay, and this repeat continues the
      // grid from the first step after that horizon.
      ?Math.ceil((transport.getTicksAtTime(this.outputTime(performance.now()))/transport.PPQ+Tone.getContext().lookAhead*initialBpm/60)*subdivision-.000001)/subdivision
      :countBeats+practiceStep/subdivision-offset;
    if(this.clickRepeatId!=null){transport.clear(this.clickRepeatId);this.clickRepeatId=null;}
    // The repeat's first occurrence is dispatched by Tone's main-thread tick
    // walk. A busy frame (slow runner, GC pause) can let that walk begin only
    // after the step's scheduled time has passed, and Tone then advances the
    // repeat past the missed occurrence: the resumed grid silently starts one
    // step late and the boundary step's accent - the pattern the paused state
    // displays, and what the resume replays - never sounds. Schedule that
    // first grid step directly on the Web Audio timeline instead, and let the
    // repeat continue from the following step. The direct click is immune to
    // main-thread dispatch latency because the audio timeline plays it on
    // time; its beat, log entry and visual scheduling stay identical to the
    // repeat path's.
    const firstStepTime=transportStart+transportSecondsAtBeat(firstPracticeBeat,this.activeRun.tempoSegments);
    const firstStep=Math.round((offset+firstPracticeBeat-countBeats)*subdivision);
    const firstStepBeat=firstStep/subdivision;
    // A non-adopted start is always in the future and an adopted step is
    // beyond the look-ahead horizon; the time guard merely keeps a corrupt
    // clock from scheduling into the past (the repeat below still covers the
    // grid from the next step).
    if(firstStepTime>=this.raw.currentTime-.001&&firstStepBeat>=offset-.000001&&firstStepBeat<clickLimit-.000001){
      const clickPerformance=this.perfAt(firstStepTime);
      if(this.clickLog.length>=64)this.clickLog.shift();
      this.clickLog.push({performanceTime:clickPerformance,beat:firstStepBeat});
      // Each beat dot re-uses ONE WAAPI animation for its lit and unlit
      // highlight transitions, so per-dot arms must arrive in chronological
      // order - the pending transition is always that dot's next event. With a
      // count-in, the audible first grid step is pre-scheduled here, before
      // the transport has dispatched any count-in click: arming its visuals
      // now would write the downbeat dot's lit transition FIRST, and the
      // count-in's later arms for the same dot (its downbeat, then the
      // hand-off to the next dot) would arrive afterwards and re-seek that
      // dot's animation away - erasing the pre-armed first-bar highlight. The
      // reported bug was exactly that: the accented first beat of the first
      // exercise bar never lit, while later downbeats did. Dispatch the arm
      // from the transport at the first practice beat instead, after every
      // count-in arm, and keep the direct pre-arm only where no count-in grid
      // (including an adopted boundary) precedes it.
      const firstStepArm=performanceTime=>visualMetronome.schedule(performanceTime,firstStepBeat,options.meter,subdivision);
      if(!adopt&&countBeats>0){
        transport.scheduleOnce(time=>{
          if(generation!==this.generation)return;
          firstStepArm(this.perfAt(time));
        },transportPositionAtBeat(firstPracticeBeat,options.meter));
      }else firstStepArm(clickPerformance);
      if(options.metronome)this.click(firstStepTime,((firstStep%(options.meter*subdivision))+options.meter*subdivision)%(options.meter*subdivision)===0,options.timbre);
    }
    this.clickRepeatId=transport.scheduleRepeat(time=>scheduleClick(time),interval,transportPositionAtBeat(firstPracticeBeat+1/subdivision,options.meter));
    // Establish the scoring origin from the actual scheduled start (the
    // transportStart computation above, before content scheduling). An
    // adopted run keeps the continuous transport running: transportStart
    // stays the adopted clock's start and runPerformance is the boundary's
    // exact performance time, so the successor's scoring origin is one
    // boundary later than the previous attempt's - never a fresh "now".
    if(!adopt)transport.start(transportStart);
    this.activeRun.transportStart=transportStart;
    this.activeRun.runPerformance=runPerformance;
    // An adopted run's axis is negative until the boundary: the run is live
    // and capturing input slightly before its first downbeat, and the
    // display mapping below projects those beats onto the previous bar's
    // tail so the playhead never jumps or freezes at the seam.
    const initialBeat=adopt
      ?offset+transport.getTicksAtTime(this.outputTime(performance.now()))/transport.PPQ-countBeats
      :offset-countBeats;
    this.lastBeat=initialBeat;
    this.activeRun.presentedBeat=initialBeat;
    // Position the notation mirror at the run's opening beat before the first
    // animation frame. The synchronous initial Rust tick used to do this via
    // update_score; periodic ticks now deliver feedback only because they run
    // post-commit and must not reposition the playhead, so the bridge owns
    // this one deliberate pre-position (same for count-in: hidden).
    const run=this.activeRun;
    const displayBeatOf=value=>adopt&&value<0?options.totalBeats+value:value;
    updateScore(scoreBeatForDisplay(Math.min(displayBeatOf(initialBeat),options.totalBeats-.000001),offset,options));
    onFrame(initialBeat,performance.now(),runPerformance,0);
    if(presentation.isActive())presentation.position(displayBeatOf(initialBeat),transport.bpm.value);
    // The successor has claimed the transport: stop driving the previous
    // run's visuals so the two frame loops never fight over the playhead.
    if(adopt&&previousRun)previousRun.superseded=true;
    let lastStateFrame=-Infinity;
    let lastAnimationFrame=performance.now();
    const frame = frameTimestamp => {
      if (generation !== this.generation) return;
      if(run.superseded)return;
      // Keep the score at the exact paused position during the short audio
      // scheduling lead-in. Without the clamp, resuming visibly jumps the
      // playhead backwards before the Tone transport starts.
      const now = performance.now();
      // One authoritative transport clock, two sampling bases: scoring,
      // completion and state bookkeeping sample at callback time (real
      // elapsed time, matching hit timestamps), while the presented playhead
      // projects the same transport at the animation frame's own timestamp so
      // callback-delay jitter cannot bend the within-bar displacement.
      // A frame whose callbacks are dispatched late - a long task blocked the
      // main thread and the compositor delivered the pending frame still
      // carrying the earlier frame's timestamp - would otherwise keep
      // projecting at that stale anchor, leaving the presented playhead a
      // frame or more behind the audible beat until a later frame. On-time
      // dispatch (within one shorter-than-vsync interval) keeps the frame's
      // own timestamp; a late frame anchors at the actual callback time so
      // both views recover to the audio timeline in that same frame.
      const elapsedBeats=elapsedTransportBeats(run,now);
      // One-shot origin reconciliation (issue 347 F1): the scoring origin was
      // pinned from the output-time fallback before getOutputTimestamp() was
      // usable. Now that the same correlation the playhead uses is available,
      // re-project the first practice beat's performance time and hand the
      // difference to the scoring tick so Rust rebases its origin. Bounded and
      // one-shot: a later correlation jitter must never re-time a running
      // attempt, and a correction larger than any plausible startup error is
      // treated as a clock discontinuity rather than silently applied.
      let originCorrection=0;
      if(run.originProvisional&&this.lastOutputSource==='correlated'){
        run.originProvisional=false;
        const corrected=this.perfAt(run.originAudioTime),delta=corrected-run.runPerformance;
        if(Number.isFinite(delta)&&Math.abs(delta)>0.5&&Math.abs(delta)<=250){
          run.runPerformance+=delta;
          run.boundaryPerf+=delta;
          run.originCorrectionMs=delta;
          run.originCorrectionResidualMs=this.lastOutputResidualMs;
          originCorrection=delta;
          playheadDebug.reconcileOrigin(delta);
        }
      }
      const projectedMs=Number.isFinite(frameTimestamp)&&now-frameTimestamp<=FRAME_DISPATCH_TOLERANCE_MS?frameTimestamp:now;
      const projectedBeats=elapsedTransportBeats(run,projectedMs);
      const frameInterval=now-lastAnimationFrame;
      performanceProfile.record('animation_frame_interval_ms',frameInterval);lastAnimationFrame=now;
      // The HUD measures the PRODUCTION transport frame's own cadence (not
      // the reference overlay's loop), gated so it costs nothing unless a
      // measurement mode is active. This keeps the readout representative of
      // normal playback and usable with the overlay disabled.
      if(playheadHud.active()){playheadHud.sample(frameInterval);playheadHud.render(now);}
      const beat = offset + elapsedBeats-countBeats;
      let projectedBeat = offset + projectedBeats-countBeats;
      // Clamp jitter-sized backward steps of the presented projection (see
      // PRESENTED_JITTER_BEATS). The callback-time beat is untouched: scoring
      // keeps its own monotonic watermarking against real hit timestamps.
      if(Number.isFinite(run.presentedBeat)&&projectedBeat<run.presentedBeat&&run.presentedBeat-projectedBeat<=PRESENTED_JITTER_BEATS)projectedBeat=run.presentedBeat;
      run.presentedBeat=Math.min(projectedBeat,options.totalBeats-.000001);
      const musicalBeat=Math.min(projectedBeat,options.totalBeats-.000001);
      this.lastBeat=Math.min(beat,options.totalBeats);
      // An adopted run is live slightly before its first downbeat; project
      // those negative-axis beats onto the previous bar's tail so the
      // playhead continues through the bar end and wraps at the boundary
      // instead of jumping back or freezing at the seam (issue 127).
      const displayBeat=displayBeatOf(musicalBeat);
      const scoreBeat=scoreBeatForDisplay(displayBeat,offset,options);
      const bars=options.displayBars;
      if(displayBeat>=0&&Array.isArray(bars)&&bars.length){
        const displayBar=Math.floor(scoreBeat/options.meter),previous=run.lastDisplayBar;
        if(Number.isInteger(previous)&&displayBar!==previous&&displayBar!==previous+1)scrollScoreToBeat(scoreBeat);
        run.lastDisplayBar=displayBar;
      }
      // Opt-in comparison channel: record what the presented projection would
      // have been under the former callback-time sampling, so the trace can
      // compare both sampling bases from a single run. Nothing here feeds
      // playback or scoring.
      if(playheadDebug.enabled){
        const callbackSampleBeat=scoreBeatForDisplay(Math.min(beat,options.totalBeats-.000001),offset,options);
        playheadDebug.observe({projectionMs:projectedMs,now,source:audio.lastOutputSource,residualMs:audio.lastOutputResidualMs,callbackX:positionAtBeat(callbackSampleBeat).x});
      }
      updateScore(scoreBeat,undefined,true);
      if(presentation.isActive())presentation.position(displayBeat,transport.bpm.value);
      visualMetronome.render(Math.min(displayBeat,options.totalBeats-.000001),options.meter,subdivision,now);
      // UI counters and scoring state do not need 60 updates per second. Keep
      // the playhead on every display frame, independent of the WASM work.
      // The scoring/UI tick is also a diagnostic switch: with it off, the
      // playhead and transport keep moving while the scoring/state work stops
      // (results are not saved for such a run), isolating its contribution to
      // frame pacing. Run completion is checked below, independent of this.
      if(diagnostics.stateTick&&(now-lastStateFrame>=32||beat>=options.totalBeats||originCorrection!==0)){
        lastStateFrame=now;
        const tickBeat=beat,tickNow=now,tickStart=run.runPerformance??runPerformance;
        // iPadOS evidence: running the WASM scoring/UI tick inside this
        // animation-frame callback was the largest remaining cause of
        // playhead stutter, because its cost extended the same frame's
        // callback batch ahead of that frame's rendering steps. Dispatch it
        // as a separate macrotask instead, so the playhead writes are
        // followed directly by the rendering steps rather than by scoring
        // work; the tick then runs in the interval before the next frame,
        // where it can still contend with (but no longer sits inside) the
        // playhead commit's critical path. This is not a second clock - the
        // transport frame alone decides when scoring work is due, and
        // flushPendingTick keeps pause/stop/completion ordered with any
        // dispatched tick. Neither timeout completion nor rAF completion is
        // itself a presentation fence: the compositor presents
        // asynchronously.
        // The origin correction is delivered synchronously and exactly once:
        // deferral coalesces ticks, and a superseded tick must not lose the
        // rebase while a later frame already reports the corrected origin.
        if(originCorrection!==0){
          const started=performance.now();
          onFrame(tickBeat,tickNow,tickStart,originCorrection);
          recordTickDuration(performance.now()-started);
        }else{
          deferTick(()=>{ if(generation!==this.generation)return; const started=performance.now(); onFrame(tickBeat,tickNow,tickStart,0); recordTickDuration(performance.now()-started); });
        }
      }
      // Adaptive handoff (issue 127): slightly before the musical boundary,
      // hand the running transport to the successor attempt. The transport
      // callback backstop above usually wins; this rAF trigger covers
      // scheduler ticks that fired early relative to the presented frame.
      if(options.continuationCandidate&&onHandoff&&!run.handoffFired
        &&elapsedBeats>=countBeats+remaining-run.handoffMarginBeats
        &&elapsedBeats<countBeats+remaining){
        run.handoffFired=true;
        onHandoff();
      }
      if (elapsedBeats >= countBeats+remaining+scoringTailBeats) {
        // The final scoring tick must land before the run is torn down.
        flushPendingTick();
        // An adaptive attempt (issue 127) hands the still-running transport
        // to its successor at the handoff, so this tail must not stop the
        // clock when a successor adopted it. If no successor was launched
        // (session completed or stopped, scoring error) this run still owns
        // the transport and ends here, as a normal completion would.
        if(!options.continuationCandidate||this.activeRun===run){
          this.stop();
          // With the scoring/UI tick disabled there is no final feedback tick to
          // hide the playhead at the end of the run; do it here so a diagnostic
          // run ends visually identical to a normal one.
          if(!diagnostics.stateTick)updateScore(-1);
        }
        onDone();
      } else this.raf = requestAnimationFrame(frame);
    };
    this.raf = requestAnimationFrame(frame);
    playheadDebug.start({options,offset,tempoMap,sourceBpm,tempoScale,runPerformance});
    return { runPerformance, runAudio: runPerformance, state: this.state };
  },
  // Guided latency calibration (issue 274): four audibly distinct count-in
  // beats (crisp timbre, accented) followed by twelve woodblock beat cues at
  // a fixed 80 BPM - the first two cues are unscored practice beats and the
  // last ten are measured. Every click is scheduled on the audio context
  // clock and projected into the performance clock with the same output
  // timestamp correlation the playhead uses, so the returned cue times are
  // directly comparable with Web MIDI event timestamps and never depend on a
  // JS callback, setTimeout or animation-frame arrival. stopCalibration()
  // bumps a generation so an in-flight unlock can no longer schedule cues and
  // silences every still-scheduled calibration click.
  async calibration() {
    // Capture the generation before any await (issue 308): a cancellation
    // during the Preparing stage must be observed after the audio unlock and
    // sample loads, otherwise the attempt schedules ghost clicks after the
    // user has already cancelled.
    const generation=this.calibrationGeneration??0;
    await this.ensure();
    if((this.calibrationGeneration??0)!==generation)return [];
    await this.waitForMetronome('woodblock');
    if((this.calibrationGeneration??0)!==generation)return [];
    await this.waitForMetronome('crisp');
    if((this.calibrationGeneration??0)!==generation)return [];
    // Cue times are projected into the performance clock. A projection made
    // while getOutputTimestamp() is unusable AND output latency is not yet
    // established folds the clock-reference error into the saved offset
    // (issue 347 F4: 6-12 ms measured with a cold context). The correlation
    // becomes usable within a few frames, so wait for it (bounded) before
    // scheduling instead of calibrating against a wrong clock.
    for(let attempt=0;attempt<30;attempt++){
      this.outputTime(performance.now());
      if(this.lastOutputSource==='correlated'||(this.outputContext?.outputLatency??0)>0)break;
      await new Promise(resolve=>requestAnimationFrame(resolve));
      if((this.calibrationGeneration??0)!==generation)return [];
    }
    const beatSeconds=.75, start=this.raw.currentTime+.6, cues=[], sink=new Set();
    this.calibrationVoices=sink;
    for(let i=0;i<16;i++){
      const time=start+i*beatSeconds;
      this.click(time,i<4,i<4?'crisp':'woodblock',sink);
      if(i>=4)cues.push(this.perfAt(time));
    }
    if((this.calibrationGeneration??0)!==generation){for(const source of sink)try{source.stop();}catch{}return [];}
    return cues;
  },
  stopCalibration() {
    this.calibrationGeneration=(this.calibrationGeneration??0)+1;
    if(this.calibrationVoices){for(const source of this.calibrationVoices)try{source.stop();}catch{} this.calibrationVoices=null;}
  }
};

// Fetch and decode the acoustic layers as soon as the app loads. Creating and
// filling AudioBuffers is safe before the browser grants playback; Tone.start()
// remains inside ensure() so autoplay rules are still respected.
try { audio.preload(); }
catch(error) { audio.state='unavailable';audio.lastSnareError=audioErrorMessage(error); }

const SCORE_TOP_MARGIN=30,SCORE_ROW_HEIGHT=132,SCORE_BOTTOM_MARGIN=10;
let scoreData = { notes:[], svg:null, playhead:null, playheadOverlay:null, markerLayer:null, paintedGroups:new Set(), totalBeats:16, meter:4, container:null, bars:[], viewportWidth:0, viewportHeight:0, rowHeight:SCORE_ROW_HEIGHT, maxScroll:0, cameraY:0, preserveCameraBar:null, preserveViewportOnRewind:false, lastPlayheadRow:-1, lastPlayheadVisible:false, lastBeat:-Infinity, lastJudgements:[] };
let pendingScoreFeedback=null,pendingScoreFeedbackFrame=0,pendingScoreFeedbackTask=0;
let selectedBars=new Set();
let scoreSelectionCallback=null;
// Adaptive remediation focus (issue 195): while adaptive training guides
// single-bar practice, the notation keeps the full sheet visible but subdues
// every bar except the active remediation bar. `null` restores normal
// contrast for full-sheet assessment, exit and stop.
let adaptiveFocusBar=null;
function applyAdaptiveFocusBar(){
  const svg=scoreData.svg;
  if(!svg)return;
  if(adaptiveFocusBar===null)svg.removeAttribute('data-adaptive-focus-bar');
  else svg.setAttribute('data-adaptive-focus-bar',String(adaptiveFocusBar));
  for(const note of svg.querySelectorAll('.score-note')){
    note.classList.toggle('adaptive-focus-muted',adaptiveFocusBar!==null&&Number(note.dataset.scoreBar)!==adaptiveFocusBar);
  }
  for(const label of svg.querySelectorAll('.score-measure-number')){
    label.classList.toggle('adaptive-focus-muted',adaptiveFocusBar!==null&&Number(label.dataset.scoreBar)!==adaptiveFocusBar);
  }
  for(const area of svg.querySelectorAll('.score-bar-highlight')){
    const active=adaptiveFocusBar===Number(area.dataset.scoreBar);
    area.classList.toggle('adaptive-focus-active',active);
    // `aria-current` pairs the visual emphasis with a non-colour cue.
    if(active)area.setAttribute('aria-current','true');
    else area.removeAttribute('aria-current');
  }
}
function setAdaptiveFocusBar(bar){
  const value=bar==null?null:Number(bar);
  const focus=value!==null&&Number.isInteger(value)?value:null;
  if(focus===adaptiveFocusBar)return;
  adaptiveFocusBar=focus;
  applyAdaptiveFocusBar();
}
function applySelectedBarRange(){
  if(!scoreData.svg)return;
  for(const label of scoreData.svg.querySelectorAll('.score-measure-number[data-score-bar]')){
    const bar=Number(label.dataset.scoreBar);
    label.classList.toggle('selected-bar-number',selectedBars.has(bar));
  }
  for(const area of scoreData.svg.querySelectorAll('.score-bar-highlight')){
    const bar=Number(area.dataset.scoreBar),selected=selectedBars.has(bar);
    area.classList.toggle('selected',selected);area.setAttribute('aria-pressed',String(selected));
  }
}
function setSelectedBars(bars){selectedBars=new Set(Array.isArray(bars)?bars.map(Number):[]);applySelectedBarRange();}
function bindScoreSelection(callback){scoreSelectionCallback=callback;}
let scoreResizeObserver=null;
let scoreScrollContainer=null;
const handText = hand => hand === 'R' ? 'R' : hand === 'L' ? 'L' : '·';
const durationTable=[[4,'w',false,false],[3,'h',true,false],[2,'h',false,false],[1.5,'q',true,false],[1,'q',false,false],[.75,'8',true,false],[2/3,'q',false,true],[.5,'8',false,false],[.375,'16',true,false],[1/3,'8',false,true],[.25,'16',false,false],[1/6,'16',false,true],[.125,'32',false,false]];
const durationSpec = beats => durationTable.find(([value])=>Math.abs(value-beats)<.001)??durationTable.at(-1);
const writtenDuration = beats => {const [,duration,,tuplet]=durationSpec(beats);return tuplet?`${duration}t`:duration;};
function noteWithDuration(keys,beats,rest=false) {
  const [,duration,dotted,tuplet]=durationSpec(beats),note=new StaveNote({keys,duration:`${duration}${rest?'r':''}`,clef:'percussion',stemDirection:1});
  if(dotted){Dot.buildAndAttach([note],{all:!rest});note.applyTickMultiplier(3,2);}
  if(tuplet)note.rudimentTuplet=true;
  return note;
}
function restValues(gap) { const values=[];let left=gap;for(const [value] of durationTable)while(left>=value-.001){values.push(value);left-=value;}if(left>.001)values.push(.25);return values; }
function tupletsFor(slots) {
  const groups=[];let run=[];
  const flush=()=>{for(let index=0;index+2<run.length;index+=3)groups.push(run.slice(index,index+3));run=[];};
  for(const slot of slots){if(slot.rudimentTuplet)run.push(slot);else flush();}
  flush();
  return groups.map(notes=>new Tuplet(notes,{numNotes:3,notesOccupied:2,bracketed:true}));
}
// Conventional percussion staff positions, keyed by the classified
// instrument name Rust reports for live strikes. Each instrument engraves at
// one position, shared by every GM note of that instrument above, so the kit
// reads as the standard descending ladder — bass f/4, floor tom a/4, snare
// c/5, mid tom d/5, high tom e/5, then cymbals above (ride f/5/x, hi-hat
// g/5/x, crash a/5/x). No non-snare instrument may share the snare's c/5
// slot, and unknown instruments must not be misrepresented as snare, so they
// use the "other" cross-notehead glyph rather than the plain snare notehead.
const instrumentStaffKeys={kick:'f/4',snare:'c/5',closed_hat:'g/5/x',open_hat:'g/5/x',pedal_hat:'g/5/x',ride:'f/5/x',crash:'a/5/x',tom:'d/5',tom1:'e/5',tom2:'d/5',tom3:'a/4',other_percussion:'c/5/x',unknown:'c/5/x'};
// Accessible names for unmatched-marker feedback, matching the engraving
// vocabulary (never "snare" for a non-snare strike).
const instrumentMarkerLabels={kick:'kick',snare:'snare',closed_hat:'closed hi-hat',open_hat:'open hi-hat',pedal_hat:'pedal hi-hat',ride:'ride',crash:'crash',tom:'tom',tom1:'high tom',tom2:'mid tom',tom3:'floor tom',other_percussion:'other percussion',unknown:'unknown percussion'};
const instrumentMarkerLabel=instrument=>instrumentMarkerLabels[instrument]??'other percussion';
function pitchForHit(hit) {
  const note=Number(hit.note),byNote={
    35:'f/4',36:'f/4',37:'c/5/x',38:'c/5',39:'a/5/x',40:'c/5',
    41:'a/4',42:'g/5/x',43:'a/4',44:'g/5/x',45:'d/5',46:'g/5/x',
    47:'d/5',48:'e/5',49:'a/5/x',50:'e/5',51:'f/5/x',52:'a/5/x',
    53:'f/5/D2',54:'g/5/x',55:'a/5/x',56:'c/5',57:'a/5/x',
    58:'c/5/x',59:'f/5/x',60:'d/5',61:'b/4',62:'c/5/x',63:'c/5',
    64:'g/4',65:'d/5',66:'a/4',67:'f/5',68:'c/5',69:'g/5/x',
    70:'g/5/x',71:'a/5/x',72:'f/5/x',73:'c/5/x',74:'e/5/x',
    75:'d/5',76:'f/5',77:'b/4',78:'g/4/x',79:'c/5/x',
    80:'a/5/x',81:'a/5/x'
  };
  if(Number.isInteger(note)&&byNote[note])return byNote[note];
  // Instrument fallback for hits without a usable GM note number (for
  // example live kit strikes classified through device-specific bindings).
  return instrumentStaffKeys[hit.instrument]??'c/5/x';
}
function instrumentForHit(hit) {
  // Rust classifies MIDI notes; engraving must not silently reinterpret them.
  if(!hit.instrument)throw new Error('Notation requires a classified instrument');
  return hit.instrument;
}
function articulationForHit(hit) {
  return hit.articulation??'unspecified';
}
function renderScore(exercise, minimumRowHeightOverride=0, layoutPass=0, focusBarOverride=null, topMarginOverride=0) {
  const profileStart=performanceProfile.enabled&&layoutPass===0?performance.now():0;
  const element = document.getElementById('notation'); if (!element) return;
  const isResize=scoreData.exercise===exercise;
  const active=document.activeElement;
  const focusBar=focusBarOverride??(isResize&&element.contains(active)&&active?.classList.contains('score-bar-highlight')?Number(active.dataset.scoreBar):null);
  element.innerHTML = '';
  const previousBeat=isResize&&Number.isFinite(scoreData.lastBeat)?scoreData.lastBeat:-99;
  const previousJudgements=isResize?scoreData.lastJudgements:[];
  if(!isResize){element.scrollTop=0;element.scrollLeft=0;}
  const hits=exercise.hits,metersPerBar=exercise.meter_numerator*4/Math.max(1,exercise.meter_denominator);
  const lastBeat=hits.reduce((last,hit)=>Math.max(last,hit.notation_beat??hit.beat),0);
  const barCount=Math.max(1,Math.floor(lastBeat/metersPerBar)+1);
  const onsetGroupsByBar=Array.from({length:barCount},()=>new Map()),onsetBuckets=new Map(),graceHits=[];
  for(const hit of hits){
    const position=hit.notation_beat??hit.beat;
    if(!Number.isFinite(position))continue;
    if(hit.grace){graceHits.push({hit,position});continue;}
    const bar=Math.floor((position+.001)/metersPerBar);
    if(bar<0||bar>=barCount)continue;
    const key=position.toFixed(4),groups=onsetGroupsByBar[bar];
    let group=groups.get(key);
    if(!group){
      group={position,hits:[],graceHits:[]};groups.set(key,group);
      const bucket=Math.round(position*1000),bucketGroups=onsetBuckets.get(bucket)??[];
      bucketGroups.push(group);onsetBuckets.set(bucket,bucketGroups);
    }
    group.hits.push(hit);
  }
  for(const {hit,position} of graceHits){
    const bucket=Math.round(position*1000),candidates=[];
    for(let offset=-1;offset<=1;offset++)candidates.push(...(onsetBuckets.get(bucket+offset)??[]));
    const group=candidates
      .filter(candidate=>Math.abs(candidate.position-position)<.001)
      .sort((left,right)=>Math.abs(left.position-position)-Math.abs(right.position-position))[0];
    group?.graceHits.push(hit);
  }
  const orderedOnsetsByBar=onsetGroupsByBar.map(groups=>[...groups.values()].sort((left,right)=>left.position-right.position));
  const singleLine=exercise.staff_mode==='single_line'&&hits.length>0&&hits.every(hit=>instrumentForHit(hit)==='snare');
  const width=Math.max(280,element.clientWidth),availableWidth=Math.max(240,width-28);
  const compactLandscape=window.innerHeight<=600&&window.innerWidth>window.innerHeight;
  const scoreTopMargin=topMarginOverride||(compactLandscape?25:SCORE_TOP_MARGIN),scoreBottomMargin=compactLandscape?7:SCORE_BOTTOM_MARGIN;
  const renderer=new Renderer(element,Renderer.Backends.SVG);
  const notesMeta=[],firstNoteByRow=[],barLayouts=[],staves=[],barSlots=new Map(),barSlotBeats=new Map(),barSlotDurations=new Map(),beams=[],tuplets=[],eventHitsByNote=new Map();
  const firstStave=new Stave(14,scoreTopMargin,availableWidth);
  firstStave.setConfigForLines(Array.from({length:5},(_,index)=>({visible:!singleLine||index===2})));
  firstStave.setBegBarType(BarlineType.NONE).addClef('percussion').addTimeSignature(`${exercise.meter_numerator}/${exercise.meter_denominator}`);
  const headerWidth=firstStave.getNoteStartX()-14;
  const musicWidth=Math.max(120,availableWidth-headerWidth);
  const barsPerLine=1;
  const barWidth=musicWidth/barsPerLine,lineCount=Math.ceil(barCount/barsPerLine);
  const viewportHeight=Math.max(0,element.clientHeight);
  const availableSystemHeight=Math.max(1,viewportHeight-scoreTopMargin-scoreBottomMargin);
  const minimumRowHeight=Math.max(compactLandscape?84:94,minimumRowHeightOverride);
  const targetSystems=Math.max(1,Math.min(lineCount,Math.floor(availableSystemHeight/minimumRowHeight)||1));
  const fittedRowHeight=availableSystemHeight/targetSystems;
  const scoreRowHeight=Math.max(minimumRowHeight,Math.min(compactLandscape?118:SCORE_ROW_HEIGHT,fittedRowHeight||SCORE_ROW_HEIGHT));
  const height=scoreTopMargin+lineCount*scoreRowHeight+scoreBottomMargin;
  renderer.resize(width,height);
  const context=renderer.getContext(),systemBarCounts=[],systemWidths=[];
  const beamGroups=exercise.meter_numerator>=6&&exercise.meter_numerator%3===0
    ?[new Fraction(3,Math.max(1,exercise.meter_denominator))]
    :[new Fraction(1,Math.max(1,exercise.meter_denominator))];
  for(let row=0;row<lineCount;row++){
    const rowBarCount=Math.min(barsPerLine,barCount-row*barsPerLine),staveWidth=headerWidth+rowBarCount*barWidth;
    const stave=row===0?firstStave:new Stave(14,scoreTopMargin+row*scoreRowHeight,staveWidth);
    if(row>0){
      stave.setConfigForLines(Array.from({length:5},(_,index)=>({visible:!singleLine||index===2})));
      stave.setBegBarType(BarlineType.NONE).addClef('percussion').addTimeSignature(`${exercise.meter_numerator}/${exercise.meter_denominator}`);
    }
    if(row===lineCount-1)stave.setEndBarType(BarlineType.END);
    stave.setWidth(staveWidth).setContext(context).draw();staves.push(stave);
    systemBarCounts.push(rowBarCount);systemWidths.push(staveWidth);
  }
  for(let bar=0;bar<barCount;bar++){
    const row=Math.floor(bar/barsPerLine),stave=staves[row];
    const firstLine=singleLine?2:0,lastLine=singleLine?2:4;
    const xStart=stave.getNoteStartX()+(bar%barsPerLine)*barWidth;
    barLayouts.push({index:bar,startBeat:bar*metersPerBar,endBeat:(bar+1)*metersPerBar,row,xStart,xEnd:xStart+barWidth,y:stave.getY(),y1:stave.getYForLine(firstLine)-12,y2:stave.getYForLine(lastLine)+12});
  }
  const rowTickablesByRow=[];
  for(let row=0;row<lineCount;row++){
    const firstBar=row*barsPerLine,lastBar=Math.min(barCount,firstBar+barsPerLine),rowTickables=[];
    for(let bar=firstBar;bar<lastBar;bar++){
      const start=bar*metersPerBar,end=start+metersPerBar,slots=[];
      const ordered=orderedOnsetsByBar[bar];let cursor=start;
      for(let index=0;index<ordered.length;index++){
        const group=ordered[index],next=ordered[index+1]?.position??end;
        if(group.position>cursor+.001){
          for(const value of restValues(group.position-cursor)){
            const rest=noteWithDuration(['b/4'],value,true);barSlotBeats.set(rest,cursor);barSlotDurations.set(rest,value);slots.push(rest);cursor+=value;
          }
        }
        const keys=[...new Set(group.hits.map(pitchForHit))];
        // One sticking label per hand, anchored at that hand's own notehead, so
        // simultaneous foot/hand strokes (R/L/F annotations) keep every explicit
        // label instead of suppressing labels on mixed-hand chords.
        const handByHead=new Map();
        for(const hit of group.hits){
          if(hit.hand!=='R'&&hit.hand!=='L')continue;
          handByHead.set(hit.hand,keys.indexOf(pitchForHit(hit)));
        }
        const requestedDuration=Math.min(...group.hits.map(hit=>hit.notation_duration_beats||.25));
        const value=Math.min(requestedDuration,next-group.position,end-group.position);
        const note=noteWithDuration(keys,value);
        eventHitsByNote.set(note,group.hits);
        // Keep sticking below the staff so accents cannot displace individual hand labels.
        for(const [hand,headIndex] of handByHead)note.addModifier(new Annotation(handText(hand)).setVerticalJustification(STICKING_PLACEMENT).setFont('Inter',11,'700'),Math.max(0,headIndex));
        // Tag the accent glyph so theme CSS can colour it without per-frame work;
        // VexFlow renders articulations as plain text inside the notehead group.
        if(group.hits.some(hit=>hit.accent)){note.rudimentAccent=new Articulation('a>').setPosition(3);note.addModifier(note.rudimentAccent,0);}
        barSlotBeats.set(note,group.position);barSlotDurations.set(note,value);slots.push(note);
        for(const hit of group.hits){const key=pitchForHit(hit),meta={note,beat:hit.beat,notationBeat:group.position,durationBeats:value,hit,key,headIndex:Math.max(0,keys.indexOf(key)),row,bar};notesMeta.push(meta);firstNoteByRow[row]??=meta;}
        const ornamentHits=group.graceHits;
        if(ornamentHits.length){
          const graceNotes=ornamentHits.map(hit=>{
            const key=pitchForHit(hit),graceNote=new GraceNote({keys:[key],duration:'16',clef:'percussion',stemDirection:1,slash:true});
            if(hit.hand==='R'||hit.hand==='L')graceNote.addModifier(new Annotation(handText(hit.hand)).setVerticalJustification(STICKING_PLACEMENT).setFont('Inter',8,'600'),0);
            eventHitsByNote.set(graceNote,[hit]);
            const meta={note:graceNote,beat:hit.beat,notationBeat:group.position,durationBeats:.125,hit,key,headIndex:0,row,bar};notesMeta.push(meta);firstNoteByRow[row]??=meta;
            return graceNote;
          });
          const graceGroup=new GraceNoteGroup(graceNotes,false);
          if(graceNotes.length>1)graceGroup.beamNotes();
          note.addModifier(graceGroup,0);
        }
        cursor=group.position+value;
      }
      if(cursor<end-.001)for(const value of restValues(end-cursor)){
        const rest=noteWithDuration(['b/4'],value,true);barSlotBeats.set(rest,cursor);barSlotDurations.set(rest,value);slots.push(rest);cursor+=value;
      }
      barSlots.set(bar,slots);rowTickables.push(...slots);
      tuplets.push(...tupletsFor(slots).map(tuplet=>({element:tuplet,row})));
      beams.push(...Beam.generateBeams(slots,{groups:beamGroups,stemDirection:1}).map(beam=>({element:beam,row})));
    }
    rowTickablesByRow.push(rowTickables);
  }
  // The engraved grid's resolution: the shortest duration any slot (note or
  // rest) is drawn with in this exercise. One subdivision of this resolution
  // is reserved as balanced spacing at each end of every bar's rhythmic area,
  // so equivalent bars share one beat-relative coordinate map.
  let gridPad=Infinity;
  for(const duration of barSlotDurations.values())if(duration<gridPad)gridPad=duration;
  if(!Number.isFinite(gridPad)||gridPad<=0)gridPad=0;
  for(let row=0;row<lineCount;row++){
    const firstBar=row*barsPerLine,lastBar=Math.min(barCount,firstBar+barsPerLine),rowTickables=rowTickablesByRow[row];
    const voice=new Voice({numBeats:(lastBar-firstBar)*metersPerBar,beatValue:4}).setStrict(false);
    voice.addTickables(rowTickables);
    new Formatter().joinVoices([voice]).format([voice],staves[row].getNoteEndX()-staves[row].getNoteStartX());
    // The clef and time signature are a separate introductory layout area: each
    // bar's rhythmic area runs from the header's glyph padding (just right of
    // the stave's note start) to the drawn closing barline, independent of the
    // formatter's note positions. The bar's beat map is linear in musical time
    // across that area, inset by one finest-subdivision (gridPad) at the start:
    // a uniform grid of equal-duration notes then gets identical leading,
    // inter-note and trailing gaps, the first onset keeps clear of the header,
    // and the playhead - which shares this exact map through positionAtBeat -
    // reaches the closing barline exactly at the bar's final beat. Rests,
    // syncopation, mixed durations and triplets all map proportionally because
    // placement depends only on musical time, never on note count.
    const stavePadding=Metrics.get('Stave.padding',0);
    const noteStartX=staves[row].getNoteStartX();
    const rowRhythmicStart=noteStartX+stavePadding;
    const rowRhythmicEnd=staves[row].getX()+staves[row].getWidth();
    const rowRhythmicWidth=Math.max(1,rowRhythmicEnd-rowRhythmicStart);
    for(let bar=firstBar;bar<lastBar;bar++){
      const layout=barLayouts[bar],slotIndex=bar-firstBar,barRhythmicWidth=rowRhythmicWidth/(lastBar-firstBar);
      const xStart=rowRhythmicStart+slotIndex*barRhythmicWidth;
      const xEnd=bar===lastBar-1?rowRhythmicEnd:rowRhythmicStart+(slotIndex+1)*barRhythmicWidth;
      layout.gridPad=gridPad;
      layout.beatWidth=Math.max(1,xEnd-xStart);
      layout.pixelsPerBeat=layout.beatWidth/(metersPerBar+gridPad);
      layout.xStart=xStart;layout.xEnd=xStart+layout.beatWidth;
      // VexFlow draws a note at tickContext.x + stave note start + Stave.padding
      // (see Note.getAbsoluteX), so the tick context must carry the desired
      // notehead centre relative to the stave's note start: subtract the note
      // start here for the drawn centres to land on the absolute linear beat
      // map anchored at the rhythmic area start. Any residual glyph-metrics
      // offset is absorbed by the post-draw correction.
      for(const slot of barSlots.get(bar)??[]){
        const tickContext=slot.getTickContext(),xShift=slot.getX()-tickContext.getX();
        const targetCenter=xStart+(gridPad+barSlotBeats.get(slot)-layout.startBeat)*layout.pixelsPerBeat;
        tickContext.setX(targetCenter-noteStartX-xShift-slot.getGlyphWidth()/2-stavePadding);
      }
    }
    // Wrap each row's engraved tickables in one group so the inter-system
    // clearance measurement reads one bbox per row instead of one per note.
    context.openGroup('score-system-row')?.setAttribute('data-system-row',String(row));
    voice.draw(context,staves[row]);
    for(const tickable of rowTickables)if(tickable.isRest?.())tickable.getSVGElement?.()?.setAttribute('data-score-rest','true');
    context.closeGroup();
  }
  // Beams and tuplets are drawn after every voice is formatted; each row's
  // beams and tuplets share that row's wrapper group so inter-system clearance
  // stays a per-row measurement instead of a per-note one.
  const beamsByRow=Array.from({length:lineCount},()=>[]),tupletsByRow=Array.from({length:lineCount},()=>[]);
  for(const {element:beam,row} of beams)beamsByRow[row]?.push(beam);
  for(const {element:tuplet,row} of tuplets)tupletsByRow[row]?.push(tuplet);
  for(let row=0;row<lineCount;row++){
    if(!beamsByRow[row]?.length&&!tupletsByRow[row]?.length)continue;
    context.openGroup('score-system-row')?.setAttribute('data-system-row',String(row));
    for(const beam of beamsByRow[row]){beam.setContext(context).draw();beam.getSVGElement?.()?.setAttribute('data-system-row',String(row));}
    for(const tuplet of tupletsByRow[row]){tuplet.setContext(context).draw();tuplet.getSVGElement?.()?.setAttribute('data-system-row',String(row));}
    context.closeGroup();
  }
  const svg=element.querySelector('svg');
  for(let row=0;row<lineCount;row++){
    const firstNote=firstNoteByRow[row],head=firstNote?.note.getSVGElement?.()?.querySelector('.vf-notehead > text');
    const bounds=head?.getBBox();
    if(!firstNote||!bounds)continue;
    const layout=barLayouts[firstNote.bar],target=layout.xStart+(layout.gridPad+firstNote.notationBeat-layout.startBeat)*layout.pixelsPerBeat;
    const correction=bounds.x+bounds.width/2-target;
    for(let bar=row*barsPerLine;bar<Math.min(barCount,(row+1)*barsPerLine);bar++){
      barLayouts[bar].xStart+=correction;barLayouts[bar].xEnd+=correction;
    }
  }
  for(let bar=0;bar<barCount-1;bar++){
    if(barLayouts[bar].row!==barLayouts[bar+1].row)continue;
    const stave=staves[barLayouts[bar].row],x=barLayouts[bar].xEnd-Math.min(12,barWidth*.06);
    const barline=document.createElementNS('http://www.w3.org/2000/svg','line');
    barline.setAttribute('class','score-barline');barline.setAttribute('x1',String(x));barline.setAttribute('x2',String(x));
    barline.setAttribute('y1',String(singleLine?stave.getYForLine(2)-9:stave.getYForLine(0)));
    barline.setAttribute('y2',String(singleLine?stave.getYForLine(2)+9:stave.getYForLine(4)));
    barline.setAttribute('stroke-width','1.2');svg?.appendChild(barline);
  }
  for(let bar=0;bar<barCount;bar++){
    const stave=staves[barLayouts[bar].row],label=document.createElementNS('http://www.w3.org/2000/svg','text');
    const x=bar===0||bar%barsPerLine===0?stave.getX()+6:barLayouts[bar].xStart-8;
    label.setAttribute('class','score-measure-number');label.setAttribute('x',String(x));
    label.dataset.scoreBar=String(bar);
    label.setAttribute('y',String(stave.getYForLine(0)-12));label.setAttribute('text-anchor',bar===0||bar%barsPerLine===0?'start':'end');
    label.setAttribute('font-family','Inter, sans-serif');label.setAttribute('font-size','10');label.setAttribute('font-weight','600');
    label.textContent=String(bar+1);svg?.appendChild(label);
  }
  if (svg) {
    svg.setAttribute('role','group');svg.setAttribute('aria-label',`${exercise.title} percussion notation with sticking`);
    const highlights=document.createElementNS('http://www.w3.org/2000/svg','g');
    for(const bar of barLayouts){
      const area=document.createElementNS('http://www.w3.org/2000/svg','rect');
      area.setAttribute('class','score-bar-highlight');area.dataset.scoreBar=String(bar.index);
      const left=bar.index%barsPerLine===0?14:Math.max(14,bar.xStart-12),right=Math.min(width-14,bar.xEnd);
      area.setAttribute('x',String(left));area.setAttribute('y',String(scoreTopMargin+bar.row*scoreRowHeight-12));
      area.setAttribute('width',String(Math.max(0,right-left)));area.setAttribute('height',String(scoreRowHeight-4));
      area.setAttribute('rx','6');area.setAttribute('role','button');area.setAttribute('tabindex',bar.index===(focusBar??0)?'0':'-1');area.setAttribute('aria-label',`Select bar ${bar.index+1}`);
      area.addEventListener('keydown',event=>{
        if(event.key==='Enter'||event.key===' '){event.preventDefault();event.stopPropagation();scoreSelectionCallback?.(bar.index,event.shiftKey);}
        else if(['ArrowLeft','ArrowUp','ArrowRight','ArrowDown'].includes(event.key)){
          event.preventDefault();event.stopPropagation();
          const direction=['ArrowLeft','ArrowUp'].includes(event.key)?-1:1;
          const next=highlights.children[Math.max(0,Math.min(barLayouts.length-1,bar.index+direction))];
          if(next){area.setAttribute('tabindex','-1');next.setAttribute('tabindex','0');next.focus();}
        }
      });
      highlights.appendChild(area);
    }
    svg.insertBefore(highlights,svg.firstChild);
    svg.addEventListener('click',event=>{
      const point=svg.createSVGPoint(),matrix=svg.getScreenCTM();if(!matrix)return;
      point.x=event.clientX;point.y=event.clientY;const local=point.matrixTransform(matrix.inverse());
      const row=Math.floor((local.y-(scoreTopMargin-12))/scoreRowHeight);
      const bar=barLayouts.find(item=>item.row===row&&local.x>=(item.index%barsPerLine===0?14:Math.max(14,item.xStart-12))&&local.x<=Math.min(width-14,item.xEnd));
      if(bar)scoreSelectionCallback?.(bar.index,event.shiftKey);
    });
  }
  if(svg){
    svg.dataset.barsPerLine=String(barsPerLine);svg.dataset.staffLines=singleLine?'1':'5';
    svg.dataset.systemBarCounts=JSON.stringify(systemBarCounts);svg.dataset.systemWidths=JSON.stringify(systemWidths);
    svg.dataset.staffBounds=JSON.stringify(staves.map(stave=>({top:stave.getYForLine(singleLine?2:0),bottom:stave.getYForLine(singleLine?2:4)})));
    svg.dataset.systemRowHeight=String(scoreRowHeight);svg.dataset.systemCount=String(lineCount);
  }
  for (const meta of notesMeta) {
    const group=meta.note.getSVGElement?.();
    if(group){
      const eventHits=eventHitsByNote.get(meta.note)??[meta.hit];
      group.dataset.beat=String(meta.beat);group.dataset.writtenDuration=writtenDuration(meta.durationBeats);group.dataset.systemRow=String(meta.row);group.dataset.scoreBar=String(meta.bar);
      group.dataset.dotted=String(durationSpec(meta.durationBeats)[2]);
      group.dataset.tuplet=String(durationSpec(meta.durationBeats)[3]);
      group.dataset.grace=String(Boolean(meta.hit.grace));
      group.dataset.accent=String(Boolean(meta.hit.accent));
      const accent=meta.note.rudimentAccent;
      if(accent)for(const text of group.querySelectorAll('.vf-notehead > text')){if(text.textContent===accent.text){text.classList.add('score-accent');break;}}
      group.dataset.midiNotes=eventHits.map(candidate=>candidate.note??38).join(',');
      group.dataset.instruments=[...new Set(eventHits.map(instrumentForHit))].join(',');
      group.dataset.articulations=[...new Set(eventHits.map(articulationForHit))].join(',');
      group.classList.add('score-note');
      for(const [index,hit] of eventHits.entries()){
        if(instrumentForHit(hit)!=='open_hat'||group.querySelector(`.open-hat-articulation[data-hit-index="${index}"]`))continue;
        const key=pitchForHit(hit),headIndex=[...new Set(eventHits.map(pitchForHit))].indexOf(key);
        const head=group.querySelectorAll('.vf-notehead > text')[Math.max(0,headIndex)];
        const bounds=head?.getBBox();if(!bounds)continue;
        const open=document.createElementNS('http://www.w3.org/2000/svg','circle');
        open.setAttribute('class','open-hat-articulation');open.dataset.hitIndex=String(index);
        open.setAttribute('cx',String(bounds.x+bounds.width/2));open.setAttribute('cy',String(bounds.y-5));
        open.setAttribute('r','3.4');open.setAttribute('fill','none');open.setAttribute('stroke','currentColor');open.setAttribute('stroke-width','1.3');
        group.appendChild(open);
      }
    }
  }
  // Tag every sticking label by hand so theme CSS can colour R and L
  // consistently across all bars, independent of accents. Annotations in this
  // score are exclusively sticking glyphs, and VexFlow nests grace-note
  // annotations inside the note group, so one pass covers every occurrence.
  if(svg)for(const text of svg.querySelectorAll('.vf-annotation > text')){
    const hand=text.textContent;
    text.classList.add(hand==='R'?'score-sticking-r':hand==='L'?'score-sticking-l':'score-sticking');
  }
  // Cache feedback DOM refs and notehead geometry so painting never queries
  // the score tree or forces SVG layout during hits.
  for(const meta of notesMeta){
    const group=meta.note.getSVGElement?.();
    if(group){
      const noteheads=group.querySelectorAll('.vf-notehead');
      const notehead=noteheads[meta.headIndex??0]??noteheads[0];
      meta.group=group;meta.noteheads=noteheads;meta.notehead=notehead;
      meta.headText=notehead?.querySelector(':scope > text')??null;
    }
    const head=meta.headText;
    if(!head)continue;
    try{
      const bounds=head.getBBox();
      meta.headBounds={cx:bounds.x+bounds.width/2,cy:bounds.y+bounds.height/2,r:Math.max(6,bounds.width*.84)};
      const matrix=head.getCTM();
      meta.headCenterY=matrix?matrix.b*(bounds.x+bounds.width/2)+matrix.d*(bounds.y+bounds.height/2)+matrix.f:(bounds.y+bounds.height/2);
    }catch{}
  }
  if(svg){
    const textBaseline=text=>{
      const matrix=text.getCTM(),x=Number(text.getAttribute('x'))||0,y=Number(text.getAttribute('y'))||0;
      return matrix?matrix.b*x+matrix.d*y+matrix.f:y;
    };
    // Index the SVG once. Querying the complete score separately for every
    // system made this clearance check quadratic on long exercises (625 full
    // DOM scans for the 10,000-note benchmark).
    const stickingBaselines=Array.from({length:lineCount},()=>[]);
    for(const text of svg.querySelectorAll('.score-note .vf-annotation > text')){
      const row=Number(text.closest('.score-note')?.dataset.systemRow);
      if(Number.isInteger(row)&&stickingBaselines[row])stickingBaselines[row].push(textBaseline(text));
    }
    // Content-aware inter-system clearance: instead of comparing sticking
    // baselines only against the next system's accents, measure the extent of
    // every glyph the next system actually engraves above its stave — each
    // row's wrapper group (notes, stems, beams, tuplets, measure numbers)
    // carries data-system-row, and the stave's own top line is the floor.
    // Sticking labels (including stacked simultaneous R/L labels, covered by
    // the maximum baseline) must clear the topmost of those glyphs.
    const contentTops=Array.from({length:lineCount},()=>[]);
    for(const group of svg.querySelectorAll('.vf-score-system-row')){
      const row=Number(group.dataset.systemRow);
      if(!Number.isInteger(row)||!contentTops[row])continue;
      try{contentTops[row].push(group.getBBox().y);}catch{}
    }
    for(const text of svg.querySelectorAll('.score-measure-number')){
      const row=Math.floor(Number(text.dataset.scoreBar)/barsPerLine);
      if(!Number.isInteger(row)||!contentTops[row])continue;
      try{contentTops[row].push(text.getBBox().y);}catch{}
    }
    for(let row=0;row<lineCount;row++)contentTops[row].push(staves[row].getYForLine(singleLine?2:0));
    let shortfall=0;
    if(lineCount>1){
      const stickingBottoms=stickingBaselines.map(baselines=>baselines.length?Math.max(...baselines):null);
      const clearances=stickingBottoms.slice(0,-1).map((bottom,row)=>{
        if(bottom===null)return null;
        const tops=contentTops[row+1];
        return tops.length?Math.min(...tops)-bottom:null;
      });
      svg.dataset.systemMarkClearances=JSON.stringify(clearances);
      shortfall=Math.max(0,...clearances.filter(Number.isFinite).map(clearance=>SYSTEM_MARK_BASELINE_CLEARANCE-clearance));
    }
    // The SVG reserves room above the first stave too: stems, beams and
    // measure numbers engraved above the top line must not be clipped, so
    // content-aware spacing covers the top margin through the same pass.
    const topShortfall=Math.max(0,...contentTops.flat().map(top=>-top));
    if((shortfall>.5||topShortfall>.5)&&layoutPass<2){
      renderScore(exercise,shortfall>.5?Math.ceil(scoreRowHeight+shortfall):minimumRowHeightOverride,layoutPass+1,focusBar,topShortfall>.5?Math.ceil(scoreTopMargin+topShortfall):topMarginOverride);
      if(layoutPass===0)performanceProfile.record('notation_render_ms',performance.now()-profileStart);
      return;
    }
  }
  const markers=document.createElementNS('http://www.w3.org/2000/svg','g');markers.id='unmatched-markers';markers.setAttribute('role','group');markers.setAttribute('aria-label','Unmatched physical strikes');svg?.appendChild(markers);
  const line = document.createElementNS('http://www.w3.org/2000/svg','line'); line.id='playhead'; line.setAttribute('x1','0');line.setAttribute('x2','0');line.setAttribute('class','playhead-line'); svg?.appendChild(line);
  // The visible playhead is a composited HTML overlay above the engraved
  // score: mutating the SVG line's geometry every frame invalidated and
  // repainted the whole notation SVG. The hidden line above mirrors the
  // historical #playhead attributes/classes for tests and diagnostics, but
  // only while an opt-in diagnostic channel is enabled (see updateScore:
  // perfCounters, or the playhead-debug reference-overlay comparison);
  // normal playback leaves it untouched.
  const overlay=document.createElement('div'); overlay.className='playhead-overlay'; overlay.setAttribute('aria-hidden','true'); element.appendChild(overlay);
  const noteByExpectedId=new Map(),noteByBeatInstrument=new Map(),notesByRow=Array.from({length:lineCount},()=>[]);
  for(const meta of notesMeta){
    if(meta.hit?.id)noteByExpectedId.set(meta.hit.id,meta);
    noteByBeatInstrument.set(`${Number(meta.beat).toFixed(6)}|${instrumentForHit(meta.hit)}`,meta);
    notesByRow[meta.row]?.push(meta);
  }
  scoreData={notes:notesMeta,notesByRow,noteByExpectedId,noteByBeatInstrument,headYCache:new WeakMap(),appliedExpectedJudgements:new Map(),appliedUnmatchedMarkers:new Map(),markerLayer:markers,staves,paintedGroups:new Set(),svg,playhead:line,playheadOverlay:overlay,totalBeats:barCount*metersPerBar,meter:metersPerBar,container:element,bars:barLayouts,viewportWidth:width,viewportHeight,rowHeight:scoreRowHeight,maxScroll:Math.max(0,height-viewportHeight),cameraY:element.scrollTop,preserveCameraBar:null,preserveViewportOnRewind:false,lastPlayheadRow:-1,lastPlayheadVisible:false,exercise,lastBeat:-Infinity,lastJudgements:[]};
  playheadDebug.attachContainer(element);
  if(scoreScrollContainer!==element){
    scoreScrollContainer?.removeEventListener('scroll',onScoreScroll);
    element.addEventListener('scroll',onScoreScroll,{passive:true});
    scoreScrollContainer=element;
  }
  applySelectedBarRange();
  applyAdaptiveFocusBar();
  applyJudgements(previousJudgements);updateScore(previousBeat,null);
  if(focusBar!==null)svg?.querySelector(`.score-bar-highlight[data-score-bar="${focusBar}"]`)?.focus({preventScroll:true});
  if(typeof ResizeObserver!=='undefined'){
    scoreResizeObserver??=new ResizeObserver(entries=>{
      const rect=entries[0]?.contentRect,observedWidth=rect?.width??scoreData.container?.clientWidth??0,observedHeight=rect?.height??scoreData.container?.clientHeight??0;
      if(scoreData.exercise&&(Math.abs(observedWidth-scoreData.viewportWidth)>1||Math.abs(observedHeight-scoreData.viewportHeight)>2))renderScore(scoreData.exercise);
    });
    scoreResizeObserver.observe(element);
  }
  if(layoutPass===0)performanceProfile.record('notation_render_ms',performance.now()-profileStart);
}
function positionAtBeat(beat) {
  const bars=scoreData.bars;if(!bars.length)return {x:0,y:0,row:0,bar:0};
  const value=Math.max(0,Math.min(scoreData.totalBeats,beat));
  const index=Math.min(bars.length-1,Math.floor(value/scoreData.meter));
  const bar=bars[index];
  // The playhead shares the notation's coordinate map exactly: each bar's
  // rhythmic area maps its beat span linearly, inset by the same gridPad
  // subdivision the engraved noteheads are placed with, so the playhead passes
  // through every notehead at its onset and reaches the closing barline at the
  // bar's final beat without ever leaving the system.
  const rel=Math.max(0,Math.min(bar.endBeat-bar.startBeat,value-bar.startBeat));
  const pad=bar.gridPad??0;
  return {x:bar.xStart+(pad+rel)*(bar.pixelsPerBeat??(bar.beatWidth??0)/Math.max(.001,bar.endBeat-bar.startBeat)),y:bar.y,y1:bar.y1,y2:bar.y2,row:bar.row,bar:index};
}
// Temporary opt-in comparison clock for diagnosing notation playhead motion.
// It deliberately does not feed playback, scoring, feedback, or scrolling.
const playheadDebug={
  get enabled(){return diagnostics.referenceOverlay},container:null,overlay:null,raf:0,run:null,runId:0,startedAt:performance.now(),frames:[],lastFrame:null,lastRendered:null,lastPaintRow:null,lastDatasetRow:null,lastDatasetWrite:0,lastProjection:null,
  // Production transport-frame projection inputs for one animation frame:
  // the rAF timestamp the playhead was projected from, callback-time now,
  // the output-clock correlation source and residual, and the x the former
  // callback-time sampling would have presented. Written only while the
  // diagnostic is enabled; read by the next render in the same frame batch.
  observe(projection){this.lastProjection=projection;},
  attachContainer(container){
    // Attach unconditionally: the overlay is invisible unless a run is
    // active, and the diagnostic can be enabled at any time from Settings.
    if(!container)return;
    this.container=container;
    if(!container.style.position)container.style.position='relative';
    if(!this.overlay||!this.overlay.isConnected){
      this.overlay=document.createElement('div');
      this.overlay.className='playhead-reference-overlay';
      this.overlay.setAttribute('aria-hidden','true');
    }
    if(this.overlay.parentNode!==container)container.appendChild(this.overlay);
    if(this.lastRendered)this.paint(this.lastRendered);
  },
  start({options,offset,tempoMap,sourceBpm,tempoScale,runPerformance}){
    this.pause();
    const countBeats=Math.max(0,Number(options.countInBeats)||0);
    // Always remember the run so Settings can enable the reference overlay
    // mid-practice; only sample frames while the diagnostic is on.
    this.run={options,visibleOffset:offset,initialBeat:offset-countBeats,baseBeat:offset,basePerformance:runPerformance,tempoMap,sourceBpm,tempoScale};
    this.runId++;this.lastFrame=null;this.lastProjection=null;
    // Fresh measurement windows per run so HUD readings describe this run.
    playheadHud.reset();
    this.lastPaintRow=null;this.lastDatasetRow=null;this.lastDatasetWrite=0;
    if(!this.enabled)return;
    this.raf=requestAnimationFrame(now=>this.frame(now));
  },
  pause(){
    cancelAnimationFrame(this.raf);this.raf=0;this.run=null;this.lastFrame=null;this.lastProjection=null;
  },
  hide(){
    this.lastRendered=null;
    this.overlay?.classList.remove('visible');
  },
  setTempo(bpm){
    if(!this.run)return;
    const now=performance.now(),beat=this.beatAt(now);
    this.run.baseBeat=beat;this.run.basePerformance=now;this.run.tempoScale=bpm/this.run.sourceBpm;
  },
  // The scoring origin was reconciled with the output correlation: the
  // reference's wall-clock integration must follow the same origin or it
  // would manufacture a position error out of the correction (issue 347).
  reconcileOrigin(deltaMs){
    if(!this.run||!Number.isFinite(deltaMs))return;
    this.run.basePerformance+=deltaMs;
  },
  beatAt(now){
    const run=this.run;if(!run)return Number.NaN;
    let remaining=now-run.basePerformance,beat=run.baseBeat;
    let bpm=tempoAtBeat(beat,run.tempoMap,run.sourceBpm)*run.tempoScale;
    if(remaining<=0)return Math.max(run.initialBeat,beat+remaining*bpm/60000);
    for(const change of run.tempoMap){
      if(change.beat<=beat)continue;
      const duration=(change.beat-beat)*60000/bpm;
      if(remaining<=duration)return beat+remaining*bpm/60000;
      remaining-=duration;beat=change.beat;bpm=change.bpm*run.tempoScale;
    }
    return beat+remaining*bpm/60000;
  },
  displayBeat(beat){
    const run=this.run,options=run.options,musicalBeat=Math.min(beat,options.totalBeats-.000001);
    const rangeStart=Number(options.displayRangeStart)||0,rangeBeats=Math.max(.001,Number(options.displayRangeBeats)||options.exerciseBeats);
    const rangePosition=((musicalBeat-rangeStart)%rangeBeats+rangeBeats)%rangeBeats;
    const bars=options.displayBars,barIndex=Math.floor(rangePosition/options.meter);
    return musicalBeat<run.visibleOffset?-1:Array.isArray(bars)&&bars.length?Number(bars[Math.min(barIndex,bars.length-1)])*options.meter+rangePosition-barIndex*options.meter:rangeStart+rangePosition;
  },
  paint(rendered){
    const overlay=this.overlay;if(!overlay)return;
    const {beat,position,visible,now}=rendered;
    // Same compositor discipline as the production playhead: geometry only at
    // row boundaries (WebKit freezes or re-rasters composited layers whose
    // geometry mutates every frame), transform per frame, and the diagnostic
    // data attributes at a low cadence - the reference must not disturb the
    // playback it measures. The in-memory trace keeps full frame resolution;
    // only the DOM mirror is throttled.
    if(position.row!==this.lastPaintRow){
      overlay.style.top=`${position.y1}px`;
      overlay.style.height=`${Math.max(1,position.y2-position.y1)}px`;
      this.lastPaintRow=position.row;
    }
    overlay.style.transform=`translate3d(${position.x}px,0,0)`;
    overlay.classList.toggle('visible',visible);
    if(position.row!==this.lastDatasetRow||now-this.lastDatasetWrite>500){
      this.lastDatasetRow=position.row;this.lastDatasetWrite=now;
      overlay.dataset.x=String(position.x);overlay.dataset.beat=String(beat);overlay.dataset.row=String(position.row);overlay.dataset.bar=String(position.bar);
    }
  },
  render(now){
    if(!this.run)return;
    const beat=this.displayBeat(this.beatAt(now)),position=positionAtBeat(beat);
    const rendered={beat,position,visible:beat>=0&&beat<=scoreData.totalBeats,now};
    this.lastRendered=rendered;this.paint(rendered);
    const green=scoreData.playhead,greenX=green?.classList.contains('visible')?Number(green.dataset.x):Number.NaN;
    const previous=this.lastFrame,blueX=rendered.visible?position.x:Number.NaN;
    const projection=this.lastProjection,projected=projection&&Number.isFinite(projection.projectionMs);
    const callbackX=projected?projection.callbackX:Number.NaN;
    const sample={
      run:this.runId,timestamp_ms:now,elapsed_ms:now-this.startedAt,frame_interval_ms:previous?now-previous.timestamp_ms:Number.NaN,
      green_x:greenX,blue_x:blueX,green_increment:previous&&Number.isFinite(greenX)&&Number.isFinite(previous.green_x)?greenX-previous.green_x:Number.NaN,
      blue_increment:previous&&Number.isFinite(blueX)&&Number.isFinite(previous.blue_x)?blueX-previous.blue_x:Number.NaN,
      position_error:Number.isFinite(greenX)&&Number.isFinite(blueX)?greenX-blueX:Number.NaN,
      green_row:green?.classList.contains('visible')?Number(green.dataset.row):Number.NaN,blue_row:rendered.visible?position.row:Number.NaN,
      green_projection_ms:projected?projection.projectionMs:Number.NaN,
      green_callback_delay_ms:projected?projection.now-projection.projectionMs:Number.NaN,
      green_output_source:projected?(projection.source==='correlated'?1:0):Number.NaN,
      green_output_residual_ms:projected?projection.residualMs:Number.NaN,
      callback_sample_x:callbackX,
      callback_sample_error:Number.isFinite(greenX)&&Number.isFinite(callbackX)?greenX-callbackX:Number.NaN,
      // Beat-coordinate columns for the presentation-consistency analysis
      // (issue 382): the production playhead's rendered beat, this reference
      // projection's beat and the independent authoritative transport, all in
      // the same display coordinate. Diagnostic only.
      green_beat:green?.classList.contains('visible')?Number(green.dataset.beat):Number.NaN,
      blue_beat:rendered.visible?beat:Number.NaN,
      transport_beat:audio.activeRun?this.displayBeat(audibleBeat(audio.activeRun)):Number.NaN
    };
    // Bounded trace: an unbounded per-frame array grows for the whole session
    // and its GC pauses perturb the very pacing being measured.
    this.frames.push(sample);this.lastFrame=sample;
    if(this.frames.length>4096)this.frames.splice(0,1024);
  },
  frame(now){
    if(!this.run)return;
    this.render(now);
    this.raf=requestAnimationFrame(next=>this.frame(next));
  },
  reset(){this.frames.length=0;this.startedAt=performance.now();this.lastFrame=null;},
  snapshot(){
    const run=this.run,options=run?.options;
    const loopBeats=options?Math.max(.001,Number(options.displayRangeBeats)||options.exerciseBeats):null;
    return {enabled:this.enabled,running:Boolean(run),loopBeats,frames:this.frames.map(frame=>({...frame}))};
  },
  csv(){
    const columns=['run','timestamp_ms','elapsed_ms','frame_interval_ms','green_x','blue_x','green_increment','blue_increment','position_error','green_row','blue_row','green_projection_ms','green_callback_delay_ms','green_output_source','green_output_residual_ms','callback_sample_x','callback_sample_error','green_beat','blue_beat','transport_beat'];
    const value=item=>Number.isFinite(item)?String(item):'';
    return `${columns.join(',')}\n${this.frames.map(frame=>columns.map(column=>value(frame[column])).join(',')).join('\n')}\n`;
  },
  export(){
    if(!this.enabled)return false;
    downloadText(this.csv(),'rudiment-playhead-debug.csv','text/csv');return true;
  }
};
if(diagnostics.referenceOverlay)console.info('[Rudiment playhead debug] Blue reference enabled. Export with rudiment.exportPlayheadDebugCsv().');
// Runtime application for the Settings drawer's diagnostic switches. Every
// switch is reversible and nothing is persisted; `resetDiagnostics` restores
// the URL-seeded defaults, which for a plain app load means normal operation.
function setDiagnostic(name,value){
  if(!Object.hasOwn(diagnosticsDefault,name))return false;
  diagnostics[name]=Boolean(value);
  if(name==='referenceOverlay'){
    if(diagnostics.referenceOverlay)document.documentElement.dataset.playheadDebug='1';
    else delete document.documentElement.dataset.playheadDebug;
    if(diagnostics.referenceOverlay){
      // Enabled mid-run: resume the reference sampling loop. The reference's
      // green side reads the hidden playhead line's mirror, which is not
      // written while its channels are disabled; force the geometry to
      // re-mirror on the next updateScore so the trace starts consistent.
      if(scoreData.playhead)scoreData.lastPlayheadRow=-1;
      if(playheadDebug.run&&!playheadDebug.raf){
        playheadDebug.lastFrame=null;
        playheadDebug.raf=requestAnimationFrame(now=>playheadDebug.frame(now));
      }
    }else{
      cancelAnimationFrame(playheadDebug.raf);playheadDebug.raf=0;
      playheadDebug.hide();
    }
  }
  // The two metronome switches are independent enables. Switching the
  // master off clears only its own labels/current-dot state; the pulse
  // sub-toggle cancels its own compositor animations.
  if(name==='metronomeVisual'&&!diagnostics.metronomeVisual)visualMetronome.clearLabels();
  if(name==='metronomePulses'&&!diagnostics.metronomePulses){
    const root=document.getElementById('visual-metronome');
    root?.querySelectorAll('.visual-metronome-beats i').forEach(dot=>{
      dot.pulseAnimation?.cancel();dot.pulseAnimation=null;
      const glow=dot.firstElementChild;
      glow?.glowAnimation?.cancel();if(glow)glow.glowAnimation=null;
    });
    if(root){delete root.dataset.pulse;delete root.dataset.scheduledAt;}
    visualMetronome.pending.length=0;
  }
  if(name==='perfCounters'){
    performanceProfile.enabled=diagnostics.perfCounters;
    if(!performanceProfile.enabled){
      visualMetronome.pending.length=0;
      visualMetronome.lastDiagnosticStep=null;
      const root=visualMetronome.metronomeRoot();
      if(root){delete root.dataset.beat;delete root.dataset.step;delete root.dataset.pulse;delete root.dataset.scheduledAt;}
    }
    // The hidden playhead line is not written while its mirror is disabled;
    // force its geometry to re-mirror on the next updateScore when the
    // channel is re-enabled mid-session.
    if(performanceProfile.enabled&&scoreData.playhead)scoreData.lastPlayheadRow=-1;
  }
  // The HUD shows whenever any measurement mode is active, so production
  // pacing can be measured with the reference overlay's visual overhead off.
  if(name==='referenceOverlay'||name==='perfCounters')playheadHud.syncVisibility();
  // Disposing the highway renderer stops its transport-frame updates, resize
  // observation and drawing; re-enabling restores the persisted display
  // preference. setHighwayMode is idempotent, so this is safe to run alongside
  // the UI's own mode effect.
  if(name==='highwayDisabled')setHighwayMode(!diagnostics.highwayDisabled&&savedHighwayMode());
  return true;
}
function resetDiagnostics(){for(const name of Object.keys(diagnosticsDefault))setDiagnostic(name,diagnosticsDefault[name]);}
function onScoreScroll(event){
  if(scoreData.container===event.currentTarget)scoreData.cameraY=scoreData.container.scrollTop;
}
function cameraAtBeat(beat,position) {
  if(beat<0||position.row<=0)return 0;
  // barsPerLine is always 1, so the row index is the bar index.
  const firstBarInRow=scoreData.bars[position.row]??scoreData.bars[position.bar]??scoreData.bars[0];
  const transitionBeats=Math.max(.25,Math.min(1,scoreData.meter*.25));
  const linear=Math.max(0,Math.min(1,(beat-firstBarInRow.startBeat)/transitionBeats));
  // A musical-time smoothstep makes the page movement deterministic at every
  // refresh rate and settles the new system during its first beat.
  const eased=linear*linear*(3-2*linear);
  const from=Math.min((position.row-1)*scoreData.rowHeight,scoreData.maxScroll);
  const to=Math.min(position.row*scoreData.rowHeight,scoreData.maxScroll);
  return from+(to-from)*eased;
}
function scrollScoreToBeat(beat) {
  const {container,bars,rowHeight,maxScroll}=scoreData;
  if(!container||!bars.length)return;
  const position=positionAtBeat(beat);
  const target=Math.min(position.row*rowHeight,maxScroll);
  container.scrollTop=target;
  container.scrollLeft=0;
  scoreData.cameraY=target;
  // The run's first score update occurs at the exact bar boundary. Preserve
  // this deliberate starting viewport through that bar instead of letting the
  // normal inter-system camera transition move it back one row.
  scoreData.preserveCameraBar=position.bar;
  scoreData.preserveViewportOnRewind=false;
}
function expectedJudgementKey(result){return result.expected_id?`id:${result.expected_id}`:`beat:${Number(result.expected_beat).toFixed(6)}|${result.instrument??''}`;}
// Feedback diagnostics for one projection. Counting only happens when
// performance counters are enabled, so production painting stays allocation
// free.
let feedbackWrites=0,feedbackGeometryFallbacks=0,feedbackReused=0;
function countFeedbackWrite(){if(performanceProfile.enabled)feedbackWrites++;}
function setFeedbackAttribute(element,name,value){
  if(element.getAttribute(name)===value)return;
  element.setAttribute(name,value);countFeedbackWrite();
}
function setFeedbackDataset(element,name,value){
  if(element.dataset[name]===value)return;
  element.dataset[name]=value;countFeedbackWrite();
}
function removeFeedbackDataset(element,name){
  if(element.dataset[name]===undefined)return;
  delete element.dataset[name];countFeedbackWrite();
}
// Derive only what the notation feedback actually renders. A provisional
// judgement can gain confirmation, event identity and a final score without
// changing the halo, its colour or the text alternative; comparing those
// visible fields avoids replacing nodes for a visually identical update.
function visibleJudgement(result){
  const judgement=result.judgement==='on_time'?(result.excellent?'perfect':'good'):(result.excellent?'perfect':result.judgement);
  const hasOffset=judgement!=='missed'&&Number.isFinite(result.error_ms);
  return {
    judgement,
    halo:['perfect','good','early','late'].includes(judgement),
    label:`${judgement.replace('_',' ')}${hasOffset?` ${Number(result.error_ms)>=0?'+':''}${Number(result.error_ms).toFixed(0)} milliseconds`:''}`
  };
}
// Compare the fields that affect notation feedback without serialising the
// whole projection. Long sessions accumulate confirmed judgements, so avoiding
// JSON.stringify here keeps each new hit O(fields) instead of O(JSON bytes).
function sameVisibleJudgement(left,right){
  if(left===right)return true;
  if(!left||!right)return false;
  const leftVisible=visibleJudgement(left),rightVisible=visibleJudgement(right);
  return leftVisible.judgement===rightVisible.judgement&&leftVisible.label===rightVisible.label;
}
function noteForJudgement(result){
  return (result.expected_id&&scoreData.noteByExpectedId?.get(result.expected_id))
    ??scoreData.noteByBeatInstrument?.get(`${Number(result.expected_beat).toFixed(6)}|${result.instrument??'snare'}`)
    ??scoreData.notes.find(note=>Math.abs(note.beat-result.expected_beat)<.001&&(!result.instrument||instrumentForHit(note.hit)===result.instrument));
}
function clearExpectedJudgement(result,touchedGroups){
  const meta=noteForJudgement(result),group=meta?.group??meta?.note.getSVGElement?.();if(!group)return;
  const noteheads=meta?.noteheads??group.querySelectorAll('.vf-notehead'),notehead=meta?.notehead??noteheads[meta?.headIndex??0]??noteheads[0];
  if(noteheads.length<=1)removeFeedbackDataset(group,'judgement');
  if(notehead){
    removeFeedbackDataset(notehead,'judgement');
    if(notehead.hasAttribute('role')){notehead.removeAttribute('role');countFeedbackWrite();}
    if(notehead.hasAttribute('aria-label')){notehead.removeAttribute('aria-label');countFeedbackWrite();}
    const halo=notehead.querySelector('.judgement-halo');
    if(halo){halo.remove();countFeedbackWrite();}
  }
  touchedGroups.add(group);
}
function paintExpectedJudgement(result,touchedGroups){
  const meta=noteForJudgement(result),group=meta?.group??meta?.note.getSVGElement?.();if(!group)return;
  const visible=visibleJudgement(result);
  const noteheads=meta?.noteheads??group.querySelectorAll('.vf-notehead'),notehead=meta?.notehead??noteheads[meta?.headIndex??0]??noteheads[0];
  if(noteheads.length<=1)setFeedbackDataset(group,'judgement',visible.judgement);
  if(notehead){
    setFeedbackDataset(notehead,'judgement',visible.judgement);
    setFeedbackAttribute(notehead,'role','img');
    setFeedbackAttribute(notehead,'aria-label',visible.label);
  }
  // A correction rewrites the existing halo's presentation through the
  // notehead dataset. Reuse the circle itself; only add or remove it when the
  // new judgement does or does not call for one.
  const halo=notehead?.querySelector(':scope > .judgement-halo');
  if(visible.halo&&notehead){
    if(!halo){
      const bounds=meta?.headBounds;
      const head=meta?.headText??notehead.querySelector(':scope > text');
      if(bounds||head){
        let cx,cy,r;
        if(bounds){cx=bounds.cx;cy=bounds.cy;r=bounds.r;}
        else{
          if(performanceProfile.enabled)feedbackGeometryFallbacks++;
          const box=head.getBBox();cx=box.x+box.width/2;cy=box.y+box.height/2;r=Math.max(6,box.width*.84);
        }
        const circle=document.createElementNS('http://www.w3.org/2000/svg','circle');
        circle.setAttribute('class','judgement-halo');circle.setAttribute('cx',String(cx));circle.setAttribute('cy',String(cy));circle.setAttribute('r',String(r));
        notehead.insertBefore(circle,head);
        countFeedbackWrite();
      }
    }
  }else if(halo){halo.remove();countFeedbackWrite();}
  scoreData.paintedGroups?.add(group);
  touchedGroups.add(group);
}
function nearestNoteInRow(row,beat){
  const notes=scoreData.notesByRow?.[row]??[];if(!notes.length)return null;
  let low=0,high=notes.length;
  while(low<high){const middle=(low+high)>>1;if(notes[middle].beat<beat)low=middle+1;else high=middle;}
  const after=notes[Math.min(low,notes.length-1)],before=notes[Math.max(0,low-1)];
  return Math.abs(before.beat-beat)<=Math.abs(after.beat-beat)?before:after;
}
function noteHeadY(meta,fallback){
  if(Number.isFinite(meta?.headCenterY))return meta.headCenterY;
  const head=meta?.headText??meta?.note.getSVGElement?.()?.querySelectorAll('.vf-notehead > text')[meta?.headIndex??0];
  if(!head)return fallback;
  const cached=scoreData.headYCache?.get(head);if(Number.isFinite(cached))return cached;
  if(performanceProfile.enabled)feedbackGeometryFallbacks++;
  const bounds=head.getBBox(),matrix=head.getCTM(),value=matrix?matrix.b*(bounds.x+bounds.width/2)+matrix.d*(bounds.y+bounds.height/2)+matrix.f:fallback;
  scoreData.headYCache?.set(head,value);return value;
}
function unmatchedMarkerKey(result){return result.event_id??`${Number(result.actual_beat).toFixed(6)}|${result.judgement??''}|${result.instrument??''}`;}
// An unmatched strike must appear at the position of the instrument actually
// struck, not the nearest expected note: on a snare-only score a hi-hat error
// has to sit at the hi-hat height even though no hi-hat note exists anywhere
// in the written exercise. VexFlow engraves noteheads with
// stave.getYForNote(VexFlow.keyProperties(key, clef).line), so computing the
// marker the same way keeps marker and notation geometry in one coordinate
// map, on the strike's own system row. A strike judged before any instrument
// classification (no instrument field) keeps the historical nearest-note
// anchoring.
function instrumentStaffY(instrument,row){
  const stave=scoreData.staves?.[row];
  if(!stave)return null;
  const key=instrumentStaffKeys[instrument];
  if(!key)return null;
  const props=VexFlow.keyProperties(key,'percussion');
  return stave.getYForNote(props.line);
}
// Compare the fields an unmatched marker renders. A strike keeps its event
// identity across provisional-to-confirmed updates, so a correction rewrites
// one circle's attributes instead of recreating the layer.
function sameUnmatchedMarker(left,right){
  if(left===right)return true;
  if(!left||!right)return false;
  return left.actual_beat===right.actual_beat
    &&left.judgement===right.judgement
    &&left.instrument===right.instrument
    &&left.event_id===right.event_id;
}
function layoutUnmatchedMarker(circle,result){
  const position=positionAtBeat(result.actual_beat),staveY=instrumentStaffY(result.instrument,position.row);
  const y=staveY??noteHeadY(nearestNoteInRow(position.row,result.actual_beat),(position.y1+position.y2)/2);
  circle.setAttribute('cx',String(position.x));circle.setAttribute('cy',String(y));circle.dataset.beat=String(result.actual_beat);circle.dataset.systemRow=String(position.row);circle.dataset.judgement=result.judgement;circle.dataset.instrument=result.instrument??'';circle.setAttribute('aria-label',`Unmatched ${instrumentMarkerLabel(result.instrument)} strike at beat ${Number(result.actual_beat).toFixed(2)}`);
}
function createUnmatchedMarker(result){
  const circle=document.createElementNS('http://www.w3.org/2000/svg','circle');circle.setAttribute('class','unmatched-hit-marker');circle.setAttribute('r','4');
  layoutUnmatchedMarker(circle,result);return circle;
}
// Keyed unmatched-marker presentation: insert, rewrite in place or remove
// only the markers the latest projection added, corrected or evicted, in
// projection order. Two strikes within the same millisecond share an event
// id, so keys carry the occurrence index among identical ids the keyed merge
// keeps in the projection.
function applyUnmatchedMarkers(judgements){
  const markers=scoreData.markerLayer??scoreData.svg?.querySelector('#unmatched-markers');
  const applied=scoreData.appliedUnmatchedMarkers??new Map();
  scoreData.appliedUnmatchedMarkers=applied;
  if(!markers){applied.clear();return;}
  const next=new Map(),order=[],seen=new Map();
  for(const result of judgements){
    if(Number.isFinite(result.expected_beat)||!Number.isFinite(result.actual_beat))continue;
    if(result.judgement!=='extra'&&result.judgement!=='wrong_instrument')continue;
    const base=unmatchedMarkerKey(result),occurrence=seen.get(base)??0;seen.set(base,occurrence+1);
    const key=`${base}#${occurrence}`;
    if(next.has(key))continue;
    next.set(key,result);order.push(key);
  }
  for(const [key,entry] of applied)if(!next.has(key)){entry.circle.remove();applied.delete(key);}
  for(const key of order){
    const result=next.get(key),entry=applied.get(key);
    if(entry){
      if(!sameUnmatchedMarker(entry.result,result)){layoutUnmatchedMarker(entry.circle,result);entry.result=result;}
    }else{
      applied.set(key,{result,circle:createUnmatchedMarker(result)});
    }
  }
  let index=0;
  for(const key of order){
    const circle=applied.get(key).circle,child=markers.children[index];
    if(child!==circle)markers.insertBefore(circle,child??null);
    index++;
  }
  // The keyed map must mirror the layer it was built from. If the DOM ever
  // holds content the diff cannot account for, restore visual equivalence
  // with one batched reorder of the reused circles instead of leaving a
  // stale or duplicated marker behind.
  if(markers.children.length!==order.length){
    markers.replaceChildren(...order.map(key=>applied.get(key).circle));
  }
}
function applyJudgements(judgements) {
  if(!diagnostics.visualFeedback)return;
  if(judgements===scoreData.lastJudgements)return;
  const profileStart=performanceProfile.enabled?performance.now():0;
  feedbackWrites=0;feedbackGeometryFallbacks=0;feedbackReused=0;
  scoreData.lastJudgements=judgements;
  const previous=scoreData.appliedExpectedJudgements??new Map(),next=new Map(),touchedGroups=new Set();
  for(const result of judgements)if(Number.isFinite(result.expected_beat))next.set(expectedJudgementKey(result),result);
  for(const [key,result] of previous){
    const current=next.get(key);
    if(!current){clearExpectedJudgement(result,touchedGroups);continue;}
    // Confirmation and final scores can change without changing the visible
    // halo or text alternative. Skip those projections entirely; a real
    // correction repaints in place so its halo node is reused.
    if(sameVisibleJudgement(current,result)){if(performanceProfile.enabled)feedbackReused++;continue;}
    paintExpectedJudgement(current,touchedGroups);
  }
  for(const [key,result] of next)if(!previous.has(key))paintExpectedJudgement(result,touchedGroups);
  scoreData.appliedExpectedJudgements=next;
  applyUnmatchedMarkers(judgements);
  performanceProfile.record('feedback_paint_work_ms',performance.now()-profileStart);
  performanceProfile.record('feedback_visible_mutations',feedbackWrites);
  performanceProfile.record('feedback_geometry_fallbacks',feedbackGeometryFallbacks);
  performanceProfile.record('feedback_reused_judgements',feedbackReused);
}
function updateScore(beat, judgements, loopAware=false) {
  const profileStart=performanceProfile.enabled?performance.now():0;
  const hasJudgements=Array.isArray(judgements);
  const {notes,svg,container}=scoreData; if(!svg||!notes.length)return;
  // Keep playhead/scroll work on the transport frame. Feedback painting is
  // coalesced to a frame-aligned fence and applied in a task after that
  // frame's rendering steps, so its SVG mutations and layout reads do not
  // extend the animation-frame callback batch that must be followed by
  // rendering steps (see queueScoreFeedback).
  if(hasJudgements)queueScoreFeedback(judgements);
  const previousBeat=scoreData.lastBeat;
  const position=positionAtBeat(beat),playhead=scoreData.playhead;
  const rewound=beat>=0&&previousBeat>=0&&beat<previousBeat-.001;
  // Reading layout after mutating the score forces a synchronous SVG layout
  // on every frame. Only a rewind needs to inspect the actual viewport.
  const targetAlreadyVisible=rewound&&position.y1>=container.scrollTop-1&&position.y2<=container.scrollTop+scoreData.viewportHeight+1;
  const previousBar=previousBeat>=0?Math.floor(Math.max(0,previousBeat-.000001)/scoreData.meter):-1;
  if(rewound&&(loopAware||scoreData.preserveViewportOnRewind)&&(previousBar===position.bar||targetAlreadyVisible))scoreData.preserveCameraBar=position.bar;
  if(beat>=0)scoreData.preserveViewportOnRewind=false;
  scoreData.lastBeat=beat;
  if(playhead){
    // The overlay is the visible playhead: only its transform changes per
    // frame, so the compositor moves it without repainting the score SVG.
    // The hidden SVG line is a diagnostic mirror only: the browser
    // performance-correctness suite samples data-beat per frame as the
    // notation view's timeline readout, tests observe x1/x2, data-x,
    // data-row and data-bar, and the playhead-debug comparison channel reads
    // it as the production "green" side of its wall-clock trace. It paints
    // nothing (CSS visibility), so its attributes are written only while one
    // of the opt-in diagnostic channels is enabled; normal playback performs
    // no hidden SVG mutations at all.
    const mirror=performanceProfile.enabled||diagnostics.referenceOverlay;
    if(mirror){
      playhead.setAttribute('x1',String(position.x));
      playhead.setAttribute('x2',String(position.x));
      playhead.dataset.x=String(position.x);
      playhead.dataset.beat=String(beat);
    }
    const overlay=scoreData.playheadOverlay;
    if(position.row!==scoreData.lastPlayheadRow){
      // WebKit freezes composited layers whose geometry mutates every frame;
      // write overlay geometry only at row boundaries and transform per frame.
      if(mirror){playhead.setAttribute('y1',String(position.y1));playhead.setAttribute('y2',String(position.y2));playhead.dataset.row=String(position.row);}
      if(overlay){overlay.style.top=`${position.y1}px`;overlay.style.height=`${Math.max(1,position.y2-position.y1)}px`;}
      scoreData.lastPlayheadRow=position.row;
    }
    if(mirror&&playhead.dataset.bar!==String(position.bar))playhead.dataset.bar=String(position.bar);
    if(overlay)overlay.style.transform=`translate3d(${position.x}px,0,0)`;
    const visible=beat>=0&&beat<=scoreData.totalBeats;
    if(visible!==scoreData.lastPlayheadVisible){
      if(mirror)playhead.classList.toggle('visible',visible);
      overlay?.classList.toggle('visible',visible);
      scoreData.lastPlayheadVisible=visible;
    }else if(mirror&&playhead.classList.contains('visible')!==visible){
      // The channel was re-enabled mid-session: heal the mirror's class
      // without disturbing the overlay's own toggle bookkeeping.
      playhead.classList.toggle('visible',visible);
    }
  }
  if(beat>=0){
    const preservedBar=scoreData.preserveCameraBar;
    const stillPreserving=preservedBar!==null&&(position.bar===preservedBar||beat<=(preservedBar+1)*scoreData.meter+.001);
    // A scroll listener tracks a deliberate seek's viewport without reading
    // layout on every ordinary playback frame. The diagnostic switch keeps
    // the camera fixed so per-frame scroll work can be isolated.
    if(diagnostics.autoScroll&&!stillPreserving){
      scoreData.preserveCameraBar=null;
      const cameraY=cameraAtBeat(beat,position);
      if(Math.abs(cameraY-scoreData.cameraY)>.05){container.scrollTop=cameraY;scoreData.cameraY=cameraY;}
    }
  }
  performanceProfile.record('score_update_ms',performance.now()-profileStart);
}
function cancelQueuedScoreFeedback(){
  if(pendingScoreFeedbackFrame)cancelAnimationFrame(pendingScoreFeedbackFrame);
  pendingScoreFeedbackFrame=0;
  if(pendingScoreFeedbackTask){clearTimeout(pendingScoreFeedbackTask);pendingScoreFeedbackTask=0;}
  pendingScoreFeedback=null;
}
function flushScoreFeedback(){
  cancelQueuedScoreFeedback();
  const pending=pendingScoreFeedback;pendingScoreFeedback=null;
  if(pending&&scoreData.svg&&scoreData.notes.length)applyJudgements(pending);
}
function applyPendingScoreFeedback(){
  pendingScoreFeedbackTask=0;
  const pending=pendingScoreFeedback;pendingScoreFeedback=null;
  if(pending&&scoreData.svg&&scoreData.notes.length)applyJudgements(pending);
}
function queueScoreFeedback(judgements){
  if(!Array.isArray(judgements))return;
  if(!diagnostics.visualFeedback)return;
  // A scoring update is a replacement projection, not an append-only event:
  // a later hit may correct an earlier provisional match. Retain only the
  // newest projection when several MIDI messages arrive in one browser turn.
  pendingScoreFeedback=judgements;
  if(pendingScoreFeedbackFrame)return;
  pendingScoreFeedbackFrame=requestAnimationFrame(()=>{
    pendingScoreFeedbackFrame=0;
    // Two-stage fence: the rAF only coalesces to the frame boundary and
    // verifies a frame is imminent; the paint itself is re-scheduled as a
    // macrotask so it runs after THIS rendering opportunity's style, layout
    // and paint steps complete. A feedback rAF callback would otherwise run
    // inside the same callback batch as the transport frame, ahead of that
    // batch's rendering steps, and its SVG mutations plus getBBox/getCTM
    // layout reads would extend the same frame's critical path - delaying
    // the very paint the playhead commit was written for. Painting from the
    // task instead lands the work in the interval after that opportunity's
    // rendering steps and before the next frame. The mutation is presented
    // on the following frame at the earliest; neither the rAF nor the
    // timeout is a presentation fence, and the compositor may lag both.
    // Newest-projection coalescing is preserved: a projection that arrives
    // between the fence and the task replaces the pending one before the
    // task drains it, so no intermediate feedback can go stale on screen.
    if(!pendingScoreFeedback)return;
    pendingScoreFeedbackTask=setTimeout(applyPendingScoreFeedback,0);
  });
}
function clearScoreFeedback(preserveViewport=false) {
  cancelQueuedScoreFeedback();
  const empty=[];
  if(diagnostics.visualFeedback){
    const painted=scoreData.paintedGroups??new Set();
    for(const group of painted){
      delete group.dataset.judgement;group.classList.remove('excellent-flash');
      for(const head of group.querySelectorAll('.vf-notehead')){delete head.dataset.judgement;head.removeAttribute('role');head.removeAttribute('aria-label');head.querySelector('.judgement-halo')?.remove();}
    }
    painted.clear();
  }
  scoreData.lastJudgements=empty;
  scoreData.appliedExpectedJudgements=new Map();
  (scoreData.markerLayer??scoreData.svg?.querySelector('#unmatched-markers'))?.replaceChildren();
  scoreData.appliedUnmatchedMarkers=new Map();
  if(preserveViewport){scoreData.cameraY=scoreData.container.scrollTop;scoreData.preserveViewportOnRewind=true;return;}
  scoreData.lastBeat=-Infinity;
  scoreData.preserveCameraBar=null;
  scoreData.preserveViewportOnRewind=false;
  scoreData.cameraY=0;scoreData.container.scrollTop=0;scoreData.container.scrollLeft=0;
  updateScore(-99,empty);
  playheadDebug.hide();
}
function clearScoreFeedbackPreserveViewport(){clearScoreFeedback(true);}

const MIDI_INPUT_ID_KEY='rudiment-midi-input',MIDI_INPUT_IDENTITY_KEY='rudiment-midi-input-identity';
// Captured before auto-connect rewrites the preference, so onboarding can tell
// whether the input available now is the one the user configured previously.
const initiallyConfiguredMidiInputId=(()=>{try{return localStorage.getItem(MIDI_INPUT_ID_KEY);}catch{return null;}})();
let selectedInput = null, midiCallback = null, midiBound = false;
const portInfo = input => ({id:input.id,name:input.name||'Unnamed MIDI input',manufacturer:input.manufacturer||'Unknown manufacturer',state:input.state,connection:input.connection});
const connectedMidiInputs = () => WebMidi.inputs.filter(input=>input.state==='connected'&&input.connection==='open');
function rememberMidiInput(input){
  if(!input)return;
  localStorage.setItem(MIDI_INPUT_ID_KEY,input.id);
  localStorage.setItem(MIDI_INPUT_IDENTITY_KEY,JSON.stringify({name:input.name||'',manufacturer:input.manufacturer||''}));
}
function rememberedMidiIdentity(){
  try{return JSON.parse(localStorage.getItem(MIDI_INPUT_IDENTITY_KEY)||'null');}
  catch{return null;}
}
function sendMidiState(extra={}) { midiCallback?.({kind:'state',ports:WebMidi.enabled?WebMidi.inputs.map(portInfo):[],selectedId:selectedInput?.id||null,wrapperVersion:typeof WebMidi.version==='string'?WebMidi.version:null,...extra}); }
function bindMidiInputs() {
  if(!WebMidi.enabled)return;
  for(const input of WebMidi.inputs){input.removeListener('midimessage');input.addListener('midimessage',event=>{
    // Receipt time is taken before any wrapper or envelope work so the app can
    // compare the wrapper's own event.timestamp against the performance clock
    // it arrived on. This is diagnostics only: scoring still consumes
    // event.timestamp unchanged.
    const receiptMs=performance.now();
    const profileStart=performanceProfile.enabled?performance.now():0;
    // Never merge multiple kits implicitly. With no selected port, input is
    // deliberately silent until the user chooses one.
    if(!selectedInput||selectedInput.id!==input.id)return;
    const raw=Array.from(event.rawData||[]),status=raw[0]||0,data1=raw[1]||0,data2=raw[2]||0,command=status&0xf0,channel=(status&0x0f)+1;
    const type=command===0x90?(data2===0?'note_off':'note_on'):command===0x80?'note_off':command===0xb0?'cc':'other';
    midiCallback?.({kind:'message',type,note:data1,velocity:data2,channel,timestamp:event.timestamp,receiptMs,rawBytes:raw,inputId:input.id,inputName:input.name||'MIDI input'});
    performanceProfile.record('midi_callback_ms',performance.now()-profileStart);
  });}
}
function choosePreferredInput(){
  const inputs=connectedMidiInputs();
  const savedId=localStorage.getItem(MIDI_INPUT_ID_KEY),savedIdentity=rememberedMidiIdentity();
  const identityMatches=savedIdentity?inputs.filter(input=>(input.name||'')===savedIdentity.name&&(input.manufacturer||'')===savedIdentity.manufacturer):[];
  selectedInput=inputs.find(input=>input.id===savedId)
    ||(identityMatches.length===1?identityMatches[0]:null)
    ||(selectedInput&&inputs.find(input=>input.id===selectedInput.id))
    ||(inputs.length===1?inputs[0]:null)
    ||null;
  rememberMidiInput(selectedInput);
}
function bindMidiLifecycle(){if(midiBound)return;WebMidi.addListener('connected',event=>{if(event.port?.type!=='input')return;bindMidiInputs();choosePreferredInput();sendMidiState({permission:'granted',reconnected:true});});WebMidi.addListener('disconnected',event=>{if(event.port?.type!=='input')return;const selectedDisconnected=event.port.id===selectedInput?.id;if(selectedDisconnected)selectedInput=null;bindMidiInputs();choosePreferredInput();sendMidiState({disconnectedId:selectedDisconnected?event.port.id:null,permission:'granted'});});midiBound=true;}
async function connectMidi(callback) {
  midiCallback=callback;
  try {
    if(!WebMidi.enabled)await WebMidi.enable({sysex:false});
    bindMidiLifecycle();bindMidiInputs();choosePreferredInput();sendMidiState({permission:'granted'});
  } catch(error) { sendMidiState({error:error?.message||'MIDI permission was denied.',permission:'denied'}); }
}
async function autoConnectMidi(callback){midiCallback=callback;if(!navigator.requestMIDIAccess){sendMidiState({permission:'unsupported'});return;}await connectMidi(callback);}
function selectMidi(id){selectedInput=connectedMidiInputs().find(input=>input.id===id)||null;rememberMidiInput(selectedInput);sendMidiState({permission:'granted'});}

async function readFile(file,callback,maxFileBytes){if(!file)return;const generation=++midiLoadGeneration;if(file.size>maxFileBytes){callback(new Uint8Array(),file.name,`Files larger than ${maxFileBytes/1024/1024} MB are not supported.`,undefined,'');return;}try{const bytes=await file.arrayBuffer();if(generation===midiLoadGeneration)callback(new Uint8Array(bytes),file.name,'',undefined,'');}catch(error){if(generation===midiLoadGeneration)callback(new Uint8Array(),file.name,error?.message||'Could not read file.',undefined,'');}}
function chooseMidi(callback,maxFileBytes){midiFileCallback=callback;const input=document.createElement('input');input.type='file';input.accept='.mid,.midi,audio/midi';input.onchange=()=>readFile(input.files?.[0],callback,maxFileBytes);input.click();}
async function loadBundled(url,callback,saveToLibrary=false,displayName='',builtinId=''){const generation=++midiLoadGeneration;try{const response=await fetch(url);if(!response.ok)throw new Error(`HTTP ${response.status}`);const bytes=await response.arrayBuffer();if(generation===midiLoadGeneration)callback(new Uint8Array(bytes),displayName||url.split('/').pop(),'',saveToLibrary,builtinId||'');}catch(error){if(generation===midiLoadGeneration)callback(new Uint8Array(),displayName||url,error?.message||'Could not load bundled exercise.');}}
async function loadBundledFromLibrary(url,displayName='',builtinId=''){if(!midiFileCallback)return;return loadBundled(url,midiFileCallback,false,displayName,builtinId);}
async function fetchBundledMidi(url){const response=await fetch(url);if(!response.ok)throw new Error(`HTTP ${response.status}`);return new Uint8Array(await response.arrayBuffer());}
let dropController;
let midiFileCallback;
function bindDrop(callback,maxFileBytes){
  midiFileCallback=callback;
  dropController?.abort();
  dropController = new AbortController();
  const element=document.getElementById('score-card');if(!element)return;
  const options={signal:dropController.signal};
  const over=event=>{event.preventDefault();element.classList.add('dragging');};
  element.addEventListener('dragover',over,options);
  element.addEventListener('dragleave',()=>element.classList.remove('dragging'),options);
  element.addEventListener('drop',event=>{event.preventDefault();element.classList.remove('dragging');readFile(event.dataTransfer?.files?.[0],callback,maxFileBytes);},options);
}
function trapDialogTab(event,selector){
  if(event.key!=='Tab')return;
  const root=document.querySelector(selector);if(!root)return;
  const focusable=[...root.querySelectorAll('button:not([disabled]),[href],input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])')].filter(element=>element.getClientRects().length>0);
  if(!focusable.length){event.preventDefault();return;}
  const first=focusable[0],last=focusable.at(-1),active=document.activeElement;
  if(event.shiftKey&&(active===first||!root.contains(active))){event.preventDefault();last.focus();}
  else if(!event.shiftKey&&(active===last||!root.contains(active))){event.preventDefault();first.focus();}
}
function downloadText(value,name,type){const anchor=document.createElement('a');anchor.href=URL.createObjectURL(new Blob([value],{type}));anchor.download=name;anchor.click();setTimeout(()=>URL.revokeObjectURL(anchor.href),500);}
function downloadJson(value,name){downloadText(value,name,'application/json');}

// ---- Profile operations (issue 391) ----------------------------------------
// One consistent runtime snapshot for every mutation result. The persisted
// registry stores only `version`, `multiUser` and `profiles`; `activeId` and
// `needsSelection` are runtime state the Rust UI also deserialises.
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
  try{audio.stop();}catch{/* optional */}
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
  try{audio.stop();}catch{/* optional */}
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
        const migratedStores=['sessions','sessionDetails','imports'];
        let handedOver=false;
        try{
          for(const store of migratedStores)await copyStore(db,target,store);
          const app=(await db.get('settings','app'))?.value||{};
          // The migration always starts from a single-user record, so split it
          // explicitly instead of relying on the mode-sensitive splitSettings.
          const globalSettings={},personalSettings={};
          for(const [key,value] of Object.entries(app))(GLOBAL_SETTING_KEYS.has(key)?globalSettings:personalSettings)[key]=value;
          await target.put('settings',{key:'app',value:personalSettings});
          for(const key of ['favourites','practiceTime']){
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
          for(const key of ['favourites','practiceTime'])await tx.objectStore('settings').delete(key);
          await tx.objectStore('settings').put({key:PROFILE_REGISTRY_KEY,value});
          await tx.done;
          handedOver=true;
          profiles.registry=value;profiles.multiUser=true;writeProfileMirror(value);
          profiles.activeId=id;writeSessionProfile(id);
          for(const key of migratedLocal){try{localStorage.removeItem(key);}catch{/* keep the duplicate rather than lose it */}}
          queueProfileForSync('profile.created', {id,name});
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
  queueProfileForSync('profile.created', {id,name});
  return loadProfileRegistry();
}
async function renameProfile(id,name){
  const current=await registry();
  if(!current?.multiUser)return null;
  await saveRegistry({...current,profiles:current.profiles.map(profile=>profile.id===id?{...profile,name}:profile)});
  queueProfileForSync('profile.renamed', {id,name});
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
          profileDbPromise=null;
        }
        try{
          await deleteProfileDatabase(`${PROFILE_DB_PREFIX}${id}`,()=>{finalizeDeletedProfile(id);});
        }catch(error){
          // Keep the active player usable after a blocked/failed deletion. The
          // native request stays pending and is finalised if it later succeeds.
          if(wasActive){
            profileDbPromise=profileDb(id);
            try{await profileDbPromise;}catch{profileDbPromise=null;}
          }
          throw error;
        }
        try{for(const key of PERSONAL_LOCAL_KEYS)localStorage.removeItem(`${PROFILE_DB_PREFIX}${id}:${key}`);}catch{/* Storage is optional. */}
        const remaining=latest.profiles.filter(profile=>profile.id!==id);
        await saveRegistry({...latest,profiles:remaining});
        queueProfileForSync('profile.deleted', {id,name:latest.profiles.find(profile=>profile.id===id)?.name??''});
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

// ---- Installation-wide background sync (issue 463) -------------------------
// One identity covers every local player profile. The event log lives in the
// global database so switching players never splits the sync history, while
// materialised sessions still go back to the profile database that owns them.
const SYNC_IDENTITY_RECORD='identity', SYNC_CURSOR_RECORD='cursor', SYNC_PUBLISHED_RECORD='published', SYNC_DEVICE_KEY='rudiment-sync-device';
let syncEngine=null, lastSyncStatus=null;
function syncDeviceId(){
  try{
    let id=localStorage.getItem(SYNC_DEVICE_KEY);
    if(!id){id=globalThis.crypto?.randomUUID?.()||`device-${Date.now()}-${Math.random().toString(36).slice(2,8)}`;localStorage.setItem(SYNC_DEVICE_KEY,id);}
    return id;
  }catch{return 'device';}
}
async function syncMeta(key){return (await (await dbPromise).get('syncIdentity',key))?.value??null;}
async function saveSyncMeta(key,value){const db=await dbPromise;await db.put('syncIdentity',{key,value});}
const syncStorage={
  loadIdentity:()=>syncMeta(SYNC_IDENTITY_RECORD),
  saveIdentity:identity=>saveSyncMeta(SYNC_IDENTITY_RECORD,identity),
  loadEvents:async()=>{const db=await dbPromise;return db.getAll('syncEvents');},
  saveEvents:async events=>{
    const db=await dbPromise,tx=db.transaction('syncEvents','readwrite');
    for(const event of events)await tx.store.put(event);
    await tx.done;
  },
  loadCursor:()=>syncMeta(SYNC_CURSOR_RECORD),
  saveCursor:cursor=>saveSyncMeta(SYNC_CURSOR_RECORD,cursor),
  loadPublishedIds:()=>syncMeta(SYNC_PUBLISHED_RECORD),
  savePublishedIds:ids=>saveSyncMeta(SYNC_PUBLISHED_RECORD,ids),
  applyState:state=>applySyncedState(state),
};
const syncReady=(async()=>{
  syncEngine=new SyncEngine({
    storage:syncStorage,
    relayFactory:()=>new RelayPool(),
    deviceId:syncDeviceId(),
    onStatus:status=>{
      lastSyncStatus=status;
      try{window.dispatchEvent(new CustomEvent('rudiment-sync-status',{detail:status}));}catch{/* optional */}
    },
  });
  await syncEngine.init();
})().catch(()=>{});
function withSync(task){return syncReady.then(()=>syncEngine?task(syncEngine):undefined).catch(()=>undefined);}
async function syncAction(task){
  try{
    await syncReady;
    if(!syncEngine)throw new Error('Sync is not available in this browser.');
    const result=await task(syncEngine);
    return result??syncEngine.snapshot();
  }catch(error){
    return {...(lastSyncStatus||{enabled:false,state:'offline'}),state:'offline',message:error?.message??String(error)};
  }
}
function recordSessionForSync(record,profileId){withSync(engine=>engine.appendEvent(engine.sessionEvent(record,profileId)));}
function recordImportedSessionsForSync(records,profileId){if(records?.length)withSync(engine=>engine.appendSessionRecords(records,profileId));}
function queueProfileForSync(type,profile){withSync(engine=>engine.appendEvent(engine.profileEvent(type,profile)));}
// Slider drags save many times; aggregate briefly so one change produces one
// event per key instead of a relay flood.
const pendingSettingEvents=new Map();
let settingSyncTimer=null;
function queueSettingsForSync(settings,profileId){
  for(const [key,value] of Object.entries(settings||{}))pendingSettingEvents.set(`${profileId??'local'}:${key}`,{key,value,profileId});
  if(settingSyncTimer!==null)return;
  settingSyncTimer=setTimeout(()=>{
    const entries=[...pendingSettingEvents.values()];
    pendingSettingEvents.clear();settingSyncTimer=null;
    withSync(engine=>engine.appendEvents(entries.map(entry=>engine.settingsEvent(entry.key,entry.value,entry.profileId))));
  },3000);
}
// Apply the agreed state from the event log. Sessions return to the profile
// database that produced them; profile registry edits are merged, never used to
// delete a local database; settings keep their latest agreed value per key.
async function applySyncedState(state){
  if(!state)return;
  const current=await registry();
  if(current?.multiUser&&Array.isArray(state.profiles)){
    const byId=new Map(current.profiles.map(profile=>[profile.id,profile]));
    let changed=false;
    for(const entry of state.profiles){
      if(entry.deleted){if(byId.delete(entry.id))changed=true;}
      else{
        const existing=byId.get(entry.id),name=entry.name||existing?.name||'Player';
        if(!existing||existing.name!==name){byId.set(entry.id,{id:entry.id,name});changed=true;}
      }
    }
    if(changed)await saveRegistry({...current,profiles:[...byId.values()]});
  }
  const groups=new Map();
  for(const record of state.sessions||[]){
    const profileId=state.sessionProfiles?.[record.id]??profiles.activeId??null;
    if(!groups.has(profileId))groups.set(profileId,[]);
    groups.get(profileId).push(record);
  }
  for(const [profileId,records] of groups){
    let promise;
    if(profiles.multiUser&&profileId&&(profiles.registry?.profiles||[]).some(profile=>profile.id===profileId))promise=await profileDb(profileId);
    else promise=await dataDb();
    if(!promise)continue;
    const db=await promise,tx=db.transaction(sessionStores,'readwrite');
    for(const record of records){
      const existing=await tx.objectStore('sessions').get(record.id);
      const full=existing?joinSessionRecord(existing,await tx.objectStore('sessionDetails').get(record.id)):null;
      const {record:winner,action}=mergeSessionRecord(full,record);
      if(action==='unchanged')continue;
      const {session,detail}=splitSessionRecord(winner);
      await tx.objectStore('sessions').put(session);
      await tx.objectStore('sessionDetails').put(detail);
    }
    await tx.done;
  }
  for(const [subject,value] of Object.entries(state.settings||{})){
    const separator=subject.indexOf(':');
    const profileId=separator>0?subject.slice(0,separator):null;
    const key=separator>0?subject.slice(separator+1):subject;
    let promise=null;
    if(profiles.multiUser&&profileId&&profileId!=='local'&&(profiles.registry?.profiles||[]).some(profile=>profile.id===profileId))promise=await profileDb(profileId);
    else if(!profiles.multiUser||profileId===profiles.activeId||profileId==='local'||!profileId)promise=await dataDb();
    if(!promise)continue;
    const db=await promise,tx=db.transaction('settings','readwrite');
    const saved=(await tx.store.get('app'))?.value||{};
    if(saved[key]!==value)await tx.store.put({key:'app',value:{...saved,[key]:value}});
    await tx.done;
  }
}
function syncStatus(){
  return {
    enabled:false,state:'disabled',lastSyncedAt:null,pending:0,
    ...(lastSyncStatus||{}),
    relayCount:RELAY_SET.length,
    passkeySupported:passkeySupported(),
  };
}
try{
  window.addEventListener('online',()=>withSync(engine=>engine.syncNow()));
  document.addEventListener('visibilitychange',()=>{if(document.visibilityState==='visible')withSync(engine=>engine.syncNow());});
  // Periodic fallback verification: lazy fallback relays are republished to on
  // this cadence so a relay that silently lost data is repaired without prompts.
  setInterval(()=>withSync(engine=>engine.syncNow()),10*60*1000);
}catch{/* non-browser test environments */}

window.rudiment={
  bindPresentationSnapshot:provider=>presentation.bind(provider),unbindPresentation:()=>{setHighwayMode(false);presentation.unbind();},presentationActive:()=>presentation.isActive(),mountPresentationRenderer:(renderer,lanes)=>presentation.mount(renderer,lanes),presentationExerciseChanged:highwayExerciseChanged,presentationConfiguration:value=>presentation.configure(value),presentationJudgements:value=>presentation.judgements(value),savedHighwayMode,saveHighwayMode,setHighwayMode,savedNotationTheme,saveNotationTheme,savedOnboardingSkip,saveOnboardingSkip,savedLibraryFilters,saveLibraryFilters,configuredMidiInputId:()=>initiallyConfiguredMidiInputId,
  ensureAudio:()=>audio.ensure(),audioState:()=>audio.state,audioDiagnostics:()=>({state:audio.state,contextState:audio.raw?.state??'uninitialised',activeRun:Boolean(audio.activeRun),currentBeat:audio.activeRun?audibleBeat(audio.activeRun):audio.lastBeat,referenceNoteCount:audio.activeRun?.referenceNoteCount??0,runMetronome:audio.activeRun?.metronome??false,runTimbre:audio.activeRun?.timbre??null,activeVoices:audio.voices.size,scheduledVoices:audio.scheduledVoices.size,openHatVoices:audio.openHatVoices.size,snareGain:audio.snareGain?.gain.value??0,clickGain:audio.clickGain?.gain.value??0,sampleLayers:audio.buffers.filter(Boolean).length,drumSampleCount:Object.values(audio.drumBuffers).filter(layers=>layers?.some(Boolean)).length,drumLayerCount:Object.values(audio.drumBuffers).reduce((sum,layers)=>sum+(layers?.filter(Boolean).length??0),0),drumSampleErrors:{...audio.drumSampleErrors},drumStarts:{...audio.drumStarts},missingDrumSamples:[...unsupportedDrumSamples],metronomeSampleCount:Object.values(audio.metronomeBuffers).filter(Boolean).length,metronomeSampleNames:Object.keys(audio.metronomeBuffers),metronomeSampleErrors:{...audio.metronomeSampleErrors},sampleErrors:[...audio.sampleErrors],snareStarts:audio.snareStarts,lastSnareError:audio.lastSnareError,lastMetronomeError:audio.lastMetronomeError,transportBpm:Tone.getTransport().bpm.value,transportTicks:Tone.getTransport().ticks,continuationAdoptions:audio.continuationAdoptions,originProvisional:audio.activeRun?.originProvisional??false,originSource:audio.activeRun?.originSource??null,originPerformanceMs:audio.activeRun?.runPerformance??null,originAudioTime:audio.activeRun?.originAudioTime??null,originCorrectionMs:audio.activeRun?.originCorrectionMs??0,originCorrectionResidualMs:audio.activeRun?.originCorrectionResidualMs??null,metronomeClickSchedule:audio.clickLog.map(entry=>({performanceTime:entry.performanceTime,beat:entry.beat})),referenceSchedule:audio.referenceLog.map(entry=>({performanceTime:entry.performanceTime,beat:entry.beat,instrument:entry.instrument})),layerPeaks:[...audio.layerPeaks],layerGains:[...audio.layerGains],velocityGains:Array.from({length:127},(_,index)=>velocityGain(index+1)),velocityLayers:Array.from({length:127},(_,index)=>velocityLayers(index+1))}),identifyMetronomeBuffer:buffer=>Object.entries(audio.metronomeBuffers).find(([,sample])=>sample===buffer)?.[0]??null,playSnare:velocity=>audio.monitorSnare(velocity),playDrum:(instrument,articulation,velocity)=>audio.monitorDrum(instrument,articulation,velocity),previewClick:async(timbre,accent=true)=>{await audio.ensure();await audio.waitForMetronome(timbre);audio.click(audio.raw.currentTime+.03,accent,timbre);},
  setVolumes:(snare,click)=>{if(audio.snareGain)audio.snareGain.gain.value=snare;if(audio.clickGain)audio.clickGain.gain.value=click*1.5;},startAudio:(options,frame,done,handoff)=>audio.start(options,frame,done,handoff),setAudioTempo:bpm=>audio.setTempo(bpm),currentAudioBeat:(now)=>audio.activeRun?audibleBeat(audio.activeRun,now):Number.NaN,settledAudioBeat:()=>audio.lastBeat,audioOutputRunning:()=>!!audio.raw&&audio.raw.state==='running',stopAudio:()=>audio.stop(),pauseAudio:()=>audio.stop(true),startCalibration:()=>audio.calibration(),stopCalibration:()=>audio.stopCalibration(),
  renderScore,setSelectedBars,setAdaptiveFocusBar,bindScoreSelection,scrollScoreToBeat,updateScore,queueScoreFeedback,flushScoreFeedback,clearScoreFeedback,clearScoreFeedbackPreserveViewport,connectMidi,autoConnectMidi,selectMidi,chooseMidi,loadBundled,loadBundledFromLibrary,fetchBundledMidi,bindDrop,trapDialogTab,performanceDiagnostics:()=>performanceProfile.snapshot(),resetPerformanceDiagnostics:()=>performanceProfile.reset(),playheadDebugSnapshot:()=>playheadDebug.snapshot(),resetPlayheadDebug:()=>playheadDebug.reset(),playheadDebugCsv:()=>playheadDebug.csv(),exportPlayheadDebugCsv:()=>playheadDebug.export(),diagnosticsSnapshot:()=>({...diagnostics}),setDiagnostic:(name,value)=>setDiagnostic(name,value),resetDiagnostics:()=>resetDiagnostics(),bridgeBuild:()=>BRIDGE_BUILD,playheadHudSnapshot:()=>playheadHud.snapshot(),
  saveSession,loadSessions:()=>all('sessions'),loadSessionPage,sessionLoadStats:()=>({...sessionLoadStats}),loadSessionDetail,clearHistory:()=>practiceTime.clearHistory(),setPracticeActive:active=>active?practiceTime.start():practiceTime.stop(),setWakeLockActive:active=>wakeLock.setActive(Boolean(active)),loadPracticeTime:()=>practiceTime.read(),saveSettings,loadSettings,saveProfile:async profile=>{const db=await dbPromise;return db.put('profiles',profile);},loadProfiles:async()=>{const db=await dbPromise;return db.getAll('profiles');},loadProfileRegistry,selectProfile,switchUser,enableMultiUser,addProfile,renameProfile,deleteProfile,
  resetLocalSetup:async()=>{await queueSettingsWrite(async()=>{const db=await dbPromise,tx=db.transaction(['settings','profiles'],'readwrite');await tx.objectStore('settings').delete('app');await tx.objectStore('profiles').clear();await tx.done;if(profiles.multiUser&&profiles.activeId&&profileDbPromise){try{await writeStore(profileDbPromise,'settings',store=>store.delete('app'));}catch{/* optional */}}});localStorage.removeItem(MIDI_INPUT_ID_KEY);localStorage.removeItem(MIDI_INPUT_IDENTITY_KEY);try{localStorage.removeItem(personalLocalKey('rudiment-onboarding-skipped'));localStorage.removeItem(personalLocalKey('rudiment-visualisation'));localStorage.removeItem(personalLocalKey('rudiment-notation-theme'));localStorage.removeItem(personalLocalKey('rudiment-library-filters'));}catch{/* Storage is optional. */}},
  saveImport:(hash,name,bytes,metadata)=>put('imports',{hash,name,bytes:Array.from(bytes),metadata,schemaVersion:1}),loadImports:()=>all('imports'),loadImport:hash=>withDataStore('imports','readonly',store=>store.get(hash)),loadSavedImport,deleteImport:hash=>withDataStore('imports','readwrite',store=>store.delete(hash)),saveLastImport,loadFavourites,saveFavourites,exportHistory,importHistory,
   syncStatus,enableSync:()=>syncAction(engine=>engine.enable()),joinSync:()=>syncAction(engine=>engine.join()),joinSyncWithRecoveryCode:code=>syncAction(engine=>engine.joinWithRecoveryCode(code)),syncNow:()=>syncAction(engine=>engine.syncNow()),syncRelaySet:()=>RELAY_SET.map(relay=>({...relay}))
};
