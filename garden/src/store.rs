// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{
    Game, Tile,
    config::{ANIMALS, LANDMARKS},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub struct Store(PathBuf);

pub struct Slot {
    pub seed: u64,
    pub size: usize,
    pub elapsed: f32,
    pub key: bool,
    pub won: bool,
    pub name: String,
    pub last_visit: String,
}

#[derive(Serialize, Deserialize)]
struct Snapshot<T> {
    version: u8,
    updated: u128,
    game: T,
}

fn now_nanos() -> Result<u128, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .map_err(|e| e.to_string())
}

fn last_visit(now: u128, updated: u128) -> String {
    let seconds = now.saturating_sub(updated) / 1_000_000_000;
    match seconds {
        0..60 => "gerade eben".into(),
        60..3600 => format!("vor {} Min.", seconds / 60),
        3600..86400 => format!("vor {} Std.", seconds / 3600),
        86400..172800 => "vor 1 Tag".into(),
        _ => format!("vor {} Tagen", seconds / 86400),
    }
}

fn garden_name(game: &Game) -> String {
    let hash = super::maze::mix(game.seed);
    let prefixes = [
        "Rosen", "Moos", "Blüten", "Silber", "Wald", "Sonnen", "Wiesen", "Mond",
    ];
    let prefix = prefixes[(hash >> 32) as usize % prefixes.len()];
    let place = game
        .items
        .iter()
        .filter(|i| i.kind != game.hiding_place)
        .find_map(|i| match i.kind.as_str() {
            "oak" => Some("eiche"),
            "willow" => Some("weide"),
            "mill" => Some("mühle"),
            "fountain" => Some("brunnen"),
            "statue" => Some("statue"),
            _ => None,
        })
        .unwrap_or("garten");
    format!("{prefix}{place} {:04}", hash % 10000)
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self(dir)
    }

    fn path(&self, seed: u64) -> PathBuf {
        self.0.join(format!("{seed}.json"))
    }

    pub fn list(&self) -> Result<Vec<Slot>, String> {
        let entries = match fs::read_dir(&self.0) {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{}: {e}", self.0.display())),
        };
        let now = now_nanos()?;
        let mut slots = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            let Some(seed) = path
                .file_stem()
                .and_then(|s| s.to_str()?.parse::<u64>().ok())
            else {
                continue;
            };
            if path != self.path(seed) {
                continue;
            }
            // A damaged slot must never hide other gardens.
            let Ok(Snapshot { updated, game, .. }) = self.read(seed) else {
                continue;
            };
            slots.push((
                updated,
                Slot {
                    seed,
                    size: game.size,
                    elapsed: game.elapsed,
                    key: game.key,
                    won: game.won,
                    name: garden_name(&game),
                    last_visit: last_visit(now, updated),
                },
            ));
        }
        slots.sort_unstable_by_key(|(time, s)| std::cmp::Reverse((*time, s.seed)));
        Ok(slots.into_iter().map(|(_, slot)| slot).collect())
    }

    pub fn save(&self, game: &Game) -> Result<(), String> {
        game.validate()?;
        let timestamp = now_nanos()?;
        let data = serde_json::to_vec(&Snapshot {
            version: 1,
            game,
            updated: timestamp,
        })
        .map_err(|e| e.to_string())?;
        let path = self.path(game.seed);
        let tmp = path.with_extension(format!("{timestamp}.tmp"));
        let error = |e: io::Error| format!("{}: {e}", path.display());
        fs::create_dir_all(&self.0).map_err(error)?;
        let file = File::create_new(&tmp).map_err(error)?;
        if let Err(e) = replace(file, &data, &tmp, &path) {
            let _ = fs::remove_file(tmp);
            return Err(error(e));
        }
        Ok(())
    }

    fn read(&self, seed: u64) -> Result<Snapshot<Game>, String> {
        let path = self.path(seed);
        let data = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let save: Snapshot<Game> =
            serde_json::from_slice(&data).map_err(|e| format!("{}: {e}", path.display()))?;
        if save.version != 1 || save.game.seed != seed {
            return Err(format!(
                "{}: falsche Version oder Garten-ID",
                path.display()
            ));
        }
        save.game
            .validate()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(save)
    }

    pub fn load(&self, seed: u64) -> Result<Game, String> {
        self.read(seed).map(|s| s.game)
    }

    pub fn delete(&self, seed: u64) -> Result<(), String> {
        let path = self.path(seed);
        fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn replace(mut file: File, data: &[u8], tmp: &Path, path: &Path) -> io::Result<()> {
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)
}

