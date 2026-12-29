# Exercise authoring contract

This page is the contract every exercise ticket references. It defines the
family unit of design, the Reed-like and Chester-like mandatory criteria, the
18 difficulty dimensions, the structured authoring profile and the validation
and review procedure. It is deliberately normative: "must" is a requirement,
"should" is a default that needs a stated reason to depart from.

The schema is implemented in `crates/core/src/authoring.rs`. The manifest
remains the single runtime catalogue; an authoring profile only annotates an ID
that already exists there. Executable musical checks belong to #568; this
ticket owns the schema, examples, documentation and the `AGENTS.md` principle.

## The principle

Every new exercise must introduce a specific, demonstrable learning
opportunity. Its content, prerequisite relationship and difficulty progression
must be independently recoverable from the authored assets. Technical
validation alone is not enough: a file that parses, hashes and engraves is not
thereby a good exercise.

## Family unit of design

Exercises are designed as families, not isolated files. Members of a family are
related exercises with an explicitly defined, independently verifiable
relationship between successive exercises. Each step declares:

- its progression parent (the musical comparison point),
- the one principal dimension it changes,
- the learning objective that change serves,
- the invariants that must not change.

A family relationship is verifiable only when the declared edit can be measured
in the event data. "It feels a bit harder" is not a relationship.

## Reed-like exercises

A Reed-like exercise is reading-line-first. All eight criteria are mandatory.

| ID  | Criterion                                                                                                                                         |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1  | Metadata identifies exactly which MIDI events constitute the reading line.                                                                        |
| R2  | Every reading onset lies on the declared grid.                                                                                                    |
| R3  | A four-bar introductory exercise has at least two distinct bar-onset patterns. Pure pulse preparation is exempt but must be labelled preparation. |
| R4  | Required silent positions contain no reading-line onset.                                                                                          |
| R5  | Exact placement or omission specified in the brief is present.                                                                                    |
| R6  | No additional flams, drags, rolls or dynamic challenges appear unless they are explicitly taught.                                                 |
| R7  | The reading line is extractable as an instrument-independent onset sequence.                                                                      |
| R8  | The difference from the predecessor matches the declared learning objective.                                                                      |

Playing an offbeat, omitting a beat, moving a beat and anticipating a strong
beat are separate objectives. They must not be bundled into one step.

Automatic rejection for Reed-like material:

- continuous alternating eighths presented as syncopated reading;
- a paradiddle repurposed to produce offbeats;
- a drag exercise that introduces rests;
- a displaced rhythm that retains the original onset;
- velocity-only variation offered as a reading objective.

## Chester-like exercises

A Chester-like exercise is a repeating system plus an independent reading
line. All ten criteria are mandatory.

| ID  | Criterion                                                                                                                                                      |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C1  | Every note resolves to exactly one of RH, LH, RF or LF.                                                                                                        |
| C2  | Metadata declares the fixed limbs and the repeating patterns.                                                                                                  |
| C3  | Exactly one reading limb is designated for introductory material.                                                                                              |
| C4  | Each fixed limb repeats its complete declared cycle with identical onsets and instruments. A two-bar period is allowed when declared and shown more than once. |
| C5  | At entry there are at least two distinct reading-bar patterns; the count increases when reading variation is the objective.                                    |
| C6  | The reader cannot be explained entirely by copying a fixed limb.                                                                                               |
| C7  | The reading line has simultaneous and independent relationships to the system at the relevant level.                                                           |
| C8  | No limb is assigned incompatible simultaneous strokes.                                                                                                         |
| C9  | System changes and reading changes are introduced separately.                                                                                                  |
| C10 | The system and the reading line have independently identifiable fingerprints.                                                                                  |

The family matrix is system x reading. Publish only instructionally valuable
combinations; there is no runtime generator that enumerates the matrix.

MIDI cannot prove intended hand, singing or genuine independence. Rests versus
ties need an explicit `notation_intent` and a rendering verification step.

### C7 and role transfer

Role transfer is a controlled permutation, not an assumed universal ranking of
hands and feet. A foot may carry the reading role while a hand carries the
system; that is a different exercise from the reverse, not automatically
"harder" or "easier".

For C7, count onset sets, separately from whole-file ratios:

- An introductory quarter-grid subset requires shared attacks **and**
  anchor-only attacks.
- Once the reader moves between pulses, reader-only attacks are required too.

For a system change, keep the reading line identical. For a reading change,
keep the system identical. An unchanged reading line may keep its variation
level during transfer.

