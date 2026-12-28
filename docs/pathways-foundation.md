# Pathways foundation: exercise audit and shared parametric model (issue #472)

Status: **design foundation only.** This change defines the shared model, the
audit of existing material and the path specifications. It adds no generator
task, no UI, no MIDI assets and no second scoring or playback engine. The
`ai-task` for generated exercises stays unadded until the owner authorises it
(parent umbrella #468 / #469 / #470).

## 1. Ownership and content rules

- **Limb-independence** owns preparatory drills: a fixed ostinato under a
  deliberately simple reading line, one new independence demand at a time.
- **Syncopation** owns displacement drills: offbeat onsets, rests, ties and
  accent displacement against a steady pulse. It does not become a groove.
- **Groove** is musical application. It consumes prerequisites from the other
  two paths, and may reuse existing exercise IDs directly. It never re-creates
  an existing exercise under a new ID.

Every generated exercise belongs to exactly one pathway and one stage. Shared
material is referenced by its canonical ID; it is never copied.

## 2. Audit method

The audit was made from the MIDI content, not from titles or tags:

- Each non-PAS asset in `web/public/exercises/rudiments/` was parsed with
  `rudiment_core::parse_midi`.
- For every asset we counted note onsets, simultaneous onsets, cross-instrument
  chords, same-instrument chords, the maximum chord size, adjacent hand
  alternation and the longest same-hand run, accents (`accent`/velocity ≥ 100),
  ghost notes (velocity ≤ 60), articulations and distinct onset positions.
- These measurements were cross-checked against `manifest.json` metadata and
  the curriculum review already recorded in `docs/learning-paths.md`.

All 95 catalogue assets are 60 BPM 4/4 arrangements. Tempo ranges in the path
specifications below are *practice* targets applied by the existing transport;
the MIDI assets stay at the catalogue convention of 60 BPM.

## 3. Audit of the Foundations → Advanced material

Legend: **●** direct preparation, **◐** partial preparation, **○** no
preparation. LI = limb independence, SY = syncopation, GR = groove
application.

| Exercise | Existing strength | LI | SY | GR | Reuse decision |
| --- | --- | --- | --- | --- | --- |
| `f01_singles_quarters` | alternating singles, quarter grid | ○ | ○ | ○ | reuse: subdivision baseline |
| `f02_singles_eighths` | alternating singles, eighth grid | ○ | ○ | ○ | reuse: subdivision baseline |
| `f03_singles_triplets` | alternating singles, triplet grid | ○ | ○ | ○ | reuse: subdivision baseline |
| `f04_singles_sixteenths` | alternating singles, sixteenth grid | ○ | ○ | ○ | reuse: subdivision baseline |
| `f05_doubles_eighths` | same-hand pairs | ○ | ○ | ○ | reuse: same-hand control |
| `f06_doubles_sixteenths` | same-hand pairs at density | ○ | ○ | ○ | reuse: same-hand control |
| `f07_singles_kick_quarters` | kick on quarters under alternating hands | ◐ | ○ | ○ | reuse: first foot-under-hand anchor |
| `f08_singles_kick_eighths` | kick on quarter-note attacks under alternately subdividing eighth-note hands | ◐ | ○ | ○ | reuse: foot-under-hand anchor |
| `f09_singles_kick_triplets` | kick on quarter-note attacks under alternately subdividing triplet hands | ◐ | ○ | ○ | reuse: foot-under-hand anchor |
| `f10_singles_kick_sixteenths` | kick on quarter-note attacks under alternately subdividing sixteenth-note hands | ◐ | ○ | ○ | reuse: foot-under-hand anchor |
| `f11_accent_displacement_eighths` | accents displaced on an eighth line | ○ | ◐ | ○ | reuse: accent preparation |
| `f12_accent_displacement_sixteenths` | accents displaced at sixteenth density | ○ | ◐ | ○ | reuse: accent preparation |
| `f13_accent_ghost_control` | accent/ghost contrast | ○ | ◐ | ○ | reuse: dynamic control |
| `f14_basic_groove_quarters` | kick/snare/hat groove | ◐ | ○ | ◐ | reuse: groove foundation |
| `f15_basic_groove_eighths` | eighth-note hat groove | ◐ | ○ | ◐ | reuse: groove foundation |
| `f16_basic_groove_moving_kick` | moving kick, light syncopation | ◐ | ◐ | ◐ | reuse: groove + syncopation bridge |
| `f17_groove_and_fill` | groove with tom fill | ◐ | ◐ | ◐ | reuse: groove, toms |
| `single-paradiddle` | sticking, accented groups | ○ | ◐ | ○ | reuse: accent/sticking preparation |
| `w01_eight_on_a_hand` | sustained same-hand runs | ○ | ○ | ○ | reuse: endurance only |
| `w02_hand_count_pyramid` | long same-hand runs | ○ | ○ | ○ | reuse: endurance only |
| `w03_beginner_subdivision_pyramid` | quarter/eighth/sixteenth reading | ○ | ○ | ○ | reuse: subdivision reading |
| `w04_full_subdivision_pyramid` | combined subdivisions | ○ | ○ | ○ | reuse: subdivision reading |
| `w05_advanced_subdivision_pyramid` | 32nd-note hands | ○ | ○ | ○ | reuse: subdivision reading |
| `w06_beginner_coordination_pyramid` | kick under alternating hands | ◐ | ○ | ○ | reuse: coordination anchor |
| `w07_full_coordination_pyramid` | denser kick/hand coordination | ◐ | ○ | ○ | reuse: coordination anchor |
| `w08_advanced_coordination_pyramid` | three-limb coordination, pedal hat | ◐ | ○ | ○ | reuse: three-limb anchor |
| `w09_singles_to_doubles` | combined sticking change | ○ | ○ | ○ | reuse: transition |
| `w10_beginner_warmup` | mixed basics | ◐ | ○ | ○ | reuse: consolidation |
| `w11_intermediate_warmup` | mixed basics + accents | ◐ | ◐ | ○ | reuse: consolidation |
| `w12_advanced_warmup` | mixed vocabulary incl. groove | ◐ | ◐ | ◐ | reuse: capstone |

### 3.1 Reuse versus gaps

**Limb independence**

- Reuse: `f07`–`f10` (one foot under alternating hands), `w06`–`w08`
  (coordination pyramids, including pedal hi-hat) and the groove entries.
- Gaps: no exercise pairs a *fixed ostinato* with an *independently generated
  reading line*; the foot pattern is always the simple underlay. Hi-hat pedal
  appears only in `w08`/`w12`. There is no two-foot ostinato and no exercise
  where one limb changes while the other three stay fixed. The existing kick
  anchors only strike on a single shared grid with the hands.

**Syncopation**

- Reuse: `f11`–`f13` (accent displacement, ghost control), `f16` (moving kick),
  `f17` (fill), `single-paradiddle` (accented groups).
- Gaps: no notated rests on the main voice anywhere in the pathway, no offbeat
  onset displacement, no ties/anticipations and no syncopated reading line
  against an ostinato. Accents currently create the only displacement.

**Groove**

- Reuse: `f14`–`f17` are the complete non-PAS groove vocabulary.
- Gaps: no sixteenth-note hat, open hat, ride, rim, shuffle/swing, dynamic
  backbeat or crash application. The fill in `f17` is the only tom context.

**Matcher-relevant observation:** no existing non-PAS exercise contains a
same-instrument chord. The largest chord is three *different* instruments
(`w08`, `w12`). Simultaneous playing today always means different limbs on
different instruments.

## 4. Shared parametric model

### 4.1 Principles

1. **One principal difficulty dimension per exercise.** Tempo, density,
   articulation and endurance are secondary tags; only the principal dimension
   drives progression between adjacent variants.
2. **A template is not an exercise.** Families describe parameters; a concrete
   exercise is a validated `ParametricExerciseSpec` with a stable ID.
3. **Deterministic generation.** The same specification always renders the
   same MIDI, sticking and manifest hash.
4. **Stable identity.** IDs are never recycled. Re-parameterising a family
   creates a new variant; old IDs remain resolvable for saved progress.
5. **Original material.** Templates are rhythmic primitives (grid positions,
   rests, limbs, articulations), not transcriptions of published sequences.

### 4.2 Rust shape

```rust
pub enum PathwayKind { LimbIndependence, Syncopation, Groove }

pub enum Subdivision {
    Quarter, Eighth, EighthTriplet, Sixteenth, SixteenthTriplet, ThirtySecond,
}

/// Physical limb, not hand label: the same reading line can be assigned to
/// either hand or to a foot.
pub enum Limb { LeadHand, OffHand, Kick, HiHatPedal }

pub struct OstinatoCell {
    pub cell: u32,             // position inside the cycle
    pub limb: Limb,
    pub instrument: Instrument, // pad struck by this cell
    pub articulation: Articulation,
    pub velocity_role: VelocityRole, // Tap | Accent | Ghost
}

pub struct OstinatoTemplate {
    pub family_id: &'static str,
    pub subdivision: Subdivision,
    pub cycle_cells: u32,
    pub cells: Vec<OstinatoCell>,
}

pub struct ReadingCell {
    pub cell: u32,
    pub duration_cells: u32,
    pub rest: bool,
    pub instrument: Instrument, // pad struck; the limb comes from `sticking`
    pub accent: AccentRole,    // None | Accent | Ghost
}

pub enum StickingStrategy { Alternate, LeadHand, Explicit(Vec<Limb>) }

pub struct ReadingLine {
    pub subdivision: Subdivision,
    pub cells: Vec<ReadingCell>,
    pub sticking: StickingStrategy,
    pub bar_rotation: u32,     // rotate the motif per bar without changing identity
}

/// Physical limbs only. The pad a limb strikes lives on each cell
/// (`OstinatoCell::instrument`, `ReadingCell::instrument`), because a hand
/// moves between snare, rim, hats, toms and crash within one exercise.
pub struct LimbAssignment {
    pub lead_hand: Limb,
    pub off_hand: Limb,
    pub kick: Limb,
    pub hi_hat_pedal: Limb,
}

pub struct PlacementMetadata {
    pub meter_numerator: u8,
    pub meter_denominator: u8,
    pub bars: u32,
    pub reading_offset_cells: i32, // deliberate displacement, may be negative
    pub ostinato_cycle_cells: u32,
}

pub struct Prerequisite {
    /// Canonical existing ID or a generated family ID.
    pub exercise_id: &'static str,
    pub min_stars: u8,
}

pub enum DifficultyDimension {
    LimbIndependence, Syncopation, GrooveApplication,
    SubdivisionDensity, Tempo, Articulation, Endurance,
}

pub struct DifficultyTag {
    pub principal: DifficultyDimension,
    pub secondary: Vec<DifficultyDimension>,
    pub band: u8,              // 1..=5
}

pub struct TempoPlan { pub start_bpm: f64, pub target_bpm: f64, pub step_bpm: f64 }

pub struct ArticulationPlan {
    pub default: Articulation,
    pub allowed: Vec<Articulation>,
    pub accents: bool,
    pub ghosts: bool,
}

pub struct ParametricExerciseSpec {
    pub family_id: &'static str,
    pub variant: u16,
    pub title: &'static str,
    pub pathway: PathwayKind,
    pub stage_id: &'static str,
    pub ostinato: OstinatoTemplate,
    pub reading: ReadingLine,
    pub limbs: LimbAssignment,
    pub placement: PlacementMetadata,
    pub prerequisites: Vec<Prerequisite>,
    pub difficulty: DifficultyTag,
    pub tempo: TempoPlan,
    pub articulations: ArticulationPlan,
}
```

### 4.3 Field semantics

- **Ostinato template** is the repeating anchor. It owns grid positions,
  limbs, instrument/pad, articulations and velocity roles. It never contains
  the reading line.
- **Generated reading line** is the moving material. `duration_cells` gives
  notated length (including ties); `rest` marks silence; `instrument` names the
  pad each sounding cell strikes; `sticking` chooses the limb sequence, and
  `bar_rotation` varies bars while keeping one family.
- **Limb assignment** maps abstract roles to physical limbs. It never stores a
  pad: the instrument is a property of the cell, so one hand can move between
  snare, rim, hats, toms and crash. This is what makes an exercise a
  limb-independence drill rather than a sticking exercise.
- **Placement/subdivision metadata** records the meter, bar count, grid,
  deliberate offset and cycle length. Offset is a first-class parameter: the
  same reading line displaced by one cell is a different syncopation exercise.
- **Prerequisites** are canonical IDs with a star threshold. They make reuse
  explicit and prevent Groove from re-teaching a preparatory drill.
- **Difficulty tagging** has exactly one principal dimension and a band. A
  variant may add secondary demands, but the next variant in a stage changes
  only the principal parameter.

### 4.4 Validation invariants

`ParametricExerciseSpec::validate` (to be implemented with the generator)
must reject:

- empty family, title or stage; duplicate `(family_id, variant)`;
- an ostinato cell outside its cycle, or the same limb twice in one cell;
- reading cells that are unsorted, overlapping or outside the bar;
- an empty reading line, or a rest ratio above the stage limit;
- a sounding cell with `Instrument::Unknown`, or a rest cell treated as
  sounding;
- a non-bijective limb assignment (hands and feet must be distinct);
- two sounding cells (ostinato or reading, after `bar_rotation` and
  `reading_offset_cells`) mapped to the *same instrument* at the same instant
  (ambiguous for the matcher; see §5). This uses the resolved
  `OstinatoCell::instrument`/`ReadingCell::instrument`, not the limb;
- same-instrument onsets closer than the safe matching margin at the target
  tempo (§5.2);
- a principal dimension repeated in `secondary`, or `band` outside 1..=5;
- inverted tempo bounds or a non-positive tempo step;
- an articulation used by a cell but absent from `allowed`.

### 4.5 Generation pipeline

```text
stage + prerequisites
  -> ostinato family (fixed for the stage)
  -> reading motif from the stage grammar
  -> limb assignment
  -> placement on the grid (bar rotation, deliberate offset)
  -> difficulty tag
  -> validate()
  -> deterministic MIDI at 60 BPM with sticking lyrics and velocities
  -> manifest entry (hash, note count, instruments, provenance)
```

Identity is `family_id + variant`; the manifest hash covers rendered content.
A parameter change that alters content gets a new variant ID. Retired IDs are
kept in the catalogue metadata so history and pathway progress still resolve.

## 5. Matcher and per-limb scoring

### 5.1 What the authoritative engine already guarantees

`crates/core/src/scoring.rs` is the single scoring engine. Expected notes are
matched per *instrument identity* (`Instrument::matching_identity`), one
observed hit is consumed by at most one expected note, and the local plan
maximises matched notes before timing error. Therefore:

- **Simultaneous, different instruments** (snare + kick + hat) are independent
  rows. A kick hit can never satisfy a snare row. This is covered by
  `optimal_matching_handles_rapid_repeats_duplicates_and_simultaneous_drums`
  and `multi_instrument_and_simultaneous_hits_count_individually`.
- **Alternating hits on one instrument** are matched one-to-one by time. Arrival
  order does not matter; event timestamps do. Rapid repeats are covered by the
  same tests.
- **A missing limb** only produces a `Missed` result for that limb's expected
  note. Other limbs settle independently.
- **Pedal hi-hat** matches closed hi-hat by identity, but the expected ID and
  articulation keep the limb distinguishable in feedback.

### 5.2 Constraints the generator must respect

The default matching window is ±100 ms. Two expected notes on the *same
instrument* closer together than the window can be swapped by the optimiser
(they are still both matched when two observed hits exist, but limb
attribution can swap). For limb-dependent evidence we keep a safer 120 ms
same-instrument interval at the target tempo:

| Grid cell | Beats | Maximum target BPM for ≥120 ms |
| --- | --- | --- |
| eighth | 0.5 | 250 |
| eighth triplet | 1/3 | 166 |
| sixteenth | 0.25 | 125 |
| sixteenth triplet | 1/6 | 83 |
| thirty-second | 0.125 | 62.5 |

Stages never combine a dense grid with a tempo above that bound. Dense
patterns use different instruments/pads instead of repeated same-pad hits.

A true unison on one pad cannot be represented by one MIDI note. The generator
must either use distinct GM notes/instruments for the two limbs or encode a
single note with an explicit two-limb sticking annotation. It must not emit two
same-instrument expected notes at one instant expecting one physical strike.

The focused regression test
`limb_independent_patterns_score_simultaneous_and_alternating_hits_separately`
pins these behaviours on an ostinato-shaped example: cross-limb simultaneity,
alternating snare hits delivered out of order, a missing kick that misses only
the kick, and the documented same-pad-unison limitation.

## 6. Path specifications

Every path has three or four stages of four steps. A step is one path entry;
an entry either reuses an existing canonical ID or resolves to one generated
`ParametricExerciseSpec`.

### 6.1 Limb Independence (LI) — preparatory drills

| Stage | Focus | Steps | Ostinato | Reading line | Practice tempo | Articulations |
| --- | --- | --- | --- | --- | --- | --- |
| `li-1` | foot under hand | 4 | kick on quarters | alternating quarters → eighths | 50 → 72 | snare centre, kick |
| `li-2` | hi-hat foot | 4 | pedal hat on quarters | alternating eighths | 54 → 80 | pedal hat, snare centre |
| `li-3` | two-limb ostinato | 4 | kick on 1 & 3, hat eighths | eighths with quarter rests | 60 → 92 | closed hat, kick, snare centre |
| `li-4` | three-limb coordination | 4 | kick/hat ostinato | offbeats, accents, ghosts | 60 → 100 | accents, ghosts, closed hat, kick |

Total: 12 steps, all generated. Prerequisites: `f01`–`f04` for `li-1`, then
the previous stage. `li-3` is a prerequisite for `sy-4` and `gr-2`; `li-4` for
`gr-4`.

### 6.2 Syncopation (SY) — displacement drills

| Stage | Focus | Steps | Anchor | Reading line | Practice tempo | Articulations |
| --- | --- | --- | --- | --- | --- | --- |
| `sy-1` | offbeat onsets | 4 | quarter pulse | eighths with offbeat emphasis | 50 → 76 | snare centre, accents |
| `sy-2` | rests and ties | 4 | quarter pulse | eighth/sixteenth cells with rests and ties | 56 → 88 | accents, ghosts |
| `sy-3` | accent displacement | 4 | steady eighths | accents shifted across the line | 60 → 96 | accents, ghosts, rim |
| `sy-4` | syncopation over ostinato | 4 | kick/hat ostinato (`li-3`) | syncopated reading with rests | 60 → 104 | accents, ghosts, closed hat |

Total: 12 steps, all generated. Prerequisites: `f01`/`f02` for `sy-1`, `f11`
for `sy-3`, `li-3` for `sy-4`.

### 6.3 Groove (GR) — musical application

| Stage | Focus | Steps | Material | Practice tempo | Articulations |
| --- | --- | --- | --- | --- | --- |
| `gr-1` | backbeat foundation | 4 | reuse `f14`, `f15`, `f16`, `f17` | 60 → 90 | existing |
| `gr-2` | hat subdivision | 4 | eighth → sixteenth hat, kick variation | 60 → 108 | closed hat, kick, snare centre |
| `gr-3` | dynamics and articulations | 4 | accented backbeat, ghosts, open hat, rim | 66 → 112 | open/closed hat, rim, accents, ghosts |
| `gr-4` | musical application | 4 | groove + fill, toms, crash | 72 → 120 | toms, crash, open hat |

Total: 16 steps: 4 reused IDs and 12 generated. Prerequisites: `li-1` and
`gr-1` for `gr-2`; `sy-3` for `gr-3`; `li-4` and `sy-4` for `gr-4`.

The generated `gr-3`/`gr-4` entries name their pads explicitly: open hat is
`OpenHat`/`Open`, rim is `Snare`/`Rim`, toms are `Tom1`–`Tom3`, crash is
`Crash`, and the pedal hat stays `ClosedHat`/`Pedal`. Every sounding cell
carries its `Instrument`, so the same-instrument invariant in §4.4 is checked
before any MIDI is rendered.

Across all three paths: **40 path steps, 36 generated exercises and 4 reused
canonical IDs.** No generated exercise duplicates an existing ID or another
path's drill.

## 7. Difficulty and progression rules

- Bands 1–5 combine tempo, cell density, limb count, articulation count and
  length, but a stage advances one principal dimension at a time.
- Adjacent variants inside a stage change exactly one parameter of the
  principal dimension (for example reading density, then offset, then rest
  ratio), never tempo *and* density together.
- A stage's first step is always achievable from its prerequisite at the
  stage's start tempo; the last step reaches the target tempo.
- Completion continues to use the existing pathway rule (best-ever three gold
  stars), not a new mastery system.

## 8. Verification plan

Focused (this change):

- `cargo test -p rudiment-core --locked limb_independent_patterns` for the
  matcher/per-limb regression.
- Existing Rust catalogue tests continue to pin every manifest asset.

With the generator (follow-up, owner-authorised):

- Deterministic MIDI round-trip: parse → features → re-render produces the
  same hash and note count.
- Manifest validation for every new asset (tempo, meter, sticking, velocities,
  instruments, SHA-256).
- VexFlow engraving of every generated entry, including rests, ties, accents,
  ghosts and simultaneous voices.
- Highway/presentation checks with stable expected-note IDs, loop iterations
  and repeated-note feedback.
- Responsive iPad landscape/portrait checks and accessibility checks for any
  new path UI.
- Performance measurement with the existing fast tier; no claim about physical
  MIDI latency or real-device frame rates from simulated tests.

## 9. Deliberate non-goals

- No `ai-task`, no automated exercise generation, no new MIDI files.
- No new path UI or navigation.
- No change to the scoring engine, transport, adaptive controller or existing
  exercise IDs.
- No claim that the proposed tempos or articulations are final pedagogical
  settings; they are the starting specification for owner review.
