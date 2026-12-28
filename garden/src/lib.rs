// SPDX-License-Identifier: AGPL-3.0-or-later

mod config;
pub use config::Config;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Tile {
    Wall,
    Path,
    Weak,
    Cut,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: u32,
    pub kind: String,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    motion: Option<animals::Motion>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Game {
    pub seed: u64,
    pub size: usize,
    pub width: usize,
    pub height: usize,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub items: Vec<Item>,
    pub saw: bool,
    pub fuel: u8,
    pub key: bool,
    pub won: bool,
    pub changes: u32,
    /// Origin and changed links for the current bloom, never part of a save.
    #[serde(skip)]
    pub bloom: Bloom,
    pub elapsed: f32,
    config: Config,
    rng: u64,
    tiles: Vec<Tile>,
    next_change: f32,
    hint_time: f32,
    #[serde(default)]
    gate_visited: bool,
    hiding_place: String,
    #[serde(skip)]
    routes: Vec<usize>,
}

#[derive(Clone, Default)]
pub struct Bloom {
    pub origin: [f32; 2],
    pub links: Vec<[i32; 2]>,
}

mod animals;
pub use animals::Travel;
mod maze;

mod play;
mod store;
pub use store::{Slot, Store};
