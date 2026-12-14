# Rudiment test guide

The reusable QA entry points, prerequisites, reporting format, hooks, CI mapping, and manual accessibility limitations are documented in [`QA.md`](QA.md). For normal development, start with `npm run qa:quick` and select the affected unit, browser, accessibility, security, or performance command; use `npm run qa:full` for cross-cutting/release-facing work.

## Automated checks

Run from the repository root after `npm ci` and loading Cargo into `PATH`:

```bash
npm run check
npm run test:e2e
npm run security
```

The legacy commands above remain available. New automation and hooks use the `qa:*` commands so failures, skips, durations, and artifact paths are reported consistently. The complete GitHub PR check and test inventory, including which checks are merge-gating and why, is in [`docs/pr-check-test-audit.md`](docs/pr-check-test-audit.md).

Rust tests cover SMF parsing, absolute tick conversion, metadata, lyric ambiguity, Note On velocity zero, instrument mapping, onset-derived quarter/eighth/sixteenth/triplet values, mixed subdivisions and rests, short-gate quarter-note imports, deterministic optimal one-to-one matching, exact timing boundaries, continuous piecewise scores, input offsets, score rounding, aggregate timing statistics, simultaneous and rapid hits, misses, duplicates, extras and wrong instruments. Browser tests cover the first-run workspace, bundled and file import, saved MIDI library restoration/deletion, readable non-scrolling results, two-hit result dismissal/start behavior, hit-to-start and statistics dialog behavior and persisted Perfect/Good/Early/Late/Miss totals, removed snare demo controls, score-integrated timing feedback, continuous playhead/pause/resume, rapid independent audio voices, keyboard lifecycle, local persistence, responsive layout (including Pixel 8 Pro portrait and landscape viewports), looping and simulated MIDI permission/device/message/reconnect states.

## Demo checklist (no hardware)

1. Open `http://127.0.0.1:5173` in Chrome. Confirm Single Paradiddle, 60 BPM, Demo input and “Hit your drum to start” are visible.
2. Start practice to unlock browser audio; confirm the count-in and exercise click sound.
3. Start. Confirm four accented count-in clicks at 60 BPM, then the playhead begins at bar 1 and follows the notation.
4. Press `J` for demo snare hits. Confirm signed Perfect/Good/Early/Late feedback, all five timing counts in the live strip, completion summary and Statistics dialog, and audible velocity-sensitive snare playback.
   Confirm Perfect notes turn green, Good notes light green, Early notes orange and Late notes purple; missed noteheads must keep their original colour and show no circle. Hit noteheads must change colour and their accessible labels must state the judgement and signed offset. Adjust the Perfect and Good thresholds in Settings and repeat.
5. Start with a drum hit or `J`; pause/resume with Space, then test Stop and Restart. A natural completion must save a real 0–100 result in a readable, non-scrolling modal without leaving the practice workspace. The first new hit should dismiss the results modal; a second hit should begin the next run.
6. Practise the same tempo/input twice; confirm the second result compares against the previous run. Reload and check that the history count remains.
7. Open MIDI library. Confirm the 13 built-in exercises are paginated and filterable by difficulty, contain no reference-image links, and load R/L sticking and accents through the same import callback. Import or drag `single-stroke-roll.mid` onto the score and try the ambiguous fixture to inspect its warning.
8. Open settings: preview all three click timbres, toggle the exercise click and app snare independently and change loops. On the startup MIDI setup page, run the guided calibration (four count-in beats, two practice strikes, ten measured beats) and Reset it.
9. Import `web/public/exercises/quarter-note-reference.mid`. Confirm eight quarter notes render even though each raw MIDI gate is only 110 ticks. Open the MIDI library, reload the saved file, reload the browser and verify it restores the last selected import; delete it from the library and confirm the prompt.

## Sampled metronome browser checklist

The visual metronome opens a contextual settings panel; its controls share the
saved values in Settings. Opening controls pauses playback; changed tempo and
click volume apply without automatically resuming it.
Count-in applies on the next start; subdivision, click timbre, and click
enablement apply on the next start or resume, following the existing transport
scheduling behavior.

