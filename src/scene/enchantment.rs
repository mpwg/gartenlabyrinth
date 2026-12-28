// SPDX-License-Identifier: AGPL-3.0-or-later
//! Encounters on the verge. All anchors remain in world space, including the
//! one on the first path when the player returns there after a transformation.
use super::*;
use glam::Quat;

pub(super) const MODELS: &[&str] = &[
    "dragon_bud",
    "dragon_bracts",
    "dragon_distant",
    "dragon_seedling",
    "heartwood",
    "heartwood_crown",
    "heartwood_face",
    "heartwood_lids",
    "heartwood_distant",
    "sky_island",
    "sky_bloom",
    "sky_water",
    "sky_drop",
    "sky_mist",
    "sky_vines",
];

pub(super) const BELL_BUD: Vec3 = Vec3::new(1., 0., 1.);

pub(super) fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn dragon(f: &mut Frame, g: &Game, at: Vec3, b: usize, entrance: bool, wave: f32) {
    let near = ease(1. - at.distance(Vec3::from_slice(&f.camera.eye)) / 6.);
    let lod = f.lod(at + Vec3::Y * 0.6, 1.16);
    let clock = g.elapsed;
    let bud = if lod < 2 {
        "dragon_bud"
    } else {
        "dragon_seedling"
    };
    let size = 0.95 + 0.08 * near + 0.09 * wave;
    f.put("contact", at, 1.46, 0., 0.75, b);
    f.put(bud, at, size, 0., 1. + 0.15 * wave, b);
    if lod == 0 {
        f.put("dragon_bracts", at, size, near * 0.17 + wave * 0.4, 1.08, b);
    }
    let perch = at + Vec3::Y * (0.455 * size);
    // At the entrance it rests on the bud. At the bell it flies a small loop,
    // lands when the bell rings, then turns toward the gate before take-off.
    let t = g.hint_elapsed().unwrap_or(-1.);
    let landing = ease(t / 1.28) * ease((5.4 - t) / 1.35);
    let fly = if entrance { 0. } else { 1. - landing };
    let phase = clock * 1.91;
    let offset = Vec3::new(
        phase.cos() * 0.27,
        0.59 + 0.11 * (phase * 2.).sin() + 0.032 * (clock * 8.).sin(),
        phase.sin() * 0.23,
    );
    let home = if entrance { -2.15 } else { -2.04 };
    let mut yaw = home + fly * phase.sin() * 0.57;
    if let Some([hx, hz]) = g.hint() {
        let delta = (hx - g.x).atan2(g.z - hz) - home;
        yaw += delta.sin().atan2(delta.cos()) * ease((t - 1.42) / 0.82) * ease((5.5 - t) / 1.28);
    }
    let p = perch + fly * offset;
    let model = match lod {
        0 | 1 => "petal_dragon",
        2 => "dragon_glider",
        _ => "dragon_distant",
    };
    f.put(model, p, 1.15, yaw, 1.08, b);
    if lod < 2 {
        for i in 0..if lod == 0 { 14 } else { 6 } {
            let age = (clock * 0.52 + sample(i + 181)).fract();
            let a = i as f32 * 2.4 + age * 2.;
            let radius = 0.24 + 0.12 * a.cos();
            let drift = Vec3::new(radius * a.sin(), age * 0.52, radius * a.cos());
            f.put(
                "spangle",
                p + drift,
                (age * TAU * 0.5).sin() * 0.16,
                a,
                0.61 + landing * 0.39,
                b,
            );
        }
    }
}