impl Game {
    fn validate(&self) -> Result<(), String> {
        self.config.validate()?;
        let s = self
            .config
            .sizes
            .get(self.size)
            .ok_or("Ungültige Gartengröße")?;
        if self.width != s.columns * 2 + 1
            || self.height != s.rows * 2 + 1
            || self.tiles.len() != self.width * self.height
            || !self.can_stand(self.x, self.z)
            || ![
                self.yaw,
                self.pitch,
                self.elapsed,
                self.hint_time,
                self.next_change,
            ]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err("Ungültiger Garten oder Standort".into());
        }
        if self.tiles.iter().enumerate().any(|(idx, tile)| {
            let (x, z) = (idx % self.width, idx / self.width);
            (x == 0 || z == 0 || x + 1 == self.width || z + 1 == self.height) && *tile != Tile::Wall
        }) {
            return Err("Ungültige Außenhecke".into());
        }
        if self.items.first().is_none_or(|i| i.kind != "gate")
            || !LANDMARKS.contains(&self.hiding_place.as_str())
        {
            return Err("Tor oder Versteck fehlt".into());
        }
        let mut ids = HashSet::new();
        for i in &self.items {
            let k = i.kind.as_str();
            let invalid_move = i.motion.and_then(|m| m.to).is_some_and(|to| {
                self.tiles.get(to).is_none_or(|t| !t.walkable())
                    || (i.x - (to % self.width) as f32).abs()
                        + (i.z - (to / self.width) as f32).abs()
                        > 1.
            });
            if !ids.insert(i.id)
                || i.id >= 1 << 31
                || !i.yaw.is_finite()
                || invalid_move
                || i.motion.is_some_and(|m| !m.valid())
                || ANIMALS.contains(&k) != i.motion.is_some()
                || i.motion.is_none() && (i.x.fract() != 0. || i.z.fract() != 0.)
                || !self.tile(i.x.round() as i32, i.z.round() as i32).walkable()
                || LANDMARKS.contains(&k)
                    && (i.x < 2.
                        || i.z < 2.
                        || i.x >= self.width as f32 - 2.
                        || i.z >= self.height as f32 - 2.)
                || !(LANDMARKS.contains(&k)
                    || ANIMALS.contains(&k)
                    || matches!(k, "gate" | "key" | "fuel" | "saw" | "bell" | "mushroom"))
            {
                return Err(format!("Ungültiges Objekt {}", i.id));
            }
        }
        let count = |kind: &str| self.items.iter().filter(|i| i.kind == kind).count();
        let mut used = 0;
        for (index, tile) in self.tiles.iter().enumerate() {
            if !matches!(tile, Tile::Cut | Tile::Weak) {
                continue;
            }
            let sides = [index - 1, index + 1, index - self.width, index + self.width]
                .map(|n| self.tiles[n].walkable());
            if !matches!(
                sides,
                [true, true, false, false] | [false, false, true, true]
            ) {
                return Err("Ungültiger Heckendurchgang".into());
            }
            used += usize::from(*tile == Tile::Cut);
        }
        if self.won && !self.key
            || self.key as usize + count("key") != 1
            || self.saw as usize + count("saw") != 1
            || count("gate") != 1
            || self.fuel as usize + used + count("fuel") + count("saw") != 2
        {
            return Err("Unstimmiger Spielfortschritt".into());
        }
        Ok(())
    }
}
