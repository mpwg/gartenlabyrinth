// SPDX-License-Identifier: AGPL-3.0-or-later
//! One-bounce reflections. Keep the environment BLAS resident. Only re-skin
//! figures near visible water, using the same poses as the main/shadow passes.
use super::*;
use glam::Vec3;
const CAPACITY: usize = 160;
const ACTOR_LOD: u8 = 2;

struct Shape {
    accel: Blas,
    desc: BlasTriangleGeometrySizeDescriptor,
    vertices: Buffer,
    indices: Buffer,
    color_offset: u32,
}

fn positions(mesh: &[topiary::Vertex]) -> Vec<[f32; 3]> {
    mesh.iter().map(|v| v.position).collect()
}

impl Shape {
    fn new(d: &Device, mesh: &topiary::Mesh, offset: u32, animated: bool) -> Self {
        let desc = BlasTriangleGeometrySizeDescriptor {
            vertex_format: VertexFormat::Float32x3,
            vertex_count: mesh.vertices.len() as u32,
            index_format: Some(IndexFormat::Uint32),
            index_count: Some(mesh.indices.len() as u32),
            flags: AccelerationStructureGeometryFlags::OPAQUE,
        };
        let accel = d.create_blas(
            &CreateBlasDescriptor {
                label: Some("Spiegelgeometrie"),
                flags: if animated {
                    AccelerationStructureFlags::PREFER_FAST_BUILD
                } else {
                    AccelerationStructureFlags::PREFER_FAST_TRACE
                },
                update_mode: AccelerationStructureUpdateMode::Build,
            },
            BlasGeometrySizeDescriptors::Triangles {
                descriptors: vec![desc.clone()],
            },
        );
        let buffer = |contents| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("Geometrie der Spiegelung"),
                contents,
                usage: BufferUsages::BLAS_INPUT | BufferUsages::COPY_DST,
            })
        };
        Self {
            accel,
            desc,
            vertices: buffer(bytemuck::cast_slice(&positions(&mesh.vertices))),
            indices: buffer(bytemuck::cast_slice(&mesh.indices)),
            color_offset: offset,
        }
    }
    fn build(&self) -> BlasBuildEntry<'_> {
        BlasBuildEntry {
            blas: &self.accel,
            geometry: BlasGeometries::TriangleGeometries(vec![BlasTriangleGeometry {
                size: &self.desc,
                vertex_buffer: &self.vertices,
                first_vertex: 0,
                vertex_stride: 12,
                index_buffer: Some(&self.indices),
                first_index: Some(0),
                transform_buffer: None,
                transform_buffer_offset: None,
            }]),
        }
    }
    fn instance(&self, instance: &Placement) -> TlasInstance {
        let [x, y, z] = instance.point;
        let [c, s] = instance.rotation.map(|v| v * instance.scale);
        let mut i = TlasInstance::from_blas_transformed(
            &self.accel,
            [c, 0., -s, x, 0., instance.scale, 0., y, s, 0., c, z],
        );
        i.custom_data = self.color_offset;
        i
    }
}

pub(super) struct Reflections {
    pub pass: Pass,
    objects: BTreeMap<String, Vec<Shape>>,
    world: Tlas,
    count: usize,
}

/// Pre-baked pigment per triangle. Instance custom data is its range start.
fn pigments(mesh: &topiary::Mesh, out: &mut Vec<[u8; 4]>) {
    for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
        let mut rgb = Vec3::ZERO;
        let mut glow = 0.;
        for index in [a, b, c] {
            let v = mesh.vertices[index as usize];
            rgb += Vec3::from(v.color) * (0.88 + 0.12 * v.normal[1]);
            glow += v.glow;
        }
        out.push((rgb.extend(glow) * 85.).to_array().map(|c| c as u8));
    }
}

