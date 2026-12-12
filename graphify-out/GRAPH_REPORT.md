# Graph Report - Rudiment  (2026-12-12)

## Corpus Check
- 219 files · ~331,821 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 87 file(s) not represented in the graph (top: .mid 83, (none) 3, .toml 1)
- WARNING: 87 of 306 files seen (28%) have no supported extractor and are missing from this graph entirely. It may look complete while representing only part of the codebase.

## Summary
- 3237 nodes · 5650 edges · 221 communities (187 shown, 34 thin omitted)
- Extraction: 94% EXTRACTED · 6% INFERRED · 0% AMBIGUOUS · INFERRED: 342 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- Adaptive Core Types
- Codex Go Smoke Workflow
- AI Native Issue Workflow
- JS/WASM Bindings
- Learning Paths Progress
- Audio Bridge
- Core MIDI Library
- Timing Thresholds
- Dynamics Assessment
- Adaptive Practice UI
- QA & E2E Tooling
- Frontier Engine Example
- Adaptive Controller Logic
- Adaptive Controller API
- Pages Deployment Workflow
- Adaptive Settings
- Frontier Tests
- Performance Manifest
- Frontier Allocator
- AI Review Reconciliation
- Performance Runner Script
- Incremental Scorer
- Calibration Session UI
- Quality Workflow
- NPM Scripts
- AI Branch Sync Workflow
- CodeQL Analysis
- Security Workflow
- Presentation Integration Docs
- Leptos DOM Helpers
- Adaptive Projection Tests
- Scoring Study Example
- Adaptive Legend E2E
- Diagnostics Sampling
- Performance Workflow
- Issue Lock Agent Outputs
- Audio Sample Generation
- Issue Lock Environment
- Issue Lock Outputs
- Codex Smoke Environment
- Codex Smoke Outputs
- Kit Mapping E2E
- Rudiment Reference Manifest
- Highway Controller Tests
- Core Acceptance Tests
- Incremental Scorer Internals
- Presentation Types
- Articulation Model
- MIDI Instrument Classification
- Codex Smoke Workflow Outputs
- Issue Lock Workflow
- Issue Lock Checkout Steps
- Codex Smoke Checkout Steps
- Fixture Preparation Script
- Notation Feedback Progress
- Playwright Config
- Dev Script Tooling
- QA Runner Script
- Opencode AI Task Inputs
- Web Entry & Demo
- Architecture Guidance Docs
- Adaptive Diagnostics
- MIDI Timestamp Audit Docs
- Dependabot Config
- Accessibility Testing
- Sticking Clearance E2E
- Expected Hit Model
- TypeScript Config
- Bridge Selection & Focus
- Adaptive UI Announcements
- Scoring V4 Example
- Adversarial Review Contract
- AI PR Preview Checkout
- Issue Lock Permissions
- Opencode Task Comment Input
- Package Dependencies
- Build Provenance Tests
- Remediation Feedback Reset E2E
- Remediation Focus E2E
- Adaptive Phase Model
- App Modes
- Setup AI Task Action
- Adversarial Review Workflow
- Frame Metrics Script
- Adaptive Continuity E2E
- Adaptive Handoff E2E
- Drummers Call Engraving
- Bridge Judgement Rendering
- Achievements & Stars
- Adaptive Actions
- Adversarial Review Inputs
- CI Remediation Env
- AI PR Preview Steps
- Extended Performance Inputs
- Build Provenance Script
- Notation Spacing E2E
- MIDI Auto-Connect
- Setup Rudiment Action
- CI Remediation Triggers
- AI PR Preview Cleanup
- AI PR Preview Reporting
- Codex Smoke Concurrency
- Opencode AI Task Workflow
- Dev Dependencies
- Remediation Router Tests
- Learning Paths E2E
- Score Feedback Bridge
- Judgement Model
- MIDI Error Types
- Learning Paths Docs
- Setup Rudiment Inputs
- Setup Rudiment Runtime
- Setup Rudiment Cache Steps
- Adversarial Review Advisory
- AI PR Preview Env
- AI PR Preview Build
- AI PR Preview Credentials
- Issue Lock Steps
- Codex Smoke Steps
- Codex Smoke Agent Job
- Bar Practice Entry E2E
- Path Announcement E2E
- Unmatched Markers
- Audio Attribution
- Favourites & Filters
- Adaptive Cycle Docs
- Setup Rudiment Env
- Adversarial Review Permissions
- CI Remediation Environment
- CI Remediation Evaluate Job
- Codex Smoke Activation
- Codex Smoke Context Input
- Opencode AI Task Job
- Fixture Generation Script
- Performance Compare Script
- Adaptive Count-In E2E
- Wrong Instrument E2E
- Responsive Landscape E2E
- Roll Engraving
- 9 Stroke Roll Engraving
- GH-AW Workflow Concepts
- Performance Award
- Test Baseline Docs
- Dynamics Design Docs
- Metronome Tempo E2E
- Metronome Header E2E
- Playhead Bounds E2E
- Wake Lock E2E
- Single Paradiddle Engraving
- Highway Bridge Events
- SVG Highway Renderer
- Calibration Stages
- AI PR Preview Docs
- ESLint Config
- CI Remediation Concurrency
- AI PR Preview Publish
- AI PR Preview Failure Report
- Remediation Event Input
- Task Mode Input
- Opencode Workflow Triggers
- Project Documentation Notes
- Style Guide Components
- Mother Roll Engraving
- 7 Stroke Roll Engraving
- Double Paradiddle Engraving
- Reference Fixture Docs
- MIDI Stamp Domains
- Exercise Catalogue Docs
- Timing Precision Docs
- CI Remediation Dry Run
- CI Remediation Permissions
- Conflict Base Input
- Conflict Head Input
- Dry Run Input
- Remediation Max Attempts
- Remediation Run ID
- Session Modes E2E
- Visibility Recovery E2E
- Single Drag Engraving
- Single Ratamacue Engraving
- Context Popup
- Performance Policy Docs
- QA Workflow Docs
- Save Cache Input
- Bridge Build Script
- Prettier Config
- Hard Flams Engraving
- Flam Paradiddle Engraving
- Rudiments Manifest
- Git Workflow Docs
- Engraving Dependencies
- Preview Merge Docs
- Exercise Library Screenshot
- Trunk Cache Output
- IndexedDB Persistence
- Web MIDI Adapter
- Practice View Screenshot
- Notation Feedback Notes
- Crate Packages
- Install Hooks Script
- Manual Test Checklists
- Serde WASM Boundary
- AI Task Environment
- MIDI Modal Contract
- QA Security Model
- README Learning Paths
- iPad Wake Lock
- Metronome Checklist
- Metronome Recordings
- Tom Samples
- Favicon

## God Nodes (most connected - your core abstractions)
1. `App()` - 139 edges
2. `env` - 111 edges
3. `env` - 109 edges
4. `AdaptiveController` - 42 edges
5. `test` - 40 edges
6. `ObservedHit` - 37 edges
7. `@playwright/test` - 37 edges
8. `SessionSummary` - 36 edges
9. `assessment_attempt()` - 33 edges
10. `clean_attempt()` - 33 edges

## Surprising Connections (you probably didn't know these)
- `App()` --calls--> `classify_midi()`  [INFERRED]
  web/src/main.rs → crates/core/src/lib.rs
- `App()` --calls--> `parse_midi()`  [INFERRED]
  web/src/main.rs → crates/core/src/lib.rs
- `builtin_library_levels_have_valid_midi_and_simple_beginner_patterns()` --calls--> `parse_midi()`  [INFERRED]
  web/src/main.rs → crates/core/src/lib.rs
- `startup_paradiddle_and_library_entry_share_canonical_identity()` --calls--> `parse_midi()`  [INFERRED]
  web/src/main.rs → crates/core/src/lib.rs
