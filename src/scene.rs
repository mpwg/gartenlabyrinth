// SPDX-License-Identifier: AGPL-3.0-or-later
use bytemuck::{Pod, Zeroable};
use garden::Game;
mod bloom;
pub mod brook;
mod butterflies;
mod detail;
mod enchantment;
mod gait;
pub(crate) use detail::Detail;
pub mod planting;
use glam::{
    Vec3,
    camera::rh::{proj::directx, view},
};
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Deserialize)]
pub struct Scene {
    pub version: u8,
    pub unit: String,
    pub planting: planting::Planting,
    pub brook: brook::Brook,
    pub cell: f32,
    pub eye: f32,
    pub fov: f32,
    pub near: f32,
    pub sun: [f32; 3],
    pub lights: BTreeMap<String, [f32; 4]>,
    pub sky: [[f32; 3]; 4],
    pub haze: [[f32; 3]; 4],
    pub profiles: [Quality; 3],
    pub walking: [f32; 2],
    pub border: f32,
    pub flowers: usize,
    pub pebbles: usize,
    pub pebble_scale: [f32; 2],
    pub motes: usize,
    pub rare_chance: f32,
    pub tree_chance: f32,
    pub path: [[f32; 3]; 4],
    pub animations: Vec<String>,
    pub biomes: [String; 4],
    pub aura: BTreeMap<String, f32>,
    pub swirl: Swirl,
    pub dirt: [f32; 3],
    pub blade: [f32; 3],
    pub clipping: f32,
}
#[derive(Deserialize)]
pub struct Swirl {
    pub radius: f32,
    pub height: f32,
    pub count: usize,
    pub duration: f32,
    pub size: f32,
}
#[derive(Deserialize, Clone, Copy)]
pub struct Quality {
    pub scale: f32,
    pub range: i32,
    pub detail: i32,
    pub shadow: u32,
    pub light_span: f32,
    pub samples: u32,
    pub fps: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Instance {
    pub point: [f32; 3],
    pub scale: f32,
    pub rotation: [f32; 2],
    pub tint: f32,
    pub biome: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Camera {
    pub vp: [[f32; 4]; 4],
    pub inv: [[f32; 4]; 4],
    pub light: [[f32; 4]; 4],
    pub eye: [f32; 4],
    pub sun: [f32; 4],
    pub sky: [f32; 4],
    pub haze: [f32; 4],
    pub dirt: [f32; 4],
    pub blade: [f32; 4],
    pub lamps: [[f32; 4]; 6],
    pub quality: [f32; 4],
    pub wave: [f32; 4],
    pub wakes: [[f32; 4]; 4],
}
#[derive(Default)]
pub struct Frame {
    pub camera: Camera,
    pub detail: Detail,
    pub levels: BTreeMap<String, Vec<(u8, f32)>>,
    pub groups: BTreeMap<String, Vec<Instance>>,
    pub(crate) poses: BTreeMap<String, Vec<gait::Pose>>,
}

use garden::Tile;
use std::f32::consts::{FRAC_PI_2, TAU};
fn sample(mut key: u32) -> f32 {
    key ^= key >> 16;
    key = key.wrapping_mul(0x7feb352d);
    key ^= key >> 15;
    key = key.wrapping_mul(0x846ca68b);
    (key >> 8) as f32 / 16777216.
}
fn generator(mut key: u32) -> impl FnMut() -> f32 {
    move || {
        key = key.wrapping_add(0x9e3779b9);
        sample(key)
    }
}
impl Frame {
    fn put(&mut self, model: &str, at: Vec3, size: f32, yaw: f32, tint: f32, biome: usize) {
        let instances = if let Some(batch) = self.groups.get_mut(model) {
            batch
        } else {
            self.groups.entry(model.into()).or_default()
        };
        instances.push(Instance {
            point: at.to_array(),
            scale: size,
            rotation: [yaw.cos(), yaw.sin()],
            tint,
            biome: biome as f32,
        })
    }
}
impl Scene {
    pub fn check_models(&self, names: &[String]) -> Result<(), String> {
        for id in self
            .animations
            .iter()
            .chain(self.aura.keys())
            .chain(self.lights.keys())
            .chain(self.planting.animal_scales.keys())
            .map(String::as_str)
            .chain(enchantment::MODELS.iter().copied())
            .chain([
                "briar",
                "lacecap",
                "laurel",
                "rose_arch",
                "daisies",
                "mossrock",
                "giant_cap",
                "garden_lamp",
                "honeycaps",
                "petals",
                "spore",
                "grass",
                "pebble",
                "tree",
                "sungrass",
                "wisteria",
                "windpetal",
            ])
        {
            if !names.iter().any(|name| name == id) {
                return Err(format!("scene.json: Modell {id} fehlt im Katalog"));
            }
        }
        for id in [
            "sprig", "blush", "blue", "fern", "boughs", "contact", "spangle", "wisp",
        ] {
            if !self.planting.sprays.iter().any(|s| s.name == id) {
                return Err(format!("scene.json: Oberfläche {id} fehlt"));
            }
        }
        Ok(())
    }

    fn atmosphere(&self, g: &Game, surge: f32) -> ([f32; 4], [f32; 4]) {
        let x = g.x.floor() as i32;
        let z = g.z.floor() as i32;
        let blend = |values: [glam::Vec4; 4]| {
            let row = |z| values[g.biome(x, z)].lerp(values[g.biome(x + 1, z)], g.x.fract());
            row(z).lerp(row(z + 1), g.z.fract()).to_array()
        };
        let sky = self.sky.map(|rgb| Vec3::from(rgb).extend(surge));
        let haze =
            std::array::from_fn(|i| Vec3::from(self.haze[i]).extend(if i == 3 { 1. } else { 0. }));
        (blend(sky), blend(haze))
    }

    pub fn parse(b: &[u8]) -> Result<Self, String> {
        let s: Self = serde_json::from_slice(b).map_err(|e| format!("scene.json: {e}"))?;
        if s.unit != "m"
            || !s.planting.valid()
            || !s.brook.valid(s.cell)
            || s.version != 1
            || s.near <= 0.
            || s.cell <= 0.
            || s.eye <= 0.
            || s.biomes.iter().any(String::is_empty)
            || !(0.0..=1.0).contains(&s.rare_chance)
            || s.swirl.duration <= 0.
            || s.profiles
                .iter()
                .any(|q| !matches!(q.samples, 1 | 4) || q.shadow == 0)
            || !(30.0..130.).contains(&s.fov)
            || s.sun[1] <= 0.
            || s.lights.values().any(|light| light[3] <= 0.)
            || s.profiles.iter().any(|q| {
                q.range < 2 || q.scale <= 0. || q.samples == 0 || q.fps == 0 || q.light_span <= 0.
            })
        {
            return Err("scene.json: Kamera, Licht, Grafikprofil oder Einheiten ungültig".into());
        }
        Ok(s)
    }
    #[cfg(test)]
    pub fn frame(&self, g: &Game, aspect: f32, profile: usize, stride: f32, surge: f32) -> Frame {
        let mut detail = Detail::default();
        detail.begin(g.seed, 800, profile, 0.);
        self.compose(g, aspect, profile, stride, surge, detail)
    }
    pub fn compose(
        &self,
        g: &Game,
        aspect: f32,
        profile: usize,
        stride: f32,
        surge: f32,
        detail: Detail,
    ) -> Frame {
        let mut f = Frame {
            detail,
            ..Default::default()
        };
        let q = self.profiles[profile];
        let center = Vec3::new(g.x * self.cell, 0., g.z * self.cell);
        let [lift, sway] = self.walking;
        let right = Vec3::new(g.yaw.cos(), 0., g.yaw.sin());
        let eye = center
            + Vec3::Y * (self.eye + lift * stride.sin().powi(2))
            + right * (stride.sin() * lift * sway);
        let dir = Vec3::new(
            g.yaw.sin() * g.pitch.cos(),
            g.pitch.sin(),
            -g.yaw.cos() * g.pitch.cos(),
        );
        let view = view::look_to_mat4(eye, dir, Vec3::Y);
        let far = self.cell * q.range as f32;
        let vp = directx::perspective(self.fov.to_radians(), aspect, self.near, far) * view;
        let span = q.light_span;
        let sun = Vec3::from(self.sun).normalize();
        let focus = eye + dir * (span * 0.2);
        let light = directx::orthographic(
            -span * 0.5,
            span * 0.5,
            -span * 0.5,
            span * 0.5,
            self.near,
            span * 3.,
        ) * view::look_at_mat4(focus + sun * span, focus, Vec3::Y);
        let (px, pz) = (g.x.round() as i32, g.z.round() as i32);
        let biome = g.biome(px, pz);
        let (sky, haze) = self.atmosphere(g, surge);
        f.camera = Camera {
            vp: vp.to_cols_array_2d(),
            inv: vp.inverse().to_cols_array_2d(),
            light: light.to_cols_array_2d(),
            eye: eye.extend(g.elapsed).to_array(),
            sun: sun.extend(far).to_array(),
            sky,
            haze,
            dirt: Vec3::from(self.dirt).extend(self.cell).to_array(),
            quality: [
                f.detail.height * 0.5 / (0.5 * self.fov.to_radians()).tan(),
                f.detail.pressure,
                -100.,
                -100.,
            ],
            wave: [
                g.bloom.origin[0] * self.cell,
                g.bloom.origin[1] * self.cell,
                0.,
                0.,
            ],
            blade: Vec3::from(self.blade).extend(self.clipping).to_array(),
            ..Default::default()
        };
        if f.detail.pressure > 0. {
            f.prioritize(g, self, surge);
        }
        let open = |x, z| matches!(g.tile(x, z), Tile::Path | Tile::Cut);
        let radius = q.range;
        for z in (pz - radius).max(0)..=(pz + radius).min(g.height as i32 - 1) {
            for x in (px - radius).max(0)..=(px + radius).min(g.width as i32 - 1) {
                let distance = (x - px).abs().max((z - pz).abs());
                let pos = Vec3::new(x as f32 * self.cell, 0., z as f32 * self.cell);
                if distance > q.detail
                    && ((pos - eye).dot(dir) < -self.cell || pos.distance(eye) > far + self.cell)
                {
                    continue;
                }
                let b = g.biome(x, z);
                let key = (x as u32 * 397 + z as u32) ^ g.seed as u32;
                let mut r = generator(key);
                let tint = 0.88 + r() * 0.22;
                let tile = g.tile(x, z);
                if g.won && z == 0 && g.items.iter().any(|i| i.kind == "gate" && i.x == x as f32) {
                    for step in 0..radius {
                        let lane = pos - Vec3::Z * self.cell * (step as f32);
                        f.put("path", lane, self.cell, 0., 1., b);
                        for sign in [-1., 1.] {
                            f.put(
                                "tree",
                                lane + Vec3::X * self.cell * sign,
                                1.,
                                r() * TAU,
                                tint,
                                b,
                            );
                            f.put(
                                "path",
                                lane + Vec3::X * self.cell * sign,
                                self.cell,
                                0.,
                                1.,
                                b,
                            );
                        }
                    }
                    continue;
                }
                if tile == Tile::Wall {
                    if b == 3 && r() < 0.68 {
                        f.put("giant_cap", pos, 0.91 + r() * 0.43, r() * TAU, tint, b);
                    } else if r() < self.tree_chance {
                        self.planting
                            .tree(&mut f, pos, 0.87 + r() * 0.45, b, &mut r);
                    }
                    if [(-1, 0), (1, 0), (0, 1), (0, -1)]
                        .iter()
                        .any(|(i, j)| open(x + i, z + j))
                    {
                        f.put(
                            &format!("hedge{b}"),
                            pos,
                            1.,
                            FRAC_PI_2 * (r() * 4.).floor(),
                            tint,
                            b,
                        );
                    }
                    continue;
                }
                self.borders(&mut f, g, [x, z], profile, distance, key);
                if matches!(tile, Tile::Weak | Tile::Cut) {
                    let angle = if open(x - 1, z) && open(x + 1, z) {
                        FRAC_PI_2
                    } else {
                        0.
                    };
                    f.put(
                        if tile == Tile::Weak { "weak" } else { "cut" },
                        pos,
                        1.,
                        angle,
                        1.,
                        b,
                    );
                }
                if distance > q.detail {
                    continue;
                }
                for (i, j) in [(-1, 0), (1, 0), (0, 1), (0, -1)] {
                    if g.tile(x + i, z + j) != Tile::Wall {
                        continue;
                    }
                    let axis = Vec3::new(i as f32, 0., j as f32);
                    let tangent = axis.cross(Vec3::Y);
                    for k in 0..self.flowers {
                        let delta = (k as f32 + r()) / self.flowers as f32 - 0.5;
                        let foot = pos
                            + (axis * (self.border + r() * 0.042) + tangent * delta) * self.cell;
                        if r() < 0.75 {
                            f.put(
                                &format!("flowers{b}"),
                                foot,
                                0.32 + 0.34 * r(),
                                r() * TAU,
                                tint,
                                b,
                            )
                        }
                        f.put(
                            "grass",
                            foot - tangent * 0.23,
                            0.38 + r() * 0.32,
                            r() * TAU,
                            tint,
                            b,
                        );
                    }
                }
                for _ in 0..self.motes {
                    let a = &self.swirl;
                    let turn = r() * TAU + g.elapsed * 0.57;
                    let phase = (r() + g.elapsed * 0.087).fract();
                    let offset = Vec3::new(
                        (r() - 0.5) * self.cell + turn.cos() * 0.22,
                        phase * a.height,
                        (r() - 0.5) * self.cell + turn.sin() * 0.22,
                    );
                    f.put(
                        "spore",
                        pos + offset,
                        a.size
                            * 0.29
                            * (phase * TAU * 0.5).sin()
                            * eye.distance(pos + offset).min(1.),
                        turn,
                        1.,
                        b,
                    );
                }
                if distance <= 3 {
                    // A separate sequence keeps the stones fixed as the wind changes.
                    let mut wind = generator(key.rotate_left(9));
                    for _ in 0..4 {
                        let age = (wind() + g.elapsed * (0.117 + 0.073 * wind())).fract();
                        let swirl = wind() * TAU + age * 11.;
                        let offset = Vec3::new(
                            (wind() - 0.5) * 2.12 + 0.28 * swirl.sin() + 0.67 * (age - 0.5),
                            (1. - age) * 3.15 + 0.08 * (swirl * 2.1).cos(),
                            (wind() - 0.5) * 2.26 + 0.27 * swirl.cos(),
                        );
                        let p = pos + offset;
                        let fade = (age.min(1. - age) * 8.).min(1.)
                            * (p.distance(eye) - 0.25).clamp(0., 1.);
                        f.put("windpetal", p, (0.73 + wind() * 0.72) * fade, swirl, 1., b);
                    }
                }
                for _ in 0..self.pebbles {
                    let offset = Vec3::new(r() - 0.5, 0., r() - 0.5) * self.cell;
                    f.put(
                        "pebble",
                        pos + offset,
                        self.pebble_scale[0] + r() * (self.pebble_scale[1] - self.pebble_scale[0]),
                        r() * TAU,
                        tint,
                        b,
                    )
                }
            }
        }
        // The visitor keeps the same identity and path as its guide across every change.
        let visitor = if sample(g.seed as u32 ^ 0x5be5309a) < self.rare_chance {
            g.items
                .iter()
                .find(|i| matches!(i.kind.as_str(), "fox" | "squirrel" | "rabbit"))
                .map(|i| i.id)
        } else {
            None
        };
        let chime = g.hint_elapsed().filter(|&t| t < 1.84).and_then(|time| {
            g.items
                .iter()
                .find(|i| i.kind == "bell")
                .map(|bell| (time, bell.position()))
        });
        let mut closest = 8_f32.powi(2);
        for i in &g.items {
            let [x, z] = i.position();
            let location = Vec3::new(x * self.cell, 0., z * self.cell);
            if location.distance(eye) > far + self.cell {
                continue;
            }
            let b = g.biome(i.x.round() as i32, i.z.round() as i32);
            let yaw = match i.kind.as_str() {
                "key" => g.elapsed,
                "bell" | "saw" | "mushroom" => std::f32::consts::FRAC_PI_4,
                _ => i.yaw,
            };
            let name = if Some(i.id) == visitor {
                "stag"
            } else if g.won && i.kind == "gate" {
                "open_gate"
            } else {
                &i.kind
            };
            let size = match name {
                "bell" | "saw" => 0.79,
                "mushroom" => 0.87,
                _ => self.planting.animal_scales.get(name).copied().unwrap_or(1.),
            };
            if let Some(travel) = i.travel() {
                let distance = location.distance_squared(eye);
                if distance < closest {
                    closest = distance;
                    f.camera.quality[2] = location.x;
                    f.camera.quality[3] = location.z;
                }
                let level = f.animal_detail(i.id, name, location);
                f.levels.entry(name.into()).or_default().push(level);
                let mut pose = gait::Pose::new(name, i, travel, g.elapsed, self.cell / size);
                if let Some((time, [bx, bz])) = chime {
                    pose.hear_bell(time, (i.x - bx).hypot(i.z - bz));
                }
                pose.place(&mut f, name, location, size, b);
                continue;
            }
            f.put(name, location, size, yaw, 1., b);
            if matches!(name, "saw" | "bell" | "fuel" | "mushroom") {
                f.put("contact", location, 1.52 * size, yaw, 0.68, b);
            }
            if matches!(name, "oak" | "willow") {
                for k in 0..15 {
                    let a = k as f32 * 2.4;
                    let [h, s, r, t] = self.planting.canopy;
                    let point = Vec3::new(
                        r * a.sin(),
                        if k >= 11 { t } else { h + a.cos() * s * 0.54 },
                        r * a.cos(),
                    );
                    f.put(
                        "boughs",
                        location + point,
                        self.planting.crown_width,
                        -a,
                        1.,
                        b,
                    );
                }
            }
            if let Some(h) = self.aura.get(&i.kind) {
                let a = &self.swirl;
                for k in 0..12u32 {
                    let phase = (g.elapsed * 0.35 + sample(k + 1)).fract();
                    let turn = g.elapsed + sample(k + 17) * TAU;
                    let offset = Vec3::new(turn.sin(), phase * a.height * 0.35, turn.cos()) * 0.45;
                    f.put(
                        "spore",
                        location + (offset + Vec3::Y * *h) * size,
                        a.size * (phase * TAU * 0.5).sin(),
                        turn,
                        1.,
                        b,
                    )
                }
            }
        }
        if surge > 0. {
            let a = &self.swirl;
            // Thin the same seeded sequence, leaving the light front and the
            // petals on changed links visible even in a crowded scene.
            let count = (a.count as f32 * (1. - 0.45 * f.detail.pressure)).round() as u32;
            for k in 0..count {
                let theta = sample(k) * TAU + g.elapsed;
                let p = Vec3::new(
                    theta.cos() * a.radius,
                    (sample(k + 256) + g.elapsed * 0.4).fract() * a.height,
                    theta.sin() * a.radius,
                );
                f.put(
                    "spore",
                    center + p,
                    a.size * (0.5 + sample(k + 123)) * surge,
                    theta,
                    1.,
                    biome,
                )
            }
        }
        if stride > 0. && stride.sin().abs() < 0.17 {
            f.touch_water(center);
        }
        f.wakes();
        bloom::bloom(&mut f, g, self, surge);
        self.brook.fords(&mut f, g, self.cell);
        self.furnish_verges(&mut f, g, profile);
        enchantment::enchant(&mut f, g, self, profile, surge);
        butterflies::flutter(&mut f, g, self, profile);
        self.illuminate(&mut f, eye);
        f
    }

    fn illuminate(&self, f: &mut Frame, eye: Vec3) {
        let mut sources = Vec::new();
        for (name, &[x, y, z, reach]) in &self.lights {
            for i in f.groups.get(name).into_iter().flatten() {
                let [c, s] = i.rotation;
                let origin =
                    Vec3::from(i.point) + Vec3::new(x * c - z * s, y, z * c + x * s) * i.scale;
                sources.push((origin.distance_squared(eye), origin, reach * i.scale));
            }
        }
        sources.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (slot, &(_, at, radius)) in f.camera.lamps.iter_mut().zip(&sources) {
            *slot = at.extend(radius).to_array();
        }
        for (_, at, radius) in sources {
            // Let the glow clear the lamp glass while keeping the depth test against hedges.
            let surface = at + (eye - at).normalize_or_zero() * (radius * 0.12);
            f.put("spangle", surface, radius * 0.86, 0., 0.265, 0);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample(size: usize) -> (Scene, Game) {
        let s = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
        let c = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
        (s, Game::new(&c, size, 7).unwrap())
    }
    #[test]
    fn moving_the_eye_does_not_move_the_path() {
        let (mut s, g) = sample(0);
        let a = s.frame(&g, 1., 0, 0., 0.);
        s.eye *= 2.;
        let b = s.frame(&g, 1., 0, 0., 0.);
        assert_ne!(a.camera.vp, b.camera.vp);
        assert_eq!(a.groups["path"][0].point, b.groups["path"][0].point);
    }
    #[test]
    fn near_tiles_are_rendered_for_either_profile() {
        let (s, g) = sample(3);
        for p in 0..s.profiles.len() {
            let f = s.frame(&g, 1., p, 0., 0.);
            assert!(f.groups.get("path").is_some_and(|group| {
                group
                    .iter()
                    .any(|i| i.point[0] == g.x * s.cell && i.point[2] == g.z * s.cell)
            }));
            assert!(f.groups["path"].len() < g.width * g.height / 2);
            assert!(f.groups.keys().any(|s| s.starts_with("hedge")));
        }
    }
    #[test]
    fn wandeln_adds_visible_spores() {
        let (s, g) = sample(0);
        let n = |amount| {
            s.frame(&g, 1., 1, 0., amount)
                .groups
                .get("spore")
                .map_or(0, Vec::len)
        };
        assert!(n(0.7) > n(0.));
    }
    #[test]
    fn rejects_negative_view_depth() {
        let mut raw: serde_json::Value =
            serde_json::from_slice(include_bytes!("../assets/scene.json")).unwrap();
        raw["near"] = (-1).into();
        assert!(Scene::parse(&serde_json::to_vec(&raw).unwrap()).is_err())
    }
}
#[cfg(test)]
mod discoveries {
    use super::*;
    fn scene() -> Scene {
        Scene::parse(include_bytes!("../assets/scene.json")).unwrap()
    }
    #[test]
    fn rare_visitors_are_seeded_but_uncommon() {
        let c = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
        let s = scene();
        let mut count = 0;
        for seed in 0..128 {
            let g = Game::new(&c, 0, seed).unwrap();
            let a = s.frame(&g, 1., 0, 0., 0.);
            let b = s.frame(&g, 1., 0, 0., 1.);
            assert_eq!(a.groups.contains_key("stag"), b.groups.contains_key("stag"));
            count += a.groups.contains_key("stag") as usize;
        }
        assert!((1..16).contains(&count), "{count} Begegnungen");
    }
    #[test]
    fn pollen_drifts_even_far_from_pickups() {
        let c = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
        let mut g = Game::new(&c, 0, 7).unwrap();
        g.items.clear();
        let s = scene();
        let before = s.frame(&g, 1., 0, 0., 0.);
        g.step(0.1, 0., 0.);
        let after = s.frame(&g, 1., 0, 0., 0.);
        assert!(before.groups.contains_key("spore"));
        assert_ne!(
            before.groups["spore"][0].point,
            after.groups["spore"][0].point
        );
    }
}
#[test]
fn finishing_a_garden_removes_the_locked_gate_and_opens_the_view() {
    let c = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
    let mut g = Game::new(&c, 0, 9).unwrap();
    let gate = g.items.iter().find(|i| i.kind == "gate").unwrap();
    g.x = gate.x;
    g.z = gate.z;
    let s = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    assert!(s.frame(&g, 1., 0, 0., 0.).groups.contains_key("gate"));
    g.won = true;
    let f = s.frame(&g, 1., 0, 0., 0.);
    assert!(!f.groups.contains_key("gate"));
    assert!(f.groups.contains_key("open_gate"));
    let lib = topiary::Library::load(|path| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(path),
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    let arch = lib.mesh("open_gate", 0.).unwrap();
    assert!(
        arch.vertices
            .iter()
            .all(|v| v.position[1] > s.eye || v.position[0].abs() > s.cell * 0.18)
    );
}

#[test]
fn unknown_animated_model_is_reported_at_load_time() {
    let mut raw: serde_json::Value =
        serde_json::from_slice(include_bytes!("../assets/scene.json")).unwrap();
    raw["animations"][0] = "missing_animal".into();
    let scene = Scene::parse(&serde_json::to_vec(&raw).unwrap()).unwrap();
    let lib = topiary::Library::load(|path| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(path),
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    let problem = scene.check_models(&lib.names()).unwrap_err();
    assert!(problem.contains("scene.json") && problem.contains("missing_animal"));
}

#[test]
fn the_way_in_is_framed_by_flowers_and_the_arch_follows_a_clear_path() {
    let c = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
    let scene = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    for seed in [2, 7, 23, 42, 102] {
        let game = Game::new(&c, 1, seed).unwrap();
        for profile in 0..3 {
            let frame = scene.frame(&game, 1., profile, 0., 0.);
            for name in [
                "rose_arch",
                "sprig",
                "blush",
                "blue",
                "fern",
                "mossrock",
                "petals",
                "spangle",
            ] {
                assert!(frame.groups.contains_key(name), "seed {seed}: {name} fehlt");
            }
            for arch in &frame.groups["rose_arch"] {
                let [x, _, z] = arch.point.map(|d| (d / scene.cell).round() as i32);
                assert_eq!(game.tile(x, z), Tile::Path);
                let [dx, dz] = if arch.rotation[0].abs() < 0.5 {
                    [1, 0]
                } else {
                    [0, 1]
                };
                for sign in [-1, 1] {
                    assert!(matches!(
                        game.tile(x + sign * dx, z + sign * dz),
                        Tile::Path | Tile::Cut
                    ));
                }
            }
        }
    }
}

#[test]
fn all_seasons_have_a_blue_summer_sky_and_warm_light() {
    let scene = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    for [red, green, blue] in scene.sky {
        assert!(blue > green && green > red && blue > 0.8);
    }
}

#[test]
fn lamps_follow_scaled_and_rotated_geometry_and_prioritize_nearby_light() {
    let s = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    let mut f = Frame::default();
    let scale = s.cell / s.eye;
    let eye = Vec3::Y * s.eye;
    let mut last = Vec3::ZERO;
    for k in (1..=12).rev() {
        last = eye + Vec3::X * (k as f32 * s.cell);
        f.put("garden_lamp", last, scale, FRAC_PI_2, 1., 0);
    }
    s.illuminate(&mut f, eye);
    let [x, y, z, reach] = s.lights["garden_lamp"];
    let lit = Vec3::from_slice(&f.camera.lamps[0]);
    assert!(lit.abs_diff_eq(last + Vec3::new(-z, y, x) * scale, 0.0001));
    assert_eq!(f.camera.lamps[0][3], reach * scale);
    assert!(
        f.camera
            .lamps
            .windows(2)
            .all(|pair| pair[0][0] < pair[1][0])
    );
}
#[test]
fn honeycaps_grow_in_the_verge_and_light_the_garden() {
    let s = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    let c = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
    let g = Game::new(&c, 1, 26).unwrap();
    for p in 0..3 {
        let f = s.frame(&g, 1., p, 0., 0.);
        assert!(f.groups.contains_key("honeycaps"));
        for cap in &f.groups["honeycaps"] {
            let at = Vec3::from(cap.point) / s.cell;
            let gap = (at - at.round()).abs().max_element();
            assert!(gap >= s.border * 0.6 && gap < 0.5);
        }
        assert!(f.camera.lamps[0][3] > 0.);
    }
}

#[test]
fn the_sky_blends_across_two_garden_regions() {
    let c = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
    let mut g = Game::new(&c, 1, 7).unwrap();
    let s = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    let z = g.z as i32;
    let x = (1..g.width as i32 - 1)
        .find(|&x| g.biome(x, z) != g.biome(x + 1, z))
        .unwrap();
    let left = Vec3::from(s.sky[g.biome(x, z)]);
    let right = Vec3::from(s.sky[g.biome(x + 1, z)]);
    g.x = x as f32 + 0.5;
    let view = s.frame(&g, 1., 1, 0., 0.);
    assert!(Vec3::from_slice(&view.camera.sky).abs_diff_eq(left.lerp(right, 0.5), 0.0001));
}

#[test]
fn planting_models_are_checked_before_the_first_frame() {
    let s = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    let library = topiary::Library::load(|path| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(path),
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    let mut names = library.names();
    names.retain(|n| n != "briar");
    assert!(
        s.check_models(&names)
            .is_err_and(|message| message.contains("briar"))
    );
}

#[test]
fn the_pickup_prompt_and_model_share_a_position_off_the_guides_path() {
    let scene = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    let config = garden::Config::parse(include_bytes!("../assets/world.json")).unwrap();
    let mut g = Game::new(&config, 1, 2).unwrap();
    for name in ["saw", "bell", "fuel", "mushroom"] {
        let item = g.items.iter().find(|i| i.kind == name).unwrap();
        let [x, z] = item.position();
        assert!((x - item.x).abs() >= 0.2 && (z - item.z).abs() >= 0.2);
        g.x = x;
        g.z = z;
        assert_eq!(g.target().map(|t| t.0), Some(item.id));
        let f = scene.frame(&g, 1., 0, 0., 0.);
        assert!(
            f.groups[name]
                .iter()
                .any(|i| i.point == [x * scene.cell, 0., z * scene.cell])
        );
    }
}
