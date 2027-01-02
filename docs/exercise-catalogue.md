# Built-in exercise catalogue: composition, generation and validation

This page keeps the detailed catalogue reference for contributors. Users only
need the [exercise library](../README.md#5-choose-an-exercise-and-start-practising) in the app or the
[README overview](../README.md); nothing here is required to practise.

## Composition

The canonical Exercise library is the versioned catalogue of 134 tracked
exercises:

- 40 PAS rudiments, presented in the supplied Vic Firth/John Wooton learning
  sequence (`pas_learning_order` in the manifest) with official PAS numbering
  and difficulty metadata preserved on each entry. All 40 are frozen legacy
  profile-exempt IDs; they have no structured authoring profile or declared
  limb assignments.
- 30 frozen legacy non-PAS entries: 17 fundamentals (`f01`–`f17`), 12
  structured routines (`w01`–`w12`), and the canonical startup paradiddle
  (`single-paradiddle`, sharing one identity with its library entry).
- 64 profiled entries across 24 authoring families, including the
  rest-and-tie reading bridge (`s06`) and anticipation/cross-bar reading
  (`s07`), plus reading, omission/offbeat, limb-system, groove/fill,
  compound-meter and integrated-performance studies, including four matched
  assessment probes kept out of teaching routes.

The manifest is the authoritative inventory: 64 entries have structured
authoring profiles and the 70 IDs frozen at commit `1f38620` keep the documented
legacy profile exemption.

Difficulty distribution: 67 beginner, 37 intermediate, 28 advanced. 128 entries
are 4/4 and four are 6/8; all start at 60 BPM. MIDI sticking is carried as
`R`/`L` lyric meta events, with `F` for foot markers; the parser keeps
hand-labelled and foot-labelled notes distinct even on simultaneous kick/snare
onsets and reports missing or ambiguous lyrics as unknown.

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
tests engrave every browsable catalogue entry (130 of the 134 manifest entries;
the four assessment-only probes are held out) and verify noteheads, systems,
sticking and accent rendering against the manifest. Matching PNG/SVG reference
engravings and provenance material live under
`tests/fixtures/rudiment-reference`; those test-only references are not linked
from the app or included in the deployed site. Automated coverage therefore
spans parser, engraving and catalogue structure — it does not replace physical
iPad/Safari or electronic-kit verification, and no hardware testing is claimed.

## Catalogue audit evidence (2027-01)

The independent curriculum audit found 127 manifest entries, 57 structured
profiles and 70 frozen legacy IDs. Five note-event-only identity groups (F02/F05,
F04/F06, PAS01/PAS06, PAS17/PAS19, PAS24/PAS25) are distinguished by their MIDI
sticking lyrics; F02/PAS04 is a documented equivalent pair because PAS04's buzz
lesson is unscored and its scored mode is only a hand-pulse timing study. The
regression in `web/tests/catalogue_identity.rs` checks full-event identity,
rejects undocumented duplicates and requires that PAS04 rationale to stay
visible; see [`curriculum-audit-duplicates.md`](curriculum-audit-duplicates.md).
MIDI cannot prove physical limb use, source-standard sticking, rebound/bounce
quality or playability; those reviews remain tracked separately.

## Rest-and-tie reading bridge (issue #874)

The `rest-and-tie-reading` family adds two 4/4 quarter-grid snare studies:

- `s06_rest_reading` (parent `f01_singles_quarters`) keeps beats 1 and 2 in
  every bar, writes an explicit quarter rest on bar 1 beat 4 and a half rest
  across bar 3 beats 3-4, and uses no ties.
- `s06_tie_reading` (parent `s06_rest_reading`) replaces that bar-1 beat-4
  rest with an LH quarter note sustained across the barline into bar 2 beat 1 as
  a tie, keeps the bar-3 half rest and leaves every other attack and hand
  unchanged. The tied continuation stays on LH.

`web/tests/exercise_rest_tie.rs` reconstructs both briefs independently,
reconciles them with their profiles and MIDI, checks the parent edits and
rejects an attack written into a rest, a released gate that re-strikes instead
of tying, and an undeclared extra edit. `tests/e2e/rest-tie-reading.spec.ts`
loads both tracked assets and checks the engraved rest glyphs, noteheads and
the two partial tie paths across the barline. Their pathway placement is kept
out of the teaching routes until the musical ordering review in #873 decides it.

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
