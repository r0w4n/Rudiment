# Exercise review template (#568)

This page is the checkout-runnable companion to
[`exercise-authoring.md`](exercise-authoring.md). It turns the ten adversarial
questions into a review record. Automated tests establish structure; they do
not establish genuine human independence, originality or playability.

## Runnable checks

Run from the repository root, in this order. They are focused: they do not
build the app or launch a browser.

```sh
# Schema, links, cycles, sequence isolation and the mutation controls.
cargo test -p rudiment-core --locked authoring

# Executable musical checks: exact onsets, fingerprints, profile/MIDI
# reconciliation, R1-R8 and C1-C10 with passing and single-fault fixtures.
cargo test -p rudiment-core --locked authoring_validation

# Inventory join (manifest, MIDI, hashes, meter, tempo, true bar span,
# note counts, profiles, notation references) and difficulty recomputation
# at 120 BPM with separate hand-band, prerequisite and benchmark checks.
cargo test -p rudiment-web --test difficulty_calibration

# Pathway resolution, stage order, assessment isolation, equipment fallback,
# shared mastery and unaffected paths.
cargo test -p rudiment-web --locked learning_paths

# Browser engraving, highway and playback coverage (requires a built dist/).
npx playwright test tests/e2e/notation-spacing.spec.ts tests/e2e/notation-playhead.spec.ts tests/e2e/highway-score-projection.spec.ts
```

## Rendering evidence

Engraving is covered by the browser specs above. The highway and its playback
projection are asserted against the same authored fixture (bars, onsets,
sticking, rests, accents and simultaneous hits) in
`tests/e2e/highway-score-projection.spec.ts`: the shared
`tests/e2e/authored-score-fixture.ts` event list is engraved directly by one
test and encoded as MIDI for the production parser by the other. The browser
test also starts the transport and checks the projected note position against
the current beat, a selected first/last-bar loop, and phone, tablet and desktop
widths.

Tie semantics are verified from rendered output: when a written duration
outlasts the next onset, `notation.mjs` carries the same pitch into the next
chord and engraves a VexFlow `StaveTie` instead of inventing a second attack.
`tests/e2e/notation-spacing.spec.ts` asserts the tie group and that the second
onset still reports only its own attacked note. The highway consumes attacks,
so a tied continuation is deliberately not a second highway note.

## Inventory deltas against a merge base

`reconcile_inventory(base, current, expected_additions)` in
`authoring_validation` compares exact stable-ID sets, never counts. Export the
manifest inventory from the ticket's merge base and the current checkout, then
pass the ticket's declared additions:

```sh
git show <merge-base>:web/public/exercises/rudiments/manifest.json > "$RUNNER_TEMP/base-manifest.json"
```

An ID that disappears is reported even when a new ID appears in the same
change, so a deletion or replacement can never offset an addition. A subset of
the tranche can be reconciled before every ticket lands; the complete
inventory is reconciled once they do.

`tranche_fixtures_reconcile_subsets_and_the_complete_set` demonstrates this
without waiting for the future assets: it uses the 70 frozen legacy IDs as the
merge base and synthetic IDs for the #569-#578 tranche (20 teaching/
consolidation files plus the matched assessment from #572). It reconciles a
three-ID subset, the 20 teaching files, and the complete 21-addition set
(70 + 21 = 91), and it rejects both a same-count replacement and a missing
declared addition. The matched assessment ID is kept disjoint from the teaching
subset; `assessment_material_cannot_leak_into_a_teaching_sequence` rejects it
if it is routed through a teaching sequence.

The combined pathway check is the `learning_paths` test command above. It
exercises all branches, stage order, assessment exclusion, equipment fallback
and shared history/mastery. The assessment-isolation rule at the profile layer
is also covered by
`cargo test -p rudiment-core --locked assessment_material_cannot_enter_teaching_prerequisite_or_recommendation_sequences`.

A musical mutation must regenerate any incidental hash in the fixture so that
a hash mismatch cannot mask a weak predicate.
`a_musical_mutation_regenerates_its_hash_and_still_fails` recomputes the
content hash after changing a note and shows that the musical predicate, not
the hash, reports the difference. When a check fails, fix the material or the
predicate - never the assertion.

## Review record

For every new or changed exercise, complete each row. "Evidence" is a file,
test name, MIDI event comparison or rendering, not an opinion.

| #   | Question                                                              | Answer | Evidence |
| --- | --------------------------------------------------------------------- | ------ | -------- |
| 1   | What exactly does each limb play?                                      |        |          |
| 2   | What skill does this exercise demonstrate?                             |        |          |
| 3   | What new demand does it add over its predecessor?                      |        |          |
| 4   | What accidental extra difficulty appears?                             |        |          |
| 5   | Does an existing exercise already satisfy this objective?             |        |          |
| 6   | Is it physically playable as notated?                                  |        |          |
| 7   | Does the notation communicate the rhythm unambiguously?               |        |          |
| 8   | Is the material original?                                             |        |          |
| 9   | Is the pathway placement justified?                                   |        |          |
| 10  | What deliberately incorrect alternative would still pass the tests?   |        |          |

Question 10 is mandatory: name the wrong alternative and add the regression
test that rejects it. A suite that cannot name one is not yet specific.

For each row also record the closest existing exercise, a counterexample, the
test that covers it and the result.

For a difficulty change, record the stored feature vector and composites, then
the hand band, prerequisites and tempo benchmarks separately. Explain the
consequences of the single edit (which feature moved and which composite
followed); never retag material or force a monotonic composite to satisfy a
selector.

## Reconstruction protocol

The reviewer reconstructs the exercise from its MIDI *before* reading the
author's claims:

1. Parse the MIDI and write down bar-relative onsets, notes, velocities and
   sticking per bar.
2. Group them by limb from the sticking and the instrument map.
3. Identify the repeating system, the reading line and every deviation.
4. Only then compare with the profile and the review record above.
5. Recompute difficulty features at 120 BPM and check the hand band,
   prerequisites and benchmarks separately. Do not retag material to make a
   selector agree.

## Evidence limits

MIDI and the schema establish onsets, durations, instruments, declared limbs,
grid placement, repetition, selectors and structural links. They cannot
establish physical limb use, genuine independence, sight-reading, feel or
hardware latency. Simulated Web MIDI and headless browsers do not establish
real-device behaviour.
