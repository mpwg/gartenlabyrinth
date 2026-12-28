// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

#[derive(Deserialize)]
pub struct Planting {
    pub hedge_height: f32,
    pub cap_chance: [f32; 4],
    pub tufts: [usize; 3],
    pub canopy: [f32; 4],
    pub arch: [f32; 3],
    pub arch_chance: f32,
    pub entrance_recess: f32,
    pub relief_range: [i32; 3],
    pub crown_width: f32,
    pub bloom_size: [f32; 2],
    pub animal_scales: BTreeMap<String, f32>,
    pub textures: [String; 4],
    pub limits: [u32; 3],
    pub sprays: Vec<Spray>,
}
#[derive(Deserialize)]
pub struct Spray {
    pub name: String,
    pub atlas: [f32; 4],
    pub width: f32,
    pub depth: f32,
    pub lean: f32,
    pub material: u32,
    pub divisions: u32,
}

impl Planting {
    pub fn valid(&self) -> bool {
        self.hedge_height > 0.
            && self.crown_width > 0.
            && self.cap_chance.iter().all(|n| (0.0..=1.0).contains(n))
            && (0.0..0.5).contains(&self.entrance_recess)
            && self.relief_range.iter().all(|d| *d > 0)
            && self.tufts.iter().all(|n| (1..=64).contains(n))
            && self.limits.iter().all(|n| *n > 0)
            && ["fox", "stag", "frog", "bird", "squirrel", "rabbit"]
                .iter()
                .all(|name| {
                    self.animal_scales
                        .get(*name)
                        .is_some_and(|s| s.is_finite() && *s > 0.)
                })
            && self.sprays.iter().all(|s| {
                let [u, v, w, h] = s.atlas;
                !s.name.is_empty()
                    && (1..=12).contains(&s.divisions)
                    && s.width > 0.
                    && w > 0.
                    && h > 0.
                    && u >= 0.
                    && v >= 0.
                    && u + w <= 1.
                    && v + h <= 1.
            })
    }

    pub fn tree(&self, f: &mut Frame, p: Vec3, size: f32, b: usize, r: &mut impl FnMut() -> f32) {
        let yaw = r() * TAU;
        f.put("tree", p, size, yaw, 1., b);
        let [height, spread, radius, top] = self.canopy;
        let lod = f.lod(p + Vec3::Y * height * size, 1.58);
        // Keep consuming the same random samples: hedge orientation is
        // seeded from this stream too. Thin opposite pairs in the distance.
        let mask = [0xff, 0xee, 0x55, 0x11][lod as usize];
        // Intersected, curved boughs around a solid trunk, viewed from either side.
        for k in 0..8 {
            let a = yaw + TAU * k as f32 / 8.;
            let offset = Vec3::new(a.sin() * radius, height + r() * spread, a.cos() * radius);
            let width = size * self.crown_width * (0.78 + 0.38 * r());
            let angle = -a + 0.72 * r();
            let tint = 0.74 + r() * 0.32;
            if mask & (1 << k) != 0 {
                f.put("boughs", p + offset * size, width, angle, tint, b);
            }
        }
        for k in 0..[3, 3, 2, 1][lod as usize] {
            f.put(
                "boughs",
                p + Vec3::Y * top * size,
                self.crown_width * size,
                yaw + k as f32 * TAU / 3.,
                1.,
                b,
            );
        }
    }