## The 18 difficulty dimensions

Difficulty is multi-dimensional. There is no total ordering: each dimension
has its own ordered levels, and prerequisites between dimensions are explicit.
The composite difficulty score is not the sole sequencing authority.

| Dimension           | Levels                                                                             |
| ------------------- | ---------------------------------------------------------------------------------- |
| Duration            | 4, 8, 16, 32 bars                                                                  |
| Phrase length       | 1, 2, 4, 8 bars per shortest cycle; count distinct bars separately                 |
| Subdivision         | quarters, eighths, triplets, sixteenths, sextuplets, 32nds                         |
| Density             | sparse, moderate, continuous, sustained                                            |
| Silence             | none, weak beat, strong beat, consecutive barline                                  |
| Offbeat             | none, isolated `&`, changing `&`, `e`/`a`, mixed                                   |
| Displacement        | added offbeat, moved onset, anticipation, cross-bar                                |
| Reading variation   | repeated, alternating, changing, through-composed                                  |
| Limb count          | 1, 2, 3, 4                                                                         |
| Limb relationship   | unison, alternation, anchor + reader, multiple independent                         |
| Ostinato            | quarter, eighth, differentiated, displaced, multi-bar                              |
| Reading-limb demand | comfortable hand, opposite hand, kick, pedal hi-hat as a learner-dependent example |
| Sticking            | repeated singles, alternating singles, doubles, mixed, rudimental                  |
| Dynamics            | uniform, accents, displaced accents, ghosts, mixed layers                          |
| Orchestration       | single surface, two surfaces, kit movement, transitions                            |
| Articulation        | standard, rim/ride, open/closed hat, combined                                      |
| Musical application | repeated groove, variation, fill, recovery, contrasting sections                   |
| Tempo               | foundation, consolidation, performance, stretch                                    |

The existing `metadata.difficulty` feature vector and per-skill composites are
extended rather than replaced by a competing model. The 18 dimensions describe
authoring intent and prerequisites; the feature vector measures the MIDI.
Tempo benchmarks stay in `metadata.tempo_benchmarks` and are separate from the
120 BPM feature reference.

## Length is recorded several ways

Record these separately:

- total duration,
- distinct bars,
- shortest repeating cycle,
- longest uninterrupted technical demand,
- pattern-change count.

A longer file is not automatically harder. No identical length copy is accepted
without an assessed endurance purpose; the app already supports looping, so
"more bars" alone is not a new demand.

## The one-dimension rule

Every new exercise declares:

- its predecessor (the progression parent),
- its principal change (the primary dimension).

The validator compares the expected events and rejects an extra ghost, tempo
or articulation change that was not declared. Measurable consequences of the one
authored musical change are permitted; a second independent challenge is not.
If a change genuinely requires two objectives, split it into two exercises.

## Mandatory contract for a new tracked exercise

A new exercise requires all of:

- a tracked MIDI asset,
- a stable ID,
- a manifest entry,
- an originality and provenance statement,
- notation fixtures,
- deterministic, specific tests.

The catalogue count rises by the stated amount. Tag, description, selector or
ordering edits alone cannot satisfy a new-exercise ticket.

Musical fingerprints cover the reading line, instruments, limbs, dynamics and
structure, using normalised encoding, track names, resolution and event order.
Reject duplicates that differ only by filename, title, encoding, BPM, metadata,
repetition without an endurance purpose, or velocity. Deliberate reading-line
reuse with a new system is allowed when it is the declared objective.

No new exercise may transcribe, reconstruct or adapt a published study.

## Structured authoring profile

A profile is a versioned record kept alongside the manifest in
`web/public/exercises/rudiments/authoring-profiles.json`, keyed by the stable
exercise ID. It is not a second runtime catalogue and there is no profile
generator.

Required fields:

