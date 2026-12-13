# Runtime degradation investigation #348 — reproducible evidence

Companion to the [technical report](runtime-degradation-investigation-348.md) and [executive summary](runtime-degradation-investigation-348-summary.md). All records are software timings from headless Chrome, not physical audio/display latency. Values are rounded for readability; the generator writes full precision.

## Environment and revision

- Audited commit: `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca` (clean `origin/main` snapshot, separate worktree).
- Apple M4, 10 logical CPUs, 16 GiB RAM, macOS 26.6.2 (Darwin 25.6.0 arm64).
- Chrome 158.0.8127.109, headless, 1440×900; Playwright 1.65.0; Node 22.23.1; Rust 1.99.1; Trunk 0.22.1.
- Production build in `dist/` made with `npm run build` at the audited commit.
- Workload: `medium` fixture (30 bars, 120 BPM, subdivision 4, 480 onsets/loop), ∞ LOOPS, metronome on, count-in 0, simulated Web MIDI kit hitting every notated sixteenth with the requested instrument.

## Instrumentation and overhead accounting

The harness injects instrumentation before application scripts via Playwright `addInitScript`; production files are untouched. It records one passive `requestAnimationFrame` observer, one 100 ms `setInterval` delay probe, a Long Tasks observer, listener registration counts, audio buffer-source/gain creation and `ended` completion (through the `onended` property), WASM memory size, and the application's own opt-in bounded counters.

Checkpoint-only work is excluded from interval statistics because counters reset when read: forced GC and CDP metric reads, a 10 s transport regression, a 2 s reference-overlay sample, and the JSON snapshot. The app's own `animation_frame_interval_ms` distribution is reported beside the harness observer's distribution so instrumented pacing can be compared rather than assumed.

Unavailable in this environment and not estimated: compositor presented-pixel timestamps, GPU frame telemetry, physical MIDI/USB/driver/audio-output latency, real Safari, iPad, physical drum kit, and V8 GC pause events (not exposed to page content; retained heap after forced GC is used instead).

## Exact commands

All commands run from the investigation worktree.

```sh
npm ci
npm run build

# 60-minute continuous soak (checkpoints 0/15/30/45/60, delivery probes at the end)
RUDIMENT_COMMIT=$(git rev-parse HEAD) node tests/e2e/_diag348/soak.mjs \
  --mode soak --minutes 60 --out /private/var/.../rudiment-348/soak-full

# Lifecycle churn (exercise load/start/pause/resume/restart/stop, view and dialog
# transitions, simulated background/foreground, MIDI disconnect/reconnect)
node tests/e2e/_diag348/soak.mjs --mode churn --minutes 10 --out .../churn-full

# Contention comparisons (CPU throttling is the controlled variable; worker count
# is not treated as load)
node tests/e2e/_diag348/soak.mjs --mode soak --minutes 5 --cpu-throttle 4 ...
node tests/e2e/_diag348/soak.mjs --mode soak --minutes 5 --cpu-throttle 6 ...
node tests/e2e/_diag348/soak.mjs --mode soak --minutes 5 --concurrent-pages 4 ...

# Fixed cost (1 loop vs the 240-loop continuous chunk) and release on change
node tests/e2e/_diag348/soak.mjs --mode alloc ...
node tests/e2e/_diag348/soak.mjs --mode alloc --fixture dense ...

# Persisted-history size
node tests/e2e/_diag348/soak.mjs --mode history ...

# 15-minute repeat soak with signed hit-error collection
node tests/e2e/_diag348/soak.mjs --mode soak --minutes 15 --out .../soak-repeat15

# Native scorer scaling (temporary example, removed before commit)
cargo run -p rudiment-core --locked --release --example _diag348_scale

# Summarise a record file
node tests/e2e/_diag348/summarize.mjs <records.jsonl>
```

## Execution ledger

| Run | Start (UTC) | End (UTC) | Duration | Outcome |
| --- | --- | --- | --- | --- |
| soak-full (60 min) | 2026-12-13T10:01:42.576Z | 2026-12-13T11:01:54.747Z | 60.2 min | completed, exit 0 |
| churn-full (100 cycles) | 2026-12-13T11:04:19.892Z | 2026-12-13T11:07:45.439Z | 3.4 min | completed, exit 0 |
| contention-throttle4 (5 min) | 2026-12-13T11:09:44.743Z | 2026-12-13T11:14:57.583Z | 5.2 min | completed, exit 0 |
| contention-throttle6 (5 min) | 2026-12-13T11:21:24.916Z | 2026-12-13T11:26:37.916Z | 5.2 min | completed, exit 0 |
| contention-4pages (5 min) | 2026-12-13T11:15:37.081Z | 2026-12-13T11:20:49.356Z | 5.2 min | completed, exit 0 |
| soak-repeat15 (15 min) | 2026-12-13T11:29:14.870Z | 2026-12-13T11:44:27.898Z | 15.2 min | completed, exit 0 |
| alloc-medium | n/a | n/a | n/a | completed, exit 0 |
| alloc-dense | n/a | n/a | n/a | completed, exit 0 |
| history | n/a | n/a | n/a | completed, exit 0 |
| build | 2026-12-13T09:45Z | 2026-12-13T09:46Z | 1.1 min | `npm run build` succeeded |

## Diagnostic generator source

Final harness revision. The 60-minute soak ran one revision earlier; the only difference is that signed hit-error collection (added for the repeat soak) was not present, so that field is absent from its records. No workload, checkpoint or resource metric differs. Temporary files under `tests/e2e/_diag348/` and `crates/core/examples/_diag348_scale.rs` are removed before the investigation commit.

```js
// Diagnostic harness for Rudiment issue #348.
// Isolated from production source: instrumentation is injected with
// Playwright addInitScript only. Not a committed test gate.
//
// Modes:
//   --mode soak       continuous playback + MIDI workload, checkpoints at 0/15/30/45/60 min
//   --mode churn      repeated exercise load / start / pause / resume / restart / stop
//   --mode contention CPU-throttled and concurrent-page comparison
//
// Usage (from the repository worktree):
//   node <this file> --mode soak --minutes 60 --out <evidence dir>

import { chromium } from 'playwright';
import { spawn } from 'node:child_process';
import { mkdir, writeFile, appendFile } from 'node:fs/promises';
import path from 'node:path';

const arg = (name, fallback) => {
  const index = process.argv.indexOf(name);
  return index >= 0 ? process.argv[index + 1] : fallback;
};
const mode = arg('--mode', 'soak');
const minutes = Number(arg('--minutes', mode === 'soak' ? 60 : 10));
const outDir = path.resolve(arg('--out', 'evidence-348'));
const port = Number(arg('--port', 4183));
const baseURL = `http://127.0.0.1:${port}`;
const fixture = arg('--fixture', 'medium');
const cpuThrottle = Number(arg('--cpu-throttle', 1));
const concurrentPages = Number(arg('--concurrent-pages', 1));

await mkdir(outDir, { recursive: true });
const recordsFile = path.join(outDir, `${mode}-records.jsonl`);
await writeFile(recordsFile, '');
const record = async entry => {
  await appendFile(recordsFile, `${JSON.stringify(entry)}\n`);
  if (entry.kind !== 'telemetry') console.log(JSON.stringify(entry));
};

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const percentile = (sorted, p) => {
  if (!sorted.length) return null;
  const index = (sorted.length - 1) * p;
  const low = Math.floor(index), high = Math.ceil(index);
  return sorted[low] + (sorted[high] - sorted[low]) * (index - low);
};
const summary = values => {
  const sorted = values.filter(Number.isFinite).sort((a, b) => a - b);
  return { n: sorted.length, p50: percentile(sorted, .5), p95: percentile(sorted, .95), p99: percentile(sorted, .99), max: sorted.length ? sorted.at(-1) : null, mean: sorted.length ? sorted.reduce((a, b) => a + b, 0) / sorted.length : null };
};

const server = spawn('python3', ['-m', 'http.server', String(port), '--bind', '127.0.0.1', '--directory', 'dist'], { stdio: 'ignore' });
async function waitForServer() {
  const deadline = Date.now() + 15000;
  while (Date.now() < deadline) {
    try { const response = await fetch(baseURL); if (response.ok) return; } catch {}
    await sleep(150);
  }
  throw new Error(`server did not start on ${baseURL}`);
}

const initScript = () => {
  localStorage.setItem('rudiment-onboarding-skipped', 'true');
  window.__RUDIMENT_PERF__ = true;
  const host = window.__diag348 = {
    startedAt: performance.now(),
    listeners: {},
    audio: { contexts: 0, seenContexts: new WeakSet(), bufferSources: 0, bufferSourceEnded: 0, gains: 0 },
    wasmMemories: [],
    // Bounded frame ring plus per-interval histogram.
    frames: new Float64Array(4096), frameIndex: 0, frameCount: 0,
    frameHistogram: new Uint32Array(256), frameSum: 0, frameN: 0, frameMax: 0,
    longTasks: [], longTaskTotalMs: 0, longTaskMaxMs: 0, longTaskN: 0,
    loopHistogram: new Uint32Array(128), loopN: 0, loopSum: 0, loopMax: 0,
    hits: { n: 0, lateSumMs: 0, lateMaxMs: 0, receiptMaxMs: 0, dispatched: 0 },
    judgementCounts: {},
    hitErrors: new Uint32Array(129), hitErrorN: 0, hitErrorSum: 0, hitErrorSumSq: 0, hitErrorMaxAbs: 0,
    errorEvents: [],
  };
  // Event-listener accounting (approximate: once/abort signals are not modelled).
  const add = EventTarget.prototype.addEventListener, remove = EventTarget.prototype.removeEventListener;
  EventTarget.prototype.addEventListener = function (type, ...rest) {
    const key = `${this === window ? 'window' : this === document ? 'document' : (this?.constructor?.name || 'EventTarget')}:${type}`;
    const entry = host.listeners[key] ??= { added: 0, removed: 0 };
    entry.added++;
    return add.call(this, type, ...rest);
  };
  EventTarget.prototype.removeEventListener = function (type, ...rest) {
    const key = `${this === window ? 'window' : this === document ? 'document' : (this?.constructor?.name || 'EventTarget')}:${type}`;
    const entry = host.listeners[key] ??= { added: 0, removed: 0 };
    entry.removed++;
    return remove.call(this, type, ...rest);
  };
  // Audio-node accounting without retaining nodes. The ended count wraps the
  // onended handler property instead of adding a listener, so the browser's
  // event-listener count is not inflated by the harness itself.
  const createSource = BaseAudioContext.prototype.createBufferSource;
  BaseAudioContext.prototype.createBufferSource = function () {
    if (!host.audio.seenContexts.has(this)) { host.audio.seenContexts.add(this); host.audio.contexts++; }
    const node = createSource.call(this);
    host.audio.bufferSources++;
    const descriptor = Object.getOwnPropertyDescriptor(AudioScheduledSourceNode.prototype, 'onended')
      ?? Object.getOwnPropertyDescriptor(AudioBufferSourceNode.prototype, 'onended');
    if (descriptor?.set && descriptor?.get) {
      Object.defineProperty(node, 'onended', {
        configurable: true,
        get() { return descriptor.get.call(this); },
        set(handler) {
          descriptor.set.call(this, function (event) { host.audio.bufferSourceEnded++; return handler?.call(this, event); });
        },
      });
    }
    return node;
  };
  const createGain = BaseAudioContext.prototype.createGain;
  BaseAudioContext.prototype.createGain = function () { host.audio.gains++; return createGain.call(this); };
  // WASM linear memory: capture exported memory from instantiation.
  for (const name of ['instantiate', 'instantiateStreaming']) {
    const original = WebAssembly[name];
    if (typeof original !== 'function') continue;
    WebAssembly[name] = async function (...args) {
      const result = await original.apply(this, args);
      const instance = result.instance ?? result;
      try { if (instance?.exports?.memory) host.wasmMemories[0] = instance.exports.memory; } catch {}
      return result;
    };
  }
  // Passive frame observer (one lightweight callback per frame).
  let previous = performance.now();
  const observeFrame = now => {
    const interval = now - previous; previous = now;
    host.frames[host.frameIndex] = interval; host.frameIndex = (host.frameIndex + 1) % host.frames.length; host.frameCount = Math.min(host.frameCount + 1, host.frames.length);
    const bucket = Math.min(255, Math.round(interval));
    host.frameHistogram[bucket]++; host.frameSum += interval; host.frameN++; if (interval > host.frameMax) host.frameMax = interval;
    requestAnimationFrame(observeFrame);
  };
  requestAnimationFrame(observeFrame);
  // Long tasks (bounded).
  try {
    new PerformanceObserver(list => {
      for (const entry of list.getEntries()) {
        host.longTasks.push({ t: entry.startTime, d: entry.duration });
        if (host.longTasks.length > 512) host.longTasks.shift();
        host.longTaskTotalMs += entry.duration; host.longTaskN++; if (entry.duration > host.longTaskMaxMs) host.longTaskMaxMs = entry.duration;
      }
    }).observe({ type: 'longtask', buffered: true });
  } catch {}
  // Event-loop delay at 100 ms cadence.
  let loopPrevious = performance.now();
  setInterval(() => {
    const now = performance.now(), delay = Math.max(0, now - loopPrevious - 100); loopPrevious = now;
    const bucket = Math.min(127, Math.round(delay));
    host.loopHistogram[bucket]++; host.loopN++; host.loopSum += delay; if (delay > host.loopMax) host.loopMax = delay;
  }, 100);
  // Cumulative judgement counters from the presentation DOM, plus the signed
  // millisecond error carried in each notehead's accessible label.
  new MutationObserver(records => {
    for (const entry of records) {
      const value = entry.target.getAttribute?.('data-judgement');
      if (value) host.judgementCounts[value] = (host.judgementCounts[value] ?? 0) + 1;
      if (entry.attributeName === 'aria-label') {
        const match = /([+-]?\d+(?:\.\d+)?) milliseconds/.exec(entry.target.getAttribute('aria-label') || '');
        if (match) {
          const error = Number(match[1]);
          const bucket = Math.max(-64, Math.min(64, Math.round(error))) + 64;
          host.hitErrors[bucket]++;
          host.hitErrorN++; host.hitErrorSum += error; host.hitErrorSumSq += error * error;
          host.hitErrorMaxAbs = Math.max(host.hitErrorMaxAbs, Math.abs(error));
        }
      }
    }
  }).observe(document, { subtree: true, attributes: true, attributeFilter: ['data-judgement', 'aria-label'] });
  // Fake Web MIDI kit.
  const input = {
    id: 'soak-kit', name: 'Soak Kit', manufacturer: 'Rudiment', type: 'input', state: 'connected', connection: 'open',
    onmidimessage: null, onstatechange: null,
    open: async () => input, close: async () => input,
    addEventListener: () => {}, removeEventListener: () => {},
    dispatch(data, timestamp = performance.now()) {
      const receipt = performance.now();
      host.hits.dispatched++;
      host.hits.receiptMaxMs = Math.max(host.hits.receiptMaxMs, receipt - timestamp);
      input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp });
      return receipt;
    },
  };
  const access = { inputs: new Map([[input.id, input]]), outputs: new Map(), sysexEnabled: false, onstatechange: null, addEventListener: () => {}, removeEventListener: () => {} };
  Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
  Object.defineProperty(navigator, 'permissions', { configurable: true, value: { query: async () => ({ state: 'granted', onchange: null }) } });
  window.__soakInput = input;
  window.__soakAccess = access;

  // Helpers called from the Node side.
  window.__diag348.snapshotInterval = () => {
    const histogramSummary = (histogram, n, sum, max) => {
      if (!n) return { n: 0, mean: null, p50: null, p95: null, p99: null, max: null };
      const at = p => { let seen = 0; for (let i = 0; i < histogram.length; i++) { seen += histogram[i]; if (seen >= n * p) return i; } return histogram.length - 1; };
      return { n, mean: sum / n, p50: at(.5), p95: at(.95), p99: at(.99), max };
    };
    const frames = histogramSummary(host.frameHistogram, host.frameN, host.frameSum, host.frameMax);
    const loopDelay = histogramSummary(host.loopHistogram, host.loopN, host.loopSum, host.loopMax);
    const result = {
      frames, loopDelay,
      longTasks: { n: host.longTaskN, totalMs: host.longTaskTotalMs, maxMs: host.longTaskMaxMs, recent: host.longTasks.slice(-32) },
      hits: { ...host.hits, lateMeanMs: host.hits.n ? host.hits.lateSumMs / host.hits.n : null },
      hitErrors: {
        n: host.hitErrorN,
        meanMs: host.hitErrorN ? host.hitErrorSum / host.hitErrorN : null,
        sdMs: host.hitErrorN ? Math.sqrt(Math.max(0, host.hitErrorSumSq / host.hitErrorN - (host.hitErrorSum / host.hitErrorN) ** 2)) : null,
        maxAbsMs: host.hitErrorMaxAbs,
        histogram: Array.from(host.hitErrors),
      },
      judgements: { ...host.judgementCounts },
      audio: { contexts: host.audio.contexts, bufferSources: host.audio.bufferSources, bufferSourceEnded: host.audio.bufferSourceEnded, activeBufferSources: host.audio.bufferSources - host.audio.bufferSourceEnded, gains: host.audio.gains },
      listeners: { ...host.listeners },
      wasmMemoryBytes: host.wasmMemories[0]?.buffer?.byteLength ?? null,
    };
    host.frameHistogram.fill(0); host.frameN = 0; host.frameSum = 0; host.frameMax = 0;
    host.loopHistogram.fill(0); host.loopN = 0; host.loopSum = 0; host.loopMax = 0;
    host.longTaskN = 0; host.longTaskTotalMs = 0; host.longTaskMaxMs = 0;
    host.hits = { n: 0, lateSumMs: 0, lateMaxMs: 0, receiptMaxMs: 0, dispatched: 0 };
    host.hitErrors.fill(0); host.hitErrorN = 0; host.hitErrorSum = 0; host.hitErrorSumSq = 0; host.hitErrorMaxAbs = 0;
    return result;
  };
  window.__diag348.cumulative = () => ({
    judgements: { ...host.judgementCounts },
    audio: { contexts: host.audio.contexts, bufferSources: host.audio.bufferSources, bufferSourceEnded: host.audio.bufferSourceEnded, activeBufferSources: host.audio.bufferSources - host.audio.bufferSourceEnded, gains: host.audio.gains },
    listeners: { ...host.listeners },
    wasmMemoryBytes: host.wasmMemories[0]?.buffer?.byteLength ?? null,
    errors: host.errorEvents.slice(-32),
  });
  window.__diag348.resetJudgements = () => { host.judgementCounts = {}; };
};