impl Reflections {
    pub fn new(
        ctx: &Context,
        library: &Library,
        scene: &Scene,
        lit: &[BindingResource],
        pipeline: RenderPipeline,
    ) -> Self {
        let d = &ctx.device;
        let mut objects = BTreeMap::new();
        let mut colors = Vec::new();
        let mut encoder = d.create_command_encoder(&Default::default());
        let names = [
            "star_cottage",
            "bell_cottage",
            "garden_lamp",
            "honeycaps",
            "mushroom",
            "rose_arch",
            "chime",
            "giant_cap",
            "mossrock",
            "heartwood",
            "sky_island",
            "dragon_bud",
            "willow",
            "oak",
            "gate",
            "mill",
            "fountain",
            "bell",
            "tree",
            "hedge0",
            "hedge1",
            "hedge2",
            "hedge3",
        ];
        for name in names
            .into_iter()
            .chain(scene.planting.animal_scales.keys().map(String::as_str))
        {
            let actor = scene.planting.animal_scales.contains_key(name);
            let Some(mesh) = library.mesh_at(name, 0., if actor { ACTOR_LOD } else { 0 }) else {
                continue;
            };
            let offset = colors.len() as u32;
            pigments(&mesh, &mut colors);
            let shapes = (0..if actor { 2 } else { 1 })
                .map(|_| Shape::new(d, &mesh, offset, actor))
                .collect::<Vec<_>>();
            if !actor {
                encoder.build_acceleration_structures([&shapes[0].build()], []);
            }
            objects.insert(name.to_owned(), shapes);
        }
        ctx.queue.submit([encoder.finish()]);
        let palette = d.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("Farben am Wasser"),
            usage: BufferUsages::STORAGE,
            contents: bytemuck::cast_slice(&colors),
        });
        let world = d.create_tlas(&CreateTlasDescriptor {
            label: Some("Bachufer"),
            max_instances: CAPACITY as u32,
            flags: AccelerationStructureFlags::PREFER_FAST_BUILD,
            update_mode: AccelerationStructureUpdateMode::Build,
        });
        let mut bindings_rt = lit.to_vec();
        bindings_rt.extend([world.as_binding(), palette.as_entire_binding()]);
        let group = bindings(d, &pipeline, &bindings_rt);
        drop(bindings_rt);
        Self {
            pass: Pass { pipeline, group },
            objects,
            world,
            count: 0,
        }
    }

    pub fn prepare(
        &mut self,
        ctx: &Context,
        encoder: &mut CommandEncoder,
        frame: &Frame,
        lib: &Library,
    ) -> bool {
        let eye = Vec3::from_slice(&frame.camera.eye);
        let range = 12. - frame.detail.pressure * 4.;
        let water = frame
            .groups
            .iter()
            .filter(|(k, _)| matches!(k.as_str(), "ford" | "brook"))
            .flat_map(|(_, v)| v)
            .any(|p| {
                eye.distance(Vec3::from(p.point)) < range && frame.camera.visible(p.point, 1.8)
            });
        if !water {
            return false;
        }
        let mut n = 0;
        let mut builds = Vec::new();
        let mut instances = Vec::new();
        for (name, shapes) in &self.objects {
            let Some(group) = frame.groups.get(name) else {
                continue;
            };
            let mut used = 0;
            for (j, p) in group.iter().enumerate() {
                let dist = eye.distance_squared(Vec3::from(p.point));
                if dist > (range + 3.).powi(2) {
                    continue;
                }
                if let Some(poses) = frame.poses.get(name) {
                    if used >= shapes.len() || dist > range.powi(2) {
                        continue;
                    }
                    let shape = &shapes[used];
                    let verts = poses[j].vertices_at(lib, name, ACTOR_LOD);
                    ctx.queue.write_buffer(
                        &shape.vertices,
                        0,
                        bytemuck::cast_slice(&positions(&verts)),
                    );
                    builds.push(shape.build());
                    self.world[n] = Some(shape.instance(p));
                    used += 1;
                    n += 1;
                } else {
                    instances.push((dist, &shapes[0], p));
                }
            }
        }
        instances.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (_, shape, p) in instances.into_iter().take(CAPACITY - n) {
            self.world[n] = Some(shape.instance(p));
            n += 1;
        }
        if n == 0 {
            return false;
        }
        for i in n..self.count {
            self.world[i] = None;
        }
        self.count = n;
        encoder.build_acceleration_structures(&builds, [&self.world]);
        true
    }
}