    pub fn arch(&self, f: &mut Frame, p: Vec3, yaw: f32, b: usize, r: &mut impl FnMut() -> f32) {
        f.put("rose_arch", p, 1., yaw, 1., b);
        let across = Vec3::new(yaw.cos(), 0., yaw.sin());
        let normal = across.cross(Vec3::Y);
        let [radius, spring, thickness] = self.arch;
        let curve =
            |a: f32| p + across * (a.cos() * radius) + Vec3::Y * (spring + a.sin() * radius);
        // A pendant with two smaller satellites hangs inside the rose canopy.
        // Their pivots stay fixed as the wind catches the lower ends.
        for (x, scale) in [(-0.74, 0.68), (0., 1.02), (0.74, 0.68)] {
            let crown = curve((x / radius).acos());
            f.put(
                "chime",
                crown - Vec3::Y * 0.23 + normal * 0.08,
                scale,
                yaw,
                1.,
                b,
            );
        }
        for side in [-1., 1.] {
            for k in 0..18 {
                let t = (k as f32 + r() * 0.66) / 17.7 * std::f32::consts::PI;
                let foot = curve(t) + normal * (side * thickness);
                let angle = yaw + if side < 0. { std::f32::consts::PI } else { 0. };
                f.put(
                    "sprig",
                    foot,
                    0.42 + r() * 0.27,
                    angle + r() - 0.5,
                    0.94 + r() * 0.19,
                    b,
                );
                if k % 2 == 0 {
                    f.put("laurel", foot, 1.12, angle + r() - 0.5, 0.93, b);
                }
                if (k + 1) % 3 == 0 {
                    f.put(
                        "briar",
                        foot + normal * side * thickness * 0.68,
                        0.78 + r() * 0.44,
                        angle + r() * 0.6 - 0.3,
                        1.,
                        b,
                    );
                }
            }
            for k in 0..6 {
                let base = p + across * radius * side + Vec3::Y * spring * (k as f32 / 6.);
                let toward = yaw + side * 0.83;
                let corner = base + (normal - across * side) * thickness * 0.79;
                f.put("laurel", corner, 0.88 + r() * 0.32, toward, 1., b);
                if k % 3 == 2 {
                    f.put(
                        "briar",
                        corner + (normal - across * side) * thickness * 0.48,
                        0.86 + r() * 0.4,
                        toward,
                        1.,
                        b,
                    );
                }
                f.put(
                    "sprig",
                    base + normal * thickness,
                    0.51 + r() * 0.38,
                    yaw + side * 0.62,
                    1.,
                    b,
                );
            }
        }
        for _ in 0..196 {
            let angle = r() * std::f32::consts::PI;
            let drift = Vec3::new(r() - 0.5, r() - 0.5, r() - 0.5);
            let radial = across * angle.cos() + Vec3::Y * angle.sin();
            let u =
                curve(angle) - radial * thickness * 1.18 + drift * 0.27 + normal * thickness * 1.36;
            f.put(
                "spangle",
                u,
                0.045 + r().powi(4) * 0.14,
                r() * TAU,
                0.7 + r() * 0.3,
                b,
            );
        }
    }
}

