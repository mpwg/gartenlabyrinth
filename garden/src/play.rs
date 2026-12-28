// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{Game, Item, Tile, config::LANDMARKS};

const HEDGE_ID: u32 = 1 << 31;

impl Item {
    /// Keep the centre lines free for guides approaching from any direction.
    /// The saved coordinates still refer to the room containing the item.
    pub fn position(&self) -> [f32; 2] {
        match self.kind.as_str() {
            "saw" | "fuel" | "bell" | "mushroom" => [self.x - 0.25, self.z + 0.25],
            _ => [self.x, self.z],
        }
    }
}

impl Tile {
    pub(super) fn walkable(self) -> bool {
        matches!(self, Tile::Path | Tile::Cut)
    }
}

impl Game {
    pub fn step(&mut self, dt: f32, forward: f32, right: f32) -> Option<String> {
        if self.won || !dt.is_finite() || dt <= 0. {
            return None;
        }
        let dt = dt.min(0.1);
        self.elapsed += dt;
        self.hint_time = (self.hint_time - dt).max(0.);
        let (sin, cos) = self.yaw.sin_cos();
        let stride = self.config.speed * dt / forward.hypot(right).max(1.);
        let dx = stride * (forward * sin + right * cos);
        let dz = stride * (-forward * cos + right * sin);
        if dx != 0. && self.can_stand(self.x + dx, self.z) {
            self.x += dx;
        }
        if dz != 0. && self.can_stand(self.x, self.z + dz) {
            self.z += dz;
        }
        self.move_animals(dt);
        self.next_change -= dt;
        if self.next_change <= 0. {
            self.transform();
            return Some("Die Hecken wachsen. Die Wege ändern sich!".into());
        }
        None
    }

    pub(super) fn can_stand(&self, x: f32, z: f32) -> bool {
        let r = self.config.radius;
        for px in [x - r, x + r] {
            for pz in [z - r, z + r] {
                if !self.tile(px.round() as i32, pz.round() as i32).walkable() {
                    return false;
                }
            }
        }
        !self.items.iter().any(|i| {
            let dx = (x - i.x).abs();
            let dz = (z - i.z).abs();
            if i.kind == "gate" {
                dx < 0.5 + r && dz < r + self.config.obstacle_radius
            } else {
                dx < 1.
                    && dz < 1.
                    && LANDMARKS.contains(&i.kind.as_str())
                    && dx.hypot(dz) < self.config.obstacle_radius + r
            }
        })
    }

    fn score(&self, x: f32, z: f32) -> Option<f32> {
        let (dx, dz) = (x - self.x, z - self.z);
        let d = dx.hypot(dz);
        if d > self.config.reach {
            return None;
        }
        if d < self.config.radius {
            return Some(self.config.reach + 1.);
        }
        let (sin, cos) = self.yaw.sin_cos();
        let facing = (dx * sin - dz * cos) / d;
        if facing < self.config.view_angle_degrees.to_radians().cos() {
            return None;
        }
        // Intersect the sight line with each hedge in its bounding box. A
        // zero-width gap at the shared corner of two hedges is still blocked.
        let cells = |a: f32, b: f32| a.min(b).round() as i32..=a.max(b).round() as i32;
        let interval = |origin: f32, delta: f32, cell: i32| {
            if delta == 0. {
                return (0., 1.);
            }
            let offset = cell as f32 - origin;
            let a = (offset - 0.5) / delta;
            let b = (offset + 0.5) / delta;
            (a.min(b), a.max(b))
        };
        for cx in cells(self.x, x) {
            let (enter_x, exit_x) = interval(self.x, dx, cx);
            for cz in cells(self.z, z) {
                if (cx as f32, cz as f32) == (x, z) || self.tile(cx, cz).walkable() {
                    continue;
                }
                let (enter_z, exit_z) = interval(self.z, dz, cz);
                if enter_x.max(enter_z) <= exit_x.min(exit_z) {
                    return None;
                }
            }
        }
        for item in self
            .items
            .iter()
            .filter(|i| LANDMARKS.contains(&i.kind.as_str()))
        {
            let (ox, oz) = (item.x - self.x, item.z - self.z);
            let t = ((ox * dx + oz * dz) / (d * d)).clamp(0., 1.);
            if (ox - t * dx).hypot(oz - t * dz) < self.config.obstacle_radius {
                return None;
            }
        }
        Some(d + 1. - facing)
    }

