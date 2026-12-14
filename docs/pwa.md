# Installable app and offline practice (PWA)

Rudiment ships a web app manifest and a service worker, so the same static build
can be installed from a supported browser and relaunched without a network
connection. No backend is involved.

## Files and build integration

- `web/manifest.json` is copied to the deployment root by Trunk. Its `id`,
  `start_url` and `scope` are relative (`./`), so an installed app stays under
  the GitHub Pages `/Rudiment/` subpath as well as at a domain root.
- `web/sw.js` is copied to the deployment root, which gives it scope over the
  whole app. It resolves every URL against `self.registration.scope`.
- `scripts/stamp-service-worker.mjs` runs after `trunk build` (and before the
  build provenance record) and replaces the release placeholder in `dist/sw.js`.
- `web/public/icons/` holds the 192/512 px icons, maskable variants and the
  180 px Apple touch icon. `web/public/favicon.svg` remains the browser icon.
- `web/index.html` links the manifest and icons and registers `sw.js` after the
  load event with `updateViaCache: 'none'`. Registration failures (unsupported
  browser, insecure context, blocked service worker) are ignored so the app
  still works as a website.
- The standard `npm run build` uses `--public-url "./"`, matching the Pages and
  preview builds, so local browser tests exercise the same relative asset graph
  that a repository-subpath deployment serves.

## Cache ownership and naming

Every cache belongs to one deployment scope and one release:

```text
rudiment:<scope path>:release:<release id>
```

For example, production at `https://r0w4n.github.io/Rudiment/` owns
`rudiment:/Rudiment/:release:<id>`, while the preview for PR 352 at
`.../Rudiment-previews/pr-352/` owns
`rudiment:/Rudiment-previews/pr-352/:release:<id>`. Cache Storage is shared by
every path on the `r0w4n.github.io` origin, so cleanup matches the exact
`rudiment:<scope path>:` prefix. A preview can never read or delete production's
release caches, or another preview's.

Earlier builds used one unscoped `rudiment-assets-*` cache. On activation the
worker removes such a cache only when every stored request URL belongs to its
own scope; otherwise it is left untouched because it cannot be attributed
safely. This is a one-time migration, not part of the ongoing scheme.

## Release identity

The release id is a SHA-256 digest (first 20 hex characters) of every deployed
output: HTML, hashed JS/CSS/WASM, exercise MIDI files, audio samples, manifest
and icons. The build provenance marker is excluded, and `sw.js` participates
with its release assignment normalised, so a caching-strategy change also
produces a new release. There is no manually incremented cache version for
ordinary deployments.

Because the release id is stamped into `sw.js`, every application release is a
new worker version. The browser's normal service-worker update check therefore
discovers it; no navigation-time cache rewriting is needed.

## What offline readiness means

An install is complete only when the worker has cached:

- `index.html` (and the scope root used as its navigation fallback),
- every JS/CSS/WASM asset referenced by the built document,
- `public/exercises/rudiments/manifest.json` and every built-in MIDI file it
  lists,
- `public/bridge.js` and every `audio/*.wav` sample it references.

The manifest and icons are cached best-effort: they are install metadata, not
practice functionality. Missing required assets reject the install explicitly,
so `navigator.serviceWorker.ready` never implies a library, notation, highway or
audio payload that is incomplete. The release document is written last; its
presence marks a complete release.

Offline practice covers the built-in exercise library, notation and highway
rendering, audio, MIDI input where the browser supports it, personal imports
already stored in IndexedDB, and local progress. User-imported MIDI files are
stored in IndexedDB, not fetched from the network.

## Update staging and activation

1. A new worker installs in the background and precaches its entire release
   into a new cache. The currently active release is never modified.
2. The new worker does **not** call `skipWaiting()`. It waits until every
   Rudiment page is closed, so an active practice session keeps its current
   assets and is never interrupted or switched mid-session.
3. The next launch activates the waiting release. Until then, the previous
   complete release continues to serve the app.
