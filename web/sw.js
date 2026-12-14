// Rudiment offline service worker.
//
// The app is a static, client-only bundle served from the deployment root (or
// the GitHub Pages `/Rudiment/` subpath), so everything it needs is cached in
// one Cache Storage bucket per deployment scope and application release:
//
// - the application shell (`index.html` and the hashed JS/CSS/WASM it names),
// - the bundled exercise MIDI files listed by the exercise manifest,
// - the drum/metronome samples referenced by the bridge bundle.
//
// All paths are resolved against the service worker's registration scope, so
// the same file works at `/` and under `/Rudiment/`. Cache names also include
// that scope, so a PR preview cannot read or delete production's caches (Cache
// Storage is shared by every path on the r0w4n.github.io origin).
//
// `__RUDIMENT_RELEASE__` is replaced by `scripts/stamp-service-worker.mjs` with
// a digest of the built output. Every release therefore installs a new worker,
// which precaches its complete release into a new cache before activation.
// Updates are deliberately not forced: a new worker waits until every Rudiment
// page is closed, so an active practice session keeps its current assets. The
// next launch uses the completed release. Saved progress lives in
// IndexedDB/localStorage, which cache cleanup never touches.

const RELEASE = '__RUDIMENT_RELEASE__';
// `trunk serve` (development) leaves the placeholder: skip caching so a stale
// development cache can never shadow the watched build. Production builds are
// always stamped.
const RELEASE_BUILT = !RELEASE.startsWith('__');

const SCOPE_URL = new URL(self.registration.scope);
// The scope pathname always starts and ends with '/'. Using it verbatim keeps
// cache ownership visible in DevTools and makes cleanup prefix matching exact:
// `/Rudiment/` never matches `/Rudiment-previews/pr-352/`.
const CACHE_PREFIX = `rudiment:${SCOPE_URL.pathname}:`;
const RELEASE_PREFIX = `${CACHE_PREFIX}release:`;
const RELEASE_CACHE = `${RELEASE_PREFIX}${RELEASE}`;
const LEGACY_CACHE_PREFIX = 'rudiment-assets-';
const INDEX_PATH = 'index.html';

const resolve = (path) => new URL(path, SCOPE_URL).toString();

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
      url = new URL(value, SCOPE_URL);
    } catch {
      continue;
    }
    if (url.origin !== self.location.origin) continue;
    paths.add(url.toString());
  }
  return paths;
}

async function fetchRequired(target) {
  const response = await fetch(target, { cache: 'reload' });
  if (!response.ok) throw new Error(`HTTP ${response.status} for ${target}`);
  return response;
}

async function storeRequired(cache, target) {
  await cache.put(target, await fetchRequired(target));
}

// Install metadata (manifest, icons) is useful for the installed-app shell but
// is not required to practise offline, so it never blocks a complete release.
async function storeOptional(cache, target) {
  try {
    await storeRequired(cache, target);
  } catch {
    // Retried on the next release; the offline practice payload is unaffected.
  }
}

// A release cache is complete only once index.html is written (at the end of
// precache). Interrupted installs therefore leave caches without a document,
// which the next install can remove without risking a working release.
async function pruneIncompleteReleases() {
  for (const key of await caches.keys()) {
    if (!key.startsWith(RELEASE_PREFIX) || key === RELEASE_CACHE) continue;
    const cache = await caches.open(key);
    if (!(await cache.match(resolve(INDEX_PATH)))) await caches.delete(key);
  }
}

