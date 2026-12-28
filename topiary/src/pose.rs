// SPDX-License-Identifier: AGPL-3.0-or-later
use super::{Mat4, Node, Vec3, Vertex, rotation};
use serde::Deserialize;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Motion {
    period: f32,
    #[serde(default)]
    phase: f32,
    #[serde(default)]
    wave: [f32; 3],
    #[serde(default)]
    spin: [f32; 3],
}

#[derive(Debug)]
pub(super) enum Joint {
    Swing {
        motion: Motion,
        span: Range<usize>,
        pivot: Mat4,
        inverse: Mat4,
    },
    Bone {
        name: String,
        span: Range<usize>,
        pivot: Vec3,
    },
}

impl Joint {
    pub fn new(motion: Motion, span: Range<usize>, pivot: Mat4) -> Result<Self, String> {
        let inverse = pivot.inverse();
        if motion.period <= 0.
            || !motion.period.is_finite()
            || !motion.phase.is_finite()
            || !Vec3::from(motion.wave).is_finite()
            || !Vec3::from(motion.spin).is_finite()
            || !inverse.is_finite()
        {
            return Err("invalid animation or pivot".into());
        }
        Ok(Self::Swing {
            motion,
            span,
            pivot,
            inverse,
        })
    }

    pub fn pose(
        &self,
        vertices: &mut [Vertex],
        time: f32,
        bend: &mut impl FnMut(&str, Vec3, &mut [Vertex]),
    ) {
        let (motion, span, pivot, inverse) = match self {
            Self::Bone { name, span, pivot } => {
                return bend(name, *pivot, &mut vertices[span.clone()]);
            }
            Self::Swing {
                motion,
                span,
                pivot,
                inverse,
            } => (*motion, span, *pivot, *inverse),
        };
        let t = (time / motion.period + motion.phase).rem_euclid(1.);
        let angle = Vec3::from(motion.spin) * t
            + Vec3::from(motion.wave) * (std::f32::consts::TAU * t).sin();
        let delta = pivot * Mat4::from_quat(rotation(angle)) * inverse;
        let normals = delta.inverse().transpose();
        for v in &mut vertices[span.clone()] {
            v.position = delta.transform_point3(v.position.into()).into();
            v.normal = normals
                .transform_vector3(v.normal.into())
                .normalize()
                .into();
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Repeat {
    pub count: usize,
    #[serde(default)]
    step: [f32; 3],
    #[serde(default)]
    spin: [f32; 3],
    #[serde(default)]
    spread: [f32; 3],
    #[serde(default)]
    tilt: [f32; 3],
    #[serde(default)]
    vary: f32,
    #[serde(default)]
    shade: f32,
}

pub(super) struct Seed(pub u64);

impl Seed {
    // SplitMix64 for repeatable model scatter, independent of the simulation.
    pub(super) fn signed(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
        let bits = ((x ^ (x >> 31)) >> 40) as u32;
        bits as f32 / (1 << 23) as f32 - 1.
    }

    pub(super) fn vector(&mut self) -> Vec3 {
        Vec3::new(self.signed(), self.signed(), self.signed())
    }
}

#[derive(Clone, Copy)]
pub(super) struct Frame<'a> {
    pub base: Mat4,
    pub paint: Option<&'a str>,
    pub brightness: f32,
    pub depth: u32,
    pub lod: u8,
    pub finish: super::Finish,
}

impl<'a> Frame<'a> {
    pub fn children(self, node: &'a Node, seed: &mut Seed) -> Result<Vec<Self>, String> {
        let size = node.size.map(Vec3::from).unwrap_or(Vec3::ONE);
        let repeat = node.repeat.as_ref();
        let count = repeat.map_or(1, |r| r.count);
        if self.depth >= 32
            || !(1..=4096).contains(&count)
            || repeat
                .is_some_and(|r| !(0.0..1.0).contains(&r.vary) || !(0.0..1.0).contains(&r.shade))
        {
            return Err("invalid recursion or repetition".into());
        }
        let mut frames = Vec::with_capacity(count);
        for n in 0..count {
            let mut frame = Self {
                depth: self.depth + 1,
                paint: node.paint.as_deref().or(self.paint),
                finish: node.surface.unwrap_or(self.finish),
                ..self
            };
            let mut s = size;
            let mut at = Vec3::from(node.at);
            let mut turn = Vec3::from(node.turn);
            if let Some(r) = repeat {
                let i = n as f32;
                at += Vec3::from(r.step) * i + Vec3::from(r.spread) * seed.vector();
                turn += Vec3::from(r.tilt) * seed.vector();
                s *= 1. + r.vary * seed.signed();
                frame.brightness *= 1. + r.shade * seed.signed();
                frame.base *= Mat4::from_quat(rotation(Vec3::from(r.spin) * i));
            }
            frame.base *= Mat4::from_scale_rotation_translation(s, rotation(turn), at);
            if !frame.base.is_finite() || s.min_element() <= 0. || !(0.0..=1.0).contains(&node.glow)
            {
                return Err("invalid transform or glow".into());
            }
            frames.push(frame);
        }
        Ok(frames)
    }
}
