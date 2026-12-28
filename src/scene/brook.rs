// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

#[derive(Deserialize)]
pub struct Brook {
    offset: f32,
    half_width: f32,
    meander: f32,
    surface: f32,
    chance: f32,
    pub segments: u32,
    pub strips: u32,
    stones: usize,
}

impl Brook {
    /// A shallow basin on a walkable tile catches reflections of guides
    /// approaching down the centre. Do not retain it if the link closes.
    pub(super) fn fords(&self, f: &mut Frame, g: &Game, cell: f32) {
        let [sx, sz] = g.start();
        let start = (sx as i32, sz as i32 - 1);
        let eye = Vec3::from_slice(&f.camera.eye);
        let mut pools = Vec::new();
        for path in f.groups.get("path").into_iter().flatten() {
            let p = Vec3::from(path.point);
            let x = (p.x / cell).round() as i32;
            let z = (p.z / cell).round() as i32;
            if p.distance(eye) > 16. || g.tile(x, z) != Tile::Path {
                continue;
            }
            let entrance = (x, z) == start;
            if !entrance
                && (self.bank(g, x, z).is_none()
                    || sample((x as u32 * 419 + z as u32) ^ g.seed as u32) > 0.16)
            {
                continue;
            }
            let at = if entrance {
                p + Vec3::new(0.055, 0., 1.26)
            } else {
                p
            };
            pools.push((at, entrance, g.biome(x, z)));
        }
        for (p, entrance, b) in pools {
            let size = if entrance { 0.72 } else { 0.78 };
            f.put("ford", p, size, 0., 1., b);
            for k in 0..11 {
                let t = TAU * (k as f32 / 11. + 0.03);
                let pt = p + Vec3::new(0.96 * t.cos(), 0., 1.16 * t.sin()) * size;
                if t.cos().abs() > 0.69 {
                    f.put("pebble", pt, 0.27 + 0.12 * t.cos(), t, 1., b);
                }
            }
        }
    }

    pub fn valid(&self, cell: f32) -> bool {
        self.surface > 0.
            && self.half_width > 0.
            && self.meander >= 0.
            && self.offset + self.half_width * 1.14 + self.meander < cell * 0.5
            && self.offset - self.half_width * 1.14 - self.meander > cell * 0.16
            && (0.0..=1.0).contains(&self.chance)
            && (8..=128).contains(&self.segments)
            && (2..=32).contains(&self.strips)
            && (1..=64).contains(&self.stones)
    }

    // One period per tile, so positions and tangents agree at both ends.
    pub fn cross_section(&self, u: f32, v: f32, cell: f32) -> Vec3 {
        let a = u * TAU;
        let bend = self.meander * (0.72 * a.sin() + 0.28 * (a * 2.).sin());
        let width = self.half_width * (1. - 0.14 * (a * 3.).sin());
        Vec3::new(
            (u - 0.5) * cell,
            self.surface * (1. - 0.24 * v * v),
            bend + v * width,
        )
    }

    // Branches always run beside a continuous wall. Adjacent runs can only
    // meet at an open junction so the middle of the lane stays clear.
    fn bank(&self, g: &Game, x: i32, z: i32) -> Option<(i32, i32)> {
        if g.tile(x, z) != Tile::Path {
            return None;
        }
        let along = |dx, dz| g.tile(x + dx, z + dz) == Tile::Wall;
        let chance = |k: u32| sample(k ^ g.seed as u32) < self.chance;
        let start_column = (g.height as i32 - z <= 4) && z > 0 && x % 2 == 1;
        if x % 2 == 1 && along(1, 0) && (start_column || chance(x as u32 * 797)) {
            Some((1, 0))
        } else if z % 2 == 1 && along(0, -1) && chance(z as u32 * 541) {
            Some((0, -1))
        } else {
            None
        }
    }

    pub(super) fn place(&self, f: &mut Frame, g: &Game, tile: [i32; 2], cell: f32, seed: u32) {
        let [x, z] = tile;
        let Some((dx, dz)) = self.bank(g, x, z) else {
            return;
        };
        let axis = Vec3::new(dx as f32, 0., dz as f32);
        let tangent = Vec3::Y.cross(axis);
        let pos = Vec3::new(x as f32, 0., z as f32) * cell + axis * self.offset;
        let b = g.biome(x, z);
        let mut r = generator(seed.rotate_left(21));
        let yaw = (-axis.x).atan2(axis.z);
        let mut flags = 0;
        for (i, sign) in [-1, 1].into_iter().enumerate() {
            if self.bank(g, x + sign * dz, z - sign * dx) != Some((dx, dz)) {
                flags |= 1 << i;
                for k in [-1., 0., 1.] {
                    let p = pos
                        + tangent * (sign as f32 * (cell * 0.5 - self.half_width * 0.49))
                        + axis * (self.half_width * k);
                    f.put("mossrock", p, 0.65 + 0.29 * r(), TAU * r(), 0.95, b);
                }
            }
        }
        f.put("brook", pos, 1., yaw, 1., b + flags * 4);
        for bank in [-1., 1.] {
            for i in 0..self.stones {
                let t = (i as f32 + 0.17 + 0.68 * r()) / self.stones as f32;
                let local = self.cross_section(t, bank * (1.15 + 0.14 * r()), cell);
                let foot = pos + tangent * local.x + axis * local.z;
                let moss = r() < 0.34;
                let scale = if moss {
                    0.35 + r() * 0.43
                } else {
                    0.38 + 0.49 * r()
                };
                f.put(
                    if moss { "mossrock" } else { "pebble" },
                    foot,
                    scale,
                    TAU * r(),
                    0.9 + r() * 0.32,
                    b,
                );
                f.put("contact", foot, scale * 0.94, yaw, 0.78, b);
            }
        }
    }
}

#[test]
fn the_water_meets_at_tile_seams_and_curves_around_the_stones() {
    let scene = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
    let at = |u, v| scene.brook.cross_section(u, v, scene.cell);
    for v in [-1., 0., 1.] {
        assert!(at(1., v).abs_diff_eq(at(0., v) + Vec3::X * scene.cell, 0.00001));
        assert_ne!(at(0.25, v).z, at(0.75, v).z);
    }
    assert!(at(0., 0.).y > at(0., 1.).y && at(0., 1.).y > 0.);
}
