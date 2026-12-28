// SPDX-License-Identifier: AGPL-3.0-or-later

use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const WARMUP: usize = 60;
const CAPACITY: usize = 7200;
const WINDOW: usize = 45;

struct Sample {
    interval: Duration,
    ends_full_window: bool,
}

#[derive(Default)]
struct Series(VecDeque<Sample>);

impl Series {
    fn push(&mut self, interval: Duration, streak: usize) {
        if self.0.len() == CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(Sample {
            interval,
            ends_full_window: streak >= WINDOW,
        });
    }

    fn slowest_window(&self) -> Option<f64> {
        let mut rolling = Duration::ZERO;
        let mut longest = Duration::ZERO;
        for (i, sample) in self.0.iter().enumerate() {
            rolling += sample.interval;
            if i >= WINDOW {
                rolling -= self.0[i - WINDOW].interval;
            }
            // A window needs 45 retained samples from a single uninterrupted run.
            if i + 1 >= WINDOW && sample.ends_full_window {
                longest = longest.max(rolling);
            }
        }
        (!longest.is_zero()).then(|| WINDOW as f64 / longest.as_secs_f64())
    }

    fn report(&self) -> Value {
        let n = self.0.len();
        let mut sorted: Vec<_> = self.0.iter().map(|sample| sample.interval).collect();
        let elapsed: Duration = sorted.iter().sum();
        sorted.sort_unstable();
        let p95 = (n > 0).then(|| sorted[(n * 95).div_ceil(100) - 1].as_secs_f64() * 1000.0);
        json!({
            "intervals": n,
            "fps": (!elapsed.is_zero()).then(|| n as f64 / elapsed.as_secs_f64()),
            "p95_ms": p95,
            "slowest_45_fps": self.slowest_window(),
        })
    }
}