| Field                         | Meaning                                                                                      |
| ----------------------------- | -------------------------------------------------------------------------------------------- |
| `schema_version`              | Profile schema version.                                                                      |
| `exercise_id`                 | Stable manifest ID.                                                                          |
| `family_id`                   | The family this exercise belongs to.                                                         |
| `pedagogical_method`          | `reed-like`, `chester-like`, `groove`, `sticking` or `dynamics`.                             |
| `learning_objective`          | The one demonstrable opportunity.                                                            |
| `role`                        | `preparation`, `teaching`, `consolidation` or `assessment`.                                  |
| `progression_parent`          | Musical comparison parent, or explicitly inapplicable.                                       |
| `learner_prerequisite`        | Learner prerequisite, a different relationship.                                              |
| `assessment_reference`        | Equal-demand reference for assessment material only.                                         |
| `implementation_blocker`      | Non-musical blocker, when one exists.                                                        |
| `primary_dimension`           | The one changed dimension.                                                                   |
| `fixed_dimensions`            | Dimensions deliberately held fixed, with their level.                                        |
| `reading_line_id`             | Stable identity of the reading line.                                                         |
| `system_id`                   | Stable identity of the system, when there is one.                                            |
| `meter`, `grid`               | Meter and reading grid; every onset must lie on it.                                          |
| `expected_attacks`            | Bar-relative expected events, each tagged reading or system.                                 |
| `expected_silences`           | Bar-relative required silences, with a reason and optional `note` for a voice-specific rest. |
| `reading_event_selector`      | Exactly the events that form the reading line.                                               |
| `system_cycle`                | Declared system length, repeats and description.                                             |
| `limb_assignments`            | Exactly one RH/LH/RF/LF assignment per expected event.                                       |
| `fixed_limbs`, `reading_limb` | Chester-like system roles.                                                                   |
| `declared_patterns`           | Each fixed limb's complete repeating cycle.                                                  |
| `notation_intent`             | Rests vs ties, sticking, articulation and rendering verification.                            |
| `expected_parent_edit`        | The intended edit and its invariants.                                                        |
| `authorship`                  | Author, provenance and originality.                                                          |
| `inapplicable_fields`         | Every absent optional field, with the reason it does not apply.                              |

A bare `F` sticking marker is not a limb assignment. The existing `R`/`L`/`F`
parser vocabulary stays compatible, but the profile must resolve `F` to `RF` or
`LF`. Every event resolves once, including simultaneous hand/foot hits: two
strokes at the same instant are distinct events when their notes differ, and
they cannot share one limb.

Legacy exemption: the 70 catalogue IDs frozen at commit `1f38620` are the sole
profile exemption (`LEGACY_PROFILE_EXEMPT_IDS`). They stay valid without a
profile. Every other catalogue ID requires one. Exemption is by exact stable ID
only - never by index, count or a user-set "legacy" flag. A legacy parent can be
measured from its MIDI without retrofitting a profile.

### Example families

The test module in `crates/core/src/authoring.rs` is the executable example set.
Each family has a valid example and an invalid counterpart:

| Family             | Valid example                            | Invalid counterpart                                                                                                                                     |
| ------------------ | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Reader             | `a_valid_reader_profile_passes`          | `a_missing_limb_assignment_is_rejected`, `an_off_grid_reading_onset_is_rejected`                                                                        |
| System transfer    | `a_valid_system_transfer_profile_passes` | `chester_requires_a_reading_limb_fixed_limbs_and_a_declared_cycle`, `a_fixed_limb_must_have_a_repeating_pattern`                                        |
| Groove             | `a_valid_groove_profile_passes`          | `simultaneous_strokes_cannot_share_one_limb`                                                                                                            |
| Matched assessment | `a_valid_matched_assessment_passes`      | `assessment_roles_require_a_reference_and_other_roles_reject_one`, `assessment_material_cannot_enter_teaching_prerequisite_or_recommendation_sequences` |

A minimal valid reader profile:

