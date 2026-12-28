// SPDX-License-Identifier: AGPL-3.0-or-later

use super::Game;
use std::path::PathBuf;

pub struct Store(PathBuf);

pub struct Slot {
    pub seed: u64,
    pub size: usize,
    pub elapsed: f32,
    pub key: bool,
    pub won: bool,
    pub name: String,
}

use super::{
    Tile,
    config::{ANIMALS, LANDMARKS},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
struct Snapshot<T> {
    version: u8,
    updated: u128,
    game: T,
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
                    name: format!("Garten {:04}", seed % 10000),
                },
            ));
        }
        slots.sort_unstable_by_key(|(time, s)| std::cmp::Reverse((*time, s.seed)));
        Ok(slots.into_iter().map(|(_, slot)| slot).collect())
    }

    pub fn save(&self, game: &Game) -> Result<(), String> {
        game.validate()?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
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
        if self.items.first().is_none_or(|i| i.kind != "gate")
            || !LANDMARKS.contains(&self.hiding_place.as_str())
        {
            return Err("Tor oder Versteck fehlt".into());
        }
        let mut ids = HashSet::new();
        for i in &self.items {
            let k = i.kind.as_str();
            if !ids.insert(i.id)
                || i.id >= 1 << 31
                || !i.yaw.is_finite()
                || !self.tile(i.x.round() as i32, i.z.round() as i32).walkable()
                || !(LANDMARKS.contains(&k)
                    || ANIMALS.contains(&k)
                    || matches!(k, "gate" | "key" | "fuel" | "saw" | "bell" | "mushroom"))
            {
                return Err(format!("Ungültiges Objekt {}", i.id));
            }
        }
        let count = |kind: &str| self.items.iter().filter(|i| i.kind == kind).count();
        let used = self.tiles.iter().filter(|&&t| t == Tile::Cut).count();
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
