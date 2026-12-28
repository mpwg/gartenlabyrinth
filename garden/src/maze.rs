// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{
    Config, Game, Item, Tile,
    animals::Motion,
    config::{ANIMALS, LANDMARKS},
};
use std::f32::consts::TAU;

// SplitMix64 keeps the same scene and shuffle order on both platforms.
pub(super) fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    mix(*state)
}

fn shuffle<T>(state: &mut u64, values: &mut [T]) {
    for i in (1..values.len()).rev() {
        values.swap(i, (next(state) % (i + 1) as u64) as usize);
    }
}

fn room(fraction: f32, count: usize) -> usize {
    (fraction * (count - 1) as f32).round() as usize * 2 + 1
}

impl Game {
    pub fn new(config: &Config, size: usize, seed: u64) -> Result<Self, String> {
        let s = *config
            .sizes
            .get(size)
            .ok_or("assets/world.json: unbekannte Größe")?;
        let width = s.columns * 2 + 1;
        let height = s.rows * 2 + 1;
        let mut game = Self {
            seed,
            size,
            width,
            height,
            x: room(config.start.u, s.columns) as f32,
            z: room(config.start.v, s.rows) as f32,
            yaw: config.start.yaw,
            pitch: config.start.pitch,
            items: Vec::new(),
            saw: false,
            fuel: 0,
            key: false,
            won: false,
            changes: 0,
            elapsed: 0.,
            config: config.clone(),
            rng: seed,
            tiles: vec![Tile::Wall; width * height],
            next_change: 0.,
            hint_time: 0.,
            hiding_place: String::new(),
            routes: Vec::new(),
        };
        game.place_items()?;
        game.carve();
        game.next_change = game.random(config.change_seconds);
        let spread = config.start.yaw_spread;
        game.yaw += game.random([-spread, spread]);
        Ok(game)
    }

    pub fn tile(&self, x: i32, z: i32) -> Tile {
        if (x as usize) < self.width && (z as usize) < self.height {
            self.tiles[z as usize * self.width + x as usize]
        } else {
            Tile::Wall
        }
    }

    pub fn biome(&self, x: i32, z: i32) -> usize {
        let span = self.config.biome_span as i32;
        let region = (x.div_euclid(span) as u64) << 32 | z.div_euclid(span) as u32 as u64;
        let value = mix(region ^ self.seed) as usize;
        (value % 4 + (self.changes as usize % 4) * (1 + value / 4 % 3)) % 4
    }

    pub(super) fn random(&mut self, [lo, hi]: [f32; 2]) -> f32 {
        lo + ((next(&mut self.rng) >> 40) as f32 / (1 << 24) as f32) * (hi - lo)
    }

    fn add(&mut self, kind: &str, x: usize, z: usize, yaw: f32) {
        self.items.push(Item {
            id: self.items.len() as u32 + 1,
            kind: kind.into(),
            x: x as f32,
            z: z as f32,
            yaw,
            motion: ANIMALS.contains(&kind).then_some(Motion::default()),
        });
    }

    fn place_items(&mut self) -> Result<(), String> {
        let s = self.config.sizes[self.size];
        let gate_x = room(self.random(self.config.gate.u), s.columns);
        let gate_z = room(self.config.gate.v, s.rows);
        self.add("gate", gate_x, gate_z, self.config.gate.yaw);

        let dist =
            |(x, z): (usize, usize), (xx, zz): (usize, usize)| x.abs_diff(xx).max(z.abs_diff(zz));
        let start = (self.x as usize, self.z as usize);
        let mut rooms: Vec<_> = (0..s.rows)
            .flat_map(|r| (0..s.columns).map(move |c| (c * 2 + 1, r * 2 + 1)))
            .filter(|&p| p != start && p != (gate_x, gate_z))
            .collect();
        shuffle(&mut self.rng, &mut rooms);
        let mut landmarks = self.config.landmarks.clone();
        shuffle(&mut self.rng, &mut landmarks);
        for kind in landmarks.iter().take(s.landmarks) {
            let Some(&(x, z)) = rooms.iter().find(|&&(x, z)| {
                x > 1
                    && z > 1
                    && x < self.width - 2
                    && z < self.height - 2
                    && dist((x, z), start) > 2
                    && self
                        .items
                        .iter()
                        .all(|i| dist((x, z), (i.x as usize, i.z as usize)) > 2)
            }) else {
                return Err("assets/world.json: zu wenig Platz für Lichtungen".into());
            };
            let yaw = self.random([0., TAU]);
            self.add(kind, x, z, yaw);
            rooms.retain(|p| *p != (x, z));
            if self.hiding_place.is_empty() {
                self.hiding_place = kind.clone();
                let dx = if next(&mut self.rng) & 1 == 0 {
                    x - 1
                } else {
                    x + 1
                };
                let dz = if next(&mut self.rng) & 1 == 0 {
                    z - 1
                } else {
                    z + 1
                };
                self.add("key", dx, dz, yaw);
            }
        }
        let mut animals = self.config.animals.clone();
        shuffle(&mut self.rng, &mut animals);
        let supplies = ["saw", "fuel", "bell"]
            .into_iter()
            .chain(std::iter::repeat_n("mushroom", s.mushrooms));
        let creatures = animals.iter().map(String::as_str).cycle().take(s.animals);
        for kind in supplies.chain(creatures) {
            let (x, z) = rooms
                .pop()
                .ok_or("assets/world.json: kein Platz für Fundstücke")?;
            let yaw = self.random([0., TAU]);
            if self.items.iter().all(|i| i.motion.is_none()) && ANIMALS.contains(&kind) {
                self.add(kind, start.0, start.1 - 1, self.config.gate.yaw);
            } else {
                self.add(kind, x, z, yaw);
            }
        }
        Ok(())
    }

