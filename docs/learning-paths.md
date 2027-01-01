# Learning Paths — domain/data layer (stage 1 of 3, issue 165; pool views, issue #499)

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

Five committed paths, defined declaratively with stable IDs. A pathway is a
**view over the shared exercise pool**, not a private exercise list:

```text
LearningPathDefinition { id, title, description, view, stages }
PoolView { selection, ordering, pins, excludes, curated_order, family_order }
SelectionRule { source, skill_tags: [WeightedSkillTag], difficulty: Option<CompositeRange> }
OrderingRule { Curated | Composite(SkillTag) }
PoolPin/PoolExclude { exercise_id, reason }
LearningStageDefinition { id, title, selector, focus_skill, focus_exception }
StageSelector { Take(Option<usize>) | HandBand(Difficulty) | Features([FeatureBound]) }
```

Selection filters pool entries by source (all/PAS/non-PAS), required weighted
skill tags and an optional inclusive composite-difficulty range. Ordering is
either the curated sequence or per-skill composite difficulty with the curated
sequence as tie-break. Pins are explicit pedagogical inclusions; exclusions
always win, including over a pin. Stage selectors then group the ordered view
(`Take` claims the next N steps, `HandBand` claims a catalogue difficulty band,
`Features` claims entries whose computed difficulty features satisfy every
inclusive bound). A `FeatureBound` names one computed feature and an optional
inclusive `min`/`max`; bounds lists must be non-empty, finite and non-inverted,
and entries without a stored difficulty profile never match. The curated order
ranks view members; it does not decide membership. A `family_order` lists one
teaching family in authored order: under composite ordering its entries sort as
a block at the first entry's difficulty position, so an extended variant cannot
overtake the entry it extends when the composite scores it lower. It too only
orders the view, and its members must already be selected.

Prerequisites are pool-wide metadata, not path-local ordering: a displayed step
whose prerequisite sits later in the same path (or in another pathway) is still
gated by the recommendation, which only offers it once the prerequisite has
been mastered.

### `foundations` — "Foundations → Advanced"

Three stages, a deliberately curated **30-exercise Foundations subset** (17
fundamentals + the canonical startup paradiddle + 12 routines), each appearing
exactly once. The 30-item subset is not the whole non-PAS catalogue: reading,
limb-system and generated groove studies live in their own focused paths and in
the cross-path Zero to Hero playlist (`web/src/learning_paths/zero_to_hero.rs`). That
playlist has 119 teaching steps (118 required progress because PAS04 is an
optional unscored technique lesson). The four matched assessment probes
(`s01_pulse_omission_assessment`, `g03_backbeat_ghost_control_assessment`,
`s04_eighth_displacement_assessment` and
`l04_independent_foot_transfer_assessment`) are not steps in it: they stay in
the manifest and matched-probe bank for assessment and inspection, and are
excluded from teaching routes, pins and resolved pathway views.

| Stage ID                   | Title       | Contents (practice order)                                                                                                                                                                                                                                                                                  |
| -------------------------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `foundations-beginner`     | Foundations | Singles across subdivisions, doubles from eighths to sixteenths (the sixteenth-note doubles bridge before the combined transition), the singles→doubles transition, accent displacement, the canonical `single-paradiddle`, eight-on-a-hand, kick coordination, basic grooves, beginner warm-up.           |
| `foundations-intermediate` | Developing  | The beginner subdivision pyramid as a recap of known subdivisions, triplets, kick at speed, accent displacement sixteenths, accent/ghost control, moving-kick and fill grooves, then the remaining structured pyramids (including the intermediate full pyramids as bridges) and the intermediate warm-up. |
| `foundations-advanced`     | Advanced    | The three Advanced-labelled capstones: advanced subdivision pyramid, advanced coordination pyramid, advanced warm-up.                                                                                                                                                                                      |

Ordering is pedagogical, **not** a sort by manifest difficulty: grooves sit
where they are musically introduced, beginner-labelled pyramids act as
consolidation, and the advanced stage contains only Advanced-labelled entries.
The intermediate-labelled `f06_doubles_sixteenths` sits in the beginner stage
deliberately: it consolidates RRLL sticking at sixteenth-note density before
`w09_singles_to_doubles` combines both changes. Catalogue difficulty is
independent of pathway placement.

