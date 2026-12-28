// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::session::Cue;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering::Relaxed};

pub struct Audio {
    stream: cpal::Stream,
    signals: Arc<Signals>,
}

impl Audio {
    pub fn new() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("Kein Audioausgabegerät verfügbar")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        match config.sample_format() {
            cpal::SampleFormat::F32 => Self::open::<f32>(device, config.into()),
            cpal::SampleFormat::I16 => Self::open::<i16>(device, config.into()),
            other => Err(format!("Nicht unterstütztes Audioformat {other}")),
        }
    }

    fn open<T: SizedSample + FromSample<f32>>(
        device: cpal::Device,
        config: cpal::StreamConfig,
    ) -> Result<Self, String> {
        let signals = Arc::new(Signals::default());
        let input = signals.clone();
        let channels = config.channels as usize;
        let mut mixer = Mixer::new(config.sample_rate);
        let stream = device
            .build_output_stream(
                config,
                move |out: &mut [T], _| mixer.render(&input, out, channels),
                |e| eprintln!("Fehler bei der Audioausgabe: {e}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { stream, signals })
    }

    pub fn play(&self, cue: Cue) {
        self.signals.play(cue);
    }

    pub fn active(&self, active: bool) {
        if !self.signals.set_active(active) {
            return;
        }
        let result = if active {
            self.stream.play()
        } else {
            self.stream.pause()
        };
        if let Err(e) = result {
            eprintln!("Audioausgabe konnte nicht umgeschaltet werden: {e}");
        }
    }
}

const EFFECTS: [(Cue, f32); 9] = [
    (Cue::Click, 0.036),
    (Cue::Step, 0.2),
    (Cue::Pickup, 0.23),
    (Cue::Unlock, 0.48),
    (Cue::Saw, 0.86),
    (Cue::Magic, 1.65),
    (Cue::Bell, 2.2),
    (Cue::Bird, 0.16),
    (Cue::Frog, 0.42),
];

// A single atomic word conveys the entire message. The callback never needs a lock
// or storage for an event queue. Different sounds can start on the same frame.
const MUTED: u16 = 1 << 15;
const CLEAR: u16 = 1 << 14;

#[derive(Default)]
struct Signals(AtomicU16);

impl Signals {
    fn set_active(&self, active: bool) -> bool {
        if active == (self.0.load(Relaxed) & MUTED == 0) {
            return false;
        }
        if active {
            self.0.fetch_and(!MUTED, Relaxed);
        } else {
            // Retain CLEAR across a rapid off/on even if no buffer was requested.
            self.0.store(MUTED | CLEAR, Relaxed);
        }
        true
    }

    fn play(&self, cue: Cue) {
        if cue != Cue::Quiet {
            let _ = self.0.try_update(Relaxed, Relaxed, |flags| {
                (flags & MUTED == 0).then_some(flags | (1 << cue as u8))
            });
        }
    }
}

struct Mixer {
    dt: f32,
    seed: u32,
    leaves: [f32; 2],
    gust: f32,
    ages: [f32; EFFECTS.len()],
}

impl Mixer {
    fn new(rate: u32) -> Self {
        Self {
            dt: 1. / rate as f32,
            seed: 1,
            leaves: [0.; 2],
            gust: 0.,
            ages: [f32::INFINITY; EFFECTS.len()],
        }
    }

    fn render<T: SizedSample + FromSample<f32>>(
        &mut self,
        signals: &Signals,
        out: &mut [T],
        channels: usize,
    ) {
        let pending = signals.0.fetch_and(MUTED, Relaxed);
        if pending & CLEAR != 0 {
            self.ages.fill(f32::INFINITY);
        }
        if pending & MUTED != 0 {
            out.fill(T::EQUILIBRIUM);
            return;
        }
        for ((cue, _), age) in EFFECTS.into_iter().zip(&mut self.ages) {
            if pending & (1 << cue as u8) != 0 {
                *age = 0.;
            }
        }
        for frame in out.chunks_mut(channels) {
            // Separate leaf rustle in each ear, moving with the same slow gusts.
            for leaf in &mut self.leaves {
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = self.seed as i32 as f32 / i32::MAX as f32;
                *leaf += (noise - *leaf) * (3200. * self.dt).min(1.);
            }
            self.gust += (self.leaves[0] - self.gust) * (1.3 * self.dt);
            let level = (0.04 + 5. * self.gust).clamp(0.015, 0.06);
            let mut effects = 0.;
            let grit = self.seed as i32 as f32 / i32::MAX as f32;
            for ((cue, duration), age) in EFFECTS.into_iter().zip(&mut self.ages) {
                if *age < duration {
                    effects += effect(cue, *age, *age / duration, grit, self.leaves[0]);
                    *age += self.dt;
                }
            }
            for (i, sample) in frame.iter_mut().enumerate() {
                *sample = T::from_sample((effects + level * self.leaves[i % 2]).clamp(-1., 1.));
            }
        }
    }
}

fn effect(cue: Cue, t: f32, progress: f32, grit: f32, rustle: f32) -> f32 {
    let ring = |hz: f32| (TAU * hz * t).sin();
    let decay = (1. - progress).powi(2) * (t * 750.).min(1.);
    match cue {
        Cue::Quiet => 0.,
        Cue::Bird => {
            let chirp = TAU * t * (3860. - 1060. * progress) + 0.48 * ring(47.);
            (TAU * 0.5 * progress).sin() * (0.023 * chirp.sin() + 0.002 * grit)
        }
        Cue::Frog => {
            let pulse = 0.56 + 0.44 * ring(35. - 5. * progress);
            let throat = TAU * t * (235. - 26. * progress) + 0.35 * ring(33.) + 0.3 * rustle;
            let croak = 0.028 * throat.sin() + 0.015 * (3. * throat).sin() + 0.007 * grit;
            (TAU * 0.5 * progress).sin() * pulse * croak
        }
        Cue::Click => decay * (0.065 * ring(622.) + 0.035 * grit),
        Cue::Step => {
            let heel = ring(116. - t * 280.) * decay;
            decay * (0.053 * heel + 0.17 * rustle + 0.021 * grit)
        }
        Cue::Pickup => decay * (0.039 * ring(1418.) + 0.024 * ring(3201.) + 0.016 * grit),
        Cue::Unlock => {
            // A key turns, then a heavier bolt drops into place.
            let key = (1. - t * 10.).max(0.) * (0.05 * grit + 0.04 * ring(2151.));
            let bolt = ((t - 0.16) * 400.).clamp(0., 1.) * (0.27 * rustle + 0.091 * ring(156.));
            decay * (key + bolt)
        }
        Cue::Saw => {
            let rev = TAU * t * (82. + t * (190. - t * 145.)) + rustle;
            let motor = rev.sin() + 0.55 * (rev * 3.).sin() + 0.42 * (rev * 7.).sin();
            (t * 12.).min(1.) * (5. * (1. - progress)).min(1.) * (0.039 * motor + 0.045 * grit)
        }
        Cue::Magic => (TAU * progress * 0.5).sin().powi(2) * (0.3 * rustle + 0.021 * grit),
        Cue::Bell => {
            // Inharmonic partials of a struck bell decay faster than its body.
            let strike = 0.034 * ring(1699.) + 0.018 * ring(2671.);
            decay * (0.064 * ring(814.) + decay * strike)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a working audio output device"]
    fn device_consumes_game_events_after_resume() {
        let audio = Audio::new().unwrap();
        audio.active(false);
        audio.active(true);
        audio.play(Cue::Step);
        std::thread::sleep(std::time::Duration::from_millis(250));
        assert_eq!(audio.signals.0.load(Relaxed), 0);
    }

    #[test]
    fn quiet_garden_has_a_soft_stereo_breeze() {
        let mut out = [0_f32; 9600];
        Mixer::new(48000).render(&Signals::default(), &mut out, 2);
        assert!(out.iter().all(|s| s.abs() < 0.06));
        assert!(out.iter().any(|&s| s > 0.004));
        assert!(out.iter().any(|&s| s < -0.004));
        assert!(out.as_chunks::<2>().0.iter().any(|[l, r]| l != r));
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn call(cue: Cue, ms: usize) -> Vec<f32> {
        let signals = Signals::default();
        signals.play(cue);
        let mut out = vec![0.; 550 * ms];
        Mixer::new((ms * 1000) as u32).render(&signals, &mut out, 1);
        out
    }

    // A small hysteresis ignores zero crossings of the underlying breeze.
    fn cycles(samples: &[f32]) -> usize {
        let mut count = 0;
        let mut low = false;
        for &sample in samples {
            if sample < -0.007 {
                low = true;
            } else if low && sample > 0.007 {
                count += 1;
                low = false;
            }
        }
        count
    }

    #[test]
    fn bird_makes_a_short_soft_downward_chirp() {
        for ms in [32, 48] {
            let out = call(Cue::Bird, ms);
            let early = cycles(&out[30 * ms..70 * ms]);
            let late = cycles(&out[90 * ms..130 * ms]);
            assert!(early > late + 15 && late > 60, "{early} then {late} cycles");
            assert!((0.01..0.025).contains(&rms(&out[40 * ms..110 * ms])));
            assert!(rms(&out[210 * ms..]) < 0.009);
        }
    }

    #[test]
    fn frog_makes_a_low_pulsing_croak() {
        for ms in [32, 48] {
            let out = call(Cue::Frog, ms);
            let body = &out[120 * ms..270 * ms];
            assert!((12..100).contains(&cycles(body)));
            assert!(body.chunks_exact(6 * ms).any(|s| rms(s) > 0.015));
            assert!(body.chunks_exact(6 * ms).any(|s| rms(s) < 0.009));
            assert!(rms(body) < 0.025);
            assert!(rms(&out[480 * ms..]) < 0.009);
        }
    }

    #[test]
    fn mute_silences_the_device_and_never_replays_stale_sounds() {
        let signals = Signals::default();
        let mut mixer = Mixer::new(44100);
        let mut out = [0_i16; 4410];
        signals.play(Cue::Bell);
        mixer.render(&signals, &mut out, 2);
        assert!(out.iter().any(|s| s.abs() > 1200));

        signals.set_active(false);
        mixer.render(&signals, &mut out, 2);
        assert!(out.iter().all(|s| *s == 0));
        signals.play(Cue::Saw);
        signals.set_active(true);
        mixer.render(&signals, &mut out, 2);
        assert!(out.iter().any(|s| s.abs() > 60));
        assert!(out.iter().all(|s| s.abs() < 850));

        signals.play(Cue::Click);
        mixer.render(&signals, &mut out, 2);
        assert!(out.iter().any(|s| s.abs() > 1200));
    }

    #[test]
    fn muting_between_callbacks_cancels_both_ringing_and_queued_sounds() {
        let signals = Signals::default();
        let mut mixer = Mixer::new(48000);
        let mut out = [0_f32; 4800];
        signals.play(Cue::Bell);
        mixer.render(&signals, &mut out, 1);
        signals.play(Cue::Saw);
        signals.set_active(false);
        signals.set_active(true);
        mixer.render(&signals, &mut out, 1);
        assert!(rms(&out) < 0.009);
    }

    #[test]
    fn effects_sound_once_and_decay_to_the_breeze_at_different_sample_rates() {
        // Check a short window during the sound and another after its tail, in ms.
        for (cue, during, after) in [
            (Cue::Click, 2, 60),
            (Cue::Step, 30, 250),
            (Cue::Pickup, 45, 320),
            (Cue::Unlock, 175, 530),
            (Cue::Saw, 380, 1000),
            (Cue::Magic, 540, 1800),
            (Cue::Bell, 660, 2400),
        ] {
            for rate in [32000, 48000] {
                let mut mixer = Mixer::new(rate);
                let signals = Signals::default();
                signals.play(cue);
                let ms = rate as usize / 1000;
                let mut out = vec![0_f32; after * ms];
                mixer.render(&signals, &mut out, 1);
                assert!(
                    rms(&out[during * ms..(during + 12) * ms]) > 0.012,
                    "{cue:?} too quiet at {rate} Hz"
                );
                mixer.render(&signals, &mut out[..ms * 40], 1);
                assert!(
                    rms(&out[..ms * 40]) < 0.009,
                    "{cue:?} lingered at {rate} Hz"
                );
            }
        }
    }
}
