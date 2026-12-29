# Stage 8 compound meter studies (Z05a, #725)

These three original 6/8 studies were authored in Z05a (#725) while stage 8
was unpublished. Z05b (#726) added the swing-ride family and published stage 8
with both outcomes; see `docs/stage-8-swing-ride.md` for the published state.

| ID                             | Role                      | 6/8 purpose                                                                     |
| ------------------------------ | ------------------------- | ------------------------------------------------------------------------------- |
| `c01_six_eight_pulse_grouping` | first teaching            | Two dotted-quarter pulses per bar, six eighth positions, alternating singles.   |
| `c02_six_eight_rest_reading`   | consolidation/application | Explicit reading rests against a RH closed-hat dotted-pulse anchor.             |
| `c03_six_eight_kit_backing`    | consolidation/application | Prepared kit backing with a distinct displaced snare consolidation in bars 3-4. |

## Triplet preparation bridge

`c01` progresses from `f03_singles_triplets`. The three-note single-stroke
group is the common pulse unit: F03 groups three triplet eighths per quarter,
while 6/8 regroups the same three-note idea into two dotted-quarter pulses per
bar (eighth positions 1 and 4), six eighths total, with the compound barline
added. Tempo stays 60 BPM with the quarter note as the BPM unit.

## Musical checks

All studies are 4 bars of 6/8 at 60 BPM, grid 1 (eighth-note meter beats), and
use GM 38 snare, GM 42 closed hat and GM 36 kick. `c01` accents the two dotted
pulses at 100 with alternating RH/LH singles at 80 on other eighths. `c02` keeps
RH hat on positions 0 and 3 of every bar, uses LH snare reading with six
declared eighth rests (bar 1 position 5; bar 2 positions 1 and 4; bar 3
positions 2, 4 and 5), re-enters on beat 1 every bar and fills all six eighths
in bar 4. `c03` adds a complete kit backing: hat on all six eighths and kick on
the dotted pulses 0 and 3 in every bar, snare on positions 2 and 5 in bars 1-2
and displaced to positions 1 and 4 in bars 3-4 as a distinct consolidation
pattern.

## Mapping and publication state

- Outcome `compound-meter`: primary assignments `c01` first teaching and `c02`,
  `c03` consolidation/application, family `compound-pulse-and-phrase`.
- Pair contrasts and equipment cases are recorded in `manifest.json`; required
  gear is snare only for `c01`, hi-hat and snare for `c02`, and bass drum,
  bass-drum pedal, hi-hat and snare for `c03`. Fallbacks use only practice-pad
  and state what gear evidence is missing.
- Skill tags stay below the focused Groove/Limb-independence threshold (20):
  groove 16, reading 15, limb-independence 10, foot-technique 10; no
  syncopation tag.
- In this Z05a slice stage 8 remained `unseen_evidence: true` with missing
  outcome `swing-repertoire`; Z05b (#726) supplies that outcome and publishes
  stage 8. No assessment probe was added.

## Focused check

```sh
cargo test -p rudiment-web --locked --test exercise_compound_phrase
cargo test -p rudiment-web --locked --test stage_map
cargo test -p rudiment-web --locked --bin rudiment-web
```

Expected at the Z05a slice: `exercise_compound_phrase` 1 passed; `stage_map`
4 passed; binary tests 288 passed, 1 ignored. After Z05b the binary count is
289 passed, 1 ignored, after Z05c (#727) it is 290 passed, 1 ignored, and
after Z05d (#728) it is 291 passed, 1 ignored. The focused test reconstructs every 6/8 attack
and rest from the brief, checks exact ticks, velocities, limbs, phrase
boundaries and returns to beat 1, and includes a 4/4 rebar mutation that passes
under a mistaken 4/4 interpretation but is rejected against the real 6/8
evidence.