struct Edge {
    pos: Vec3,
    outward: Vec3,
    cell: f32,
    biome: usize,
    profile: usize,
    distance: i32,
}
impl Edge {
    fn plant(&self, plant: &Planting, f: &mut Frame, r: &mut impl FnMut() -> f32) {
        let Self {
            pos,
            outward: axis,
            cell,
            biome: b,
            profile,
            distance,
        } = *self;
        let side = axis.cross(Vec3::Y);
        let yaw = axis.x.atan2(-axis.z);
        let face =
            |x: f32, y: f32, inset: f32| pos + side * x + Vec3::Y * y + axis * (cell * 0.5 - inset);
        let height = plant.hedge_height;
        let lod = f.lod(face(0., height * 0.5, 0.12), 0.94);
        let relief = distance <= plant.relief_range[profile] && lod <= 1;
        // Draw a stable subset of each hedge as the distance or the profile changes.
        let mut foliage = generator((r() * 16777216.) as u32);
        let count = (plant.tufts[profile] * [4, 4, 3, 2][lod as usize]).div_ceil(4);
        let golden = 0.618_034;
        let phase = foliage();
        if distance <= 3 && lod < 3 {
            let mut drape = generator((phase * 16777216.) as u32);
            if drape() < 0.49 {
                let center = (drape() - 0.5) * 1.95;
                for i in -2..=2 {
                    let t = i as f32;
                    let size = (1.39 - 0.31 * t.abs()) * (0.66 + drape() * 0.49);
                    f.put(
                        "wisteria",
                        face(
                            center + 0.18 * t,
                            height - 0.03 - 0.28 * drape(),
                            0.27 + drape() * 0.18,
                        ),
                        size,
                        yaw + TAU * drape(),
                        0.93 + 0.15 * drape(),
                        b,
                    );
                }
            }
            // Fine blades overlap the border between gravel, ferns and stones.
            let blades = [22, 10, 15][profile] * [4, 3, 1, 0][lod as usize] / 4;
            for i in 0..blades {
                let along = ((i as f32 * golden + phase).fract() - 0.5) * cell;
                let inset = drape() * 0.36 + 0.43;
                let height = (1.3 - inset) * (0.34 + drape() * 1.14);
                f.put(
                    "sungrass",
                    face(along, 0., inset),
                    height,
                    drape() * TAU,
                    0.85 + drape() * 0.22,
                    b,
                );
            }
        }
        for i in 0..count {
            let along = ((phase + golden * i as f32).fract() - 0.5) * cell;
            let point = face(
                along,
                height - 0.15 + foliage() * 0.32,
                0.03 + foliage() * 0.09,
            );
            f.put(
                "sprig",
                point,
                0.68 + 0.52 * foliage(),
                yaw + 1.9 * foliage() - 0.95,
                0.89 + foliage() * 0.24,
                b,
            );
            if relief && i % 2 == 0 {
                f.put(
                    "laurel",
                    point - axis * 0.12,
                    1.24,
                    yaw + along * 0.44,
                    1.,
                    b,
                );
            }
        }
        if distance > 4 {
            return;
        }
        let mut foliage = generator((r() * 16777216.) as u32);
        for i in 0..count * [4, 3, 2, 1][lod as usize] {
            let along = ((phase + golden * i as f32).fract() - 0.5) * cell;
            let sprig = face(along, foliage() * height, 0.02 + 0.14 * foliage());
            let angle = yaw + 1.84 * foliage() - 0.92;
            let scale = 0.47 + 0.53 * foliage();
            let tint = 0.7 + foliage() * 0.32;
            f.put("sprig", sprig, scale, angle, tint, b);
            if relief && i % 2 == 0 {
                f.put("laurel", sprig - axis * 0.13, scale * 1.52, angle, tint, b);
            }
        }
        let x = (r() - 0.5) * cell * 0.62;
        let h = 0.76 + r() * 1.14;
        let rose = match b {
            0 => true,
            1 => false,
            _ => r() < 0.5,
        };
        let eye = Vec3::from_slice(&f.camera.eye);
        let wave = (f.camera.sky[3] * TAU * 0.5).sin().max(0.);
        for j in 0..(2 + (r() * 3.) as usize) {
            let t = j as f32;
            let spot = face(
                x + 0.38 * (t * 2.7).cos() + 0.13 * r(),
                h - 0.42 + t * 0.37,
                0.22 + 0.09 * r(),
            );
            let [lo, hi] = plant.bloom_size;
            // Let a flower turn gently toward the visitor, without changing
            // the seed stream or the position of its stem between frames.
            let toward = eye - spot;
            let near = enchantment::ease((3.6 - toward.length()) / 2.8);
            let scale = (lo + (hi - lo) * r()) * (1. + 0.14 * near + 0.23 * wave);
            let angle = yaw + r() * 1.6 - 0.8 - near * toward.dot(side).clamp(-1., 1.) * 0.25;
            let tint = (0.9 + r() * 0.22) * (1. + 0.08 * near + 0.22 * wave);
            if relief {
                f.put("laurel", spot + axis * 0.11, scale * 2.15, angle, 0.96, b);
                f.put(
                    if rose { "briar" } else { "lacecap" },
                    spot - axis * 0.106,
                    scale * 2.42,
                    angle,
                    tint,
                    b,
                );
            } else {
                f.put(
                    if rose { "blush" } else { "blue" },
                    spot,
                    scale * if rose { 1. } else { 1.24 },
                    angle,
                    tint,
                    b,
                );
            }
        }
        for i in 0..5 {
            let x = ((i as f32 + r()) / 5. - 0.5) * cell;
            let size = 0.38 + r() * 0.5;
            let foot = face(x, size * 0.38, 0.21 + r() * 0.25);
            f.put(
                "fern",
                foot,
                size,
                yaw + 1.5 * r() - 0.75,
                0.76 + r() * 0.28,
                b,
            );
            if i % 2 == 0 {
                f.put("fern", foot, size * 0.88, yaw + 1.46, 0.85, b);
            }
            if i == 1 || i == 4 {
                f.put(
                    match (relief, rose) {
                        (true, true) => "lacecap",
                        (true, false) => "briar",
                        (false, true) => "blue",
                        (false, false) => "blush",
                    },
                    foot + Vec3::Y * 0.18 + side * 0.09,
                    size * if relief { 1.51 } else { 0.69 },
                    yaw + r() - 0.5,
                    1.08,
                    b,
                );
            }
            if i % 2 == 0 {
                f.put(
                    "daisies",
                    face(x, 0., 0.43 + r() * 0.22),
                    0.66 + r() * 0.6,
                    TAU * r(),
                    1.,
                    b,
                );
            }
        }
        for i in 0..6 {
            let x = ((i as f32 + r() * 0.38) / 6. - 0.5) * cell;
            f.put(
                "mossrock",
                face(x, 0., 0.36 + r() * 0.21),
                0.43 + r() * 0.62,
                r() * TAU,
                0.89 + r() * 0.19,
                b,
            );
        }
        if r() < 0.17 && distance <= 3 {
            f.put("garden_lamp", face(x, 0., 0.44), 1., yaw, 1., b);
        }
        if distance <= 3 && r() < plant.cap_chance[b] {
            let at = face(-x, 0., cell * 0.19);
            f.put("honeycaps", at, 0.87 + r() * 0.43, yaw + r() - 0.5, 1., b);
        }
    }
}
impl Scene {
    // The stream only runs on the north/east banks. Tuck houses into the dry
    // hedges, clear their front steps and keep the walking lane open.
    pub(super) fn furnish_verges(&self, f: &mut Frame, g: &Game, profile: usize) {
        let mut clearings = Vec::new();
        for name in ["saw", "bell", "fuel", "mushroom"] {
            for item in f.groups.get(name).into_iter().flatten() {
                clearings.push((Vec3::from(item.point), 0.66_f32.powi(2)));
            }
        }
        if let Some(bell) = g.items.iter().find(|i| i.kind == "bell") {
            let bud = Vec3::new(bell.x, 0., bell.z) * self.cell + enchantment::BELL_BUD;
            clearings.push((bud, 0.63_f32.powi(2)));
        }
        let mut houses = Vec::new();
        for path in f.groups.get("path").into_iter().flatten() {
            let p = Vec3::from(path.point);
            let [x, _, z] = (p / self.cell).round().to_array().map(|n| n as i32);
            let distance = (x - g.x.round() as i32)
                .abs()
                .max((z - g.z.round() as i32).abs());
            if distance > self.profiles[profile].detail.min(4) || g.tile(x, z) != Tile::Path {
                continue;
            }
            let west = g.tile(x - 1, z) == Tile::Wall;
            let south = g.tile(x, z + 1) == Tile::Wall;
            let entrance = z == g.height as i32 - 3 && west && x % 2 == 1;
            let mut r = generator((x as u32 * 731 + z as u32) ^ g.seed as u32 ^ 0x75ed607a);
            if !(west || south) || (!entrance && r() > 0.083) {
                continue;
            }
            let inward = if west { Vec3::X } else { -Vec3::Z };
            let tangent = inward.cross(Vec3::Y);
            let along = if entrance { 0.39 } else { r() * 1.34 - 0.67 };
            let center = p - inward * (self.cell * 0.5 - 0.44) + tangent * along;
            if clearings
                .iter()
                .any(|&(at, _)| at.distance_squared(center) < 1.32_f32.powi(2))
            {
                continue;
            }
            if f.groups.get("rose_arch").into_iter().flatten().any(|a| {
                let [c, s] = a.rotation;
                let diff = Vec3::from(a.point) - center;
                diff.length_squared() < 4. && diff.dot(Vec3::new(-s, 0., c)).abs() < 0.93
            }) {
                continue;
            }
            let angle = inward.x.atan2(-inward.z) + if entrance { 0.91 } else { r() - 0.5 };
            let scale = if entrance { 1. } else { 0.74 + r() * 0.32 };
            let name = if r() < 0.5 {
                "star_cottage"
            } else {
                "bell_cottage"
            };
            let biome = g.biome(x, z);
            houses.push((name, center, scale, angle, biome));
            clearings.push((center, (0.72 * scale).powi(2)));
            let front = Vec3::new(angle.sin(), 0., -angle.cos());
            clearings.push((center + front * scale * 0.49, (0.49 * scale).powi(2)));
        }
        f.clear_verge(&clearings, 1.48);
        for (name, at, scale, yaw, biome) in houses {
            f.put(name, at, scale, yaw, 1., biome);
            f.put("contact", at, 1.93 * scale, yaw, 0.84, biome);
            if name == "star_cottage" {
                // Top of the leaning chimney in the cottage's local coordinates.
                let chimney =
                    at + glam::Quat::from_rotation_y(-yaw) * Vec3::new(0.274, 1.059, 0.032) * scale;
                let t = g.elapsed + at.z;
                for k in 0..12 {
                    let age = (t * 0.34 + k as f32 / 12.).fract();
                    let drift = Vec3::new(
                        0.18 * age + 0.078 * (t * 2.2 - 9. * age).sin(),
                        1.08,
                        0.1 * (t + age * 7.).sin(),
                    );
                    f.put(
                        "wisp",
                        chimney + drift * age * scale,
                        (0.14 + 0.52 * age) * scale,
                        t + age * 4.,
                        0.3 * (1. - age).powi(2),
                        biome,
                    );
                }
            }
        }
    }