1. In desktop Chrome, preview Warm woodblock, Crisp click and Cowbell. Confirm each uses its own recorded timbre and that its accent is stronger than its regular beat.
2. Start a 4/4 exercise with count-in. Confirm the first count-in beat and each bar downbeat are accented; regular beats remain even. Repeat with a non-4/4 exercise and with bar repetition enabled.
3. Open the metronome during practice, change tempo, explicitly resume, stop/restart and switch presets. Confirm accents remain attached to musical downbeats, there are no doubled/stuck clicks, and exercise/MIDI scoring is unchanged.
4. Repeat on iPad Safari. Start from a user gesture, background/restore Safari or lock/unlock the device, then resume practice from a user gesture. Confirm audio resumes without a second clock or a burst of late clicks. Recheck all three previews and accents.
5. Treat browser automation as scheduling/decoding evidence only. Physical iPad Safari listening, speaker differences and subjective audio quality require a real device and must not be reported as verified without that check.

## Range selection, practice time and fullscreen

- Click or tap individual bars, or focus a bar and use the arrow keys plus Enter/Space, to toggle them. Check the bar menu and highlight agree after resize, and that non-adjacent bars play in score order. No selection means the whole exercise. Changing bars or loop count during a run pauses and preserves its feedback until the user explicitly starts the new selection.
- Practice time counts transport playback rather than count-in or pauses. It is checkpointed every five seconds and on normal stop/backgrounding. An abrupt browser termination may lose the last uncheckpointed interval; durations of sessions recorded before this feature cannot be recovered.
- Test the top controls in ordinary browsing, actual browser fullscreen, and the MIDI Web full-page presentation on the relevant mobile/tablet devices. Check hit-testing and whether a host overlay intercepts the controls before changing stacking styles. The local automated Chrome fullscreen request returned `TypeError: not granted` in both headless and headed runs, so that regression test skips in this environment. MIDI Web itself was not available for reproduction; neither its cause nor a fullscreen fix has been established.

## Physical Chrome + USB drum-kit checklist

These steps require a real kit and must not be reported as passed from browser simulation:

1. Connect the module by USB and open desktop Chrome. Choose Connect MIDI drums and grant MIDI permission.
2. Verify the real manufacturer/name appears, select the intended port, and expand diagnostics. Strike multiple pads and confirm timestamp, Note On/Off, channel, velocity and raw data are credible. CC and velocity-zero Note On traffic must not sound or score hits.
3. Learn kick, snare, closed hi-hat and open hi-hat, strike each pad, reconnect the module, and verify the learned note/channel mappings persist for that input. Reload with permission already granted and verify the sole input reconnects without pressing Connect, even if a different input was last selected. With multiple inputs, verify the last selected available input reconnects. Confirm an unverified device name never silently selects a vendor mapping.
4. Import a kit exercise and start a run. Confirm each pad scores only its corresponding target, simultaneous kick/snare strikes both match, note 44 satisfies a closed-hi-hat target, and open/closed hats remain distinct. Confirm a wrong drum near a target shows wrong-instrument feedback and never satisfies it.
5. With app monitoring enabled, hold an open hi-hat sound and strike the closed hi-hat. Confirm the hat chokes without cutting off a simultaneous kick or snare. Automated Web MIDI and Web Audio checks cannot establish physical pad mapping, USB/driver latency, speaker latency, or the subjective quality of the generated kick/hi-hat sounds.
6. Play fast strokes with app drum monitoring enabled and confirm every strike sounds without intermittent gaps; repeat with the module sound disabled to isolate app monitoring. Then turn app monitoring off when listening to the module to confirm there is no doubled sound.
7. Disconnect during count-in/running: the run should pause with a reconnect message. Reconnect and confirm the saved port/profile is restored.
8. Run the guided calibration against audible clicks on a real kit: confirm the four-beat count-in, that the two practice strikes never affect the suggested offset, and that a consistent ten-beat run offers an Apply/Retry/Cancel results screen. Move the manual offset in both directions and confirm signed timing feedback changes consistently. Cancel or an inconsistent run must leave the previous offset untouched.
9. On a Pixel 8 Pro, verify the MIDI connection control is visible in portrait before connecting. Connect and confirm the first and subsequent strikes are audible with app monitoring enabled. Rotate to landscape and verify the header, complete four-bar score, feedback and transport remain visible without page scrolling; rotate back and repeat a short run.

