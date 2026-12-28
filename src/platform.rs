// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::{
    audio::Audio,
    controls::Layout,
    gpu::Display,
    metrics::Metrics,
    session::{Action, Page, Session},
    ui::Overlay,
};
use garden::{Config, Store};
use std::collections::HashSet;
#[cfg(any(not(target_os = "android"), test))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, Touch, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
    window::{CursorGrabMode, Fullscreen, Window, WindowId},
};
#[cfg(target_os = "macos")]
mod mac;

#[cfg(not(target_os = "android"))]
pub fn run() -> Result<(), String> {
    let root = asset_root(&std::env::current_exe().map_err(|e| e.to_string())?);
    let saves = std::env::var_os("GARTEN_SAVES")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::home_dir().map(|p| p.join("Library/Application Support/Gartenlabyrinth"))
        })
        .ok_or("Kein Benutzerverzeichnis für die Spielstände")?;
    let app = App::new(
        move |name| {
            let path = root.join(name);
            std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
        },
        saves,
    )?;
    app.run(EventLoop::new().map_err(|e| e.to_string())?)
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(activity: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let launch = || -> Result<(), String> {
        let saves = activity
            .internal_data_path()
            .ok_or("Kein privater Spielstandordner")?;
        let assets = activity.asset_manager();
        let app = App::new(
            move |name| {
                let path = std::ffi::CString::new(name).map_err(|e| format!("{name}: {e}"))?;
                let mut file = assets
                    .open(&path)
                    .ok_or_else(|| format!("{name} fehlt im APK"))?;
                file.buffer()
                    .map(|data| data.to_vec())
                    .map_err(|e| format!("{name}: {e}"))
            },
            saves,
        )?;
        app.run(
            EventLoop::builder()
                .with_android_app(activity)
                .build()
                .map_err(|e| e.to_string())?,
        )
    };
    if let Err(e) = launch() {
        eprintln!("Gartenlabyrinth: {e}");
    }
}