/// CPU-side timestamps of successful present calls, independent of scanout.
pub struct Metrics {
    start: Instant,
    first_frame: Option<Duration>,
    first_input: Option<Duration>,
    display_millihertz: Option<u32>,
    warmed: usize,
    previous: Option<(Duration, bool)>,
    streak: usize,
    play: Series,
    surge: Series,
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            first_frame: None,
            first_input: None,
            display_millihertz: None,
            warmed: 0,
            previous: None,
            streak: 0,
            play: Series::default(),
            surge: Series::default(),
        }
    }

    pub fn input(&mut self) {
        self.first_input.get_or_insert_with(|| self.start.elapsed());
    }

    pub fn frame(&mut self, playing: bool, surge: bool, display_millihertz: Option<u32>) {
        self.present_at(self.start.elapsed(), playing, surge, display_millihertz);
    }

    /// Also call on suspension when there is no non-playing frame to mark the gap.
    pub fn interrupt(&mut self) {
        self.previous = None;
    }

    fn present_at(
        &mut self,
        now: Duration,
        playing: bool,
        surge: bool,
        display_millihertz: Option<u32>,
    ) {
        self.first_frame.get_or_insert(now);
        self.display_millihertz = display_millihertz;
        if !playing {
            self.interrupt();
            return;
        }
        let previous = self.previous.replace((now, surge));
        if self.warmed < WARMUP {
            self.warmed += 1;
            return;
        }
        if let Some((then, mode)) = previous
            && mode == surge
        {
            let series = if surge {
                &mut self.surge
            } else {
                &mut self.play
            };
            self.streak = (self.streak + 1).min(WINDOW);
            series.push(now - then, self.streak);
        } else {
            self.streak = 0;
        }
    }

    pub fn report(&self) -> String {
        json!({
            "source": "cpu_present",
            "first_frame_ms": self.first_frame.map(|t| t.as_millis()),
            "first_input_ms": self.first_input.map(|t| t.as_millis()),
            "display_millihertz": self.display_millihertz,
            "warmup_frames": self.warmed,
            "play": self.play.report(),
            "surge": self.surge.report(),
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn report(metrics: &Metrics) -> Value {
        serde_json::from_str(&metrics.report()).unwrap_or_default()
    }

    #[test]
    fn first_input_and_present_are_independent_one_time_milestones() {
        let mut metrics = Metrics::new();
        let empty = report(&metrics);
        assert_eq!(empty["source"], "cpu_present");
        assert!(empty["first_frame_ms"].is_null());
        assert!(empty["first_input_ms"].is_null());
        metrics.input();
        let input = report(&metrics);
        assert!(input["first_input_ms"].is_number());
        assert!(input["first_frame_ms"].is_null());
        metrics.frame(false, false, Some(59_920));
        let shown = report(&metrics);
        assert!(shown["first_frame_ms"].is_number());
        assert_eq!(shown["display_millihertz"], 59_920);
        metrics.input();
        metrics.frame(true, false, Some(90_000));
        let later = report(&metrics);
        assert_eq!(later["first_frame_ms"], shown["first_frame_ms"]);
        assert_eq!(later["first_input_ms"], input["first_input_ms"]);
        assert_eq!(later["display_millihertz"], 90_000);
    }

    fn warmed() -> Metrics {
        let mut metrics = Metrics::new();
        for ms in 1..=60 {
            metrics.present_at(Duration::from_millis(ms), true, false, None);
        }
        metrics
    }

    #[test]
    fn warmup_and_phase_changes_do_not_skew_the_two_rates() {
        let mut metrics = warmed();
        assert_eq!(report(&metrics)["play"]["intervals"], 0);
        metrics.present_at(Duration::from_millis(80), true, false, None);
        metrics.present_at(Duration::from_millis(880), true, true, None);
        metrics.present_at(Duration::from_millis(920), true, true, None);
        let data = report(&metrics);
        assert_eq!(data["play"]["fps"], 50.0);
        assert_eq!(data["surge"]["fps"], 25.0);
        assert_eq!(data["surge"]["p95_ms"], 40.0);
    }

    #[test]
    fn p95_uses_nearest_rank_and_fps_uses_elapsed_time() {
        let mut metrics = warmed();
        for ms in (70..=250).step_by(10) {
            metrics.present_at(Duration::from_millis(ms), true, false, None);
        }
        metrics.present_at(Duration::from_millis(460), true, false, None);
        let data = report(&metrics);
        assert_eq!(data["play"]["fps"], 50.0);
        assert_eq!(data["play"]["p95_ms"], 10.0);
    }

    #[test]
    fn recent_samples_replace_old_hitches_without_growing_indefinitely() {
        let mut metrics = warmed();
        for ms in (1060..=73_060).step_by(10) {
            metrics.present_at(Duration::from_millis(ms), true, false, None);
        }
        let data = report(&metrics);
        assert_eq!(data["play"]["intervals"], 7200);
        assert_eq!(data["play"]["fps"], 100.0);
    }

    #[test]
    fn slowest_window_slides_by_one_interval() {
        let mut metrics = warmed();
        metrics.present_at(Duration::from_millis(70), true, false, None);
        for ms in (90..=970).step_by(20) {
            metrics.present_at(Duration::from_millis(ms), true, false, None);
        }
        assert_eq!(report(&metrics)["play"]["slowest_45_fps"], 50.0);
    }

    #[test]
    fn no_window_spans_a_pause_a_suspension_or_a_surge() {
        for interruption in ["pause", "suspend", "surge"] {
            let mut metrics = warmed();
            for ms in (70..=360).step_by(10) {
                metrics.present_at(Duration::from_millis(ms), true, false, None);
            }
            match interruption {
                "pause" => metrics.present_at(Duration::from_millis(480), false, false, None),
                "suspend" => metrics.interrupt(),
                _ => metrics.present_at(Duration::from_millis(480), true, true, None),
            }
            for ms in (2060..=2210).step_by(10) {
                metrics.present_at(Duration::from_millis(ms), true, false, None);
            }
            let data = report(&metrics);
            assert_eq!(data["play"]["intervals"], 45, "{interruption}");
            assert_eq!(data["play"]["fps"], 100.0, "{interruption}");
            assert!(data["play"]["slowest_45_fps"].is_null(), "{interruption}");
        }
    }
}