const browser = await chromium.launch({
  channel: 'chrome',
  headless: true,
  args: ['--enable-precise-memory-info', '--autoplay-policy=no-user-gesture-required', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'],
});

async function newContext() {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(initScript);
  return context;
}

async function loadApp(page) {
  await page.goto(baseURL, { waitUntil: 'networkidle' });
  await page.locator('.score-note').first().waitFor({ timeout: 30_000 });
}

async function loadFixture(page, id) {
  const manifest = JSON.parse(await (await import('node:fs/promises')).readFile('web/public/exercises/performance/manifest.json', 'utf8'));
  const fixtureInfo = manifest.fixtures[id];
  await page.evaluate(({ id, name }) => window.rudiment.loadBundledFromLibrary(`public/exercises/performance/${id}.mid`, name), { id, name: fixtureInfo.name });
  await page.waitForFunction(expected => document.querySelectorAll('.score-note').length === expected, fixtureInfo.bars * 4 * fixtureInfo.subdivision, { timeout: 120_000 });
  return fixtureInfo;
}

async function configurePractice(page, { infinite = true } = {}) {
  await page.locator('#metronome-popover .metronome-count-in select').evaluate(select => { select.value = '0'; select.dispatchEvent(new Event('change', { bubbles: true })); });
  if (infinite) {
    await page.locator('#loop-control-trigger').click();
    await page.getByRole('button', { name: '∞ LOOPS', exact: true }).click();
  }
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.getByRole('button', { name: /Pause/ }).waitFor({ timeout: 15_000 });
  await page.waitForFunction(() => window.rudiment.audioDiagnostics().activeRun, null, { timeout: 15_000 });
  await page.waitForFunction(() => window.rudiment.currentAudioBeat() > 0.05, null, { timeout: 15_000 });
  await page.waitForFunction(() => typeof window.__soakInput.onmidimessage === 'function', null, { timeout: 15_000 });
}

// Starts the in-page MIDI workload: one hit per notated 16th step, using the
// instrument the exercise asks for at that step.
async function startWorkload(page) {
  await page.evaluate(() => {
    const app = window.rudiment;
    const notes = [...document.querySelectorAll('.score-note')].map(note => ({
      step: Math.round(Number(note.getAttribute('data-beat')) * 4),
      midi: (note.getAttribute('data-midi-notes') || '38').split(',').map(Number),
    })).filter(note => Number.isFinite(note.step));
    const byStep = new Map();
    for (const note of notes) {
      const list = byStep.get(note.step) ?? [];
      for (const midi of note.midi) if (!list.includes(midi)) list.push(midi);
      byStep.set(note.step, list);
    }
    const host = window.__diag348;
    let maxStep = 0;
    for (const key of byStep.keys()) if (key > maxStep) maxStep = key;
    const exerciseSteps = maxStep + 1;
    let lastStep = -1, bpm = app.audioDiagnostics().transportBpm || 120, sinceBpm = 0;
    const tick = () => {
      const beat = app.currentAudioBeat();
      if (Number.isFinite(beat)) {
        const step = Math.floor(beat * 4 + 1e-6);
        if (step !== lastStep) {
          lastStep = step;
          if (++sinceBpm >= 400) { sinceBpm = 0; bpm = app.audioDiagnostics().transportBpm || bpm; }
          const at = performance.now();
          const lateMs = (beat * 4 - step) * 60000 / bpm / 4;
          const midi = byStep.get(step % exerciseSteps);
          if (midi) {
            host.hits.n++;
            host.hits.lateSumMs += lateMs;
            if (lateMs > host.hits.lateMaxMs) host.hits.lateMaxMs = lateMs;
            for (const note of midi) window.__soakInput.dispatch([0x99, note, 96], at);
          }
        }
      }
      window.__soakRaf = requestAnimationFrame(tick);
    };
    window.__soakRaf = requestAnimationFrame(tick);
  });
}

async function sampleClock(page, durationMs = 10000) {
  return page.evaluate(duration => new Promise(resolve => {
    const app = window.rudiment;
    const samples = [];
    const started = performance.now();
    const tick = () => {
      const beat = app.currentAudioBeat();
      if (Number.isFinite(beat)) samples.push({ t: performance.now(), beat, bpm: app.audioDiagnostics().transportBpm });
      if (performance.now() - started < duration) requestAnimationFrame(tick);
      else {
        let previous = samples[0], unwrapped = 0, points = [];
        for (const sample of samples) {
          if (previous && sample.beat < previous.beat - 1) unwrapped += Math.max(...samples.map(s => s.beat)); // loop wrap
          points.push({ t: sample.t, beat: unwrapped + sample.beat });
          previous = sample;
        }
        const n = points.length;
        if (n < 3) return resolve({ samples: n, fittedBpm: null, transportBpm: samples.at(-1)?.bpm ?? null });
        const meanT = points.reduce((sum, p) => sum + p.t, 0) / n, meanB = points.reduce((sum, p) => sum + p.beat, 0) / n;
        let num = 0, den = 0;
        for (const p of points) { num += (p.t - meanT) * (p.beat - meanB); den += (p.t - meanT) ** 2; }
        const beatsPerMs = den ? num / den : NaN;
        resolve({ samples: n, fittedBpm: beatsPerMs * 60000, transportBpm: samples.at(-1)?.bpm ?? null, firstBeat: points[0]?.beat, lastBeat: points.at(-1)?.beat });
      }
    };
    requestAnimationFrame(tick);
  }), durationMs);
}

async function sampleOutputClock(page) {
  // Enable the opt-in reference overlay for a short window only.
  await page.evaluate(() => { window.rudiment.resetPlayheadDebug?.(); window.rudiment.setDiagnostic('referenceOverlay', true); });
  await sleep(2000);
  const result = await page.evaluate(() => {
    const snapshot = window.rudiment.playheadDebugSnapshot();
    window.rudiment.setDiagnostic('referenceOverlay', false);
    const frames = snapshot.frames.slice(-120);
    const residual = frames.map(frame => frame.green_output_residual_ms).filter(Number.isFinite);
    const positionError = frames.map(frame => frame.position_error).filter(Number.isFinite);
    const callbackDelay = frames.map(frame => frame.green_callback_delay_ms).filter(Number.isFinite);
    return {
      source: frames.at(-1)?.green_output_source === 1 ? 'correlated' : 'fallback',
      residualMs: residual.at(-1) ?? null,
      positionErrorP95: positionError.length ? [...positionError].sort((a, b) => a - b)[Math.floor(positionError.length * .95)] : null,
      callbackDelayP95: callbackDelay.length ? [...callbackDelay].sort((a, b) => a - b)[Math.floor(callbackDelay.length * .95)] : null,
      frames: frames.length,
    };
  });
  return result;
}

async function checkpoint(page, cdp, label, extra = {}) {
  const interval = await page.evaluate(() => window.__diag348.snapshotInterval());
  const cumulative = await page.evaluate(() => window.__diag348.cumulative());
  // Retained heap: force GC first so the sample is retained, not sawtooth.
  await cdp.send('HeapProfiler.collectGarbage').catch(() => {});
  const heap = await cdp.send('Runtime.getHeapUsage');
  const metrics = await cdp.send('Performance.getMetrics');
  const domCounters = await cdp.send('Memory.getDOMCounters').catch(() => null);
  // WASM memories via queryObjects on WebAssembly.Memory.prototype.
  let wasmBytes = null;
  try {
    const { result } = await cdp.send('Runtime.evaluate', { expression: 'WebAssembly.Memory.prototype' });
    const objects = await cdp.send('Runtime.queryObjects', { prototypeObjectId: result.objectId });
    const { result: lengths } = await cdp.send('Runtime.callFunctionOn', {
      objectId: objects.objects.objectId,
      functionDeclaration: 'function(){return Array.from(this).map(m=>m.buffer.byteLength)}',
      returnByValue: true,
    });
    wasmBytes = lengths.value;
  } catch {}
  const app = await page.evaluate(() => {
    const diagnostics = window.rudiment.audioDiagnostics();
    const perf = window.rudiment.performanceDiagnostics();
    const summarize = values => {
      if (!values?.length) return { n: 0, p95: null, max: null };
      const sorted = [...values].sort((a, b) => a - b);
      return { n: sorted.length, p95: sorted[Math.floor(sorted.length * .95)], max: sorted.at(-1), mean: sorted.reduce((a, b) => a + b, 0) / sorted.length };
    };
    return {
      now: performance.now(),
      beat: window.rudiment.currentAudioBeat(),
      settledBeat: window.rudiment.settledAudioBeat(),
      audio: {
        state: diagnostics.state, contextState: diagnostics.contextState, activeRun: diagnostics.activeRun,
        currentBeat: diagnostics.currentBeat, transportBpm: diagnostics.transportBpm, transportTicks: diagnostics.transportTicks,
        activeVoices: diagnostics.activeVoices, scheduledVoices: diagnostics.scheduledVoices, openHatVoices: diagnostics.openHatVoices,
        continuationAdoptions: diagnostics.continuationAdoptions,
        clickSchedule: diagnostics.metronomeClickSchedule,
      },
      perf: Object.fromEntries(Object.entries(perf).map(([key, values]) => [key, summarize(values)])),
      playheadHud: window.rudiment.playheadHudSnapshot(),
      ui: {
        errorRow: document.querySelector('.error-row:not(.hidden)')?.textContent?.trim() ?? null,
        scoreNotes: document.querySelectorAll('.score-note').length,
        judgedNotes: document.querySelectorAll('.score-note[data-judgement]').length,
        unmatchedMarkers: document.querySelectorAll('.unmatched-hit-marker').length,
        svgNodes: document.querySelectorAll('#notation svg *').length,
        bodyNodes: document.getElementsByTagName('*').length,
        startButton: document.querySelector('.start-button')?.textContent?.trim() ?? null,
      },
      memory: performance.memory ? { used: performance.memory.usedJSHeapSize, total: performance.memory.totalJSHeapSize } : null,
    };
  });
  const clock = await sampleClock(page);
  const outputClock = await sampleOutputClock(page);
  const clickOffsets = (app.audio.clickSchedule ?? [])
    .map(click => click.performanceTime - click.beat * 60000 / (app.audio.transportBpm || 120))
    .filter(Number.isFinite);
  const clockOffset = clickOffsets.length
    ? { n: clickOffsets.length, mean: clickOffsets.reduce((a, b) => a + b, 0) / clickOffsets.length, min: Math.min(...clickOffsets), max: Math.max(...clickOffsets), spanMs: Math.max(...clickOffsets) - Math.min(...clickOffsets) }
    : null;
  const metricMap = Object.fromEntries(metrics.metrics.map(metric => [metric.name, metric.value]));
  const entry = {
    kind: 'checkpoint', label, wall: new Date().toISOString(), elapsedMin: extra.elapsedMin ?? null,
    heap: { used: heap.usedSize, total: heap.totalSize, embedderUsed: heap.embedderHeapUsedSize, backingStorage: heap.backingStorageSize },
    metrics: {
      Nodes: metricMap.Nodes, Documents: metricMap.Documents, JSEventListeners: metricMap.JSEventListeners,
      LayoutCount: metricMap.LayoutCount, RecalcStyleCount: metricMap.RecalcStyleCount,
      ScriptDurationMs: metricMap.ScriptDuration * 1000, TaskDurationMs: metricMap.TaskDuration * 1000,
      JSHeapUsedSize: metricMap.JSHeapUsedSize, JSHeapTotalSize: metricMap.JSHeapTotalSize,
    },
    domCounters,
    wasmMemoryBytes: wasmBytes,
    interval, cumulative, clock, clockOffset, outputClock, app,
    ...extra.extra,
  };
  await record(entry);
  return entry;
}

async function installErrorObserver(page) {
  await page.evaluate(() => {
    const host = window.__diag348;
    const row = document.querySelector('.error-row');
    if (!row) return;
    new MutationObserver(() => {
      const text = row.textContent?.trim();
      if (text && !row.classList.contains('hidden')) host.errorEvents.push({ t: performance.now(), text });
    }).observe(row, { subtree: true, childList: true, attributes: true, attributeFilter: ['class'] });
  });
}

async function deliveryProbe(page, label) {
  // Preserved event timestamp, deliberately delivered after the scorer
  // frontier has advanced (the #366 experiment). A rejection is the
  // documented fail-closed behaviour, not a fabricated failure.
  const before = await page.evaluate(() => document.querySelector('.error-row:not(.hidden)')?.textContent?.trim() ?? null);
  const dispatched = await page.evaluate(() => {
    const at = performance.now();
    window.__soakInput.dispatch([0x99, 38, 96], at - 150);
    return at;
  });
  await sleep(1500);
  const after = await page.evaluate(() => document.querySelector('.error-row:not(.hidden)')?.textContent?.trim() ?? null);
  return { kind: 'delivery-probe', label, dispatchedAt: dispatched, before, after, rejected: Boolean(after && after !== before) };
}

async function runSoak() {
  const context = await newContext();
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  await cdp.send('Performance.enable');
  if (cpuThrottle > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: cpuThrottle });
  await loadApp(page);
  const fixtureInfo = await loadFixture(page, fixture);
  await configurePractice(page, { infinite: true });
  await installErrorObserver(page);
  await startWorkload(page);
  const startedAt = Date.now();
  await record({ kind: 'start', mode, fixture, fixtureInfo, minutes, cpuThrottle, concurrentPages, wall: new Date().toISOString(), userAgent: await page.evaluate(() => navigator.userAgent), hardwareConcurrency: await page.evaluate(() => navigator.hardwareConcurrency), commit: process.env.RUDIMENT_COMMIT ?? null });
  // Additional concurrent load pages (contention mode) run the same workload.
  const extraPages = [];
  for (let index = 1; index < concurrentPages; index++) {
    const extraContext = await newContext();
    const extraPage = await extraContext.newPage();
    await loadApp(extraPage);
    await loadFixture(extraPage, fixture);
    await configurePractice(extraPage, { infinite: true });
    await startWorkload(extraPage);
    extraPages.push({ context: extraContext, page: extraPage });
  }
  const totalMs = minutes * 60000;
  let nextCheckpoint = 0;
  const checkpointMinutes = [];
  for (let minute = 0; minute <= minutes; minute += 15) if (minute <= minutes) checkpointMinutes.push(minute);
  if (checkpointMinutes.at(-1) !== minutes) checkpointMinutes.push(minutes);
  let nextTelemetry = Date.now() + 60000;
  while (Date.now() - startedAt < totalMs) {
    const elapsedMin = (Date.now() - startedAt) / 60000;
    if (nextCheckpoint < checkpointMinutes.length && elapsedMin >= checkpointMinutes[nextCheckpoint]) {
      const label = `${checkpointMinutes[nextCheckpoint]}m`;
      await checkpoint(page, cdp, label, { elapsedMin });
      nextCheckpoint++;
    } else if (Date.now() >= nextTelemetry) {
      nextTelemetry += 60000;
      const shot = await page.evaluate(() => ({
        now: performance.now(), beat: window.rudiment.currentAudioBeat(),
        heap: performance.memory?.usedJSHeapSize ?? null,
        audio: { activeVoices: window.rudiment.audioDiagnostics().activeVoices, scheduledVoices: window.rudiment.audioDiagnostics().scheduledVoices },
        errorRow: document.querySelector('.error-row:not(.hidden)')?.textContent?.trim() ?? null,
        hud: window.rudiment.playheadHudSnapshot(),
      }));
      await record({ kind: 'telemetry', elapsedMin, ...shot });
    }
    await sleep(1000);
  }
  // Final 60-minute checkpoint if not already taken.
  if (nextCheckpoint < checkpointMinutes.length) await checkpoint(page, cdp, `${checkpointMinutes[nextCheckpoint]}m`, { elapsedMin: (Date.now() - startedAt) / 60000 });
  const final = await page.evaluate(() => {
    const diagnostics = window.rudiment.audioDiagnostics();
    return {
      activeRun: diagnostics.activeRun, currentBeat: diagnostics.currentBeat,
      transportBpm: diagnostics.transportBpm, transportTicks: diagnostics.transportTicks,
      activeVoices: diagnostics.activeVoices, scheduledVoices: diagnostics.scheduledVoices,
      errorRow: document.querySelector('.error-row:not(.hidden)')?.textContent?.trim() ?? null,
    };
  });
  await record({ kind: 'end', wall: new Date().toISOString(), elapsedMin: (Date.now() - startedAt) / 60000, final });
  // Aged-page delivery probe (after all checkpoints, so it cannot end the soak).
  await record(await deliveryProbe(page, `aged-${Math.round((Date.now() - startedAt) / 60000)}m`));
  for (const extra of extraPages) await extra.context.close();
  await context.close();
  // Fresh-page control probe.
  const freshContext = await newContext();
  const freshPage = await freshContext.newPage();
  await loadApp(freshPage);
  await loadFixture(freshPage, fixture);
  await configurePractice(freshPage, { infinite: true });
  await sleep(2000);
  await record(await deliveryProbe(freshPage, 'fresh-control'));
  await freshContext.close();
}

