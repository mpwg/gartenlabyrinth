// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

/// Orbit a blossom in a tilted loop, slowing down over the petals. The tangent
/// sets the heading even at the slow end of the loop, without a sudden turn.
fn flight(root: Vec3, inward: Vec3, time: f32, phase: f32) -> (Vec3, f32) {
    let t = phase + time * (1.36 + 0.23 * phase.sin());
    let (sin, cos) = (t - 0.81 * t.sin()).sin_cos();
    let along = inward.cross(Vec3::Y);
    let lift = 0.32 * (1. - cos) + 0.09 * sin + 0.034 * (phase + time * 8.3).sin();
    let p = root + inward * (0.25 * (1. - cos)) + along * (0.48 * sin) + Vec3::Y * lift;
    let heading = inward * (0.25 * sin) + along * (0.48 * cos);
    (p, heading.x.atan2(-heading.z))
}

pub(super) fn flutter(f: &mut Frame, g: &Game, scene: &Scene, profile: usize) {
    let eye = Vec3::from_slice(&f.camera.eye);
    let range = scene.cell * scene.profiles[profile].detail.min(4) as f32;
    let mut visitors = Vec::new();
    // Each species shares one animated mesh across all its instances.
    // Each mesh has two slightly different flap frequencies that beat
    // against one another, producing alternating bursts and glides.
    for (name, arch) in [("rose_arch", true), ("daisies", false)] {
        for flower in f.groups.get(name).into_iter().flatten() {
            let p = Vec3::from(flower.point);
            if p.distance_squared(eye) > (range + 2.).powi(2) {
                continue;
            }
            let mut r = generator(g.seed as u32 ^ p.x.to_bits().rotate_left(15) ^ p.z.to_bits());
            if arch {
                let [radius, spring, thickness] = scene.planting.arch;
                let [c, s] = flower.rotation;
                let across = Vec3::new(c, 0., s);
                let front = across.cross(Vec3::Y);
                for (side, height) in [(-1., 0.86), (1., 0.41)] {
                    let inward = across * -side;
                    let root = p - inward * (radius - 1.7 * thickness)
                        + front * (thickness * 2.45)
                        + Vec3::Y * (spring * height + 0.11);
                    visitors.push((root, inward, r() * TAU, side < 0., 1.23, flower.biome));
                }
            } else if r() < 0.075 {
                // Use the physical flower location as the seed. Drawing fewer
                // plants on tablets must not move any of the nearby visitors.
                let to_center = (p / scene.cell).round() * scene.cell - p;
                let inward = if to_center.x.abs() > to_center.z.abs() {
                    Vec3::X * to_center.x.signum()
                } else {
                    Vec3::Z * to_center.z.signum()
                };
                if to_center.dot(inward.cross(Vec3::Y)).abs() > scene.cell * 0.26 {
                    continue;
                }
                let root = p + Vec3::Y * (flower.scale * 0.41 + 0.12) + inward * 0.09;
                visitors.push((
                    root,
                    inward,
                    r() * TAU,
                    r() < 0.5,
                    0.78 + r() * 0.36,
                    flower.biome,
                ));
            }
        }
    }
    for (root, inward, phase, blue, size, biome) in visitors {
        let (p, yaw) = flight(root, inward, g.elapsed, phase);
        let d = p.distance(eye);
        let fade = ((d - 0.31) * 2.6).min((range - d) * 0.5).clamp(0., 1.);
        if fade > 0. {
            let model = if blue { "morpho" } else { "emberwing" };
            f.put(model, p, size * fade, yaw, 1., biome as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wing_joints_open_and_close_the_span() {
        let library = topiary::Library::load(|path| {
            std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("assets")
                    .join(path),
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        for name in ["morpho", "emberwing"] {
            let mut min = f32::INFINITY;
            let mut max = 0_f32;
            for frame in 0..15 {
                let mesh = library.mesh(name, frame as f32 / 60.).unwrap();
                let (left, right) = mesh.vertices.iter().fold((0_f32, 0_f32), |(lo, hi), v| {
                    (lo.min(v.position[0]), hi.max(v.position[0]))
                });
                min = min.min(right - left);
                max = max.max(right - left);
            }
            assert!(max - min > 0.1 && max < 0.4, "{name} span {min}..{max}");
        }
    }

    #[test]
    fn visitors_at_the_first_rose_arch_follow_the_same_path_on_tablets() {
        let s = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
        let c = garden::Config::parse(include_bytes!("../../assets/world.json")).unwrap();
        let mut g = Game::new(&c, 1, 7).unwrap();
        let start = Vec3::new(g.x * s.cell, s.eye, g.z * s.cell);
        let nearby = |game: &Game, profile| {
            let f = s.frame(game, 1., profile, 0., 0.);
            ["morpho", "emberwing"].map(|name| {
                f.groups[name]
                    .iter()
                    .map(|i| Vec3::from(i.point))
                    .find(|p| p.distance(start) < 1.75 * s.cell)
                    .unwrap()
            })
        };
        let initial = nearby(&g, 0);
        for profile in 1..3 {
            assert_eq!(initial, nearby(&g, profile));
        }
        g.elapsed += 0.5;
        for (a, b) in initial.into_iter().zip(nearby(&g, 0)) {
            assert!(a.distance(b) > 0.02);
        }
    }
}
