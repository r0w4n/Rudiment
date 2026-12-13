//! Opt-in native diagnostic for the retained-state cost of the production
//! incremental scorer (issue #348 F1).
//!
//! The scorer's per-hit work used to be linear in the total expected and
//! observed counts. This example keeps the observed workload fixed while the
//! expected set grows to the continuous-loop chunk size (240 loops of the
//! medium fixture), which is the condition the browser soak cannot isolate.
//! It is a diagnostic, not an acceptance gate: the browser performance suite
//! remains the production budget.
//!
//! Reproduce with:
//!
//! ```sh
//! cargo run -p rudiment-core --locked --release --example scoring_retained
//! ```

use rudiment_core::{
    ExpectedHit, IncrementalScorer, InputSource, Instrument, ObservedHit, ScoringConfig, paradiddle,
};
use std::time::Instant;

fn percentile(samples: &[f64], fraction: f64) -> f64 {
    samples[((samples.len() - 1) as f64 * fraction).ceil() as usize]
}

fn run(expected_count: usize, observed_count: usize, spacing_ms: f64, label: &str) {
    let template = paradiddle().hits[0].clone();
    let expected = (0..expected_count)
        .map(|index| ExpectedHit {
            id: format!("scale-{index}"),
            tick: index as u64,
            beat: index as f64 * spacing_ms / 1_000.0,
            notation_beat: index as f64 * spacing_ms / 1_000.0,
            ..template.clone()
        })
        .collect::<Vec<_>>();
    let mut scorer = IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
    let mut samples = Vec::with_capacity(observed_count);
    for index in 0..observed_count {
        let timestamp_ms = index as f64 * spacing_ms;
        let hit = ObservedHit {
            timestamp_ms,
            instrument: Instrument::Snare,
            articulation: Default::default(),
            velocity: 100,
            source: InputSource::Demo,
            raw_note: Some(38),
            raw_channel: Some(9),
        };
        scorer.advance_event_time(timestamp_ms).unwrap();
        let start = Instant::now();
        scorer.observe(hit, timestamp_ms).unwrap();
        scorer.take_feedback_update().unwrap();
        samples.push(start.elapsed().as_secs_f64() * 1_000.0);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label}: expected={expected_count} observed={observed_count} p50={:.4}ms p95={:.4}ms p99={:.4}ms max={:.4}ms",
        percentile(&samples, 0.5),
        percentile(&samples, 0.95),
        percentile(&samples, 0.99),
        *samples.last().unwrap(),
    );
}

fn main() {
    // Optional: expected-count observed-count spacing-ms.
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments.len() >= 3 {
        run(
            arguments[0].parse().expect("expected count"),
            arguments[1].parse().expect("observed count"),
            arguments[2].parse().expect("spacing milliseconds"),
            "custom",
        );
        return;
    }
    run(480, 2_000, 125.0, "control");
    run(3_840, 2_000, 125.0, "ten-loop");
    run(115_200, 2_000, 125.0, "chunk-early");
    run(115_200, 20_000, 125.0, "chunk-retained");
}
