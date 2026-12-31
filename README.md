# Rudiment — free online drum practice app

Rudiment is a free, browser-based drum practice app for drummers of every
level. It plays written-out drum exercises with a metronome, listens to what
you play on an electronic drum kit (or your computer keyboard), and grades the
timing and accuracy of every stroke — so you can build rudiments, coordination,
sticking and steady time with objective feedback.

**[Practise now in your browser →](https://r0w4n.github.io/Rudiment/)**

No installation, no account and no drum kit are required: the app opens
directly on a four-bar single paradiddle at 60 BPM, and you can try everything
with keyboard demo input before connecting any hardware. Everything runs
client-side in your browser.

![Rudiment's practice workspace on desktop: engraved paradiddle notation with R/L sticking above a transport bar with tempo, adaptive practice, start and timing-feedback controls](docs/screenshots/desktop-practice-view.png)

## What Rudiment gives you

- **123 built-in exercises** — the 40 PAS drum rudiments in a proven learning
  sequence, extra fundamentals such as singles, doubles and paradiddle
  variations, structured warm-up and coordination routines, and a ready-to-play
  startup paradiddle. Search, filter by difficulty, type, technique or
  instrument, and star favourites.
- **Your own exercises** — import standard MIDI drum files into a local
  library and practise them like any built-in exercise.
- **Real notation** — every exercise is engraved as percussion notation with
  sticking letters, or as a scrolling rhythm-game highway. Switch between the
  two.
- **Metronome and tempo controls** — adjustable BPM, count-in, click
  subdivision and volume. Tempo and volume change while you play; count-in and
  click changes apply on the next start or resume.
- **Practice and Performance modes** — loop selected bars for focused drilling,
  or run the full exercise once for a scored performance.
- **Adaptive practice** — optionally let Rudiment adjust the tempo as you work
  through an exercise, or use "Repeat bar until Good" to hold each bar until
  you play it cleanly.
- **Timing feedback and scoring** — every hit is graded Perfect, Good, Early or
  Late with on-screen colours, and each run ends with a score, star rating and
  timing statistics.
- **Local practice history** — results are saved on your device and summarised
  in the Statistics dialog, including total practice time.

## Quick start

### 1. Open the app

Visit **[https://r0w4n.github.io/Rudiment/](https://r0w4n.github.io/Rudiment/)** in
desktop Chrome. A short first-run screen lets you pick the notation or highway
display and (optionally) connect your kit; choose **Enter practice workspace**
to start. No account or sign-up is needed.

### 2. Try it with your keyboard first

You can start without any hardware. Starting a performance unlocks browser
audio, so press the start button (or <kbd>Space</kbd>) and play along with the
reference strokes:

- <kbd>J</kbd> — play a demo snare stroke in time with the score
- <kbd>Space</kbd> — start, pause and resume
- <kbd>R</kbd> — restart from the beginning (when not typing in a form field)

Every kit element has a demo key, so you can play fills and grooves without a
connected kit. Strike them in time with the score and they are scored just
like real hits:

- <kbd>K</kbd> — kick
- <kbd>J</kbd> — snare
- <kbd>T</kbd> / <kbd>Y</kbd> / <kbd>U</kbd> — high, mid and floor tom
  (left to right, like the toms on a kit)
- <kbd>H</kbd> — closed hi-hat · <kbd>O</kbd> — open hi-hat · <kbd>N</kbd> —
  hi-hat pedal
- <kbd>P</kbd> — ride · <kbd>C</kbd> — crash

Keyboard demo input is for trying Rudiment out; it is scored just like real
hits, but it is not a substitute for a connected kit.

### 3. Connect your electronic drum kit

Rudiment supports standard Web MIDI in the browser, so any electronic drum
module that sends MIDI notes over USB (or system-paired Bluetooth MIDI) can
drive it:

1. Connect the module to your computer with a USB MIDI cable, or pair it over
   Bluetooth MIDI in your operating system.
2. Open **Settings → MIDI connection setup…**, which returns you to the
   startup setup page (also offered during first-run onboarding). If your
   browser asks permission to use MIDI, allow it so Rudiment can see your kit.
3. Choose your module from the available inputs. Rudiment remembers your
   selection, restores it on your next visit, listens for device changes, and
   the explicit Connect control remains the first-use permission gesture and
   recovery path.
4. Or choose **Enter practice workspace** without MIDI and use the keyboard
   demo input.

### 4. Map your pads (MIDI Learn and calibration)

Kits vary in which notes their pads send. Rudiment ships a standards-based
General MIDI fallback and lets you map each drum independently with **Quick
MIDI Learn**: press **Learn** next to a drum (kick, snare, hi-hats, toms,
crash, ride), then hit that pad. Unchanged General MIDI notes remain available
as fallbacks, and learned mappings persist on your device.

If your hits feel consistently early or late, use the guided latency
calibration in the **Latency calibration** section of the startup MIDI setup
page (shown during first-run onboarding; reopen it from **Settings → MIDI
connection setup**).
Rudiment plays a four-beat
count-in, then twelve clicks at 80 BPM: your first two strikes are practice
and don't count, then ten beats are measured. Strike your snare (or press
<kbd>J</kbd>) on each click — the click is the timing reference. Rudiment
pairs each strike with the nearest unconsumed beat, rejects obvious outliers
and only offers an offset when at least seven measured beats are consistent;
you choose **Apply**, **Retry** or **Cancel** from the results screen. The
suggested offset is a practical alignment value for your current listening
setup (speakers or headphones) and MIDI input, not a hardware latency
measurement, so recalibrate when either changes; a manual offset is still
available.

### 5. Choose an exercise and start practising

Open the **Exercise library** (folder icon in the top bar) to browse the 123
built-in exercises and your imports. Search or filter by difficulty, type,
technique or instrument, select an exercise, then press **Start performance**
or <kbd>Space</kbd>. Rudiment counts in, plays the reference strokes with the
metronome, and grades your hits in real time.

Use the bar and loop controls to drill selected bars, and enable
**Settings → Practice repeats → Repeat bar until Good** to make Rudiment hold
each bar until every expected note is graded Perfect or Good with no extra or
wrong-drum hits. Failed attempts are discarded and successful bars are retained
in the final saved session; empty rest bars pass automatically when no hit is
played.

![The Exercise library dialog listing built-in exercises with difficulty, type and instrument metadata, search and filters, favourites and MIDI import](docs/screenshots/exercise-library.png)

### Learning paths

The **Learning Paths** button (next to the library icon in the top bar) offers
two curated progressions that reuse the same exercises and scoring as the
library: **Foundations → Advanced** (every fundamentals, groove and routine
exercise in a teaching order) and **PAS 40** (all 40 PAS rudiments in the
Vic Firth/John Wooton learning sequence). Opening a path highlights and scrolls
to the first exercise whose best-ever saved result has **fewer than three gold
stars**, and **Continue** loads it into the normal practice workspace without
starting playback.

A step counts as complete only when your best-ever saved performance of it
earned **three gold stars**. A 0-, 1- or 2-star result keeps the recommendation
on the same exercise, and a later weaker run never undoes an earlier three-star
completion. After a performance that started from a path, the results dialog
shows the path name, your refreshed best stars and path progress, and a
**Next exercise / Continue path** action; exercises opened from the Library
still update path progress automatically through their normal saved history.
There is no locked progression — you can replay or skip ahead freely, and a
fully completed path shows a completion state with a replay option. Progress
lives only in this browser's local storage alongside your performance history,
and imports that are not part of a built-in path never change path progress.

### 6. Read your feedback

Hits light up the notation as you play: **green** for Perfect, **light green**
for Good, **orange** for Early and **purple** for Late. Unplayed notes stay
neutral and unmatched extras flash red. At the end of a run you get a score out
of 100, up to three gold stars, and timing statistics including signed error,
mean absolute error and standard deviation — a consistent positive error means
you are rushing, a negative one that you are dragging. Sessions are saved
locally and summarised in the Statistics dialog, including total practice time.

Scoring defaults (adjustable in **Settings → Timing feedback**): hits within
±20 ms are Perfect (100 points), within ±60 ms are Good (95 points), and hits
up to ±100 ms are graded Early or Late (60 points); beyond the ±100 ms matching
window a note counts as missed. The session score is the mean across expected
notes; extra hits and wrong-drum hits score zero and each subtract a 50-point
penalty. See [docs/scoring-policy-v4.md](docs/scoring-policy-v4.md) for the
authoritative matching and scoring policy.

## Browser, device and hardware support

- **Desktop Chrome is the target platform**, because Web MIDI support varies
  by browser. Keyboard demo input works in modern Chromium browsers without
  any permission.
- Real electronic-drum input requires a browser with the Web MIDI API (Chrome
  or another Chromium browser on desktop) and a drum module that sends MIDI
  notes over USB or system-paired Bluetooth MIDI.
- Only a standards-based General MIDI note mapping is bundled. No
  manufacturer-specific mapping (for example Alesis) is claimed without
  physical verification; MIDI Learn is authoritative for unknown kits. See
  [TESTING.md](TESTING.md) for what has actually been verified and
  [PERFORMANCE.md](PERFORMANCE.md) for measured performance characteristics
  and hardware limitations.
- Import fidelity limits: the MIDI importer supports PPQ SMF 0/1 files with
  tempo/time-signature metadata, ordinary percussion tracks, onset-derived
  quarter/eighth/sixteenth and triplet values, R/L lyric events and short
  practice files. Raw note-gate duration is preserved as metadata but never
  mistaken for written rhythm; MIDI tempo maps drive playback and scoring.
  SMPTE timebases, dense polyphony and arbitrary notation remain outside the
  current scope.

## Your data stays on your device

Rudiment is fully client-side. All imports, settings, pad mappings and practice
sessions are stored in IndexedDB on your current device; there is no telemetry,
no upload path and no account. Practice history and favourites therefore stay
per-device and per-browser, and clearing site data clears them.

## Host your own copy

Rudiment is open source (MIT), and you can run, build and self-host it yourself.

### Prerequisites

- [Node.js](https://nodejs.org/) 22 and npm
- [Rust](https://rustup.rs/) 1.99.1 (pinned by `rust-toolchain.toml`) with the
  `wasm32-unknown-unknown` target
- [Trunk](https://trunkrs.dev/) 0.22.1 (the Rust/WASM build tool)

### Run it in development

```bash
git clone https://github.com/r0w4n/Rudiment.git
cd Rudiment
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.22.1 --locked
npm ci
npm run dev
```

Then open [http://127.0.0.1:5173](http://127.0.0.1:5173) in desktop Chrome.
The development server writes its disposable hot-reload build to `web/dist/`
and watches both Rust/Trunk inputs and the browser bridge; set `RUDIMENT_PORT`
to use a different port. `npm run hooks:install` opts a checkout into the
project's Git hooks (not required to run the app).

### Build for production

```bash
npm run build
```

The static release is written to `dist/` — plain HTML, JavaScript, WebAssembly
and asset files you can serve from any static file host, for example:

```bash
python3 -m http.server 8080 --directory dist
```

The repository's own deployment builds with a relative base
(`--public-url "./"`) so the app also works when hosted under a repository
subpath such as `https://yourname.github.io/Rudiment/`. `npm run build` uses
Trunk's default base; to host your build at a subpath, run Trunk directly with
a relative base:

```bash
cd web && trunk build index.html --release --locked=true --skip-version-check --dist ../dist --public-url "./"
```

### Deploy your fork to GitHub Pages

1. Fork the repository.
2. In your fork, set **Settings → Pages → Build and deployment → Source** to
   **GitHub Actions** (repository settings cannot be changed by the deploy
   workflow itself).
3. Push to `main` (or run the Pages workflow manually). It tests and builds the
   app and deploys through the official GitHub Pages actions. No custom
   secrets are required, and the deployed URL is shown on the workflow's
   `github-pages` environment after a successful run.

### How it works, and where to dig deeper

Rudiment is a client-side Rust/WebAssembly application: the Leptos framework
drives the UI and practice state in `web/src`, the web-independent musical
domain (MIDI parsing, timing, instrument classification and scoring) lives in
`crates/core`, and `web/js/bridge.js` is a narrow browser adapter for Tone.js
audio, the Web MIDI API, VexFlow notation and IndexedDB. Tone.Transport is the
sole musical clock; scoring and the playhead share its timeline.

#### Core engine architecture and orchestration boundaries

**Target logical architecture (incremental refactoring).** The diagram
describes responsibility and data flow, not the current module layout or
direct function calls. Manual practice, performance and structured pathways
reuse the application and shared engines; adaptive learning is an optional
consumer, not a dependency of either engine.

```mermaid
flowchart TD
    User["Manual practice / performance"]
    Path["Structured learning pathways"]
    subgraph App["Rust application integration"]
        Runtime["Practice session coordination"]
        History["Saved canonical performance history"]
    end
    subgraph Learn["Adaptive learning controller (target)"]
        Session["Learning state and reusable mechanisms"]
        Policy["Independent Rust learning policy"]
        Session -->|"Evidence and context"| Policy
    end
    subgraph Core["Shared Rust musical capabilities"]
        Execution["Practice execution engine (target extraction)"]
        Score["Canonical scoring engine"]
        Precision["Practice-only precision mechanisms"]
    end
    subgraph Browser["Browser integration"]
        Input["MIDI / keyboard input integration"]
        Audio["Tone.js audio and transport adapter"]
        Clock["Tone.Transport: sole musical clock"]
        Display["Notation / highway and live feedback"]
        Clock --> Audio
    end
    User --> Runtime
    Path -->|"Exercise selection"| Runtime
    History -->|"Saved results"| Path
    Runtime -->|"Settled attempt evidence + actual conditions"| Session
    Policy -->|"Validated learning decisions via controller"| Runtime
    Runtime -->|"Selection, repeats, tempo, click, count-in choice"| Execution
    Execution -->|"Execution state and sequence"| Runtime
    Runtime -->|"Expected events, timestamped hits, event-time advancement"| Score
    Score -->|"Canonical results / settled evidence"| Runtime
    Runtime -->|"Canonical saved performance records"| History
    Runtime -->|"Practice tolerance and canonical hit evidence"| Precision
    Precision -->|"Bounded practice-only feedback"| Runtime
    Runtime -->|"Playback requests"| Audio
    Audio -->|"Transport timing / completion events"| Runtime
    Input -->|"Observed hits"| Runtime
    Runtime -->|"Presentation state and feedback"| Display
```

The arrows represent conceptual requests and data flow through authoritative
interfaces; they are not source dependencies. In particular, the learning
policy requests practice-only tolerance changes through the application
and precision ownership boundary, **not** changes to canonical scoring.
Persistence is an application concern using the existing IndexedDB adapter.

- **Scoring engine:** authoritative hit matching, canonical timing
  judgements, scores, performance ratings and settled evidence. It does not
  determine learner mastery or progression.
- **Practice execution engine:** independently configurable primitives for
  supported bar selection, sequencing, repetition, tempo, metronome
  subdivision and count-in. It owns platform-independent execution rules
  and state transitions; the application and browser adapter retain actual
  transport integration and audio scheduling. Count-in configuration is
  independent of whether a particular transition uses a count-in.
- **Adaptive learning controller and policy:** records comparable settled
  attempts and their actual practice conditions, maintains learning state
  and composes reusable learning mechanisms. Its independently editable Rust
  policy returns explicit decisions for the application to validate and apply
  through the appropriate interfaces. Playback completion alone is not
  scoring settlement.
- **Practice-only precision:** uses authoritative hit evidence, bounded
  tolerance and context safety caps to project practice feedback. Preserve
  canonical matching, scores, awards and history. During migration, only
  one authority may control practice tolerance per session.

**Implementation status and traceability**

| Responsibility      | Existing code / planned change                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Scoring             | [Core domain](crates/core/src/lib.rs), including `IncrementalScorer` and canonical results; [#360](https://github.com/r0w4n/Rudiment/issues/360) extracts the scorer into its own module ([PR #387](https://github.com/r0w4n/Rudiment/pull/387)).                                                                                                                                                      |
| Practice execution  | [Application coordination](web/src/main.rs) and [browser bridge](web/js/bridge.js); shared core extraction and integration are defined by [#356](https://github.com/r0w4n/Rudiment/issues/356), [#358](https://github.com/r0w4n/Rudiment/issues/358) and [#359](https://github.com/r0w4n/Rudiment/issues/359).                                                                                         |
| Precision           | [Existing precision mechanisms](crates/core/src/precision.rs); the application uses `project_judgement` for practice feedback and the existing tracker can autonomously adjust tolerance. Explicit ownership/hold and later policy-controlled progression are required by [#362](https://github.com/r0w4n/Rudiment/issues/362) and [#365](https://github.com/r0w4n/Rudiment/issues/365).               |
| Adaptive learning   | The Coach session uses the composable learning policy from [#357](https://github.com/r0w4n/Rudiment/issues/357) ([PR #386](https://github.com/r0w4n/Rudiment/pull/386)) for observation, state, mechanisms, policy and session integration. User-facing implementation proceeded through [#361](https://github.com/r0w4n/Rudiment/issues/361) to [#365](https://github.com/r0w4n/Rudiment/issues/365). |
| Structured pathways | [Learning pathways](web/src/learning_paths.rs) select exercises and evaluate saved performance history using canonical ratings; they do not implement a second scorer or transport.                                                                                                                                                                                                                    |

The agreed learning strategy is to observe ordinary practice, diagnose
persistent difficulty from comparable attempts, offer targeted help, repeat
a musically meaningful section under stable conditions, build confidence
and competence, then reintegrate and reassess in the original context.
Pattern/transition recognition and independent tempo, precision and
metronome support progression are incremental policy capabilities, not
responsibilities of the shared engines.

See [AGENTS.md](AGENTS.md#core-engine-architecture-and-orchestration-boundaries)
for the binding ownership and dependency contracts. Keep learning strategies
and parameters free to evolve through evidence and practical feedback.

Useful documentation:

- [AGENTS.md](AGENTS.md) — agent roles, merge authority and working agreements
- [QA.md](QA.md) — test commands, prerequisites and QA gates
- [TESTING.md](TESTING.md) — what is (and is not) verified, including hardware
- [PERFORMANCE.md](PERFORMANCE.md) — real-browser profiling and budgets
- [docs/exercise-catalogue.md](docs/exercise-catalogue.md) — the built-in
  exercise catalogue: composition, generation and validation
- [docs/scoring-policy-v4.md](docs/scoring-policy-v4.md) — scoring policy
- [docs/presentation-integration.md](docs/presentation-integration.md) — the
  renderer/presentation integration boundary
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) — bundled audio and library
  licences and attribution
- [DEPENDENCY_DECISIONS.md](DEPENDENCY_DECISIONS.md) — why each dependency was
  chosen

Contributions are welcome: fork the repository, make your change in a feature
branch, and open a pull request. Please keep licence terms in mind — the Rust
workspace is MIT-licensed (see the `license` field in
[Cargo.toml](Cargo.toml)), while the bundled audio recordings are dedicated to
the public domain (CC0) and are attributed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