### Curriculum review (issue #355)

The pathway was reviewed exercise by exercise against the actual MIDI note
patterns and sticking text annotations (not titles or tags). Skills were
tracked independently: subdivision (quarters/eighths/triplets/sixteenths/32nds),
sticking (alternating singles, RRLL doubles, paradiddles, long same-hand runs),
accent and ghost dynamics, instrument changes, hand/foot coordination,
simultaneous hits, groove/fill complexity and endurance.

Two ordering corrections came out of the review:

- **Accent control before the accented paradiddle.** `single-paradiddle` is the
  first exercise in the path whose MIDI is accented (110 on the first note of
  each group against 80 taps), yet the accent-focused `f11` came later. `f11`
  now directly precedes it, so the accent/tap contrast is introduced before it
  is read inside a rudiment; `f12`/`f13` still extend it at sixteenth and ghost
  dynamics later.
- **The beginner subdivision pyramid before triplets.**
  `w03_beginner_subdivision_pyramid` contains only quarter, eighth and
  sixteenth bars. It now opens the Developing stage as a recap of already
  learned subdivisions, before `f03_singles_triplets` introduces triplets and
  the later `w04_full_subdivision_pyramid` combines them.

Other transitions were checked and deliberately left alone:

- `w09_singles_to_doubles` combines a subdivision and a sticking change, but
  both sides were already introduced separately (`f02`/`f04` singles and
  `f05`/`f06` doubles); combining known skills is the point of the exercise.
- `w01_eight_on_a_hand` introduces sustained same-hand runs only after
  alternating singles and RRLL doubles; `w02_hand_count_pyramid` then extends
  that endurance. They are different dimensions, so the later pyramid is not
  required to be strictly harder.
- Kick coordination ramps through `f07`→`f08`→`f09`/`f10`, and the groove/fill
  vocabulary through `f14`→`f15`→`f16`→`f17`; toms first appear in `f17`'s fill,
  which is the only simple tom context in the non-PAS catalogue.
- The remaining pyramid ladder interleaves subdivision and coordination on
  purpose (`w02`, `w06`, `w04`, `w07`, after the opening `w03` recap);
  revisiting an easier exercise after a harder one is consolidation, not a
  regression.
- In the advanced stage `w05` introduces 32nd notes hands-only before `w08`
  adds pedal hi-hat, and `w12` consolidates everything. Pedal hi-hat has no
  earlier non-PAS exercise to reuse, so it stays an advanced-stage introduction
  rather than being duplicated into a speculative bridge.
- The pathway contains no notated rests on its main voices. That is a real
  library-wide gap, but no existing non-PAS exercise can serve as a bridge and
  adding a new catalogue asset is a larger change than this bounded review
  warrants; it is recorded here instead of being silently invented.

The `f06` sixteenth-note doubles bridge from #354 is preserved unchanged.

### `pas-40` — "PAS 40"

Derived, not duplicated: all 40 entries carrying a `pas_number`, sorted by the
manifest's `pas_learning_order` (ties broken by PAS number), so the learning
sequence can never drift from the library. Official PAS numbering and metadata
are untouched. Stages are consecutive runs by catalogue difficulty with stable
IDs `pas-beginner` (6), `pas-intermediate` (12), `pas-advanced` (22) — the same
beginner/intermediate/advanced grouping the library already displays.

### `syncopation` — "Syncopation" (issue #473 stages 1–3, issue #474 stages 4–6)

The pathway is a metadata view, not a new list type. Selection is every non-PAS
pool entry weighted at least 20 for the `syncopation` skill tag plus explicit
PAS pins; ordering is the syncopation composite. Stages are grouped by
**content**, not by position:

