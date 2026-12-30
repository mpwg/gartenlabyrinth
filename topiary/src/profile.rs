// SPDX-License-Identifier: AGPL-3.0-or-later
use super::{Finish, Frame, Mesh, Vec3, Vertex};
use serde::Deserialize;
use std::f32::consts::{PI, TAU};

#[derive(Deserialize)]
pub(super) struct Profile {
    sides: usize,
    /// Sweep only half the ring for thin, two-sided leaves and petals.
    #[serde(default)]
    open: bool,
    /// Height, radii in X and Z, and offsets of the ring centre in X and Z.
    rings: Vec<[f32; 5]>,
}

impl Profile {
    // Keep the tips of every profile, in particular the soles and antler
    // branches. Broad round surfaces retain more rings than tiny details.
    fn resolution(&self, frame: Frame) -> (usize, usize) {
        let rows = self.rings.len() - 2;
        if frame.finish == Finish::Plain || self.open {
            return (self.sides, rows);
        }
        let level = frame.lod as usize;
        // A catchlight or pupil can occupy tens of pixels at arm's length.
        // Preserve the round outline of the small concentric shells.
        if level == 0 && matches!(frame.finish, Finish::Eye | Finish::Iris | Finish::Nose) {
            return (self.sides.min(22), rows.min(13));
        }
        let size = frame.base.x_axis.length().max(frame.base.z_axis.length());
        let (sides, rings) = if size < 0.033 && matches!(frame.finish, Finish::Fur | Finish::Fleece)
        {
            ([10, 5, 4, 3], [6, 3, 2, 1])
        } else if size < 0.033 {
            ([7, 5, 4, 3], [4, 3, 2, 1])
        } else if size < 0.082 {
            ([12, 8, 5, 4], [8, 6, 4, 2])
        } else {
            ([20, 12, 8, 6], [14, 9, 6, 4])
        };
        (self.sides.min(sides[level]), rows.min(rings[level]))
    }

    /// Smooth direction of the centre line for a swept tail tuft. Use the
    /// original rings here, so the comb won't flip at a detail transition.
    pub fn sweep(&self, y: f32) -> Vec3 {
        let last = self.rings.len() - 1;
        let i = self.rings.partition_point(|r| r[0] < y).clamp(1, last);
        let center = |i: usize| {
            let [h, _, _, x, z] = self.rings[i];
            Vec3::new(x, h, z)
        };
        center((i + 1).min(last)) - center(i.saturating_sub(2))
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        let min_sides = if self.open { 2 } else { 3 };
        if !(min_sides..=128).contains(&self.sides) || !(3..=128).contains(&self.rings.len()) {
            return Err("invalid profile dimensions");
        }
        for (i, &[_, x, z, _, _]) in self.rings.iter().enumerate() {
            let pole = i == 0 || i + 1 == self.rings.len();
            if !self.rings[i].iter().all(|x| x.is_finite())
                || !(if pole {
                    x == 0. && z == 0.
                } else {
                    x > 0. && z > 0.
                })
            {
                return Err("expected two end points and nonzero intermediate rings");
            }
        }
        Ok(())
    }

    pub fn append(
        &self,
        mesh: &mut Mesh,
        frame: Frame,
        colors: &[Vec3],
        glow: f32,
    ) -> Result<(), &'static str> {
        let start = mesh.vertices.len();
        if start > 1_000_000 {
            return Err("vertex budget exceeded");
        }
        let arc = if self.open { PI } else { TAU };
        let (sides, rows) = self.resolution(frame);
        let size = Vec3::new(
            frame.base.x_axis.length(),
            frame.base.y_axis.length(),
            frame.base.z_axis.length(),
        );
        let mut prev = 0;
        for row in 0..=rows + 1 {
            let i = (row * (self.rings.len() - 1) + rows.div_ceil(2)) / (rows + 1);
            let [y, rx, rz, x, z] = self.rings[i];
            let current = mesh.vertices.len();
            let count = if rx == 0. {
                1
            } else {
                sides + usize::from(self.open)
            };
            let t = i as f32 * (colors.len() - 1) as f32 / (self.rings.len() - 1) as f32;
            let color = (colors[t.floor() as usize].lerp(colors[t.ceil() as usize], t.fract())
                * frame.brightness)
                .min(Vec3::ONE)
                .into();
            for j in 0..count {
                let (sin, cos) = (arc * j as f32 / sides as f32).sin_cos();
                let p = Vec3::new(x + rx * cos, y, z + rz * sin);
                // Project the same meridian on successive rings. A narrowing
                // or curved tail must not bend the grain back into a loop.
                let meridian = if count == 1 {
                    0.
                } else {
                    cos * size.x + sin * size.z * 0.76
                };
                mesh.vertices.push(Vertex {
                    position: frame.base.transform_point3(p).into(),
                    normal: Default::default(),
                    color,
                    glow,
                    surface: super::Surface::new(frame.finish, p, size, meridian),
                });
            }
            if i != 0 {
                let previous = current - prev;
                for j in 0..sides {
                    let a = prev + j % previous;
                    let b = prev + (j + 1) % previous;
                    let c = current + j % count;
                    let d = current + (j + 1) % count;
                    if a != b {
                        triangle(mesh, [a, c, b])?;
                    }
                    if c != d {
                        triangle(mesh, [c, d, b])?;
                    }
                }
            }
            prev = current;
        }
        for v in &mut mesh.vertices[start..] {
            v.normal = Vec3::from(v.normal)
                .try_normalize()
                .ok_or("invalid normal")?
                .into();
        }
        Ok(())
    }
}

fn triangle(mesh: &mut Mesh, face: [usize; 3]) -> Result<(), &'static str> {
    let [a, b, c] = face.map(|i| Vec3::from(mesh.vertices[i].position));
    let n = (b - a)
        .cross(c - a)
        .try_normalize()
        .ok_or("degenerate triangle")?;
    for index in face {
        let v = &mut mesh.vertices[index];
        v.normal = (Vec3::from(v.normal) + n).into();
        mesh.indices.push(index as u32);
    }
    Ok(())
}
