// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::controls::{Layout, Motion};
use garden::{Config, Game, Slot, Store};
mod blend;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Size,
    Saves(usize),
    Confirm(u64),
    Help,
    Play,
    Pause,
    Win,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Go(Page),
    New(usize),
    Load(u64),
    Delete(u64),
    Use,
    Back,
    Sound,
    Fullscreen,
    Quit,
}
#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub enum Cue {
    #[default]
    Quiet,
    Click,
    Step,
    Bell,
    Saw,
    Magic,
    Pickup,
    Unlock,
    Bird,
    Frog,
}
pub struct Session {
    pub page: Page,
    pub slots: Vec<Slot>,
    pub game: Option<Game>,
    pub controls: Motion,
    pub layout: Layout,
    pub config: Config,
    pub store: Store,
    pub message: String,
    pub message_time: f32,
    pub duration: f32,
    pub stride: f32,
    pub surge: f32,
    /// Expected display period and measured interval between render starts.
    /// The latter is zero for the first frame after a clock reset.
    pub frame_budget_ms: f32,
    pub frame_interval_ms: f32,
    visual: Option<blend::Visual>,
    pub sound: bool,
    pub cue: Cue,
    pending: Option<u32>,
    clock: f64,
    autosave: f32,
    next_call: f32,
    pub turn_keys: [bool; 4],
    pub keys: [bool; 4],
}
impl Session {
    pub fn new(layout: Layout, config: Config, store: Store) -> Self {
        Self {
            page: Page::Home,
            slots: vec![],
            game: None,
            controls: Motion::default(),
            layout,
            config,
            store,
            message: String::new(),
            message_time: 0.,
            duration: 0.,
            stride: 0.,
            surge: 0.,
            frame_budget_ms: 1000. / 60.,
            frame_interval_ms: 0.,
            visual: None,
            sound: true,
            cue: Cue::Quiet,
            pending: None,
            clock: 0.,
            autosave: 0.,
            next_call: 0.,
            turn_keys: [false; 4],
            keys: [false; 4],
        }
    }