| Stage ID                            | Title                       | Content                                                                                                                                                                                                                                      |
| ----------------------------------- | --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `syncopation-on-beat-omissions`     | On-beat omissions           | Quarter-grid two-hand reading where a weak beat (2 or 4) is silent, with no offbeat and no omitted downbeat: the pulse stays on the beat while the player counts through the gap.                                                            |
| `syncopation-strong-beat-omissions` | Strong-beat omissions       | Quarter-grid two-hand reading with exactly one silent bar downbeat, no offbeat and no displaced accent. A single omitted downbeat in four bars is intentional; the stage does not require a majority of omitted downbeats or a PAS rudiment. |
| `syncopation-sparse-offbeats`       | Isolated offbeats           | Quarter-anchored two-hand reading with one or two isolated eighth offbeats (offbeat share above zero and at most 0.5), no omitted downbeat and no displaced accent.                                                                          |
| `syncopation-offbeats`              | Offbeat onsets              | Mixed on-beat/offbeat two-hand reading (offbeat share 0.5–0.8), no rests, no displaced accents, subdivision at most eighths/sixteenths.                                                                                                      |
| `syncopation-rests`                 | Rests and ties              | Omitted downbeats read on two hands without displaced accents; shallow subdivision so deeper material stays in stage four.                                                                                                                   |
| `syncopation-displacement`          | Accent displacement         | Accents moved off the beat on two hands with the downbeat still present.                                                                                                                                                                     |
| `syncopation-sixteenths`            | Sixteenth placements        | Two-hand sixteenth-note material: rolls, drag figures and other deep-subdivision placements.                                                                                                                                                 |
| `syncopation-mixed-phrases`         | Mixed and displaced phrases | Flam, ratamacue and drag phrases combining omitted downbeats with displaced accents.                                                                                                                                                         |
| `syncopation-kit-voices`            | Transfer to kit voices      | Three- and four-limb material: the groove fundamentals and kit warm-ups, applied across the kit.                                                                                                                                             |

Each stage is a `Features` selector over computed difficulty features, so a
stage's membership matches its title even when composite order does not follow
those categories. Content that matches no stage fails pathway validation
rather than being silently mislabelled.

The original entry stage kept on-beat onsets as the pulse anchor because,
outside the groove fundamentals, no existing syncopation-tagged exercise was
on-beat-dominant. That pool gap is now filled by the two authored entries above;
the offbeat stage still follows them because the non-PAS pool has no other
purely on-beat reading material. The non-PAS pool now contains the authored
`rest-and-tie-reading` bridge (`s06_rest_reading`, `s06_tie_reading`), but their
pathway placement and prerequisites remain a musical ordering decision under
#873, so they are not tagged into this view yet and the rests stage still pins
PAS rudiments; one exercise may serve several pathways. No exercise is
duplicated under a new ID, and mastery stays shared with Foundations and PAS 40.

The on-beat omission stage is the authored exception to that pool gap:
`s01_on_beat_omission` and `s01_on_beat_omission_placement` are quarter-note
reading entries where a weak beat is silent, so the pulse stays on the beat but
the player must count through the gap. The first omits beat 2 in two
non-adjacent bars; the second moves one of those omissions to beat 4 in the
same bar and restores beat 2. They are distinguished from `f01` (a continuous
quarter pulse) and from a generic groove by their on-beat-only onsets, their
sub-quarter density and their at least two distinct bar patterns.

The strong-beat omission stage continues the same reading line with
`s02_strong_beat_omission` and `s02_downbeat_omission`. The first moves the
bar-3 weak omission to beat 3, restores beat 2 and re-enters on beat 4 while
keeping beat 1 in every bar; the second moves the remaining weak omission to
the downbeat of interior bar 2, restores the preceding beat 4 and re-enters on
beat 2. Both keep 14 attacks, two isolated one-beat gaps and two full bars.
A single omitted downbeat in four bars is deliberate: the stage is bounded
above just below half the bars, so it neither duplicates the later rests stage
(which requires a majority of omitted downbeats) nor requires a PAS rudiment.

The sparse-offbeat stage adds the first eighth offbeats to that same reading
line: `s03_isolated_offbeat` copies all 14 quarter onsets and both weak-beat
omissions from `s01_on_beat_omission_placement`, then adds one isolated offbeat
at 1& in each previously full bar. `s03_isolated_offbeat_placement` moves only
the bar-4 offbeat from 1& to 2&; the bar-2 offbeat stays at 1&. Both keep 16
attacks, two isolated offbeats in separate bars and no other subdivision, so
the offbeat share is 2/16 (0.125): above zero, below the dense offbeat stage's
0.5 floor and far below continuous eighths. The stage is placed after the
strong-beat entries when they are present, but its exercises do not require
them: the progression parent is the on-beat line, so the strong-omission family
is a parallel lesson rather than an asset dependency.

