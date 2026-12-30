// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each posed guard hair supports a small fan of finer curved shafts. Keep
//! the animated guides for the shadow map and reflections at every distance.
use super::*;
use glam::Vec3;
use topiary::{Finish, Vertex};

const FAN: u32 = 9;
const SHAFT: [u16; 15] = [0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5, 4, 5, 6];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Guide {
    root_seed: [f32; 4],
    axis_width: [f32; 4],
    normal_lag: [f32; 4],
    pigment_density: [f32; 4],
}

impl Guide {
    pub fn layout() -> VertexBufferLayout<'static> {
        VertexBufferLayout {
            array_stride: size_of::<Self>() as u64,
            step_mode: VertexStepMode::Instance,
            attributes: &const {
                vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4]
            },
        }
    }
}

pub(super) struct Coat {
    pass: Pass,
    template: Buffer,
    stream: Stream,
    guides: Vec<Guide>,
    batches: Vec<(std::ops::Range<u32>, u32)>,
    #[cfg(test)]
    pub disabled: bool,
}

impl Coat {
    pub fn new(device: &Device, pass: Pass) -> Self {
        let template: Vec<u16> = (0..FAN as u16)
            .flat_map(|strand| SHAFT.map(|i| i + 7 * strand))
            .collect();
        Self {
            pass,
            template: device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("coat"),
                contents: bytemuck::cast_slice(&template),
                usage: BufferUsages::INDEX,
            }),
            stream: Stream::default(),
            guides: Vec::new(),
            batches: Vec::new(),
            #[cfg(test)]
            disabled: false,
        }
    }

    pub fn clear(&mut self) {
        self.guides.clear();
        self.batches.clear();
    }

    pub fn gather(
        &mut self,
        vertices: &[Vertex],
        access: &[f32],
        instance: Placement,
        eye: Vec3,
        density: f32,
        lag: f32,
    ) {
        #[cfg(test)]
        if self.disabled {
            return;
        }
        if density <= 0. {
            return;
        }
        let first = self.guides.len() as u32;
        let [c, s] = instance.rotation;
        let rotate = |p: Vec3| Vec3::new(p.x * c - p.z * s, p.y, p.z * c + p.x * s);
        for (i, tip) in vertices.iter().enumerate() {
            if tip.surface.finish != Finish::Strand || tip.surface.grain[1] != 1. {
                continue;
            }
            let a = &vertices[i - 2];
            let b = &vertices[i - 1];
            let left = Vec3::from(a.position);
            let right = Vec3::from(b.position);
            let base = (left + right) * 0.5;
            let root = Vec3::from(instance.point) + rotate(base) * instance.scale;
            let normal = rotate((Vec3::from(a.normal) + Vec3::from(b.normal)).normalize());
            let view = eye - root;
            // Keep grazing and backlit hairs that can extend past the contour.
            if normal.dot(view) < -0.5 * view.length() {
                continue;
            }
            let axis = rotate(Vec3::from(tip.position) - base) * instance.scale;
            let pigment = Vec3::from(a.color) * (access[i - 2] * instance.tint);
            self.guides.push(Guide {
                root_seed: root.extend(i as f32).into(),
                axis_width: axis.extend(left.distance(right) * instance.scale).into(),
                normal_lag: normal.extend(lag).into(),
                pigment_density: pigment.extend(density).into(),
            });
        }
        let end = self.guides.len() as u32;
        if end > first {
            self.batches
                .push((first..end, SHAFT.len() as u32 * density.ceil() as u32));
        }
    }

    #[cfg(all(test, target_os = "macos"))]
    pub fn strands(&self) -> usize {
        self.batches
            .iter()
            .map(|(range, count)| range.len() * (*count as usize / SHAFT.len()))
            .sum()
    }

    pub fn draw(&mut self, ctx: &Context, pass: &mut RenderPass) {
        if self.guides.is_empty() {
            return;
        }
        self.pass.set(pass);
        pass.set_index_buffer(self.template.slice(..), IndexFormat::Uint16);
        pass.set_vertex_buffer(0, self.stream.upload(ctx, &self.guides).slice(..));
        for (range, count) in &self.batches {
            pass.draw_indexed(0..*count, 0, range.clone());
        }
    }
}

pub(super) fn coverage(lod: u8, pixels: f32, pressure: f32, profile: usize) -> f32 {
    if lod > 1 {
        return 0.;
    }
    ((pixels - 76.) / 26.).clamp(0., [FAN as f32, 2., 3.][profile]) * (1. - pressure * 0.62)
}

#[test]
fn short_coat_keeps_a_continuous_budget_without_far_hairs() {
    assert_eq!(coverage(0, 320., 0., 0), FAN as f32);
    assert_eq!(coverage(2, 90., 0., 0), 0.);
    for profile in 0..3 {
        let close = coverage(0, 400., 0., profile);
        let busy = coverage(0, 400., 1., profile);
        assert!(close > busy && busy > 0.);
        assert!(coverage(1, 89., 0., profile) < 1.);
        assert_eq!(coverage(1, 75., 0., profile), 0.);
    }
}