#[cfg(not(target_os = "android"))]
fn asset_root(exe: &Path) -> PathBuf {
    if let Some(dir) = exe.parent()
        && dir.ends_with("Contents/MacOS")
    {
        return dir.with_file_name("Resources").join("assets");
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

struct App<R> {
    read: R,
    session: Session,
    input: Input,
    saves: PathBuf,
    metrics: Metrics,
    screen: Option<Screen>,
    error: Option<String>,
}

// Window-bound resources are discarded together on Android's TerminateWindow.
struct Screen {
    #[cfg(target_os = "macos")]
    mac: Option<mac::Mac>,
    #[cfg(target_os = "macos")]
    benchmark: Option<mac::Benchmark>,
    display: Display,
    window: Arc<Window>,
    audio: Option<Audio>,
    size: [u32; 2],
    focused: bool,
    occluded: bool,
    captured: bool,
    refresh: Option<u32>,
    last: Instant,
    next: Instant,
    first: bool,
    retry: bool,
}

impl Screen {
    fn active(&self) -> bool {
        self.focused && !self.occluded && !self.size.contains(&0)
    }

    fn animating(&self) -> bool {
        // A visible, automated playback has no keyboard or pointer input.
        // The normal game still pauses when the user changes applications.
        #[cfg(target_os = "macos")]
        if self.benchmark.is_some() {
            return !self.occluded && !self.size.contains(&0);
        }
        self.active()
    }

    fn reset_time(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(mac) = &mut self.mac {
            mac.reset();
        }
        self.first = true;
        self.last = Instant::now();
        self.next = self.last;
    }

    fn feedback(&mut self, s: &mut Session) {
        let capture = self.animating() && !cfg!(target_os = "android") && s.page == Page::Play;
        #[cfg(target_os = "macos")]
        if let Some(mac) = &mut self.mac {
            mac.active(capture);
        }
        #[cfg(target_os = "macos")]
        let capture = capture && self.benchmark.is_none();
        if capture != self.captured {
            let mode = if capture {
                CursorGrabMode::Locked
            } else {
                CursorGrabMode::None
            };
            if let Err(e) = self.window.set_cursor_grab(mode) {
                eprintln!("Maussteuerung: {e}");
            }
            self.window.set_cursor_visible(!capture);
            self.captured = capture;
        }
        let cue = std::mem::take(&mut s.cue);
        if let Some(audio) = &self.audio {
            audio.active(self.active() && s.sound);
            audio.play(cue);
        }
    }

    fn monitor(&mut self) {
        self.refresh = self
            .window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz());
        #[cfg(target_os = "macos")]
        if let Some(mac) = &mut self.mac {
            mac.scale(self.window.scale_factor());
            mac.monitor(self.refresh);
        }
    }

    fn fps(&self) -> u32 {
        #[cfg(target_os = "macos")]
        if let Some(mac) = &self.mac {
            return mac.target();
        }
        self.display.fps()
    }

    fn wake(&self) -> Instant {
        #[cfg(target_os = "macos")]
        if let Some(mac) = &self.mac {
            return mac.wake(self.next);
        }
        self.next
    }
}

impl<R: Fn(&str) -> Result<Vec<u8>, String>> App<R> {
    fn new(read: R, saves: PathBuf) -> Result<Self, String> {
        let metrics = Metrics::new();
        let session = Session::new(
            Layout::parse(&read("ui/layout.json")?)?,
            Config::parse(&read("world.json")?)?,
            Store::new(saves.clone()),
        );
        Ok(Self {
            read,
            session,
            input: Input::default(),
            saves,
            metrics,
            screen: None,
            error: None,
        })
    }

    fn run(mut self, events: EventLoop<()>) -> Result<(), String> {
        events.run_app(&mut self).map_err(|e| e.to_string())?;
        self.error.map_or(Ok(()), Err)
    }

    fn create(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        let l = &self.session.layout;
        let logical = |[w, h]: [f32; 2]| LogicalSize::new(w as f64, h as f64);
        let attrs = Window::default_attributes()
            .with_title("Gartenlabyrinth")
            .with_inner_size(logical(l.design))
            .with_min_inner_size(logical(l.minimum));
        #[cfg(target_os = "macos")]
        let attrs = if std::env::var_os("GARTEN_DISPLAY_BENCH").is_some()
            && std::env::var_os("GARTEN_BENCH_FULLSCREEN").is_some()
        {
            attrs.with_fullscreen(Some(Fullscreen::Borderless(None)))
        } else {
            attrs
        };
        let window = Arc::new(events.create_window(attrs).map_err(|e| e.to_string())?);
        #[cfg(target_os = "macos")]
        let mac = mac::Mac::install(&window);
        let display = Display::new(window.clone(), &self.read)?;
        self.session.duration = display.duration();
        let audio = Audio::new()
            .map_err(|e| eprintln!("Ton nicht verfügbar: {e}"))
            .ok();
        let now = Instant::now();
        let mut screen = Screen {
            #[cfg(target_os = "macos")]
            mac,
            #[cfg(target_os = "macos")]
            benchmark: mac::Benchmark::start(&mut self.session, &mut self.saves)?,
            size: window.inner_size().into(),
            focused: window.has_focus(),
            occluded: false,
            captured: false,
            refresh: None,
            last: now,
            next: now,
            first: true,
            retry: false,
            window,
            display,
            audio,
        };
        screen.monitor();
        screen.feedback(&mut self.session);
        screen.window.request_redraw();
        self.screen = Some(screen);
        Ok(())
    }

    fn report(&self) {
        let path = self.saves.join("performance.json");
        if let Err(e) = std::fs::create_dir_all(&self.saves)
            .and_then(|_| std::fs::write(&path, self.metrics.report()))
        {
            eprintln!("{}: {e}", path.display());
        }
    }

    fn interrupt(&mut self) {
        self.metrics.interrupt();
        if let Some(screen) = &mut self.screen {
            screen.reset_time();
            screen.feedback(&mut self.session);
        }
        if self.session.page == Page::Play {
            self.apply(Action::Go(Page::Pause));
        }
        self.session.clear();
        self.session.cue = Default::default();
        self.input = Input::default();
    }

    fn apply(&mut self, action: Action) {
        let page = self.session.page;
        self.session.action(action);
        if self.session.page != page {
            self.input.overlay.hits.clear();
            self.input.world_touches.clear();
            if self.session.page == Page::Play {
                self.input.mouse = None;
            }
            if let Some(screen) = &mut self.screen {
                screen.reset_time();
            }
            if self.session.page == Page::Pause {
                self.report();
            }
        }
        if let Some(screen) = &mut self.screen {
            if action == Action::Fullscreen {
                let enter = screen.window.fullscreen().is_none();
                screen
                    .window
                    .set_fullscreen(enter.then_some(Fullscreen::Borderless(None)));
            }
            screen.feedback(&mut self.session);
            if action != Action::Use {
                screen.window.request_redraw();
            }
        }
    }

    fn route(&mut self, size: [u32; 2], event: WindowEvent) -> Option<Action> {
        let s = &mut self.session;
        match event {
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let down = event.state.is_pressed();
                if down {
                    self.metrics.input();
                }
                if down && !event.repeat && event.logical_key == Key::Named(NamedKey::BrowserBack) {
                    return Some(if s.page == Page::Home {
                        Action::Quit
                    } else {
                        Action::Back
                    });
                }
                if let PhysicalKey::Code(code) = event.physical_key {
                    return key(s, code, down, event.repeat);
                }
            }
            WindowEvent::Touch(t) => {
                if t.phase == TouchPhase::Started {
                    self.metrics.input();
                }
                return self.input.touch(s, size, t);
            }
            WindowEvent::CursorMoved { position, .. } if s.page != Page::Play => {
                self.input.mouse = Some(design_position(position, s.layout.view(size)[2]));
            }
            WindowEvent::CursorLeft { .. } => self.input.mouse = None,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.metrics.input();
                if s.page == Page::Play {
                    return Some(Action::Use);
                }
                return self.input.overlay.hit(self.input.mouse?);
            }
            _ => {}
        }
        None
    }

    fn draw(&mut self) -> Result<(), String> {
        let Some(screen) = &mut self.screen else {
            return Ok(());
        };
        if screen.occluded || screen.size.contains(&0) {
            return Ok(());
        }
        let now = Instant::now();
        let s = &mut self.session;
        let elapsed = (now - screen.last).as_secs_f64();
        #[cfg(target_os = "macos")]
        let (dt, mode) = if let Some(mac) = &mut screen.mac {
            // Includes in-place changes of the selected display mode that
            // produce no move, resize or scale-factor event.
            mac.monitor(screen.refresh);
            mac.timing(elapsed)
        } else {
            (elapsed, Default::default())
        };
        #[cfg(not(target_os = "macos"))]
        let dt = elapsed;
        let fps = screen.fps();
        s.frame_budget_ms = 1000. / fps as f32;
        s.frame_interval_ms = if screen.first {
            0.
        } else {
            elapsed as f32 * 1000.
        };
        screen.first = false;
        #[cfg(target_os = "macos")]
        if screen.animating()
            && let Some(bench) = &mut screen.benchmark
        {
            bench.drive(s, &screen.window, screen.mac.as_ref());
        }
        if screen.animating() {
            s.tick(dt);
        }
        screen.last = now;
        screen.next = deadline(screen.next, now, fps);
        screen.feedback(s);
        #[cfg(target_os = "macos")]
        if let Some(mac) = &screen.mac {
            let mode = crate::metrics::DisplayMode {
                focused: screen.focused,
                ..mode
            };
            let slot = s
                .render_game()
                .filter(|_| s.page == Page::Play)
                .map(|(g, _, surge)| self.metrics.visible.begin(mode, surge > 0., g.elapsed));
            mac.measure(slot);
        }
        let overlay = screen
            .display
            .draw(s, self.input.mouse, cfg!(target_os = "android"))?;
        screen.retry = overlay.vertices.is_empty();
        if !screen.retry {
            self.metrics
                .frame(s.page == Page::Play, s.surge > 0., screen.refresh);
            self.input.overlay.hits = overlay.hits;
        }
        Ok(())
    }
}

