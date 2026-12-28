// SPDX-License-Identifier: AGPL-3.0-or-later
//! Model-space movement. The simulation owns the route. One cycle covers a
//! fixed distance, so slowing down never drags a planted paw along the path.
use super::{Frame, Vec3, sample};
use garden::{Item, Travel};
use glam::{Mat3, Quat};
use std::f32::consts::{PI, TAU};
use topiary::{Library, Vertex};

#[derive(Clone, Copy, PartialEq)]
enum Gait {
    Trot,
    Bound,
    Fly,
}

#[derive(Clone, Copy)]
pub(crate) struct Pose {
    gait: Gait,
    clock: f32,
    travel: Travel,
    yaw: f32,
    cycles: f32,
    length: f32,
    // Fraction of a leap spent airborne, parabola height, and body pitch.
    air: f32,
    arc: f32,
    pitch: f32,
    crouch: f32,
    offset: Vec3,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn transform(vertices: &mut [Vertex], pivot: Vec3, matrix: Mat3) {
    let normals = matrix.inverse().transpose();
    for v in vertices {
        v.position = (pivot + matrix * (Vec3::from(v.position) - pivot)).into();
        v.normal = (normals * Vec3::from(v.normal)).normalize().into();
    }
}

impl Pose {
    pub(super) fn new(name: &str, item: &Item, travel: Travel, clock: f32, tile: f32) -> Self {
        let (gait, cycles, height, pitch) = match name {
            "stag" => (Gait::Trot, 2., 0., 0.),
            "fox" => (Gait::Trot, 3., 0., 0.),
            "rabbit" => (Gait::Bound, 3., 0.16, 0.31),
            "squirrel" => (Gait::Bound, 4., 0.103, 0.26),
            "frog" => (Gait::Bound, 2., 0.26, 0.47),
            _ => (Gait::Fly, 1., 0.41, 0.24),
        };
        let length = tile / cycles;
        let phase = (travel.progress * cycles).fract();
        let clock = clock + sample(item.id.wrapping_mul(1871)) * 6.;
        let mut pose = Self {
            gait,
            clock,
            travel,
            yaw: item.yaw,
            cycles,
            length,
            air: 0.,
            arc: 0.,
            pitch: 0.,
            crouch: 0.,
            offset: Vec3::ZERO,
        };
        if gait == Gait::Trot {
            let beat = phase * TAU;
            let turn = travel.turn.abs();
            // The body settles under load between diagonal pairs of feet.
            pose.offset.y = -0.019 * (beat.sin().powi(2) + turn * (item.yaw * 6.).sin().powi(2));
            pose.offset.x = 0.012 * beat.sin();
        } else if travel.turn != 0. {
            let lift = (item.yaw * 2.).sin().powi(2) * travel.turn.abs();
            pose.arc = 0.27 * lift;
            pose.offset.y = 0.062 * lift;
            pose.pitch = -0.14 * lift;
            pose.air = lift * 0.15;
        } else {
            // Compress on the spot, push off, land and absorb the impact.
            // Correct the linear simulation position during ground contact.
            let wait = if gait == Gait::Fly { 0.04 } else { 0.105 };
            let air = ((phase - wait) / (1. - 2. * wait)).clamp(0., 1.);
            let arc = 4. * air * (1. - air);
            let loading = (phase.min(1. - phase) / (wait * 2.)).min(1.);
            pose.air = air;
            pose.arc = arc;
            pose.crouch = (loading * PI).sin() * 0.13;
            pose.pitch = pitch * (TAU * air).sin();
            pose.offset.z = (phase - air) * length;
            pose.offset.y = height * arc;
        }
        pose
    }

