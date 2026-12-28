// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{Game, Item, Tile, config::LANDMARKS};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(super) struct Motion {
    pub to: Option<usize>,
    pause: f32,
    // Keep angular velocity across saves so a turn resumes at the same speed.
    #[serde(default)]
    turn: f32,
}

impl Motion {
    pub(super) fn waiting(pause: f32) -> Self {
        Self {
            pause,
            ..Self::default()
        }
    }

    pub(super) fn valid(self) -> bool {
        self.pause.is_finite() && self.turn.abs() <= 1.
    }
}

/// Motion of one guide on its current path segment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Travel {
    /// Distance walked in tiles, in (0, 1) while walking and zero at rest or turning.
    pub progress: f32,
    /// Signed angular velocity as a fraction of the configured maximum, in [-1, 1].
    pub turn: f32,
}

impl Item {
    /// Returns the guide's pose inputs, including while it waits for the visitor.
    pub fn travel(&self) -> Option<Travel> {
        let motion = self.motion?;
        let mut progress = 0.;
        if motion.to.is_some() && motion.turn == 0. {
            // The route joins adjacent cell centres. Measure along the signed
            // forward axis so the phase survives saving halfway through a step.
            let (sin, cos) = self.yaw.sin_cos();
            let along = if sin.abs() > cos.abs() {
                self.x * sin.signum()
            } else {
                -self.z * cos.signum()
            };
            progress = along.rem_euclid(1.);
        }
        Some(Travel {
            progress,
            turn: motion.turn,
        })
    }
}

// Integrate a trapezoidal speed profile over one tile. Deriving time left
// from distance also resumes older saves without a separate animation clock.
fn remaining_distance(distance: f32, elapsed_tiles: f32) -> f32 {
    const RAMP: f32 = 0.07; // distance spent accelerating or braking
    const DURATION: f32 = 1. + 2. * RAMP;
    let remaining = if distance < RAMP {
        2. * (distance * RAMP).sqrt()
    } else if distance > 1. - RAMP {
        DURATION - 2. * ((1. - distance).max(0.) * RAMP).sqrt()
    } else {
        distance + RAMP
    };
    let t = (remaining - elapsed_tiles * DURATION).max(0.);
    if t < 2. * RAMP {
        t * t / (4. * RAMP)
    } else if t > 1. {
        1. - (DURATION - t).powi(2) / (4. * RAMP)
    } else {
        t - RAMP
    }
}

impl Game {
    // At a fork beside a freshly cut hedge, guides look down the correct
    // branch from the junction, keeping the alternative paths clear.
    fn by_cut_fork(&self, cell: usize) -> bool {
        let w = self.width;
        if self.tiles[cell] != Tile::Path || (cell % w) % 2 == (cell / w) % 2 {
            return false;
        }
        let axis = if (cell % w).is_multiple_of(2) { 1 } else { w };
        [cell - axis, cell + axis].into_iter().any(|room| {
            let exits = [room - 1, room + 1, room - w, room + w].map(|i| self.tiles[i]);
            exits.contains(&Tile::Cut)
        })
    }

    // All animals share a single breadth-first route map. Rebuild only when
    // the goal changes or a passage is opened or closed.
    fn plan_routes(&self) -> Vec<usize> {
        let w = self.width;
        let mut routes = vec![usize::MAX; self.tiles.len()];
        let mut goal = None;
        for i in &self.items {
            let at = i.x as usize + i.z as usize * w;
            if LANDMARKS.contains(&i.kind.as_str()) || i.kind == "gate" {
                routes[at] = at;
            }
            if i.kind == if self.key { "gate" } else { "key" } {
                goal = Some(at);
            }
        }
        let Some(goal) = goal else { return Vec::new() };
        routes[goal] = goal;
        let mut queue = VecDeque::from([goal]);
        while let Some(at) = queue.pop_front() {
            for n in [at - 1, at + 1, at - w, at + w] {
                if self.tiles[n].walkable() && routes[n] == usize::MAX {
                    routes[n] = at;
                    queue.push_back(n);
                }
            }
        }
        routes
    }

    pub(super) fn move_animals(&mut self, dt: f32) {
        if self.routes.is_empty() {
            self.routes = self.plan_routes();
        }
        let w = self.width;
        for idx in 0..self.items.len() {
            let Some(motion) = &mut self.items[idx].motion else {
                continue;
            };
            let last_turn = std::mem::take(&mut motion.turn);
            if motion.pause > 0. {
                motion.pause -= dt;
                continue;
            }
            let mut motion = *motion;
            let i = &self.items[idx];
            let at = i.x.round() as usize + i.z.round() as usize * w;
            let to = if let Some(to) = motion.to {
                to
            } else {
                if (i.x - self.x).hypot(i.z - self.z) > self.config.guide_range {
                    continue;
                }
                let Some(&next) = self.routes.get(at) else {
                    continue;
                };
                if next == usize::MAX || next == at {
                    continue;
                }
                // Wait at the previous landing instead of walking directly
                // through a stationary visitor, especially at the entrance.
                if (self.x - (next % w) as f32).hypot(self.z - (next / w) as f32) < 0.48 {
                    continue;
                }
                let taken = self.items.iter().any(|other| {
                    other.id != i.id
                        && other.motion.is_some_and(|m| {
                            m.to == Some(next)
                                || other.x.round() as usize + other.z.round() as usize * w == next
                        })
                });
                if taken {
                    continue;
                }
                next
            };
            let (x, z) = ((to % w) as f32, (to / w) as f32);
            let (dx, dz) = (x - i.x, z - i.z);
            let distance = dx.hypot(dz);
            let heading = if distance == 0. { i.yaw } else { dx.atan2(-dz) };
            let angle = heading - i.yaw;
            let turn = angle.sin().atan2(angle.cos());
            let look_only = motion.to.is_none() && (self.routes[to] == to || self.by_cut_fork(to));
            let i = &mut self.items[idx];
            motion.to = (!look_only).then_some(to);
            // Plant the feet before moving forward. Ramp angular speed up,
            // then brake with enough angle left to finish facing the route.
            if turn.abs() > 0.00001 {
                const RISE: f32 = 0.10;
                let speed = self.config.animal_turn;
                let accelerating = (last_turn * turn.signum()).max(0.) + dt / RISE;
                let braking = (2. * turn.abs() / (speed * RISE)).sqrt();
                let limit = accelerating.min(braking).min(1.) * speed * dt;
                let delta = turn.clamp(-limit, limit);
                motion.turn = delta / (speed * dt);
                i.yaw += delta;
                i.motion = Some(motion);
                continue;
            }
            i.yaw = heading;
            // At the last junction the animal simply looks towards the goal.
            if look_only {
                continue;
            }
            let left = remaining_distance(distance, self.config.animal_speed * dt);
            if left == 0. {
                i.x = x;
                i.z = z;
                motion.to = None;
                motion.pause = self.random(self.config.animal_pause);
            } else {
                i.x = x - dx * (left / distance);
                i.z = z - dz * (left / distance);
            }
            self.items[idx].motion = Some(motion);
        }
    }
}