impl<R: Fn(&str) -> Result<Vec<u8>, String>> ApplicationHandler for App<R> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_none()
            && let Err(e) = self.create(events)
        {
            self.error = Some(e);
            events.exit();
        }
    }

    fn suspended(&mut self, _events: &ActiveEventLoop) {
        if let Some(screen) = &mut self.screen {
            screen.focused = false;
            self.interrupt();
            self.screen = None;
        }
    }

    fn exiting(&mut self, _events: &ActiveEventLoop) {
        if self.session.page == Page::Play {
            self.session.save();
        }
        self.report();
        if let Some(screen) = &mut self.screen {
            screen.focused = false;
            screen.feedback(&mut self.session);
        }
    }

    fn device_event(&mut self, _events: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.screen.as_ref().is_some_and(Screen::active)
        {
            look(&mut self.session, delta);
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(screen) = &mut self.screen else {
            return;
        };
        if screen.window.id() != id {
            return;
        }
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw() {
                    self.error = Some(e);
                    events.exit();
                }
            }
            WindowEvent::Moved(_) => screen.monitor(),
            WindowEvent::Focused(_)
            | WindowEvent::Occluded(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                match event {
                    WindowEvent::Focused(f) => screen.focused = f,
                    WindowEvent::Occluded(hidden) => screen.occluded = hidden,
                    _ => {
                        let size = match event {
                            WindowEvent::Resized(size) => size,
                            _ => screen.window.inner_size(),
                        };
                        if screen.size != <[u32; 2]>::from(size) {
                            screen.size = size.into();
                            screen.display.resize(screen.size);
                            self.input = Input::default();
                            self.session.clear();
                        }
                    }
                }
                screen.monitor();
                #[cfg(target_os = "macos")]
                if screen.benchmark.is_some() {
                    eprintln!(
                        "Bildschirmtest {:?}, Fokus {}, verdeckt {}",
                        screen.size, screen.focused, screen.occluded
                    );
                }
                if screen.animating() {
                    screen.reset_time();
                    screen.feedback(&mut self.session);
                    screen.window.request_redraw();
                } else {
                    self.interrupt();
                }
            }
            event if screen.active() => {
                let size = screen.size;
                let pointer = self.input.mouse;
                match self.route(size, event) {
                    Some(Action::Quit) => events.exit(),
                    Some(action) => self.apply(action),
                    None if pointer != self.input.mouse => {
                        if let Some(screen) = &self.screen {
                            screen.window.request_redraw();
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        events.set_control_flow(ControlFlow::Wait);
        let Some(screen) = &self.screen else { return };
        #[cfg(target_os = "macos")]
        if let Some(bench) = &screen.benchmark {
            if Instant::now() >= bench.end {
                events.exit();
                return;
            }
            events.set_control_flow(ControlFlow::WaitUntil(bench.end));
        }
        if !screen.animating() {
            return;
        }
        let wake = if self.session.page == Page::Play || screen.retry {
            screen.wake()
        } else if self.session.message_time > 0. {
            screen.last + Duration::from_secs_f32(self.session.message_time)
        } else {
            return;
        };
        if Instant::now() >= wake {
            screen.window.request_redraw();
        } else {
            events.set_control_flow(ControlFlow::WaitUntil(wake));
        }
    }
}

fn deadline(previous: Instant, now: Instant, fps: u32) -> Instant {
    let interval = Duration::from_secs_f64(1. / fps as f64);
    if previous <= now && previous + interval > now {
        previous + interval
    } else {
        now + interval
    }
}

#[derive(Default)]
struct Input {
    overlay: Overlay,
    mouse: Option<[f32; 2]>,
    world_touches: HashSet<u64>,
}

impl Input {
    fn touch(&mut self, s: &mut Session, size: [u32; 2], t: Touch) -> Option<Action> {
        let [_, h, scale] = s.layout.view(size);
        let [x, y] = design_position(t.location, scale);
        match t.phase {
            TouchPhase::Started => {
                if let Some(action) = self.overlay.hit([x, y]) {
                    return Some(action);
                }
                if s.page != Page::Play {
                    return None;
                }
                self.world_touches.insert(t.id);
            }
            TouchPhase::Moved if self.world_touches.contains(&t.id) => {}
            TouchPhase::Moved => return None,
            TouchPhase::Cancelled => {
                self.world_touches.clear();
                s.clear();
                return None;
            }
            TouchPhase::Ended => {
                if self.world_touches.remove(&t.id) {
                    s.controls.contact(&s.layout, t.id, None);
                }
                return None;
            }
        }
        // The stick follows the bottom edge. Hit testing above uses the full viewport.
        s.controls
            .contact(&s.layout, t.id, Some([x, y - (h - s.layout.design[1])]));
        None
    }
}

fn design_position(p: PhysicalPosition<f64>, scale: f32) -> [f32; 2] {
    [p.x as f32 / scale, p.y as f32 / scale]
}

fn key(s: &mut Session, code: KeyCode, down: bool, repeat: bool) -> Option<Action> {
    use KeyCode::*;
    if repeat {
        return None;
    }
    match code {
        Escape if down => return Some(Action::Back),
        F11 if down => return Some(Action::Fullscreen),
        _ if s.page != Page::Play => return None,
        KeyE if down => return Some(Action::Use),
        KeyW => s.keys[0] = down,
        KeyS => s.keys[1] = down,
        KeyA => s.keys[2] = down,
        KeyD => s.keys[3] = down,
        ArrowLeft => s.turn_keys[0] = down,
        ArrowRight => s.turn_keys[1] = down,
        ArrowUp => s.turn_keys[2] = down,
        ArrowDown => s.turn_keys[3] = down,
        _ => {}
    }
    None
}

fn look(s: &mut Session, (x, y): (f64, f64)) {
    if s.page == Page::Play {
        s.controls.turn += x as f32 * s.layout.mouse;
        s.controls.tilt -= y as f32 * s.layout.mouse;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::TouchPhase::*;

    #[test]
    #[cfg(not(target_os = "android"))]
    fn packaged_game_reads_assets_from_its_own_bundle() {
        let contents = std::env::temp_dir().join("Test game.app/Contents");
        assert_eq!(
            asset_root(&contents.join("MacOS/Gartenlabyrinth")),
            contents.join("Resources/assets")
        );
        let dev = asset_root(&std::env::current_exe().unwrap());
        assert!(dev.is_absolute() && dev.join("world.json").is_file());
    }

    fn read(path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(path),
        )
        .map_err(|e| e.to_string())
    }

    #[test]
    fn boot_reads_packaged_settings_and_explains_a_missing_asset() {
        let path = std::env::temp_dir();
        let app = App::new(read, path.clone());
        assert!(app.is_ok());
        let missing = App::new(
            |p| {
                if p == "world.json" {
                    Err(format!("{p} fehlt"))
                } else {
                    read(p)
                }
            },
            path,
        );
        assert!(missing.err().is_some_and(|e| e.contains("world.json")));
    }

    #[test]
    fn interrupted_play_persists_progress_and_releases_controls() {
        let dir = std::env::temp_dir().join(format!(
            "garten-pause-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut app = App::new(read, dir.clone()).unwrap();
        app.session.action(Action::New(0));
        key(&mut app.session, KeyCode::KeyW, true, false);
        app.session.tick(0.1);
        let g = app.session.game.as_ref().unwrap();
        let (seed, elapsed) = (g.seed, g.elapsed);
        app.interrupt();
        assert_eq!(app.session.page, Page::Pause);
        assert_eq!(app.session.keys, [false; 4]);
        assert_eq!(app.session.store.load(seed).unwrap().elapsed, elapsed);
        let metrics = std::fs::read(dir.join("performance.json")).unwrap();
        assert!(
            serde_json::from_slice::<serde_json::Value>(&metrics)
                .unwrap()
                .is_object()
        );
        assert_eq!(app.session.store.list().unwrap().len(), 1);
    }

    #[test]
    fn clicks_use_scaled_menu_hits_then_interact_on_press_only() {
        let mut app = App::new(read, std::env::temp_dir()).unwrap();
        let l = &app.session.layout;
        let size = l.design.map(|n| (n * 2.) as u32);
        app.input.overlay.hits.push((
            [l.margin, l.menu_y, l.menu_width, l.row],
            Action::Go(Page::Size),
        ));
        let position = PhysicalPosition::new(
            (2. * l.margin + l.menu_width) as f64,
            (2. * l.menu_y + l.row) as f64,
        );
        let device_id = DeviceId::dummy();
        let click = |state| WindowEvent::MouseInput {
            device_id,
            state,
            button: MouseButton::Left,
        };
        app.route(
            size,
            WindowEvent::CursorMoved {
                device_id,
                position,
            },
        );
        assert_eq!(
            app.route(size, click(ElementState::Pressed)),
            Some(Action::Go(Page::Size))
        );
        let recorded: serde_json::Value = serde_json::from_str(&app.metrics.report()).unwrap();
        assert!(recorded["first_input_ms"].is_number());
        app.session = playing();
        assert_eq!(app.route(size, click(ElementState::Released)), None);
        assert_eq!(
            app.route(size, click(ElementState::Pressed)),
            Some(Action::Use)
        );
    }

    #[test]
    fn small_frame_delays_do_not_drift_and_long_waits_drop_backlog() {
        let due = Instant::now();
        assert_eq!(
            deadline(due, due + Duration::from_millis(2), 40),
            due + Duration::from_millis(25)
        );
        let late = due + Duration::from_secs(2);
        assert_eq!(deadline(due, late, 50), late + Duration::from_millis(20));
    }

    #[test]
    fn early_system_redraws_never_push_the_next_frame_past_one_interval() {
        let now = Instant::now();
        let early = deadline(now + Duration::from_millis(8), now, 50);
        assert!(early <= now + Duration::from_millis(20));
    }

    #[test]
    fn changing_pages_invalidates_the_hit_map_before_the_next_redraw() {
        let mut app = App::new(read, std::env::temp_dir()).unwrap();
        let l = &app.session.layout;
        app.input.overlay.hits.push((
            [l.margin, l.menu_y, l.menu_width, l.row],
            Action::Go(Page::Size),
        ));
        app.input.mouse = Some([l.margin, l.menu_y]);
        let size = l.design.map(|n| n as u32);
        let click = || WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        };
        let action = app.route(size, click()).unwrap();
        app.apply(action);
        assert_eq!(app.session.page, Page::Size);
        assert_eq!(app.route(size, click()), None);
        // The pointer is still at this position when the following menu appears.
        let l = &app.session.layout;
        app.input
            .overlay
            .hits
            .push(([l.margin, l.menu_y, l.menu_width, l.row], Action::New(1)));
        assert_eq!(app.route(size, click()), Some(Action::New(1)));
    }

    fn playing() -> Session {
        let mut s = Session::new(
            Layout::parse(include_bytes!("../assets/ui/layout.json")).unwrap(),
            Config::parse(include_bytes!("../assets/world.json")).unwrap(),
            Store::new(std::env::temp_dir().join(format!(
                "garten-input-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ))),
        );
        s.game = Some(garden::Game::new(&s.config, 0, 3).unwrap());
        s.page = Page::Play;
        s
    }

    #[test]
    fn held_keys_move_until_released_but_actions_do_not_repeat() {
        use KeyCode::*;
        let mut s = playing();
        let initial = s.game.as_ref().unwrap().pitch;
        key(&mut s, ArrowUp, true, false);
        s.tick(1. / 30.);
        let raised = s.game.as_ref().unwrap().pitch;
        assert!(raised > initial);
        key(&mut s, ArrowUp, false, false);
        s.tick(1. / 30.);
        assert_eq!(s.game.as_ref().unwrap().pitch, raised);
        assert_eq!(key(&mut s, KeyE, true, false), Some(Action::Use));
        assert_eq!(key(&mut s, KeyE, true, true), None);
        assert_eq!(key(&mut s, Escape, true, false), Some(Action::Back));
        assert_eq!(key(&mut s, F11, true, false), Some(Action::Fullscreen));
        s.page = Page::Pause;
        key(&mut s, KeyW, true, false);
        assert_eq!(s.keys, [false; 4]);
    }

    #[test]
    fn raw_motion_only_steers_while_playing() {
        let mut s = playing();
        look(&mut s, (7., -4.));
        let [_, _, turn, tilt] = s.controls.step();
        assert!(turn > 0. && tilt > 0.);
        s.page = Page::Pause;
        look(&mut s, (7., -4.));
        assert_eq!(s.controls.step(), [0.; 4]);
    }

    fn touch(id: u64, phase: TouchPhase, [x, y]: [f32; 2]) -> Touch {
        Touch {
            id,
            phase,
            location: PhysicalPosition::new(x as f64, y as f64),
            force: None,
            device_id: DeviceId::dummy(),
        }
    }

    #[test]
    fn stick_follows_the_lower_edge_of_a_tall_scaled_view() {
        let mut s = playing();
        let mut input = Input::default();
        let [w, h] = s.layout.design;
        let size = [(2. * w) as u32, (3. * h) as u32];
        let [x, y] = s.layout.stick;
        let top = [2. * x, 2. * (y - s.layout.stick_radius) + h];
        input.touch(&mut s, size, touch(1, Started, top));
        assert_eq!(s.controls.forward, 1.);
        input.touch(&mut s, size, touch(1, Cancelled, top));
        assert_eq!(s.controls.forward, 0.);
    }

    #[test]
    fn cancelling_a_swipe_discards_unapplied_camera_motion() {
        let mut s = playing();
        let mut input = Input::default();
        let size = s.layout.design.map(|n| n as u32);
        let mut pos = s.layout.action;
        input.touch(&mut s, size, touch(2, Started, pos));
        pos[0] -= s.layout.stick_radius;
        input.touch(&mut s, size, touch(2, Moved, pos));
        input.touch(&mut s, size, touch(2, Cancelled, pos));
        assert_eq!(s.controls.step(), [0.; 4]);
    }

    #[test]
    fn tapping_resume_cannot_turn_into_a_swipe_in_the_garden() {
        let mut s = playing();
        s.page = Page::Pause;
        let fonts = crate::ui::Atlas::bake(
            include_bytes!("../assets/ui/DMSerifDisplay-Regular.ttf").to_vec(),
            include_bytes!("../assets/ui/Lato-Bold.ttf").to_vec(),
        )
        .unwrap();
        let overlay = fonts.paint(&s, s.layout.design, None, true);
        let [x, y, w, h] = overlay
            .hits
            .iter()
            .find(|item| item.1 == Action::Back)
            .unwrap()
            .0;
        let mut input = Input {
            overlay,
            ..Input::default()
        };
        let size = s.layout.design.map(|n| (n * 2.) as u32);
        let tap = touch(1, Started, [2. * x + w, 2. * y + h]);
        let action = input.touch(&mut s, size, tap);
        assert_eq!(action, Some(Action::Back));
        s.action(action.unwrap());
        assert_eq!(s.page, Page::Play);
        for pos in [[w, h], [x, y]] {
            input.touch(&mut s, size, touch(1, Moved, pos));
        }
        assert_eq!(s.controls.step(), [0.; 4]);
    }
}