    pub(super) fn place(self, f: &mut Frame, name: &str, at: Vec3, scale: f32, biome: usize) {
        let yaw = self.yaw;
        let world = |local: Vec3| at + Quat::from_rotation_y(-yaw) * (local * scale);
        let ground = world(self.offset.with_y(0.));
        let shadow = if self.gait == Gait::Trot { 1.19 } else { 0.83 };
        f.put(
            "contact",
            ground,
            shadow * scale * (1. + 0.26 * self.arc),
            yaw,
            0.69 - 0.48 * self.arc,
            biome,
        );
        if self.gait == Gait::Trot {
            let joints = if name == "fox" {
                [[0.059, 0.28, -0.13], [0.07, 0.28, 0.149]]
            } else {
                [[0.058, 0.495, -0.169], [0.059, 0.495, 0.181]]
            };
            for [x, y, z] in joints {
                for side in [-x, x] {
                    let hip = Vec3::new(side, y, z);
                    let paw = hip.with_y(0.) + self.foot(hip) + self.offset;
                    let shade = (0.63 - paw.y * 6.).max(0.);
                    if shade > 0. {
                        f.put(
                            "contact",
                            world(paw.with_y(0.) - Vec3::Z * 0.016),
                            scale * 0.31,
                            yaw,
                            shade,
                            biome,
                        );
                    }
                }
            }
        }
        f.put(name, world(self.offset), scale, yaw, 1., biome);
        f.poses.entry(name.into()).or_default().push(self);
    }

    // Stance is a constant world position. During swing interpolate between
    // successive footprints. The first and last half-strides meet the rest pose.
    fn foot(&self, hip: Vec3) -> Vec3 {
        let flip = (hip.x * hip.z).is_sign_positive();
        let stagger = if flip { 0.5 } else { 0. };
        let distance = self.travel.progress * self.cycles;
        let anchor = (distance - stagger).floor() + stagger;
        let start = (anchor + 0.25).max(0.);
        let end = (anchor + 0.75).min(self.cycles);
        let u = ((distance - start) / (end - start).max(0.001)).clamp(0., 1.);
        let from = anchor.max(0.);
        let to = (anchor + 1.).min(self.cycles);
        let stride = (from + (to - from) * smooth(u)) * self.length;
        let lift = (PI * u).sin().powi(2) * (to - from).sqrt();
        let angle = self.yaw * 6. + TAU * stagger;
        let turning = self.travel.turn.abs();
        let rest = hip.with_y(0.);
        let step = Quat::from_rotation_y(0.21 * angle.cos() * turning) * rest - rest;
        let up = hip.y * (0.32 * lift + 0.21 * turning * angle.sin().max(0.));
        step + Vec3::new(0., up, distance * self.length - stride) - self.offset
    }

    pub(crate) fn moving(&self) -> bool {
        self.travel.progress > 0. || self.travel.turn != 0.
    }

    fn leg(&self, hip: Vec3, vertices: &mut [Vertex]) {
        let delta = self.foot(hip);
        // Keep the sole flat. Blend the shank into the shoulder and fold the
        // knee towards the chest as the foot leaves the ground.
        let bend = -hip.z.signum() * delta.y * 0.67;
        for v in vertices {
            let p = Vec3::from(v.position);
            let t = ((hip.y - p.y) / (hip.y * 0.81)).clamp(0., 1.);
            let knee = 4. * t * (1. - t);
            v.position = (p + delta * t + Vec3::Z * knee * bend).into();
            if t > 0. && t < 1. {
                let mut n = Vec3::from(v.normal);
                n.y += (delta.x * n.x + (delta.z + 4. * (1. - 2. * t) * bend) * n.z)
                    / (hip.y * 0.81 - delta.y);
                v.normal = n.normalize().into();
            }
        }
    }

