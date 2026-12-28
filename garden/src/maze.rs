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
    /// The entrance stays in the same room across saves and transformations.
    pub fn start(&self) -> [f32; 2] {
        let size = self.config.sizes[self.size];
        [
            room(self.config.start.u, size.columns) as f32,
            room(self.config.start.v, size.rows) as f32,
        ]
    }

    pub fn hint_elapsed(&self) -> Option<f32> {
        (self.hint_time > 0.).then_some(self.config.hint_seconds - self.hint_time)
    }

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
            bloom: Default::default(),
            elapsed: 0.,
            config: config.clone(),
            rng: seed,
            tiles: vec![Tile::Wall; width * height],
            next_change: 0.,
            hint_time: 0.,
            gate_visited: false,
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
                // A fox waits at an angle at the entrance and looks back at
                // the visitor. Its pivot steps start every eighth turn.
                let side = if kind == "fox" { TAU * 0.125 } else { 0. };
                self.add(kind, start.0, start.1 - 1, self.config.gate.yaw + side);
                // Let the visitor meet their first guide before it turns away.
                self.items.last_mut().unwrap().motion =
                    Some(Motion::waiting(self.config.animal_pause[1]));
            } else {
                self.add(kind, x, z, yaw);
            }
        }
        Ok(())
    }

    pub(super) fn transform(&mut self) {
        self.bloom.origin = [self.x, self.z];
        self.changes = self.changes.saturating_add(1);
        self.routes.clear();
        self.carve();
        for item in &mut self.items {
            if let Some(motion) = &mut item.motion
                && let Some(next) = motion.to
                && !self.tiles[next].walkable()
            {
                motion.to = Some(item.x.round() as usize + item.z.round() as usize * self.width);
            }
        }
        self.next_change = self.random(self.config.change_seconds);
    }

    // Rooms occupy odd rows and columns. A link is the single tile separating
    // adjacent rooms. Each clearing includes the four corners around its tree.
    fn carve(&mut self) {
        // Dense gardens can run out of independent junctions. Try a bounded
        // number of layouts before allowing weak points nearer the boundary.
        const RETRIES: usize = 8;
        let minimum = self.config.sizes[self.size].weak.min(3);
        let old = std::mem::take(&mut self.tiles);
        for attempt in 0..=RETRIES {
            self.tiles = vec![Tile::Wall; old.len()];
            self.carve_layout(&old, attempt == RETRIES);
            if self
                .tiles
                .iter()
                .filter(|t| matches!(t, Tile::Cut | Tile::Weak))
                .count()
                >= minimum
            {
                break;
            }
        }
        self.bloom.links.clear();
        if self.changes > 0 {
            for (i, (a, b)) in old.iter().zip(&self.tiles).enumerate() {
                if a.walkable() != b.walkable() {
                    self.bloom
                        .links
                        .push([(i % self.width) as i32, (i / self.width) as i32]);
                }
            }
        }
    }

    fn preserve_clearings_and_cuts(&mut self, old: &[Tile]) -> (Vec<bool>, Vec<bool>) {
        let w = self.width;
        let gate = &self.items[0];
        let end = gate.x as usize + gate.z as usize * w;
        let mut cut_end = vec![false; old.len()];
        let mut obstacle = vec![false; old.len()];
        obstacle[end] = true;
        for (index, tile) in old.iter().enumerate() {
            if *tile != Tile::Cut {
                continue;
            }
            self.tiles[index] = Tile::Cut;
            let d = if old[index - 1].walkable() { 1 } else { w };
            cut_end[index - d] = true;
            cut_end[index + d] = true;
        }
        for i in self
            .items
            .iter()
            .filter(|i| LANDMARKS.contains(&i.kind.as_str()))
        {
            let center = i.x as usize + i.z as usize * w;
            obstacle[center] = true;
            for row in [center - w, center, center + w] {
                self.tiles[row - 1..=row + 1].fill(Tile::Path);
            }
        }
        if self.changes == 0 {
            let start = self.x as usize + self.z as usize * w;
            self.tiles[start - w] = Tile::Path;
        } else {
            let r = self.config.radius;
            let mut preserve = |cx: f32, cz: f32| {
                for x in [cx - r, cx + r] {
                    for z in [cz - r, cz + r] {
                        let cell = x.round() as usize + z.round() as usize * w;
                        self.tiles[cell] = old[cell];
                    }
                }
            };
            preserve(self.x, self.z);
            for i in &self.items {
                if i.motion.is_some() {
                    preserve(i.x, i.z);
                }
            }
        }
        (cut_end, obstacle)
    }

    fn carve_layout(&mut self, old: &[Tile], allow_edge: bool) {
        let s = self.config.sizes[self.size];
        let w = self.width;
        let gate = &self.items[0];
        let end = gate.x as usize + gate.z as usize * w;
        let (cut_end, obstacle) = self.preserve_clearings_and_cuts(old);
        let mut links = Vec::new();
        let mut corridor = vec![false; old.len()];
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
                    corridor[a + d] = !obstacle[a] && !obstacle[b];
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
        // A cut must lead somewhere new in either direction. Give both ends
        // a previously closed exit first, even when this creates a cycle.
        let near_cut = |a: usize, b: usize| cut_end[a] || cut_end[b];
        if cut_end.contains(&true) {
            let mut pending = cut_end.clone();
            links.sort_by_key(|&(a, d)| cut_end[a] && cut_end[a + 2 * d]);
            for fresh in [true, false] {
                for &(a, d) in &links {
                    let b = a + d * 2;
                    let link = a + d;
                    if (pending[a] || pending[b])
                        && corridor[link]
                        && (!fresh || !old[link].walkable())
                    {
                        self.tiles[link] = Tile::Path;
                        forest.connect(a, b);
                        pending[a] = false;
                        pending[b] = false;
                    }
                }
            }
            links.sort_by_key(|&(a, d)| near_cut(a, a + d * 2));
        }
        let mut remaining = Vec::new();
        for (a, d) in links {
            if self.tiles[a + d].walkable() {
                continue;
            }
            if forest.connect(a, a + d * 2) {
                self.tiles[a + d] = Tile::Path;
            } else {
                remaining.push((a + d, d));
            }
        }
        shuffle(&mut self.rng, &mut remaining);
        let mut loops = s.loops;
        for &(link, d) in &remaining {
            if loops > 0 && !near_cut(link - d, link + d) {
                self.tiles[link] = Tile::Path;
                loops -= 1;
            }
        }
        self.mark_weak_points(&remaining, &corridor, cut_end, allow_edge);
    }

    // Reserve locations where both ends can redirect to a different room.
    // Two saw cuts must not compete for the same junction.
    fn mark_weak_points(
        &mut self,
        remaining: &[(usize, usize)],
        corridor: &[bool],
        mut reserved: Vec<bool>,
        allow_edge: bool,
    ) {
        let s = self.config.sizes[self.size];
        let w = self.width;
        let mut busy = vec![false; self.tiles.len()];
        // Avoid a junction where an animal is already standing in an exit.
        for animal in self.items.iter().filter(|i| i.motion.is_some()) {
            let x = animal.x.round() as usize;
            let z = animal.z.round() as usize;
            if x % 2 != z % 2 {
                let d = if x.is_multiple_of(2) { 1 } else { w };
                busy[x + z * w - d] = true;
                busy[x + z * w + d] = true;
            }
        }
        let mut weak = s.weak;
        for pass in 0..(if allow_edge { 3 } else { 1 }) {
            for &(link, d) in remaining {
                if weak == 0 || (pass > 0 && s.weak - weak >= 3) {
                    return;
                }
                let side = if d == w { 1 } else { w };
                let a = link - d;
                let b = link + d;
                if self.tiles[link] != Tile::Wall
                    || !corridor[link]
                    || busy[a]
                    || busy[b]
                    || reserved[a]
                    || reserved[b]
                    || self.tiles[link - side] != Tile::Wall
                    || self.tiles[link + side] != Tile::Wall
                {
                    continue;
                }
                let alternative = |room: usize| {
                    let exits = [room - 1, room + 1, room - w, room + w];
                    if pass < 2 && exits.iter().any(|&i| !corridor[i]) {
                        return false;
                    }
                    if pass == 0 && exits.iter().any(|&i| reserved[2 * i - room]) {
                        return false;
                    }
                    exits
                        .iter()
                        .any(|&i| i != link && corridor[i] && self.tiles[i].walkable())
                        && exits
                            .iter()
                            .any(|&i| i != link && corridor[i] && !self.tiles[i].walkable())
                };
                if alternative(a) && alternative(b) {
                    self.tiles[link] = Tile::Weak;
                    reserved[a] = true;
                    reserved[b] = true;
                    weak -= 1;
                    if weak == 0 {
                        break;
                    }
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