fn guardian(f: &mut Frame, g: &Game, trunk: Vec3, b: usize, landmark: Option<f32>, wave: f32) {
    let eye = Vec3::from_slice(&f.camera.eye);
    let yaw = landmark.unwrap_or(2.78);
    let root = Quat::from_rotation_y(-yaw);
    let lod = f.lod(trunk + Vec3::Y * 1.83, 1.58);
    if landmark.is_none() {
        if lod == 0 {
            f.put("heartwood_crown", trunk, 1., yaw, 1.06, b);
        }
        f.put(
            if lod < 2 {
                "heartwood"
            } else {
                "heartwood_distant"
            },
            trunk,
            1.,
            yaw,
            1.,
            b,
        );
    }
    if lod == 3 {
        return;
    }
    let (offset, size) = if landmark.is_some() {
        (Vec3::new(-0.09, 1.71, -0.135), 1.18)
    } else {
        (Vec3::new(-0.105, 1.97, 0.), 1.)
    };
    let face = trunk + root * offset;
    let attention = ease((8. - face.distance(eye)) / 4.5);
    let blink = ease((0.037 - ((g.elapsed * 0.193 + 0.12).fract() - 0.5).abs()) / 0.024);
    let awake = (attention * (1. - blink)).max(wave);
    f.put("heartwood_face", face, size, yaw, 1.06, b);
    f.put(
        "heartwood_lids",
        face + Vec3::Y * (0.08 + 0.143 * awake) * size,
        size,
        yaw,
        1.,
        b,
    );
    if lod < 2 {
        let arm = trunk + Vec3::Y * if landmark.is_some() { 2.47 } else { 2.21 };
        let beckon = (g.elapsed * 1.66).sin() * attention * 0.089 + wave * 0.45;
        f.put("heartwood_bough", arm, size, yaw + beckon, 1., b);
    }
}

fn island(f: &mut Frame, g: &Game, anchor: Vec3, b: usize, profile: usize, wave: f32) {
    let lod = f.lod(anchor, 1.21);
    let near = ease((7. - anchor.distance(Vec3::from_slice(&f.camera.eye))) / 4.);
    let beat = g.elapsed * 1.14 + anchor.x;
    let yaw = std::f32::consts::PI + 0.21 * (beat * 0.49).sin();
    let at = anchor + Vec3::Y * (0.063 * beat.sin() + 0.58 * wave);
    if lod == 3 {
        f.put("sky_mist", at, 1., yaw, 1., b);
        return;
    }
    let local = |x, y, z| at + Quat::from_rotation_y(-yaw) * Vec3::new(x, y, z);
    let blossom = local(-0.109, 0.038, 0.015);
    f.put("sky_island", at, 1., yaw, 1., b);
    f.put(
        "sky_bloom",
        blossom,
        0.85 + 0.29 * near + 0.23 * wave,
        yaw + beat.sin() * 0.16,
        1.12,
        b,
    );
    f.put("sky_water", local(0., 0.063, -0.312), 1., yaw, 1., b);
    if lod < 2 {
        f.put("sky_vines", at, 1., yaw, 1.06, b);
        f.put("lacecap", local(0.26, 0.124, -0.028), 0.73, yaw, 1., b);
        f.put("daisies", local(0.112, 0.034, -0.16), 0.41, yaw, 1., b);
        f.put("spangle", blossom + Vec3::Y * 0.356, 0.672, beat, 0.71, b);
    }
    // Break the stream into beads. A droplet falls under gravity from
    // the lip and dissipates into spray before it reaches the path.
    let drops = ([49, 25, 32][profile] >> lod).max(5);
    for i in 0..drops {
        let age = (g.elapsed / 0.61 + sample(i + 241)).fract();
        let x = (sample(i + 523) - 0.5) * (0.13 + 0.127 * age);
        let y = 0.06 - 4.905 * (age * 0.61).powi(2);
        let z = -0.342 - 0.276 * age;
        let drop = local(x, y, z);
        let fade = ease(age * 5.) * ease((1. - age) * 3.);
        f.put(
            "sky_drop",
            drop,
            fade * (0.73 + 0.63 * sample(i + 911)),
            yaw,
            1.,
            b,
        );
        if lod == 0 && i % 5 == 0 {
            f.put("wisp", drop, 0.28 + 0.29 * age, beat, fade * 0.13, b);
        }
    }
}

