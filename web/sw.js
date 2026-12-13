// Rudiment offline service worker.
//
// The app is a static, client-only bundle served from the repository root (or
// the GitHub Pages `/Rudiment/` subpath), so everything it needs can be cached
// in one versioned Cache Storage bucket:
//
// - the application shell (`index.html` and the hashed JS/CSS/WASM it names),
// - the bundled exercise MIDI files listed by the exercise manifest,
// - the drum/metronome samples referenced by the bridge bundle.
//
// All paths are resolved against the service worker's registration scope, so
// the same file works at `/` and under `/Rudiment/`.
//
// Updates are deliberately not forced. A new worker installs in the
// background and waits until every Rudiment page is closed, so an active
// practice session keeps its current assets. Saved progress lives in
// IndexedDB/localStorage, which cache cleanup never touches.

const CACHE_PREFIX = 'rudiment-assets';
// Bump when the caching strategy (not merely an app asset) changes.
const CACHE_VERSION = 'v1';
const CACHE_NAME = `${CACHE_PREFIX}-${CACHE_VERSION}`;
const INDEX_PATH = 'index.html';

const scope = self.registration.scope;
const resolve = (path) => new URL(path, scope).toString();

// Quoted tokens in index.html are the Trunk-emitted asset references
// (`./rudiment-web-<hash>.js`, `./styles-<hash>.css`, the WASM URL in the
// inline bootstrap script, `public/bridge.js?v=...`). Resolving and filtering
// them keeps this worker independent of Trunk's hashing scheme.
function shellAssetPaths(indexHtml) {
  const paths = new Set();
  for (const match of indexHtml.matchAll(/["']([^"']+)["']/g)) {
    const value = match[1];
    if (!/\.(?:js|wasm|css)(?:\?|$)/.test(value)) continue;
    let url;
    try {
      url = new URL(value, scope);
    } catch {
      continue;
    }
    if (url.origin !== self.location.origin) continue;
    paths.add(url.toString());
  }
  return paths;
}

async function store(cache, target, required = false) {
  try {
    const response = await fetch(target, { cache: 'reload' });
    if (!response.ok) throw new Error(`HTTP ${response.status} for ${target}`);
    await cache.put(target, response);
    return true;
  } catch (error) {
    if (required) throw error;
    return false;
  }
}

async function precacheExercises(cache) {
  const manifestUrl = resolve('public/exercises/rudiments/manifest.json');
  const response = await fetch(manifestUrl, { cache: 'reload' });
  if (!response.ok) return;
  await cache.put(manifestUrl, response.clone());
  const manifest = await response.json();
  const exercises = Array.isArray(manifest.exercises) ? manifest.exercises : [];
  await Promise.all(
    exercises
      .map((exercise) => exercise && exercise.id)
      .filter((id) => typeof id === 'string' && id)
      .map((id) => store(cache, resolve(`public/exercises/rudiments/${id}.mid`))),
  );
}

async function precacheAudio(cache, bridgeUrl) {
  const response = await fetch(bridgeUrl, { cache: 'reload' });
  if (!response.ok) return;
  await cache.put(bridgeUrl, response.clone());
  const source = await response.text();
  const paths = new Set(source.match(/audio\/[A-Za-z0-9_.-]+\.(?:wav|m4a)/g) ?? []);
  await Promise.all([...paths].map((path) => store(cache, resolve(`public/${path}`))));
}