    pub(super) fn transform(&mut self) {
        self.changes = self.changes.saturating_add(1);
        self.routes.clear();
        self.carve();
        self.next_change = self.random(self.config.change_seconds);
    }

    // Rooms occupy odd rows and columns. A link is the single tile separating
    // adjacent rooms. Each clearing includes the four corners around its tree.
    fn carve(&mut self) {
        let s = self.config.sizes[self.size];
        let w = self.width;
        let gate = &self.items[0];
        let end = gate.x as usize + gate.z as usize * w;
        let old = std::mem::replace(&mut self.tiles, vec![Tile::Wall; w * self.height]);
        let mut at_cut = vec![false; old.len()];
        for (index, tile) in old.iter().enumerate() {
            if *tile != Tile::Cut {
                continue;
            }
            self.tiles[index] = Tile::Cut;
            let d = if old[index - 1].walkable() { 1 } else { w };
            for room in [index - d, index + d] {
                for link in [room - 1, room + 1, room - w, room + w] {
                    at_cut[link] = true;
                }
            }
        }
        for i in self
            .items
            .iter()
            .filter(|i| LANDMARKS.contains(&i.kind.as_str()))
        {
            let center = i.x as usize + i.z as usize * w;
            for row in [center - w, center, center + w] {
                self.tiles[row - 1..=row + 1].fill(Tile::Path);
            }
        }
        if self.changes == 0 {
            let start = self.x as usize + self.z as usize * w;
            self.tiles[start - w] = Tile::Path;
        } else {
            let r = self.config.radius;
            let mut preserve = |cx: f32, cz: f32, target: Option<usize>| {
                for x in [cx - r, cx + r] {
                    for z in [cz - r, cz + r] {
                        let cell = x.round() as usize + z.round() as usize * w;
                        self.tiles[cell] = old[cell];
                    }
                }
                if let Some(next) = target {
                    self.tiles[next] = old[next];
                }
            };
            preserve(self.x, self.z, None);
            for i in &self.items {
                if let Some(motion) = i.motion {
                    preserve(i.x, i.z, motion.to);
                }
            }
        }
        let mut links = Vec::new();
        let mut forest = Forest((0..self.tiles.len()).collect());
        for r in 0..s.rows {
            for c in 0..s.columns {
                let a = (r * 2 + 1) * w + (c * 2 + 1);
                self.tiles[a] = Tile::Path;
                for d in [1, w] {
                    let b = a + d * 2;
                    if d == 1 && (c + 1 == s.columns || a == end || b == end)
                        || d == w && r + 1 == s.rows
                    {
                        continue;
                    }
                    if self.tiles[a + d].walkable() {
                        forest.connect(a, b);
                    } else {
                        links.push((a, d));
                    }
                }
            }
        }

        // A randomized spanning tree ensures the saw is always optional.
        shuffle(&mut self.rng, &mut links);
        // Prefer new exits at a permanent cut, closing old exits where possible.
        if self.changes != 0 {
            links.sort_by_key(|&(a, d)| match (at_cut[a + d], old[a + d].walkable()) {
                (true, false) => 0,
                (false, _) => 1,
                (true, true) => 2,
            });
        }
        let mut remaining = Vec::new();
        for (a, d) in links {
            if forest.connect(a, a + d * 2) {
                self.tiles[a + d] = Tile::Path;
            } else {
                remaining.push((a + d, d));
            }
        }
        shuffle(&mut self.rng, &mut remaining);
        let mut weak = s.weak;
        let mut loops = s.loops;
        for (link, d) in remaining {
            if loops > 0 && !at_cut[link] {
                self.tiles[link] = Tile::Path;
                loops -= 1;
            } else {
                let side = if d == w { 1 } else { w };
                if weak > 0
                    && self.tiles[link - side] == Tile::Wall
                    && self.tiles[link + side] == Tile::Wall
                {
                    self.tiles[link] = Tile::Weak;
                    weak -= 1;
                }
            }
        }
    }
}

struct Forest(Vec<usize>);

impl Forest {
    fn root(&mut self, mut x: usize) -> usize {
        while self.0[x] != x {
            self.0[x] = self.0[self.0[x]];
            x = self.0[x];
        }
        x
    }

    fn connect(&mut self, x: usize, y: usize) -> bool {
        let a = self.root(x);
        let b = self.root(y);
        self.0[a] = b;
        a != b
    }
}