## Desktop Safari keyboard checklist (issue 212)

Automated keyboard coverage for the practice Space shortcut runs on desktop Chrome, and on Playwright WebKit — Safari's engine — whenever a WebKit build is installed: `playwright.config.ts` registers a `desktop-webkit` project that repeats the transport and accessibility keyboard suites, but only when a Playwright WebKit browser is present, so environments with only runner Chrome (including CI) are unaffected. This matters because Safari leaves focus on `body` after a mouse click on a button instead of focusing the button, so its pointer-focus behaviour differs from Chrome even where the code path is shared. Headless WebKit on Linux is engine-level evidence, not Safari on macOS, and may not be claimed as Safari verification; the manual desktop-Safari pass below remains.

1. Open an exercise in desktop Safari. Click an ordinary practice control (for example the Adaptive toggle, the metronome trigger or the loop/bar popover trigger) and then press Space while idle. Confirm the practice shortcut runs — Start begins a run and the primary action becomes Pause — instead of the clicked control being activated a second time, that a single Space press performs only that one action, that holding Space does not repeat it, and that the page does not scroll.
2. Tab to a control. Confirm the visible focus indicator is shown and that both Space and Enter activate the focused control natively, without also starting practice.
3. Start a run, click Pause, and press Space to confirm Space-resume still works. While running or paused, clicking an ordinary control and pressing Space natively re-activates that control by design: the practice Space action only takes precedence when idle or complete. Confirm that documented behaviour holds.
4. Confirm Space still types in the exercise search field and other text inputs, that the Statistics, Settings, MIDI library, learning paths and delete-confirmation dialogs keep their keyboard behaviour, and that existing shortcuts (demo `J` hits), MIDI input and mouse/touch interactions are unchanged.

## iPad Safari screen wake-lock checklist (issue 244)

Automated coverage for the Screen Wake Lock lifecycle runs in the `wake-lock.spec.ts` Chromium suite: acquisition while the exercise view is open, hold across start/pause phases, release on entering the library, reacquisition on re-entry and on returning to the foreground after backgrounding, no retry loop after a platform-initiated release, a denied lock that produces no unhandled errors and no own retries, and an unsupported browser that never touches the API. These tests stub `navigator.wakeLock`; they cannot establish device auto-lock behaviour, so the manual iPadOS checks below remain.

1. On iPad Safari (HTTPS deployment or localhost) with Auto-Lock enabled at its shortest setting, open an exercise and leave it idle without touching the screen for longer than the configured timeout. Confirm the display stays awake while the exercise view is open, including while idle before starting, during count-in, during playback with MIDI drums, and while paused between attempts.
2. Open the MIDI library over an open exercise, wait past the auto-lock timeout, and confirm the display may now dim and lock as usual. Close the library (or load an exercise from it) and confirm the wake lock is reacquired for the returned workspace without reloading.
3. While an exercise is open, switch to another app or the home screen and return. Confirm practice state is unaffected (existing visibility policy) and the wake lock is reacquired, so the display stays awake again afterwards. Retry once with the app installed to the home screen as a web app.
4. Work through a session that includes a count-in, an adaptive retry/consolidation transition, a pathway step change and the results screen with retry. Confirm the display never dims at any of these transitions while the exercise remains open.
5. On a browser without the Screen Wake Lock API (for example iPad Firefox, if available), confirm practice, MIDI input and audio work normally with no console errors from the wake-lock code path.

## PWA install, offline and update checklist (issue 264)

Automated Chromium coverage lives in `tests/e2e/pwa.spec.ts` (part of
`qa:browser`): manifest and icon graph; a complete initial offline preparation;
closing and reopening offline; an exercise never opened before; a completed
practice session and its saved results after an offline relaunch; audio samples
readable through the worker; repository-subpath asset resolution; an update
waiting behind an active session while saved data survives; an interrupted
update keeping the previous release; missing required assets never reporting
offline-ready (with recovery); production/preview cache isolation; and normal
website operation when service workers are blocked. `tests/unit/service-worker.test.mjs`
covers the worker lifecycle directly: atomic release writes, required exercise
and audio failures, cache-write/read failures, release identity, cleanup and
scope isolation. See [`docs/pwa.md`](docs/pwa.md) for the caching/update design.

