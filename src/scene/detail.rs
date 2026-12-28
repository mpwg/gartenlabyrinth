// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use std::collections::HashMap;

/// Project against the output viewport, independent of temporary render scale.
/// Track moving figures by their persistent item IDs, scenery by its anchor.
#[derive(Default)]
pub(crate) struct Detail {
    history: HashMap<[u32; 3], u8>,
    seed: Option<u64>,
    impacts: Vec<(Vec3, f32)>,
    planted: Vec<Vec3>,
    contacts: Vec<Vec3>,
    focus: f32,
    pub height: f32,
    pub pressure: f32,
}

impl Detail {
    pub fn begin(&mut self, seed: u64, height: u32, profile: usize, pressure: f32) {
        if self.seed != Some(seed) {
            self.history.clear();
            self.impacts.clear();
            self.planted.clear();
            self.contacts.clear();
            self.seed = Some(seed);
        }
        // Keep the switching distances bounded on very large displays.
        self.height = (height as f32).clamp(600., 1350.) * [1., 0.52, 0.65][profile];
        self.pressure = pressure;
        self.focus = 0.;
    }

    fn level(&mut self, key: [u32; 3], pixels: f32) -> u8 {
        const THRESHOLDS: [f32; 3] = [175., 78., 34.];
        let last = self.history.get(&key).copied();
        let mut next = 3;
        for (i, threshold) in THRESHOLDS.into_iter().enumerate() {
            let margin = match last {
                None => 1.,
                Some(old) if old as usize <= i => 0.89,
                _ => 1.11,
            };
            if pixels >= threshold * margin {
                next = i as u8;
                break;
            }
        }
        self.history.insert(key, next);
        next
    }
}

impl Frame {
    /// Make room in the foliage budget for nearby guides, a reflective
    /// surface in view or a transformation. Overlapping effects share the
    /// same allowance, so a busy scene cannot multiply the penalty.
    pub(super) fn prioritize(&mut self, g: &Game, s: &Scene, surge: f32) {
        let eye = Vec3::from_slice(&self.camera.eye);
        let mut focus = (surge * 5.).min(1.);
        for item in &g.items {
            if item.travel().is_none() {
                continue;
            }
            let point = Vec3::new(item.x * s.cell, 0.5, item.z * s.cell);
            if point.distance_squared(eye) < 64. && self.camera.visible(point.into(), 1.1) {
                focus = focus.max(((8. - eye.distance(point)) / 4.).clamp(0., 1.));
            }
        }
        let [x, z] = g.start();
        let water = Vec3::new(x * s.cell, 0., (z - 1.) * s.cell + 1.26);
        if self.camera.visible(water.into(), 1.) {
            focus = focus.max(((6. - water.distance(eye)) / 3.).clamp(0., 1.));
        }
        self.detail.focus = focus;
    }

    /// Only a new ground contact starts a wave. Keep the centre fixed
    /// after lift-off and let the water shader clip waves to the banks.
    pub(super) fn touch_water(&mut self, at: Vec3) {
        let now = self.camera.eye[3];
        let eye = Vec3::from_slice(&self.camera.eye);
        if at.distance_squared(eye) > 100. {
            return;
        }
        self.detail.contacts.push(at);
        if self
            .detail
            .planted
            .iter()
            .any(|&old| old.distance_squared(at) < 0.0004)
        {
            return;
        }
        if self
            .detail
            .impacts
            .iter()
            .all(|&(p, _)| p.distance_squared(at) > 0.105 * 0.105)
        {
            self.detail.impacts.push((at, now));
        }
    }

