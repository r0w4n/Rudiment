// Deterministic service-worker lifecycle tests.
//
// `web/sw.js` runs in a small mocked Service Worker environment so install
// atomicity, required-asset failures, cache-write/read failures, release-scope
// isolation and cleanup can be exercised without a browser or network.
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import vm from 'node:vm';

import { releaseDigest, stampServiceWorker } from '../../scripts/stamp-service-worker.mjs';

const workerSource = await readFile(new URL('../../web/sw.js', import.meta.url), 'utf8');
const INDEX_ASSET = 'rudiment-web-0123456789abcdef.js';
const STYLE_ASSET = 'styles-0123456789abcdef.css';
const WASM_ASSET = 'rudiment_web_bg-0123456789abcdef.wasm';
const EXERCISES = ['f01_singles_quarters', 'f02_double_paradiddle'];
const AUDIO = ['snare-medium.wav', 'click-regular.wav'];

const indexHtml = [
  '<!doctype html><html><head>',
  `<script type="module" src="./${INDEX_ASSET}"></script>`,
  `<link rel="stylesheet" href="./${STYLE_ASSET}">`,
  `<script>const wasm = "./${WASM_ASSET}";</script>`,
  '<script src="public/bridge.js?v=1"></script>',
  '</head><body></body></html>',
].join('');

function routeTable(scope) {
  const routes = new Map();
  const add = (pathname, body, type = 'text/plain') => routes.set(new URL(pathname, scope).href, { body, type });
  add('index.html', indexHtml, 'text/html');
  add(INDEX_ASSET, 'application javascript');
  add(STYLE_ASSET, 'application stylesheet');
  add(WASM_ASSET, 'wasm binary');
  add('public/bridge.js?v=1', AUDIO.map((sample) => `'audio/${sample}'`).join(','));
  add(
    'public/exercises/rudiments/manifest.json',
    JSON.stringify({ exercises: EXERCISES.map((id) => ({ id })) }),
    'application/json',
  );
  for (const id of EXERCISES) add(`public/exercises/rudiments/${id}.mid`, `midi:${id}`);
  for (const sample of AUDIO) add(`public/audio/${sample}`, `audio:${sample}`);
  add('manifest.json', '{"name":"Rudiment"}', 'application/json');
  for (const icon of ['icon-192', 'icon-512', 'icon-maskable-192', 'icon-maskable-512', 'apple-touch-icon']) {
    add(`public/icons/${icon}.png`, `png:${icon}`);
  }
  add('public/favicon.svg', '<svg/>');
  return routes;
}

class FakeCache {
  constructor(name, failures) {
    this.name = name;
    this.failures = failures;
    this.entries = new Map();
    this.putOrder = [];
  }
  async put(request, response) {
    const key = requestKey(request);
    if (this.failures.put?.(key)) throw new Error(`QuotaExceededError: ${key}`);
    this.putOrder.push(key);
    this.entries.set(key, response.clone());
  }
  async match(request) {
    return this.entries.get(requestKey(request))?.clone();
  }
  async keys() {
    return [...this.entries.keys()].map((url) => ({ url }));
  }
}

const requestKey = (request) => (typeof request === 'string' ? request : request.url);

