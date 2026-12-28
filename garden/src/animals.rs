// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{Game, Tile, config::LANDMARKS};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(super) struct Motion {
    pub to: Option<usize>,
    pause: f32,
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
            let i = &self.items[idx];
            let Some(mut motion) = i.motion else { continue };
            if motion.pause > 0. {
                motion.pause -= dt;
                self.items[idx].motion = Some(motion);
                continue;
            }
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
            let angle = dx.atan2(-dz) - i.yaw;
            let turn = angle.sin().atan2(angle.cos());
            let limit = self.config.animal_turn * dt;
            let look_only = motion.to.is_none() && (self.routes[to] == to || self.by_cut_fork(to));
            let i = &mut self.items[idx];
            i.yaw += turn.clamp(-limit, limit);
            // At the last junction the animal simply looks towards the goal.
            if look_only {
                continue;
            }
            motion.to = Some(to);
            let distance = dx.hypot(dz);
            let step = self.config.animal_speed * dt * turn.cos().max(0.);
            if distance <= step {
                i.x = x;
                i.z = z;
                motion.to = None;
                motion.pause = self.random(self.config.animal_pause);
            } else {
                i.x += dx * step / distance;
                i.z += dz * step / distance;
            }
            self.items[idx].motion = Some(motion);
        }
    }
}