- `App()` --calls--> `paradiddle()`  [INFERRED]
  web/src/main.rs → crates/core/src/lib.rs

## Import Cycles
- None detected.

## Hyperedges (group relationships)
- **Playhead smoothness investigation** — notation_feedback_progress_composited_playhead_overlay, notation_feedback_progress_deferred_scoring_tick, notation_feedback_progress_on_device_hud, notation_feedback_progress_diagnostic_switches, notation_feedback_progress_instrumentation_observer_effect, performance_steady_playback_metrics [INFERRED 0.85]
- **Settings overlay design system** — rudiment_style_guide_design_tokens, rudiment_style_guide_settings_overlay_surface, rudiment_style_guide_popover_primitive, rudiment_style_guide_metronome_popover, rudiment_style_guide_rejected_neon_variation [INFERRED 0.85]
- **QA gate pipeline** — qa_shared_commands, qa_build_fingerprint, qa_performance_authority, qa_accessibility_scope, qa_hooks, qa_github_actions [INFERRED 0.85]
- **Rudiment scoring policy evolution** — docs_scoring_policy_v4_scoring_policy_v4, docs_scoring_study_incremental_scoring_study, docs_scoring_frontier_study_incremental_scoring_frontier_study, docs_scoring_frontier_policy_candidate_incremental_scoring_policy [INFERRED 0.85]
- **iPad playhead judder investigation** — docs_p1_playhead_judder_traceability_p1_playhead_judder_remediation, docs_playhead_clock_projection_playhead_clock_projection, docs_midi_timestamp_audit_physical_midi_timestamp_audit [INFERRED 0.75]
- **Rudiment Reference Fixture Package** — tests_fixtures_rudiment_reference_readme_fixture_set, tests_fixtures_rudiment_reference_readme_lyric_hand_convention, tests_fixtures_rudiment_reference_readme_manifest_model, tests_fixtures_rudiment_reference_readme_midi_encoding, tests_fixtures_rudiment_reference_readme_historical_rudiment_set [INFERRED 0.85]
- **Rudiment Bundled Audio Sample Sources** — web_public_audio_attribution_acoustic_snare_layers, web_public_audio_attribution_acoustic_kit, web_public_audio_attribution_synth_kick, web_public_audio_attribution_derived_tom2, web_public_audio_attribution_vcsl_metronome [INFERRED 0.85]
- **7 Stroke Roll Snare Notation Components** — tests_fixtures_rudiment_reference_03_7_stroke_roll_7_stroke_roll, tests_fixtures_rudiment_reference_03_7_stroke_roll_r_l_sticking_pattern, tests_fixtures_rudiment_reference_03_7_stroke_roll_snare_drum [INFERRED 0.85]
- **9 Stroke Roll Reference Exercise** — tests_fixtures_rudiment_reference_04_9_stroke_roll_9_stroke_roll, tests_fixtures_rudiment_reference_04_9_stroke_roll_sticking_pattern, tests_fixtures_rudiment_reference_04_9_stroke_roll_snare_drum, tests_fixtures_rudiment_reference_04_9_stroke_roll_4_4_at_quarter_72_bpm [INFERRED 0.75]
- **Single Paradiddle Reference Engraving Set (SVG + PNG)** — tests_fixtures_rudiment_reference_06_single_paradiddle_single_paradiddle_reference_engraving_svg, tests_fixtures_rudiment_reference_06_single_paradiddle_single_paradiddle_reference_engraving_png, tests_fixtures_rudiment_reference_06_single_paradiddle_single_paradiddle [INFERRED 0.95]
- **Double Paradiddle Notation Components** — tests_fixtures_rudiment_reference_07_double_paradiddle_double_paradiddle, tests_fixtures_rudiment_reference_07_double_paradiddle_snare_drum, tests_fixtures_rudiment_reference_07_double_paradiddle_eighth_note_triplets, tests_fixtures_rudiment_reference_07_double_paradiddle_rlrlrr_lrlrll_sticking [INFERRED 0.75]
- **Single Drag Notation Components** — tests_fixtures_rudiment_reference_09_single_drag_single_drag, tests_fixtures_rudiment_reference_09_single_drag_snare_drum, tests_fixtures_rudiment_reference_09_single_drag_grace_strokes [INFERRED 0.75]
- **Single Rotamacue Reference Fixture Pair** — tests_fixtures_rudiment_reference_10_single_rotamacue_single_rotamacue_engraving, tests_fixtures_rudiment_reference_10_single_rotamacue_single_rotamacue_reference_notation, tests_fixtures_rudiment_reference_10_single_rotamacue_single_rotamacue [INFERRED 0.85]
- **Drummers Call Notation Specification** — tests_fixtures_rudiment_reference_11_advanced_the_drummers_call_study_the_drummers_call_advanced_study, tests_fixtures_rudiment_reference_11_advanced_the_drummers_call_study_snare_drum, tests_fixtures_rudiment_reference_11_advanced_the_drummers_call_study_4_4_meter, tests_fixtures_rudiment_reference_11_advanced_the_drummers_call_study_quarter_note_72_bpm, tests_fixtures_rudiment_reference_11_advanced_the_drummers_call_study_sticking_notation, tests_fixtures_rudiment_reference_11_advanced_the_drummers_call_study_eight_bar_form [EXTRACTED 1.00]
- **Exercise Library UI** — docs_screenshots_exercise_library_exercise_library, docs_screenshots_exercise_library_rudiment_categories, docs_screenshots_exercise_library_exercise_browsing [INFERRED 0.75]

## Communities (221 total, 34 thin omitted)

### Community 0 - "Adaptive Core Types"
Cohesion: 0.02
Nodes (75): adaptive_bar_practice_reentry_counts_in_after_leaving(), adaptive_clamped_remediation_entry_still_counts_in(), adaptive_count_in_bars(), adaptive_diagnostic_attempt_counts_in_at_the_original_tempo(), AdaptiveAdvance, AdvanceSlot, CAL_BEAT_MS, CAL_COUNT_IN_BEATS (+67 more)

### Community 1 - "Codex Go Smoke Workflow"
Cohesion: 0.02
Nodes (104): AWF_REFLECT_ENABLED, CODEX_API_KEY, CODEX_HOME, COPILOT_GITHUB_TOKEN, DEBUG, GATEWAY_PID, GH_AW_ACTIONS_DIR, GH_AW_AGENT_FILES (+96 more)

### Community 2 - "AI Native Issue Workflow"
Cohesion: 0.02
Nodes (102): AWF_REFLECT_ENABLED, CODEX_API_KEY, CODEX_HOME, COPILOT_GITHUB_TOKEN, DEBUG, GH_AW_ACTIONS_DIR, GH_AW_AGENT_FILES, GH_AW_AGENT_FOLDERS (+94 more)

### Community 3 - "JS/WASM Bindings"
Cohesion: 0.04
Nodes (72): App(), audio_output_running(), auto_connect_midi(), bind_drop(), bind_presentation_snapshot(), bind_score_selection(), choose_midi(), clear_history() (+64 more)

### Community 4 - "Learning Paths Progress"
Cohesion: 0.08
Nodes (63): all_complete_paths_report_completion_and_no_recommendation(), attempted(), best_gold_stars(), best_gold_stars_follow_the_existing_star_tiers(), both_paths_resolve_against_the_catalogue_without_unknown_or_duplicate_ids(), catalogue_entry(), each_path_tracks_progress_independently(), FOUNDATIONS_ID (+55 more)

### Community 5 - "Audio Bridge"
Cohesion: 0.04
Nodes (36): audibleBeat(), audio, bindDrop(), chooseMidi(), clampVelocity(), dbPromise, deferTick(), diagnostics (+28 more)

