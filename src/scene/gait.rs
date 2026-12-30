// SPDX-License-Identifier: AGPL-3.0-or-later
//! Model-space movement. The simulation owns the route. One cycle covers a
//! fixed distance, so slowing down never drags a planted paw along the path.
use super::{Frame, Vec3, sample};
use garden::{Item, Travel};
use glam::{Mat3, Quat};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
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
    glance: f32,
    listen: f32,
    sniff: f32,
    fox: bool,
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

// Offset from the moving hip and lift, in cycles. Interpolate only during
// swing. The first and last half-strides meet the relaxed stance.
fn step(distance: f32, cycles: f32, stagger: f32) -> (f32, f32) {
    let anchor = (distance - stagger).floor() + stagger;
    let start = (anchor + 0.25).max(0.);
    let end = (anchor + 0.75).min(cycles);
    let u = ((distance - start) / (end - start).max(0.001)).clamp(0., 1.);
    let from = anchor.max(0.);
    let to = (anchor + 1.).min(cycles);
    let strike = from + (to - from) * smooth(u);
    let lift = (PI * u).sin().powi(2) * (to - from).sqrt();
    (distance - strike, lift)
}

fn transform(vertices: &mut [Vertex], pivot: Vec3, matrix: Mat3) {
    let normals = matrix.inverse().transpose();
    for v in vertices {
        v.position = (pivot + matrix * (Vec3::from(v.position) - pivot)).into();
        v.normal = (normals * Vec3::from(v.normal)).normalize().into();
    }
}

fn wingbeat(t: f32) -> f32 {
    let cycle = t * TAU * 6.;
    (cycle - 0.21 * cycle.sin()).sin()
}

fn flex_tip(vertices: &mut [Vertex], at: Vec3, base: Quat, tip: Quat, start: f32, span: f32) {
    for v in vertices {
        let p = Vec3::from(v.position) - at;
        let weight = smooth((p.length() - start) / span);
        let rotation = base * Quat::IDENTITY.lerp(tip, weight);
        v.position = (at + rotation * p).into();
        v.normal = (rotation * Vec3::from(v.normal)).into();
    }
}

impl Pose {
    pub(super) fn new(name: &str, item: &Item, travel: Travel, clock: f32, tile: f32) -> Self {
        let (gait, cycles, height, pitch) = match name {
            "stag" | "fox" => (Gait::Trot, 4., 0., 0.),
            "rabbit" => (Gait::Bound, 3., 0.178, 0.31),
            "squirrel" => (Gait::Bound, 4., 0.127, 0.26),
            "frog" => (Gait::Bound, 2., 0.332, 0.39),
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
            glance: 0.,
            listen: 0.,
            sniff: 0.,
            fox: name == "fox",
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
            pose.offset.y = -0.019 * (beat.sin().powi(2) + turn * (item.yaw * 8.).sin().powi(2));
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
            let (push, settle, compression) = match name {
                "rabbit" => (0.13, 0.09, 0.15),
                "squirrel" => (0.085, 0.083, 0.11),
                "frog" => (0.17, 0.12, 0.21),
                _ => (0.056, 0.055, 0.095),
            };
            let air = ((phase - push) / (1. - push - settle)).clamp(0., 1.);
            let arc = 4. * air * (1. - air);
            let loading = if phase < push {
                phase / push
            } else {
                (1. - phase) / settle
            };
            pose.air = air;
            pose.arc = arc;
            pose.crouch = (loading.min(1.) * PI).sin().powi(2) * compression;
            pose.pitch = pitch * (TAU * air).sin();
            pose.offset.z = (phase - air) * length;
            pose.offset.y = height * arc;
            if gait == Gait::Fly {
                // A shallow glide between the two steeper take-off and
                // landing arcs. Each downstroke also lifts the breast.
                pose.offset.y = height * (1. - (1. - arc).powi(2)) - 0.018 * arc * wingbeat(air);
            }
        }
        pose
    }

    // Signed vertical inertia. Long hairs trail the rising body and
    // overshoot on the way down. Root positions already follow the joints.
    pub(crate) fn coat_lag(&self) -> f32 {
        if self.gait == Gait::Trot {
            0.35 * (self.travel.progress * self.cycles * 2. * TAU).sin()
        } else {
            (2. * self.air - 1.) * self.arc * 2.5
        }
    }

