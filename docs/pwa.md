# Installable app and offline practice (PWA)

Rudiment ships a web app manifest and a service worker, so the same static build
can be installed from a supported browser and relaunched without a network
connection. No backend is involved.

## Files and build integration

- `web/manifest.json` is copied to the deployment root by Trunk. Its
  `start_url`, `scope` and `id` are relative (`./`), so an installed app stays
  under the GitHub Pages `/Rudiment/` subpath as well as at a domain root.
- `web/sw.js` is copied to the deployment root, which gives it scope over the
  whole app. It resolves every URL against `self.registration.scope`, so the
  same worker works at both locations.
- `web/public/icons/` holds the 192/512 px icons, maskable variants and the
  180 px Apple touch icon. `web/public/favicon.svg` remains the browser icon.
- `web/index.html` links the manifest and icons and registers `sw.js` after the
  load event. Registration failures (unsupported browser, insecure context,
  blocked service worker) are ignored so the app still works as a website.

## What is cached

One versioned Cache Storage bucket (`rudiment-assets-v<version>`) contains:

- the application shell: `index.html` plus every hashed JS/CSS/WASM asset that
  Trunk emits into it (discovered from the built HTML rather than hard-coded),
- the bundled exercise MIDI files listed by
  `public/exercises/rudiments/manifest.json`,
- the drum and metronome samples referenced by the built bridge bundle.

The exercise manifest and icons are cached as well. Built-in exercises,
notation/highway rendering, audio, MIDI input when the browser supports it, and
local progress (IndexedDB/localStorage) therefore keep working offline. Personal
MIDI imports already stored in IndexedDB are also available offline.

## Update strategy

- Navigation is network-first: when online, a new `index.html` is fetched and
  its referenced assets are cached before the cached shell is replaced, so a
  half-updated shell is never used offline. Offline navigation falls back to the
  last complete shell.
- Other same-origin assets use stale-while-revalidate, refreshing in the
  background.
- A new service worker does **not** call `skipWaiting()` on an update. It
  installs and waits until every Rudiment page is closed, so an active practice
  session is never interrupted or switched to new assets. The next launch uses
  the new version.
- Activation deletes only older `rudiment-assets-*` caches. IndexedDB and
  localStorage (settings, profiles, imports, sessions, practice time) are never
  touched, so saved progress survives updates.

To force a clean cache after changing the caching strategy itself, bump
`CACHE_VERSION` in `web/sw.js`. Ordinary app changes are picked up from the
built HTML and hashed asset names without a manual bump.

## Platform notes and limitations

- Installation UI differs: Chrome/Edge desktop and Android use an install icon
  or menu entry; Safari on iOS/iPadOS/macOS uses Share → Add to Home Screen/Dock
  (iOS before 16.4 relies on the legacy Apple meta tags); Firefox on Android
  can add the site to the home screen. Desktop Firefox does not install PWAs in
  current releases, so it keeps using Rudiment as an ordinary website.
  Browsers without install support simply keep using the website.
- The standalone window, icon and name come from the manifest where supported;
  iOS uses the Apple touch icon and title.
- Service workers require HTTPS (or `localhost`). GitHub Pages provides HTTPS.
- Web MIDI is not available in every browser (notably Safari); where it is
  missing, keyboard/demo input still works offline.
- Audio still needs the first user interaction to unlock the browser's audio
  context, online or offline.
- The first visit (and any update) needs a connection. Offline mode covers an
  already-installed/cached copy.
- Cache Storage may be evicted by the browser if the device is critically
  short of space, and private/incognito windows may not persist an installed
  app. Saved practice data can also be cleared by clearing site data.
- Verification in CI is automated Chromium coverage plus the documented manual
  browser/device checks; a headless browser cannot establish a physical MIDI
  device, speaker latency or a real airplane-mode relaunch.