```json
{
  "schema_version": 1,
  "exercise_id": "reader-example",
  "family_id": "offbeat-reading",
  "pedagogical_method": "reed-like",
  "learning_objective": "Read an isolated offbeat eighth",
  "role": "teaching",
  "progression_parent": null,
  "learner_prerequisite": null,
  "assessment_reference": null,
  "implementation_blocker": null,
  "primary_dimension": "offbeat",
  "fixed_dimensions": { "subdivision": "eighths" },
  "reading_line_id": "reading",
  "system_id": null,
  "meter": { "numerator": 4, "denominator": 4 },
  "grid": { "subdivisions_per_beat": 2 },
  "expected_attacks": [
    { "event": { "bar": 1, "offset": { "numerator": 0, "denominator": 1 }, "note": 38 }, "line": "reading" }
  ],
  "expected_silences": [],
  "reading_event_selector": {
    "description": "The reading line",
    "events": [{ "bar": 1, "offset": { "numerator": 0, "denominator": 1 }, "note": 38 }]
  },
  "system_cycle": null,
  "limb_assignments": [
    { "event": { "bar": 1, "offset": { "numerator": 0, "denominator": 1 }, "note": 38 }, "limb": "RH" }
  ],
  "fixed_limbs": [],
  "reading_limb": null,
  "declared_patterns": [],
  "notation_intent": {
    "rest_or_tie": "Rest where the reading line is silent; tie only across a barline",
    "sticking": "Show the limb assignment above each stroke",
    "articulation": "Accent only where the authored dynamic intent says so",
    "rendering_verification": "Compare the engraved output with the declared events"
  },
  "expected_parent_edit": null,
  "authorship": {
    "author": "Rudiment",
    "provenance": "Original practice arrangement",
    "originality": "Original"
  },
  "inapplicable_fields": [
    { "field": "progression-parent", "reason": "First exercise in the family" },
    { "field": "learner-prerequisite", "reason": "No prerequisite" },
    { "field": "assessment-reference", "reason": "Not assessment material" },
    { "field": "system-id", "reason": "No repeating system" },
    { "field": "system-cycle", "reason": "No repeating system" },
    { "field": "fixed-limbs", "reason": "No fixed limbs" },
    { "field": "reading-limb", "reason": "No designated reading limb" },
    { "field": "declared-patterns", "reason": "No declared cycle" },
    { "field": "expected-parent-edit", "reason": "No progression parent" }
  ]
}
```

Invalid counterparts are the same records with one deliberate defect: a
missing limb assignment, an off-grid onset, a duplicate event, an incomplete
Chester system, a fixed limb without a repeating pattern, or an assessment
reference that is absent, unexpected or points at assessment-only material.

## Role-specific relationships

Four relationships are kept distinct:

- **Implementation blocker** (`implementation_blocker`): non-musical work that
  prevents authoring or testing. It is not a prerequisite.
- **Learner prerequisite** (`learner_prerequisite`, plus manifest
  prerequisites): what the learner must already be able to do. It may point at
  legacy material, but never at assessment-only material.
- **Musical comparison parent** (`progression_parent`): the predecessor whose
  events are compared to measure the one authored change. It may be legacy and
  measured from MIDI.
- **Equal-demand assessment reference** (`assessment_reference`): the taught
  material an assessment is structurally equivalent to. It is only valid on
  assessment-role material, must resolve to a profiled teaching or
  consolidation exercise, and must agree on the primary dimension, meter and
  reading grid. Musical equality is reviewed by a human; the schema check is a
  floor, not proof.

Assessment-only material is excluded from teaching sequences, prerequisite
chains and normal next-step recommendations even when it carries qualifying
tags. `validate_sequence` enforces this for the teaching, prerequisite and
recommendation sequence kinds. Assessment-only probes are also excluded from
focused-path pools and pins, stage primary/outcome denominators and normal
library browsing; they remain in the versioned manifest for placement, Coach
evidence and inspection. A fixed assessment file is not claimed to stay unseen
after a learner has been exposed to it; memorisation is not sight-reading
evidence. Prior exposure is classified from saved history as `Unseen`
(untouched), `Known` (matching ID or content hash with a current scoring
version and score) or `Uncertain` (matching stale/incomplete record, or an
unidentifiable blank-ID/hash record). Exposure never deletes or replaces saved
results and never awards earned stage progress.

`crates/core/src/matched_assessment.rs` supplies the reproducible reviewer
oracle. Equal demand requires exact bar count, meter, grid, tempo, total and
reading attack counts, offbeat-reading count, declared reading-rest count,
simultaneous attack-event count, maximum simultaneous limbs, fixed system and
fixed dimensions, plus the same distinct/minimum/maximum velocity profile and
the same total difficulty within 10.0. Local clustering (peak attacks per beat,
peak attacks per bar, bar-density range) may differ by at most 1. The reading
fingerprint must be novel. S04 uses `compare_bar_regions`: assessment bars 2
and 4 must match reference bars 1 and 3 relative to the shared parent
`s03_isolated_offbeat_placement`. See `docs/matched-assessment-probes.md` for
the current bank and its regression oracle.

## Deterministic validation

The deterministic validation list for an exercise change is:

1. The profile deserialises against the versioned schema (`deny_unknown_fields`).
2. Profile IDs are unique, belong to manifest IDs, and every non-legacy
   manifest ID has exactly one profile.
3. The legacy exemption is exactly the 70 IDs frozen at `1f38620`; a new ID
   substituted at the same count is still required to have a profile.