async function runChurn() {
  const context = await newContext();
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  await cdp.send('Performance.enable');
  await loadApp(page);
  await loadFixture(page, 'small');
  await record({ kind: 'start', mode, cycles: minutes * 10, wall: new Date().toISOString(), userAgent: await page.evaluate(() => navigator.userAgent), hardwareConcurrency: await page.evaluate(() => navigator.hardwareConcurrency) });
  const cycles = minutes * 10;
  let failures = 0;
  for (let cycle = 0; cycle < cycles; cycle++) {
    const id = cycle % 2 === 0 ? 'small' : 'medium';
    try {
      await loadFixture(page, id);
      await configurePractice(page, { infinite: false });
      await page.evaluate(() => { for (let index = 0; index < 16; index++) window.__soakInput.dispatch([0x99, index % 2 ? 38 : 36, 96], performance.now() + index * 5); });
      if (cycle % 20 === 0) {
        // Simulated background/foreground transition through the page
        // lifecycle override; not a physical tab switch.
        await cdp.send('Page.setWebLifecycleState', { state: 'frozen' }).catch(() => {});
        await sleep(1000);
        await cdp.send('Page.setWebLifecycleState', { state: 'active' }).catch(() => {});
        await sleep(500);
        const beforeBeat = await page.evaluate(() => window.rudiment.currentAudioBeat());
        await sleep(400);
        const afterBeat = await page.evaluate(() => window.rudiment.currentAudioBeat());
        await record({ kind: 'churn-resume', cycle, beforeBeat, afterBeat, advanced: afterBeat > beforeBeat });
      }
      await page.getByRole('button', { name: /Pause/ }).click();
      await page.getByRole('button', { name: /Resume/ }).click();
      await page.getByRole('button', { name: /Restart/ }).click();
      await page.getByRole('button', { name: /Pause/ }).click();
      await page.getByRole('button', { name: /Restart/ }).click();
      await page.getByRole('button', { name: /Pause/ }).click();
      if (cycle % 5 === 0) {
        await page.locator('#view-toggle').click();
        await page.locator('#view-toggle').click();
      }
      if (cycle % 10 === 0) {
        await page.getByRole('button', { name: 'Open settings' }).click();
        await page.getByRole('button', { name: 'Close settings' }).first().click();
        await page.getByRole('button', { name: 'Stats' }).click();
        await page.keyboard.press('Escape');
      }
      if (cycle % 30 === 0) {
        const disconnected = await page.evaluate(() => {
          const access = window.__soakAccess, input = window.__soakInput;
          input.state = 'disconnected'; access.inputs.delete(input.id); access.onstatechange?.({ port: input });
          return { state: input.state, inputs: access.inputs.size };
        });
        await sleep(300);
        const reconnected = await page.evaluate(() => {
          const access = window.__soakAccess, input = window.__soakInput;
          input.state = 'connected'; access.inputs.set(input.id, input); access.onstatechange?.({ port: input });
          return { state: input.state, inputs: access.inputs.size };
        });
        await record({ kind: 'churn-midi', cycle, disconnected, reconnected });
      }
    } catch (error) {
      failures++;
      await record({ kind: 'churn-failure', cycle, error: String(error).split('\n')[0] });
      // Return to a usable idle state before the next cycle.
      await page.evaluate(() => window.rudiment?.stopAudio?.()).catch(() => {});
      await sleep(500);
    }
    if (cycle % 10 === 0) {
      // Normalise the measured state: stop the run and show the same fixture
      // at every checkpoint so heap/node/listener values are comparable.
      await page.evaluate(() => window.rudiment.stopAudio());
      await loadFixture(page, 'small');
      await sleep(500);
      await checkpoint(page, cdp, `churn-${cycle}`, { extra: { cycle, failures } });
    }
  }
  await checkpoint(page, cdp, 'churn-final', { extra: { cycle: cycles, failures } });
  await record({ kind: 'end', wall: new Date().toISOString(), cycles, failures });
  await context.close();
}

async function runAlloc() {
  // Fixed-cost and release comparison: 1 loop vs the 240-loop continuous
  // chunk, then an exercise change to release the run-scoped state.
  const results = [];
  for (const variant of ['single', 'continuous']) {
    const context = await newContext();
    const page = await context.newPage();
    const cdp = await context.newCDPSession(page);
    await cdp.send('Performance.enable');
    await loadApp(page);
    await loadFixture(page, fixture);
    await cdp.send('HeapProfiler.collectGarbage');
    const before = {
      heap: (await cdp.send('Runtime.getHeapUsage')).usedSize,
      wasm: await page.evaluate(() => window.__diag348.cumulative().wasmMemoryBytes),
    };
    const started = Date.now();
    if (variant === 'continuous') await configurePractice(page, { infinite: true });
    else {
      await page.locator('#loop-control-trigger').click();
      await page.getByRole('button', { name: '1 LOOP', exact: true }).click();
      await configurePractice(page, { infinite: false });
    }
    const startLatencyMs = Date.now() - started;
    await sleep(3000);
    await cdp.send('HeapProfiler.collectGarbage');
    const during = {
      heap: (await cdp.send('Runtime.getHeapUsage')).usedSize,
      wasm: await page.evaluate(() => window.__diag348.cumulative().wasmMemoryBytes),
      notes: await page.evaluate(() => document.querySelectorAll('.score-note').length),
    };
    // Changing the exercise stops the run and clears run-scoped state.
    await loadFixture(page, variant === 'continuous' ? 'small' : 'medium');
    await sleep(2000);
    await cdp.send('HeapProfiler.collectGarbage');
    const after = {
      heap: (await cdp.send('Runtime.getHeapUsage')).usedSize,
      wasm: await page.evaluate(() => window.__diag348.cumulative().wasmMemoryBytes),
    };
    results.push({ variant, startLatencyMs, before, during, after });
    await record({ kind: 'alloc', variant, startLatencyMs, before, during, after });
    await context.close();
  }
  await record({ kind: 'alloc-summary', results });
}

async function runHistory() {
  // Completes short runs and measures the persisted SessionRecord size so the
  // unbounded history store can be quantified per observed hit.
  const context = await newContext();
  const page = await context.newPage();
  await loadApp(page);
  await page.locator('#metronome-popover .metronome-count-in select').evaluate(select => { select.value = '0'; select.dispatchEvent(new Event('change', { bubbles: true })); });
  await page.locator('#loop-control-trigger').click();
  await page.getByRole('button', { name: '1 LOOP', exact: true }).click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await page.getByLabel('Close metronome settings').click();
  const read = () => page.evaluate(async () => { const items = await window.rudiment.loadSessions(); return { count: items.length, bytes: JSON.stringify(items).length, observed: items.map(item => item.observed?.length ?? 0) }; });
  const before = await read();
  for (let run = 0; run < 3; run++) {
    await loadFixture(page, 'small');
    await page.getByRole('button', { name: /Start practice/ }).click();
    await page.getByRole('button', { name: /Pause/ }).waitFor({ timeout: 15_000 });
    await page.waitForFunction(() => typeof window.__soakInput.onmidimessage === 'function', null, { timeout: 15_000 });
    await page.evaluate(() => {
      let index = 0;
      window.__historyTimer = setInterval(() => {
        const input = window.__soakInput;
        input.dispatch([0x99, 38, 96], performance.now());
        if (++index >= 64) clearInterval(window.__historyTimer);
      }, 62);
    });
    await page.getByRole('button', { name: 'Perform again' }).waitFor({ timeout: 30_000 });
    await page.evaluate(() => clearInterval(window.__historyTimer));
    await page.getByRole('button', { name: 'Back to score' }).click();
  }
  const after = await read();
  await record({
    kind: 'history',
    before, after,
    runs: after.count - before.count,
    bytesPerRun: (after.bytes - before.bytes) / Math.max(1, after.count - before.count),
    bytesPerObservedHit: (after.bytes - before.bytes) / Math.max(1, after.observed.reduce((a, b) => a + b, 0) - before.observed.reduce((a, b) => a + b, 0)),
    observedPerRun: (after.observed.reduce((a, b) => a + b, 0) - before.observed.reduce((a, b) => a + b, 0)) / Math.max(1, after.count - before.count),
  });
  await context.close();
}

try {
  await waitForServer();
  if (mode === 'soak') await runSoak();
  else if (mode === 'churn') await runChurn();
  else if (mode === 'alloc') await runAlloc();
  else if (mode === 'history') await runHistory();
  else throw new Error(`unknown mode ${mode}`);
} finally {
  await browser.close();
  server.kill('SIGTERM');
}
```

```rust
//! Temporary diagnostic for issue #348: scaling of the incremental scorer's
//! per-hit work with the number of expected notes (continuous-loop chunk) and
//! with the number of retained observed hits. Not production code; removed
//! before the investigation commit.

use rudiment_core::{
    ExpectedHit, IncrementalScorer, InputSource, Instrument, ObservedHit, ScoringConfig, paradiddle,
};
use std::time::Instant;

fn percentile(samples: &[f64], fraction: f64) -> f64 {
    if samples.is_empty() {
        return f64::NAN;
    }
    let sorted = {
        let mut values = samples.to_vec();
        values.sort_by(f64::total_cmp);
        values
    };
    sorted[((sorted.len() - 1) as f64 * fraction).ceil() as usize]
}

fn bench(expected_count: usize, observed_count: usize) {
    let template = paradiddle().hits[0].clone();
    let spacing_ms = 125.0;
    let expected = (0..expected_count)
        .map(|index| ExpectedHit {
            id: format!("e-{index}"),
            tick: index as u64,
            beat: index as f64 * spacing_ms / 1_000.0,
            notation_beat: index as f64 * spacing_ms / 1_000.0,
            ..template.clone()
        })
        .collect::<Vec<_>>();
    let mut scorer = IncrementalScorer::new(&expected, 120.0, 0.0, ScoringConfig::default(), &[]);
    let mut samples = Vec::with_capacity(observed_count);
    for index in 0..observed_count {
        let timestamp_ms = index as f64 * spacing_ms + 5.0;
        let hit = ObservedHit {
            timestamp_ms,
            instrument: Instrument::Snare,
            articulation: Default::default(),
            velocity: 100,
            source: InputSource::Midi,
            raw_note: Some(38),
            raw_channel: Some(9),
        };
        let start = Instant::now();
        scorer
            .advance_event_time((timestamp_ms - 32.0).max(0.0))
            .unwrap();
        scorer.observe(hit, timestamp_ms).unwrap();
        std::hint::black_box(scorer.take_feedback_update().unwrap());
        samples.push(start.elapsed().as_secs_f64() * 1_000.0);
    }
    let window = samples.len() / 10;
    let early = &samples[..window];
    let late = &samples[samples.len() - window..];
    println!(
        "expected={expected_count:>7} observed={observed_count:>6} early_p50_ms={:.4} early_p95_ms={:.4} late_p50_ms={:.4} late_p95_ms={:.4} overall_p95_ms={:.4} overall_max_ms={:.4}",
        percentile(early, 0.50),
        percentile(early, 0.95),
        percentile(late, 0.50),
        percentile(late, 0.95),
        percentile(&samples, 0.95),
        percentile(&samples, 1.0),
    );
}

