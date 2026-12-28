// SPDX-License-Identifier: AGPL-3.0-or-later
use glam::{Mat3, Vec2, Vec3};

const SIDE: usize = 128;
const AXES: usize = 9;
// Finite sentinels keep an empty pixel harmless even at zero cosine.
const CLEAR: Vec2 = Vec2::new(SIDE as f32, -1.);

/// Cosine-weighted sky visibility in model space. Each orthographic projection
/// records both extremes of depth, covering two opposite viewing directions.
pub(super) fn accessibility(mesh: &topiary::Mesh) -> Vec<f32> {
    let count = mesh.vertices.len();
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for v in &mesh.vertices {
        let p = Vec3::from(v.position);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let diameter = (hi - lo).length();
    if mesh.indices.is_empty() || diameter == 0. {
        return vec![1.; count];
    }
    let center = (hi + lo) * 0.5;
    // Fit the bounding sphere with a one-pixel margin for all orientations.
    let scale = (SIDE - 3) as f32 / diameter;
    let offset = Vec3::splat((SIDE - 1) as f32 * 0.5);
    let mut projected = vec![Vec3::ZERO; count];
    let mut depth = vec![CLEAR; SIDE * SIDE];
    let mut sums = vec![Vec2::ZERO; count];
    let golden_angle = std::f32::consts::PI * (3. - 5f32.sqrt());
    for i in 0..AXES {
        let y = (i as f32 + 0.5) / AXES as f32;
        let radius = (1. - y * y).sqrt();
        let (sin, cos) = (i as f32 * golden_angle).sin_cos();
        let axis = Vec3::new(radius * cos, y, radius * sin);
        let (u, v) = axis.any_orthonormal_pair();
        let projection = Mat3::from_cols(u, v, axis).transpose() * scale;
        for (p, vertex) in projected.iter_mut().zip(&mesh.vertices) {
            *p = projection * (Vec3::from(vertex.position) - center) + offset;
        }
        depth.fill(CLEAR);
        for tri in mesh.indices.as_chunks::<3>().0 {
            rasterize(&mut depth, tri.map(|index| projected[index as usize]));
        }
        for ((sum, p), vertex) in sums.iter_mut().zip(&projected).zip(&mesh.vertices) {
            let cosine = axis.dot(Vec3::from(vertex.normal));
            let range = depth[p.y.round() as usize * SIDE + p.x.round() as usize];
            let front = if cosine > 0. { range.y } else { range.x };
            // Compare in the normal direction so grazing views don't shadow a
            // flat surface. Fade in beyond the half-diagonal of a raster pixel.
            let gap = (front - p.z) * cosine;
            let blocked = (gap - 0.75).clamp(0., 1.);
            *sum += Vec2::new(blocked, 1.) * cosine.abs();
        }
    }
    sums.into_iter()
        .map(|sum| 1. - 0.38 * (sum.x / sum.y.max(f32::EPSILON)))
        .collect()
}

fn rasterize(depth: &mut [Vec2], [a, b, c]: [Vec3; 3]) {
    let lo = a.min(b).min(c).ceil();
    let hi = a.max(b).max(c).floor();
    if lo.x > hi.x || lo.y > hi.y {
        return;
    }
    let ab = b - a;
    let ac = c - a;
    let area = ab.truncate().perp_dot(ac.truncate());
    if area.abs() < f32::EPSILON {
        return;
    }
    // Barycentric increments per pixel along each screen axis.
    let dx = Vec2::new(ac.y, -ab.y) / area;
    let dy = Vec2::new(-ac.x, ab.x) / area;
    for y in lo.y as usize..=hi.y as usize {
        let row = y * SIDE;
        let mut uv = dx * (lo.x - a.x) + dy * (y as f32 - a.y);
        for range in &mut depth[row + lo.x as usize..=row + hi.x as usize] {
            if uv.x >= 0. && uv.y >= 0. && uv.x + uv.y <= 1. {
                let z = a.z + ab.z * uv.x + ac.z * uv.y;
                range.x = range.x.min(z);
                range.y = range.y.max(z);
            }
            uv += dx;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use topiary::{Mesh, Vertex};

    fn vertex(position: Vec3, normal: Vec3) -> Vertex {
        Vertex {
            position: position.into(),
            normal: normal.into(),
            color: [1.; 3],
            glow: 0.,
            surface: Default::default(),
        }
    }

    fn canopy() -> Mesh {
        let mut mesh = Mesh {
            vertices: [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
                .map(|(x, z)| vertex(Vec3::new(x, 0., z), Vec3::Y))
                .into(),
            indices: vec![0, 2, 1, 0, 3, 2],
        };
        // Probe the same point below the canopy with three surface orientations.
        for normal in [Vec3::Y, Vec3::X, Vec3::NEG_Y] {
            mesh.vertices.push(vertex(-0.2 * Vec3::Y, normal));
        }
        mesh
    }

    #[test]
    fn a_canopy_only_darkens_surfaces_facing_it() {
        let light = accessibility(&canopy());
        assert_eq!(light.len(), 7);
        assert!((0.62..0.72).contains(&light[4]), "{light:?}");
        assert!((0.74..0.95).contains(&light[5]), "{light:?}");
        assert_eq!(light[6], 1.);
    }

    #[test]
    fn tangent_views_with_no_depth_sample_preserve_finite_light() {
        let mut mesh = canopy();
        mesh.vertices.push(vertex(-0.2 * Vec3::Y, Vec3::Z));
        let light = accessibility(&mesh);
        assert!(light.iter().all(|v| (0.62..=1.).contains(v)), "{light:?}");
    }

    #[test]
    fn bias_follows_model_scale_and_preserves_a_flat_surface() {
        let mut mesh = canopy();
        mesh.vertices.push(vertex(Vec3::ZERO, Vec3::Y));
        let expected = accessibility(&mesh);
        assert_eq!(expected[7], 1.);
        for v in &mut mesh.vertices {
            v.position = (Vec3::from(v.position) * 0.125 + Vec3::ONE).into();
        }
        mesh.indices.reverse();
        for (a, b) in accessibility(&mesh).into_iter().zip(expected) {
            assert!((a - b).abs() < 0.001);
        }
    }
}