### Community 6 - "Core MIDI Library"
Cohesion: 0.06
Nodes (46): ambiguous_lyrics_are_not_guessed(), corrupt_midi_is_rejected(), doubles_eighths_use_rrll_groups(), drum_map_covers_extended_gm_percussion_and_compound_meter(), Exercise, fixture(), format_zero_with_channel_ten_ignores_melodic_channels(), fundamental_catalogue_matches_specification() (+38 more)

### Community 7 - "Timing Thresholds"
Cohesion: 0.08
Nodes (44): DEFAULT_GOOD_MS, DEFAULT_MATCH_MS, DEFAULT_PERFECT_MS, attempt(), bounded_history_prevents_stale_precision_from_dominating(), canonical_match_ms(), canonical_scoring_is_untouched_by_adaptive_state(), cap_is_respected_even_for_struggling_dense_material() (+36 more)

### Community 8 - "Dynamics Assessment"
Cohesion: 0.07
Nodes (43): assess(), AUTHORED_ACCENT_VELOCITY, AUTHORED_GHOST_VELOCITY, authored_intent_convention_matches_issue_113_velocities(), AUTHORED_TAP_VELOCITY, calibrated(), calibration_outlier_rejection_keeps_saturated_extremes_out_of_the_range(), CalibrationBuilder (+35 more)

### Community 9 - "Adaptive Practice UI"
Cohesion: 0.10
Nodes (44): adaptive_attempts_count_in_on_full_sheets_and_tempo_changes(), an_empty_bar_passes_when_the_player_does_not_add_a_hit(), bar_attempt_is_good(), bar_passes_only_when_every_note_is_perfect_or_good(), BarSequence, beats_per_bar(), display_expected_id(), exercise_beats() (+36 more)

### Community 10 - "QA & E2E Tooling"
Cohesion: 0.07
Nodes (7): eightBarMidi(), expandLibraryFilters(), FILTERS_TOGGLE_NAME, selectDisplayMode(), test, FAVOURITE_SEED, manifest

### Community 11 - "Frontier Engine Example"
Cohesion: 0.13
Nodes (18): better(), Budget, Confirmation, Failure, Finished, InvalidInput, LateDelivery, Overload (+10 more)

### Community 12 - "Adaptive Controller Logic"
Cohesion: 0.22
Nodes (39): accuracy_bands_and_exact_boundaries(), assessment_attempt(), attempt(), bar_practice_focus_targets_the_most_failed_bar(), bounded_cycle_ends_in_factual_plateau_indication(), clean_assessment_increases_bpm_by_ten(), completing_all_bars_returns_to_assessment_and_only_a_clean_pass_speeds_up(), consolidation_accuracy_bands_advance_repeat_or_remediate() (+31 more)

### Community 13 - "Adaptive Controller API"
Cohesion: 0.17
Nodes (8): AdaptiveController, AdaptiveDecision, AssessmentVerdict, format_bpm(), reset_starts_a_new_assessment(), round_bpm(), SessionSummary, timing_hit_counts()

### Community 14 - "Pages Deployment Workflow"
Cohesion: 0.06
Nodes (36): runs-on, steps, timeout-minutes, concurrency, cancel-in-progress, group, environment, needs (+28 more)

### Community 15 - "Adaptive Settings"
Cohesion: 0.07
Nodes (30): AdaptiveSettings, CHALLENGE_MAX_STEPS, CHALLENGE_STEP_BPM, CONSOLIDATION_ADVANCE_ACCURACY_PCT, CONSOLIDATION_MAX_REPS, CONSOLIDATION_MIN_REPS_LONG, CONSOLIDATION_MIN_REPS_SHORT, CONSOLIDATION_TARGET_SECONDS (+22 more)

### Community 16 - "Frontier Tests"
Cohesion: 0.15
Nodes (29): a_dense_gap_can_remain_unresolved_because_a_later_extra_changes_the_optimum(), a_violated_watermark_can_invalidate_an_already_emitted_miss(), all_original_880_cases_match_the_independent_candidate_policy(), check_event(), compare(), dense_continuous_passage_confirms_prefixes_before_the_end(), exact_raw_note_still_precedes_timing_error_in_the_candidate_policy(), grace_tempo_calibration_and_repetition_keep_ids() (+21 more)

### Community 17 - "Performance Manifest"
Cohesion: 0.06
Nodes (34): bars, bpm, name, noteCount, simultaneousEvery, subdivision, bars, bpm (+26 more)

### Community 18 - "Frontier Allocator"
Cohesion: 0.11
Nodes (18): ALLOCATOR, BYTES, CALLS, Counting, ENABLED, frontier_hit(), hit(), main() (+10 more)

### Community 19 - "AI Review Reconciliation"
Cohesion: 0.06
Nodes (32): jobs, reconcile, name, on, push, schedule, workflow_dispatch, workflow_run (+24 more)

### Community 20 - "Performance Runner Script"
Cohesion: 0.08
Nodes (29): baseURL, browserVersion, configurePractice(), createContext(), durationMs, estimatedRefresh, fixtureManifest, loadFixture() (+21 more)

### Community 21 - "Incremental Scorer"
Cohesion: 0.12
Nodes (14): IncrementalObserved, IncrementalScorer, IncrementalScoringError, LateDelivery, NonFiniteTime, Overloaded, LocalPlan, prefer_local_plan() (+6 more)

### Community 22 - "Calibration Session UI"
Cohesion: 0.09
Nodes (25): CalibrationCue, CalibrationHit, Extra, Measured, Practice, CalibrationSession, CalibrationSlot, Measured (+17 more)

### Community 23 - "Quality Workflow"
Cohesion: 0.08
Nodes (30): name, runs-on, steps, timeout-minutes, name, runs-on, steps, timeout-minutes (+22 more)

### Community 24 - "NPM Scripts"
Cohesion: 0.07
Nodes (30): scripts, build, bundle, check, dev, fixtures, format:check, hooks:install (+22 more)

### Community 25 - "AI Branch Sync Workflow"
Cohesion: 0.07
Nodes (27): jobs, sync, name, on, push, schedule, workflow_dispatch, workflow_run (+19 more)

### Community 26 - "CodeQL Analysis"
Cohesion: 0.07
Nodes (27): name, runs-on, steps, strategy, timeout-minutes, jobs, analyze, language (+19 more)

### Community 27 - "Security Workflow"
Cohesion: 0.07
Nodes (27): name, runs-on, steps, timeout-minutes, jobs, dependencies, name, on (+19 more)

### Community 28 - "Presentation Integration Docs"
Cohesion: 0.09
Nodes (18): Highway controller, Presentation host, Optional presentation integration, SVG Highway renderer, Candidate incremental scoring policy, Maximum-cardinality frontier prototype, Watermark-based confirmation, Incremental scoring frontier study (+10 more)

### Community 29 - "Leptos DOM Helpers"
Cohesion: 0.11
Nodes (19): CalibrationOutcome, CalibrationSection(), clear_score_feedback(), dismiss_import_delete(), dismiss_result(), focus_import_delete(), focus_stats_close(), load_bundled_from_library() (+11 more)

### Community 30 - "Adaptive Projection Tests"
Cohesion: 0.12
Nodes (17): adaptive_projection_collapses_perfect_and_good_into_single_visible_good(), adaptive_projection_leaves_unmatched_and_out_of_window_results_alone(), adaptive_projection_never_mutates_the_canonical_entries(), drained_tail_feedback_is_erased_without_touching_successor_judgements(), FeedbackPresenter, FeedbackProjector, include_failed_repeat_attempts(), live() (+9 more)

### Community 31 - "Scoring Study Example"
Cohesion: 0.24
Nodes (16): compare(), exhaustive_small_ordered_sequences_expose_tie_break_divergence(), expected(), extra(), grace_cluster_and_repeated_ids_compare_on_the_expanded_timeline(), Group, late_boundary_and_final_note_are_not_missed_early(), main() (+8 more)

