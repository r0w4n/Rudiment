# Runtime degradation independent validation #348 - evidence appendix

Companion to the technical report and executive summary. All measurements are software timings from headless Chrome on Apple M4 / macOS 26.6.2, not physical audio/display latency.

## Environment and revision

- Audited commit: `7b0a067dcc3997b02fa0d90a01bf54fd571e2aca` (clean `origin/main`).
- Independent branch: `codex/independent-validation-348`.
- Chrome: system Google Chrome headless via Playwright 1.65.0, 1440x900.
- Node 22.23.1; Rust 1.99.1; Trunk 0.22.1; npm ci performed in worktree.
- Production build made with `npm run build` in the worktree (1m 06s).
- Savant branch reviewed: `origin/investigate/348-runtime-degradation` at `c4b0822`.

## Exact reproduction commands

All commands run from `/Users/rowan/Documents/github/rudiment-worktrees/independent-validation-348`.

```sh
npm ci
npm run build
cargo test -p rudiment-core --locked

# Native scorer scaling
cargo run -p rudiment-core --locked --release --example _iv_scale
cargo run -p rudiment-core --locked --release --example _iv_scale2

# Browser measurements (temporary specs, removed before commit)
npx playwright test tests/e2e/iv-alloc.spec.ts
npx playwright test tests/e2e/iv-churn.spec.ts
npx playwright test tests/e2e/iv-history.spec.ts
```

## Raw measurements

### Alloc (WASM linear memory, MB)

```
WASM_MB medium 1 before-start 2.31
WASM_MB medium 1 start+3s 2.38
WASM_MB medium inf before-start 2.31
WASM_MB medium inf start+3s 51.13
WASM_MB dense 1 before-start 3.50
WASM_MB dense 1 start+3s 4.25
WASM_MB dense inf before-start 3.50
WASM_MB dense inf start+3s 279.50
```

### Churn (100 cycles, medium, infinite loops)

```
CHURN cycle=1   wasm=51.06 heap=11.97 dom=6151
CHURN cycle=10  wasm=64.25 heap=12.33 dom=6151
CHURN cycle=20  wasm=64.25 heap=12.54 dom=6151
CHURN cycle=30  wasm=64.25 heap=12.60 dom=6151
CHURN cycle=40  wasm=64.25 heap=12.72 dom=6151
CHURN cycle=50  wasm=64.25 heap=12.76 dom=6151
CHURN cycle=60  wasm=64.25 heap=12.85? (recorded 12.75) dom=6151
CHURN cycle=70  wasm=64.25 heap=12.82 dom=6151
CHURN cycle=80  wasm=64.25 heap=12.85 dom=6151
CHURN cycle=90  wasm=64.25 heap=12.86 dom=6151
CHURN cycle=100 wasm=64.25 heap=12.88 dom=6151
```

### History

```
HISTORY_SIZES [{"db":"rudiment","store":"sessions","bytes":13979,"observed":0,"results":64,"title":"Performance Small"}]
```

### Native scorer scaling (microseconds)

```
expected=480 observed=2000 early_p50_us=5.7 late_p50_us=7.4 p95_us=8.4 max_us=25.4
expected=480 observed=20000 early_p50_us=10.6 late_p50_us=24.1 p95_us=29.9 max_us=273.0
expected=3840 observed=2000 early_p50_us=10.4 late_p50_us=10.5 p95_us=10.7 max_us=25.2
expected=3840 observed=20000 early_p50_us=17.2 late_p50_us=33.4 p95_us=39.4 max_us=89.2
expected=115200 observed=2000 early_p50_us=289.4 late_p50_us=292.8 p95_us=304.6 max_us=391.0
expected=115200 observed=20000 early_p50_us=292.5 late_p50_us=296.5 p95_us=308.5 max_us=998.6
```

## Diagnostic source (temporary, removed before commit)

### Native example _iv_scale.rs (abridged)

```rust
// Builds expected hits at 125 ms spacing (0.25 beat at 120 BPM), feeds
// observed_count hits (modulo expected_count), records advance_event_time +
// observe + take_feedback_update per iteration. See report section 4.
```

### Native example _iv_scale2.rs (abridged)

```rust
// Feeds observed_count sequential hits at 125 ms spacing extending over time,
// exercising retained observed growth. See report section 4.
```

### Browser spec iv-alloc.spec.ts (key parts)

```js
// Captures WebAssembly.Memory via WebAssembly.instantiate/instantiateStreaming hooks:
function capture(result) {
  const mem = result?.instance?.exports?.memory || result?.exports?.memory;
  if (mem && mem.buffer && !instances.includes(mem)) instances.push(mem);
  bytes = instances.reduce((s,x)=>s+(x.buffer?.byteLength||0),0);
  return result;
}
```

### Browser spec iv-churn.spec.ts (key parts)

```js
// 100 cycles: load medium, select infinite loops, start, wait 300 ms, stopAudio.
// Every 10 cycles: read __wasmBytes, force GC via CDP, read Runtime.getHeapUsage,
// count document.getElementsByTagName('*').length.
```

### Browser spec iv-history.spec.ts (key parts)

```js
// Start practice on small fixture (1 loop), wait for completion, then enumerate
// IndexedDB databases/stores and JSON-stringify each record.
```

## Execution ledger

| Step | Result |
| --- | --- |
| Worktree created | success |
| npm ci | success (103 packages) |
| npm run build | success (1m 06s) |
| cargo test -p rudiment-core --locked | success (15 passed) |
| _iv_scale / _iv_scale2 | success |
| iv-alloc.spec.ts | success |
| iv-churn.spec.ts | success (100 cycles, 1.3m) |
| iv-history.spec.ts | success (1 record, 13,979 B) |

## Limitations

- No 60-minute soak was independently reproduced; Savant's run is accepted provisionally.
- iPad/Safari, physical MIDI and presented frames were not measured.
- Instrumentation overhead was not quantified with an enabled/disabled comparison.
- Temporary diagnostic files were removed before commit; their source is reproduced above in abridged form.

## Follow-up evidence

### WASM reuse
```
REUSE medium-inf wasm=51.06
REUSE dense-inf wasm=323.44
REUSE small-1 wasm=323.44
REUSE medium-inf-2 wasm=323.44
REUSE dense-inf-2 wasm=323.44
```

### 500-cycle churn
```
CHURN500 cycle=1 wasm=51.06 heap=11.974 dom=6151
CHURN500 cycle=50 wasm=77.44 heap=13.179 dom=6151
CHURN500 cycle=100 wasm=77.44 heap=12.873 dom=6151
CHURN500 cycle=150 wasm=77.44 heap=13.432 dom=6151
CHURN500 cycle=200 wasm=77.44 heap=13.598 dom=6151
CHURN500 cycle=250 wasm=77.44 heap=13.712 dom=6151
CHURN500 cycle=300 wasm=77.44 heap=13.415 dom=6151
CHURN500 cycle=350 wasm=77.44 heap=13.802 dom=6151
CHURN500 cycle=400 wasm=77.44 heap=13.463 dom=6151
CHURN500 cycle=450 wasm=77.44 heap=13.517 dom=6151
CHURN500 cycle=500 wasm=90.63 heap=14.014 dom=6151
```

### History with observed hits
```
HISTORY2 [{"bytes":31977,"observed":63,"results":95,"title":"Performance Small","observedBytes":8844,"resultsBytes":22516}]
```

### Playhead (15-min run, abridged)
Minute 0: currentAudioBeat=119.866, overlayBeat=119.087 (offset ~0.78 beats).
Minute 1: currentAudioBeat=240.168, overlayBeat=0.016 (overlay wrapped at loop boundary).