The same stage continues with the S04 displacement pair. `s04_eighth_displacement`
takes `s03_isolated_offbeat_placement` and delays one sounded beat-3 quarter to
the empty 3& in the same bar; `s04_eighth_displacement_placement` keeps that
change and delays beat 3 in a second distinct bar. Each step is exactly one
removed quarter and one added adjacent eighth: the two inherited offbeats,
both inherited weak-beat gaps, every other attack and the 16-hit total are
preserved. `s04_eighth_displacement_assessment` is a matched equal-demand
parallel form, applying the same two delays to the complementary bars. It has
the same meter, grid, tempo, voice, technique, hand band, 16 attacks, four
offbeats, four missing quarters and identical measured difficulty features as
the B study, but a different ordered reading fingerprint. It is assessment-only
material and is explicitly excluded from the teaching view, so it is never a
third teaching step or a next-step recommendation.

The ordered on-beat reading families (weak omission, strong omission, sparse
offbeat) are declared in `web/src/learning_paths/syncopation.rs`; a new family
appends to the order, so current stage membership never depends on a future
branch.

The kit-transfer stage reuses the groove fundamentals and `w11`/`w12` rather
than inventing new IDs, so the same saved result completes them in Groove,
Foundations and Syncopation alike. The later stages carry explicit
`focus_exception` reasons where the all-skill calibration mean or the
syncopation composite dips for a pedagogical reason. A dedicated calibration
test requires every stage after the first six to beat the earlier stages'
syncopation composite unless it declares such an exception, and requires the
second half to beat the first overall.

### `limb-independence` — "Limb Independence" (issue #475 stages 1–2, issue #476 stages 3–4, issue #477 stages 5–6)

The pathway shell is a metadata view over the shared pool: selection is every
non-PAS entry weighted at least 20 for the `limb-independence` skill tag,
ordering is that skill's composite, and stages are grouped by content. The L03
three-limb family is listed in `family_order` so the base entry precedes its
offbeat variant even though the composite scores the variant lower.

| Stage ID                              | Title                     | Content                                                                                                                                                                                                                                        |
| ------------------------------------- | ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `limb-independence-single-reader`     | Single-limb reading       | One limb reads a changing quarter line over a fixed quarter-note pulse: no offbeat, simultaneous hits ≥ 0.9, at most two limbs and no subdivision deeper than quarters. The hand reads first; the foot takes the same line as a role transfer. |
| `limb-independence-ostinato`          | On-beat ostinato          | Foot ostinato under a hand line, on-beat dominant (offbeat share ≤ 0.4) with simultaneous hits (≥ 0.5) on at most three limbs at a shallow subdivision (≤ 2).                                                                                  |
| `limb-independence-reading`           | Independent reading line  | The same three-limb setup with the reading line moving off the beat (offbeat share ≥ 0.5) while a simultaneous anchor remains (≥ 0.3), so the hands stop tracking the foot without becoming fully alternating.                                 |
| `limb-independence-third-limb`        | Third alternating limb    | The offbeat line spread across three limbs with little simultaneous striking (≤ 0.3), so the second and third limbs alternate independently.                                                                                                   |
| `limb-independence-pyramid`           | Coordination pyramids     | Sustained three-limb pyramids at a deeper subdivision (≥ 4) with a strong ostinato anchor (≥ 0.9) and a longer reading line than the warm-ups.                                                                                                 |
| `limb-independence-hi-hat-pedal`      | Hi-hat pedal coordination | The fourth limb joins as a pedal hi-hat (four independent patterns), still striking together often (simultaneous hits ≥ 0.5).                                                                                                                  |
| `limb-independence-advanced-ostinato` | Advanced ostinato         | Four independent limbs over a strong repeating anchor (ostinato load ≥ 0.9) with displaced accents (≥ 0.5), so the ostinato survives while the reading line moves against it.                                                                  |

Groove fundamentals are excluded: groove is musical application, not a
preparatory drill. Each stage adds one principal dimension: a single reader
against a quarter anchor, then isolated offbeats and reading independence, then
a third alternating limb, then a sustained pyramid, then a pedal fourth limb,
then displacement over the advanced ostinato.