    pub(super) fn borders(
        &self,
        f: &mut Frame,
        g: &Game,
        cell: [i32; 2],
        profile: usize,
        distance: i32,
        seed: u32,
    ) {
        let [x, z] = cell;
        let mut r = generator(seed.rotate_left(13));
        let pos = Vec3::new(x as f32 * self.cell, 0., z as f32 * self.cell);
        let b = g.biome(x, z);
        let mut walls = 0;
        for (index, [dx, dz]) in [[-1, 0], [1, 0], [0, -1], [0, 1]].into_iter().enumerate() {
            if g.tile(x + dx, z + dz) != Tile::Wall {
                continue;
            }
            walls |= 1 << index;
            if distance <= self.profiles[profile].detail {
                Edge {
                    pos,
                    outward: Vec3::new(dx as f32, 0., dz as f32),
                    cell: self.cell,
                    biome: g.biome(x + dx, z + dz),
                    profile,
                    distance,
                }
                .plant(
                    &self.planting,
                    f,
                    &mut generator(seed ^ 0x9e3779b9u32.rotate_left(index as u32 * 7)),
                );
            }
        }
        f.put("path", pos, self.cell, 0., 1., b + walls * 4);
        if distance > self.profiles[profile].detail {
            return;
        }
        if distance <= 4 {
            self.brook.place(f, g, cell, self.cell, seed);
        }
        if g.tile(x, z) == Tile::Path && ((x % 2 == 1 && z % 2 == 0) || (x % 2 == 0 && z % 2 == 1))
        {
            let (dx, dz) = if x % 2 == 1 { (0, 1) } else { (1, 0) };
            let entrance = z == g.height as i32 - 3 && dz == 1;
            if (entrance || r() < self.planting.arch_chance)
                && [-1, 1]
                    .iter()
                    .all(|m| matches!(g.tile(x + dx * m, z + dz * m), Tile::Path | Tile::Cut))
                && walls == if dx == 1 { 12 } else { 3 }
            {
                let center = if entrance {
                    pos - Vec3::Z * self.cell * self.planting.entrance_recess
                } else {
                    pos
                };
                self.planting
                    .arch(f, center, if dx == 1 { FRAC_PI_2 } else { 0. }, b, &mut r);
            }
        }
        if r() < 0.4 || distance < 3 {
            f.put("petals", pos, 0.91, r() * TAU, 1., b);
        }
    }
}