function createEnvironment({
  scope = 'https://example.test/Rudiment/',
  release = 'release-a',
  routes = routeTable(scope),
  failures = {},
  fetchLog = [],
  cacheStore = new Map(),
} = {}) {
  const listeners = new Map();
  const waits = [];
  const counters = { claims: 0, skipWaiting: 0 };

  const caches = {
    async open(name) {
      let cache = cacheStore.get(name);
      if (!cache) {
        cache = new FakeCache(name, failures);
        cacheStore.set(name, cache);
      }
      return cache;
    },
    async keys() {
      return [...cacheStore.keys()];
    },
    async delete(name) {
      return cacheStore.delete(name);
    },
    async match(request, options = {}) {
      if (failures.match) throw new Error('Cache Storage read failed');
      if (options.cacheName) return (await this.open(options.cacheName)).match(request);
      for (const cache of cacheStore.values()) {
        const hit = await cache.match(request);
        if (hit) return hit;
      }
      return undefined;
    },
  };

  const fetch = async (input) => {
    const url = typeof input === 'string' ? input : input.url;
    fetchLog.push(url);
    if (failures.fetch) throw new Error('offline');
    const route = routes.get(url);
    if (!route) return new Response('not found', { status: 404 });
    return new Response(route.body, { status: 200, headers: { 'content-type': route.type } });
  };

  const self = {
    registration: { scope },
    location: new URL(scope),
    addEventListener(type, callback) {
      listeners.set(type, callback);
    },
    clients: {
      async claim() {
        counters.claims += 1;
      },
    },
    async skipWaiting() {
      counters.skipWaiting += 1;
    },
  };

  const context = {
    self,
    caches,
    fetch,
    Response,
    Headers,
    URL,
    console,
  };
  vm.createContext(context);
  const stamped = workerSource.replace("const RELEASE = '__RUDIMENT_RELEASE__';", `const RELEASE = '${release}';`);
  vm.runInContext(stamped, context);

  const install = async () => {
    const event = { waitUntil: (promise) => waits.push(promise) };
    listeners.get('install')(event);
    await Promise.all(waits.splice(0));
  };
  const activate = async () => {
    const event = { waitUntil: (promise) => waits.push(promise) };
    listeners.get('activate')(event);
    await Promise.all(waits.splice(0));
  };
  const fetchEvent = async ({ url, mode = 'same-origin', headers = {} }) => {
    let responded;
    const request = { url, method: 'GET', mode, headers: new Headers(headers) };
    const event = {
      request,
      respondWith: (promise) => {
        responded = promise;
      },
      waitUntil: (promise) => waits.push(promise),
    };
    listeners.get('fetch')(event);
    await Promise.all(waits.splice(0));
    return responded ? await responded : null;
  };

  return { scope, release, caches, cacheStore, install, activate, fetchEvent, counters, failures, routes, fetchLog };
}

const releaseNames = (env) => [...env.cacheStore.keys()].filter((key) => key.includes(':release:'));
const releaseCache = (env) =>
  env.cacheStore.get(`rudiment:${new URL(env.scope).pathname}:release:${env.release}`);

test('install caches the complete practice payload and writes the document last', async () => {
  const env = createEnvironment();
  await env.install();
  const cache = releaseCache(env);
  assert.ok(cache, 'release cache exists');
  const keys = [...cache.entries.keys()];
  for (const id of EXERCISES) assert.ok(keys.some((key) => key.endsWith(`/${id}.mid`)), `${id} cached`);
  for (const sample of AUDIO) assert.ok(keys.some((key) => key.endsWith(`/${sample}`)), `${sample} cached`);
  assert.ok(keys.some((key) => key.endsWith('.wasm')), 'wasm cached');
  assert.ok(keys.some((key) => key.includes(INDEX_ASSET)), 'shell script cached');
  const indexPuts = cache.putOrder.filter((key) => key.endsWith('/index.html') || key.endsWith('/Rudiment/'));
  assert.ok(indexPuts.length >= 1);
  assert.ok(
    cache.putOrder.lastIndexOf(indexPuts.at(-1)) > cache.putOrder.findIndex((key) => key.includes('.wasm')),
    'index is written after the shell assets',
  );
});

test('a missing required exercise or audio sample rejects install and removes the partial release', async () => {
  for (const missing of [
    new URL(`public/exercises/rudiments/${EXERCISES[1]}.mid`, 'https://example.test/Rudiment/').href,
    new URL(`public/audio/${AUDIO[1]}`, 'https://example.test/Rudiment/').href,
    new URL('public/exercises/rudiments/manifest.json', 'https://example.test/Rudiment/').href,
  ]) {
    const routes = routeTable('https://example.test/Rudiment/');
    routes.delete(missing);
    const failing = createEnvironment({ routes });
    await assert.rejects(failing.install(), /HTTP 404|Could not fetch/);
    assert.deepEqual(releaseNames(failing), [], `no release cache survives a failed install (${missing})`);
  }
});