The first stage is deliberately narrow so the two-limb reading family resolves
in teaching order. `l01_two_limb_reading` plays the complete ordered reading
line of `s01_on_beat_omission_placement` on one hand over all sixteen kick
quarters; `l01_two_limb_reading_offbeat` adds only the two isolated offbeats of
`s03_isolated_offbeat` on the same hand. The composite ranks the second lower
because simultaneous hits fall when the offbeats appear, so the single-reader
stage claims the first entry and the ostinato stage begins with the second:
the real selectors resolve A then B without a private list or a weakened
threshold.

`l02_two_limb_foot_reading` and `l02_two_limb_foot_reading_offbeat` then
transfer the same reading lines to the right foot: the left hand takes over the
quarter pulse while the foot inherits every corresponding reading onset and
silence, including the two isolated offbeats in the second entry. The extracted
fingerprints are matched per instrument, so the inverse role mapping
reconstructs both L01 studies; an unchanged L01 performance relabelled as foot
reading, or a shuffled kick line with the same number of attacks, is rejected.
The entries resolve once each in the same first two stages, after their L01
sources, because the composite ties and the stable ID breaks the tie. Their
equipment declarations require a bass drum and pedal, and the practice-pad
fallback still needs a bass-drum pedal: a hands-only pad does not award
foot-reading evidence.

Core exercises carry their equipment requirements and non-pedal fallbacks in
canonical pool metadata (`EquipmentProfile`), not in pathway-local flags.
`w08` requires a hi-hat pedal and `w12` requires hi-hat plus pedal; both declare
a practice-pad fallback, so a learner without a pedal is still offered the
stages through `path_steps_with_equipment`, while a learner with no equipment
is offered nothing. The fallback selection is validated through the pathway's
resolved view rather than a separate list.