    pub(super) fn hear_bell(&mut self, time: f32, distance: f32) {
        let strength = smooth((2.3 - distance) / 1.4);
        self.listen = strength * smooth(time / 0.13) * smooth((1.1 - time) / 0.82);
        let attention = strength * smooth((time - 0.18) / 0.28) * smooth((1.84 - time) / 0.67);
        self.sniff =
            attention * (0.19 + 0.094 * (time * 13.).sin()) * if self.fox { 1. } else { 0.38 };
    }

    pub(super) fn place(mut self, f: &mut Frame, name: &str, at: Vec3, scale: f32, biome: usize) {
        let yaw = self.yaw;
        // Ease the gaze out as the path takes the animal away. A sine
        // keeps the turn continuous even behind the animal.
        let toward = Vec3::from_slice(&f.camera.eye) - at;
        let angle = yaw - toward.x.atan2(-toward.z);
        let reach = match name {
            "fox" => 1.15,
            "stag" => 0.41,
            "rabbit" => 0.32,
            "squirrel" => 0.39,
            "frog" => 0.14,
            _ => 0.51,
        };
        self.glance = angle.sin()
            * reach
            * smooth((6. - toward.length()) / 2.4)
            * (1. - smooth(self.travel.progress * 5.) * smooth((1. - self.travel.progress) * 5.));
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
                [[0.069, 0.28, -0.13], [0.07, 0.28, 0.149]]
            } else {
                [[0.058, 0.495, -0.169], [0.059, 0.495, 0.181]]
            };
            for [x, y, z] in joints {
                for side in [-x, x] {
                    let hip = Vec3::new(side, y, z);
                    let (delta, twist) = self.foot(hip);
                    let paw = hip.with_y(0.) + delta + self.offset;
                    let shade = (0.63 - paw.y * 6.).max(0.);
                    if shade > 0. {
                        if paw.y < 0.008 {
                            f.touch_water(world(paw.with_y(0.)));
                        }
                        f.put(
                            "contact",
                            world(paw.with_y(0.) - Quat::from_rotation_y(twist) * Vec3::Z * 0.016),
                            scale * 0.31,
                            yaw - twist,
                            shade,
                            biome,
                        );
                    }
                }
            }
        } else if self.arc < 0.015 {
            f.touch_water(ground);
        }
        // A small fan of dust hangs over the last push-off. Measure the age
        // in strides so that the origin stays behind on the path.
        if self.travel.progress > 0. {
            let stride = self.travel.progress * self.cycles;
            let cadence = if self.gait == Gait::Trot { 2. } else { 1. };
            let phase = (stride * cadence).fract();
            let age = ((phase - 0.1) / 0.82).clamp(0., 1.);
            if age > 0. && age < 1. {
                let foot = if self.gait == Gait::Trot { 0.19 } else { 0. };
                let side = if (stride * cadence).floor() % 2. == 0. {
                    1.
                } else {
                    -1.
                };
                let z = foot + phase * self.length / cadence;
                let arc = 4. * age * (1. - age);
                for sign in [-1., 1.] {
                    let trail = Vec3::new(
                        side * (0.058 + sign * (0.04 + age * 0.1)),
                        0.025 + age * 0.072,
                        z,
                    );
                    f.put(
                        "wisp",
                        world(trail),
                        scale * (0.085 + age * 0.26),
                        yaw,
                        0.27 * arc * (1. - age),
                        biome,
                    );
                }
                let petal = Vec3::new(
                    side * (0.071 + 0.19 * age),
                    0.015 + 0.105 * arc,
                    z + age * 0.085,
                );
                f.put(
                    "windpetal",
                    world(petal),
                    scale * 0.74 * arc,
                    age * TAU,
                    0.96,
                    biome,
                );
            }
        }
        f.put(name, world(self.offset), scale, yaw, 1., biome);
        f.poses.entry(name.into()).or_default().push(self);
    }

    // Plant forefeet ahead of the shoulders and hind feet behind the hips.
    // The wider stance keeps the toes clear even at maximum stride overlap.
    fn foot(&self, hip: Vec3) -> (Vec3, f32) {
        let flip = (hip.x * hip.z).is_sign_positive();
        let stagger = if flip { 0.5 } else { 0. };
        let rest = Vec3::new(hip.x.signum() * 0.025, 0., hip.z.signum() * 0.055);
        if self.travel.turn != 0. {
            // Two cycles per right angle. Counter-rotate the planted sole
            // around the body so its position and direction both stay fixed.
            // The fox can start at 45 degrees. Split the swing across
            // that landing so there is no jump into a half-raised foot.
            let span = if self.fox { FRAC_PI_4 } else { FRAC_PI_2 };
            let distance = self.yaw.rem_euclid(span) / FRAC_PI_4;
            let (lag, lift) = step(distance, span / FRAC_PI_4, stagger);
            let twist = lag * FRAC_PI_4;
            let base = hip.with_y(0.);
            let target = Quat::from_rotation_y(twist) * (base + rest);
            let up = Vec3::Y * hip.y * 0.21 * lift;
            (target + up - base - self.offset, twist)
        } else {
            let (lag, lift) = step(self.travel.progress * self.cycles, self.cycles, stagger);
            let offset = Vec3::new(0., hip.y * 0.32 * lift, lag * self.length);
            (rest + offset - self.offset, 0.)
        }
    }

    fn leg(&self, hip: Vec3, vertices: &mut [Vertex]) {
        let (mut delta, twist) = self.foot(hip);
        // The toes curl down on push-off, reach forward before landing,
        // and stay exactly flat while weight is on the foot.
        let lift = ((delta.y + self.offset.y) / (hip.y * 0.32)).clamp(0., 1.);
        let flex = if self.travel.turn == 0. {
            let lag = delta.z - hip.z.signum() * 0.055;
            let roll = if self.fox {
                -lag * 6. - 0.16
            } else {
                -lag * 3. - 0.09
            };
            roll * lift
        } else {
            0.
        };
        let wrist = hip.with_y(0.055);
        let sole = vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::INFINITY, f32::min);
        delta.y -= sole;
        // Keep the sole flat. Blend the shank into the shoulder and fold the
        // knee towards the chest as the foot leaves the ground.
        let bend = -hip.z.signum() * delta.y * 0.67;
        for v in vertices {
            let p = Vec3::from(v.position);
            let t = ((hip.y - p.y) / (hip.y * 0.81)).clamp(0., 1.);
            let knee = 4. * t * (1. - t);
            let mut n = Vec3::from(v.normal);
            let mut at = p;
            if flex != 0. && p.y < 0.107 {
                let roll = Quat::from_rotation_x(flex * smooth((0.107 - p.y) / 0.052));
                at = wrist + roll * (at - wrist);
                n = roll * n;
            }
            if twist != 0. && t > 0. {
                let rot = Quat::from_rotation_y(twist * t);
                at = hip + rot * (p - hip);
                n = rot * n;
            }
            v.position = (at + delta * t + Vec3::Z * knee * bend).into();
            if t > 0. && t < 1. {
                let shear =
                    delta + Vec3::Y.cross(at - hip) * twist + Vec3::Z * (4. * (1. - 2. * t) * bend);
                n.y += (shear.x * n.x + shear.z * n.z) / (hip.y * 0.81 - delta.y);
                n = n.normalize();
            }
            v.normal = n.into();
        }
    }

    fn leap_joint(&self, name: &str, bone: &str) -> f32 {
        let t = self.air;
        // A pivot is a short hop in place, never a full extension.
        let strength = if self.travel.turn == 0. { 1. } else { self.arc };
        let extension = if name == "frog" { 0.535 } else { 0.32 };
        let push = smooth(t / extension) * smooth((1. - t) / 0.55) * strength;
        let catch = smooth((t - 0.42) / 0.33) * smooth((1. - t) / 0.25) * strength;
        if name == "frog" {
            // Thigh, folded shin and long webbed foot form a Z at rest.
            // Straighten the knee, trail the toes, then reach for the bank.
            return match bone {
                "haunch" => -2.35 * push,
                "shin" => 2.25 * push,
                "web" => -2.30 * push,
                _ => -0.47 * push + 0.69 * catch,
            };
        }
        let power = if name == "rabbit" { 1. } else { 0.78 };
        match bone {
            "haunch" => (-1.12 * push + 0.45 * catch) * power,
            // Extend the heel while the thigh is still driving. Return
            // the long sole to horizontal as it swings under the belly.
            "hindpaw" => (-0.58 * push - 0.24 * catch) * power,
            "arm" => -0.34 * push + 0.86 * catch,
            _ => 0.,
        }
    }

    #[cfg(test)]
    fn vertices(&self, lib: &Library, name: &str) -> Vec<Vertex> {
        self.vertices_at(lib, name, 0)
    }

    pub(crate) fn vertices_at(&self, lib: &Library, name: &str, lod: u8) -> Vec<Vertex> {
        let flight = self.gait == Gait::Fly;
        let phase = self.travel.progress * self.cycles * TAU;
        let air = self.arc;
        let beat = phase.sin();
        let clock = self.clock;
        let turning = self.travel.turn;
        let mut vertices = lib
            .pose_at(name, clock, lod, |bone, at, vertices| {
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
                    "head" => {
                        let pitch = if flight {
                            -0.91 * self.pitch - 0.06 * air
                        } else {
                            -0.55 * self.pitch + 0.066 * beat - 0.09 * air
                        };
                        tilt(
                            Quat::from_rotation_y(self.glance - 0.25 * turning)
                                * Quat::from_rotation_z(-0.09 * self.glance * self.listen)
                                * Quat::from_rotation_x(pitch - self.sniff),
                        );
                    }
                    "ear" if name == "rabbit" => {
                        // The bases fold back together. The tips keep going
                        // for part of the descent and spring up separately.
                        let flick = 0.18
                            * (side * 1.7 + clock * 9.).sin()
                            * smooth(((clock * 2.4 + side).sin() - 0.72) / 0.28);
                        let base = Quat::from_rotation_z(-side * (0.12 * air + 0.24 * self.listen))
                            * Quat::from_rotation_x(0.53 * air - 0.25 * self.listen + flick);
                        let drag = Quat::from_rotation_x(
                            0.29 * air - 0.34 * self.pitch - 0.14 * beat + 0.8 * flick,
                        );
                        flex_tip(vertices, at, base, drag, 0.026, 0.211);
                    }
                    "ear" => {
                        let perk = if self.fox { 0.63 } else { 0.23 };
                        tilt(
                            Quat::from_rotation_x(air * 0.47 + 0.11 * beat + self.listen * perk)
                                * Quat::from_rotation_z(-side * self.listen * 0.23),
                        );
                    }
                    "tail" if self.fox => {
                        // The brush follows the hips at its root. The flexible
                        // white tip lags behind a turn and sweeps a gentler arc.
                        let root = Quat::from_rotation_x(0.13 * beat)
                            * Quat::from_rotation_y(0.29 * turning + 0.12 * beat);
                        let tip =
                            Quat::from_rotation_y(0.22 * (clock * 2.35).sin() + 0.20 * turning)
                                * Quat::from_rotation_x(0.125 * (clock * 2.73 - 0.8).sin());
                        flex_tip(vertices, at, root, tip, 0.12, 0.46);
                    }
                    "tail" if name == "squirrel" => {
                        // A broad counterweight with an independently
                        // flicking tip that lags the change in direction.
                        let flick = smooth(((clock * 1.86).sin() - 0.61) / 0.39);
                        let base = Quat::from_rotation_y(0.38 * turning)
                            * Quat::from_rotation_x(0.35 * air - 0.42 * self.pitch);
                        let tip = Quat::from_rotation_z(
                            0.13 * (clock * 3.2).sin()
                                + flick * 0.23 * (clock * 12.).sin()
                                + 0.21 * turning,
                        ) * Quat::from_rotation_x(0.19 * air - 0.15 * beat);
                        flex_tip(vertices, at, base, tip, 0.067, 0.35);
                    }
                    "tail" if flight => tilt(
                        Quat::from_rotation_y(0.27 * turning)
                            * Quat::from_rotation_x(0.21 * air - 0.67 * self.pitch),
                    ),
                    "tail" => tilt(
                        Quat::from_rotation_x(0.18 * beat + 0.23 * air)
                            * Quat::from_rotation_y(0.44 * turning + 0.14 * beat),
                    ),
                    "wing" => {
                        let spread = smooth(air * 3.);
                        let flap = wingbeat(self.air);
                        // Rotate the coverts upward as the primaries open,
                        // then sweep the whole wing about the shoulder.
                        tilt(
                            Quat::from_rotation_z(side * spread * (0.19 + flap * 0.87))
                                * Quat::from_rotation_y(side * spread * (1.36 - 0.15 * flap))
                                * Quat::from_rotation_z(side * spread * 1.18),
                        );
                    }
                    "claw" => tilt(Quat::from_rotation_x(-1.26 * air + 0.33 * self.pitch)),
                    "grip" => tilt(Quat::from_rotation_x(0.14 * air - 0.55 * self.pitch)),
                    "haunch" | "shin" | "web" | "arm" | "hindpaw" => {
                        tilt(Quat::from_rotation_x(self.leap_joint(name, bone)));
                    }
                    _ => {}
                }
            })
            .expect("validated animal");
        // Anchor breathing at ground level even when the shoulders settle.
        let breath = 0.013 * (clock * 3.8).sin();
        let scale = Vec3::new(1., 1. + breath - self.crouch, 1.);
        let pivot = if flight { 0.145 } else { 0.18 };
        let ground = if self.gait == Gait::Trot {
            -self.offset
        } else {
            Vec3::ZERO
        };
        transform(&mut vertices, ground, Mat3::from_diagonal(scale));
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
    fn planted_diagonal_stays_fixed_while_the_other_swings_in_a_trot_or_turn() {
        let g = game();
        let lib = library();
        let scene = super::super::Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
        let mut item = guide(&g).clone();
        for name in ["fox", "stag"] {
            let tile = scene.cell / scene.planting.animal_scales[name];
            for turn in [0., 1., -1.] {
                for mid in [0.5, 1.] {
                    let mut planted = None;
                    for phase in [mid - 0.14, mid, mid + 0.14] {
                        item.yaw = turn * phase * FRAC_PI_4;
                        let progress = if turn == 0. { phase / 4. } else { 0. };
                        let pose = Pose::new(name, &item, Travel { progress, turn }, phase, tile);
                        let rotate = Quat::from_rotation_y(-item.yaw);
                        let mut sole = Vec::new();
                        for v in pose.vertices(&lib, name) {
                            let local = Vec3::from(v.position) + pose.offset;
                            if local.y.abs() < 0.00001 {
                                // The second pair also touches down for the
                                // single instant between two fox pivot steps.
                                if name == "fox"
                                    && turn != 0.
                                    && mid == 1.
                                    && phase == mid
                                    && local.x * local.z > 0.
                                {
                                    continue;
                                }
                                assert_eq!(local.x * local.z > 0., mid == 0.5);
                                sole.push(rotate * (local - Vec3::Z * progress * tile));
                            }
                        }
                        assert!(!sole.is_empty());
                        let first = planted.get_or_insert_with(|| sole.clone());
                        assert_eq!(first.len(), sole.len());
                        for (a, b) in first.iter().zip(sole) {
                            assert!(
                                a.abs_diff_eq(b, 0.00001),
                                "{name} drift at {phase} with turn {turn}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn hind_toes_always_clear_the_forefeet_on_both_sides() {
        let g = game();
        let lib = library();
        let scene = super::super::Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
        for name in ["fox", "stag"] {
            let tile = scene.cell / scene.planting.animal_scales[name];
            let mut legs = vec![];
            lib.pose(name, 0., |bone, hip, vertices| {
                if bone == "leg" {
                    legs.push((hip, vertices.to_vec()));
                }
            })
            .unwrap();
            assert_eq!(legs.len(), 4);
            let mut item = guide(&g).clone();
            let walk = (0..=128).map(|i| (i as f32 / 128., 0.));
            let turn = (1..=64).map(|i| (0., i as f32 * FRAC_PI_2 / 64.));
            for (progress, yaw) in walk.chain(turn) {
                item.yaw = yaw;
                let travel = Travel {
                    progress,
                    turn: if yaw == 0. { 0. } else { 1. },
                };
                let pose = Pose::new(name, &item, travel, 0., tile);
                let mut front = [f32::NEG_INFINITY; 2];
                let mut rear = [f32::INFINITY; 2];
                for (hip, rest) in &legs {
                    let side = usize::from(hip.x > 0.);
                    let mut leg = rest.clone();
                    pose.leg(*hip, &mut leg);
                    for v in leg {
                        // The upper thighs merge into the pelvis. Lower legs
                        // and toes must remain on their own side in a turn.
                        if v.position[1] < hip.y * 0.6 {
                            assert!(
                                hip.x * v.position[0] > 0.,
                                "{name} crossed midline at {travel:?} yaw {yaw} from {hip:?}: {:?}",
                                v.position
                            );
                        }
                        if hip.z < 0. {
                            front[side] = front[side].max(v.position[2]);
                        } else {
                            rear[side] = rear[side].min(v.position[2]);
                        }
                    }
                }
                for side in 0..2 {
                    let clearance = rear[side] - front[side];
                    assert!(
                        clearance > 0.005,
                        "{name} clearance {clearance} at {travel:?} yaw {yaw}"
                    );
                }
            }
        }
    }

    #[test]
    fn push_off_and_landing_follow_different_arcs_without_sliding() {
        let g = game();
        let item = guide(&g);
        for name in ["frog", "rabbit", "squirrel", "bird"] {
            let cycles = Pose::new(name, item, Travel::default(), 0., 1.).cycles;
            let sample = |phase: f32| {
                Pose::new(
                    name,
                    item,
                    Travel {
                        progress: phase / cycles,
                        turn: 0.,
                    },
                    0.,
                    cycles,
                )
            };
            for phase in [0., 0.025, 0.05, 0.95, 0.975] {
                let pose = sample(phase);
                assert_eq!(pose.arc, 0., "{name} at {phase}");
                let sole = pose.offset.z - phase;
                assert!(
                    (sole + phase.round()).abs() < 1e-5,
                    "{name} slipped during compression"
                );
            }
            let rise = sample(0.35);
            let fall = sample(0.75);
            assert!(rise.coat_lag() < 0. && fall.coat_lag() > 0.);
            if name == "rabbit" || name == "squirrel" {
                assert!(rise.leap_joint(name, "haunch") < -0.5);
                assert!(fall.leap_joint(name, "haunch") > 0.);
                assert!(rise.leap_joint(name, "hindpaw") < -0.2);
            }
            if name == "rabbit" || name == "frog" {
                assert!(rise.leap_joint(name, "arm") < 0.);
                assert!(fall.leap_joint(name, "arm") > 0.3);
            }
        }
    }

    #[test]
    fn folded_legs_clear_the_ground_throughout_the_first_jump_and_turn() {
        let g = game();
        let lib = library();
        let mut item = guide(&g).clone();
        for name in ["frog", "rabbit", "squirrel", "bird"] {
            let cycles = Pose::new(name, &item, Travel::default(), 0., 1.).cycles;
            for step in 0..=100 {
                let t = step as f32 / 100.;
                for travel in [
                    Travel {
                        progress: t / cycles,
                        turn: 0.,
                    },
                    Travel {
                        progress: 0.,
                        turn: 1.,
                    },
                ] {
                    item.yaw = travel.turn * t * FRAC_PI_2;
                    let pose = Pose::new(name, &item, travel, t, 1.);
                    let low = pose
                        .vertices(&lib, name)
                        .iter()
                        .map(|v| v.position[1])
                        .fold(f32::INFINITY, f32::min)
                        + pose.offset.y;
                    assert!(low > -0.006, "{name} at {t} with {travel:?} sank to {low}");
                }
            }
        }
    }

    #[test]
    fn ground_contact_and_landings_use_the_actual_posed_mesh() {
        let g = game();
        let lib = library();
        let scene = super::super::Scene::parse(include_bytes!("../../assets/scene.json")).unwrap();
        for (name, scale) in scene.planting.animal_scales {
            for lod in 0..4 {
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
                    let verts = pose.vertices_at(&lib, &name, lod);
                    let low = verts
                        .iter()
                        .map(|v| v.position[1])
                        .fold(f32::INFINITY, f32::min)
                        + pose.offset.y;
                    max_height = max_height.max(low);
                    assert!(verts.iter().all(|v| Vec3::from(v.normal).is_normalized()
                        && Vec3::from(v.position).is_finite()));
                    assert!(
                        low > -0.014,
                        "{name} LOD {lod} sank at {step}: {low} {:?}",
                        verts
                            .iter()
                            .min_by(|a, b| a.position[1].total_cmp(&b.position[1]))
                    );
                    if pose.arc == 0. {
                        assert!(
                            low.abs() < 0.008,
                            "{name} LOD {lod} floated at {step}: {low}"
                        );
                    }
                }
                if !matches!(name.as_str(), "stag" | "fox") {
                    assert!(max_height > 0.05, "{name} did not jump");
                }
            }
        }
    }
}