test('an empty exercise catalogue or audio reference set is not treated as ready', async () => {
  const emptyExercises = routeTable('https://example.test/Rudiment/');
  emptyExercises.set(
    new URL('public/exercises/rudiments/manifest.json', 'https://example.test/Rudiment/').href,
    { body: '{"exercises":[]}', type: 'application/json' },
  );
  await assert.rejects(createEnvironment({ routes: emptyExercises }).install(), /catalogue is empty/);

  const emptyAudio = routeTable('https://example.test/Rudiment/');
  emptyAudio.set(new URL('public/bridge.js?v=1', 'https://example.test/Rudiment/').href, {
    body: 'no samples here',
    type: 'text/javascript',
  });
  await assert.rejects(createEnvironment({ routes: emptyAudio }).install(), /references no samples/);
});

test('a cache write failure fails install instead of publishing an incomplete release', async () => {
  const env = createEnvironment({
    failures: { put: (key) => key.endsWith('.mid') },
  });
  await assert.rejects(env.install(), /QuotaExceededError/);
  assert.deepEqual(releaseNames(env), []);
});

test('a cache read failure never discards a successful network response', async () => {
  const env = createEnvironment();
  await env.install();
  env.failures.match = true;
  const url = new URL('public/bridge.js?v=1', env.scope).href;
  const response = await env.fetchEvent({ url });
  assert.equal(response.status, 200);
  assert.equal(await response.text(), AUDIO.map((sample) => `'audio/${sample}'`).join(','));
});

test('immutable practice assets come from the release cache while unhashed code prefers the network', async () => {
  const env = createEnvironment();
  await env.install();
  env.routes.set(new URL(INDEX_ASSET, env.scope).href, { body: 'new bytes', type: 'text/javascript' });
  env.routes.set(new URL('public/bridge.js?v=1', env.scope).href, { body: 'fresh bridge', type: 'text/javascript' });
  env.routes.set(new URL(`public/exercises/rudiments/${EXERCISES[0]}.mid`, env.scope).href, {
    body: 'new midi',
    type: 'audio/midi',
  });

  const hashed = await env.fetchEvent({ url: new URL(INDEX_ASSET, env.scope).href });
  assert.equal(await hashed.text(), 'application javascript');
  const unhashed = await env.fetchEvent({ url: new URL('public/bridge.js?v=1', env.scope).href });
  assert.equal(await unhashed.text(), 'fresh bridge');

  // MIDI and audio are not re-downloaded on every launch.
  const before = env.fetchLog.length;
  const midi = await env.fetchEvent({
    url: new URL(`public/exercises/rudiments/${EXERCISES[0]}.mid`, env.scope).href,
  });
  assert.equal(await midi.text(), `midi:${EXERCISES[0]}`);
  assert.equal(env.fetchLog.length, before, 'cached practice media causes no network request');

  env.failures.fetch = true;
  const offline = await env.fetchEvent({ url: new URL('public/bridge.js?v=1', env.scope).href });
  assert.match(await offline.text(), /audio\/snare-medium\.wav/);
});

test('offline navigation falls back to the complete release document', async () => {
  const env = createEnvironment();
  await env.install();
  env.failures.fetch = true;
  const response = await env.fetchEvent({ url: env.scope, mode: 'navigate' });
  assert.equal(await response.text(), indexHtml);
});

test('activation removes only superseded releases of the same deployment scope', async () => {
  // One Cache Storage area: both deployments share the r0w4n.github.io origin.
  const origin = new Map();
  const production = createEnvironment({
    scope: 'https://example.test/Rudiment/',
    release: 'release-a',
    cacheStore: origin,
  });
  const preview = createEnvironment({
    scope: 'https://example.test/Rudiment-previews/pr-352/',
    release: 'release-b',
    cacheStore: origin,
  });
  await production.install();
  await preview.install();

  const oldProduction = 'rudiment:/Rudiment/:release:older';
  const oldPreview = 'rudiment:/Rudiment-previews/pr-352/:release:older';
  origin.set(oldProduction, new FakeCache(oldProduction, {}));
  origin.set(oldPreview, new FakeCache(oldPreview, {}));

  await production.activate();
  assert.ok(!origin.has(oldProduction), 'superseded production release removed');
  assert.ok(origin.has('rudiment:/Rudiment/:release:release-a'), 'current production kept');
  assert.ok(origin.has('rudiment:/Rudiment-previews/pr-352/:release:release-b'), 'preview kept');
  assert.ok(origin.has(oldPreview), 'superseded preview kept by production');
  assert.equal(production.counters.skipWaiting, 0, 'the worker never skips waiting');
});