Each exercise's canonical difficulty profile records `ostinato-load` and
`reading-line-load` separately (the most repetitive limb's bar-pattern
consistency versus the least repetitive limb's variation), so a fixed anchor
and a moving reading line are distinguishable instead of collapsing into one
coordination value. The third and fourth stages declare focus exceptions
because simultaneous hits fall as the reading line becomes independent, and the
advanced-ostinato stage declares one because displacement lowers the composite
even though it is harder; the composite weights simultaneous hits as
difficulty. The pedal-coordination stage clears the earlier stages' composite
without an exception.

### `groove` — "Groove" (issues #478, #479 and #480)

Groove is **musical application**, not a preparatory drill: it consumes the
limb-independence and syncopation foundations and reuses their exercise IDs
rather than duplicating them. The pathway is a metadata view over the shared
pool: selection is every non-PAS entry weighted at least 20 for the `groove`
skill tag, ordering is that skill's composite within authored family blocks,
and stages are grouped by content.

| Stage ID                   | Title                         | Content                                                                                                                                                                                                                                  |
| -------------------------- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `groove-backbeat`          | Backbeat foundation           | Quarter-note hi-hat with kick and snare stating the backbeat; all limbs land together (subdivision depth ≤ 1, simultaneous hits ≥ 0.5).                                                                                                  |
| `groove-steady-hat`        | Steady hi-hat                 | Continuous eighth-note hi-hat with the kick still on the beat (subdivision depth ≥ 2, offbeat share ≤ 0.35, at most three limbs, no odd groupings).                                                                                      |
| `groove-kick-variation`    | Kick placement variation      | The kick leaves the downbeat while the coincident straight-eighth hat keeps moving across three limbs (offbeat share ≥ 0.35, simultaneous hits ≥ 0.7, subdivision depth ≤ 2), with no dynamic accents yet (accent/ghost contrast ≤ 0.1). |
| `groove-dynamics`          | Snare accents and ghost notes | One-bar accent and ghost-note material (accent/ghost contrast ≥ 0.2, phrase length ≤ 1), the stage where MIDI velocity is assessed.                                                                                                      |
| `groove-fills-and-phrases` | Fills and multi-bar phrases   | Straight-grid fills and multi-bar phrases that resolve into the groove without losing the kick pulse (phrase length ≥ 2, no odd groupings).                                                                                              |
| `groove-contrasting-feels` | Contrasting feels             | Sixteenth, triplet-shuffle and four-limb concert feels (subdivision depth ≥ 3), distinguished by canonical `styles:*` tags.                                                                                                              |

Each stage adds one principal dimension: backbeat, then hat independence, then
kick placement, then snare dynamics, then fill/phrase structure, then
subdivision and feel. Each authored family is a block in `family_order`,
anchored at its head's groove composite so an extended variant cannot overtake
the entry it extends:

- G01/G02/G03: the kick addition before its displacement, the two-bar ABAB
  phrase before the four-bar AABB phrase, then the eight-ghost 1& study before
  the sixteen-ghost 1&/3& study (both built on the unchanged f15 hat, kick and
  backbeat).
- G04 (fills and phrases): `g04_fill_transition_1bar` replaces the groove bar
  at the end of each four-bar phrase with a descending snare-and-tom eighth
  fill while keeping the kick on 1 and 3; `g04_transition_two_bar_phrase`
  extends the structure into an eight-bar phrase, keeping the bar-4 fill and
  adding a bar-7 snare pickup leading through the bar-8 fill.
  `f17_groove_and_fill` is reused from
  Foundations/Syncopation rather than duplicated.
- G05 (contrasting feels): `g05_sixteenth_funk_groove` carries `f16`'s moving
  kick and backbeat on continuous sixteenth hats (`styles:funk`);
  `g05_shuffle_groove_jazz` carries `f15`'s kick and backbeat on long-short
  triplet hats, with the offbeat at two-thirds of each beat rather than a
  dotted-eighth spacing (`styles:jazz` marks the introductory shuffle
  subdivision only); `w12_advanced_warmup` remains
  the four-limb advanced capstone (`styles:concert`). The straight-eighth
  foundation keeps `styles:rock`, so the stage contrasts straight eighths,
  straight sixteenths, triplet shuffle and advanced concert feels.

The `styles:*` idiom lives in canonical `metadata.style_tags` (`StyleTag`),
separate from weighted skill tags. The accent/ghost contrast measures
dynamic layers by velocity, so a tap/ghost groove registers contrast without
an accent stroke and cannot be claimed by the earlier kick-placement stage.
The fills stage declares one explicit `focus_exception`: fills and phrases add
phrase structure and fill density rather than another rise in the groove
composite's per-onset density and dynamic axes, so its groove composite dips
while its fills composite and calibration index rise; the contrasting-feels
composite rises again afterwards. The accent/ghost control exercise keeps its
rudiment/syncopation ownership and gains a weighted `groove` tag instead of
being duplicated under a new ID.

Every delivered exercise keeps its canonical metadata, weighted skill tags,
prerequisites, tempo benchmarks and computed difficulty vector. The dynamics
stage's velocity-assessment position is recorded in that metadata, not only in
prose: both `velocity-spread` and `accent-ghost-contrast` are non-zero and
contribute to the groove composite, and the technique tags name accents and
ghost notes. Mastery is shared: the same saved result completes a reused
exercise in Foundations, Syncopation and Groove alike, and the cross-pathway
reuse audit proves no groove exercise duplicates a preparatory exercise under
a new ID.

## Completion rule and recommendation

- A step is **complete only at exactly 3 gold stars**, taken from the
  _best-ever saved_ performance result (`max` over history). 0/1/2 stars or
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
path_steps_with_equipment(path_id, available) -> Option<Vec<PathStep>>
catalogue_entry(exercise_id) -> Option<&BuiltinRudiment>// step → catalogue metadata
best_gold_stars(exercise_id, history) -> u8             // best-ever 0–3 gold stars
step_status(step, history) -> StepStatus                // Unattempted | Attempted{best_stars} | Completed
path_progress(path_id, history) -> Option<PathProgress> // {completed_steps, total_steps, percent}
next_recommended_step(path_id, history) -> Option<PathStep>
next_recommended_step_with_equipment(path_id, history, available) -> Option<PathStep>
path_complete(path_id, history) -> bool                 // ≥1 step and all 3-star
prerequisites_met(exercise_id, history) -> bool
equipment_satisfied(profile, available) -> bool
skill_mastery(history) -> Vec<SkillMastery>             // one entry per SkillTag
skill_mastery_for(skill, history) -> SkillMastery       // {skill, exercises, completed, percent}
validate_pathways() -> Result<(), Vec<PathwayError>>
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
same history and contribute independently to each path's progress. Mastery is
stored once per exercise: completing an exercise counts in every pathway that
contains it and in every skill tag it trains. `skill_mastery` aggregates that
shared per-exercise mastery per skill (weighted by each exercise's skill weight)
so a learner can see strengths and gaps and detour into a focused pathway.
Pathway views are validated at definition time: curated entries must be view
members, pins/excludes must reference real exercises with non-empty reasons,
they cannot conflict, and stage grouping must cover every selected exercise.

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

`cargo test -p rudiment-web --locked learning_paths` (42 tests) covers:
catalogue/metadata validation and no duplicate steps, Foundations and PAS golden
stage membership and order against the pre-migration sequences, the
sixteenth-note doubles bridge's stage and order before the singles→doubles
transition, accent control before the accented paradiddle, the beginner
subdivision pyramid before triplets, PAS 40 exactly-40 in `pas_learning_order`
with official numbering preserved, initial user, 0/1/2/3-star boundary,
recommendation position with later attempts, weaker subsequent performances,
all-complete, unknown path/retired IDs, missing/aborted/stale-version/foreign
records, shared-exercise identity and shared mastery across two pathway views,
the committed Syncopation view's tagged metadata, composite order, six
content-grouped stages (offbeat onsets, omitted downbeats, displaced accents,
sixteenth placements, mixed/displaced phrases, kit transfer), stage 4–6
calibration against stages 1–3 with justified exceptions, shared mastery with
Foundations and PAS 40, the committed Groove view's tagged metadata, two
content-grouped stages and shared mastery with Foundations and Syncopation,
feature-bound stage selection
and validation, prerequisite gating despite display order,
per-tag mastery aggregation, pin/exclude validation and precedence, selection
rules by skill/difficulty, composite ordering, prerequisite and equipment
gating, and stage ordering consistency with each stage's focus composite
(explicit exceptions only).

`npx playwright test tests/e2e/learning-paths.spec.ts` additionally covers the
integrated journey (issue 167): path-initiated performance shows path context
and a next action that loads the recommended exercise without autoplay and
preserves the saved run, historical results show no context, and the
recommendation advances only after a three-star best (a 2-star best keeps the
current step).

## Tempo, limb load and prerequisite review (issue #715)

The reproducible per-ID tempo/limb-load table lives in
[`tempo-limb-load.json`](tempo-limb-load.json) with a readable matrix in
[`tempo-limb-load.md`](tempo-limb-load.md). It measures each exercise at its
foundation, gig-ready and stretch benchmarks with simultaneous hits collapsed
for onset rate, burst rates in the busiest one-second window, hand/foot split,
and shortest grace interval reported separately in milliseconds. Tempo
benchmarks remain within the supported 30-250 BPM transport range and stay
strictly ordered `foundation < gig_ready < stretch`.

- **W09 vs F06.** `f06_doubles_sixteenths` is Intermediate at 60/100/130 BPM
  and teaches RRLL doubles at sixteenth density; `w09_singles_to_doubles` is
  Beginner at 60/80/100 BPM and sits after F06 as a hand-pattern transition
  (its `phrase_length` stays 1 despite the hand changes). The grades are
  retained: F06's faster stretch and sticking demand differ from W09's
  slower transition tempo.
- **F17 vs G04.** `f17_groove_and_fill` is Intermediate at 60/100/130 BPM and
  introduces toms inside Foundations; `g04_fill_transition_1bar` and its
  two-bar extension are Beginner at 60/80/100 BPM and add the ghost-note
  velocity layer and fill-resolution focus in Groove. Grades are retained
  with the role and tempo difference recorded rather than rebanded.
- **F15 to G05 shuffle.** `g05_shuffle_groove_jazz` keeps F15's 60/80/100 BPM
  benchmarks and has `f15_basic_groove_eighths` as its prerequisite, but moves
  every closed-hat offbeat to two-thirds of the beat on the triplet grid.
  There is no dedicated triplet closed-hat preparatory exercise between them;
  the practice cue names `f03_singles_triplets` as the bridge and records that
  missing preparation.

Beginner roll entry is explicit in the catalogue cues for
`pas01_single_stroke_roll` and `pas06_double_stroke_open_roll`: enter at
60 BPM (8 aggregate strokes/s), prepare with F04/F06 at 60-100 BPM (4-6.7
strokes/s), and use 45 BPM (6 strokes/s) as a slower preparatory step if
needed. The 100 BPM stretch remains a later goal, not the entry target.
