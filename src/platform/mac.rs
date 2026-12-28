// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{Arc, Duration, Instant, Window};
use crate::metrics::{DisplayMode, Receipt};
use block2::RcBlock;
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadOnly, available, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject, sel,
};
use objc2_app_kit::{NSView, NSWindowStyleMask};
use objc2_foundation::{MainThreadMarker, NSObject, NSRunLoop, NSRunLoopCommonModes};
use objc2_metal::MTLDrawable;
use objc2_quartz_core::{CADisplayLink, CAFrameRateRange, CAMetalDrawable, CAMetalLayer};
use std::{
    cell::Cell,
    ptr::NonNull,
    sync::{Mutex, Weak},
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

struct Pulse {
    window: Weak<Window>,
    last: Cell<Instant>,
    next: Cell<Option<f64>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements. The link is scheduled
    // exclusively on the main run loop and never calls into the App directly.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Pulse]
    #[name = "GartenDisplayClock"]
    struct Clock;

    impl Clock {
        #[unsafe(method(refresh:))]
        fn refresh(&self, link: &CADisplayLink) {
            let pulse = self.ivars();
            pulse.last.set(Instant::now());
            pulse.next.set(Some(link.targetTimestamp()));
            if let Some(window) = pulse.window.upgrade() {
                // winit coalesces outstanding requests for this window.
                window.request_redraw();
            }
        }
    }
);

define_class!(
    // SAFETY: CAMetalLayer permits subclassing. wgpu uses this layer directly,
    // so this override sees its one acquired drawable without taking another.
    #[unsafe(super(CAMetalLayer))]
    #[ivars = Mutex<Option<Receipt>>]
    #[name = "GartenPresentationLayer"]
    struct PresentationLayer;

    impl PresentationLayer {
        #[unsafe(method_id(nextDrawable))]
        fn acquire(&self) -> Option<Retained<ProtocolObject<dyn CAMetalDrawable>>> {
            // SAFETY: Same selector, return type and ownership as CAMetalLayer.
            let drawable: Option<Retained<ProtocolObject<dyn CAMetalDrawable>>> =
                unsafe { msg_send![super(self), nextDrawable] };
            if let Some(drawable) = &drawable
                && let Some(slot) = self.ivars().lock().ok().and_then(|mut slot| slot.take())
            {
                let handler = RcBlock::new(move |ptr: NonNull<ProtocolObject<dyn MTLDrawable>>| {
                    // SAFETY: Metal keeps the drawable alive for the callback.
                    slot.finish(unsafe { ptr.as_ref() }.presentedTime());
                });
                // SAFETY: Metal copies the typed block, which captures only an
                // atomic receipt and no reference to the layer or window.
                unsafe { drawable.addPresentedHandler(RcBlock::as_ptr(&handler)) };
            }
            drawable
        }
    }
);

pub(super) struct Mac {
    view: Retained<NSView>,
    layer: Retained<PresentationLayer>,
    clock: Retained<Clock>,
    link: Option<Retained<CADisplayLink>>,
    mode: DisplayMode,
    previous: Option<f64>,
    running: bool,
}

fn rates(maximum: u32) -> CAFrameRateRange {
    let high = maximum.clamp(1, 120) as f32;
    CAFrameRateRange {
        minimum: high.min(60.),
        maximum: high,
        preferred: high,
    }
}

#[test]
fn display_range_follows_the_monitor_and_respects_the_render_ceiling() {
    for (advertised, min, max) in [
        (48, 48., 48.),
        (60, 60., 60.),
        (90, 60., 90.),
        (120, 60., 120.),
        (144, 60., 120.),
    ] {
        let r = rates(advertised);
        assert_eq!((r.minimum, r.maximum, r.preferred), (min, max, max));
    }
}

impl Mac {
    pub fn install(window: &Arc<Window>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
            return None;
        };
        // SAFETY: The winit handle borrows this live NSView on the main thread.
        // Retaining the view extends its lifetime to the end of the screen.
        let view = unsafe { Retained::retain(raw.ns_view.cast::<NSView>().as_ptr())? };
        let layer = PresentationLayer::alloc().set_ivars(Mutex::new(None));
        // SAFETY: Both classes use their superclasses' designated initializer.
        let layer: Retained<PresentationLayer> = unsafe { msg_send![super(layer), init] };
        layer.setContentsScale(window.scale_factor());
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        let clock = Clock::alloc(mtm).set_ivars(Pulse {
            window: Arc::downgrade(window),
            last: Cell::new(Instant::now()),
            next: Cell::new(None),
        });
        let clock: Retained<Clock> = unsafe { msg_send![super(clock), init] };
        let link = if available!(macos = 14.0) {
            // SAFETY: refresh: is the clock's void method taking a CADisplayLink.
            let link = unsafe { view.displayLinkWithTarget_selector(&clock, sel!(refresh:)) };
            link.setPaused(true);
            // SAFETY: Called on the main thread, including during window tracking.
            unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
            Some(link)
        } else {
            None
        };
        Some(Self {
            view,
            layer,
            clock,
            link,
            mode: DisplayMode {
                max_hz: 60,
                ..Default::default()
            },
            previous: None,
            running: false,
        })
    }

    pub fn scale(&self, scale: f64) {
        if self.layer.contentsScale() != scale {
            self.layer.setContentsScale(scale);
        }
    }

    pub fn monitor(&mut self, nominal: Option<u32>) {
        let Some(window) = self.view.window() else {
            return;
        };
        let Some(screen) = window.screen() else {
            return;
        };
        let mut mode = DisplayMode {
            fullscreen: window.styleMask().contains(NSWindowStyleMask::FullScreen),
            max_hz: nominal.map(|mhz| mhz.div_ceil(1000)).unwrap_or(60).max(1),
            ..Default::default()
        };
        if available!(macos = 12.0) {
            let hz = screen.maximumFramesPerSecond();
            if hz > 0 {
                mode.max_hz = hz as u32;
            }
            mode.variable = screen.minimumRefreshInterval() < screen.maximumRefreshInterval();
        }
        if self.mode != mode {
            self.mode = mode;
            self.reset();
            if let Some(link) = &self.link {
                link.setPreferredFrameRateRange(rates(mode.max_hz));
            }
        }
    }

    pub fn reset(&mut self) {
        self.previous = None;
        self.clock.ivars().next.set(None);
        self.clock.ivars().last.set(Instant::now());
    }

    pub fn active(&mut self, running: bool) {
        if self.running != running {
            self.reset();
            self.running = running;
            if let Some(link) = &self.link {
                link.setPaused(!running);
            }
        }
    }

    pub fn target(&self) -> u32 {
        self.mode.max_hz.clamp(1, 120)
    }

    pub fn wake(&self, fallback: Instant) -> Instant {
        if self.running && self.link.is_some() {
            // If a display disappears or AppKit withholds callbacks, fall
            // back to ordinary redraws until the view receives a pulse again.
            let timeout = Duration::from_secs_f64(1.5 / self.target().min(60) as f64);
            fallback.max(self.clock.ivars().last.get() + timeout)
        } else {
            fallback
        }
    }

    pub fn timing(&mut self, elapsed: f64) -> (f64, DisplayMode) {
        let next = self.clock.ivars().next.take();
        let delta = self.previous.zip(next).map(|(a, b)| b - a);
        self.previous = next;
        let dt = delta.filter(|&d| d > 0. && d < 0.12).unwrap_or(elapsed);
        (
            dt,
            DisplayMode {
                linked: next.is_some(),
                ..self.mode
            },
        )
    }

    pub fn measure(&self, slot: Option<Receipt>) {
        if let Ok(mut receipt) = self.layer.ivars().lock() {
            if let Some(unacquired) = receipt.take() {
                // Acquisition timed out or the surface was lost. There is no
                // drawable and hence no Metal callback for the skipped frame.
                unacquired.finish(0.);
            }
            *receipt = slot;
        }
    }

    pub fn describe(&self) {
        if let Some(window) = self.view.window() {
            let size = self.layer.bounds().size;
            eprintln!(
                "AppKit sichtbar {}, Vordergrund {}, Verdeckung {:?}, Metal {}×{}, eingebunden {}, verborgen {}, Display {} Hz, variabel {}",
                window.isVisible(),
                window.isKeyWindow(),
                window.occlusionState(),
                size.width,
                size.height,
                self.layer.superlayer().is_some(),
                self.layer.isHidden() || self.view.isHiddenOrHasHiddenAncestor(),
                self.mode.max_hz,
                self.mode.variable
            );
        }
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        if let Some(link) = &self.link {
            link.invalidate();
        }
    }
}

