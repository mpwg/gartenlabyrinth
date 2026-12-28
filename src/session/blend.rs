// SPDX-License-Identifier: AGPL-3.0-or-later

use garden::Game;

/// Render-only snapshot. Keep the unblended endpoints so sampling several
/// times inside one tick cannot accumulate rounding or easing errors.
pub(super) struct Visual {
    pub game: Game,
    pub stride: f32,
    pub surge: f32,
    start: [f32; 7],
    actors: Vec<[f32; 3]>,
}

fn angle(from: f32, to: f32, t: f32) -> f32 {
    let delta = to - from;
    from + delta.sin().atan2(delta.cos()) * t
}

impl Visual {
    pub fn new(g: &Game, stride: f32, surge: f32) -> Self {
        Self {
            game: g.clone(),
            start: [g.x, g.z, g.yaw, g.pitch, g.elapsed, stride, surge],
            stride,
            surge,
            actors: g.items.iter().map(|i| [i.x, i.z, i.yaw]).collect(),
        }
    }

    pub fn sample(&mut self, g: &Game, stride: f32, surge: f32, alpha: f32) {
        let lerp = |a: f32, b: f32| a + (b - a) * alpha;
        let [x, z, yaw, pitch, time, walk, magic] = self.start;
        self.game.x = lerp(x, g.x);
        self.game.z = lerp(z, g.z);
        self.game.yaw = angle(yaw, g.yaw, alpha);
        self.game.pitch = lerp(pitch, g.pitch);
        self.game.elapsed = lerp(time, g.elapsed);
        self.stride = lerp(walk, stride);
        self.surge = lerp(magic, surge);
        // Interactions and maze changes discard the snapshot before sampling.
        // A regular movement tick preserves item identity and order.
        for ((item, current), &[x, z, yaw]) in
            self.game.items.iter_mut().zip(&g.items).zip(&self.actors)
        {
            debug_assert_eq!(item.id, current.id);
            let Some(travel) = current.travel() else {
                continue;
            };
            // Use the active segment on the first step, but keep the old one
            // until touchdown. Item::travel derives foot phase from x and z.
            if (travel.turn != 0. || (x == x.round() && z == z.round()))
                && item.travel() != Some(travel)
            {
                item.clone_from(current);
            }
            item.x = lerp(x, current.x);
            item.z = lerp(z, current.z);
            item.yaw = angle(yaw, current.yaw, alpha);
        }
    }
}