4. Every expected attack is unique and lies on the declared grid inside its bar.
5. Every required silence is unique, on the grid, and never overlaps an attack
   on its declared line. When `note` is set, the rest is voice-specific and
   only attacks of that GM note on the declared line conflict with it.
6. The reading event selector is exactly the set of reading-line attacks.
7. Every expected event has exactly one limb assignment; no assignment targets
   an unknown event; simultaneous strokes never share a limb.
8. Every absent optional field is marked inapplicable with a non-empty reason;
   no present field is marked inapplicable.
9. Progression parents, learner prerequisites and assessment references resolve;
   progression parents are acyclic; role-specific link rules hold.
10. Assessment-only material is rejected from teaching, prerequisite and
    recommendation sequences.
11. Chester-like profiles declare fixed limbs, exactly one separate reading
    limb, a system cycle and a repeating pattern shown more than once for every
    fixed limb.
12. Notation intent covers rests versus ties, sticking, articulation and the
    rendering verification method.
13. Metadata difficulty features stay separate from tempo benchmarks, and the
    profile does not duplicate the manifest's authoritative exercise data.
14. The existing `R`/`L`/`F` parser stays compatible, with `F` disambiguated in
    the profile.
15. Positive and negative fixtures exist for every family.

## Adversarial review

The independent reviewer answers these ten questions for every new exercise:

1. What exactly does each limb play?
2. What skill does this exercise demonstrate?
3. What new demand does it add over its predecessor?
4. What accidental extra difficulty appears?
5. Does an existing exercise already satisfy this objective?
6. Is it physically playable as notated?
7. Does the notation communicate the rhythm unambiguously?
8. Is the material original?
9. Is the pathway placement justified?
10. What deliberately incorrect alternative would still pass the current tests?
    Add a regression test that rejects it.

Question 10 is mandatory. A test suite that cannot name a wrong alternative it
would accept is not yet specific enough.

## Assessment and unseen material

A reading milestone eventually has teaching, consolidation and a structurally
equivalent, musically unfamiliar assessment exercise. All of them are fixed and
reviewed; nothing is generated at runtime. Memorisation is not sight-reading
evidence, and an assessment that reuses a familiar reading line is only valid
when its novelty is demonstrated structurally.

## Objective-specific checks

Groove, sticking and dynamics have their own checks, separate from the R and C
criteria:

- **Groove**: the pulse and backbeat are stable, the kick/hat relationship is
  intentional, and the pattern is not a reading exercise in disguise.
- **Sticking**: the sticking produces the intended sound, honours hand/foot
  roles, and is not a rudiment relabelled for a different objective.
- **Dynamics**: accents, ghosts and layers are authored and measurable, not
  merely a uniform velocity offset.

These checks must also test co-occurrence within the same bars. A groove whose
left hand is correct on average but wrong where the accent lands fails. Tempo
benchmarks are reported separately from the 120 BPM feature reference.

## Evidence limits

MIDI and the schema can establish onsets, durations, instruments, declared
limbs, grid placement, pattern repetition, selectors and structural links. They
cannot establish physical limb use, genuine independence, sight-reading, feel,
or hardware latency. Those require human review and, where relevant, real-device
testing. Simulated Web MIDI or a headless browser does not establish physical
hardware latency or real-device frame rates.

## Validation and independent review procedure (#568)

#568 owns the executable musical checks and the complete procedure. The
procedure is:

1. Validate the schema and structural contract deterministically (this page's
   validation list).
2. Parse the tracked MIDI and reconstruct the normalised onset sets for the
   reading line, each fixed limb and the whole file.
3. Compare with the progression parent's MIDI-derived fingerprint, including
   track names, resolution and event order, and confirm the declared one-dimensional
   edit and invariants.
4. Evaluate R1-R8 or C1-C10 as applicable, counting onset sets separately from
   whole-file ratios.
5. Run the objective-specific groove, sticking and dynamics checks with
   same-bar co-occurrence.
6. Have an independent reviewer answer the ten adversarial questions, including
   naming the deliberately incorrect alternative and adding its regression
   test.
7. Record what was verified, what could not be verified, and the evidence
   limits above. A passing schema test never substitutes for a musical check.

The shared-pool fixture from #566 is reused: a valid profiled specialist must
survive loading and selection without entering Foundations. The manifest stays
authoritative, and the profile is keyed by stable ID with no second runtime
catalogue or generator.