### Community 32 - "Adaptive Legend E2E"
Cohesion: 0.09
Nodes (8): @playwright/test, passes, passesValue, TARGETS, setTempo(), skipOnboarding(), startPractice(), TraceFrame

### Community 33 - "Diagnostics Sampling"
Cohesion: 0.16
Nodes (21): delivery_burst_runs(), diagnostic_sample(), DiagnosticEntry, diagnostics_entries_from_ring(), diagnostics_ring_is_bounded_and_keeps_the_newest_messages(), diagnostics_ring_retains_hidden_traffic_for_a_reopening_view(), DiagnosticSample, format_stamp_audit_line() (+13 more)

### Community 34 - "Performance Workflow"
Cohesion: 0.10
Nodes (22): if, runs-on, steps, timeout-minutes, runs-on, steps, timeout-minutes, jobs (+14 more)

### Community 35 - "Issue Lock Agent Outputs"
Cohesion: 0.09
Nodes (22): outputs, agentic_engine_timeout, ai_credits_rate_limit_error, aic, ambient_context, checkout_pr_invalidated, checkout_pr_success, has_patch (+14 more)

### Community 36 - "Audio Sample Generation"
Cohesion: 0.09
Nodes (4): Judgement, loopPopoverViewports, manifest, topNavSelectors

### Community 37 - "Issue Lock Environment"
Cohesion: 0.10
Nodes (21): env, env, DEFAULT_BRANCH, GH_AW_ASSETS_ALLOWED_EXTS, GH_AW_ASSETS_BRANCH, GH_AW_ASSETS_MAX_SIZE_KB, GH_AW_MAX_DAILY_AI_CREDITS, GH_AW_MCP_LOG_DIR (+13 more)

### Community 38 - "Issue Lock Outputs"
Cohesion: 0.10
Nodes (21): outputs, aw_context, body, comment_id, comment_repo, daily_ai_credits_estimated, daily_ai_credits_exceeded, daily_ai_credits_guardrail_error (+13 more)

### Community 39 - "Codex Smoke Environment"
Cohesion: 0.10
Nodes (21): env, env, DEFAULT_BRANCH, GH_AW_ASSETS_ALLOWED_EXTS, GH_AW_ASSETS_BRANCH, GH_AW_ASSETS_MAX_SIZE_KB, GH_AW_MAX_DAILY_AI_CREDITS, GH_AW_MCP_LOG_DIR (+13 more)

### Community 40 - "Codex Smoke Outputs"
Cohesion: 0.10
Nodes (21): outputs, agentic_engine_timeout, ai_credits_rate_limit_error, aic, ambient_context, checkout_pr_invalidated, checkout_pr_success, has_patch (+13 more)

### Community 41 - "Kit Mapping E2E"
Cohesion: 0.13
Nodes (14): Hit, kitHits(), kitMidi(), MarkerJudgement, MarkerPosition, markerYs(), measureYs(), meta() (+6 more)

### Community 42 - "Rudiment Reference Manifest"
Cohesion: 0.10
Nodes (20): copyright_basis, format, gm_drum_note, grace_implementation, hand_mapping, license_new_material, meter, midi_channel (+12 more)

### Community 43 - "Highway Controller Tests"
Cohesion: 0.14
Nodes (10): setup(), createHighwayController(), update(), DEFAULT_HIGHWAY_LANES, lowerBound(), OTHER_LANE, createPresentationHost(), dispose() (+2 more)

### Community 44 - "Core Acceptance Tests"
Cohesion: 0.17
Nodes (20): acceptance_late_missed_and_extra_scenarios(), acceptance_perfect_and_single_good_scores(), bundled_paradiddle_model_has_expected_grid_and_sticking(), close_hits_are_not_double_matched(), completion_and_gold_mastery_remain_distinct(), configurable_timing_boundaries_and_simultaneous_hits_are_deterministic(), documented_example_scores_86_and_awards_two_stars(), early_late_and_missing_extra_classify() (+12 more)

### Community 45 - "Incremental Scorer Internals"
Cohesion: 0.39
Nodes (15): dense_expected(), obs(), scoring_uses_tempo_map_times_without_changing_notation_beats(), v4_batching_does_not_change_admissible_results(), v4_confirmed_miss_cannot_be_reopened_by_late_delivery(), v4_miss_confirms_only_after_the_inclusive_late_boundary(), v4_pathological_simultaneous_cluster_fails_explicitly(), v4_projects_unmatched_hits_before_confirming_them() (+7 more)

### Community 46 - "Presentation Types"
Cohesion: 0.11
Nodes (15): Assessment, Configuration, Exercise, ExpectedHit, Instrument, Judgement, Lane, Note (+7 more)

### Community 47 - "Articulation Model"
Cohesion: 0.12
Nodes (18): Articulation, Center, Closed, Open, Pedal, Rim, SnareWiresOff, SnareWiresOn (+10 more)

### Community 48 - "MIDI Instrument Classification"
Cohesion: 0.12
Nodes (16): classify_midi(), configurable_midi_bindings_override_gm_without_changing_other_notes(), Instrument, ClosedHat, Crash, Kick, OpenHat, OtherPercussion (+8 more)

### Community 49 - "Codex Smoke Workflow Outputs"
Cohesion: 0.11
Nodes (19): outputs, aw_context, comment_id, comment_repo, daily_ai_credits_estimated, daily_ai_credits_exceeded, daily_ai_credits_guardrail_error, daily_ai_credits_guardrail_status (+11 more)

### Community 50 - "Issue Lock Workflow"
Cohesion: 0.11
Nodes (17): if, name, needs, runs-on, concurrency, group, queue, env (+9 more)

### Community 51 - "Issue Lock Checkout Steps"
Cohesion: 0.11
Nodes (18): with, destination, fetch-depth, github-token, if-no-files-found, include-hidden-files, job-name, name (+10 more)

### Community 52 - "Codex Smoke Checkout Steps"
Cohesion: 0.11
Nodes (18): with, destination, fetch-depth, github-token, if-no-files-found, include-hidden-files, job-name, name (+10 more)

### Community 53 - "Fixture Preparation Script"
Cohesion: 0.19
Nodes (7): main(), read_wav(), trim(), varispeed_down(), process(), read_wav(), trim()

### Community 54 - "Notation Feedback Progress"
Cohesion: 0.11
Nodes (16): Standalone animation demo comparison, Composited playhead overlay, Deferred post-commit scoring tick, Independent on-device bisection switches, Metronome beat lights, On-device playhead HUD, Pre-armed compositor pulses and needle, Timeline scaleX transform (+8 more)

### Community 55 - "Playwright Config"
Cohesion: 0.12
Nodes (11): webkitInstalled, baselinePath, current, currentPath, enrichedMarkdown, output, rows, scenarios (+3 more)

### Community 56 - "Dev Script Tooling"
Cohesion: 0.12
Nodes (10): bridge, children, fixtures, trunk, execution, files, selected, staged (+2 more)

### Community 57 - "QA Runner Script"
Cohesion: 0.12
Nodes (15): checks, checksArgument, failed, finishedAt, icon(), logDirectory, markdown, profiles (+7 more)

### Community 58 - "Opencode AI Task Inputs"
Cohesion: 0.12
Nodes (16): with, approved_base_branch, automation_pr_author, caller_workflow, comment_id, conflict_base, conflict_head, dependabot_revision_enabled (+8 more)

### Community 59 - "Web Entry & Demo"
Cohesion: 0.17
Nodes (14): Animation Demo Diagnostic Redirect, Rudiment Web App Entry, Bridge Script Loader, Bounded Diagnostic Frame Trace, draw(), layout(), Movement Method Comparison, Playhead Smoothness Test Page (+6 more)