impl Frame {
    /// Keep a gap in the foliage from ground level to the tops of the props.
    pub(super) fn clear_verge(&mut self, clearings: &[(Vec3, f32)], height: f32) {
        for name in [
            "fern",
            "mossrock",
            "sprig",
            "laurel",
            "blush",
            "blue",
            "briar",
            "lacecap",
            "daisies",
            "garden_lamp",
            "honeycaps",
            "grass",
            "sungrass",
            "flowers0",
            "flowers1",
            "flowers2",
            "flowers3",
            "wisteria",
        ] {
            if let Some(plants) = self.groups.get_mut(name) {
                plants.retain(|v| {
                    v.point[1] > height
                        || clearings.iter().all(|&(at, radius2)| {
                            at.distance_squared(Vec3::from(v.point).with_y(0.)) > radius2
                        })
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn border(profile: usize, distance: i32) -> Frame {
        let s = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
        let c = garden::Config::parse(include_bytes!("../../assets/world.json")).unwrap();
        let g = Game::new(&c, 1, 7).unwrap();
        let mut f = Frame::default();
        f.camera.eye = [g.x * s.cell, 1.37, g.z * s.cell, 0.];
        f.camera.quality[0] = 475.;
        for biome in 0..2 {
            let mut k = g.seed as u32;
            Edge {
                pos: Vec3::new(g.x, 0., g.z) * s.cell,
                outward: Vec3::X,
                cell: s.cell,
                biome,
                profile,
                distance,
            }
            .plant(&s.planting, &mut f, &mut || {
                k += 1;
                sample(k)
            });
        }
        f
    }
    #[test]
    fn close_borders_have_sculpted_blossoms_and_leaves() {
        for p in 0..3 {
            let f = border(p, 1);
            for name in ["briar", "lacecap", "laurel"] {
                assert!(f.groups.contains_key(name), "profile {p}: {name} fehlt");
                for part in &f.groups[name] {
                    assert!(part.rotation[1] > 0., "{name} faces into hedge");
                }
            }
        }
    }
    #[test]
    fn approaching_a_border_does_not_move_its_ferns_stones_or_lamps() {
        let near = border(0, 1);
        for f in [border(1, 1), border(2, 1), border(0, 3)] {
            for name in ["fern", "mossrock", "garden_lamp"] {
                let locations = |frame: &Frame| {
                    frame
                        .groups
                        .get(name)
                        .into_iter()
                        .flatten()
                        .map(|v| v.point)
                        .collect::<Vec<_>>()
                };
                assert_eq!(locations(&near), locations(&f), "{name}");
            }
        }
    }
}
#[test]
fn the_brook_follows_a_hedge_and_leaves_the_walking_lane_dry() {
    let scene = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
    let config = garden::Config::parse(include_bytes!("../../assets/world.json")).unwrap();
    for seed in [7, 26, 51, 87] {
        let game = Game::new(&config, 1, seed).unwrap();
        let f = scene.frame(&game, 1., 0, 0., 0.);
        let Some(brooks) = f.groups.get("brook") else {
            panic!("no water in {seed}")
        };
        for brook in brooks {
            let p = Vec3::from(brook.point) / scene.cell;
            let tile = p.round();
            let delta = p - tile;
            assert!(delta.length() > scene.border * 0.5 && delta.length() < scene.border);
            let wall = tile + delta.normalize();
            assert_eq!(
                game.tile(wall.x.round() as i32, wall.z.round() as i32),
                Tile::Wall
            );
            assert_eq!(game.tile(tile.x as i32, tile.z as i32), Tile::Path);
        }
    }
}
#[test]
fn the_roses_clear_the_arched_leaf_canopy() {
    let scene = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
    let mut frame = Frame::default();
    let [_, spring, thickness] = scene.planting.arch;
    scene
        .planting
        .arch(&mut frame, Vec3::ZERO, 0., 0, &mut generator(42));
    for rose in &frame.groups["briar"] {
        if rose.point[1] > spring {
            let outer = rose.point[2].abs() - thickness;
            assert!(outer > thickness * 0.56, "rose overlaps the leaves");
        }
    }
}

#[test]
fn the_entrance_has_a_clear_lane_below_the_pendants_and_beside_the_cottage() {
    let scene = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
    let config = garden::Config::parse(include_bytes!("../../assets/world.json")).unwrap();
    for seed in [1, 2, 7, 19, 87] {
        let garden = Game::new(&config, 1, seed).unwrap();
        let start = Vec3::new(garden.x, 0., garden.z - 1.) * scene.cell;
        for profile in 0..3 {
            let frame = scene.frame(&garden, 1., profile, 0., 0.);
            let mut houses = ["star_cottage", "bell_cottage"]
                .iter()
                .flat_map(|name| frame.groups.get(*name).into_iter().flatten());
            let house = houses
                .find(|i| Vec3::from(i.point).distance(start) < scene.cell * 0.5)
                .unwrap();
            assert!(house.point[0] + 0.53 * house.scale < start.x - 0.55);
            assert!(house.rotation[1] > 0. && house.rotation[0] < 0.);
            assert!(
                frame.groups["chime"]
                    .iter()
                    .all(|i| i.point[1] - 0.68 * i.scale > scene.eye + 0.6)
            );
            assert_eq!(
                frame.groups["chime"].len(),
                3 * frame.groups["rose_arch"].len()
            );
        }
    }
}

#[test]
fn a_missing_or_zero_animal_scale_is_rejected_before_animating() {
    let mut scene = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
    scene.planting.animal_scales.insert("stag".into(), 0.);
    assert!(!scene.planting.valid());
    scene.planting.animal_scales.remove("stag");
    assert!(!scene.planting.valid());
}
