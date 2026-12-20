# Difficulty calibration (issue #498)

70 exercises compared at a 120 BPM reference tempo. Hand bands are unchanged.

- Band agreements: 36/70
- Spearman correlation with hand band: 0.558
- Spearman correlation with PAS learning order: 0.275 (positive is expected)

## Disagreements (review only)

| Exercise | Hand band | Derived band | Calibration index |
| --- | --- | --- | --- |
| `pas32_single_drag_tap` | 2 | 1 | 26.0 |
| `f03_singles_triplets` | 2 | 1 | 26.4 |
| `f06_doubles_sixteenths` | 2 | 1 | 26.6 |
| `w02_hand_count_pyramid` | 2 | 1 | 27.0 |
| `pas33_double_drag_tap` | 3 | 1 | 27.1 |
| `pas19_single_paradiddle_diddle` | 2 | 1 | 28.9 |
| `pas21_flam_accent` | 2 | 1 | 28.9 |
| `pas37_drag_paradiddle_2` | 3 | 1 | 28.9 |
| `pas17_double_paradiddle` | 2 | 1 | 30.1 |
| `pas36_drag_paradiddle_1` | 3 | 1 | 30.3 |
| `f08_singles_kick_eighths` | 1 | 2 | 30.9 |
| `w10_beginner_warmup` | 1 | 2 | 30.9 |
| `f15_basic_groove_eighths` | 1 | 2 | 31.3 |
| `f07_singles_kick_quarters` | 1 | 2 | 31.6 |
| `pas30_flam_drag` | 3 | 2 | 31.6 |
| `pas29_inverted_flam_tap` | 3 | 2 | 32.9 |
| `pas26_flam_paradiddle_diddle` | 3 | 2 | 33.6 |
| `pas40_triple_ratamacue` | 3 | 2 | 33.6 |
| `pas15_seventeen_stroke_roll` | 3 | 2 | 34.0 |
| `pas05_triple_stroke_roll` | 3 | 2 | 34.1 |
| `pas23_flamacue` | 3 | 2 | 34.1 |
| `pas24_flam_paradiddle` | 3 | 2 | 34.6 |
| `pas25_single_flammed_mill` | 3 | 2 | 34.6 |
| `pas35_single_dragadiddle` | 3 | 2 | 34.9 |
| `f16_basic_groove_moving_kick` | 2 | 3 | 35.1 |
| `pas06_double_stroke_open_roll` | 1 | 3 | 35.7 |
| `f09_singles_kick_triplets` | 2 | 3 | 37.7 |
| `pas01_single_stroke_roll` | 1 | 3 | 38.1 |
| `pas07_five_stroke_roll` | 2 | 3 | 38.4 |
| `f10_singles_kick_sixteenths` | 2 | 3 | 39.6 |
| `pas09_seven_stroke_roll` | 2 | 3 | 40.7 |
| `w06_beginner_coordination_pyramid` | 1 | 3 | 41.6 |
| `w11_intermediate_warmup` | 2 | 3 | 44.3 |
| `w07_full_coordination_pyramid` | 2 | 3 | 44.7 |

## Skill composite means

| Skill | Mean composite |
| --- | --- |
| rudiments | 32.5 |
| syncopation | 39.2 |
| limb-independence | 37.3 |
| groove | 41.5 |
| reading | 17.4 |
| foot-technique | 31.7 |
| fills | 32.2 |

## Explainability: strongest contributors per exercise

