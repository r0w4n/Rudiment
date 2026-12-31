# Zero to Hero published stages (Z03a, #718; stages 4+ published incrementally)

The existing Learning Paths overview now shows a **Zero to Hero** card first,
ahead of the five focused paths (#761). Its Continue button opens the published
route through the same roadmap dialog, library loader, result context,
automatic advancement and persisted active-pathway settings as the focused
paths. The five focused paths in `learning_paths()` are unchanged.

## Published route

Stages 0–10 resolve from Z01 through Z02:

| Stage | Title                               | Primary occurrences | Named outcomes                                                                                                               |
| ----: | ----------------------------------- | ------------------: | ---------------------------------------------------------------------------------------------------------------------------- |
|     0 | Pulse                               |                   1 | even quarter-note pulse (F01)                                                                                                |
|     1 | Subdivisions                        |                  13 | eighths, triplets, sixteenths, doubles, transitions                                                                          |
|     2 | Rests and feet                      |                  14 | counting rests/offbeats, quarter-kick anchor, limb reading                                                                   |
|     3 | Backbeat                            |                   9 | quarter/eighth backbeat, kick variation, ghost dynamics                                                                      |
|     4 | Displacement and dynamics           |                  46 | accent displacement, isolated soft-stroke bridge, kit ghost transfer, rudiment consolidation                                 |
|     5 | Phrases and fills                   |                   7 | phrase groove/fill recovery, two-bar resolution, single paradiddle pickup inside an eight-bar phrase                         |
|     6 | Independent systems                 |                   9 | changed-cycle L03 reading, foot transfer, pedal-only/simultaneous foot decisions, eight-bar phrase consolidation             |
|     7 | Contrasting feels and orchestration |                   6 | straight sixteenth/shuffle contrasts, open-hat closure, displaced opening, ride pulse transfer, crash fill recovery          |
|     8 | Compound time and swing             |                   7 | 6/8 pulse grouping, rest reading and kit backing; swing ride skip notes, changed phrase, pedal 2/4 and sparse snare transfer |
|     9 | Comping and coordination            |                   4 | displaced snare responses, long silences, kick response transfer, complementary snare/kick four-limb comping                 |

The route has 128 occurrence steps (stages 0–10; Z04a adds the stage 4 soft-stroke bridge, Z04b adds the stage 5 fill-recovery studies, Z04d adds the stage 6 independent-foot studies, Z04e adds the stage 7 feel/orchestration studies, Z05a adds the stage 8 6/8 compound studies, Z05b adds the stage 8 swing ride studies and publishes stage 8, Z05c adds the stage 9 comping studies and publishes stage 9, and Z05d adds the three stage 10 integrated performances and publishes stage 10): 119 distinct primary IDs plus nine explicit returns, `stage-3-f07-foot-anchor-return` (F07 revisited in stage 3), the two G02 phrase revisits and the W09 hand-change phrase revisit in stage 5, `stage-6-g04-groove-recovery` (the one-bar fill revisited after stage 5), `stage-7-l03-nested-cycles` (L03’s nested-cycle return in stage 7), `stage-8-g05-swing-transfer` (the G05 shuffle revisited in stage 8 to contrast its unbroken pair with the ride skip-note family), and the stage 9 reading and control returns `stage-9-l04-reading-foot-return` and `stage-9-l04-pedal-control-return`, each with a documented changed demand. It uses three prepared stage-1 PAS entries (PAS01, PAS04, PAS06),
not a PAS sweep. No held-out assessment (`s04_eighth_displacement_assessment`),
optional warm-up or unseen form enters the published route.

## Evidence and flow coverage

Focused Rust tests cover:

- golden occurrence order, objectives, stage evidence, equipment cases and
  no forced PAS sweep;
- no unseen forms, orphan prerequisites, skipped gaps, duplicate mastery or
  revisits counted as new primary coverage;
- fresh history (F01 suggested start), partly mastered from Foundations
  (shared three-gold completion and next step), first launch, direct-launch
  skip without a fake attempt, pad-only and full-kit histories (documented
  fallback vs full kit), reload through the persisted active-pathway setting,
  and the end of the available prefix (no next step, stage 8 complete only
  when both 6/8 and swing outcomes are met, stage 9 equipment alternative,
  missing-outcome reason, bypass and shared-history returns, and the complete
  stage 10 endpoint with honest fixed-study scope text).

```sh
cargo test -p rudiment-web --locked --bin rudiment-web stage_programme
```

Expected: 19 passed (Z02 tests plus the Z03a/Z04a/Z04b/Z04d/Z04e/Z05b/Z05c/Z05d golden/flow tests).

Stage 4 soft-stroke studies author ghost (45) and tap (80) velocity layers. When live
velocity evidence or pad calibration is unavailable, dynamics assessment reports
`Unavailable` and is never penalised; the studies remain timing-only practice.

## Z03b stage map, per-skill evidence and accessible override (#719)

Opening Zero to Hero now shows the stage map from
`stage_programme::stage_map_view`: only published stages (0–10 now; the same view grows without UI changes if
later material is added), the current
recommendation and its reasons, missing outcome evidence, per-stage named
outcomes and skill focus, and a separate pool-wide weighted skill-mastery
section. Each step shows role, named outcome, equipment requirement,
optional alternatives (explicitly "do not award kit evidence"), unavailable
equipment when applicable, non-colour status text, and a **Start anyway**
direct launch button with advisory override text. Held-out probes, optional
warm-ups and future-stage occurrences are neither titled nor launchable.
Results from a journey performance include **Back to stage map · Stage N**,
which returns to the stage map focused on that stage.

Focused domain and browser checks:

```sh
cargo test -p rudiment-web --locked --bin rudiment-web stage_programme
cargo test -p rudiment-web --locked --test stage_map
cargo test -p rudiment-core --locked --lib
npm run build
npx playwright test tests/e2e/stage-map.spec.ts --project=desktop-chrome
node --test tests/unit/test-coverage-policy.test.mjs
```

Expected results in this checkout:

- `stage_programme`: 19 passed (including shared exercise/revisit counting,
  weaker later score, unavailable equipment and optional alternatives,
  direct override with no completion, resume/stale saved pathway recovery,
  malformed mapping rows, and the growing 4-to-11-stage fixture).
- `stage_map`: 4 passed.
- `rudiment-core --lib`: 495 passed.
- `stage-map.spec.ts`: 3 passed (keyboard/focus, accessible names,
  non-colour status, narrow phone and tablet layouts with no clipping,
  direct start without completion, stale saved position recovery, and return
  from results to the intended stage).
- Coverage policy test: 4 passed.

## First in the list, one scroll region, on-demand detail (#761)

Owner play-test feedback: the stage-map page tried to do too much at once.
The presentation now follows the other pathways' simpler format:

- **Ordering.** The Zero to Hero card is the first learning path in the
  overview, ahead of the five focused paths. The five `learning_paths()`
  definitions stay in their stable order; only the overview rendering
  (`web/src/pathway_ui.rs`) leads with the journey.
- **One scroll region.** The modal body (`.modal-shell-body`) is the only scroller.
  The capped inner regions are gone: `.stage-map-scroll` became the plain
  `.stage-map-stage-list` container, and `.learning-path-steps` (the focused
  paths' roadmap) lost its own `max-height`/`overflow` cap. The
  scroll-into-view effects (`scroll_modal_element_into_view`) move the modal
  itself, never the page behind it. A stage section taller than the modal
  top-aligns instead of bottom-aligning, and a stage that fits beside the
  recommendation aligns to the recommendation so both where you are and what
  to play next stay visible (review regression for tall stages).
- **Simple stage sections.** Each stage reads like the other pathways'
  sections: header (number, title, status), primary progress, then its steps.
  Step cards stay scannable — title, status, role and the **Start anyway**
  launch — and the recommendation keeps the next step and its override in
  plain sight.
- **Detail on demand.** The why list, the missing-evidence register, named
  stage outcomes, per-stage skill focus, pool-wide weighted mastery and each
  step's equipment/advisory notes render behind native `<details>`
  disclosures, collapsed until asked for. Each step disclosure carries a
  distinct accessible name (`Details for <step title>`). Stage, evidence,
  gate and override logic is untouched.
- **Controls stay reachable.** Because the modal itself scrolls, the modal
  header and the roadmap detail head stay sticky: Close, Back and Exit remain
  visible while the modal is scrolled to a recommendation or stage.
- **Focus trap.** `trapDialogTab` (`web/js/bridge.js`) now counts `summary`
  toggles among the dialog's focusable elements, so Tab cannot escape past a
  collapsed disclosure; the spec wraps from the last disclosure to Close and
  back with Shift+Tab.
- **Test coverage.** The stage-map spec also covers the short-viewport
  top-align fallback for tall stages, explicit collapsed-state checks for the
  stage and pool skill disclosures, and the sticky controls while scrolled.

Focused browser checks (add `tests/e2e/learning-paths.spec.ts` when the
roadmap scroll behaviour itself changed):

```sh
npx playwright test tests/e2e/stage-map.spec.ts tests/e2e/learning-paths.spec.ts --project=desktop-chrome
node --test tests/unit/test-coverage-policy.test.mjs
```

The stage-map spec covers the ordering, the single-scroll structure (no
descendant of the dialog carries its own scrollable overflow), the
collapsed-by-default disclosures with their open affordances, the sticky
controls, the tall-stage scroll fallback, and the unchanged direct-start,
override and stage-return flows.
