# Built-in exercise catalogue: composition, generation and validation

This page keeps the detailed catalogue reference for contributors. Users only
need the [exercise library](../README.md#5-choose-an-exercise-and-start-practising) in the app or the
[README overview](../README.md); nothing here is required to practise.

## Composition

The canonical Exercise library is the versioned catalogue of 95 tracked exercises:

- 40 PAS rudiments, presented in the supplied Vic Firth/John Wooton learning
  sequence (`pas_learning_order` in the manifest) with official PAS numbering
  and difficulty metadata preserved on each entry.
- 17 additional fundamentals.
- 9 reading entries (`s01_on_beat_omission`,
  `s01_on_beat_omission_placement`, `s02_strong_beat_omission`,
  `s02_downbeat_omission`, `s03_isolated_offbeat`,
  `s03_isolated_offbeat_placement`, `s04_eighth_displacement`,
  `s04_eighth_displacement_placement` and
  `s04_eighth_displacement_assessment`) that introduce counting through a
  weak-beat silence, then a strong-beat and a single downbeat silence, then
  isolated eighth offbeats against the still-audible quarter pulse, then
  moving a sounded quarter onto its adjacent eighth before dense offbeat
  onsets. The S04 assessment is an equal-demand parallel form kept out of the
  teaching pathway.
- 2 two-limb reading entries (`l01_two_limb_reading` and
  `l01_two_limb_reading_offbeat`) that put one hand's changing reading line over
  a fixed quarter-note kick ostinato, then add isolated hand offbeats against
  the same system.
- 2 two-limb foot-reading transfers (`l02_two_limb_foot_reading` and
  `l02_two_limb_foot_reading_offbeat`) that exchange those two roles: the right
  foot reads the same ordered line, including its silences, over a fixed
  left-hand quarter pulse, then keeps that pulse while the two isolated
  offbeats move to the foot.
- 12 structured routines (warm-ups and coordination pyramids).
- The canonical startup paradiddle, sharing one exercise identity with its
  library entry so history, high scores and favourites apply to the same
  exercise.

Difficulty distribution: 45 beginner, 25 intermediate, 25 advanced. Every
exercise is a 60 BPM 4/4 arrangement. Every stroke carries explicit `R`/`L`
sticking lyrics, and foot strokes use `F`; the parser keeps hand-labelled and
foot-labelled notes distinct even on simultaneous kick/snare onsets.

## Authoritative assets

`web/public/exercises/rudiments/*.mid` and `manifest.json` are the
authoritative catalogue, not regenerated build outputs. The manifest is
schema-versioned and records per-asset SHA-256 hashes, note counts, instrument
maps and provenance. Structured authoring profiles live alongside it in
`authoring-profiles.json`, keyed by stable ID; see
[`exercise-authoring.md`](exercise-authoring.md) for the contract. `scripts/generate-fixtures.mjs` generates only the
disposable bundled SMF fixtures (the startup paradiddle used by the dev
server, retired demo files and the performance workloads); `npm run build`
and `npm run dev` regenerate those ignored fixtures deterministically.

## Library behaviour

The Exercise library is a single unified, vertically scrolling list of built-in
exercises and personal imports. A compact source filter inside the filter panel
narrows the unified list; there is no pagination and no separate
built-in/personal/favourites tabs. The filter panel keeps a name/description
search plus combinable difficulty, type, technique and instrument facets
(derived from built-in catalogue metadata; personal imports carry unknown
facets and only match the "All" value), a favourites-only toggle that spans
both catalogues, and a "Clear all" control, with live result counts and empty
states.

To prioritise the scrolling list, only the search field stays permanently
visible next to a compact Filters toggle; the facet controls collapse behind it
by default on every open, the toggle shows the number of active filters (for
example "Filters (2)") even while collapsed, collapsing never resets
selections, and the selections persist in local storage so reopening the
library or reloading the page restores them. "Import MIDI" sits in the dialog
header next to the close control, and the Current file panel is unchanged.

Every exercise card shows a compact title, difficulty, type, instruments and an
icon-only favourite star (vertically centred, inset from the card edge, 44px
touch target, visible keyboard focus ring). Starred exercises persist in
IndexedDB (stable built-in IDs and import hashes, pruned when entries are
deleted or retired) and never start playback. The catalogue keeps its grouped
progression — fundamentals first, then PAS rudiments, the startup paradiddle
and the routines — and the PAS block follows the supplied Vic
Firth/John Wooton learning sequence recorded in the manifest
(`pas_learning_order`) rather than PAS numerical order, with official PAS
numbering and difficulty metadata preserved on each entry; the ordering is
deterministic and stable, so filtering, search and favourites only hide
entries, never reorder them.

Personal imports stay content-hash-based. Imported files are available in the
same local library, and the most recently selected import is restored on
startup.

## Difficulty features and calibration

Each manifest entry also carries a computed `metadata.difficulty` profile
(issue #498): a deterministic feature vector measured at a 120 BPM reference
tempo. The vector covers note density and peak density, subdivision depth and
odd groupings, off-beat onsets, omitted downbeats and displaced accents, limb
count, simultaneous hits, independent limb patterns, sticking alternation and
same-hand runs, flam/drag density, velocity spread, accent/ghost contrast,
pattern entropy, repetition and phrase length.

Difficulty is deliberately not collapsed into one scalar. Per-skill composites
(syncopation, limb independence, groove, rudiments, reading, foot technique and
fills) are derived from the vector with documented weights, and each composite
retains its contributing features and normalised values so an ordering can be
explained. Tempo benchmarks remain separate from these note features.

The hand-assigned Beginner/Intermediate/Advanced bands stay authoritative for
the library UI. A calibration report compares the derived ordering with those
bands and the PAS learning sequence and lists disagreements for review instead
of silently re-banding exercises; see
[`difficulty-calibration.md`](difficulty-calibration.md). Regenerate it with
`cargo run -p rudiment-core --example difficulty_report`; the manifest profiles
are regenerated with `--example difficulty_profiles`. Imported and
song-derived MIDI uses the same `rudiment_core::difficulty::compute` path
because it only depends on parsed note data.

## Validation

Deterministic Rust tests assert every manifest entry resolves to its tracked
asset, parses, and matches the manifest's tempo, meter, note count, velocities,
sticking and SHA-256 hash, including simultaneous kick/snare onsets. Browser
tests engrave all 95 entries and verify noteheads, systems, sticking and accent
rendering against the manifest. Matching PNG/SVG reference engravings and
provenance material live under `tests/fixtures/rudiment-reference`; those
test-only references are not linked from the app or included in the deployed
site. Automated coverage therefore spans parser, engraving and catalogue
structure — it does not replace physical iPad/Safari or electronic-kit
verification, and no hardware testing is claimed.

## Musical limitations

Notation and scoring are timing-driven: PAS04 Multiple Bounce Roll uses the
MIDI note events only for an optional hand-pulse timing study, not as evidence
of buzz technique. Its unscored technique lesson covers relaxed individual
buzzes and overlapping transitions by sound. Buzz roll quality, bounce-count
nuance and dynamics are not assessed; timing records are not technique mastery.
Raw accent/ghost velocity metadata is preserved for future dynamics work.
Simultaneous hand/foot strokes score independently per note. Import fidelity limits (SMPTE timebases, dense
polyphony, arbitrary notation) are listed in the README's
[browser and device support section](../README.md#browser-device-and-hardware-support).