    pub(crate) fn vertices(&self, lib: &Library, name: &str) -> Vec<Vertex> {
        let flight = self.gait == Gait::Fly;
        let phase = self.travel.progress * self.cycles * TAU;
        let air = self.arc;
        let beat = phase.sin();
        let clock = self.clock;
        let turning = self.travel.turn;
        let mut vertices = lib
            .pose(name, clock, |bone, at, vertices| {
                let side = at.x.signum();
                let mut tilt = |r: Quat| transform(vertices, at, Mat3::from_quat(r));
                match bone {
                    "leg" => self.leg(at, vertices),
                    "eye" => {
                        let blink = ((clock * 0.29).fract() - 0.5).abs() * 34.;
                        if blink < 1. {
                            transform(
                                vertices,
                                at,
                                Mat3::from_diagonal(Vec3::new(
                                    1.,
                                    0.055 + 0.945 * smooth(blink),
                                    1.,
                                )),
                            );
                        }
                    }
                    "head" => tilt(
                        Quat::from_rotation_y(-0.25 * turning)
                            * Quat::from_rotation_x(-0.55 * self.pitch + 0.066 * beat - 0.09 * air),
                    ),
                    "ear" => tilt(Quat::from_rotation_x(air * 0.66 + 0.11 * beat)),
                    "tail" => tilt(
                        Quat::from_rotation_x(0.18 * beat + 0.23 * air)
                            * Quat::from_rotation_y(0.44 * turning + 0.14 * beat),
                    ),
                    "wing" => {
                        let spread = smooth(air * 4.);
                        let flap = (self.air * TAU * 6.).sin();
                        tilt(
                            Quat::from_rotation_z(side * spread * (0.26 + flap * 0.89))
                                * Quat::from_rotation_y(side * spread * 1.12),
                        );
                    }
                    "claw" | "haunch" | "arm" => {
                        let (h, angle) = match bone {
                            "arm" if name == "rabbit" => (0.18, 0.94 * air),
                            "arm" => (0.12, (0.26 - 0.8 * beat) * air),
                            "claw" => (0.072, -1.17 * air),
                            _ => (0.104, -(0.91 + 0.78 * beat) * air),
                        };
                        let z = match (bone, name) {
                            ("arm", _) => -0.085,
                            ("haunch", "squirrel" | "rabbit") => -0.031,
                            _ => 0.038,
                        };
                        let anchor = Vec3::new(at.x, h, z);
                        transform(vertices, anchor, Mat3::from_rotation_x(angle));
                    }
                    _ => {}
                }
            })
            .expect("validated animal");
        // Breathing scales around the ground, leaving the feet planted.
        let breath = 0.013 * (clock * 3.8).sin();
        let scale = Vec3::new(1. + self.crouch * 0.31, 1. + breath - self.crouch, 1.);
        let pivot = if flight { 0.145 } else { 0.18 };
        transform(&mut vertices, Vec3::ZERO, Mat3::from_diagonal(scale));
        if self.pitch != 0. {
            transform(
                &mut vertices,
                Vec3::Y * pivot,
                Mat3::from_rotation_x(self.pitch),
            );
        }
        vertices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game() -> garden::Game {
        let c = garden::Config::parse(include_bytes!("../../assets/world.json")).unwrap();
        garden::Game::new(&c, 1, 1).unwrap()
    }
    fn guide(g: &garden::Game) -> &Item {
        g.items.iter().find(|i| i.travel().is_some()).unwrap()
    }
    fn library() -> Library {
        Library::load(|path| std::fs::read(format!("assets/{path}")).map_err(|e| e.to_string()))
            .unwrap()
    }
    #[test]
    fn planted_diagonal_stays_in_world_space_while_the_other_swings() {
        let g = game();
        let tile = 3.2 / 1.48;
        let hip = Vec3::new(-0.059, 0.28, -0.13);
        let point = |progress, hip| {
            let pose = Pose::new("fox", guide(&g), Travel { progress, turn: 0. }, 0., tile);
            pose.foot(hip) + pose.offset - Vec3::Z * progress * tile
        };
        let start = point(0.13, hip);
        for p in [0.14, 0.16, 0.18, 0.20] {
            assert!(point(p, hip).abs_diff_eq(start, 0.00001));
            assert!(point(p, -hip.with_y(-hip.y)).abs_diff_eq(start, 0.00001));
            assert!(point(p, hip.with_x(-hip.x)).y > 0.04);
        }
    }
    #[test]
    fn ground_contact_and_landings_use_the_actual_posed_mesh() {
        let g = game();
        let lib = library();
        let scene = super::super::Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
        for (name, scale) in scene.planting.animal_scales {
            let mut max_height = 0_f32;
            for step in 0..=60 {
                let progress = step as f32 / 60.;
                let pose = Pose::new(
                    &name,
                    guide(&g),
                    Travel { progress, turn: 0. },
                    progress,
                    scene.cell / scale,
                );
                let verts = pose.vertices(&lib, &name);
                let low = verts
                    .iter()
                    .map(|v| v.position[1])
                    .fold(f32::INFINITY, f32::min)
                    + pose.offset.y;
                max_height = max_height.max(low);
                assert!(
                    verts.iter().all(|v| Vec3::from(v.normal).is_normalized()
                        && Vec3::from(v.position).is_finite())
                );
                assert!(low > -0.014, "{name} sank at {step}: {low}");
                if pose.arc == 0. {
                    assert!(low.abs() < 0.008, "{name} floated at {step}: {low}");
                }
            }
            if !matches!(name.as_str(), "stag" | "fox") {
                assert!(max_height > 0.05, "{name} did not jump");
            }
        }
    }
}
