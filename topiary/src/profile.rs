// SPDX-License-Identifier: AGPL-3.0-or-later
use super::{Frame, Mesh, Vec3, Vertex};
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
        let mut prev = 0;
        for (i, &[y, rx, rz, x, z]) in self.rings.iter().enumerate() {
            let current = mesh.vertices.len();
            let count = if rx == 0. {
                1
            } else {
                self.sides + usize::from(self.open)
            };
            let t = i as f32 * (colors.len() - 1) as f32 / (self.rings.len() - 1) as f32;
            let color = (colors[t.floor() as usize].lerp(colors[t.ceil() as usize], t.fract())
                * frame.brightness)
                .min(Vec3::ONE)
                .into();
            for j in 0..count {
                let (sin, cos) = (arc * j as f32 / self.sides as f32).sin_cos();
                let p = Vec3::new(x + rx * cos, y, z + rz * sin);
                mesh.vertices.push(Vertex {
                    position: frame.base.transform_point3(p).into(),
                    normal: Default::default(),
                    color,
                    glow,
                });
            }
            if i != 0 {
                let previous = current - prev;
                for j in 0..self.sides {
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