test('legacy unscoped caches are deleted only when every entry belongs to this scope', async () => {
  const env = createEnvironment({ scope: 'https://example.test/Rudiment/' });
  await env.install();
  const owned = new FakeCache('rudiment-assets-v1', {});
  owned.entries.set('https://example.test/Rudiment/index.html', new Response('owned'));
  const foreign = new FakeCache('rudiment-assets-v1-other', {});
  foreign.entries.set('https://example.test/Rudiment-previews/pr-352/index.html', new Response('foreign'));
  env.cacheStore.set('rudiment-assets-v1', owned);
  env.cacheStore.set('rudiment-assets-v1-other', foreign);

  await env.activate();
  assert.ok(!env.cacheStore.has('rudiment-assets-v1'), 'scope-owned legacy cache removed');
  assert.ok(env.cacheStore.has('rudiment-assets-v1-other'), 'other deployment legacy cache kept');
});

test('release identity namespaces caches per scope and per release', async () => {
  const a = createEnvironment({ scope: 'https://example.test/Rudiment/', release: 'release-a' });
  const b = createEnvironment({ scope: 'https://example.test/Rudiment/', release: 'release-b' });
  const preview = createEnvironment({ scope: 'https://example.test/Rudiment-previews/pr-352/', release: 'release-a' });
  await a.install();
  await b.install();
  await preview.install();
  assert.deepEqual(releaseNames(a), ['rudiment:/Rudiment/:release:release-a']);
  assert.deepEqual(releaseNames(b), ['rudiment:/Rudiment/:release:release-b']);
  assert.deepEqual(releaseNames(preview), ['rudiment:/Rudiment-previews/pr-352/:release:release-a']);
});

test('an interrupted release without a document is pruned by the next install', async () => {
  const env = createEnvironment();
  const incomplete = 'rudiment:/Rudiment/:release:interrupted';
  env.cacheStore.set(incomplete, new FakeCache(incomplete, {}));
  await env.install();
  assert.ok(!env.cacheStore.has(incomplete));
  assert.ok(env.cacheStore.has('rudiment:/Rudiment/:release:release-a'));
});

test('release stamping is deterministic and changes with app or worker content', async () => {
  const root = await mkdtemp(path.join(os.tmpdir(), 'rudiment-release-'));
  try {
    await mkdir(path.join(root, 'public'), { recursive: true });
    await writeFile(path.join(root, 'index.html'), '<script src="./app-0123456789abcdef.js"></script>');
    await writeFile(path.join(root, 'app-0123456789abcdef.js'), 'app');
    await writeFile(path.join(root, 'public', 'exercise.mid'), 'midi');
    await writeFile(
      path.join(root, 'sw.js'),
      "const RELEASE = '__RUDIMENT_RELEASE__';\nconst strategy = 'cache-first';\n",
    );
    const release = await stampServiceWorker(root);
    assert.match(release, /^[0-9a-f]{20}$/);
    const stamped = await readFile(path.join(root, 'sw.js'), 'utf8');
    assert.ok(!stamped.includes('__RUDIMENT_RELEASE__'));
    assert.equal(await releaseDigest(root), release, 'digest is stable after stamping');

    await writeFile(path.join(root, 'public', 'exercise.mid'), 'changed midi');
    assert.notEqual(await releaseDigest(root), release, 'practice asset changes the release');
    await writeFile(path.join(root, 'public', 'exercise.mid'), 'midi');

    await writeFile(
      path.join(root, 'sw.js'),
      `const RELEASE = '${release}';\nconst strategy = 'network-first';\n`,
    );
    assert.notEqual(await releaseDigest(root), release, 'worker strategy changes the release');

    await assert.rejects(stampServiceWorker(root), /Expected exactly one/);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
