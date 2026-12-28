// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

#[derive(Deserialize)]
pub struct Planting {
    pub hedge_height: f32,
    pub tufts: [usize; 3],
    pub canopy: [f32; 4],
    pub arch: [f32; 3],
    pub arch_chance: f32,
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
            && self.tufts.iter().all(|n| (1..=64).contains(n))
            && self.limits.iter().all(|n| *n > 0)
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
        // Intersected, curved boughs around a solid trunk, viewed from either side.
        for k in 0..8 {
            let a = yaw + TAU * k as f32 / 8.;
            let offset = Vec3::new(a.sin() * radius, height + r() * spread, a.cos() * radius);
            f.put(
                "boughs",
                p + offset * size,
                size * self.crown_width * (0.78 + 0.38 * r()),
                -a + 0.72 * r(),
                0.74 + r() * 0.32,
                b,
            );
        }
        for k in 0..3 {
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
                if (k + 1) % 5 == 0 {
                    f.put(
                        "blush",
                        foot + normal * side * 0.15,
                        0.32 + r() * 0.18,
                        angle + r() * 0.6 - 0.3,
                        1.,
                        b,
                    );
                }
            }
            for k in 0..6 {
                let base = p + across * radius * side + Vec3::Y * spring * (k as f32 / 6.);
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
        for _ in 0..75 {
            let angle = r() * std::f32::consts::PI;
            let drift = Vec3::new(r() - 0.5, r() - 0.5, r() - 0.5);
            let u = curve(angle) - Vec3::Y * thickness + drift * 0.38 + normal * thickness;
            f.put(
                "spangle",
                u,
                0.035 + r().powi(3) * 0.15,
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
        let count = plant.tufts[profile];
        for i in 0..count {
            let along = ((i as f32 + r()) / count as f32 - 0.5) * cell;
            let point = face(along, height - 0.15 + r() * 0.32, 0.03 + r() * 0.09);
            f.put(
                "sprig",
                point,
                0.68 + 0.52 * r(),
                yaw + 1.9 * r() - 0.95,
                0.89 + r() * 0.24,
                b,
            );
        }
        if distance > 4 {
            return;
        }
        let count = count * if distance <= 2 { 4 } else { 2 };
        for i in 0..count {
            let u = (i as f32 + r()) / count as f32;
            let along = (u - 0.5) * cell;
            let h = r() * height;
            let sprig = face(along, h, 0.02 + 0.14 * r());
            f.put(
                "sprig",
                sprig,
                0.47 + 0.53 * r(),
                yaw + 1.84 * r() - 0.92,
                0.7 + r() * 0.32,
                b,
            );
        }
        let x = (r() - 0.5) * cell * 0.62;
        let h = 0.76 + r() * 1.14;
        let rose = match b {
            0 => true,
            1 => false,
            _ => r() < 0.5,
        };
        for j in 0..(2 + (r() * 3.) as usize) {
            let t = j as f32;
            let spot = face(
                x + 0.38 * (t * 2.7).cos() + 0.13 * r(),
                h - 0.42 + t * 0.37,
                0.22 + 0.09 * r(),
            );
            let [lo, hi] = plant.bloom_size;
            f.put(
                if rose { "blush" } else { "blue" },
                spot,
                (lo + (hi - lo) * r()) * if rose { 1. } else { 1.24 },
                yaw + r() * 1.6 - 0.8,
                0.9 + r() * 0.22,
                b,
            );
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
                    if rose { "blue" } else { "blush" },
                    foot + Vec3::Y * 0.18 + side * 0.09,
                    size * 0.69,
                    yaw + r() - 0.5,
                    1.08,
                    b,
                );
            }
            if distance < 3 && i % 2 == 0 {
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
    }
}
impl Scene {
    pub(super) fn borders(
        &self,
        f: &mut Frame,
        g: &Game,
        cell: [i32; 2],
        profile: usize,
        distance: i32,
        r: &mut impl FnMut() -> f32,
    ) {
        let [x, z] = cell;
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
                .plant(&self.planting, f, r);
            }
        }
        f.put("path", pos, self.cell, 0., 1., b + walls * 4);
        if distance > self.profiles[profile].detail {
            return;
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
                self.planting
                    .arch(f, pos, if dx == 1 { FRAC_PI_2 } else { 0. }, b, r);
            }
        }
        if distance < 3 || r() < 0.4 {
            f.put("petals", pos, 0.91, r() * TAU, 1., b);
        }
    }
}
