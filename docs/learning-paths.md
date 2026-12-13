# Learning Paths — domain/data layer (stage 1 of 3, issue 165)

Stage 1 of the Learning Paths parent specification (#164). This document records
the path definition format, design decisions and the exact selector contract
that stage 2 (modal/navigation) and stage 3 (scoring-flow integration) build
on. Stage 1 ships **no visible UI and no transport changes**.

## Where it lives

`web/src/learning_paths.rs`, a crate-internal module of the `rudiment-web`
binary, declared in `web/src/main.rs`. It is presentation-free: no SVG, DOM,
viewport or transport dependencies. It reuses the existing canonical data:

- **Catalogue** — `builtin_catalogue()` in `main.rs` parses the authoritative
  versioned manifest `web/public/exercises/rudiments/manifest.json`
  (issues 116/122). No MIDI, titles or IDs are duplicated here.
- **History** — locally saved performance records (`SessionRecord`) loaded from
  IndexedDB via the existing bridge into the `history` signal. Selectors take
  `&[SessionRecord]` as a plain slice, so any existing launch flow's saved
  scores (Library, startup paradiddle, imports of catalogued assets) count.
- **Stars** — `rudiment_core::performance_rating` is the only rating source;
  this layer introduces no second scoring system.

## Path definition format

Two committed paths, defined declaratively with stable IDs:

```text
LearningPathDefinition { id, title, description, stages }
LearningStageDefinition { id, title, exercise_ids }   // canonical built-in IDs, curated order
```

### `foundations` — "Foundations → Advanced"

Three stages, a deliberately curated sequence over **all 30 non-PAS catalogue
exercises** (17 fundamentals + the canonical startup paradiddle + 12 routines),
each appearing exactly once:

| Stage ID                  | Title        | Contents (practice order) |
| ------------------------- | ------------ | ------------------------- |
| `foundations-beginner`    | Foundations  | Singles across subdivisions, doubles from eighths to sixteenths (the sixteenth-note doubles bridge before the combined transition), the singles→doubles transition, the canonical `single-paradiddle`, eight-on-a-hand, kick coordination, accent displacement, basic grooves, beginner warm-up. |
| `foundations-intermediate`| Developing   | Triplets, kick at speed, accent displacement sixteenths, accent/ghost control, moving-kick and fill grooves, then the structured pyramids (including beginner-labelled pyramids as consolidation and the intermediate full pyramids as bridges) and the intermediate warm-up. |
| `foundations-advanced`    | Advanced     | The three Advanced-labelled capstones: advanced subdivision pyramid, advanced coordination pyramid, advanced warm-up. |

Ordering is pedagogical, **not** a sort by manifest difficulty: grooves sit
where they are musically introduced, beginner-labelled pyramids act as
intermediate-stage consolidation, and the advanced stage contains only
Advanced-labelled entries. The intermediate-labelled `f06_doubles_sixteenths`
sits in the beginner stage deliberately: it consolidates RRLL sticking at
sixteenth-note density before `w09_singles_to_doubles` combines both changes.
Catalogue difficulty is independent of pathway placement.

### `pas-40` — "PAS 40"

Derived, not duplicated: all 40 entries carrying a `pas_number`, sorted by the
manifest's `pas_learning_order` (ties broken by PAS number), so the learning
sequence can never drift from the library. Official PAS numbering and metadata
are untouched. Stages are consecutive runs by catalogue difficulty with stable
IDs `pas-beginner` (6), `pas-intermediate` (12), `pas-advanced` (22) — the same
beginner/intermediate/advanced grouping the library already displays.

## Completion rule and recommendation

- A step is **complete only at exactly 3 gold stars**, taken from the
  *best-ever saved* performance result (`max` over history). 0/1/2 stars or
  unattempted ⇒ incomplete. A weaker later performance can never erase an
  earlier completion.
- `next_recommended_step(path_id, history)` returns the **first step in path
  order** whose best-ever result has fewer than 3 stars — not the last visited
  or highest attained step. It returns `None` once every step is complete.
- White/mastery awards keep their existing display semantics; this layer only
  counts the three gold stars the result view already shows.

## Selector contract (for stage 2 and stage 3)

```rust
learning_paths() -> &[LearningPathDefinition]           // enumerate paths
path(path_id) -> Option<&LearningPathDefinition>        // one path by stable ID
path_steps(path_id) -> Option<Vec<PathStep>>            // ordered, catalogue-backed steps
catalogue_entry(exercise_id) -> Option<&BuiltinRudiment>// step → catalogue metadata
best_gold_stars(exercise_id, history) -> u8             // best-ever 0–3 gold stars
step_status(step, history) -> StepStatus                // Unattempted | Attempted{best_stars} | Completed
path_progress(path_id, history) -> Option<PathProgress> // {completed_steps, total_steps, percent}
next_recommended_step(path_id, history) -> Option<PathStep>
path_complete(path_id, history) -> bool                 // ≥1 step and all 3-star
```

`PathStep { path_id, stage_id, stage_index, position, exercise_id,
pas_number }`. `path_steps` positions are stable 0-based indices in path order;
stage 2 can key navigation, progress visuals and Continue/launch to these.

## Identity, versions and deterministic fallbacks

- A history record matches a built-in exercise when its `exercise_id` equals
  the manifest's stable ID, **or** its content hash matches the catalogued
  asset hash (reusing `exercise_hash_matches`, which covers the paradiddle
  legacy-hash alias from issue 122 and personal imports of the same asset).
  Prior history recorded before launch therefore counts.
- Only records under the current `SCORING_VERSION` count, mirroring the
  existing high-score rule: scores from retired scoring versions are not
  comparable and would misstate stars.
- Unscored/aborted records (missing `score`) contribute nothing; missing,
  empty or corrupt history yields 0 stars and `Unattempted`, never a panic.
- Unknown/retired exercise IDs are dropped when steps resolve; repeated IDs
  collapse to their first occurrence. Committed definitions are pinned by
  tests against the current manifest, so drift fails the build before the
  fallbacks ever engage.
- Unknown path IDs make every selector return `None`/`false`/`0`
  deterministically.

Shared exercises (e.g. `single-paradiddle` in Foundations, or the same PAS
entry reached from both paths in stage 2) derive the same best score from the
same history and contribute independently to each path's progress.

## Stage 3 integration (issue 167)

Stage 3 wires the selectors into the result dialog without touching the
scoring engine or the results view itself:

- `load_bundled_path_step` records the originating path in a session-only
  `learning_path_origin` signal via the `pending_path_load` handoff; any other
  exercise load (library, import, restore) clears it, so only path-initiated
  runs carry path context.
- A fresh performance launched from a path adds an unobtrusive
  `.learning-path-result` aside to the result dialog: the path title and the
  best-ever gold stars and path progress (recomputed live from the saved
  history). Issue 181: the progression action belongs to a three-star result
  only — a prominent **Next exercise** action labelled with the next step's
  name, beside a short, visible automatic-advancement countdown that can be
  paused, resumed or cancelled. Both share one advancement entry point, so
  selecting the manual action (immediately available, never waiting for the
  countdown) and a countdown expiry can never advance twice. Results below
  three stars show the context without any progression action or automatic
  advancement, keeping the established retry controls, and **Open learning
  paths** remains the action when the path is complete. The result cards,
  chart and saved history are untouched; any dismissal or exercise load
  disarms a pending countdown.
- Historical results opened from the statistics dialog never show the
  context; the recommendation rule itself lives entirely in the stage-1
  selectors (first step with a sub-three-star best).

## Tests

`cargo test -p rudiment-web --locked learning_paths` (15 tests) covers:
catalogue validation and no duplicate steps, Foundations stage order and full
non-PAS coverage, the sixteenth-note doubles bridge's stage and order before
the singles→doubles transition, PAS 40 exactly-40 in `pas_learning_order` with
official numbering preserved, initial user, 0/1/2/3-star boundary, recommendation
position with later attempts, weaker subsequent performances, all-complete,
unknown path/retired IDs, missing/aborted/stale-version/foreign records, and
shared-exercise identity across paths.

`npx playwright test tests/e2e/learning-paths.spec.ts` additionally covers the
integrated journey (issue 167): path-initiated performance shows path context
and a next action that loads the recommended exercise without autoplay and
preserves the saved run, historical results show no context, and the
recommendation advances only after a three-star best (a 2-star best keeps the
current step).
