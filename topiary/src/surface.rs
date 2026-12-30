// SPDX-License-Identifier: AGPL-3.0-or-later
use super::{Frame, Mesh, Profile, Seed, Vec3, Vertex};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    #[default]
    Plain,
    Fur,
    Fleece,
    Tail,
    Brow,
    Cheek,
    Ear,
    Eye,
    Nose,
    Horn,
    Plume,
    Skin,
    Strand,
    Iris,
    Down,
    Guard,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Surface {
    pub grain: [f32; 2],
    pub finish: Finish,
}

impl Surface {
    pub(super) fn new(finish: Finish, p: Vec3, size: Vec3, meridian: f32) -> Self {
        let point = p * size;
        let grain = match finish {
            Finish::Plain => [0., 0.],
            Finish::Tail | Finish::Fur => [meridian, point.y],
            Finish::Guard => [point.y + point.z * 0.16, point.z],
            Finish::Cheek => [point.y + point.z * 0.23, point.x],
            Finish::Brow => [point.x, point.y + point.z * 0.51],
            Finish::Iris | Finish::Eye | Finish::Plume => [p.x, p.y],
            _ => [point.x + point.z * 0.61, point.y],
        };
        Self { grain, finish }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Groom {
    count: usize,
    length: f32,
    width: f32,
    direction: [f32; 3],
}

impl Groom {
    /// Bake guard hairs into the same contiguous bone as the supporting
    /// skin. Distribute by surface area, independent of the number of rings.
    pub(super) fn grow(
        &self,
        mesh: &mut Mesh,
        frame: Frame,
        first: usize,
        profile: &Profile,
    ) -> Result<(), &'static str> {
        let dir = Vec3::from(self.direction)
            .try_normalize()
            .ok_or("zero coat direction")?;
        if !(1..=4096).contains(&self.count)
            || !(0.0001..=0.2).contains(&self.length)
            || !(0.0001..=self.length).contains(&self.width)
        {
            return Err("invalid hair dimensions or vertex budget");
        }
        let count = match frame.lod {
            0 => self.count,
            1 => self.count / 3,
            2 => self.count / 11,
            _ => 0,
        };
        if mesh.vertices.len() + count * 3 > 1_000_000 {
            return Err("vertex budget exceeded");
        }
        if count == 0 {
            return Ok(());
        }
        let growth = frame.base.transform_vector3(dir).normalize();
        let mut total = 0.;
        let areas: Vec<_> = mesh.indices[first..]
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| {
                let [a, b, c] = tri.map(|i| Vec3::from(mesh.vertices[i as usize].position));
                total += (b - a).cross(c - a).length();
                total
            })
            .collect();
        let p = frame.base.w_axis;
        let inverse = frame.base.inverse();
        let mut seed =
            Seed(u64::from(p.x.to_bits()) << 32 ^ u64::from(p.y.to_bits() ^ p.z.to_bits()));
        // A low-discrepancy sequence avoids patchy clumps. Coarser meshes
        // reuse a prefix of the same sequence and never resample per frame.
        let phase = 0.5 + 0.5 * seed.signed();
        for i in 0..count {
            let pick = (phase + 0.618_034 * i as f32).fract() * total;
            let face = areas
                .partition_point(|&area| area < pick)
                .min(areas.len() - 1);
            let [a, b, c] =
                std::array::from_fn(|i| mesh.vertices[mesh.indices[first + face * 3 + i] as usize]);
            let u = (0.5 + 0.5 * seed.signed()).sqrt();
            let v = 0.5 + 0.5 * seed.signed();
            let blend = |a, b, c| Vec3::from(a).lerp(Vec3::from(b).lerp(Vec3::from(c), v), u);
            let normal = blend(a.normal, b.normal, c.normal).normalize_or(Vec3::from(a.normal));
            let root = blend(a.position, b.position, c.position);
            let local = inverse.transform_point3(root);
            let color = blend(a.color, b.color, c.color) * (1. + 0.043 * seed.signed());
            // Part the fibres along the curved tail. Where the comb meets
            // the surface head-on, let the coat lie short instead of forming
            // a starburst of long hairs around the pole.
            let flow = if frame.finish == Finish::Tail {
                let sweep = frame.base.transform_vector3(profile.sweep(local.y));
                growth.lerp(sweep.normalize_or(growth), 0.88)
            } else {
                growth
            };
            let comb = flow + seed.vector() * 0.086;
            let plane = comb - normal * normal.dot(comb);
            let tangent = plane.normalize_or(normal.any_orthonormal_vector());
            let loft = 0.18 + 0.075 * seed.signed();
            let length =
                self.length * (0.74 + 0.22 * seed.signed()) * (0.35 + 0.65 * plane.length());
            let width = self.width.min(0.0048) * (0.76 + 0.26 * seed.signed());
            let across = normal.cross(tangent);
            let end = root + (tangent + normal * loft) * length;
            let (sin, cos) = (seed.signed() * 0.49).sin_cos();
            let side = (across * cos + normal * sin) * (0.5 * width);
            // Leave the sockets clear when tufts point across a blinking eye.
            if matches!(frame.finish, Finish::Brow | Finish::Down)
                && local.z < -0.45
                && (local.x.abs() - 0.57).abs() < 0.38
                && local.y.abs() < 0.36
            {
                continue;
            }
            // A paw's support plane must stay identical at every resolution.
            if root.y.min(end.y) < (self.length * 0.86).clamp(0.01, 0.035) {
                continue;
            }
            let start = mesh.vertices.len() as u32;
            let mut add = |p: Vec3, x: f32, y: f32, value: f32| {
                mesh.vertices.push(Vertex {
                    position: p.into(),
                    normal: (normal + across * x * 0.035 + tangent * y * 0.08)
                        .normalize()
                        .into(),
                    color: (color * value).min(Vec3::ONE).into(),
                    glow: a.glow,
                    surface: Surface {
                        grain: [x, y],
                        finish: Finish::Strand,
                    },
                });
            };
            let base = root - normal * 0.00042;
            add(base - side, -1., 0., 0.96);
            add(base + side, 1., 0., 0.97);
            add(end, 0., 1., 1.09);
            mesh.indices.extend([start, start + 2, start + 1]);
        }
        Ok(())
    }
}