    pub fn action(&mut self, action: Action) {
        if let Err(e) = self.command(action) {
            self.message = e;
            self.message_time = 7.;
        }
    }
    fn command(&mut self, action: Action) -> Result<(), String> {
        use Page::*;
        self.cue = Cue::Click;
        let next = match action {
            Action::Sound => {
                self.sound = !self.sound;
                return Ok(());
            }
            Action::Use => {
                self.cue = Cue::Quiet;
                if self.page == Play {
                    self.pending = self.game.as_ref().and_then(Game::target).map(|p| p.0)
                }
                return Ok(());
            }
            Action::Back => match self.page {
                Play => Pause,
                Pause => Play,
                Confirm(_) => Saves(0),
                _ => Home,
            },
            Action::Go(p) => p,
            Action::New(size) => {
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| e.to_string())?
                    .as_nanos() as u64;
                let g = Game::new(&self.config, size, seed)?;
                self.store.save(&g)?;
                self.game = Some(g);
                Play
            }
            Action::Load(seed) => {
                let g = self.store.load(seed)?;
                let won = g.won;
                self.game = Some(g);
                if won { Win } else { Play }
            }
            Action::Delete(id) if self.page == Confirm(id) => {
                self.store.delete(id)?;
                Saves(0)
            }
            _ => return Ok(()),
        };
        if next == Play && self.game.is_none() {
            return Ok(());
        }
        if next == Home || matches!(next, Saves(_)) {
            self.slots = self.store.list()?
        }
        self.clear();
        self.message_time = 0.;
        if next == Pause {
            self.save();
        }
        if matches!(next, Home | Size) {
            self.game = None;
            self.surge = 0.;
            self.stride = 0.;
            self.next_call = 0.;
            self.autosave = 0.;
        }
        self.page = next;
        Ok(())
    }
    pub fn clear(&mut self) {
        self.visual = None;
        self.controls = Motion::default();
        self.pending = None;
        self.clock = 0.;
        self.keys.fill(false);
        self.turn_keys.fill(false);
    }
    pub fn save(&mut self) {
        if let Some(g) = &self.game
            && let Err(e) = self.store.save(g)
        {
            self.message = format!("Speichern fehlgeschlagen: {e}");
            self.message_time = 8.;
        }
        self.autosave = 0.;
    }
    pub fn tick(&mut self, dt: f64) {
        self.message_time -= dt as f32;
        if self.page != Page::Play {
            return;
        }
        const H: f64 = 1. / 60.;
        self.clock += dt.clamp(0., 0.12);
        // Keep the fixed simulation authoritative. Only the last two steps are
        // needed, even if a slow frame has to consume several ticks.
        let interpolate = self.frame_budget_ms < 1000. / 60.;
        if !interpolate {
            self.visual = None;
        }
        while self.clock + 1e-10 >= H && self.page == Page::Play {
            self.clock -= H;
            let sample = interpolate && self.clock + 1e-10 < H && self.pending.is_none();
            self.visual = if sample {
                self.game
                    .as_ref()
                    .map(|g| blend::Visual::new(g, self.stride, self.surge))
            } else {
                None
            };
            self.advance(H as f32);
        }
        if let (Some(visual), Some(game)) = (&mut self.visual, &self.game) {
            if visual.game.changes != game.changes {
                // A new maze changes collision and bank geometry immediately.
                self.visual = None;
            } else {
                let alpha = (self.clock / H).clamp(0., 1.) as f32;
                visual.sample(game, self.stride, self.surge, alpha);
            }
        }
    }
    pub fn render_game(&self) -> Option<(&Game, f32, f32)> {
        if let Some(v) = &self.visual {
            Some((&v.game, v.stride, v.surge))
        } else {
            Some((self.game.as_ref()?, self.stride, self.surge))
        }
    }
    fn advance(&mut self, h: f32) {
        let Some(g) = &mut self.game else { return };
        let [forward, right, turn, tilt] = self.controls.step();
        let axis = |a: bool, b: bool| ((a as i8) - (b as i8)) as f32;
        let [l, r, u, d] = self.turn_keys;
        let [w, s, a, b] = self.keys;
        let speed = self.layout.keyboard * h;
        g.yaw = (g.yaw + turn + speed * axis(r, l)).rem_euclid(std::f32::consts::TAU);
        g.pitch =
            (g.pitch + tilt + speed * axis(u, d)).clamp(-self.layout.pitch, self.layout.pitch);
        let changes = g.changes;
        let mut note = None;
        self.autosave += h;
        if let Some(id) = self.pending.take() {
            let kind = g
                .items
                .iter()
                .find(|it| it.id == id)
                .map(|it| it.kind.clone());
            let fuel = g.fuel;
            note = Some(g.interact(id));
            self.cue = if g.won {
                Cue::Unlock
            } else if g.fuel < fuel {
                Cue::Saw
            } else if kind.as_deref() == Some("bell") {
                Cue::Bell
            } else {
                Cue::Pickup
            };
        }
        let (x, z) = (g.x, g.z);
        if let Some(s) = g.step(h, forward + axis(w, s), right + axis(b, a)) {
            note = Some(s)
        }
        let delta = (g.x - x).hypot(g.z - z);
        let old = self.stride;
        self.stride += delta * std::f32::consts::TAU;
        if (self.stride / std::f32::consts::PI).floor() > (old / std::f32::consts::PI).floor()
            && self.cue == Cue::Quiet
        {
            self.cue = Cue::Step
        }
        self.surge = (self.surge - h).max(0.);
        if changes != g.changes {
            self.surge = self.duration;
            self.cue = Cue::Magic
        }
        if self.cue == Cue::Quiet && g.elapsed >= self.next_call {
            self.next_call = g.elapsed + 0.4;
            if let Some((kind, _)) = g
                .items
                .iter()
                .filter(|i| matches!(i.kind.as_str(), "bird" | "frog"))
                .map(|i| (i.kind.as_str(), (i.x - g.x).hypot(i.z - g.z)))
                .filter(|(_, r)| *r < 2.1)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                self.cue = if kind == "bird" { Cue::Bird } else { Cue::Frog };
                self.next_call = g.elapsed + 11.;
            }
        }
        let won = self.game.as_ref().is_some_and(|g| g.won);
        let changed = note.is_some();
        if let Some(text) = note {
            self.message = text;
            self.message_time = 4.2;
        }
        if changed || self.autosave >= 15. || won {
            self.save()
        }
        if won {
            self.clear();
            self.page = Page::Win
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn the_display_tour_rings_the_bell_and_changes_the_maze() {
        for hz in [60., 120.] {
            let mut s = session();
            s.duration = crate::scene::Scene::parse(include_bytes!("../assets/scene.json"))
                .unwrap()
                .swirl
                .duration;
            s.game = Some(s.tour().unwrap());
            s.frame_budget_ms = 1000. / hz as f32;
            s.page = Page::Play;
            for _ in 0..(5. * hz) as u32 {
                s.tour_input();
                s.tick(1. / hz);
            }
            let game = s.game.as_ref().unwrap();
            assert_eq!(game.changes, 1);
            assert!(game.hint().is_some());
            assert!(s.surge > 0.);
        }
    }

    fn session() -> Session {
        let path = std::env::temp_dir().join(format!(
            "garten-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        Session::new(
            Layout::parse(include_bytes!("../assets/ui/layout.json")).unwrap(),
            Config::parse(include_bytes!("../assets/world.json")).unwrap(),
            Store::new(path),
        )
    }
    fn playing() -> Session {
        let mut p = session();
        p.action(Action::Go(Page::Size));
        p.action(Action::New(0));
        p
    }
    #[test]
    fn page_switch_cannot_reuse_world_input() {
        let mut p = playing();
        assert_eq!(p.page, Page::Play);
        p.keys[0] = true;
        p.action(Action::Back);
        p.tick(5.);
        assert_eq!(p.page, Page::Pause);
        assert!(!p.keys[0]);
        assert_eq!(p.game.as_ref().unwrap().elapsed, 0.);
        p.action(Action::Back);
        p.tick(1.0 / 30.);
        assert_eq!(p.page, Page::Play);
        assert!(p.game.as_ref().unwrap().elapsed < 0.05);
    }
    #[test]
    fn new_and_resumed_gardens_stay_independent() {
        let mut p = playing();
        let a = p.game.as_ref().unwrap().seed;
        p.action(Action::Back);
        p.action(Action::Go(Page::Home));
        p.action(Action::Go(Page::Size));
        p.action(Action::New(1));
        p.action(Action::Back);
        p.action(Action::Go(Page::Home));
        p.action(Action::Go(Page::Saves(0)));
        assert_eq!(p.slots.len(), 2);
        p.action(Action::Go(Page::Confirm(a)));
        assert_eq!(p.slots.len(), 2);
        p.action(Action::Delete(a));
        assert_eq!(p.slots.len(), 1);
        let id = p.slots[0].seed;
        p.action(Action::Load(id));
        assert_eq!(p.game.as_ref().unwrap().size, 1);
        assert_ne!(id, a);
    }
    #[test]
    fn nearby_animals_call_only_occasionally() {
        for (kind, cue) in [("bird", Cue::Bird), ("frog", Cue::Frog)] {
            let mut s = session();
            let mut g = Game::new(&s.config, 0, 42).unwrap();
            let i = g.items.iter().find(|it| it.kind == kind).unwrap();
            g.x = i.x;
            g.z = i.z;
            s.page = Page::Play;
            s.game = Some(g);
            let mut calls = 0;
            for _ in 0..120 {
                s.tick(1. / 60.);
                if std::mem::take(&mut s.cue) == cue {
                    calls += 1
                }
            }
            assert_eq!(calls, 1, "{kind}");
        }
    }
    #[test]
    fn motion_is_frame_rate_independent() {
        let mut a = playing();
        let mut b = playing();
        let mut c = playing();
        b.game = a.game.clone();
        c.game = a.game.clone();
        for (s, hz) in [(&mut a, 30), (&mut b, 45), (&mut c, 120)] {
            s.frame_budget_ms = 1000. / hz as f32;
            s.keys[0] = true;
            for _ in 0..hz {
                s.tick(1. / hz as f64)
            }
        }
        assert_eq!(
            serde_json::to_vec(&a.game).unwrap(),
            serde_json::to_vec(&c.game).unwrap()
        );
        let (a, b) = (a.game.unwrap(), b.game.unwrap());
        assert_eq!(a.elapsed, b.elapsed);
        assert_eq!(a.z, b.z);
        assert!((a.elapsed - 1.).abs() < 0.001)
    }
    #[test]
    fn camera_and_time_have_real_half_frames_without_mutating_the_save() {
        let mut p = playing();
        p.frame_budget_ms = 1000. / 120.;
        let g = p.game.as_mut().unwrap();
        g.yaw = std::f32::consts::TAU - 0.01;
        let z = g.z;
        p.controls.turn = 0.02;
        p.keys[0] = true;
        p.surge = 1.;
        p.tick(1. / 60.);
        let state = serde_json::to_vec(&p.game).unwrap();
        p.tick(1. / 120.);
        let (between, stride, surge) = p.render_game().unwrap();
        assert!(between.yaw.sin().abs() < 0.00001);
        assert!((between.elapsed - 1. / 120.).abs() < 0.00001);
        let current = p.game.as_ref().unwrap();
        assert!(between.z < z && between.z > current.z);
        assert!((stride * 2. - p.stride).abs() < 0.00001);
        assert!(surge > p.surge && surge < 1.);
        assert_eq!(serde_json::to_vec(&p.game).unwrap(), state);
        p.action(Action::Back);
        assert_eq!(p.render_game().unwrap().0.z, p.game.as_ref().unwrap().z);
    }

    #[test]
    fn the_fox_turns_and_plants_its_feet_at_intermediate_positions() {
        let mut p = session();
        p.game = Some(Game::new(&p.config, 1, 2).unwrap());
        p.page = Page::Play;
        p.frame_budget_ms = 1000. / 120.;
        let fox = |g: &Game| {
            let i = g.items.iter().find(|i| i.kind == "fox").unwrap();
            (i.x, i.z, i.yaw, i.travel().unwrap().progress)
        };
        let mut steps = 0;
        let mut turns = 0;
        let mut landings = 0;
        p.tick(1. / 120.);
        for _ in 0..360 {
            let (x, z, yaw, progress) = fox(p.game.as_ref().unwrap());
            p.tick(1. / 120.);
            let (nx, nz, nyaw, end) = fox(p.game.as_ref().unwrap());
            p.tick(1. / 120.);
            let (mx, mz, myaw, middle) = fox(p.render_game().unwrap().0);
            assert!((mx - (x + nx) / 2.).abs() < 0.00001);
            assert!((mz - (z + nz) / 2.).abs() < 0.00001);
            if (nyaw - yaw).sin().abs() > 0.0001 {
                assert!(((myaw - yaw) * 2. - (nyaw - yaw)).sin().abs() < 0.00001);
                turns += 1;
            }
            if x != nx || z != nz {
                steps += 1;
                let expected = if end == 0. {
                    landings += 1;
                    (progress + 1.) / 2.
                } else {
                    (progress + end) / 2.
                };
                assert!((middle - expected).abs() < 0.00001);
            }
        }
        assert!(steps > 40 && turns > 0 && landings > 0);
    }

    #[test]
    fn a_reconfigured_maze_is_visible_on_the_same_tick_as_collisions() {
        let mut p = session();
        let mut world = serde_json::to_value(&p.config).unwrap();
        world["change_seconds"] = serde_json::json!([1., 1.]);
        let config = Config::parse(&serde_json::to_vec(&world).unwrap()).unwrap();
        p.game = Some(Game::new(&config, 0, 7).unwrap());
        p.page = Page::Play;
        p.duration = 1.;
        p.frame_budget_ms = 1000. / 120.;
        for _ in 0..130 {
            p.tick(1. / 120.);
            if p.game.as_ref().unwrap().changes > 0 {
                assert!(p.visual.is_none());
                assert_eq!(p.render_game().unwrap().0.changes, 1);
                assert_eq!(p.render_game().unwrap().2, p.duration);
                return;
            }
        }
        panic!("no transformation");
    }
}
#[test]
fn won_game_leaves_no_effects_when_choosing_another_size() {
    let mut s = Session::new(
        Layout::parse(include_bytes!("../assets/ui/layout.json")).unwrap(),
        Config::parse(include_bytes!("../assets/world.json")).unwrap(),
        Store::new(std::env::temp_dir()),
    );
    let mut g = Game::new(&s.config, 0, 9).unwrap();
    g.key = true;
    g.won = true;
    s.game = Some(g);
    s.page = Page::Win;
    s.surge = 1.;
    s.action(Action::Go(Page::Size));
    assert!(s.game.is_none());
    assert_eq!(s.surge, 0.);
}

#[cfg(test)]
mod replay;

#[cfg(target_os = "macos")]
impl Session {
    /// A naturally generated layout with a fox, water and a reachable bell
    /// on the first corridor. Only the time of the transformation is forced.
    pub(crate) fn tour(&self) -> Result<Game, String> {
        let mut world = serde_json::to_value(&self.config).map_err(|e| e.to_string())?;
        world["change_seconds"] = serde_json::json!([4.4, 4.4]);
        let config = Config::parse(&serde_json::to_vec(&world).map_err(|e| e.to_string())?)?;
        let mut game = Game::new(&config, 3, 10889)?;
        game.pitch -= 4_f32.to_radians();
        Ok(game)
    }

    pub(crate) fn tour_input(&mut self) {
        if let Some(g) = &self.game {
            self.keys[0] = (1.5..2.21).contains(&g.elapsed);
            self.turn_keys[1] = g.elapsed > 5.85;
            if (2.24..2.7).contains(&g.elapsed) && g.hint().is_none() {
                self.action(Action::Use);
            }
        }
    }
}