async function precache() {
  await pruneIncompleteReleases();
  const cache = await caches.open(RELEASE_CACHE);

  const indexUrl = resolve(INDEX_PATH);
  const index = await fetchRequired(indexUrl);
  const indexHtml = await index.clone().text();
  const shellAssets = [...shellAssetPaths(indexHtml)];
  if (!shellAssets.length) throw new Error('The application shell references no assets');
  await Promise.all(shellAssets.map((path) => storeRequired(cache, path)));

  const exerciseManifestUrl = resolve('public/exercises/rudiments/manifest.json');
  const exerciseManifest = await fetchRequired(exerciseManifestUrl);
  const manifest = await exerciseManifest.clone().json();
  await cache.put(exerciseManifestUrl, exerciseManifest);
  const exerciseIds = (Array.isArray(manifest.exercises) ? manifest.exercises : [])
    .map((exercise) => exercise && exercise.id)
    .filter((id) => typeof id === 'string' && id);
  if (!exerciseIds.length) throw new Error('The built-in exercise catalogue is empty');
  await Promise.all(
    exerciseIds.map((id) => storeRequired(cache, resolve(`public/exercises/rudiments/${id}.mid`))),
  );

  const bridgeUrl = shellAssets.find((path) => /\/bridge\.js(?:\?|$)/.test(path));
  if (!bridgeUrl) throw new Error('The application shell does not reference the audio bridge');
  const bridge = await cache.match(bridgeUrl);
  if (!bridge) throw new Error('The audio bridge was not cached');
  const audioPaths = new Set(
    (await bridge.text()).match(/audio\/[A-Za-z0-9_.-]+\.(?:wav|m4a)/g) ?? [],
  );
  if (!audioPaths.size) throw new Error('The audio bridge references no samples');
  await Promise.all([...audioPaths].map((path) => storeRequired(cache, resolve(`public/${path}`))));

  await storeOptional(cache, resolve('manifest.json'));
  await storeOptional(cache, resolve('public/favicon.svg'));
  for (const icon of [
    'public/icons/icon-192.png',
    'public/icons/icon-512.png',
    'public/icons/icon-maskable-192.png',
    'public/icons/icon-maskable-512.png',
    'public/icons/apple-touch-icon.png',
  ]) {
    await storeOptional(cache, resolve(icon));
  }

  // Written last: its presence marks a complete release.
  await cache.put(indexUrl, index.clone());
  await cache.put(resolve('./'), index);
}

self.addEventListener('install', (event) => {
  if (!RELEASE_BUILT) return;
  event.waitUntil(
    precache().catch(async (error) => {
      // Never leave a partial release behind as an update candidate.
      await caches.delete(RELEASE_CACHE).catch(() => {});
      throw error;
    }),
  );
});

async function deleteLegacyCaches() {
  // Earlier versions stored one unscoped `rudiment-assets-v1` cache for every
  // deployment on the origin. It can only be attributed safely when every
  // stored request belongs to this scope; otherwise it is left untouched.
  for (const key of await caches.keys()) {
    if (!key.startsWith(LEGACY_CACHE_PREFIX)) continue;
    try {
      const requests = await (await caches.open(key)).keys();
      if (requests.length && requests.every((request) => request.url.startsWith(SCOPE_URL.href))) {
        await caches.delete(key);
      }
    } catch {
      // A cache that cannot be inspected is not ours to delete.
    }
  }
}

self.addEventListener('activate', (event) => {
  if (!RELEASE_BUILT) return;
  event.waitUntil(
    (async () => {
      // Activation only happens once no client is controlled by the previous
      // worker (this worker never calls skipWaiting), so superseded releases
      // are no longer needed. Only this deployment scope's caches are touched.
      for (const key of await caches.keys()) {
        if (key.startsWith(RELEASE_PREFIX) && key !== RELEASE_CACHE) await caches.delete(key);
      }
      await deleteLegacyCaches();
      // First install: take control of the page that registered this worker.
      await self.clients.claim();
    })(),
  );
});

async function matchRelease(request) {
  try {
    return await caches.match(request, { cacheName: RELEASE_CACHE });
  } catch {
    return undefined;
  }
}

async function navigation(request) {
  try {
    return await fetch(request);
  } catch {
    return (
      (await matchRelease(resolve(INDEX_PATH))) ||
      (await matchRelease(resolve('./'))) ||
      Response.error()
    );
  }
}

// Hashed shell assets are content-addressed, so a cached copy is always the
// right bytes. Navigations, unhashed code and JSON metadata prefer the network
// (one small request each) so a waiting update cannot mix an old bridge with a
// new document. MIDI, audio and icons are immutable media inside a release and
// are served from cache without re-downloading the whole practice payload.
function isHashedAsset(url) {
  return /-[0-9a-f]{8,}(?:_bg)?\.(?:js|css|wasm)$/.test(url.pathname);
}

function prefersNetwork(url) {
  return !isHashedAsset(url) && /\.(?:html|js|css|wasm|json)$/.test(url.pathname);
}

async function cacheFirst(request) {
  const cached = await matchRelease(request);
  if (cached) return cached;
  try {
    return await fetch(request);
  } catch {
    return Response.error();
  }
}

async function networkFirst(request) {
  try {
    return await fetch(request);
  } catch {
    return (await matchRelease(request)) || Response.error();
  }
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (!RELEASE_BUILT || request.method !== 'GET') return;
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
  event.respondWith(prefersNetwork(url) ? networkFirst(request) : cacheFirst(request));
});
