# Rudiment

Rudiment is a client-side drum practice app. It opens directly on a four-bar single paradiddle at 60 BPM with a one-bar count-in, engraved percussion notation, kick/snare/open/closed-hi-hat audio, keyboard demo input, deterministic scoring, and local practice history. Its MIDI library is the versioned canonical catalogue introduced in issue 116: 70 tracked exercises — 40 PAS rudiments (presented in the supplied Vic Firth/John Wooton learning sequence, with official PAS numbering and difficulty metadata preserved), 17 additional fundamentals, 12 structured routines (warm-ups and coordination pyramids) and the canonical startup paradiddle; 21 beginner, 24 intermediate and 25 advanced. Every exercise is a 60 BPM 4/4 arrangement described by `web/public/exercises/rudiments/manifest.json` (which records per-asset SHA-256 hashes, note counts, instrument maps and provenance) and validated by deterministic Rust tests (bars, meter, tempo, note counts, velocities, sticking and simultaneous kick/snare onsets). Every stroke carries explicit `R`/`L` sticking lyrics and foot strokes use `F`, which the parser keeps hand-labelled and foot-labelled respectively even on simultaneous onsets. The startup paradiddle and its selectable library entry share one canonical exercise identity, so history, high scores and favourites apply to the same exercise; personal imports stay content-hash-based. USB MIDI, MIDI-file import, MIDI Learn, calibration, looping and score following use the same canonical Rust exercise timeline.

## Run locally