### Community 60 - "Architecture Guidance Docs"
Cohesion: 0.14
Nodes (14): Presentation architecture and rendering boundaries, Renderer lifecycle contract, Tone.js 15.1.22 audio decision, Output-timestamp clock correction, Transport position at audio output time, Accessibility scope and limits, Client-side Rust/WASM architecture, Rudiment drum practice app (+6 more)

### Community 61 - "Adaptive Diagnostics"
Cohesion: 0.40
Nodes (15): AdaptiveAttempt, clean_attempt(), diagnostic_baseline_is_the_initial_original_tempo_assessment(), diagnostic_cadence_resets_and_repeats_without_recursion(), diagnostic_clean_pass_follows_the_existing_progression_policy(), diagnostic_controller(), diagnostic_equal_result_claims_no_improvement(), diagnostic_readiness_moves_training_to_the_original_tempo() (+7 more)

### Community 62 - "MIDI Timestamp Audit Docs"
Cohesion: 0.16
Nodes (14): Late-delivery rejection at scoring watermark, Physical MIDI wrapper timestamp audit, MIDI receipt-time diagnostics, Stamp domain classification, WebMidi.js 3.3.1 wrapper, MIDI stamp window audit line, Beat-dot pulse investigation, Fresh desktop instrumentation record (+6 more)

### Community 63 - "Dependabot Config"
Cohesion: 0.13
Nodes (14): patterns, actions, npm-minor-and-patch, rust-minor-and-patch, update-types, update-types, interval, updates (+6 more)

### Community 64 - "Accessibility Testing"
Cohesion: 0.14
Nodes (6): @axe-core/playwright@^4.14.0, @axe-core/playwright, contrastRatio(), wcagTags, adaptiveToggle(), toggleStyle()

### Community 65 - "Sticking Clearance E2E"
Cohesion: 0.21
Nodes (14): ClearanceGeometry, denseRudiment(), Exercise, expectClearLayout(), fillBar(), grooveAndFill(), grooveBar(), Hit (+6 more)

### Community 66 - "Expected Hit Model"
Cohesion: 0.16
Nodes (14): ExpectedHit, Hand, L, R, Unknown, IncrementalExpected, mark_grace_notes(), matching_window_ms() (+6 more)

### Community 67 - "TypeScript Config"
Cohesion: 0.14
Nodes (13): compilerOptions, allowJs, checkJs, esModuleInterop, lib, module, moduleResolution, noEmit (+5 more)

### Community 68 - "Bridge Selection & Focus"
Cohesion: 0.16
Nodes (14): applyAdaptiveFocusBar(), applySelectedBarRange(), articulationForHit(), durationSpec(), handText(), noteWithDuration(), onScoreScroll(), pitchForHit() (+6 more)

### Community 69 - "Adaptive UI Announcements"
Cohesion: 0.23
Nodes (7): adaptive_bar_practice_entry_announces_displayed_bars(), adaptive_diagnostic_transition_announces_the_progress_check(), adaptive_splash_reports_accuracy_tempo_and_improvement(), AdaptiveSplash, AdaptiveStatus, displayed_bar_list(), splash_bpm()

### Community 70 - "Scoring V4 Example"
Cohesion: 0.18
Nodes (6): main(), percentile(), run(), InputSource, Demo, Midi

### Community 71 - "Adversarial Review Contract"
Cohesion: 0.15
Nodes (13): required, type, required, type, expected_base, expected_head, pr_number, reservation_id (+5 more)

### Community 72 - "AI PR Preview Checkout"
Cohesion: 0.15
Nodes (13): with, app-id, fetch-depth, if-no-files-found, name, owner, path, permission-contents (+5 more)

### Community 73 - "Issue Lock Permissions"
Cohesion: 0.15
Nodes (13): permissions, cache-mode, if, name, needs, permissions, runs-on, timeout-minutes (+5 more)

### Community 74 - "Opencode Task Comment Input"
Cohesion: 0.15
Nodes (13): description, required, type, comment_id, issue_number, pr_number, description, required (+5 more)

### Community 75 - "Package Dependencies"
Cohesion: 0.21
Nodes (12): dependencies, idb@8.0.4, tone@15.1.22, vexflow@5.0.0, webmidi@3.3.1, name, private, version (+4 more)

### Community 76 - "Build Provenance Tests"
Cohesion: 0.17
Nodes (4): distFiles, gitEnv, script, audioDir

### Community 77 - "Remediation Feedback Reset E2E"
Cohesion: 0.15
Nodes (4): denseBarsMidi(), JudgementEvent, PlayPlan, Sample

### Community 78 - "Remediation Focus E2E"
Cohesion: 0.26
Nodes (10): activeFocusBars(), expectFocusBar(), expectRestoredContrast(), focusSvg(), mutedMeasureNumbers(), mutedNotes(), passGuidedBar(), playGuidedBar() (+2 more)

### Community 79 - "Adaptive Phase Model"
Cohesion: 0.17
Nodes (10): AdaptivePhase, Acceleration, Assessment, BarPractice, Completed, Consolidation, Deceleration, Diagnostic (+2 more)

### Community 80 - "App Modes"
Cohesion: 0.17
Nodes (12): MidiBinding, AppMode, Performance, Practice, confirmed_attempt_is_good(), default_midi_bindings(), RepeatTolerance, Relaxed (+4 more)

### Community 81 - "Setup AI Task Action"
Cohesion: 0.17
Nodes (11): description, name, runs, steps, using, name, run, shell (+3 more)

### Community 82 - "Adversarial Review Workflow"
Cohesion: 0.17
Nodes (11): if, uses, types, jobs, chain, name, on, issue_comment (+3 more)

### Community 83 - "Frame Metrics Script"
Cohesion: 0.39
Nodes (9): analyzeFrameSamples(), DEFAULT_REFRESH_BAND, estimateRefreshMs(), finite(), median(), missedFrameClusters(), percentile(), positionResiduals() (+1 more)

### Community 84 - "Adaptive Continuity E2E"
Cohesion: 0.17
Nodes (5): AudioDiagnostics, ClickScheduleEntry, ContinuityAttemptSummary, ContinuityEntry, ContinuityStatus

### Community 85 - "Adaptive Handoff E2E"
Cohesion: 0.20
Nodes (5): BeatSample, denseBarMidi(), denseBarsMidi(), disableCountIn(), setCountIn()

### Community 86 - "Drummers Call Engraving"
Cohesion: 0.17
Nodes (10): 4/4 Meter, C. S. Ashworth (1812) Historical Source, Eight-Bar Form, Rudiment Public-Domain Roots, Quarter Note = 72 BPM, Snare Drum, Sticking Notation (R/L), The Drummers Call — Advanced Study (+2 more)

### Community 87 - "Bridge Judgement Rendering"
Cohesion: 0.26
Nodes (12): applyJudgements(), clearExpectedJudgement(), countFeedbackWrite(), expectedJudgementKey(), instrumentForHit(), noteForJudgement(), paintExpectedJudgement(), removeFeedbackDataset() (+4 more)

### Community 88 - "Achievements & Stars"
Cohesion: 0.29
Nodes (12): achievement_copy(), best_achievement(), best_achievement_is_isolated_per_exercise_and_ineligible_modes(), best_achievement_keeps_the_historical_star_peak_over_weaker_attempts(), best_achievement_preserves_the_white_mastery_distinction(), best_achievement_tracks_a_new_eligible_personal_best(), best_achievement_without_history_shows_the_unearned_state(), BestAchievement (+4 more)

### Community 89 - "Adaptive Actions"
Cohesion: 0.18
Nodes (10): AdaptiveAction, AdvanceBar, BeginAssessment, BeginConsolidation, BeginDiagnostic, BeginReassessment, IncreaseTempo, ReduceTempo (+2 more)