A real install prompt, standalone window chrome, a physical airplane-mode
toggle and browser-specific update activation cannot be automated here, so
check these manually on the browsers you support:

1. Chrome/Edge desktop: install from the address-bar install icon (or menu), launch from the app list/dock, and confirm the Rudiment name/icon and a standalone window without the address bar. Close it, reopen it, and confirm the practice workspace loads.
2. Chrome on Android: use "Add to Home screen"/Install, launch the installed app, practise one exercise with audio, then enable airplane mode, close and relaunch. Confirm the exercise library, notation/highway, audio, keyboard/demo MIDI input and saved progress still work.
3. Safari on iOS/iPadOS: Share → Add to Home Screen, launch, then repeat the airplane-mode relaunch. Confirm the icon/title, that Web MIDI is unavailable as documented, and that keyboard/demo input and audio still work offline.
4. Safari on macOS: File/Share → Add to Dock, launch, and confirm standalone presentation and offline relaunch.
5. Firefox: on Android use the home-screen shortcut; on desktop confirm the app still works as an ordinary website when no install UI is offered.
6. Update: with a cached app open (ideally mid-practice), deploy a new build. Confirm the active session is not interrupted. Close every Rudiment page, relaunch, and confirm the new assets load while settings, practice history and imports remain. Then go offline and relaunch again to confirm the updated shell is coherent.
7. Hardware MIDI/audio: on each supported platform confirm kit input, sound output and acceptable latency; simulated MIDI and headless audio are not hardware acceptance.

## Test status for this checkout

- Performed without hardware: production and repository-subpath builds, Rust suite, full Chromium suite, first-run layout, notation rendering, short-gate quarter-note import, sample decoding/independent voice allocation, count-in, moving playhead/autoscroll, per-note feedback, automatic result saving and reload persistence.
- Browser-simulated only: permission denied/no-device, prior-authorisation auto-connect, hotplug/reconnect, persisted device mapping, Note On/Off, velocity-zero and CC filtering, rapid 40-strike audio scheduling, and Pixel 8 Pro portrait/landscape sizing with zero page overflow. Simulation is implementation evidence, not hardware acceptance or subjective listening evidence.
- Awaiting physical hardware retest: every item in the physical checklist above, including Pixel 8 Pro USB-MIDI audio after permission, rotation behavior, subjective module latency and doubled-audio verification.
- WebKit engine coverage for issue 212 ran in this checkout: the `desktop-webkit` project (`playwright.config.ts`, registered whenever a Playwright WebKit build is installed, `npx playwright install webkit`) executed the transport-controls suite 7/7 (including both pointer-focused versus keyboard-focused Space regression tests) and the accessibility suite 12/12 on headless Linux WebKit 27.2, after provisioning the container's missing WebKit host libraries locally (no sudo in this environment) and routing WebAudio through ALSA's null device because the container has no sound hardware. This is engine-level evidence, not Safari on macOS: still awaiting the manual desktop-Safari keyboard checklist above, and CI provides only runner Chrome, so the WebKit project stays skipped in hosted CI.
- PWA/offline (issue 264): `pwa.spec.ts` passed on Chromium against the verified production build (9 tests: manifest/icons, complete offline preparation, offline relaunch, an unopened exercise, offline practice with saved results after relaunch, audio through the worker, repository-subpath deployment, a waiting update with the active session and saved data preserved, interrupted update retention, missing-asset readiness and recovery, production/preview isolation, and service workers blocked). `service-worker.test.mjs` passed (12 lifecycle tests). Full browser correctness (320 passed), accessibility (24 passed), quick, unit and fast performance absolute gates passed locally on macOS/arm64 Chrome. Real install prompts, standalone windows, airplane mode and physical MIDI/audio remain manual per the checklist above; a headless run does not accept them.
- Awaiting hosted deployment: GitHub Pages can only be confirmed after this checkout is pushed and its workflow is allowed to run. Local project-path asset verification is not a claim of a live deployment.
