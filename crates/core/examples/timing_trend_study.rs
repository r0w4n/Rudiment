//! Constant-work study for the live timing-trend estimator (issue 532).
//!
//! This is a diagnostic, not a test and not part of the application. It times
//! the per-hit update at increasing history lengths: the estimator keeps only
//! fixed scalar state, so the per-update cost must stay flat instead of growing
//! with the attempt. The browser performance harness remains the authority for
//! end-to-end input-to-paint latency; this study only isolates the update.
//!
//! Run with: `cargo run -p rudiment-core --release --example timing_trend_study`

use rudiment_core::timing_trend::TimingTrendEstimator;
use std::hint::black_box;
use std::time::Instant;

fn measure(total: usize) -> f64 {
    let mut estimator = TimingTrendEstimator::new();
    // Warm up so the first-touch cost is not attributed to the measurement.
    for index in 0..1_000 {
        estimator.observe((index % 41) as f64 - 20.0, index as f64 / 4.0);
    }
    let start = Instant::now();
    for index in 0..total {
        estimator.observe(((index % 41) as f64) - 20.0, (index % 10_000) as f64 / 4.0);
        black_box(&estimator);
        black_box(());
    }
    black_box(estimator.snapshot());
    start.elapsed().as_secs_f64() * 1e9 / total as f64
}

fn main() {
    println!("samples   ns/update");
    for total in [1_000usize, 10_000, 100_000, 1_000_000] {
        println!("{total:>7}   {:>9.2}", measure(total));
    }
}