async function precache() {
  const cache = await caches.open(CACHE_NAME);
  // Fixed shell entry points: the offline navigation fallback and install
  // metadata. Icons are what the browser shows for an installed app.
  const indexUrl = resolve(INDEX_PATH);
  const index = await fetch(indexUrl, { cache: 'reload' });
  if (!index.ok) throw new Error(`Could not fetch the app shell: HTTP ${index.status}`);
  const indexHtml = await index.clone().text();
  await cache.put(indexUrl, index.clone());
  await cache.put(resolve('./'), index.clone());

  for (const path of ['./manifest.json', './public/favicon.svg']) {
    await store(cache, resolve(path), true);
  }
  for (const icon of [
    'public/icons/icon-192.png',
    'public/icons/icon-512.png',
    'public/icons/icon-maskable-192.png',
    'public/icons/icon-maskable-512.png',
    'public/icons/apple-touch-icon.png',
  ]) {
    await store(cache, resolve(icon));
  }

  const shellAssets = shellAssetPaths(indexHtml);
  const results = await Promise.all([...shellAssets].map((path) => store(cache, path, true)));
  if (!results.every(Boolean)) throw new Error('Could not cache every application shell asset');

  const bridgeUrl = [...shellAssets].find((path) => /\/bridge\.js(?:\?|$)/.test(path));
  if (bridgeUrl) await precacheAudio(cache, bridgeUrl);
  await precacheExercises(cache);
}

self.addEventListener('install', (event) => {
  event.waitUntil(precache());
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const keys = await caches.keys();
      const stale = keys.filter((key) => key.startsWith(`${CACHE_PREFIX}-`) && key !== CACHE_NAME);
      await Promise.all(stale.map((key) => caches.delete(key)));
      // A first install has nothing to conflict with, so take control of the
      // already-open page. An update (a previous version existed) is left to
      // activate on the next launch instead of swapping assets mid-session.
      if (stale.length === 0) await self.clients.claim();
    })(),
  );
});

async function cacheShellDocument(cache, response) {
  const indexHtml = await response.clone().text();
  const assets = shellAssetPaths(indexHtml);
  const results = await Promise.all([...assets].map((path) => store(cache, path)));
  if (!results.every(Boolean)) return;
  await cache.put(resolve(INDEX_PATH), response.clone());
  await cache.put(resolve('./'), response.clone());
  // A release may add samples or exercises; refresh those offline payloads
  // together with the shell. Nothing here may reject the navigation update.
  try {
    await store(cache, resolve('manifest.json'));
    const bridgeUrl = [...assets].find((path) => /\/bridge\.js(?:\?|$)/.test(path));
    if (bridgeUrl) await precacheAudio(cache, bridgeUrl);
    await precacheExercises(cache);
  } catch {
    // The shell is already complete; optional metadata can refresh later.
  }
}

async function navigation(request) {
  const cache = await caches.open(CACHE_NAME);
  try {
    const response = await fetch(request);
    if (response.ok) {
      // Only rewrite the offline shell when the deployed document changed.
      // Normal navigations therefore do no extra work, while a release is
      // cached completely before its index.html replaces the previous one.
      const cached = await cache.match(resolve(INDEX_PATH));
      const freshHtml = await response.clone().text();
      if (!cached || (await cached.text()) !== freshHtml) {
        await cacheShellDocument(cache, response.clone()).catch(() => {});
      }
    }
    return response;
  } catch {
    return (
      (await cache.match(resolve(INDEX_PATH))) ||
      (await cache.match(resolve('./'))) ||
      Response.error()
    );
  }
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;
  let url;
  try {
    url = new URL(request.url);
  } catch {
    return;
  }
  if (url.origin !== self.location.origin) return;
  // Range requests (media seeking) cannot be satisfied from a full cached
  // response, and the app fetches complete audio/MIDI files anyway.
  if (request.headers.has('range')) return;
  if (request.mode === 'navigate') {
    event.respondWith(navigation(request));
    return;
  }
  // The worker script itself is versioned by the browser's own update check,
  // never by this cache.
  if (url.pathname.endsWith('/sw.js')) return;

  const cachePromise = caches.open(CACHE_NAME);
  const network = fetch(request)
    .then(async (response) => {
      if (response.ok) {
        const cache = await cachePromise;
        await cache.put(request, response.clone());
      }
      return response;
    })
    .catch(() => null);
  // Registered synchronously for the fetch event; it keeps the worker alive
  // for the background refresh even when the cached copy is returned below.
  event.waitUntil(network);
  event.respondWith(
    (async () => {
      const cached = await (await cachePromise).match(request);
      return cached || (await network) || Response.error();
    })(),
  );
});