    pub fn target(&self) -> Option<(u32, String)> {
        // The interactable parts are at or below eye level.
        if self.won || self.pitch > self.config.view_angle_degrees.to_radians() {
            return None;
        }
        let mut best = None;
        let mut check = |x, z, id, label| {
            if let Some(score) = self.score(x, z)
                && best.is_none_or(|(s, _, _)| score < s)
            {
                best = Some((score, id, label));
            }
        };
        for i in &self.items {
            let label = match i.kind.as_str() {
                "key" => "Schlüssel nehmen",
                "saw" => "Säge nehmen",
                "fuel" => "Kanister nehmen",
                "mushroom" => "Pilz essen",
                "bell" => "Glocke läuten",
                "gate" if self.key => "Tor öffnen",
                "gate" => "Tor untersuchen",
                _ => continue,
            };
            let [x, z] = i.position();
            check(x, z, i.id, label);
        }
        let r = self.config.reach.ceil() as i32;
        let (cx, cz) = (self.x.round() as i32, self.z.round() as i32);
        for z in cz - r..=cz + r {
            for x in cx - r..=cx + r {
                if self.tile(x, z) == Tile::Weak {
                    let id = HEDGE_ID + (z as u32 * self.width as u32 + x as u32);
                    check(
                        x as f32,
                        z as f32,
                        id,
                        if self.saw && self.fuel > 0 {
                            "Hecke durchsägen"
                        } else {
                            "Hecke untersuchen"
                        },
                    );
                }
            }
        }
        best.map(|(_, id, label): (f32, u32, &str)| (id, label.into()))
    }

    pub fn interact(&mut self, id: u32) -> String {
        if self.target().is_none_or(|(target, _)| target != id) {
            return "Außer Reichweite".into();
        }
        if id >= HEDGE_ID {
            if !self.saw {
                return "Für diese dünne Hecke brauchst du eine Säge.".into();
            }
            if self.fuel == 0 {
                return "Tank leer. Halte nach einem Kanister Ausschau.".into();
            }
            self.fuel -= 1;
            self.tiles[(id - HEDGE_ID) as usize] = Tile::Cut;
            self.routes.clear();
            return "Der Durchgang bleibt offen.".into();
        }
        let pos = self.items.iter().position(|i| i.id == id).unwrap();
        let text = match self.items[pos].kind.as_str() {
            "gate" if self.key => {
                self.won = true;
                return "Das Tor ist offen!".into();
            }
            "gate" => {
                self.gate_visited = true;
                return self.clue();
            }
            "bell" => {
                self.hint_time = self.config.hint_seconds;
                return "Der Klang weist zum Tor.".into();
            }
            "key" => {
                self.key = true;
                self.routes.clear();
                "Schlüssel gefunden! Jetzt zum Tor."
            }
            "saw" => {
                self.saw = true;
                self.fuel += 1;
                "Säge gefunden. Suche eine dünne Hecke."
            }
            "fuel" => {
                self.fuel += 1;
                "Benzin für einen weiteren Schnitt."
            }
            "mushroom" => {
                self.transform();
                "Der Pilz verwandelt den Garten!"
            }
            _ => unreachable!(),
        };
        self.items.remove(pos);
        text.into()
    }

    /// Only reveal the hiding place after the player inspected the locked gate.
    pub fn known_clue(&self) -> Option<String> {
        (self.gate_visited && !self.key).then(|| self.clue())
    }

    pub fn clue(&self) -> String {
        let place = match self.hiding_place.as_str() {
            "mill" => "der Mühle",
            "willow" => "der Weide",
            "fountain" => "dem Brunnen",
            "oak" => "der Eiche",
            "statue" => "der Statue",
            _ => unreachable!(),
        };
        format!("Verschlossen. Suche bei {place} nach dem Schlüssel.")
    }

    /// The gate's position in world space while the bell is sounding.
    pub fn hint(&self) -> Option<[f32; 2]> {
        (self.hint_time > 0.).then(|| [self.items[0].x, self.items[0].z])
    }
}
