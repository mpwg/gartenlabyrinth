// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

/// The tile map has already changed. Shed the foliage sideways rather than
/// animating a solid wall in a corridor through which the player can walk.
pub(super) fn bloom(f: &mut Frame, g: &Game, s: &Scene, surge: f32) {
    if surge <= 0. {
        return;
    }
    let origin = Vec3::new(g.bloom.origin[0], 0., g.bloom.origin[1]) * s.cell;
    let eye = Vec3::from_slice(&f.camera.eye);
    let wave = (1. - surge) * 22.;
    f.camera.wave[2] = wave;
    f.camera.wave[3] = (surge * 5.).min(1.);
    for &[x, z] in &g.bloom.links {
        let at = Vec3::new(x as f32, 0., z as f32) * s.cell;
        if at.distance_squared(eye) > 14. * 14. {
            continue;
        }
        let u = (wave - origin.distance(at) + 1.4) / 6.;
        if !(0.0..1.0).contains(&u) {
            continue;
        }
        let opening = g.tile(x, z) == Tile::Path;
        let axis = if x % 2 == 0 { Vec3::Z } else { Vec3::X };
        let b = g.biome(x, z);
        let mut rand = generator(x as u32 * 631 + z as u32);
        for i in 0..28 {
            let sign = if i % 2 == 0 { 1. } else { -1. };
            let t = TAU * rand() + u * 3.;
            let rise = u * (3.3 + rand());
            let drift = if opening {
                0.24 + u * 1.1
            } else {
                1.25 + 0.12 * t.cos()
            };
            let p = at
                + axis * (sign * drift)
                + axis.cross(Vec3::Y) * (rand() - 0.5) * 2.8
                + Vec3::Y * (0.05 + rise + rand() * 0.92);
            let scale = (std::f32::consts::PI * u).sin();
            f.put("windpetal", p, (1. + rand() * 1.7) * scale, t, 1.15, b);
            if i % 3 == 0 {
                f.put("spangle", p, 0.44 * scale, t, 0.8, b);
            }
        }
    }
}