pub(super) fn enchant(f: &mut Frame, g: &Game, scene: &Scene, profile: usize, surge: f32) {
    let eye = Vec3::from_slice(&f.camera.eye);
    let wave = (surge * TAU * 0.5).sin().max(0.);
    let [x, z] = g.start();
    let start = Vec3::new(x, 0., z - 1.) * scene.cell;
    if start.distance(eye) < f.camera.sun[3] && g.tile(x as i32, z as i32 - 1) == Tile::Path {
        let b = g.biome(x as i32, z as i32 - 1);
        let tree = start + Vec3::new(-1.35, 0., -0.46);
        let bud = start + Vec3::new(1.03, 0., 0.81);
        let perch = start + Vec3::new(1.03, 0., 0.031);
        f.clear_verge(
            &[
                (tree, 0.77_f32.powi(2)),
                (bud, 0.63_f32.powi(2)),
                (perch, 0.66_f32.powi(2)),
            ],
            2.44,
        );
        guardian(f, g, tree, b, None, wave);
        dragon(f, g, bud, b, true, wave);
        island(f, g, perch + Vec3::Y * 2.24, b, profile, wave);
    }
    for item in g
        .items
        .iter()
        .filter(|i| matches!(i.kind.as_str(), "bell" | "oak" | "fountain" | "gate"))
    {
        let p = Vec3::new(item.x, 0., item.z) * scene.cell;
        if p.distance(eye) >= f.camera.sun[3] {
            continue;
        }
        let b = g.biome(item.x as i32, item.z as i32);
        match item.kind.as_str() {
            "bell" => {
                // A corner leaves all four approaches and the interaction clear.
                dragon(f, g, p + BELL_BUD, b, false, wave);
                island(f, g, p + Vec3::new(-1., 2.85, 0.), b, profile, wave);
            }
            "oak" => guardian(f, g, p, b, Some(item.yaw), wave),
            "fountain" => island(f, g, p + Vec3::Y * 3.93, b, profile, wave),
            _ => island(f, g, p + Vec3::new(1.27, 3.8, 0.), b, profile, wave),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Scene, Game) {
        let scene = Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
        let config = garden::Config::parse(include_bytes!("../../assets/world.json")).unwrap();
        (scene, Game::new(&config, 1, 1).unwrap())
    }

    #[test]
    fn entrance_flanks_the_guide_and_the_island_rises_with_the_garden() {
        let (s, g) = setup();
        let middle = g.x * s.cell;
        for profile in 0..3 {
            let quiet = s.frame(&g, 1.6, profile, 0., 0.);
            let surge = s.frame(&g, 1.6, profile, 0., 0.5);
            assert!(quiet.groups["heartwood"][0].point[0] < middle - 1.);
            assert!(quiet.groups["petal_dragon"][0].point[0] > middle + 0.9);
            assert!(
                surge.groups["sky_island"][0].point[1]
                    > quiet.groups["sky_island"][0].point[1] + 0.5
            );
            assert!(surge.groups["sky_bloom"][0].scale > quiet.groups["sky_bloom"][0].scale);
            assert_ne!(
                surge.groups["heartwood_bough"][0].rotation,
                quiet.groups["heartwood_bough"][0].rotation
            );
        }
    }

    #[test]
    fn bell_dragon_lands_on_its_own_bud_then_takes_off() {
        let (s, mut g) = setup();
        let bell = g.items.iter().find(|i| i.kind == "bell").unwrap();
        let id = bell.id;
        let at = Vec3::new(bell.x, 0., bell.z) * s.cell + BELL_BUD;
        [g.x, g.z] = bell.position();
        let height = |g: &Game| {
            let f = s.frame(g, 1.6, 0, 0., 0.);
            f.groups["petal_dragon"]
                .iter()
                .find(|i| Vec3::from(i.point).with_y(0.).distance(at) < 0.4)
                .unwrap()
                .point[1]
        };
        assert!(height(&g) > 0.88);
        g.interact(id);
        for _ in 0..120 {
            g.step(1. / 60., 0., 0.);
        }
        assert!((0.42..0.49).contains(&height(&g)));
        for _ in 0..240 {
            g.step(1. / 60., 0., 0.);
        }
        assert!(height(&g) > 0.88 && g.hint().is_some());
    }

    #[test]
    fn four_distances_reduce_dragon_geometry_without_moving_the_perch() {
        let (_, g) = setup();
        let mut previous = usize::MAX;
        let library = topiary::Library::load(|path| {
            std::fs::read(format!("assets/{path}")).map_err(|e| e.to_string())
        })
        .unwrap();
        for d in [2., 5., 12., 32.] {
            let mut f = Frame::default();
            f.camera.eye = [0., 1.4, d, 0.];
            f.camera.quality[0] = 550.;
            dragon(&mut f, &g, Vec3::ZERO, 0, true, 0.);
            let mut triangles = 0;
            for (name, instances) in &f.groups {
                if let Some(mesh) = library.mesh(name, 0.) {
                    triangles += mesh.indices.len() / 3;
                    assert_eq!(instances[0].point[0], 0.);
                    assert_eq!(instances[0].point[2], 0.);
                }
            }
            assert!(
                triangles > 0 && triangles < previous,
                "{d} m, {triangles} triangles"
            );
            previous = triangles;
        }
    }
}