fn main() {
    for expected in [480usize, 3_840, 115_200] {
        for observed in [2_000usize, 20_000] {
            bench(expected, observed);
        }
    }
}
```

## Raw records

Per-checkpoint projections retain every measured numeric field (heap, WASM, DOM/listener counters, frame/loop/task distributions, hit lateness and signed errors, judgements, audio counts, clock regression, metronome offset, output-clock residual, application performance summaries and UI/error state). The listener map is included for the first and last checkpoint of each run because it repeats unchanged; per-minute telemetry is summarised in the technical report. Delivery probes are included verbatim.

### soak-full (60 min)

```jsonl
{"label":"0m","elapsedMin":0.0001,"wall":"2026-12-13T10:01:54.719Z","heap":{"used":10946996,"total":11632640,"embedderUsed":12031352,"backingStorage":4174504},"wasmMemoryBytes":[53608448],"nodes":9460,"documents":2,"jsEventListeners":393,"layoutCount":41,"recalcStyleCount":50,"scriptDurationMs":340.44,"taskDurationMs":603.399,"domCounters":{"documents":2,"nodes":9461,"jsEventListeners":393},"frames":{"n":56,"mean":23.135714285501415,"p50":17,"p95":67,"p99":196,"max":195.59999998807908},"loopDelay":{"n":11,"mean":18.609090918844398,"p50":0,"p95":101,"p99":101,"max":101.40000003576279},"longTasks":{"n":3,"totalMs":373,"maxMs":154},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":0},"judgements":{},"audio":{"contexts":1,"bufferSources":5,"bufferSourceEnded":0,"activeBufferSources":5,"gains":9},"clock":{"samples":601,"fittedBpm":120.000534,"transportBpm":120},"clockOffset":{"n":1,"mean":1273.074,"min":1273.074,"max":1273.074,"spanMs":0},"outputClock":{"source":"correlated","residualMs":-11.051988674051216,"positionErrorP95":0.07578886174439958,"callbackDelayP95":3.2000000357620593,"frames":120},"appAudio":{"activeVoices":4,"scheduledVoices":0,"transportBpm":120,"transportTicks":112,"currentBeat":0.323,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":5,"p95":0.2,"max":0.2,"mean":0.06},"feedback_visible_mutations":{"n":5,"p95":6,"max":6,"mean":2.2},"feedback_geometry_fallbacks":{"n":5,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":5,"p95":0,"max":0,"mean":0},"score_update_ms":{"n":19,"p95":0.1,"max":0.1,"mean":0.0263},"notation_render_ms":{"n":2,"p95":144.9,"max":144.9,"mean":88.85},"metronome_pulse_arm_ms":{"n":1,"p95":0.4,"max":0.4,"mean":0.4},"metronome_lights_arm_ms":{"n":1,"p95":0.2,"max":0.2,"mean":0.2},"metronome_audio_scheduling_ms":{"n":1,"p95":0.6,"max":0.6,"mean":0.6},"animation_frame_interval_ms":{"n":15,"p95":87,"max":87,"mean":18.8},"metronome_visual_jitter_ms":{"n":1,"p95":0.726,"max":0.726,"mean":0.726},"audio_scheduling_ms":{"n":2,"p95":0.2,"max":0.2,"mean":0.2},"midi_callback_ms":{"n":2,"p95":2.3,"max":2.3,"mean":1.45}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":2,"unmatchedMarkers":0,"svgNodes":4776,"bodyNodes":6156,"startButton":"PauseHit your drum to start"},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":12,"removed":12},"IDBTransaction:error":{"added":12,"removed":12},"IDBTransaction:abort":{"added":12,"removed":12},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"WakeLockSentinel:release":{"added":1,"removed":0},"IDBRequest:success":{"added":12,"removed":12},"IDBRequest:error":{"added":12,"removed":12},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":2,"removed":0}}}
{"label":"15m","elapsedMin":15.0042,"wall":"2026-12-13T10:16:54.989Z","heap":{"used":11971064,"total":13205504,"embedderUsed":12527440,"backingStorage":4174302},"wasmMemoryBytes":[55508992],"nodes":9463,"documents":2,"jsEventListeners":473,"layoutCount":61726,"recalcStyleCount":93205,"scriptDurationMs":55839.068,"taskDurationMs":255252.31,"domCounters":{"documents":2,"nodes":9463,"jsEventListeners":473},"frames":{"n":54015,"mean":16.666925853929463,"p50":17,"p95":17,"p99":17,"max":66.70000000000005},"loopDelay":{"n":9002,"mean":0.7434903356968575,"p50":0,"p95":4,"p99":7,"max":21.899999976158142},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":7203,"lateMeanMs":8.622,"lateMaxMs":65.698,"receiptMaxMs":0.1,"dispatched":7203},"judgements":{"good":2,"late":2,"perfect":14402},"audio":{"contexts":1,"bufferSources":16211,"bufferSourceEnded":16178,"activeBufferSources":33,"gains":30621},"clock":{"samples":601,"fittedBpm":120.00047,"transportBpm":120},"clockOffset":{"n":64,"mean":1268.986,"min":1268.871,"max":1269.112,"spanMs":0.241},"outputClock":{"source":"correlated","residualMs":-4.664988662057112,"positionErrorP95":2.5961498915791026,"callbackDelayP95":3.300000000046566,"frames":120},"appAudio":{"activeVoices":30,"scheduledVoices":1,"transportBpm":120,"transportTicks":345819,"currentBeat":1800.875,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":3506,"p95":0.8,"max":1.2,"mean":0.4186},"feedback_visible_mutations":{"n":3506,"p95":5,"max":5,"mean":3.4569},"feedback_geometry_fallbacks":{"n":3506,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":3506,"p95":460,"max":480,"mean":240.9358},"score_update_ms":{"n":3859,"p95":0.4,"max":0.8,"mean":0.1224},"notation_render_ms":{"n":2,"p95":144.9,"max":144.9,"mean":88.85},"metronome_pulse_arm_ms":{"n":1802,"p95":0.1,"max":0.4,"mean":0.0159},"metronome_lights_arm_ms":{"n":1802,"p95":0.1,"max":0.2,"mean":0.0433},"metronome_audio_scheduling_ms":{"n":1802,"p95":0.4,"max":0.7,"mean":0.2357},"animation_frame_interval_ms":{"n":3855,"p95":18.4,"max":82.8,"mean":16.6793},"metronome_visual_jitter_ms":{"n":1801,"p95":8.2134,"max":9.7608,"mean":0.4655},"audio_scheduling_ms":{"n":3108,"p95":0.6,"max":0.9,"mean":0.3758},"midi_callback_ms":{"n":3108,"p95":2.2,"max":3.6,"mean":1.4799}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":4,"unmatchedMarkers":0,"svgNodes":4778,"bodyNodes":6158,"startButton":"PauseHit your drum to start"}}
{"label":"30m","elapsedMin":30.0087,"wall":"2026-12-13T10:31:55.314Z","heap":{"used":12218864,"total":13467648,"embedderUsed":12562808,"backingStorage":4174325},"wasmMemoryBytes":[58130432],"nodes":9465,"documents":2,"jsEventListeners":482,"layoutCount":123410,"recalcStyleCount":186244,"scriptDurationMs":115302.464,"taskDurationMs":534743.989,"domCounters":{"documents":2,"nodes":9465,"jsEventListeners":482},"frames":{"n":54015,"mean":16.666924002591873,"p50":17,"p95":17,"p99":17,"max":66.59999999997672},"loopDelay":{"n":9003,"mean":0.6713651003975822,"p50":0,"p95":4,"p99":7,"max":12.300000011920929},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":7202,"lateMeanMs":8.655,"lateMaxMs":59.64,"receiptMaxMs":0.1,"dispatched":7202},"judgements":{"good":4,"late":2,"perfect":28804},"audio":{"contexts":1,"bufferSources":32416,"bufferSourceEnded":32382,"activeBufferSources":34,"gains":61230},"clock":{"samples":601,"fittedBpm":120.00055,"transportBpm":120},"clockOffset":{"n":64,"mean":1264.817,"min":1264.66,"max":1264.953,"spanMs":0.293},"outputClock":{"source":"correlated","residualMs":-6.067988685799719,"positionErrorP95":5.1215080109922155,"callbackDelayP95":3.600000023841858,"frames":120},"appAudio":{"activeVoices":30,"scheduledVoices":0,"transportBpm":120,"transportTicks":691544,"currentBeat":3601.526,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":4045,"p95":0.8,"max":1.2,"mean":0.4182},"feedback_visible_mutations":{"n":4045,"p95":5,"max":5,"mean":3.801},"feedback_geometry_fallbacks":{"n":4045,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":4045,"p95":458,"max":480,"mean":246.6252},"score_update_ms":{"n":3602,"p95":0.4,"max":0.9,"mean":0.125},"notation_render_ms":{"n":2,"p95":144.9,"max":144.9,"mean":88.85},"metronome_pulse_arm_ms":{"n":3602,"p95":0.1,"max":0.4,"mean":0.0154},"metronome_lights_arm_ms":{"n":3602,"p95":0.1,"max":0.2,"mean":0.0456},"metronome_audio_scheduling_ms":{"n":3602,"p95":0.4,"max":0.7,"mean":0.2449},"animation_frame_interval_ms":{"n":3598,"p95":18.5,"max":113.1,"mean":16.6959},"metronome_visual_jitter_ms":{"n":3602,"p95":8.2338,"max":10.141,"mean":0.5685},"audio_scheduling_ms":{"n":3143,"p95":0.6,"max":1.4,"mean":0.4144},"midi_callback_ms":{"n":3143,"p95":2.2,"max":3.5,"mean":1.7015}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":7,"unmatchedMarkers":0,"svgNodes":4781,"bodyNodes":6161,"startButton":"PauseHit your drum to start"}}
{"label":"45m","elapsedMin":45.013,"wall":"2026-12-13T10:46:55.538Z","heap":{"used":12072580,"total":12943360,"embedderUsed":12472424,"backingStorage":4174470},"wasmMemoryBytes":[62128128],"nodes":9467,"documents":2,"jsEventListeners":477,"layoutCount":185091,"recalcStyleCount":279415,"scriptDurationMs":170300.59,"taskDurationMs":793386.145,"domCounters":{"documents":2,"nodes":9468,"jsEventListeners":477},"frames":{"n":54012,"mean":16.667851588535875,"p50":17,"p95":17,"p99":17,"max":100},"loopDelay":{"n":9003,"mean":0.531367322133539,"p50":0,"p95":3,"p99":6,"max":16.399999976158142},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":7202,"lateMeanMs":8.366,"lateMaxMs":18.461,"receiptMaxMs":0.1,"dispatched":7202},"judgements":{"good":4,"late":2,"perfect":43208},"audio":{"contexts":1,"bufferSources":48620,"bufferSourceEnded":48588,"activeBufferSources":32,"gains":91838},"clock":{"samples":601,"fittedBpm":120.000366,"transportBpm":120},"clockOffset":{"n":64,"mean":1260.669,"min":1260.535,"max":1260.787,"spanMs":0.252},"outputClock":{"source":"correlated","residualMs":-5.972494354864466,"positionErrorP95":7.638183077491931,"callbackDelayP95":3.8000000356696546,"frames":120},"appAudio":{"activeVoices":29,"scheduledVoices":1,"transportBpm":120,"transportTicks":1037235,"currentBeat":5402.001,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":3582,"p95":0.8,"max":1.2,"mean":0.3714},"feedback_visible_mutations":{"n":3582,"p95":5,"max":5,"mean":4.2379},"feedback_geometry_fallbacks":{"n":3582,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":3582,"p95":459,"max":479,"mean":247.8917},"score_update_ms":{"n":3343,"p95":0.5,"max":1,"mean":0.1324},"notation_render_ms":{"n":2,"p95":144.9,"max":144.9,"mean":88.85},"metronome_pulse_arm_ms":{"n":3355,"p95":0.1,"max":0.4,"mean":0.0152},"metronome_lights_arm_ms":{"n":3355,"p95":0.1,"max":0.4,"mean":0.0469},"metronome_audio_scheduling_ms":{"n":3355,"p95":0.4,"max":0.6,"mean":0.2444},"animation_frame_interval_ms":{"n":3339,"p95":18.4,"max":91.7,"mean":16.6839},"metronome_visual_jitter_ms":{"n":3355,"p95":8.3341,"max":10.141,"mean":0.4879},"audio_scheduling_ms":{"n":3176,"p95":0.6,"max":1.5,"mean":0.3773},"midi_callback_ms":{"n":3176,"p95":2.3,"max":3.8,"mean":1.5441}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":8,"unmatchedMarkers":0,"svgNodes":4782,"bodyNodes":6162,"startButton":"PauseHit your drum to start"}}
{"label":"60m","elapsedMin":60.0003,"wall":"2026-12-13T11:01:54.741Z","heap":{"used":12057704,"total":13205504,"embedderUsed":12476424,"backingStorage":4174265},"wasmMemoryBytes":[62128128],"nodes":9461,"documents":2,"jsEventListeners":479,"layoutCount":246701,"recalcStyleCount":372740,"scriptDurationMs":226185.921,"taskDurationMs":1040440.348,"domCounters":{"documents":2,"nodes":9461,"jsEventListeners":479},"frames":{"n":53950,"mean":16.66785356811863,"p50":17,"p95":17,"p99":17,"max":66.6999999997206},"loopDelay":{"n":8992,"mean":0.6373887901124793,"p50":0,"p95":4,"p99":7,"max":47.60000002384186},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":7194,"lateMeanMs":8.374,"lateMaxMs":25.624,"receiptMaxMs":0.1,"dispatched":7194},"judgements":{"good":4,"late":2,"perfect":57596},"audio":{"contexts":1,"bufferSources":64807,"bufferSourceEnded":64772,"activeBufferSources":35,"gains":122413},"clock":{"samples":601,"fittedBpm":120.000577,"transportBpm":120},"clockOffset":{"n":64,"mean":1270.865,"min":1270.748,"max":1271.005,"spanMs":0.256},"outputClock":{"source":"correlated","residualMs":-8.667988650358893,"positionErrorP95":1.4651674999284978,"callbackDelayP95":4.000000023748726,"frames":120},"appAudio":{"activeVoices":29,"scheduledVoices":0,"transportBpm":120,"transportTicks":1382525,"currentBeat":7200.387,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":3782,"p95":0.7,"max":1.2,"mean":0.3646},"feedback_visible_mutations":{"n":3782,"p95":5,"max":5,"mean":3.4453},"feedback_geometry_fallbacks":{"n":3782,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":3782,"p95":458,"max":480,"mean":249.7485},"score_update_ms":{"n":4043,"p95":0.5,"max":1.1,"mean":0.1277},"notation_render_ms":{"n":2,"p95":144.9,"max":144.9,"mean":88.85},"metronome_pulse_arm_ms":{"n":3105,"p95":0.1,"max":0.3,"mean":0.0148},"metronome_lights_arm_ms":{"n":3105,"p95":0.1,"max":0.3,"mean":0.0422},"metronome_audio_scheduling_ms":{"n":3105,"p95":0.4,"max":0.7,"mean":0.2249},"animation_frame_interval_ms":{"n":4039,"p95":18.5,"max":86.2,"mean":16.682},"metronome_visual_jitter_ms":{"n":3105,"p95":8.0516,"max":10.0925,"mean":0.3424},"audio_scheduling_ms":{"n":3202,"p95":0.6,"max":1.3,"mean":0.3738},"midi_callback_ms":{"n":3202,"p95":2.3,"max":3.2,"mean":1.6106}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":2,"unmatchedMarkers":0,"svgNodes":4776,"bodyNodes":6156,"startButton":"PauseHit your drum to start"},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":133,"removed":133},"IDBTransaction:error":{"added":133,"removed":133},"IDBTransaction:abort":{"added":133,"removed":133},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"WakeLockSentinel:release":{"added":1,"removed":0},"IDBRequest:success":{"added":253,"removed":253},"IDBRequest:error":{"added":253,"removed":253},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":129606,"removed":129544}}}
{"kind":"delivery-probe","label":"aged-60m","dispatchedAt":3613494.5,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 3613344.500 ms arrived behind the confirmed scoring frontier at 3613447.400 ms","rejected":true}
{"kind":"delivery-probe","label":"fresh-control","dispatchedAt":3147.7999999523163,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 2997.800 ms arrived behind the confirmed scoring frontier at 3093.500 ms","rejected":true}
```

### churn-full (100 cycles)

```jsonl
{"label":"churn-0","elapsedMin":null,"wall":"2026-12-13T11:04:35.794Z","heap":{"used":7725172,"total":9535488,"embedderUsed":4554408,"backingStorage":4172108},"wasmMemoryBytes":[2293760],"nodes":4346,"documents":2,"jsEventListeners":332,"layoutCount":240,"recalcStyleCount":339,"scriptDurationMs":329.224,"taskDurationMs":877.319,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":332},"frames":{"n":267,"mean":17.494756554441057,"p50":17,"p95":17,"p99":17,"max":187.9000000357628},"loopDelay":{"n":45,"mean":2.5977777785725062,"p50":0,"p95":3,"p99":98,"max":97.89999997615814},"longTasks":{"n":2,"totalMs":194,"maxMs":128},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":16},"judgements":{"late":3,"extra":6,"missed":21,"expected":198},"audio":{"contexts":1,"bufferSources":34,"bufferSourceEnded":30,"activeBufferSources":4,"gains":62},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":6,"mean":1850.924,"min":1080.148,"max":3361.566,"spanMs":2281.418},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":0,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":19,"p95":0.6,"max":0.6,"mean":0.2158},"feedback_visible_mutations":{"n":19,"p95":5,"max":5,"mean":1.7368},"feedback_geometry_fallbacks":{"n":19,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":19,"p95":7,"max":7,"mean":1.6316},"score_update_ms":{"n":149,"p95":0.2,"max":0.2,"mean":0.0644},"notation_render_ms":{"n":4,"p95":31.8,"max":31.8,"mean":25.125},"metronome_pulse_arm_ms":{"n":6,"p95":0.3,"max":0.3,"mean":0.1667},"metronome_lights_arm_ms":{"n":6,"p95":0.2,"max":0.2,"mean":0.0667},"metronome_audio_scheduling_ms":{"n":6,"p95":0.6,"max":0.6,"mean":0.3},"animation_frame_interval_ms":{"n":135,"p95":17.6,"max":18.1,"mean":16.5296},"metronome_visual_jitter_ms":{"n":3,"p95":-1.372,"max":-1.372,"mean":-1.865},"midi_callback_ms":{"n":16,"p95":1.9,"max":1.9,"mean":0.2875},"audio_scheduling_ms":{"n":8,"p95":0.2,"max":0.2,"mean":0.125},"highway_render_ms":{"n":8,"p95":0.9,"max":0.9,"mean":0.275}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":1,"meanMs":75,"sdMs":0,"maxAbsMs":75},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":23,"removed":23},"IDBTransaction:error":{"added":23,"removed":23},"IDBTransaction:abort":{"added":23,"removed":23},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":208,"removed":1},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":33,"removed":12},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":3,"removed":1},"HTMLElement:click":{"added":4,"removed":1},"HTMLElement:keydown":{"added":5,"removed":1},"SVGRectElement:keydown":{"added":32,"removed":0},"SVGSVGElement:click":{"added":8,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":4,"removed":0},"HTMLElement:dragleave":{"added":4,"removed":0},"HTMLElement:drop":{"added":4,"removed":0},"IDBRequest:success":{"added":29,"removed":29},"IDBRequest:error":{"added":29,"removed":29},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":60,"removed":60}}}
{"label":"churn-10","elapsedMin":null,"wall":"2026-12-13T11:04:54.027Z","heap":{"used":8666984,"total":10059776,"embedderUsed":4777704,"backingStorage":4172156},"wasmMemoryBytes":[3276800],"nodes":4346,"documents":2,"jsEventListeners":404,"layoutCount":756,"recalcStyleCount":1036,"scriptDurationMs":1109.938,"taskDurationMs":2782.937,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":404},"frames":{"n":1066,"mean":17.10384615384616,"p50":17,"p95":17,"p99":17,"max":150},"loopDelay":{"n":182,"mean":2.0703296687576795,"p50":0,"p95":5,"p99":57,"max":142.0999999642372},"longTasks":{"n":5,"totalMs":602,"maxMs":152},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":15,"extra":6,"missed":21,"expected":594,"good":18,"perfect":15},"audio":{"contexts":1,"bufferSources":314,"bufferSourceEnded":286,"activeBufferSources":28,"gains":582},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":46,"mean":17202.083,"min":1080.148,"max":21960.569,"spanMs":20880.421},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":24,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":85,"p95":0.5,"max":0.6,"mean":0.0859},"feedback_visible_mutations":{"n":85,"p95":10,"max":10,"mean":1.2706},"feedback_geometry_fallbacks":{"n":85,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":85,"p95":3,"max":7,"mean":0.4824},"score_update_ms":{"n":445,"p95":0.1,"max":0.2,"mean":0.0348},"notation_render_ms":{"n":15,"p95":142.4,"max":142.4,"mean":52.3533},"metronome_pulse_arm_ms":{"n":46,"p95":0.2,"max":0.3,"mean":0.0783},"metronome_lights_arm_ms":{"n":46,"p95":0.1,"max":0.2,"mean":0.0261},"metronome_audio_scheduling_ms":{"n":46,"p95":0.4,"max":0.6,"mean":0.1196},"animation_frame_interval_ms":{"n":320,"p95":17.5,"max":18.1,"mean":16.1931},"metronome_visual_jitter_ms":{"n":13,"p95":6.336,"max":6.336,"mean":2.4476},"midi_callback_ms":{"n":176,"p95":0.3,"max":1.9,"mean":0.1523},"audio_scheduling_ms":{"n":88,"p95":0.2,"max":0.3,"mean":0.1},"highway_render_ms":{"n":24,"p95":0.7,"max":0.9,"mean":0.2125}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":32.667,"sdMs":29.572,"maxAbsMs":64}}
{"label":"churn-20","elapsedMin":null,"wall":"2026-12-13T11:05:14.178Z","heap":{"used":8538580,"total":9535488,"embedderUsed":4835488,"backingStorage":4172156},"wasmMemoryBytes":[3342336],"nodes":4346,"documents":2,"jsEventListeners":332,"layoutCount":1391,"recalcStyleCount":1919,"scriptDurationMs":1952.762,"taskDurationMs":5006.653,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":332},"frames":{"n":1184,"mean":17.017820945945946,"p50":17,"p95":17,"p99":17,"max":133.40000000000146},"loopDelay":{"n":201,"mean":1.6641791024018282,"p50":0,"p95":2,"p99":67,"max":76},"longTasks":{"n":5,"totalMs":595,"maxMs":147},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":27,"extra":16,"missed":39,"expected":990,"good":36,"perfect":30},"audio":{"contexts":1,"bufferSources":596,"bufferSourceEnded":592,"activeBufferSources":4,"gains":1104},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":31984.738,"min":19394.758,"max":42092.178,"spanMs":22697.42},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":0,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":161,"p95":0.4,"max":0.8,"mean":0.0876},"feedback_visible_mutations":{"n":161,"p95":10,"max":10,"mean":1.2857},"feedback_geometry_fallbacks":{"n":161,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":161,"p95":3,"max":7,"mean":0.472},"score_update_ms":{"n":856,"p95":0.1,"max":0.2,"mean":0.0381},"notation_render_ms":{"n":26,"p95":140.8,"max":142.4,"mean":57.0423},"metronome_pulse_arm_ms":{"n":88,"p95":0.2,"max":0.3,"mean":0.0727},"metronome_lights_arm_ms":{"n":88,"p95":0.1,"max":0.2,"mean":0.0261},"metronome_audio_scheduling_ms":{"n":88,"p95":0.3,"max":0.6,"mean":0.1148},"animation_frame_interval_ms":{"n":620,"p95":17.5,"max":22.6,"mean":16.209},"metronome_visual_jitter_ms":{"n":25,"p95":6.215,"max":6.336,"mean":3.0805},"midi_callback_ms":{"n":336,"p95":0.4,"max":1.9,"mean":0.1509},"audio_scheduling_ms":{"n":168,"p95":0.2,"max":0.3,"mean":0.106},"highway_render_ms":{"n":40,"p95":0.7,"max":0.9,"mean":0.2075}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":33.467,"sdMs":29.565,"maxAbsMs":66}}
{"label":"churn-30","elapsedMin":null,"wall":"2026-12-13T11:05:32.760Z","heap":{"used":8693060,"total":10846208,"embedderUsed":5960848,"backingStorage":4172156},"wasmMemoryBytes":[3407872],"nodes":4346,"documents":2,"jsEventListeners":420,"layoutCount":1909,"recalcStyleCount":2617,"scriptDurationMs":2722.352,"taskDurationMs":6883.052,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":420},"frames":{"n":1088,"mean":17.064246323529414,"p50":17,"p95":17,"p99":17,"max":133.29999999999563},"loopDelay":{"n":184,"mean":2.4619565220630686,"p50":0,"p95":4,"p99":103,"max":131.0999999642372},"longTasks":{"n":5,"totalMs":602,"maxMs":156},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":36,"extra":16,"missed":39,"expected":1386,"good":57,"perfect":45},"audio":{"contexts":1,"bufferSources":876,"bufferSourceEnded":848,"activeBufferSources":28,"gains":1624},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":50858.697,"min":37610.779,"max":60372.081,"spanMs":22761.302},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":8,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":228,"p95":0.3,"max":0.8,"mean":0.0737},"feedback_visible_mutations":{"n":228,"p95":10,"max":10,"mean":1.2368},"feedback_geometry_fallbacks":{"n":228,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":228,"p95":2,"max":7,"mean":0.3816},"score_update_ms":{"n":1152,"p95":0.1,"max":0.2,"mean":0.0349},"notation_render_ms":{"n":37,"p95":142.4,"max":151.3,"mean":59.0054},"metronome_pulse_arm_ms":{"n":128,"p95":0.2,"max":0.3,"mean":0.0672},"metronome_lights_arm_ms":{"n":128,"p95":0.1,"max":0.2,"mean":0.0219},"metronome_audio_scheduling_ms":{"n":128,"p95":0.2,"max":0.6,"mean":0.1125},"animation_frame_interval_ms":{"n":805,"p95":17.5,"max":22.6,"mean":16.1653},"metronome_visual_jitter_ms":{"n":35,"p95":6.215,"max":6.336,"mean":3.0855},"midi_callback_ms":{"n":496,"p95":0.3,"max":1.9,"mean":0.1292},"audio_scheduling_ms":{"n":248,"p95":0.2,"max":0.3,"mean":0.0911},"highway_render_ms":{"n":56,"p95":0.7,"max":0.9,"mean":0.1964}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":31.267,"sdMs":30.313,"maxAbsMs":63}}
{"label":"churn-40","elapsedMin":null,"wall":"2026-12-13T11:05:52.939Z","heap":{"used":8632776,"total":10321920,"embedderUsed":4811768,"backingStorage":4172156},"wasmMemoryBytes":[3473408],"nodes":4346,"documents":2,"jsEventListeners":332,"layoutCount":2550,"recalcStyleCount":3502,"scriptDurationMs":3558.41,"taskDurationMs":9167.235,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":332},"frames":{"n":1185,"mean":17.031645569620245,"p50":17,"p95":17,"p99":17,"max":133.3000000000029},"loopDelay":{"n":201,"mean":2.123880596896309,"p50":0,"p95":4,"p99":86,"max":96},"longTasks":{"n":5,"totalMs":580,"maxMs":143},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0.1,"dispatched":160},"judgements":{"late":51,"extra":26,"missed":60,"expected":1782,"good":72,"perfect":60},"audio":{"contexts":1,"bufferSources":1158,"bufferSourceEnded":1154,"activeBufferSources":4,"gains":2146},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":70616.154,"min":57794.565,"max":80857.673,"spanMs":23063.108},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":0,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":307,"p95":0.3,"max":0.8,"mean":0.0762},"feedback_visible_mutations":{"n":307,"p95":10,"max":10,"mean":1.2541},"feedback_geometry_fallbacks":{"n":307,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":307,"p95":2,"max":7,"mean":0.4267},"score_update_ms":{"n":1566,"p95":0.1,"max":0.2,"mean":0.0347},"notation_render_ms":{"n":48,"p95":140.8,"max":151.3,"mean":59.7604},"metronome_pulse_arm_ms":{"n":170,"p95":0.2,"max":0.3,"mean":0.0676},"metronome_lights_arm_ms":{"n":170,"p95":0.1,"max":0.2,"mean":0.0218},"metronome_audio_scheduling_ms":{"n":170,"p95":0.2,"max":0.6,"mean":0.1106},"animation_frame_interval_ms":{"n":1108,"p95":17.5,"max":22.6,"mean":16.1913},"metronome_visual_jitter_ms":{"n":47,"p95":6.036,"max":6.336,"mean":3.2281},"midi_callback_ms":{"n":656,"p95":0.3,"max":1.9,"mean":0.1331},"audio_scheduling_ms":{"n":328,"p95":0.2,"max":0.4,"mean":0.0957},"highway_render_ms":{"n":72,"p95":0.6,"max":0.9,"mean":0.1972}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":33.533,"sdMs":29.568,"maxAbsMs":63}}
{"label":"churn-50","elapsedMin":null,"wall":"2026-12-13T11:06:11.191Z","heap":{"used":8786076,"total":11108352,"embedderUsed":5882392,"backingStorage":4172156},"wasmMemoryBytes":[3473408],"nodes":4346,"documents":2,"jsEventListeners":404,"layoutCount":3066,"recalcStyleCount":4199,"scriptDurationMs":4314.327,"taskDurationMs":11080.314,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":404},"frames":{"n":1070,"mean":17.039906542056087,"p50":17,"p95":17,"p99":17,"max":116.69999999999709},"loopDelay":{"n":181,"mean":2.0624309406096106,"p50":0,"p95":3,"p99":72,"max":95.60000002384186},"longTasks":{"n":5,"totalMs":565,"maxMs":135},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":66,"extra":26,"missed":60,"expected":2178,"good":87,"perfect":75},"audio":{"contexts":1,"bufferSources":1438,"bufferSourceEnded":1410,"activeBufferSources":28,"gains":2666},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":89583.939,"min":76358.88,"max":99073.679,"spanMs":22714.799},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":24,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":373,"p95":0.3,"max":0.8,"mean":0.0727},"feedback_visible_mutations":{"n":373,"p95":10,"max":10,"mean":1.2332},"feedback_geometry_fallbacks":{"n":373,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":373,"p95":2,"max":7,"mean":0.378},"score_update_ms":{"n":1862,"p95":0.1,"max":0.2,"mean":0.0334},"notation_render_ms":{"n":59,"p95":140.8,"max":151.3,"mean":60.0356},"metronome_pulse_arm_ms":{"n":210,"p95":0.2,"max":0.3,"mean":0.0695},"metronome_lights_arm_ms":{"n":210,"p95":0.1,"max":0.2,"mean":0.0214},"metronome_audio_scheduling_ms":{"n":210,"p95":0.2,"max":0.6,"mean":0.1119},"animation_frame_interval_ms":{"n":1293,"p95":17.4,"max":22.6,"mean":16.1576},"metronome_visual_jitter_ms":{"n":57,"p95":6.336,"max":6.727,"mean":3.3857},"midi_callback_ms":{"n":816,"p95":0.4,"max":1.9,"mean":0.1363},"audio_scheduling_ms":{"n":408,"p95":0.2,"max":0.4,"mean":0.1002},"highway_render_ms":{"n":88,"p95":0.6,"max":0.9,"mean":0.2}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":34.2,"sdMs":30.361,"maxAbsMs":66}}
{"label":"churn-60","elapsedMin":null,"wall":"2026-12-13T11:06:31.642Z","heap":{"used":8747816,"total":10846208,"embedderUsed":5935224,"backingStorage":4172156},"wasmMemoryBytes":[3604480],"nodes":4346,"documents":2,"jsEventListeners":332,"layoutCount":3703,"recalcStyleCount":5075,"scriptDurationMs":5101.83,"taskDurationMs":13087.602,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":332},"frames":{"n":1202,"mean":17.026455906821955,"p50":17,"p95":17,"p99":17,"max":133.29999999998836},"loopDelay":{"n":204,"mean":2.461764705239558,"p50":0,"p95":2,"p99":74,"max":129},"longTasks":{"n":5,"totalMs":578,"maxMs":145},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":78,"extra":36,"missed":78,"expected":2574,"good":105,"perfect":90},"audio":{"contexts":1,"bufferSources":1720,"bufferSourceEnded":1716,"activeBufferSources":4,"gains":3188},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":109128.773,"min":96490.477,"max":119251.756,"spanMs":22761.279},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":0,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":449,"p95":0.3,"max":0.8,"mean":0.0717},"feedback_visible_mutations":{"n":449,"p95":10,"max":10,"mean":1.245},"feedback_geometry_fallbacks":{"n":449,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":449,"p95":2,"max":7,"mean":0.392},"score_update_ms":{"n":2274,"p95":0.1,"max":0.2,"mean":0.0328},"notation_render_ms":{"n":70,"p95":139.8,"max":151.3,"mean":60.2957},"metronome_pulse_arm_ms":{"n":252,"p95":0.2,"max":0.3,"mean":0.0675},"metronome_lights_arm_ms":{"n":252,"p95":0.1,"max":0.2,"mean":0.019},"metronome_audio_scheduling_ms":{"n":252,"p95":0.2,"max":0.6,"mean":0.1127},"animation_frame_interval_ms":{"n":1594,"p95":17.4,"max":22.6,"mean":16.1769},"metronome_visual_jitter_ms":{"n":68,"p95":6.215,"max":6.727,"mean":3.2926},"midi_callback_ms":{"n":976,"p95":0.4,"max":1.9,"mean":0.1309},"audio_scheduling_ms":{"n":488,"p95":0.2,"max":0.4,"mean":0.0975},"highway_render_ms":{"n":104,"p95":0.6,"max":0.9,"mean":0.1904}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":31.333,"sdMs":30.8,"maxAbsMs":64}}
{"label":"churn-70","elapsedMin":null,"wall":"2026-12-13T11:06:49.920Z","heap":{"used":8853540,"total":11632640,"embedderUsed":6045816,"backingStorage":4172156},"wasmMemoryBytes":[3604480],"nodes":4346,"documents":2,"jsEventListeners":404,"layoutCount":4219,"recalcStyleCount":5775,"scriptDurationMs":5871.547,"taskDurationMs":15047.912,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":404},"frames":{"n":1071,"mean":17.055088702147525,"p50":17,"p95":17,"p99":17,"max":133.39999999999418},"loopDelay":{"n":182,"mean":1.8818681312131358,"p50":0,"p95":2,"p99":76,"max":77.10000002384186},"longTasks":{"n":5,"totalMs":575,"maxMs":139},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":90,"extra":36,"missed":78,"expected":2970,"good":123,"perfect":105},"audio":{"contexts":1,"bufferSources":2000,"bufferSourceEnded":1972,"activeBufferSources":28,"gains":3708},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":128189.053,"min":114787.674,"max":137804.378,"spanMs":23016.704},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":24,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":515,"p95":0.3,"max":0.8,"mean":0.0703},"feedback_visible_mutations":{"n":515,"p95":10,"max":10,"mean":1.2311},"feedback_geometry_fallbacks":{"n":515,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":515,"p95":2,"max":7,"mean":0.3612},"score_update_ms":{"n":2570,"p95":0.1,"max":0.2,"mean":0.0315},"notation_render_ms":{"n":81,"p95":137.7,"max":151.3,"mean":60.537},"metronome_pulse_arm_ms":{"n":292,"p95":0.2,"max":0.3,"mean":0.0675},"metronome_lights_arm_ms":{"n":292,"p95":0.1,"max":0.2,"mean":0.0185},"metronome_audio_scheduling_ms":{"n":292,"p95":0.2,"max":0.6,"mean":0.1123},"animation_frame_interval_ms":{"n":1779,"p95":17.4,"max":22.6,"mean":16.1537},"metronome_visual_jitter_ms":{"n":78,"p95":6.215,"max":6.727,"mean":3.2559},"midi_callback_ms":{"n":1136,"p95":0.4,"max":1.9,"mean":0.1305},"audio_scheduling_ms":{"n":568,"p95":0.2,"max":0.4,"mean":0.0972},"highway_render_ms":{"n":120,"p95":0.6,"max":0.9,"mean":0.19}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":32.867,"sdMs":30.031,"maxAbsMs":64}}
{"label":"churn-80","elapsedMin":null,"wall":"2026-12-13T11:07:10.055Z","heap":{"used":8868724,"total":12156928,"embedderUsed":6011792,"backingStorage":4172156},"wasmMemoryBytes":[3670016],"nodes":4346,"documents":2,"jsEventListeners":332,"layoutCount":4855,"recalcStyleCount":6657,"scriptDurationMs":6683.958,"taskDurationMs":17147.674,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":332},"frames":{"n":1182,"mean":17.046615905245353,"p50":17,"p95":17,"p99":17,"max":133.30000000001746},"loopDelay":{"n":201,"mean":2.151741292346176,"p50":0,"p95":2,"p99":54,"max":98.89999997615814},"longTasks":{"n":5,"totalMs":590,"maxMs":141},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":99,"extra":46,"missed":99,"expected":3366,"good":144,"perfect":120},"audio":{"contexts":1,"bufferSources":2282,"bufferSourceEnded":2278,"activeBufferSources":4,"gains":4230},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":147842.818,"min":135221.182,"max":157970.775,"spanMs":22749.593},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":0,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":592,"p95":0.3,"max":0.8,"mean":0.0696},"feedback_visible_mutations":{"n":592,"p95":10,"max":10,"mean":1.2449},"feedback_geometry_fallbacks":{"n":592,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":592,"p95":2,"max":7,"mean":0.3851},"score_update_ms":{"n":2981,"p95":0.1,"max":0.2,"mean":0.0316},"notation_render_ms":{"n":92,"p95":137.7,"max":151.3,"mean":60.8109},"metronome_pulse_arm_ms":{"n":334,"p95":0.2,"max":0.3,"mean":0.0686},"metronome_lights_arm_ms":{"n":334,"p95":0.1,"max":0.2,"mean":0.0183},"metronome_audio_scheduling_ms":{"n":334,"p95":0.2,"max":0.6,"mean":0.1138},"animation_frame_interval_ms":{"n":2079,"p95":17.5,"max":22.6,"mean":16.1655},"metronome_visual_jitter_ms":{"n":90,"p95":6.036,"max":6.727,"mean":3.267},"midi_callback_ms":{"n":1296,"p95":0.3,"max":1.9,"mean":0.1249},"audio_scheduling_ms":{"n":648,"p95":0.2,"max":0.4,"mean":0.0927},"highway_render_ms":{"n":136,"p95":0.6,"max":0.9,"mean":0.1897}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":32.067,"sdMs":29.731,"maxAbsMs":62}}
{"label":"churn-90","elapsedMin":null,"wall":"2026-12-13T11:07:28.638Z","heap":{"used":8978620,"total":11108352,"embedderUsed":5992104,"backingStorage":4172156},"wasmMemoryBytes":[3670016],"nodes":4346,"documents":2,"jsEventListeners":401,"layoutCount":5373,"recalcStyleCount":7358,"scriptDurationMs":7473.618,"taskDurationMs":19238.671,"domCounters":{"documents":2,"nodes":4346,"jsEventListeners":401},"frames":{"n":1091,"mean":17.032630614115497,"p50":17,"p95":17,"p99":17,"max":133.30000000001746},"loopDelay":{"n":185,"mean":2.149189189318064,"p50":0,"p95":2,"p99":79,"max":93.40000003576279},"longTasks":{"n":5,"totalMs":574,"maxMs":145},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":160},"judgements":{"late":111,"extra":46,"missed":99,"expected":3762,"good":162,"perfect":135},"audio":{"contexts":1,"bufferSources":2562,"bufferSourceEnded":2541,"activeBufferSources":21,"gains":4750},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":166705.244,"min":153489.456,"max":176221.67,"spanMs":22732.214},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":8,"scheduledVoices":0,"transportBpm":60,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":659,"p95":0.3,"max":0.8,"mean":0.0681},"feedback_visible_mutations":{"n":659,"p95":10,"max":10,"mean":1.2322},"feedback_geometry_fallbacks":{"n":659,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":659,"p95":2,"max":7,"mean":0.3627},"score_update_ms":{"n":3278,"p95":0.1,"max":0.2,"mean":0.031},"notation_render_ms":{"n":103,"p95":137.7,"max":151.3,"mean":60.9796},"metronome_pulse_arm_ms":{"n":374,"p95":0.2,"max":0.3,"mean":0.069},"metronome_lights_arm_ms":{"n":374,"p95":0.1,"max":0.2,"mean":0.0193},"metronome_audio_scheduling_ms":{"n":374,"p95":0.2,"max":0.6,"mean":0.1142},"animation_frame_interval_ms":{"n":2265,"p95":17.5,"max":22.6,"mean":16.1451},"metronome_visual_jitter_ms":{"n":100,"p95":6.215,"max":6.727,"mean":3.2773},"midi_callback_ms":{"n":1456,"p95":0.3,"max":1.9,"mean":0.1288},"audio_scheduling_ms":{"n":728,"p95":0.2,"max":0.4,"mean":0.0957},"highway_render_ms":{"n":152,"p95":0.6,"max":0.9,"mean":0.1895}},"ui":{"errorRow":null,"scoreNotes":64,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":640,"bodyNodes":1940,"startButton":"Start performance Hit your drum to start"},"hitErrors":{"n":15,"meanMs":33.267,"sdMs":30.275,"maxAbsMs":66}}
{"label":"churn-final","elapsedMin":null,"wall":"2026-12-13T11:07:45.437Z","heap":{"used":12252300,"total":14254080,"embedderUsed":13494616,"backingStorage":4173797},"wasmMemoryBytes":[3735552],"nodes":9546,"documents":2,"jsEventListeners":595,"layoutCount":5794,"recalcStyleCount":7923,"scriptDurationMs":8185.343,"taskDurationMs":20997.947,"domCounters":{"documents":2,"nodes":9546,"jsEventListeners":595},"frames":{"n":980,"mean":17.12530612244897,"p50":17,"p95":17,"p99":17,"max":133.39999999999418},"loopDelay":{"n":167,"mean":2.712574848514831,"p50":0,"p95":15,"p99":75,"max":82},"longTasks":{"n":5,"totalMs":581,"maxMs":143},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":144},"judgements":{"late":123,"extra":46,"missed":99,"expected":3960,"good":177,"perfect":150},"audio":{"contexts":1,"bufferSources":2814,"bufferSourceEnded":2745,"activeBufferSources":69,"gains":5218},"clock":{"samples":0,"fittedBpm":null,"transportBpm":null},"clockOffset":{"n":64,"mean":184518.899,"min":172802.486,"max":194385.281,"spanMs":21582.795},"outputClock":{"source":"fallback","residualMs":null,"positionErrorP95":null,"callbackDelayP95":null,"frames":0},"appAudio":{"activeVoices":64,"scheduledVoices":0,"transportBpm":120,"transportTicks":0,"currentBeat":0,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":719,"p95":0.3,"max":0.8,"mean":0.0677},"feedback_visible_mutations":{"n":719,"p95":10,"max":10,"mean":1.2267},"feedback_geometry_fallbacks":{"n":719,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":719,"p95":2,"max":7,"mean":0.3491},"score_update_ms":{"n":3543,"p95":0.1,"max":0.2,"mean":0.0301},"notation_render_ms":{"n":112,"p95":137.7,"max":151.3,"mean":61.85},"metronome_pulse_arm_ms":{"n":410,"p95":0.2,"max":0.3,"mean":0.0693},"metronome_lights_arm_ms":{"n":410,"p95":0.1,"max":0.2,"mean":0.0193},"metronome_audio_scheduling_ms":{"n":410,"p95":0.2,"max":0.6,"mean":0.1141},"animation_frame_interval_ms":{"n":2432,"p95":17.4,"max":22.6,"mean":16.1307},"metronome_visual_jitter_ms":{"n":109,"p95":6.037,"max":6.727,"mean":3.3055},"midi_callback_ms":{"n":1600,"p95":0.3,"max":1.9,"mean":0.1308},"audio_scheduling_ms":{"n":800,"p95":0.2,"max":0.4,"mean":0.0985},"highway_render_ms":{"n":160,"p95":0.6,"max":0.9,"mean":0.1881}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":0,"unmatchedMarkers":0,"svgNodes":4774,"bodyNodes":6152,"startButton":"ResumeHit your drum to start"},"hitErrors":{"n":14,"meanMs":31.786,"sdMs":29.807,"maxAbsMs":66},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":770,"removed":769},"IDBTransaction:error":{"added":770,"removed":769},"IDBTransaction:abort":{"added":770,"removed":769},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":217,"removed":10},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":1765,"removed":1718},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":12,"removed":10},"HTMLElement:click":{"added":13,"removed":10},"HTMLElement:keydown":{"added":14,"removed":10},"SVGRectElement:keydown":{"added":3496,"removed":0},"SVGSVGElement:click":{"added":224,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":112,"removed":0},"HTMLElement:dragleave":{"added":112,"removed":0},"HTMLElement:drop":{"added":112,"removed":0},"IDBRequest:success":{"added":1279,"removed":1278},"IDBRequest:error":{"added":1279,"removed":1278},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":5620,"removed":5490}}}
```

### contention-throttle4 (5 min)

```jsonl
{"label":"0m","elapsedMin":0.0001,"wall":"2026-12-13T11:09:57.382Z","heap":{"used":11289240,"total":12156928,"embedderUsed":12145648,"backingStorage":4173800},"wasmMemoryBytes":[53608448],"nodes":9460,"documents":2,"jsEventListeners":399,"layoutCount":40,"recalcStyleCount":49,"scriptDurationMs":997.519,"taskDurationMs":1952.986,"domCounters":{"documents":2,"nodes":9462,"jsEventListeners":401},"frames":{"n":64,"mean":38.53125,"p50":17,"p95":117,"p99":255,"max":550.1000000000001},"loopDelay":{"n":13,"mean":100.29230769322469,"p50":0,"p95":127,"p99":127,"max":573},"longTasks":{"n":4,"totalMs":1294,"maxMs":548},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":0},"judgements":{},"audio":{"contexts":1,"bufferSources":7,"bufferSourceEnded":0,"activeBufferSources":7,"gains":13},"clock":{"samples":602,"fittedBpm":120.00051,"transportBpm":120},"clockOffset":{"n":2,"mean":2451.395,"min":2451.366,"max":2451.423,"spanMs":0.057},"outputClock":{"source":"correlated","residualMs":-6.482988697895209,"positionErrorP95":0.04873655043866165,"callbackDelayP95":2.500000023841494,"frames":120},"appAudio":{"activeVoices":9,"scheduledVoices":0,"transportBpm":120,"transportTicks":297,"currentBeat":1.289,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":4,"p95":1.6,"max":1.6,"mean":0.45},"feedback_visible_mutations":{"n":4,"p95":10,"max":10,"mean":2.5},"feedback_geometry_fallbacks":{"n":4,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":4,"p95":0,"max":0,"mean":0},"score_update_ms":{"n":19,"p95":0.8,"max":0.8,"mean":0.1053},"notation_render_ms":{"n":2,"p95":519.3,"max":519.3,"mean":341.55},"metronome_pulse_arm_ms":{"n":2,"p95":1.9,"max":1.9,"mean":1},"metronome_lights_arm_ms":{"n":2,"p95":0.2,"max":0.2,"mean":0.1},"metronome_audio_scheduling_ms":{"n":2,"p95":3.2,"max":3.2,"mean":1.95},"animation_frame_interval_ms":{"n":15,"p95":447,"max":447,"mean":48.6},"metronome_visual_jitter_ms":{"n":2,"p95":136.4765,"max":136.4765,"mean":67.1553},"audio_scheduling_ms":{"n":4,"p95":1.3,"max":1.3,"mean":1},"midi_callback_ms":{"n":4,"p95":8.4,"max":8.4,"mean":4.2}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":2,"unmatchedMarkers":0,"svgNodes":4776,"bodyNodes":6156,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":0,"meanMs":null,"sdMs":null,"maxAbsMs":0},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":13,"removed":13},"IDBTransaction:error":{"added":13,"removed":13},"IDBTransaction:abort":{"added":13,"removed":13},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"IDBRequest:success":{"added":13,"removed":13},"IDBRequest:error":{"added":13,"removed":13},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":6,"removed":0}}}
{"label":"5m","elapsedMin":5.0011,"wall":"2026-12-13T11:14:57.581Z","heap":{"used":12138916,"total":13467648,"embedderUsed":12475712,"backingStorage":4173621},"wasmMemoryBytes":[54132736],"nodes":9461,"documents":2,"jsEventListeners":481,"layoutCount":20566,"recalcStyleCount":31170,"scriptDurationMs":28541.134,"taskDurationMs":115385.259,"domCounters":{"documents":2,"nodes":9461,"jsEventListeners":481},"frames":{"n":17974,"mean":16.694747969288976,"p50":17,"p95":17,"p99":17,"max":433.39999999999964},"loopDelay":{"n":2997,"mean":1.0266933604244555,"p50":0,"p95":5,"p99":8,"max":453.9000000357628},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":2399,"lateMeanMs":8.519,"lateMaxMs":109.663,"receiptMaxMs":0.8,"dispatched":2399},"judgements":{"good":9,"missed":9,"perfect":7186},"audio":{"contexts":1,"bufferSources":5403,"bufferSourceEnded":5370,"activeBufferSources":33,"gains":10205},"clock":{"samples":602,"fittedBpm":120.000912,"transportBpm":120},"clockOffset":{"n":64,"mean":2449.625,"min":2449.466,"max":2449.777,"spanMs":0.311},"outputClock":{"source":"correlated","residualMs":-4.981988662109416,"positionErrorP95":1.193667028135451,"callbackDelayP95":2.800000011920929,"frames":120},"appAudio":{"activeVoices":22,"scheduledVoices":0,"transportBpm":120,"transportTicks":115571,"currentBeat":601.677,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":3601,"p95":1.3,"max":3.6,"mean":0.6666},"feedback_visible_mutations":{"n":3601,"p95":5,"max":13,"mean":3.3346},"feedback_geometry_fallbacks":{"n":3601,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":3601,"p95":456,"max":480,"mean":238.5884},"score_update_ms":{"n":3655,"p95":0.8,"max":1.8,"mean":0.1564},"notation_render_ms":{"n":2,"p95":519.3,"max":519.3,"mean":341.55},"metronome_pulse_arm_ms":{"n":602,"p95":0.1,"max":1.9,"mean":0.0269},"metronome_lights_arm_ms":{"n":602,"p95":0.4,"max":0.8,"mean":0.0548},"metronome_audio_scheduling_ms":{"n":602,"p95":0.9,"max":3.2,"mean":0.4012},"animation_frame_interval_ms":{"n":3651,"p95":18.2,"max":581.2,"mean":16.8458},"metronome_visual_jitter_ms":{"n":602,"p95":4.6963,"max":334.9712,"mean":0.7953},"audio_scheduling_ms":{"n":2401,"p95":1.1,"max":5.1,"mean":0.6079},"midi_callback_ms":{"n":2401,"p95":2.7,"max":10,"mean":2.007}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":2,"unmatchedMarkers":0,"svgNodes":4776,"bodyNodes":6156,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":2399,"meanMs":7.659,"sdMs":4.923,"maxAbsMs":56},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":24,"removed":24},"IDBTransaction:error":{"added":24,"removed":24},"IDBTransaction:abort":{"added":24,"removed":24},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"IDBRequest:success":{"added":34,"removed":34},"IDBRequest:error":{"added":34,"removed":34},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":10798,"removed":10740}}}
{"kind":"delivery-probe","label":"aged-5m","dispatchedAt":315340.3000000119,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 315190.300 ms arrived behind the confirmed scoring frontier at 315277.900 ms","rejected":true}
{"kind":"delivery-probe","label":"fresh-control","dispatchedAt":3136.699999988079,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 2986.700 ms arrived behind the confirmed scoring frontier at 3083.800 ms","rejected":true}
```

### contention-throttle6 (5 min)

```jsonl
{"label":"0m","elapsedMin":0.0005,"wall":"2026-12-13T11:21:37.901Z","heap":{"used":11458424,"total":12681216,"embedderUsed":12157128,"backingStorage":4173920},"wasmMemoryBytes":[53608448],"nodes":9461,"documents":2,"jsEventListeners":401,"layoutCount":43,"recalcStyleCount":53,"scriptDurationMs":1340.354,"taskDurationMs":2604.541,"domCounters":{"documents":2,"nodes":9461,"jsEventListeners":406},"frames":{"n":68,"mean":44.38382352906115,"p50":17,"p95":150,"p99":255,"max":800.1000000000001},"loopDelay":{"n":15,"mean":110.19333332777023,"p50":0,"p95":127,"p99":127,"max":716.3999999761581},"longTasks":{"n":4,"totalMs":1700,"maxMs":780},"hits":{"n":1,"lateMeanMs":68.591,"lateMaxMs":68.591,"receiptMaxMs":0,"dispatched":1},"judgements":{},"audio":{"contexts":1,"bufferSources":7,"bufferSourceEnded":0,"activeBufferSources":7,"gains":13},"clock":{"samples":602,"fittedBpm":120.000808,"transportBpm":120},"clockOffset":{"n":3,"mean":2965.306,"min":2965.28,"max":2965.323,"spanMs":0.043},"outputClock":{"source":"correlated","residualMs":-7.38498868597226,"positionErrorP95":0.08642756585754796,"callbackDelayP95":4.000000047682988,"frames":120},"appAudio":{"activeVoices":10,"scheduledVoices":0,"transportBpm":120,"transportTicks":433,"currentBeat":1.998,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":5,"p95":1.7,"max":1.7,"mean":0.72},"feedback_visible_mutations":{"n":5,"p95":5,"max":5,"mean":2},"feedback_geometry_fallbacks":{"n":5,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":5,"p95":1,"max":1,"mean":0.2},"score_update_ms":{"n":23,"p95":0.6,"max":1,"mean":0.1435},"notation_render_ms":{"n":2,"p95":735.9,"max":735.9,"mean":463.05},"metronome_pulse_arm_ms":{"n":3,"p95":0.9,"max":0.9,"mean":0.3667},"metronome_lights_arm_ms":{"n":3,"p95":1.1,"max":1.1,"mean":0.3667},"metronome_audio_scheduling_ms":{"n":3,"p95":3.3,"max":3.3,"mean":1.4333},"animation_frame_interval_ms":{"n":19,"p95":672.7,"max":672.7,"mean":56.8421},"metronome_visual_jitter_ms":{"n":3,"p95":492.2769,"max":492.2769,"mean":167.0269},"audio_scheduling_ms":{"n":4,"p95":1.2,"max":1.2,"mean":0.95},"midi_callback_ms":{"n":4,"p95":14.3,"max":14.3,"mean":7}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":2,"unmatchedMarkers":0,"svgNodes":4776,"bodyNodes":6156,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":0,"meanMs":null,"sdMs":null,"maxAbsMs":0},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":13,"removed":13},"IDBTransaction:error":{"added":13,"removed":13},"IDBTransaction:abort":{"added":13,"removed":13},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"IDBRequest:success":{"added":13,"removed":13},"IDBRequest:error":{"added":13,"removed":13},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":6,"removed":0}}}
{"label":"5m","elapsedMin":5.0038,"wall":"2026-12-13T11:26:37.907Z","heap":{"used":11701188,"total":13991936,"embedderUsed":12888552,"backingStorage":4173660},"wasmMemoryBytes":[54132736],"nodes":9463,"documents":2,"jsEventListeners":482,"layoutCount":20559,"recalcStyleCount":31250,"scriptDurationMs":30982.905,"taskDurationMs":117296.955,"domCounters":{"documents":2,"nodes":9463,"jsEventListeners":482},"frames":{"n":17965,"mean":16.710531589201224,"p50":17,"p95":17,"p99":17,"max":666.6000000000004},"loopDelay":{"n":2996,"mean":1.6439252329843543,"p50":0,"p95":8,"p99":13,"max":619.3000000119209},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":2398,"lateMeanMs":8.742,"lateMaxMs":104.13,"receiptMaxMs":1,"dispatched":2398},"judgements":{"good":9,"perfect":7188,"missed":15,"late":3},"audio":{"contexts":1,"bufferSources":5403,"bufferSourceEnded":5370,"activeBufferSources":33,"gains":10205},"clock":{"samples":601,"fittedBpm":120.00075,"transportBpm":120},"clockOffset":{"n":64,"mean":2963.693,"min":2963.557,"max":2963.838,"spanMs":0.281},"outputClock":{"source":"correlated","residualMs":-2.783988709836649,"positionErrorP95":1.0966103566986476,"callbackDelayP95":2.400000035762787,"frames":120},"appAudio":{"activeVoices":24,"scheduledVoices":1,"transportBpm":120,"transportTicks":115627,"currentBeat":601.967,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":3605,"p95":1.8,"max":3.1,"mean":0.8188},"feedback_visible_mutations":{"n":3605,"p95":5,"max":28,"mean":3.3345},"feedback_geometry_fallbacks":{"n":3605,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":3605,"p95":456,"max":480,"mean":239.225},"score_update_ms":{"n":3649,"p95":1,"max":2.1,"mean":0.1406},"notation_render_ms":{"n":2,"p95":735.9,"max":735.9,"mean":463.05},"metronome_pulse_arm_ms":{"n":603,"p95":0.1,"max":1.1,"mean":0.0328},"metronome_lights_arm_ms":{"n":603,"p95":0.5,"max":1.4,"mean":0.0682},"metronome_audio_scheduling_ms":{"n":603,"p95":1.2,"max":3.3,"mean":0.3383},"animation_frame_interval_ms":{"n":3645,"p95":18.6,"max":503.7,"mean":16.8375},"metronome_visual_jitter_ms":{"n":602,"p95":8.7542,"max":492.2769,"mean":2.328},"audio_scheduling_ms":{"n":2401,"p95":1.5,"max":3.5,"mean":0.6789},"midi_callback_ms":{"n":2401,"p95":3.4,"max":14.3,"mean":2.4327}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":4,"unmatchedMarkers":0,"svgNodes":4778,"bodyNodes":6158,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":2400,"meanMs":7.825,"sdMs":5.324,"maxAbsMs":71},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":24,"removed":24},"IDBTransaction:error":{"added":24,"removed":24},"IDBTransaction:abort":{"added":24,"removed":24},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"IDBRequest:success":{"added":34,"removed":34},"IDBRequest:error":{"added":34,"removed":34},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":10798,"removed":10740}}}
{"kind":"delivery-probe","label":"aged-5m","dispatchedAt":316027.90000003576,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 315877.900 ms arrived behind the confirmed scoring frontier at 315966.800 ms","rejected":true}
{"kind":"delivery-probe","label":"fresh-control","dispatchedAt":3120.099999964237,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 2970.100 ms arrived behind the confirmed scoring frontier at 3065.863 ms","rejected":true}
```

### contention-4pages (5 min)

```jsonl
{"label":"0m","elapsedMin":0.0677,"wall":"2026-12-13T11:15:53.420Z","heap":{"used":11457844,"total":12419072,"embedderUsed":12383152,"backingStorage":4175440},"wasmMemoryBytes":[53608448],"nodes":9493,"documents":2,"jsEventListeners":486,"layoutCount":320,"recalcStyleCount":475,"scriptDurationMs":486.327,"taskDurationMs":1105.505,"domCounters":{"documents":2,"nodes":9494,"jsEventListeners":486},"frames":{"n":300,"mean":18.022666666666666,"p50":17,"p95":17,"p99":17,"max":240.4},"loopDelay":{"n":52,"mean":5.817307690015206,"p50":0,"p95":17,"p99":127,"max":144.0999999642372},"longTasks":{"n":3,"totalMs":412,"maxMs":185},"hits":{"n":33,"lateMeanMs":12.774,"lateMaxMs":49.196,"receiptMaxMs":0.1,"dispatched":33},"judgements":{"good":3,"perfect":96},"audio":{"contexts":1,"bufferSources":79,"bufferSourceEnded":45,"activeBufferSources":34,"gains":149},"clock":{"samples":601,"fittedBpm":120.000759,"transportBpm":120},"clockOffset":{"n":9,"mean":1316.634,"min":1316.599,"max":1316.675,"spanMs":0.076},"outputClock":{"source":"correlated","residualMs":-3.545988685971224,"positionErrorP95":0.09233716060293773,"callbackDelayP95":1.2000000119223841,"frames":109},"appAudio":{"activeVoices":29,"scheduledVoices":0,"transportBpm":120,"transportTicks":1706,"currentBeat":8.625,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":57,"p95":0.2,"max":3.3,"mean":0.114},"feedback_visible_mutations":{"n":57,"p95":5,"max":5,"mean":3.0702},"feedback_geometry_fallbacks":{"n":57,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":57,"p95":32,"max":34,"mean":15.7544},"score_update_ms":{"n":263,"p95":0.2,"max":0.4,"mean":0.0468},"notation_render_ms":{"n":2,"p95":137.1,"max":137.1,"mean":89.15},"metronome_pulse_arm_ms":{"n":9,"p95":0.2,"max":0.2,"mean":0.0667},"metronome_lights_arm_ms":{"n":9,"p95":0.1,"max":0.1,"mean":0.0333},"metronome_audio_scheduling_ms":{"n":9,"p95":0.7,"max":0.7,"mean":0.1667},"animation_frame_interval_ms":{"n":259,"p95":17.4,"max":128.9,"mean":17.0803},"metronome_visual_jitter_ms":{"n":9,"p95":-0.457,"max":-0.457,"mean":-0.8672},"audio_scheduling_ms":{"n":35,"p95":0.3,"max":0.3,"mean":0.1657},"midi_callback_ms":{"n":35,"p95":1.6,"max":2.4,"mean":0.7143}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":35,"unmatchedMarkers":0,"svgNodes":4809,"bodyNodes":6189,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":33,"meanMs":12.697,"sdMs":7.677,"maxAbsMs":49},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":13,"removed":13},"IDBTransaction:error":{"added":13,"removed":13},"IDBTransaction:abort":{"added":13,"removed":13},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"IDBRequest:success":{"added":13,"removed":13},"IDBRequest:error":{"added":13,"removed":13},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":150,"removed":90}}}
{"label":"5m","elapsedMin":5.0013,"wall":"2026-12-13T11:20:49.354Z","heap":{"used":11983540,"total":13205504,"embedderUsed":12474584,"backingStorage":4174442},"wasmMemoryBytes":[54132736],"nodes":9462,"documents":2,"jsEventListeners":479,"layoutCount":20585,"recalcStyleCount":31893,"scriptDurationMs":10949.883,"taskDurationMs":42608.024,"domCounters":{"documents":2,"nodes":9462,"jsEventListeners":479},"frames":{"n":17741,"mean":16.68478665238712,"p50":17,"p95":17,"p99":17,"max":216.60000000000036},"loopDelay":{"n":2959,"mean":0.3930381890606663,"p50":0,"p95":2,"p99":3,"max":109.5},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":2367,"lateMeanMs":7.985,"lateMaxMs":48.753,"receiptMaxMs":0.1,"dispatched":2367},"judgements":{"good":381,"perfect":6819,"missed":3},"audio":{"contexts":1,"bufferSources":5405,"bufferSourceEnded":5372,"activeBufferSources":33,"gains":10209},"clock":{"samples":601,"fittedBpm":120.000628,"transportBpm":120},"clockOffset":{"n":64,"mean":1321.589,"min":1321.449,"max":1321.699,"spanMs":0.25},"outputClock":{"source":"correlated","residualMs":-2.669988697903136,"positionErrorP95":-2.84668357578812,"callbackDelayP95":1.099999999976717,"frames":120},"appAudio":{"activeVoices":30,"scheduledVoices":0,"transportBpm":120,"transportTicks":115357,"currentBeat":600.556,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":3668,"p95":0.5,"max":6.1,"mean":0.2403},"feedback_visible_mutations":{"n":3668,"p95":5,"max":5,"mean":3.2754},"feedback_geometry_fallbacks":{"n":3668,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":3668,"p95":457,"max":480,"mean":240.8323},"score_update_ms":{"n":3669,"p95":0.2,"max":1.2,"mean":0.0479},"notation_render_ms":{"n":2,"p95":137.1,"max":137.1,"mean":89.15},"metronome_pulse_arm_ms":{"n":601,"p95":0.1,"max":0.2,"mean":0.0123},"metronome_lights_arm_ms":{"n":601,"p95":0.1,"max":0.3,"mean":0.0313},"metronome_audio_scheduling_ms":{"n":601,"p95":0.2,"max":0.7,"mean":0.1329},"animation_frame_interval_ms":{"n":3665,"p95":17.1,"max":106.1,"mean":16.692},"metronome_visual_jitter_ms":{"n":601,"p95":1.3334,"max":133.6137,"mean":-2.8279},"audio_scheduling_ms":{"n":2402,"p95":0.4,"max":2.2,"mean":0.206},"midi_callback_ms":{"n":2402,"p95":1.1,"max":4.7,"mean":0.7147}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":3,"unmatchedMarkers":0,"svgNodes":4777,"bodyNodes":6157,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":2367,"meanMs":8.811,"sdMs":5.667,"maxAbsMs":49},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":23,"removed":23},"IDBTransaction:error":{"added":23,"removed":23},"IDBTransaction:abort":{"added":23,"removed":23},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"IDBRequest:success":{"added":33,"removed":33},"IDBRequest:error":{"added":33,"removed":33},"WakeLockSentinel:release":{"added":1,"removed":0},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":10802,"removed":10744}}}
{"kind":"delivery-probe","label":"aged-5m","dispatchedAt":313630.1999999881,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 313480.200 ms arrived behind the confirmed scoring frontier at 313566.158 ms","rejected":true}
{"kind":"delivery-probe","label":"fresh-control","dispatchedAt":3148,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 2998.000 ms arrived behind the confirmed scoring frontier at 3093.600 ms","rejected":true}
```

### soak-repeat15 (15 min)

```jsonl
{"label":"0m","elapsedMin":0,"wall":"2026-12-13T11:29:27.011Z","heap":{"used":10930428,"total":12681216,"embedderUsed":12047128,"backingStorage":4175179},"wasmMemoryBytes":[53608448],"nodes":9460,"documents":2,"jsEventListeners":393,"layoutCount":41,"recalcStyleCount":50,"scriptDurationMs":300.425,"taskDurationMs":527.616,"domCounters":{"documents":2,"nodes":9461,"jsEventListeners":393},"frames":{"n":55,"mean":22.394545455195686,"p50":17,"p95":67,"p99":182,"max":181.7000000357628},"loopDelay":{"n":12,"mean":11.34999999900659,"p50":0,"p95":92,"p99":92,"max":91.5},"longTasks":{"n":3,"totalMs":331,"maxMs":134},"hits":{"n":0,"lateMeanMs":null,"lateMaxMs":0,"receiptMaxMs":0,"dispatched":0},"judgements":{},"audio":{"contexts":1,"bufferSources":5,"bufferSourceEnded":0,"activeBufferSources":5,"gains":9},"clock":{"samples":601,"fittedBpm":120.000629,"transportBpm":120},"clockOffset":{"n":1,"mean":1201.864,"min":1201.864,"max":1201.864,"spanMs":0},"outputClock":{"source":"correlated","residualMs":-6.46898862637002,"positionErrorP95":0.10702877429741875,"callbackDelayP95":3.3999999880797986,"frames":120},"appAudio":{"activeVoices":4,"scheduledVoices":0,"transportBpm":120,"transportTicks":112,"currentBeat":0.328,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":5,"p95":0.1,"max":0.1,"mean":0.06},"feedback_visible_mutations":{"n":5,"p95":6,"max":6,"mean":2.2},"feedback_geometry_fallbacks":{"n":5,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":5,"p95":0,"max":0,"mean":0},"score_update_ms":{"n":19,"p95":0.2,"max":0.2,"mean":0.0368},"notation_render_ms":{"n":2,"p95":124.7,"max":124.7,"mean":78.45},"metronome_pulse_arm_ms":{"n":1,"p95":0.2,"max":0.2,"mean":0.2},"metronome_lights_arm_ms":{"n":1,"p95":0,"max":0,"mean":0},"metronome_audio_scheduling_ms":{"n":1,"p95":0.5,"max":0.5,"mean":0.5},"animation_frame_interval_ms":{"n":15,"p95":87.7,"max":87.7,"mean":18.8667},"metronome_visual_jitter_ms":{"n":1,"p95":5.536,"max":5.536,"mean":5.536},"audio_scheduling_ms":{"n":2,"p95":0.2,"max":0.2,"mean":0.2},"midi_callback_ms":{"n":2,"p95":1.8,"max":1.8,"mean":1.25}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":2,"unmatchedMarkers":0,"svgNodes":4776,"bodyNodes":6156,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":0,"meanMs":null,"sdMs":null,"maxAbsMs":0},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":12,"removed":12},"IDBTransaction:error":{"added":12,"removed":12},"IDBTransaction:abort":{"added":12,"removed":12},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"WakeLockSentinel:release":{"added":1,"removed":0},"IDBRequest:success":{"added":12,"removed":12},"IDBRequest:error":{"added":12,"removed":12},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":2,"removed":0}}}
{"label":"15m","elapsedMin":15.0147,"wall":"2026-12-13T11:44:27.896Z","heap":{"used":11544160,"total":12419072,"embedderUsed":12779960,"backingStorage":4175095},"wasmMemoryBytes":[55508992],"nodes":9468,"documents":2,"jsEventListeners":474,"layoutCount":61769,"recalcStyleCount":94622,"scriptDurationMs":32914.575,"taskDurationMs":144419.472,"domCounters":{"documents":2,"nodes":9468,"jsEventListeners":474},"frames":{"n":54052,"mean":16.66692444312884,"p50":17,"p95":17,"p99":17,"max":66.70000000000005},"loopDelay":{"n":9009,"mean":0.46086136096457236,"p50":0,"p95":2,"p99":5,"max":56.30000001192093},"longTasks":{"n":0,"totalMs":0,"maxMs":0},"hits":{"n":7208,"lateMeanMs":8.279,"lateMaxMs":67.616,"receiptMaxMs":0.1,"dispatched":7208},"judgements":{"good":4,"late":3,"perfect":21618},"audio":{"contexts":1,"bufferSources":16223,"bufferSourceEnded":16188,"activeBufferSources":35,"gains":30643},"clock":{"samples":601,"fittedBpm":120.000692,"transportBpm":120},"clockOffset":{"n":64,"mean":1196.364,"min":1196.221,"max":1196.517,"spanMs":0.296},"outputClock":{"source":"correlated","residualMs":-2.9849886382180557,"positionErrorP95":3.465672681222486,"callbackDelayP95":1.3999999642837793,"frames":120},"appAudio":{"activeVoices":31,"scheduledVoices":1,"transportBpm":120,"transportTicks":346053,"currentBeat":1802.104,"continuationAdoptions":0},"perf":{"feedback_paint_work_ms":{"n":3162,"p95":0.7,"max":1.1,"mean":0.2714},"feedback_visible_mutations":{"n":3162,"p95":5,"max":5,"mean":3.7207},"feedback_geometry_fallbacks":{"n":3162,"p95":0,"max":0,"mean":0},"feedback_reused_judgements":{"n":3162,"p95":457,"max":480,"mean":243.7467},"score_update_ms":{"n":3895,"p95":0.4,"max":1.1,"mean":0.0816},"notation_render_ms":{"n":2,"p95":124.7,"max":124.7,"mean":78.45},"metronome_pulse_arm_ms":{"n":1803,"p95":0.1,"max":1.7,"mean":0.0116},"metronome_lights_arm_ms":{"n":1803,"p95":0.1,"max":0.5,"mean":0.0286},"metronome_audio_scheduling_ms":{"n":1803,"p95":0.3,"max":0.5,"mean":0.1412},"animation_frame_interval_ms":{"n":3891,"p95":18.2,"max":88.7,"mean":16.6812},"metronome_visual_jitter_ms":{"n":1803,"p95":8.0063,"max":48.3302,"mean":0.2986},"audio_scheduling_ms":{"n":3113,"p95":0.6,"max":0.7,"mean":0.2883},"midi_callback_ms":{"n":3113,"p95":2.1,"max":2.5,"mean":1.0908}},"ui":{"errorRow":null,"scoreNotes":480,"judgedNotes":9,"unmatchedMarkers":0,"svgNodes":4783,"bodyNodes":6163,"startButton":"PauseHit your drum to start"},"hitErrors":{"n":7209,"meanMs":5.484,"sdMs":5.296,"maxAbsMs":68},"listeners":{"AudioContext:statechange":{"added":1,"removed":1},"ConstantSourceNode:ended":{"added":2,"removed":0},"IDBOpenDBRequest:success":{"added":1,"removed":1},"IDBOpenDBRequest:error":{"added":1,"removed":1},"IDBOpenDBRequest:upgradeneeded":{"added":1,"removed":0},"document:visibilitychange":{"added":3,"removed":0},"window:pagehide":{"added":3,"removed":0},"document:click":{"added":3,"removed":0},"window:resize":{"added":1,"removed":0},"IDBTransaction:complete":{"added":43,"removed":43},"IDBTransaction:error":{"added":43,"removed":43},"IDBTransaction:abort":{"added":43,"removed":43},"document:pointerdown":{"added":2,"removed":0},"document:change":{"added":1,"removed":0},"document:keydown":{"added":1,"removed":0},"window:keydown":{"added":1,"removed":0},"HTMLButtonElement:click":{"added":207,"removed":0},"HTMLSelectElement:change":{"added":13,"removed":0},"HTMLDetailsElement:toggle":{"added":3,"removed":0},"HTMLInputElement:change":{"added":51,"removed":4},"HTMLInputElement:input":{"added":12,"removed":0},"HTMLInputElement:focus":{"added":1,"removed":0},"HTMLInputElement:keydown":{"added":3,"removed":0},"HTMLInputElement:pointerdown":{"added":1,"removed":0},"HTMLInputElement:pointercancel":{"added":1,"removed":0},"HTMLDivElement:click":{"added":2,"removed":0},"HTMLElement:click":{"added":3,"removed":0},"HTMLElement:keydown":{"added":4,"removed":0},"SVGRectElement:keydown":{"added":68,"removed":0},"SVGSVGElement:click":{"added":4,"removed":0},"HTMLDivElement:scroll":{"added":1,"removed":0},"HTMLElement:dragover":{"added":2,"removed":0},"HTMLElement:dragleave":{"added":2,"removed":0},"HTMLElement:drop":{"added":2,"removed":0},"WakeLockSentinel:release":{"added":1,"removed":0},"IDBRequest:success":{"added":73,"removed":73},"IDBRequest:error":{"added":73,"removed":73},"window:__playwright_global_listeners_check__":{"added":1,"removed":0},"window:mousemove":{"added":1,"removed":0},"window:pointerdown":{"added":1,"removed":0},"window:pointerup":{"added":1,"removed":0},"window:touchstart":{"added":1,"removed":0},"window:touchend":{"added":1,"removed":0},"window:touchcancel":{"added":1,"removed":0},"window:mousedown":{"added":1,"removed":0},"window:mouseup":{"added":1,"removed":0},"window:click":{"added":1,"removed":0},"window:auxclick":{"added":1,"removed":0},"window:dblclick":{"added":1,"removed":0},"window:contextmenu":{"added":1,"removed":0},"AudioBufferSourceNode:ended":{"added":32438,"removed":32376}}}
{"kind":"delivery-probe","label":"aged-15m","dispatchedAt":914276.3999999762,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 914126.400 ms arrived behind the confirmed scoring frontier at 914221.200 ms","rejected":true}
{"kind":"delivery-probe","label":"fresh-control","dispatchedAt":3127.2999999523163,"before":null,"after":"Scoring stopped to preserve reliable results: MIDI event at 2977.300 ms arrived behind the confirmed scoring frontier at 3074.300 ms","rejected":true}
```

### alloc-medium

```jsonl
{"kind":"alloc","variant":"single","startLatencyMs":260,"before":{"heap":9571860,"wasm":2424832},"during":{"heap":10570304,"wasm":2490368,"notes":480},"after":{"heap":10505936,"wasm":2555904}}
{"kind":"alloc","variant":"continuous","startLatencyMs":279,"before":{"heap":9573176,"wasm":2424832},"during":{"heap":10580136,"wasm":53608448,"notes":480},"after":{"heap":7525756,"wasm":53608448}}
```

### alloc-dense

```jsonl
{"kind":"alloc","variant":"single","startLatencyMs":331,"before":{"heap":21869312,"wasm":3670016},"during":{"heap":23923492,"wasm":4653056,"notes":2048},"after":{"heap":10657696,"wasm":4653056}}
{"kind":"alloc","variant":"continuous","startLatencyMs":358,"before":{"heap":21861792,"wasm":3670016},"during":{"heap":23098328,"wasm":293076992,"notes":2048},"after":{"heap":7735820,"wasm":293076992}}
```

### history

```jsonl
{"kind":"history","before":{"count":0,"bytes":2,"observed":[]},"after":{"count":3,"bytes":100817,"observed":[64,64,64]},"runs":3,"bytesPerRun":33605,"bytesPerObservedHit":525.078125,"observedPerRun":64}
```