Prerequisites: Rust 1.99.1 (pinned in `rust-toolchain.toml`), the `wasm32-unknown-unknown` target, Trunk 0.22.1, Node.js 22 and npm.

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
source "$HOME/.cargo/env"
npm ci
npm run hooks:install
npm run dev
```

Open [http://127.0.0.1:5173](http://127.0.0.1:5173) in desktop Chrome. Starting practice unlocks browser audio. No account, server, registration or MIDI device is required; press `J` for demo snare input. Space pauses/resumes and `R` restarts when focus is not in a form field.

Select the visual metronome above the score to adjust tempo, count-in and click
settings. The same saved controls are available in Settings. Tempo and volume
change during playback; count-in applies on the next start, while click
enablement, subdivision and timbre apply on the next start or resume.

Enable **Settings → Exercise → Repeat bar until Good** for focused practice. Rudiment then holds each bar until every expected note is graded Perfect or Good with no extra or wrong-drum hits. Failed attempts are discarded, the attempt counter advances, and successful bars are retained in the final saved session; empty rest bars pass automatically when no hit is played.

The development server writes its disposable hot-reload build to `web/dist/`; release builds continue to use the repository-level `dist/`. It watches both Rust/Trunk inputs and `web/js/bridge.js`, rebuilding the browser bridge before Trunk reloads the page. The watchers are restricted to source paths and use Trunk's post-build cooldown, preventing generated output from retriggering its own build.

## Build and test

```bash
source "$HOME/.cargo/env"
npm run qa:quick
npm run qa:unit
npm run qa:browser
```

The static release is written to `dist/`. `npm run build` and `npm run dev` deterministically regenerate the ignored bundled SMF files. `npm run spike:alphatab` rebuilds the ignored renderer-selection spike.

`npm run hooks:install` opts this checkout into the tracked hooks under `.githooks/`. Pre-commit selects fast shared checks from staged file types; pre-push runs the broader mandatory gate, with performance opt-in through `RUDIMENT_PRE_PUSH_PERF=1`. CI invokes the same `qa:*` entry points. See [QA.md](QA.md) for the full command matrix, prerequisites, reports, security model, accessibility limits, and performance-baseline policy.

## GitHub Pages

`.github/workflows/pages.yml` tests the application, builds one relocatable release for both Playwright and GitHub Pages, verifies the deployable app asset graph, and deploys through the official Pages actions after every push to `main` (or a manual workflow dispatch). The workflow uses the hosted runner's bundled Chrome and an integrity-checked prebuilt Trunk binary, avoiding a custom browser image and a source build of the deployment tool. Before the first deployment, set **Settings → Pages → Build and deployment → Source** to **GitHub Actions**; repository settings cannot be changed by the workflow's restricted `GITHUB_TOKEN`. No custom secrets are required. The deployed URL is shown on the workflow's `github-pages` environment after a successful run.

Dependency security is checked separately by `.github/workflows/security.yml` on lockfile changes and every Monday. RustSec audits Cargo dependencies and npm audits the JavaScript lockfile; CodeQL scans JavaScript/TypeScript and Rust; Dependabot monitors Cargo, npm and GitHub Actions weekly with grouped updates.

AI-generated pull requests support repeated, authorised review revisions on
the same branch with `/ai revise <feedback>` — or simply an ordinary
actionable comment. Failed CI checks on AI pull requests are remediated
automatically (bounded attempts per failure episode, escalation to a human);
each successful revision reruns Rudiment's existing checks and replaces the
isolated PR preview; merging and production deployment remain manual. See
[docs/ai-pr-previews.md](docs/ai-pr-previews.md) for the security model,
status comments, App configuration, remediation lifecycle, and retry
procedure.

## Architecture

- `crates/core`: web-independent Rust domain model, SMF normalisation with `midly`, instrument mapping, onset-grid and rhythmic-value inference, configurable per-note timing classification, one-to-one matching and Score v1 aggregation.
- `web/src`: Leptos state machine and accessible product UI. Rust/JS snapshots cross with `serde-wasm-bindgen`.
- `web/js/bridge.js`: narrow browser adapter for Tone.js/Web Audio, WEBMIDI.js, VexFlow and IndexedDB (`idb`). Tone.Transport is the sole musical scheduler; scoring and the requestAnimationFrame playhead share its explicitly bridged timeline.
- `web/public`: source-verified CC0 acoustic snare and metronome layers, versioned JSON prescriptions/profiles, and build-time generated MIDI fixtures and browser bundle.

The built-in MIDI exercises and their versioned manifest live under `web/public/exercises/rudiments`; the manifest is the authoritative catalogue (schema-versioned, with per-asset SHA-256 hashes) and is embedded by the app at build time, so the deployed assets, hashes and metadata are checked together by deterministic tests. Matching PNG/SVG reference engravings and provenance material live under `tests/fixtures/rudiment-reference`; those test-only references are not linked from the app or included in the deployed site. Automated Rust and browser tests decode each supplied PNG, derive its system structure, and compare that with the generated score alongside the manifest's note, sticking, accent, grace-note, tuplet, bar and tempo expectations. On failure, CI retains the reference and generated images together for visual review; no pixel-perfect identity is required.

## Built-in catalogue: generation and validation

The 70 canonical exercises are tracked assets, not regenerated build outputs: `scripts/generate-fixtures.mjs` generates only the disposable bundled SMF fixtures (the startup paradiddle used by the dev server, retired demo files and the performance workloads), while `web/public/exercises/rudiments/*.mid` and `manifest.json` are the authoritative catalogue. Rust unit tests assert every manifest entry resolves to its tracked asset, parses, and matches the manifest's tempo, meter, note count and SHA-256 hash; browser tests engrave all 70 entries and verify noteheads, systems, sticking and accent rendering against the manifest. Automated coverage therefore spans parser, engraving and catalogue structure — it does not replace physical iPad/Safari or electronic-kit verification, and no hardware testing is claimed here.

## Musical limitations

Notation and scoring are timing-driven: multiple-bounce rolls are represented by their individual MIDI note events, so closed/buzz roll quality, bounce count nuance and dynamics are not assessed — raw accent/ghost velocity metadata is preserved for future dynamics work. Simultaneous hand/foot strokes score independently per note. Import fidelity limits (SMPTE timebases, dense polyphony, arbitrary notation) are listed under Supported scope.

## Timing assessment

Scoring v2 uses calibrated Web MIDI timestamps against the musical transport clock. Hits within ±15 ms are Perfect; ±15–30 ms are Good; −30–90 ms are Early; +30–90 ms are Late; and notes outside ±90 ms are missed. The Perfect and Good boundaries are user-adjustable settings, while ±90 ms is the matching limit.

Each expected note contributes continuously: 100 points through the Perfect boundary, a linear 100→80 points across the Good band, then a linear 80→1 points through the Early/Late band. Misses contribute zero and extras contribute no points or penalty. The session score is the mean across expected notes, rounded to one decimal place; any non-Perfect result keeps the displayed score below 100%. Results also retain signed error, mean absolute error and standard deviation for timing-bias and consistency feedback.

All imports, settings, mappings and sessions remain in IndexedDB on the current device. Imported MIDI files are available in a local library, and session summaries can be reviewed in the Statistics dialog. There is no telemetry or upload path.

## Exercise library (issue 117)

The MIDI library is a single unified vertically scrolling list of built-in exercises and personal imports — the former six-per-page pagination, page state and page buttons are gone, as are the built-in/personal/favourites tabs: a compact source filter inside the filter panel narrows the unified list instead. The filter panel keeps a name/description search plus combinable difficulty, type, technique and instrument facets (derived from the built-in catalogue metadata; personal imports carry unknown facets and only match the "All" value), a favourites-only toggle that spans both catalogues, and a "Clear all" control, with live result counts and empty states. To prioritise the scrolling list, only the search field stays permanently visible next to a compact Filters toggle; the facet controls collapse behind it by default on every open, the toggle shows the number of active filters (for example "Filters (2)") even while collapsed, collapsing never resets selections, and the selections persist in local storage so reopening the library or reloading the page restores them. "Import MIDI" sits in the dialog header next to the close control, and the Current file panel is unchanged. Every exercise card shows a compact title, difficulty, type, instruments and an icon-only favourite star (vertically centred, inset from the card edge, 44px touch target, visible keyboard focus ring): starred exercises persist in IndexedDB (stable built-in IDs and import hashes, pruned when entries are deleted or retired) and never start playback. The catalogue keeps its grouped progression — fundamentals first, then PAS rudiments, the startup paradiddle and the routines — and the PAS block follows the supplied Vic Firth/John Wooton learning sequence recorded in the manifest (`pas_learning_order`) rather than PAS numerical order, with official PAS numbering and difficulty metadata preserved on each entry; the ordering is deterministic and stable, so filtering, search and favourites only hide entries and never reorder the survivors.

## Supported scope

Desktop Chrome is the hardware target because Web MIDI support varies by browser. Demo mode works in modern Chromium browsers without permission. Once MIDI permission has been granted, Rudiment selects a sole available input even if it differs from the last selected one. When several inputs are available, it restores the last selected input if available; otherwise, choose an input in Settings. It also listens for device changes; the explicit Connect control remains the first-use permission gesture and recovery path. The MIDI importer supports PPQ SMF 0/1, tempo/time-signature metadata, ordinary percussion tracks, onset-derived quarter/eighth/sixteenth and triplet values, R/L lyric events and short practice files. Raw note-gate duration is preserved as metadata but never mistaken for written rhythm. MIDI tempo maps drive playback and scoring, and imported files are saved in a browser-local IndexedDB library with the most recently selected import restored on startup. SMPTE timebases, dense polyphony and arbitrary notation remain outside this PoC.

Only the standards-based General MIDI fallback is bundled. No Alesis mapping is claimed without a physical verification; MIDI Learn is authoritative for unknown kits. See [TESTING.md](TESTING.md), [DEPENDENCY_DECISIONS.md](DEPENDENCY_DECISIONS.md) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Real-browser profiling, workload tiers, regression policy, current findings and hardware limitations are documented in [PERFORMANCE.md](PERFORMANCE.md). The fast suite is `npm run perf:fast`; release profiling is `npm run perf:full`.

The original MVP scope and acceptance baseline are retained in [RUDIMENT_CODEX_POC_SPEC_V3.md](RUDIMENT_CODEX_POC_SPEC_V3.md). Where later implementation requirements differ—particularly scoring v2—the current behaviour documented in this README and the automated tests takes precedence.