### Community 90 - "Adversarial Review Inputs"
Cohesion: 0.22
Nodes (11): with, with, approved_base, auto_merge, automation_pr_author, comment_id, pr_number, publish_native_statuses (+3 more)

### Community 91 - "CI Remediation Env"
Cohesion: 0.18
Nodes (11): DRY_RUN, EVENT_NAME, GH_TOKEN, INPUT_PR_NUMBER, REPOSITORY, RUN_URL, TRIGGER_CONCLUSION, TRIGGER_HEAD_BRANCH (+3 more)

### Community 92 - "AI PR Preview Steps"
Cohesion: 0.33
Nodes (11): steps, steps, steps, steps, steps, id, if, name (+3 more)

### Community 93 - "Extended Performance Inputs"
Cohesion: 0.18
Nodes (11): default, description, required, type, extended, on, pull_request, schedule (+3 more)

### Community 94 - "Build Provenance Script"
Cohesion: 0.25
Nodes (9): builtOutputs(), visit(), ensureBuild(), gitEnv, isNonBuildInput(), marker, NON_BUILD_INPUTS, sourceFingerprint() (+1 more)

### Community 95 - "Notation Spacing E2E"
Cohesion: 0.18
Nodes (5): GlyphBox, Hit, Probe, RowGeometry, Rudiment

### Community 96 - "MIDI Auto-Connect"
Cohesion: 0.29
Nodes (11): autoConnectMidi(), bindMidiInputs(), bindMidiLifecycle(), choosePreferredInput(), connectedMidiInputs(), connectMidi(), portInfo(), rememberedMidiIdentity() (+3 more)

### Community 97 - "Setup Rudiment Action"
Cohesion: 0.20
Nodes (9): description, name, description, value, outputs, npm-cache-hit, rust-cache-hit, description (+1 more)

### Community 98 - "CI Remediation Triggers"
Cohesion: 0.20
Nodes (10): pr_number, on, workflow_dispatch, workflow_run, description, required, type, inputs (+2 more)

### Community 99 - "AI PR Preview Cleanup"
Cohesion: 0.24
Nodes (10): concurrency, if, name, runs-on, timeout-minutes, concurrency, cancel-in-progress, group (+2 more)

### Community 100 - "AI PR Preview Reporting"
Cohesion: 0.20
Nodes (10): permissions, report, pull-requests, permissions, if, name, needs, permissions (+2 more)

### Community 101 - "Codex Smoke Concurrency"
Cohesion: 0.20
Nodes (9): concurrency, group, queue, env, GH_AW_OTEL_METRICS, jobs, name, permissions (+1 more)

### Community 102 - "Opencode AI Task Workflow"
Cohesion: 0.20
Nodes (9): jobs, name, permissions, actions, checks, contents, issues, pull-requests (+1 more)

### Community 103 - "Dev Dependencies"
Cohesion: 0.20
Nodes (10): devDependencies, eslint@10.16.0, @playwright/test@1.65.0, prettier@^3.10.1, @types/node@^26.6.6, typescript@^7.0.2, eslint, prettier (+2 more)

### Community 104 - "Remediation Router Tests"
Cohesion: 0.40
Nodes (8): check(), expect_no_dispatch(), ko(), make_stub(), ok(), run_router(), test-ai-ci-remediation-router.sh script, test-ai-task-environment.sh script

### Community 105 - "Learning Paths E2E"
Cohesion: 0.24
Nodes (6): COMPLETED_FOUNDATIONS_STEPS, expectStarRating(), openFoundationsRoadmap(), openLearningPaths(), starFills(), wcagTags

### Community 106 - "Score Feedback Bridge"
Cohesion: 0.20
Nodes (10): applyPendingScoreFeedback(), cameraAtBeat(), cancelQueuedScoreFeedback(), clearScoreFeedback(), clearScoreFeedbackPreserveViewport(), flushScoreFeedback(), positionAtBeat(), queueScoreFeedback() (+2 more)

### Community 107 - "Judgement Model"
Cohesion: 0.22
Nodes (9): Judgement, Early, Extra, Good, Late, Missed, OnTime, Perfect (+1 more)

### Community 108 - "MIDI Error Types"
Cohesion: 0.22
Nodes (9): MidiError, FileTooLarge, InvalidMeter, InvalidPpq, InvalidTempo, NoNotes, Parse, Smpte (+1 more)

### Community 109 - "Learning Paths Docs"
Cohesion: 0.22
Nodes (8): Foundations path, LearningPathDefinition, Learning Paths, next_recommended_step, PAS 40 path, PathStep, Learning path selector contract, Stage 3 result-dialog integration

### Community 110 - "Setup Rudiment Inputs"
Cohesion: 0.22
Nodes (9): default, description, required, inputs, cargo-audit, trunk, default, description (+1 more)

### Community 111 - "Setup Rudiment Runtime"
Cohesion: 0.22
Nodes (9): runs, steps, using, id, if, name, run, shell (+1 more)

### Community 112 - "Setup Rudiment Cache Steps"
Cohesion: 0.22
Nodes (9): with, cache-bin, cache-targets, key, node-version, path, restore-keys, save-if (+1 more)

### Community 113 - "Adversarial Review Advisory"
Cohesion: 0.25
Nodes (9): if, secrets, uses, secrets, advisory, APP_ID, APP_PRIVATE_KEY, OPENAI_API_KEY (+1 more)

### Community 114 - "AI PR Preview Env"
Cohesion: 0.22
Nodes (8): env, PREVIEW_BASE_URL, PREVIEWS_REPOSITORY, jobs, name, on, pull_request, types

### Community 115 - "AI PR Preview Build"
Cohesion: 0.22
Nodes (9): if, name, permissions, runs-on, timeout-minutes, build, permissions, contents (+1 more)

### Community 116 - "AI PR Preview Credentials"
Cohesion: 0.22
Nodes (9): APP_ID, APP_PRIVATE_KEY, GH_TOKEN, HEAD_SHA, PR_NUMBER, PREVIEW_PATH, REPOSITORY, RUN_URL (+1 more)

### Community 117 - "Issue Lock Steps"
Cohesion: 0.36
Nodes (9): steps, steps, continue-on-error, id, if, name, run, timeout-minutes (+1 more)

### Community 118 - "Codex Smoke Steps"
Cohesion: 0.36
Nodes (9): steps, steps, continue-on-error, id, if, name, run, timeout-minutes (+1 more)

### Community 119 - "Codex Smoke Agent Job"
Cohesion: 0.22
Nodes (9): cache-mode, if, name, needs, permissions, runs-on, timeout-minutes, agent (+1 more)

### Community 120 - "Bar Practice Entry E2E"
Cohesion: 0.28
Nodes (4): exerciseMidi(), importExercise(), installBeatRecorder(), Sample

### Community 121 - "Path Announcement E2E"
Cohesion: 0.28
Nodes (5): loadRecommendedStep(), openLearningPaths(), reachThreeStarResult(), sessionCount(), wcagTags

### Community 122 - "Unmatched Markers"
Cohesion: 0.25
Nodes (9): applyUnmatchedMarkers(), createUnmatchedMarker(), instrumentMarkerLabel(), instrumentStaffY(), layoutUnmatchedMarker(), nearestNoteInRow(), noteHeadY(), sameUnmatchedMarker() (+1 more)

### Community 123 - "Audio Attribution"
Cohesion: 0.33
Nodes (9): Acoustic Kit Samples (Hats, Toms, Crash, Ride), Acoustic Snare Velocity Layers, CC0 1.0 Universal Licence, Derived Mid Tom (tom2), Keyboardia Acoustic Snare Instrument, Original Synthesised Kick Thud, Versilian Community Sample Library (VCSL), VCSL Sampled Metronome (+1 more)