4. If downloading or caching any required asset fails, install rejects, the
   partial release cache is removed, and the previous release stays active. The
   browser retries the install on a later load once connectivity returns.

Navigation is network-first so an online launch always sees the deployed
document; offline it falls back to the active release's cached document.
Hashed shell assets and immutable practice media (MIDI, audio, icons) are
served cache-first, so a launch does not re-download the practice payload.
Unhashed code and JSON metadata prefer the network and fall back to the release
cache. Runtime network responses are not written into the release cache, so a
release can never be mixed with assets from another one.

## Cache cleanup

Activation runs only after no client is controlled by the previous worker, so
superseded releases are no longer needed. It deletes every other
`rudiment:<scope path>:release:*` cache and leaves caches from other scopes
alone. Installs also prune interrupted release caches that have no document,
which bounds accumulation from failed updates.

Cache maintenance never touches IndexedDB or localStorage: settings, profiles,
favourites, imports, practice history, learning-path progress and session
details survive updates. Clearing site data in the browser still removes them.

## Online resilience

- A cache read failure falls back to the network instead of failing the
  request.
- The fetch handler never discards a successful network response because a
  cache write failed; it does not write runtime responses to the release cache
  at all.
- If service workers are unavailable or blocked, Rudiment runs as an ordinary
  website with no PWA install or offline support.
- Range requests and the worker script itself bypass the cache.

## Platform notes and limitations

- Installation UI differs: Chrome/Edge desktop and Android use an install icon
  or menu entry; Safari on iOS/iPadOS/macOS uses Share → Add to Home Screen/Dock
  (iOS before 16.4 relies on the legacy Apple meta tags); Firefox on Android can
  add the site to the home screen. Desktop Firefox does not install PWAs in
  current releases, so it keeps using Rudiment as an ordinary website. Browsers
  without install support simply keep using the website.
- The standalone window, icon and name come from the manifest where supported;
  iOS uses the Apple touch icon and title.
- Service workers require HTTPS (or `localhost`). GitHub Pages provides HTTPS.
- Web MIDI is not available in every browser (notably Safari); where it is
  missing, keyboard/demo input still works offline.
- Audio still needs the first user interaction to unlock the browser's audio
  context, online or offline.
- The first visit (and any update) needs a connection. Offline mode covers an
  already-installed/cached copy.
- Cache Storage may be evicted by the browser if the device is critically short
  of space, and private/incognito windows may not persist an installed app.
- Cache isolation does not extend to other origin-scoped storage: IndexedDB and
  localStorage are still shared between production and preview deployments on
  `r0w4n.github.io`. That is a separate storage-isolation concern; do not
  enter personal data in a preview build on a profile that holds production
  practice data.
- Verification in CI is automated Chromium coverage plus the documented manual
  browser/device checks; a headless browser cannot establish a physical MIDI
  device, speaker latency or a real airplane-mode relaunch.

## Manual acceptance checklist

These remain owner-manual checks; automated Chromium coverage is not evidence
for them:

- [ ] Android Chrome: install, launch standalone, practise with audio, enable
      airplane mode, close and relaunch; library, notation/highway, audio,
      keyboard/demo MIDI input and saved progress work.
- [ ] iPad Safari: Add to Home Screen, launch, repeat the airplane-mode
      relaunch; icon/title present, Web MIDI unavailable as documented, audio
      and keyboard/demo input work offline.
- [ ] macOS Safari: Add to Dock, standalone presentation and offline relaunch.
- [ ] Desktop Chrome and Edge: install, standalone window, offline relaunch,
      and an update while a practice session is open (session not interrupted).
- [ ] Firefox where installation is supported (Android): home-screen shortcut
      and offline relaunch; desktop Firefox continues as an ordinary website.
- [ ] Hardware MIDI and audio on supported platforms: kit input, sound output
      and latency feel acceptable; this cannot be established by simulated MIDI
      or headless audio.
