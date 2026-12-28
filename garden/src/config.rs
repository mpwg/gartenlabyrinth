// SPDX-License-Identifier: AGPL-3.0-or-later

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub(crate) version: u8,
    pub(crate) unit: String,
    pub(crate) sizes: [Size; 4],
    pub(crate) start: Start,
    pub(crate) gate: Gate,
    pub(crate) landmarks: Vec<String>,
    pub(crate) animals: Vec<String>,
    pub(crate) radius: f32,
    pub(crate) speed: f32,
    pub(crate) obstacle_radius: f32,
    pub(crate) reach: f32,
    pub(crate) view_angle_degrees: f32,
    pub(crate) animal_speed: f32,
    pub(crate) animal_pause: [f32; 2],
    pub(crate) animal_turn: f32,
    pub(crate) guide_range: f32,
    pub(crate) change_seconds: [f32; 2],
    pub(crate) hint_seconds: f32,
    pub(crate) biome_span: usize,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Size {
    pub columns: usize,
    pub rows: usize,
    pub loops: usize,
    pub weak: usize,
    pub landmarks: usize,
    pub animals: usize,
    pub mushrooms: usize,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Start {
    pub u: f32,
    pub v: f32,
    pub yaw: f32,
    pub yaw_spread: f32,
    pub pitch: f32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gate {
    pub u: [f32; 2],
    pub v: f32,
    pub yaw: f32,
}

pub(crate) const LANDMARKS: [&str; 5] = ["oak", "mill", "fountain", "statue", "willow"];
pub(crate) const ANIMALS: [&str; 5] = ["fox", "rabbit", "bird", "squirrel", "frog"];

impl Config {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let config: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("assets/world.json: {e}"))?;
        config.validate()?;
        Ok(config)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let check = |valid: bool, field: &str| {
            valid
                .then_some(())
                .ok_or_else(|| format!("assets/world.json: ungültiger Wert für {field}"))
        };
        check(self.version == 1, "version")?;
        check(self.unit == "tile", "unit")?;
        let fraction = |v: f32| (0.0..=1.0).contains(&v);
        check(
            fraction(self.start.u)
                && (0.5..=1.).contains(&self.start.v)
                && self.start.yaw.is_finite()
                && (0.0..=std::f32::consts::PI).contains(&self.start.yaw_spread)
                && self.start.pitch.abs() <= std::f32::consts::FRAC_PI_2,
            "start",
        )?;
        let [left, right] = self.gate.u;
        check(
            fraction(left)
                && fraction(right)
                && left <= right
                && self.gate.v == 0.
                && self.gate.yaw.is_finite(),
            "gate",
        )?;
        for (pool, allowed, name) in [
            (&self.landmarks, LANDMARKS, "landmarks"),
            (&self.animals, ANIMALS, "animals"),
        ] {
            check(
                !pool.is_empty()
                    && pool
                        .iter()
                        .enumerate()
                        .all(|(i, k)| allowed.contains(&k.as_str()) && !pool[..i].contains(k)),
                name,
            )?;
        }
        for (i, s) in self.sizes.iter().enumerate() {
            check(
                (8..=96).contains(&s.columns) && (8..=96).contains(&s.rows),
                &format!("sizes[{i}].columns/rows"),
            )?;
            let n = s.rows * s.columns;
            check(
                (1..=self.landmarks.len().min(n / 20)).contains(&s.landmarks),
                &format!("sizes[{i}].landmarks"),
            )?;
            check(
                (1..=n / 8).contains(&s.loops) && (2..=n / 8).contains(&s.weak),
                &format!("sizes[{i}].loops/weak"),
            )?;
            check(
                (1..=n / 4).contains(&s.animals) && (1..=n / 10).contains(&s.mushrooms),
                &format!("sizes[{i}].animals/mushrooms"),
            )?;
        }
        check(
            (0.05..0.4).contains(&self.radius) && (0.1..0.5).contains(&self.obstacle_radius),
            "radius/obstacle_radius",
        )?;
        check(
            (0.1..=10.).contains(&self.speed) && (0.1..=5.).contains(&self.animal_speed),
            "speed/animal_speed",
        )?;
        check(
            (1.0..=4.0).contains(&self.reach)
                && (0.0..90.).contains(&self.view_angle_degrees)
                && self.view_angle_degrees > 0.,
            "reach/view_angle_degrees",
        )?;
        check((1.0..=20.).contains(&self.guide_range), "guide_range")?;
        let [lo, hi] = self.animal_pause;
        check(
            lo >= 0. && hi >= lo && hi.is_finite() && (0.1..=20.).contains(&self.animal_turn),
            "animal_pause/animal_turn",
        )?;
        let [min, max] = self.change_seconds;
        check(min >= 1. && min <= max && max.is_finite(), "change_seconds")?;
        check(
            self.hint_seconds > 0. && self.hint_seconds.is_finite(),
            "hint_seconds",
        )?;
        check((1..=64).contains(&self.biome_span), "biome_span")
    }
}