### Community 124 - "Favourites & Filters"
Cohesion: 0.22
Nodes (5): Favourites, LibraryFilters, persist_favourites(), save_favourites(), SavedMidiImport

### Community 125 - "Adaptive Cycle Docs"
Cohesion: 0.29
Nodes (8): Acceleration phase, Adaptive piece-based practice cycle, Consolidation phase, Deceleration phase, Last manageable tempo, Factual plateau indication, Progression (mastery) tempo, Transition announcement splash

### Community 126 - "Setup Rudiment Env"
Cohesion: 0.25
Nodes (8): NPM_CACHE_HIT, NPM_DURATION, RUST_CACHE_HIT, STARTED, TRUNK_CACHE_HIT, TRUNK_SHA256, TRUNK_VERSION, env

### Community 127 - "Adversarial Review Permissions"
Cohesion: 0.39
Nodes (8): permissions, permissions, actions, checks, contents, issues, pull-requests, statuses

### Community 128 - "CI Remediation Environment"
Cohesion: 0.25
Nodes (8): env, AI_TASK_WORKFLOW, APPROVED_BASE_BRANCH, AUTOMATION_PR_AUTHOR, QUIESCE_POLL_SECONDS, QUIESCE_TIMEOUT_SECONDS, REMEDIATION_MAX_ATTEMPTS, REMEDIATION_RUN_ID

### Community 129 - "CI Remediation Evaluate Job"
Cohesion: 0.25
Nodes (8): if, name, runs-on, steps, timeout-minutes, evaluate, name, run

### Community 130 - "Codex Smoke Activation"
Cohesion: 0.25
Nodes (8): if, name, needs, permissions, runs-on, activation, actions, id-token

### Community 131 - "Codex Smoke Context Input"
Cohesion: 0.25
Nodes (8): default, description, required, type, aw_context, on, workflow_dispatch, inputs

### Community 132 - "Opencode AI Task Job"
Cohesion: 0.25
Nodes (8): if, secrets, uses, ai-task, APP_ID, APP_PRIVATE_KEY, OPENAI_API_KEY, OPENCODE_GO_API_KEY

### Community 133 - "Fixture Generation Script"
Cohesion: 0.50
Nodes (7): manifest, midi(), performanceFixtures, performanceMidi(), quarterReference(), text(), vlq()

### Community 134 - "Performance Compare Script"
Cohesion: 0.25
Nodes (5): baseline, [baselinePath,currentPath], budgets, current, failures

### Community 136 - "Wrong Instrument E2E"
Cohesion: 0.29
Nodes (5): AudioDiagnostics, ClickScheduleEntry, oneBarMidiAt60Bpm(), statusSeen(), waitForStatus()

### Community 137 - "Responsive Landscape E2E"
Cohesion: 0.25
Nodes (6): Box, DESKTOP, Layout, PHONE_LANDSCAPE, PHONE_PORTRAIT, TABLET

### Community 138 - "Roll Engraving"
Cohesion: 0.29
Nodes (8): Alternating Double Strokes, C. S. Ashworth (1812), Long-Roll Mechanism, Modern Reference Fixture, Roll, Roll Reference Engraving, Snare Drum, Sticking

### Community 139 - "9 Stroke Roll Engraving"
Cohesion: 0.29
Nodes (6): 4/4 at Quarter = 72 BPM, 9 Stroke Roll Reference Engraving, C. S. Ashworth (1812) Historical Source, Modern Reference Fixture, Snare Drum, R/L Sticking Pattern

### Community 140 - "GH-AW Workflow Concepts"
Cohesion: 0.29
Nodes (7): Create-pull-request App credential boundary, Issue #258 native pilot, Native publication and conclusion pilot, Codex harness / OpenCode Go inference probe, Independent provider and model verification, Central AI revision integration, Automatic CI-failure remediation

### Community 141 - "Performance Award"
Cohesion: 0.29
Nodes (7): PerformanceAward, Completed, Mastered, None, OneStar, TwoStars, PerformanceRating

### Community 142 - "Test Baseline Docs"
Cohesion: 0.33
Nodes (7): AI task browser baseline, Development and CI test split, Diagnostic repro spec exclusion, Checks that must remain manual, Orphaned browser regression specs, PR check and test audit, Required status checks

### Community 143 - "Dynamics Design Docs"
Cohesion: 0.29
Nodes (5): Authored velocity convention, CalibrationBuilder, Dynamics assessment engine, DynamicsSessionResult, DynamicsThresholds

### Community 145 - "Metronome Header E2E"
Cohesion: 0.33
Nodes (4): Box, srgbLuminance(), wcagContrast(), luminance()

### Community 148 - "Single Paradiddle Engraving"
Cohesion: 0.33
Nodes (7): Accent on First Note of Each Four-Note Unit, C. S. Ashworth (1812) Historical Source, RLRR / LRLL Sticking Pattern, Single Paradiddle, Single Paradiddle Reference Engraving (PNG), Single Paradiddle Reference Engraving (SVG), Snare Drum

### Community 149 - "Highway Bridge Events"
Cohesion: 0.29
Nodes (7): highwayError(), highwayExerciseChanged(), mountHighway(), resetDiagnostics(), savedHighwayMode(), setDiagnostic(), setHighwayMode()

### Community 150 - "SVG Highway Renderer"
Cohesion: 0.52
Nodes (6): createHighwaySvg(), draw(), drawLanes(), laneCentre(), layout(), element()

### Community 151 - "Calibration Stages"
Cohesion: 0.29
Nodes (7): CalibrationStage, CountIn, Idle, Measuring, Practice, Preparing, Result

### Community 152 - "AI PR Preview Docs"
Cohesion: 0.33
Nodes (6): AI PR preview deployment, AI revision request, Browser-origin isolation, Automatic CI-failure remediation, Preview isolation model, Publishing isolation

### Community 153 - "ESLint Config"
Cohesion: 0.33
Nodes (5): sharedRules, @eslint/js@10.0.1, globals@^17.14.0, @eslint/js, globals

### Community 154 - "CI Remediation Concurrency"
Cohesion: 0.33
Nodes (5): concurrency, cancel-in-progress, group, jobs, name

### Community 155 - "AI PR Preview Publish"
Cohesion: 0.33
Nodes (6): publish, if, name, needs, runs-on, timeout-minutes

### Community 156 - "AI PR Preview Failure Report"
Cohesion: 0.33
Nodes (6): report-failure, if, name, needs, runs-on, timeout-minutes

### Community 157 - "Remediation Event Input"
Cohesion: 0.33
Nodes (6): remediation_event, default, description, options, required, type

### Community 158 - "Task Mode Input"
Cohesion: 0.33
Nodes (6): task_mode, default, description, options, required, type

### Community 159 - "Opencode Workflow Triggers"
Cohesion: 0.33
Nodes (6): types, types, on, issue_comment, issues, workflow_dispatch

### Community 160 - "Project Documentation Notes"
Cohesion: 0.40
Nodes (6): Hardware-in-the-loop validation, Browser and hardware support, MIDI Learn and latency calibration, Demo checklist (no hardware), Physical Chrome + USB drum-kit checklist, midly 0.5.3 (MIT/Apache-2.0)

### Community 161 - "Style Guide Components"
Cohesion: 0.33
Nodes (5): Component architecture, Design tokens, Approved metronome popover layout, Shared anchored popover primitive, Theme-aware raised settings-overlay surface

### Community 163 - "Mother Roll Engraving"
Cohesion: 0.33
Nodes (5): C. S. Ashworth (1812) Historical Source, Mother or 5 S. Roll Notation, Mother or 5 S. Roll Reference Engraving, Snare Drum, Sticking Pattern R R L L R

