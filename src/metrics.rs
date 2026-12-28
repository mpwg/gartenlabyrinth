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
    streak: usize,
}

#[derive(Default)]
struct Series(VecDeque<Sample>);

impl Series {
    fn push(&mut self, interval: Duration, streak: usize) {
        if self.0.len() == CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(Sample { interval, streak });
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
            if i + 1 >= WINDOW && sample.streak >= WINDOW {
                longest = longest.max(rolling);
            }
        }
        (!longest.is_zero()).then(|| WINDOW as f64 / longest.as_secs_f64())
    }

    // Count frames in the second immediately before each presentation.
    // A long stall counts even when there were no callbacks during it.
    fn slowest_second(&self) -> Option<usize> {
        let mut worst = None;
        let mut times = VecDeque::new();
        let mut time = Duration::ZERO;
        for sample in &self.0 {
            if sample.streak == 1 {
                times.clear();
                time = Duration::ZERO;
            }
            times.push_back(time);
            time += sample.interval;
            if time >= Duration::from_secs(1) {
                let start = time - Duration::from_secs(1);
                while times.front().is_some_and(|&t| t < start) {
                    times.pop_front();
                }
                worst = Some(times.len().min(worst.unwrap_or(usize::MAX)));
            }
        }
        worst
    }

    fn report(&self) -> Value {
        let n = self.0.len();
        let mut sorted: Vec<_> = self.0.iter().map(|sample| sample.interval).collect();
        let elapsed: Duration = sorted.iter().sum();
        sorted.sort_unstable();
        let percentile =
            |p: usize| (n > 0).then(|| sorted[(n * p).div_ceil(100) - 1].as_secs_f64() * 1000.0);
        json!({
            "intervals": n,
            "fps": (!elapsed.is_zero()).then(|| n as f64 / elapsed.as_secs_f64()),
            "p95_ms": percentile(95),
            "p99_ms": percentile(99),
            "max_ms": percentile(100),
            "over_33_ms": sorted.iter().filter(|&&t| t > Duration::from_millis(33)).count(),
            "min_frames_in_1s": self.slowest_second(),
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
    #[cfg(target_os = "macos")]
    pub visible: Visible,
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
            #[cfg(target_os = "macos")]
            visible: Visible::default(),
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
        #[cfg(target_os = "macos")]
        self.visible.interrupt();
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
        #[cfg(target_os = "macos")]
        let visible = self.visible.report();
        #[cfg(not(target_os = "macos"))]
        let visible = Value::Null;
        json!({
            "source": "cpu_present",
            "visible": visible,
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

#[cfg(target_os = "macos")]
pub use presentation::{DisplayMode, Receipt, Visible};

#[cfg(target_os = "macos")]
mod presentation {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };

    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    pub struct DisplayMode {
        pub max_hz: u32,
        pub variable: bool,
        pub fullscreen: bool,
        pub linked: bool,
        pub focused: bool,
    }

    // The Metal completion block may run on another thread, out of order or
    // after the window is gone. It owns only its individual timestamp slot.
    #[derive(Clone)]
    pub struct Receipt(Arc<AtomicU64>);

    impl Receipt {
        pub fn finish(&self, seconds: f64) {
            self.0.store(seconds.to_bits(), Ordering::Relaxed);
        }
    }

    struct Frame {
        run: u64,
        mode: DisplayMode,
        surge: bool,
        animation_time: f32,
        receipt: Receipt,
    }

    #[derive(Default)]
    pub struct Visible {
        frames: VecDeque<Frame>,
        run: u64,
    }

    impl Visible {
        pub fn interrupt(&mut self) {
            self.run += 1;
        }

        pub fn begin(&mut self, mode: DisplayMode, surge: bool, animation_time: f32) -> Receipt {
            if self.frames.len() == CAPACITY {
                self.frames.pop_front();
            }
            let receipt = Receipt(Arc::new(AtomicU64::new(f64::NAN.to_bits())));
            self.frames.push_back(Frame {
                run: self.run,
                mode,
                surge,
                animation_time,
                receipt: receipt.clone(),
            });
            receipt
        }

        pub fn report(&self) -> Value {
            let mut all = Series::default();
            let mut phases = [Series::default(), Series::default()];
            let mut transitions = Series::default();
            let mut switches = Series::default();
            let mut hitches = Vec::new();
            let mut previous: Option<(&Frame, f64)> = None;
            let (mut streak, mut phase_streak) = (0, 0);
            let (mut dropped, mut pending, mut repeated, mut shown, mut linked) = (0, 0, 0, 0, 0);
            let mut focused = 0;
            for frame in &self.frames {
                let t = f64::from_bits(frame.receipt.0.load(Ordering::Relaxed));
                if !t.is_finite() {
                    pending += 1;
                    continue;
                }
                if t <= 0. {
                    dropped += 1;
                    continue;
                }
                shown += 1;
                linked += usize::from(frame.mode.linked);
                focused += usize::from(frame.mode.focused);
                if let Some((before, stamp)) = previous
                    && before.run == frame.run
                    && t > stamp
                {
                    let delta = Duration::from_secs_f64(t - stamp);
                    streak += 1;
                    all.push(delta, streak);
                    if delta > Duration::from_millis(33) && hitches.len() < 32 {
                        hitches.push(json!({
                            "game_seconds": frame.animation_time,
                            "interval_ms": delta.as_secs_f64() * 1000.,
                            "surge": frame.surge,
                        }));
                    }
                    if before.mode.max_hz != frame.mode.max_hz
                        || before.mode.fullscreen != frame.mode.fullscreen
                        || before.mode.variable != frame.mode.variable
                    {
                        switches.push(delta, 1);
                    }
                    if before.animation_time == frame.animation_time {
                        repeated += 1;
                    }
                    if before.surge == frame.surge {
                        phase_streak += 1;
                        phases[usize::from(frame.surge)].push(delta, phase_streak);
                    } else {
                        phase_streak = 0;
                        transitions.push(delta, 1);
                    }
                } else {
                    streak = 0;
                    phase_streak = 0;
                }
                previous = Some((frame, t));
            }
            let mode = self
                .frames
                .back()
                .map(|frame| frame.mode)
                .unwrap_or_default();
            json!({
                "source": "MTLDrawable.presentedTime",
                "display_max_hz": mode.max_hz, "variable_refresh_supported": mode.variable,
                "fullscreen": mode.fullscreen, "display_link_frames": linked,
                "focused_frames": focused,
                "shown": shown, "dropped": dropped, "pending": pending,
                "repeated_animation_times": repeated,
                "first_32_over_33_ms": hitches,
                "all": all.report(), "play": phases[0].report(), "surge": phases[1].report(),
                "surge_transitions": transitions.report(), "display_changes": switches.report()
            })
        }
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

    #[test]
    fn rolling_second_counts_stalls_and_ignores_pauses() {
        let mut series = Series::default();
        for i in 1..=100 {
            series.push(Duration::from_millis(10), i);
        }
        assert_eq!(series.slowest_second(), Some(100));
        series.push(Duration::from_millis(60), 101);
        assert_eq!(series.slowest_second(), Some(95));
        series.push(Duration::from_millis(900), 1);
        assert_eq!(series.slowest_second(), Some(95));
        series.push(Duration::from_millis(1100), 2);
        assert_eq!(series.slowest_second(), Some(0));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn metal_callbacks_preserve_order_and_count_missed_and_transition_frames() {
        let mut v = Visible::default();
        let mut mode = DisplayMode {
            max_hz: 120,
            variable: true,
            linked: true,
            fullscreen: false,
            focused: true,
        };
        let a = v.begin(mode, false, 1.);
        let b = v.begin(mode, false, 1.);
        v.begin(mode, false, 1.01).finish(0.);
        mode.max_hz = 60;
        v.begin(mode, true, 1.04).finish(10.050);
        b.finish(10.010);
        a.finish(10.);
        v.interrupt();
        v.begin(mode, true, 1.05).finish(500.);
        let pending = v.begin(mode, true, 1.06);
        let data = v.report();
        assert_eq!(data["shown"], 4);
        assert_eq!(data["dropped"], 1);
        assert_eq!(data["pending"], 1);
        assert_eq!(data["repeated_animation_times"], 1);
        assert_eq!(data["all"]["intervals"], 2);
        assert_eq!(data["all"]["over_33_ms"], 1);
        assert_eq!(data["play"]["fps"], 100.0);
        assert_eq!(data["surge_transitions"]["p99_ms"], 40.);
        assert_eq!(data["display_changes"]["intervals"], 1);
        assert_eq!(data["display_max_hz"], 60);
        drop(v);
        pending.finish(500.010);
    }
}