/// Opt-in, time-limited playback in the real window. Keep all test saves
/// separate from the player's games, including on an early window close.
pub(super) struct Benchmark {
    pub end: Instant,
    start: Option<garden::Game>,
    duration: Duration,
    measured: bool,
}

impl Benchmark {
    pub fn start(
        session: &mut super::Session,
        saves: &mut super::PathBuf,
    ) -> Result<Option<Self>, String> {
        let Ok(value) = std::env::var("GARTEN_DISPLAY_BENCH") else {
            return Ok(None);
        };
        let seconds = value
            .parse::<u64>()
            .ok()
            .filter(|s| (4..=60).contains(s))
            .ok_or("GARTEN_DISPLAY_BENCH erwartet 4 bis 60 Sekunden")?;
        let mut world = serde_json::to_value(&session.config).map_err(|e| e.to_string())?;
        world["change_seconds"] = serde_json::json!([2.5, 2.5]);
        let config =
            garden::Config::parse(&serde_json::to_vec(&world).map_err(|e| e.to_string())?)?;
        *saves = std::env::temp_dir().join(format!("garten-display-{}", std::process::id()));
        std::fs::create_dir(saves.as_path()).map_err(|e| e.to_string())?;
        eprintln!("Bildschirmtest in {}", saves.display());
        session.store = garden::Store::new(saves.clone());
        let mut game = garden::Game::new(&config, 1, 2)?;
        game.pitch -= 4_f32.to_radians();
        session.sound = false;
        let duration = Duration::from_secs(seconds);
        Ok(Some(Self {
            end: Instant::now() + duration,
            start: Some(game),
            duration,
            measured: false,
        }))
    }

    pub fn drive(&mut self, session: &mut super::Session, window: &Window, mac: Option<&Mac>) {
        // Begin at first visibility. The benchmark never requests input focus.
        if let Some(game) = self.start.take() {
            window.focus_window();
            session.game = Some(game);
            session.page = super::Page::Play;
            self.end = Instant::now() + self.duration;
            eprintln!("Bildschirmtest gestartet");
        }
        if let Some(g) = &session.game {
            if !self.measured && g.elapsed >= 0.5 {
                if let Some(mac) = mac {
                    mac.describe();
                }
                self.measured = true;
            }
            session.keys[0] = (1.55..3.0).contains(&g.elapsed);
            session.turn_keys[1] = g.elapsed > 3.;
        }
    }
}