### Community 164 - "7 Stroke Roll Engraving"
Cohesion: 0.40
Nodes (5): 7 Stroke Roll, C. S. Ashworth (1812), R/L Sticking Pattern, Seven Stroke Roll, Snare Drum

### Community 165 - "Double Paradiddle Engraving"
Cohesion: 0.33
Nodes (6): C. S. Ashworth (1812), Double Paradiddle, Eighth-Note Triplets, Public-Domain Roots, RLRLRR / LRLRLL Sticking, Snare Drum

### Community 166 - "Reference Fixture Docs"
Cohesion: 0.47
Nodes (6): Ashworth 1812 Drum Beating Source, Rudiment Reference Notation/MIDI Fixtures, Eleven Historical Rudiment Practice Examples, MIDI Lyric Hand-Letter Convention (FF 05), Ground-Truth Manifest Timing/Notation Model, Fixture MIDI Encoding (SMF 1, Channel 10, GM Snare 38, 4/4, 72 BPM, PPQ 960)

### Community 167 - "MIDI Stamp Domains"
Cohesion: 0.33
Nodes (6): StampDomain, Foreign, InDomain, Missing, NonFinite, Unknown

### Community 168 - "Exercise Catalogue Docs"
Cohesion: 0.40
Nodes (5): Built-in exercise catalogue, Versioned catalogue manifest, Favourites persistence, Library filter panel, PAS learning order

### Community 169 - "Timing Precision Docs"
Cohesion: 0.40
Nodes (5): Adaptive timing precision, Timing capability estimate, Inter-onset context bound, Practice-only Good tolerance, PrecisionState

### Community 170 - "CI Remediation Dry Run"
Cohesion: 0.40
Nodes (5): default, description, required, type, dry_run

### Community 171 - "CI Remediation Permissions"
Cohesion: 0.40
Nodes (5): permissions, actions, checks, contents, pull-requests

### Community 172 - "Conflict Base Input"
Cohesion: 0.40
Nodes (5): default, description, required, type, conflict_base

### Community 173 - "Conflict Head Input"
Cohesion: 0.40
Nodes (5): default, description, required, type, conflict_head

### Community 174 - "Dry Run Input"
Cohesion: 0.40
Nodes (5): default, description, required, type, dry_run

### Community 175 - "Remediation Max Attempts"
Cohesion: 0.40
Nodes (5): remediation_max_attempts, default, description, required, type

### Community 176 - "Remediation Run ID"
Cohesion: 0.40
Nodes (5): remediation_run_id, default, description, required, type

### Community 178 - "Visibility Recovery E2E"
Cohesion: 0.50
Nodes (3): Diagnostics, diagnostics(), startRun()

### Community 179 - "Single Drag Engraving"
Cohesion: 0.40
Nodes (5): C. S. Ashworth (1812), Grace Strokes, Single Drag, Single Drag Reference Engraving, Snare Drum

### Community 180 - "Single Ratamacue Engraving"
Cohesion: 0.70
Nodes (4): C. S. Ashworth (1812), Single Rotamacue Engraving (PNG), Single Rotamacue Reference Notation (SVG), Snare Drum

### Community 181 - "Context Popup"
Cohesion: 0.40
Nodes (5): ContextPopup, Bars, Loops, Metronome, focus_popup_trigger()

### Community 182 - "Performance Policy Docs"
Cohesion: 0.50
Nodes (3): Performance tiers (fast, full, endurance), Fifteen-minute endurance run, Performance authority and baselines

### Community 183 - "QA Workflow Docs"
Cohesion: 0.67
Nodes (4): Quality-assurance workflow, Production build fingerprint reuse, Shared QA commands, Automated checks

### Community 184 - "Save Cache Input"
Cohesion: 0.50
Nodes (4): save-cache, default, description, required

### Community 185 - "Bridge Build Script"
Cohesion: 0.50
Nodes (3): esbuild@0.28.2, esbuild, options

### Community 186 - "Prettier Config"
Cohesion: 0.50
Nodes (3): printWidth, singleQuote, trailingComma

### Community 188 - "Flam Paradiddle Engraving"
Cohesion: 0.50
Nodes (3): C. S. Ashworth (1812), Flam Paradiddle, Flam Paradiddle SVG

### Community 189 - "Rudiments Manifest"
Cohesion: 0.50
Nodes (3): exercises, schema_version, status

### Community 190 - "Git Workflow Docs"
Cohesion: 0.67
Nodes (3): Local Git worktree, merge and push workflow, GitHub Actions QA workflows, Git hooks

### Community 192 - "Preview Merge Docs"
Cohesion: 0.67
Nodes (3): Branch protection required checks, AI draft PR lifecycle, Guarded automatic squash merge

### Community 193 - "Exercise Library Screenshot"
Cohesion: 0.67
Nodes (3): Exercise Browsing, Exercise Library, Rudiment Categories

### Community 194 - "Trunk Cache Output"
Cohesion: 0.67
Nodes (3): trunk-cache-hit, description, value

## Ambiguous Edges - Review These
- `Metronome beat lights` → `Pendulum easing attribution`  [AMBIGUOUS]
  NOTATION-FEEDBACK-PROGRESS.md · relation: rationale_for
- `9 Stroke Roll` → `9 Stroke Roll Reference Engraving`  [AMBIGUOUS]
  tests/fixtures/rudiment-reference/04_9_stroke_roll.png · relation: semantically_similar_to

## Knowledge Gaps
- **253 isolated node(s):** `rudiment-core`, `InvalidInput`, `LateDelivery`, `Overload`, `Finished` (+248 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1672 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **34 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `ObservedHit` connect `Scoring Study Example` to `Adaptive Core Types`, `Expected Hit Model`, `Learning Paths Progress`, `Core MIDI Library`, `Scoring V4 Example`, `Adaptive Practice UI`, `Frontier Engine Example`, `Core Acceptance Tests`, `Incremental Scorer Internals`, `Adaptive Settings`, `Frontier Tests`, `Articulation Model`, `Frontier Allocator`, `MIDI Instrument Classification`, `Incremental Scorer`?**
  _High betweenness centrality (0.015) - this node is a cross-community bridge._
- **Are the 7 inferred relationships involving `App()` (e.g. with `classify_midi()` and `elapsed_ms_at_beat()`) actually correct?**
  _`App()` has 7 INFERRED edges - model-reasoned connections that need verification._
- **What connects `rudiment-core`, `InvalidInput`, `LateDelivery` to the rest of the system?**
  _253 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Adaptive Core Types` be split into smaller, more focused modules?**
  _Cohesion score 0.016945348445741217 - nodes in this community are weakly interconnected._
- **Why does `App()` connect `JS/WASM Bindings` to `Adaptive Core Types`, `Learning Paths Progress`, `Core MIDI Library`, `Timing Thresholds`, `Adaptive Practice UI`, `Frontier Tests`, `Incremental Scorer`, `Calibration Session UI`, `Leptos DOM Helpers`, `Adaptive Projection Tests`, `Diagnostics Sampling`, `Core Acceptance Tests`, `Articulation Model`, `MIDI Instrument Classification`, `Context Popup`, `Adaptive UI Announcements`, `App Modes`, `Achievements & Stars`, `Favourites & Filters`?**
  _High betweenness centrality (0.012) - this node is a cross-community bridge._

### Low-confidence Hints
_AMBIGUOUS edges — the extractor was unsure. Verify before acting on these._

- **What is the exact relationship between `Metronome beat lights` and `Pendulum easing attribution`?**
  _Edge tagged AMBIGUOUS (relation: rationale_for) - confidence is low._
- **What is the exact relationship between `9 Stroke Roll` and `9 Stroke Roll Reference Engraving`?**
  _Edge tagged AMBIGUOUS (relation: semantically_similar_to) - confidence is low._