    pub(super) fn wakes(&mut self) {
        std::mem::swap(&mut self.detail.contacts, &mut self.detail.planted);
        self.detail.contacts.clear();
        let eye = Vec3::from_slice(&self.camera.eye);
        let now = self.camera.eye[3];
        self.detail
            .impacts
            .retain(|&(_, t)| t <= now && now - t < 1.1);
        self.detail.impacts.sort_by(|a, b| {
            a.0.distance_squared(eye)
                .total_cmp(&b.0.distance_squared(eye))
                .then_with(|| b.1.total_cmp(&a.1))
        });
        for (slot, (p, t)) in self.camera.wakes.iter_mut().zip(&self.detail.impacts) {
            *slot = [p.x, p.z, now - t, 1.];
        }
    }
    pub fn pixels(&self, at: Vec3, height: f32) -> f32 {
        let d = at.distance(Vec3::from_slice(&self.camera.eye)).max(0.1);
        let focal = self.camera.quality[0];
        height * focal / d
    }
    pub(super) fn lod(&mut self, at: Vec3, height: f32) -> u8 {
        let pixels = self.pixels(at, height);
        let bias = 1.
            - self.detail.pressure
                * (0.36 + 0.20 * self.detail.focus)
                * (1. - (pixels / 310.).min(1.));
        let key = [at.x.to_bits(), at.z.to_bits(), height.to_bits()];
        self.detail.level(key, pixels * bias)
    }
    pub(crate) fn animal_detail(&mut self, id: u32, name: &str, at: Vec3) -> (u8, f32) {
        let height = match name {
            "fox" => 1.08,
            "stag" => 1.38,
            "rabbit" => 0.92,
            "frog" => 0.46,
            "squirrel" => 0.79,
            _ => 0.49,
        };
        let pixels = self.pixels(at + Vec3::Y * height * 0.5, height);
        let bias = 1. - self.detail.pressure * 0.32 * (1. - (pixels / 155.).min(1.));
        (self.detail.level([id, 0, u32::MAX], pixels * bias), pixels)
    }
}

#[test]
fn lod_follows_size_with_a_dead_band_and_keeps_each_actor_independent() {
    let mut d = Detail::default();
    let fox = [1, 0, 0];
    assert_eq!(d.level(fox, 188.), 0);
    assert_eq!(d.level(fox, 166.), 0);
    assert_eq!(d.level([2, 0, 0], 166.), 1);
    assert_eq!(d.level(fox, 150.), 1);
    assert_eq!(d.level(fox, 178.), 1);
    assert_eq!(d.level(fox, 67.), 2);
    assert_eq!(d.level(fox, 28.), 3);
    assert_eq!(d.level(fox, 205.), 0);
}

impl Camera {
    /// Conservative clip-space sphere. Include the near hemisphere when a
    /// model straddles the camera, so a turn never clips the hedge around it.
    pub(crate) fn visible(&self, point: [f32; 3], radius: f32) -> bool {
        let vp = glam::Mat4::from_cols_array_2d(&self.vp);
        let clip = vp * Vec3::from(point).extend(1.);
        clip.w + radius > 0.
            && clip.x.abs() < clip.w + radius * (1. + vp.row(0).truncate().length())
            && clip.y.abs() < clip.w + radius * (1. + vp.row(1).truncate().length())
    }
}

#[test]
fn pressure_removes_far_leaves_before_close_coats() {
    let mut f = Frame::default();
    f.camera.quality[0] = 720.;
    let close = Vec3::Z * 2.;
    let far = Vec3::Z * 8.;
    assert_eq!(f.lod(far, 0.94), 1);
    f.detail.pressure = 1.;
    assert_eq!(f.lod(far, 0.94), 2);
    assert_eq!(f.lod(close, 0.94), 0);
    assert_eq!(f.animal_detail(1, "fox", close).0, 0);
}

#[test]
fn standing_still_does_not_keep_restarting_the_water() {
    let mut f = Frame::default();
    let p = Vec3::X;
    for i in 0..180 {
        f.camera.eye[3] = i as f32 / 60.;
        f.touch_water(p);
        f.wakes();
    }
    assert!(f.detail.impacts.is_empty());
    f.wakes();
    f.touch_water(p);
    assert_eq!(f.detail.impacts.len(), 1);
}
