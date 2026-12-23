/*
 * project/perf_steps.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Per-step wall-time gauges for a project render (bd-static-first-page-rgtdljr8).
 */

//! Wall time of each named step of a project render, for
//! `QUARTO_PERF_STATS=1`.
//!
//! `perf.pass1` / `perf.pass2` (in [`super::orchestrator`]) cover the two
//! parallel passes. On a large website they are a minority of the wall
//! time: the rest is the serial head (discovery) and tail (`post_render`
//! hooks, resource copy, search index). This module names those steps so
//! the split is visible without a profiler:
//!
//! ```text
//! perf.step name=discovery calls=1 wall_ms=41
//! perf.step name=pass1 calls=1 wall_ms=72
//! perf.step name=search.bundle calls=1 wall_ms=5310
//! ```
//!
//! Steps are cumulative since process start (a preview session re-renders
//! many times) and print in first-recorded order, which is pipeline order.
//! Observability only: nothing reads these to make a decision.
//!
//! The clock is [`SystemRuntime::monotonic_now_nanos`], never
//! `std::time::Instant`, which panics on `wasm32-unknown-unknown`.

use std::sync::Mutex;

use quarto_system_runtime::SystemRuntime;

/// One step's cumulative figures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepStat {
    pub name: &'static str,
    /// How many times the step ran.
    pub calls: u64,
    /// Total wall time across those runs, in nanoseconds.
    pub wall_nanos: u64,
}

static STEPS: Mutex<Vec<StepStat>> = Mutex::new(Vec::new());

/// Add one run of `name` taking `wall_nanos`.
pub fn record_step(name: &'static str, wall_nanos: u64) {
    let mut steps = STEPS.lock().unwrap_or_else(|e| e.into_inner());
    match steps.iter_mut().find(|s| s.name == name) {
        Some(step) => {
            step.calls += 1;
            step.wall_nanos += wall_nanos;
        }
        None => steps.push(StepStat {
            name,
            calls: 1,
            wall_nanos,
        }),
    }
}

/// A running step. [`StepClock::stop`] records it; dropping it without
/// stopping records nothing, so an early `?` return leaves no entry for
/// a step that did not finish.
#[must_use = "call `.stop(runtime)` to record the step"]
pub struct StepClock {
    name: &'static str,
    start_nanos: u64,
}

impl StepClock {
    pub fn start(name: &'static str, runtime: &dyn SystemRuntime) -> Self {
        Self {
            name,
            start_nanos: runtime.monotonic_now_nanos(),
        }
    }

    pub fn stop(self, runtime: &dyn SystemRuntime) {
        record_step(
            self.name,
            runtime
                .monotonic_now_nanos()
                .saturating_sub(self.start_nanos),
        );
    }
}

/// Time `f` as one run of `name`. Recorded whether or not `f`'s value is
/// an error: a step that fails still spent the time.
pub fn time_step<T>(name: &'static str, runtime: &dyn SystemRuntime, f: impl FnOnce() -> T) -> T {
    let clock = StepClock::start(name, runtime);
    let value = f();
    clock.stop(runtime);
    value
}

/// Every step recorded so far, in first-recorded order.
pub fn step_stats() -> Vec<StepStat> {
    STEPS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The `perf.step` lines for `stats`, one per step.
pub fn format_step_stats(stats: &[StepStat]) -> Vec<String> {
    stats
        .iter()
        .map(|s| {
            format!(
                "perf.step name={} calls={} wall_ms={}",
                s.name,
                s.calls,
                s.wall_nanos / 1_000_000
            )
        })
        .collect()
}

/// Print the `perf.step` lines to stderr when `QUARTO_PERF_STATS=1`.
/// Counterpart of [`super::orchestrator::print_pass1_stats_if_enabled`].
pub fn print_step_stats_if_enabled() {
    if !std::env::var_os("QUARTO_PERF_STATS").is_some_and(|v| v == "1") {
        return;
    }
    for line in format_step_stats(&step_stats()) {
        eprintln!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The registry is process-global. nextest runs each test in its own
    // process; under plain `cargo test` these share it, so each test uses
    // step names no other test (and no pipeline code) records.

    #[test]
    fn steps_accumulate_and_keep_first_recorded_order() {
        record_step("test.order.b", 2_000_000);
        record_step("test.order.a", 1_000_000);
        record_step("test.order.b", 3_000_000);
        let ours: Vec<StepStat> = step_stats()
            .into_iter()
            .filter(|s| s.name.starts_with("test.order."))
            .collect();
        assert_eq!(
            ours,
            vec![
                StepStat {
                    name: "test.order.b",
                    calls: 2,
                    wall_nanos: 5_000_000
                },
                StepStat {
                    name: "test.order.a",
                    calls: 1,
                    wall_nanos: 1_000_000
                },
            ]
        );
    }

    #[test]
    fn format_prints_one_line_per_step_in_milliseconds() {
        let lines = format_step_stats(&[
            StepStat {
                name: "pass1",
                calls: 1,
                wall_nanos: 72_400_000,
            },
            StepStat {
                name: "search.bundle",
                calls: 3,
                wall_nanos: 5_310_999_999,
            },
        ]);
        assert_eq!(
            lines,
            vec![
                "perf.step name=pass1 calls=1 wall_ms=72",
                "perf.step name=search.bundle calls=3 wall_ms=5310",
            ]
        );
    }

    #[test]
    fn time_step_records_a_failing_step_too() {
        let runtime = quarto_system_runtime::NativeRuntime::new();
        let result: Result<(), &str> = time_step("test.failing", &runtime, || Err("nope"));
        assert!(result.is_err());
        assert!(
            step_stats()
                .iter()
                .any(|s| s.name == "test.failing" && s.calls == 1)
        );
    }

    #[test]
    fn a_dropped_clock_records_nothing() {
        let runtime = quarto_system_runtime::NativeRuntime::new();
        let clock = StepClock::start("test.dropped", &runtime);
        drop(clock);
        assert!(!step_stats().iter().any(|s| s.name == "test.dropped"));
    }
}