- `f01_singles_quarters`: limb-independence 33 - independent-patterns=0.33 (w 3.0), sticking-alternation=1.00 (w 1.0), limb-count=0.33 (w 2.0)
- `f02_singles_eighths`: limb-independence 33 - independent-patterns=0.33 (w 3.0), sticking-alternation=1.00 (w 1.0), limb-count=0.33 (w 2.0)
- `f03_singles_triplets`: groove 35 - density=0.50 (w 2.0), repetition-share=0.75 (w 1.0), offbeat-onset-share=0.67 (w 1.0)
- `f04_singles_sixteenths`: groove 40 - density=0.67 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `f05_doubles_eighths`: groove 27 - repetition-share=0.75 (w 1.0), density=0.33 (w 2.0), offbeat-onset-share=0.50 (w 1.0)
- `f06_doubles_sixteenths`: groove 40 - density=0.67 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `f07_singles_kick_quarters`: limb-independence 79 - simultaneous-hit-share=1.00 (w 2.0), independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0)
- `f08_singles_kick_eighths`: limb-independence 58 - simultaneous-hit-share=0.67 (w 2.0), limb-count=0.67 (w 2.0), independent-patterns=0.33 (w 3.0)
- `f09_singles_kick_triplets`: limb-independence 67 - independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0), simultaneous-hit-share=0.50 (w 2.0)
- `f10_singles_kick_sixteenths`: limb-independence 64 - independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0), sticking-alternation=1.00 (w 1.0)
- `f11_accent_displacement_eighths`: groove 38 - repetition-share=0.75 (w 1.0), density=0.33 (w 2.0), offbeat-onset-share=0.50 (w 1.0)
- `f12_accent_displacement_sixteenths`: groove 51 - density=0.67 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `f13_accent_ghost_control`: groove 62 - density=0.67 (w 2.0), velocity-spread=0.51 (w 1.5), accent-ghost-contrast=0.51 (w 1.5)
- `f14_basic_groove_quarters`: limb-independence 75 - simultaneous-hit-share=1.00 (w 2.0), independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0)
- `f15_basic_groove_eighths`: foot-technique 63 - simultaneous-hit-share=0.67 (w 2.0), limb-count=0.67 (w 1.0), independent-patterns=0.67 (w 1.0)
- `f16_basic_groove_moving_kick`: foot-technique 73 - simultaneous-hit-share=0.86 (w 2.0), limb-count=0.67 (w 1.0), independent-patterns=0.67 (w 1.0)
- `f17_groove_and_fill`: limb-independence 62 - independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0), simultaneous-hit-share=0.55 (w 2.0)
- `pas01_single_stroke_roll`: groove 52 - density=1.00 (w 2.0), offbeat-onset-share=0.88 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas02_single_stroke_four`: groove 40 - density=0.67 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas03_single_stroke_seven`: groove 38 - density=0.58 (w 2.0), repetition-share=0.75 (w 1.0), offbeat-onset-share=0.71 (w 1.0)
- `pas04_multiple_bounce_roll`: limb-independence 33 - independent-patterns=0.33 (w 3.0), sticking-alternation=1.00 (w 1.0), limb-count=0.33 (w 2.0)
- `pas05_triple_stroke_roll`: groove 51 - density=1.00 (w 2.0), offbeat-onset-share=0.83 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas06_double_stroke_open_roll`: groove 52 - density=1.00 (w 2.0), offbeat-onset-share=0.88 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas07_five_stroke_roll`: syncopation 59 - offbeat-onset-share=0.80 (w 3.0), displaced-accent-share=1.00 (w 2.0), subdivision-depth=0.64 (w 0.5)
- `pas08_six_stroke_roll`: groove 61 - density=1.00 (w 2.0), offbeat-onset-share=0.83 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas09_seven_stroke_roll`: groove 62 - density=1.00 (w 2.0), offbeat-onset-share=0.86 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas10_nine_stroke_roll`: groove 53 - density=0.75 (w 2.0), offbeat-onset-share=0.78 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas11_ten_stroke_roll`: groove 56 - density=0.83 (w 2.0), offbeat-onset-share=0.80 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas12_eleven_stroke_roll`: syncopation 60 - offbeat-onset-share=0.82 (w 3.0), displaced-accent-share=1.00 (w 2.0), subdivision-depth=0.64 (w 0.5)
- `pas13_thirteen_stroke_roll`: groove 61 - density=1.00 (w 2.0), offbeat-onset-share=0.85 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas14_fifteen_stroke_roll`: groove 62 - density=1.00 (w 2.0), offbeat-onset-share=0.87 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas15_seventeen_stroke_roll`: groove 53 - density=0.71 (w 2.0), offbeat-onset-share=0.82 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas16_single_paradiddle`: groove 51 - density=0.67 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas17_double_paradiddle`: groove 46 - density=0.50 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas18_triple_paradiddle`: groove 51 - density=0.67 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas19_single_paradiddle_diddle`: groove 46 - density=0.50 (w 2.0), offbeat-onset-share=0.75 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas20_flam`: syncopation 63 - offbeat-onset-share=1.00 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), subdivision-depth=0.09 (w 0.5)
- `pas21_flam_accent`: syncopation 57 - omitted-downbeat-share=1.00 (w 2.0), offbeat-onset-share=0.50 (w 3.0), displaced-accent-share=0.50 (w 2.0)
- `pas22_flam_tap`: syncopation 67 - offbeat-onset-share=0.75 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=0.50 (w 2.0)
- `pas23_flamacue`: syncopation 82 - offbeat-onset-share=0.80 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=1.00 (w 2.0)
- `pas24_flam_paradiddle`: syncopation 80 - offbeat-onset-share=0.75 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=1.00 (w 2.0)
- `pas25_single_flammed_mill`: syncopation 80 - offbeat-onset-share=0.75 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=1.00 (w 2.0)
- `pas26_flam_paradiddle_diddle`: syncopation 67 - offbeat-onset-share=0.75 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=0.50 (w 2.0)
- `pas27_pataflafla`: syncopation 80 - offbeat-onset-share=0.75 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=1.00 (w 2.0)
- `pas28_swiss_army_triplet`: syncopation 72 - offbeat-onset-share=0.83 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=0.50 (w 2.0)
- `pas29_inverted_flam_tap`: syncopation 67 - offbeat-onset-share=0.75 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=0.50 (w 2.0)
- `pas30_flam_drag`: syncopation 63 - omitted-downbeat-share=1.00 (w 2.0), offbeat-onset-share=0.62 (w 3.0), displaced-accent-share=0.50 (w 2.0)
- `pas31_drag`: syncopation 63 - offbeat-onset-share=1.00 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), subdivision-depth=0.09 (w 0.5)
- `pas32_single_drag_tap`: syncopation 44 - omitted-downbeat-share=1.00 (w 2.0), offbeat-onset-share=0.50 (w 3.0), subdivision-depth=0.09 (w 0.5)
- `pas33_double_drag_tap`: syncopation 57 - omitted-downbeat-share=1.00 (w 2.0), offbeat-onset-share=0.50 (w 3.0), displaced-accent-share=0.50 (w 2.0)
- `pas34_lesson_25`: syncopation 52 - offbeat-onset-share=0.67 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), subdivision-depth=0.27 (w 0.5)
- `pas35_single_dragadiddle`: groove 56 - density=0.83 (w 2.0), offbeat-onset-share=0.80 (w 1.0), repetition-share=0.75 (w 1.0)
- `pas36_drag_paradiddle_1`: groove 43 - density=0.42 (w 2.0), repetition-share=0.75 (w 1.0), offbeat-onset-share=0.70 (w 1.0)
- `pas37_drag_paradiddle_2`: groove 45 - density=0.50 (w 2.0), repetition-share=0.75 (w 1.0), offbeat-onset-share=0.67 (w 1.0)
- `pas38_single_ratamacue`: rudiments 66 - sticking-alternation=0.77 (w 2.0), drag-density=1.00 (w 1.5), flam-density=0.75 (w 1.5)
- `pas39_double_ratamacue`: syncopation 67 - offbeat-onset-share=0.70 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), displaced-accent-share=0.50 (w 2.0)
- `pas40_triple_ratamacue`: syncopation 53 - offbeat-onset-share=0.67 (w 3.0), omitted-downbeat-share=1.00 (w 2.0), subdivision-depth=0.45 (w 0.5)
- `single-paradiddle`: groove 38 - repetition-share=0.75 (w 1.0), density=0.33 (w 2.0), offbeat-onset-share=0.50 (w 1.0)
- `w01_eight_on_a_hand`: groove 29 - repetition-share=0.88 (w 1.0), density=0.33 (w 2.0), offbeat-onset-share=0.50 (w 1.0)
- `w02_hand_count_pyramid`: groove 43 - density=0.67 (w 2.0), repetition-share=0.94 (w 1.0), offbeat-onset-share=0.75 (w 1.0)
- `w03_beginner_subdivision_pyramid`: reading 34 - pattern-entropy=0.51 (w 2.0), subdivision-depth=0.27 (w 2.0), phrase-length=0.50 (w 1.0)
- `w04_full_subdivision_pyramid`: reading 49 - pattern-entropy=0.65 (w 2.0), phrase-length=0.75 (w 1.0), subdivision-depth=0.27 (w 2.0)
- `w05_advanced_subdivision_pyramid`: reading 68 - pattern-entropy=0.76 (w 2.0), phrase-length=1.00 (w 1.0), subdivision-depth=0.45 (w 2.0)
- `w06_beginner_coordination_pyramid`: limb-independence 71 - independent-patterns=0.67 (w 3.0), simultaneous-hit-share=0.67 (w 2.0), limb-count=0.67 (w 2.0)
- `w07_full_coordination_pyramid`: limb-independence 69 - independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0), simultaneous-hit-share=0.61 (w 2.0)
- `w08_advanced_coordination_pyramid`: limb-independence 89 - independent-patterns=1.00 (w 3.0), limb-count=1.00 (w 2.0), simultaneous-hit-share=0.57 (w 2.0)
- `w09_singles_to_doubles`: fills 35 - density=0.50 (w 2.0), pattern-entropy=0.33 (w 1.5), peak-density=0.40 (w 1.0)
- `w10_beginner_warmup`: limb-independence 57 - independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0), sticking-alternation=0.81 (w 1.0)
- `w11_intermediate_warmup`: limb-independence 55 - independent-patterns=0.67 (w 3.0), limb-count=0.67 (w 2.0), sticking-alternation=0.80 (w 1.0)
- `w12_advanced_warmup`: limb-independence 79 - independent-patterns=1.00 (w 3.0), limb-count=1.00 (w 2.0), sticking-alternation=0.81 (w 1.0)
