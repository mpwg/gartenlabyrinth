// SPDX-License-Identifier: AGPL-3.0-or-later
use crate::{
    scene::{Camera, Frame, Instance as Placement, Quality, Scene},
    session::Session,
    ui::{Atlas, Mark, Overlay},
};
use bytemuck::{Pod, Zeroable};
use std::{collections::BTreeMap, mem::size_of, sync::Arc};
use topiary::Library;
use wgpu::{util::DeviceExt, *};
use winit::window::Window;
mod budget;
mod coat;
mod fauna;
mod occlusion;
mod pipeline;
mod reflection;
mod textures;
use pipeline::*;
const DEPTH: TextureFormat = TextureFormat::Depth24Plus;
const COLOR: TextureFormat = TextureFormat::Rgba8Unorm;
type Reader<'a> = dyn Fn(&str) -> Result<Vec<u8>, String> + 'a;

fn instance() -> Instance {
    let mut d = InstanceDescriptor::new_without_display_handle();
    d.backends = if cfg!(target_os = "android") {
        Backends::VULKAN
    } else {
        Backends::METAL
    };
    Instance::new(d)
}
struct Context {
    device: Device,
    queue: Queue,
    adapter: Adapter,
}
impl Context {
    fn new(i: &Instance, surface: Option<&Surface>) -> Result<Self, String> {
        let adapter = pollster::block_on(i.request_adapter(&RequestAdapterOptions {
            compatible_surface: surface,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let timestamps = adapter.features() & Features::TIMESTAMP_QUERY;
        let mut desc = DeviceDescriptor {
            required_features: timestamps,
            required_limits: Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        };
        let ray_query = cfg!(target_os = "macos")
            && std::env::var_os("GARTEN_NO_RT").is_none()
            && adapter
                .features()
                .contains(Features::EXPERIMENTAL_RAY_QUERY);
        let rt_device = if ray_query {
            desc.required_features |= Features::EXPERIMENTAL_RAY_QUERY;
            desc.required_limits = desc
                .required_limits
                .using_acceleration_structure_values(adapter.limits());
            // SAFETY: opt in only for the checked native path. Only our packaged
            // water shader issues opaque, bounded queries on validated BLAS data.
            desc.experimental_features = unsafe { ExperimentalFeatures::enabled() };
            pollster::block_on(adapter.request_device(&desc))
                .map_err(|e| eprintln!("Raytracing nicht verfügbar: {e}"))
                .ok()
        } else {
            None
        };
        let (device, queue) = match rt_device {
            Some(pair) => pair,
            None => pollster::block_on(adapter.request_device(&DeviceDescriptor {
                required_features: timestamps,
                required_limits: Limits::downlevel_defaults().using_resolution(adapter.limits()),
                ..Default::default()
            }))
            .map_err(|e| e.to_string())?,
        };
        Ok(Self {
            device,
            queue,
            adapter,
        })
    }
    fn texture(
        &self,
        size: [u32; 2],
        format: TextureFormat,
        samples: u32,
        usage: TextureUsages,
        data: Option<&[u8]>,
    ) -> Texture {
        let desc = TextureDescriptor {
            label: None,
            size: Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        if let Some(bytes) = data {
            self.device.create_texture_with_data(
                &self.queue,
                &desc,
                util::TextureDataOrder::LayerMajor,
                bytes,
            )
        } else {
            self.device.create_texture(&desc)
        }
    }
    fn view(
        &self,
        size: [u32; 2],
        format: TextureFormat,
        samples: u32,
        sampled: bool,
    ) -> TextureView {
        let usage = TextureUsages::RENDER_ATTACHMENT
            | if sampled {
                TextureUsages::TEXTURE_BINDING
            } else {
                TextureUsages::empty()
            };
        self.texture(size, format, samples, usage, None)
            .create_view(&Default::default())
    }
}
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Point {
    position: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    glow: f32,
    surface: [f32; 3],
}
fn points(vertices: &[topiary::Vertex], name: &str, access: &[f32]) -> Vec<Point> {
    assert_eq!(access.len(), vertices.len());
    vertices
        .iter()
        .zip(access)
        .map(|(v, light)| Point {
            position: v.position,
            normal: v.normal,
            color: v.color.map(|c| c * light),
            glow: v.glow,
            surface: [
                0.,
                0.,
                match name {
                    s if s.starts_with("hedge") => 2.,
                    "rabbit" | "fox" | "squirrel" | "stag" | "bird" | "frog" => 8.,
                    "pebble" | "mossrock" | "sky_island" => 9.,
                    "tree" | "oak" | "willow" | "mill" | "rose_arch" | "weak" | "cut"
                    | "heartwood" | "heartwood_bough" | "heartwood_face" | "heartwood_lids"
                    | "fountain" => 12.,
                    "giant_cap" | "mushroom" | "garden_lamp" | "honeycaps" => 13.,
                    "briar" | "lacecap" | "petals" | "daisies" | "sky_bloom" | "dragon_bud"
                    | "dragon_bracts" => 14.,
                    "laurel" => 15.,
                    "chime" | "wisteria" => 17.,
                    "windpetal" => 18.,
                    "sungrass" | "grass" | "flowers0" | "flowers1" | "flowers2" | "flowers3" => 19.,
                    "star_cottage" | "bell_cottage" => 20.,
                    "petal_dragon" | "dragon_glider" => 22.,
                    "sky_water" | "sky_drop" => 23.,
                    _ => 0.,
                },
            ],
        })
        .collect()
}
struct Geometry {
    radius: f32,
    vertices: Buffer,
    indices: Buffer,
    count: u32,
    pose: Option<u32>,
    accessibility: Vec<f32>,
}
impl Geometry {
    fn new(d: &Device, verts: &[Point], indices: &[u32], animated: bool) -> Self {
        let make = |contents, usage| {
            d.create_buffer_init(&util::BufferInitDescriptor {
                label: None,
                contents,
                usage,
            })
        };
        Self {
            // Include wind displacement and the animated envelope.
            radius: verts
                .iter()
                .map(|p| glam::Vec3::from(p.position).length())
                .fold(0., f32::max)
                * if animated { 1.6 } else { 1.22 },
            vertices: make(
                bytemuck::cast_slice(verts),
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            ),
            indices: make(bytemuck::cast_slice(indices), BufferUsages::INDEX),
            count: indices.len() as u32,
            pose: animated.then_some(0),
            accessibility: Vec::new(),
        }
    }
}
#[derive(Default)]
struct Stream(Option<Buffer>);
impl Stream {
    fn upload<T: Pod>(&mut self, ctx: &Context, data: &[T]) -> &Buffer {
        let bytes = bytemuck::cast_slice(data);
        if self
            .0
            .as_ref()
            .is_none_or(|b| b.size() < bytes.len() as u64)
        {
            self.0 = Some(ctx.device.create_buffer(&BufferDescriptor {
                label: None,
                size: bytes.len().next_power_of_two() as u64,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let b = self.0.as_ref().unwrap();
        ctx.queue.write_buffer(b, 0, bytes);
        b
    }
}
struct Compositor {
    pipeline: RenderPipeline,
    atlas: Atlas,
    font: TextureView,
    sampler: Sampler,
    menu: BindGroup,
    ratio: f32,
    stream: Stream,
}
fn bindings(d: &Device, p: &RenderPipeline, resources: &[BindingResource]) -> BindGroup {
    let entries: Vec<_> = resources
        .iter()
        .enumerate()
        .map(|(i, r)| BindGroupEntry {
            binding: i as u32,
            resource: r.clone(),
        })
        .collect();
    d.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &p.get_bind_group_layout(0),
        entries: &entries,
    })
}
impl Compositor {
    fn new(ctx: &Context, format: TextureFormat, read: &Reader) -> Result<Self, String> {
        let d = &ctx.device;
        let source = String::from_utf8(read("shaders/ui.wgsl")?).map_err(|e| e.to_string())?;
        validate("ui.wgsl", &source, false)?;
        let pipeline = checked(d, || ui_pipeline(d, format, source))?;
        let atlas = Atlas::bake(
            read("ui/DMSerifDisplay-Regular.ttf")?,
            read("ui/Lato-Bold.ttf")?,
        )?;
        let font = ctx
            .texture(
                [atlas.side; 2],
                TextureFormat::R8Unorm,
                1,
                TextureUsages::TEXTURE_BINDING,
                Some(&atlas.pixels),
            )
            .create_view(&Default::default());
        let sampler = d.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let mut png = png::Decoder::new(std::io::Cursor::new(read("ui/garden.png")?))
            .read_info()
            .map_err(|e| e.to_string())?;
        let mut pixels = vec![0; png.output_buffer_size().ok_or("Titelbild zu groß")?];
        let info = png.next_frame(&mut pixels).map_err(|e| e.to_string())?;
        let rgba = match info.color_type {
            png::ColorType::Rgb => pixels
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::Rgba => pixels,
            _ => return Err("ui/garden.png: RGB oder RGBA erforderlich".into()),
        };
        let cover = ctx
            .texture(
                [info.width, info.height],
                COLOR,
                1,
                TextureUsages::TEXTURE_BINDING,
                Some(&rgba),
            )
            .create_view(&Default::default());
        let menu = bindings(
            d,
            &pipeline,
            &[
                BindingResource::TextureView(&cover),
                BindingResource::TextureView(&font),
                BindingResource::Sampler(&sampler),
            ],
        );
        Ok(Self {
            pipeline,
            atlas,
            font,
            sampler,
            menu,
            ratio: info.width as f32 / info.height as f32,
            stream: Stream::default(),
        })
    }
    fn background(&self, res: [u32; 2], play: bool) -> [Mark; 6] {
        let [w, h] = res.map(|n| n as f32);
        let ratio = if play { 1. } else { self.ratio * h / w };
        [[0., 0.], [1., 0.], [1., 1.], [1., 1.], [0., 1.], [0., 0.]].map(|[u, v]| Mark {
            xy: [2. * u - 1., 1. - 2. * v],
            uv: [
                (u - 0.5) / ratio.max(1.) + 0.5,
                (v - 0.5) * ratio.min(1.) + 0.5,
            ],
            color: [1.; 4],
            box_data: [w, h, if play { -3. } else { -2. }, 0.],
        })
    }
}
struct Targets {
    size: [u32; 2],
    depth: TextureView,
    msaa: Option<TextureView>,
    frame: TextureView,
    group: BindGroup,
}
impl Targets {
    fn new(ctx: &Context, ui: &Compositor, size: [u32; 2], q: Quality) -> Self {
        let res = size.map(|n| (n as f32 * q.scale).round().max(1.) as u32);
        let depth = ctx.view(res, DEPTH, q.samples, false);
        let msaa = (q.samples > 1).then(|| ctx.view(res, COLOR, q.samples, false));
        let frame = ctx.view(res, COLOR, 1, true);
        let group = bindings(
            &ctx.device,
            &ui.pipeline,
            &[
                BindingResource::TextureView(&frame),
                BindingResource::TextureView(&ui.font),
                BindingResource::Sampler(&ui.sampler),
            ],
        );
        Self {
            size,
            depth,
            msaa,
            frame,
            group,
        }
    }
}
struct Pass {
    pipeline: RenderPipeline,
    group: BindGroup,
}
impl Pass {
    fn set(&self, pass: &mut RenderPass) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
    }
}
struct Renderer {
    ctx: Context,
    profile: usize,
    detail: crate::scene::Detail,
    budget: budget::Budget,
    timer: Option<budget::Timer>,
    scene: Scene,
    library: Library,
    geometry: BTreeMap<String, Geometry>,
    camera: Buffer,
    shadow: TextureView,
    casts: Pass,
    sky: Pass,
    garden: Pass,
    coat: coat::Coat,
    reflections: Option<reflection::Reflections>,
    light_fx: Pass,
    targets: Targets,
    instances: Stream,
    actors: Stream,
    ui: Compositor,
}
impl Renderer {
    fn new(
        ctx: Context,
        output: TextureFormat,
        size: [u32; 2],
        read: &Reader,
    ) -> Result<Self, String> {
        let device = ctx.device.clone();
        checked(&device, || Self::initialize(ctx, output, size, read))?
    }
    fn initialize(
        ctx: Context,
        output: TextureFormat,
        size: [u32; 2],
        read: &Reader,
    ) -> Result<Self, String> {
        let d = &ctx.device;
        let scene = Scene::parse(&read("scene.json")?)?;
        let profile = if !cfg!(target_os = "android") {
            0
        } else if ctx
            .adapter
            .get_info()
            .name
            .to_lowercase()
            .contains("adreno")
        {
            2
        } else {
            1
        };
        let q = scene.profiles[profile];
        let library = Library::load(read)?;
        let mut geometry = BTreeMap::new();
        let names = library.names();
        scene.check_models(&names)?;
        for name in names {
            if scene.planting.animal_scales.contains_key(&name) {
                fauna::load(d, &library, &name, &mut geometry)?;
                continue;
            }
            let mesh = library
                .mesh(&name, 0.)
                .ok_or_else(|| format!("Modell fehlt: {name}"))?;
            let animated = scene.animations.contains(&name);
            let access = occlusion::accessibility(&mesh);
            let mut model = Geometry::new(
                d,
                &points(&mesh.vertices, &name, &access),
                &mesh.indices,
                animated,
            );
            if animated {
                model.accessibility = access;
            }
            geometry.insert(name, model);
        }
        for shape in &scene.planting.sprays {
            let (verts, indices) = foliage(shape);
            geometry.insert(
                shape.name.clone(),
                Geometry::new(d, &verts, &indices, false),
            );
        }
        let (pool, indices) = ford_mesh();
        geometry.insert("ford".into(), Geometry::new(d, &pool, &indices, false));
        let (water, triangles) = water_mesh(&scene);
        geometry.insert("brook".into(), Geometry::new(d, &water, &triangles, false));
        let path = scene.path.map(|position| Point {
            position,
            normal: glam::Vec3::Y.to_array(),
            color: [1.; 3],
            glow: 0.,
            surface: [0., 0., 1.],
        });
        geometry.insert(
            "path".into(),
            Geometry::new(d, &path, &[0, 1, 2, 2, 3, 0], false),
        );
        let ui = Compositor::new(&ctx, output, read)?;
        let targets = Targets::new(&ctx, &ui, size, q);
        let camera = d.create_buffer(&BufferDescriptor {
            label: Some("Kamera"),
            size: size_of::<Camera>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow = ctx.view([q.shadow; 2], DEPTH, 1, true);
        let sampler = d.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let mut source =
            String::from_utf8(read("shaders/garden.wgsl")?).map_err(|e| e.to_string())?;
        source
            .push_str(&String::from_utf8(read("shaders/fauna.wgsl")?).map_err(|e| e.to_string())?);
        source.push_str(&String::from_utf8(read("shaders/coat.wgsl")?).map_err(|e| e.to_string())?);
        validate("garden.wgsl + fauna.wgsl + coat.wgsl", &source, false)?;
        let [cast, cloud, lit, effects, fibres] =
            checked(d, || scene_pipelines(d, q.samples, source.clone()))?;
        let single = |pipeline| Pass {
            group: bindings(d, &pipeline, &[camera.as_entire_binding()]),
            pipeline,
        };
        let fabric = d.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });
        let mut maps = Vec::new();
        for name in &scene.planting.textures {
            let path = format!("textures/{name}.png");
            maps.push(
                textures::texture(&ctx, &read(&path)?, scene.planting.limits[profile])
                    .map_err(|e| format!("{path}: {e}"))?,
            );
        }
        let casts = Pass {
            group: bindings(
                d,
                &cast,
                &[
                    camera.as_entire_binding(),
                    BindingResource::TextureView(&maps[2]),
                    BindingResource::TextureView(&maps[3]),
                    BindingResource::Sampler(&fabric),
                ],
            ),
            pipeline: cast,
        };
        let light_fx = single(effects);
        let sky = single(cloud);
        let materials = [
            camera.as_entire_binding(),
            BindingResource::TextureView(&maps[2]),
            BindingResource::TextureView(&maps[3]),
            BindingResource::Sampler(&fabric),
            BindingResource::TextureView(&shadow),
            BindingResource::Sampler(&sampler),
            BindingResource::TextureView(&maps[0]),
            BindingResource::TextureView(&maps[1]),
        ];
        let garden = Pass {
            group: bindings(d, &lit, &materials),
            pipeline: lit,
        };
        let coat = coat::Coat::new(
            d,
            Pass {
                group: bindings(d, &fibres, &materials),
                pipeline: fibres,
            },
        );
        let mut reflections = None;
        if d.features().contains(Features::EXPERIMENTAL_RAY_QUERY) && q.samples > 1 {
            let build_water = || -> Result<_, String> {
                let ray = String::from_utf8(read("shaders/reflection.wgsl")?)
                    .map_err(|e| e.to_string())?;
                let src = ray_source(&source, &ray);
                validate("reflection.wgsl", &src, true)?;
                let rt = checked(d, || water_pipeline(d, q.samples, src))?;
                checked(d, || {
                    reflection::Reflections::new(&ctx, &library, &scene, &materials, rt)
                })
            };
            match build_water() {
                Ok(rt) => reflections = Some(rt),
                Err(reason) => eprintln!("Wasserspiegelung ohne Raytracing: {reason}"),
            }
        }
        #[cfg(test)]
        if std::env::var_os("GARTEN_REQUIRE_RT").is_some() && q.samples > 1 {
            assert!(
                reflections.is_some(),
                "Metal-Raytracing wird für diesen Test benötigt"
            );
        }
        let timer = budget::Timer::new(&ctx);
        Ok(Self {
            ctx,
            profile,
            detail: Default::default(),
            budget: Default::default(),
            timer,
            scene,
            library,
            geometry,
            camera,
            shadow,
            casts,
            light_fx,
            sky,
            garden,
            coat,
            reflections,
            targets,
            instances: Stream::default(),
            actors: Stream::default(),
            ui,
        })
    }
    fn world(&mut self, encoder: &mut CommandEncoder, frame: Frame) -> Result<(), String> {
        let ctx = &self.ctx;
        ctx.queue
            .write_buffer(&self.camera, 0, bytemuck::bytes_of(&frame.camera));
        let mut records: Vec<Placement> = Vec::new();
        let mut batches = Vec::new();
        let mut casters = Vec::new();
        let mut moving = Vec::new();
        let pose = frame.camera.eye[3].to_bits();
        let use_rt = self
            .reflections
            .as_mut()
            .is_some_and(|rt| rt.prepare(ctx, encoder, &frame, &self.library));
        self.detail = frame.detail;
        self.coat.clear();
        for (name, group) in frame.groups {
            if let Some(poses) = frame.poses.get(&name) {
                // Both passes share the exact same mesh and per-animal stride.
                assert_eq!(poses.len(), group.len());
                for ((pose, instance), &(level, pixels)) in
                    poses.iter().zip(group).zip(&frame.levels[&name])
                {
                    if !frame.camera.visible(instance.point, 1.6 * instance.scale)
                        && glam::Vec3::from(instance.point)
                            .distance_squared(glam::Vec3::from_slice(&frame.camera.eye))
                            > 8. * 8.
                    {
                        continue;
                    }
                    let start = records.len() as u32;
                    let base = Some(moving.len() as i32);
                    let key = fauna::key(&name, level);
                    let verts = pose.vertices_at(&self.library, &name, level);
                    fauna::append(
                        &mut moving,
                        &verts,
                        &self.geometry[&key].accessibility,
                        pixels,
                    );
                    if frame.camera.visible(instance.point, 1.6 * instance.scale) {
                        self.coat.gather(
                            &verts,
                            &self.geometry[&key].accessibility,
                            instance,
                            glam::Vec3::from_slice(&frame.camera.eye),
                            coat::coverage(level, pixels, self.detail.pressure, self.profile),
                            pose.coat_lag(),
                        );
                    }
                    records.push(instance);
                    batches.push((key, start..start + 1, base, start + 1));
                }
                continue;
            }
            let model = self
                .geometry
                .get_mut(&name)
                .ok_or_else(|| format!("Modell fehlt: {name}"))?;
            if model.pose.is_some_and(|p| p != pose) {
                let mesh = self.library.mesh(&name, frame.camera.eye[3]).unwrap();
                ctx.queue.write_buffer(
                    &model.vertices,
                    0,
                    bytemuck::cast_slice(&points(&mesh.vertices, &name, &model.accessibility)),
                );
                model.pose = Some(pose);
            }
            // The camera and sunlight see different instances. Keep nearby
            // off-screen casters, but exclude them from the colour pass.
            let start = records.len() as u32;
            for instance in group {
                let r = model.radius * instance.scale + 0.24;
                if frame.camera.visible(instance.point, r) {
                    records.push(instance);
                } else if !matches!(
                    name.as_str(),
                    "contact" | "wisp" | "spangle" | "brook" | "ford" | "path" | "pebble" | "spore"
                ) && frame.camera.visible(instance.point, r + 4.)
                {
                    casters.push(instance);
                }
            }
            let end = records.len() as u32;
            if start != end || !casters.is_empty() {
                records.append(&mut casters);
                batches.push((name, start..end, None, records.len() as u32));
            }
        }
        let instance_data = self.instances.upload(ctx, &records);
        let actors = (!moving.is_empty()).then(|| self.actors.upload(ctx, &moving));
        let t = &self.targets;
        for shadow in [true, false] {
            let color = attachment(
                t.msaa.as_ref().unwrap_or(&t.frame),
                t.msaa.as_ref().map(|_| &t.frame),
            );
            let colors = [Some(color)];
            let depth = RenderPassDepthStencilAttachment {
                view: if shadow { &self.shadow } else { &t.depth },
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: if shadow {
                        StoreOp::Store
                    } else {
                        StoreOp::Discard
                    },
                }),
                stencil_ops: None,
            };
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(if shadow { "Schatten" } else { "Garten" }),
                color_attachments: if shadow { &[] } else { &colors },
                depth_stencil_attachment: Some(depth),
                timestamp_writes: if shadow {
                    self.timer.as_ref().and_then(|t| t.writes(true))
                } else {
                    None
                },
                ..Default::default()
            });
            if shadow {
                self.casts.set(&mut pass)
            } else {
                self.garden.set(&mut pass)
            }
            pass.set_vertex_buffer(1, instance_data.slice(..));
            let draw = |pass: &mut RenderPass,
                        name: &str,
                        range: std::ops::Range<u32>,
                        base: Option<i32>| {
                let g = &self.geometry[name];
                let vertices = if base.is_some() {
                    actors.unwrap()
                } else {
                    &g.vertices
                };
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(g.indices.slice(..), IndexFormat::Uint32);
                pass.draw_indexed(0..g.count, base.unwrap_or(0), range);
            };
            for (name, range, base, shadow_end) in &batches {
                if matches!(name.as_str(), "contact" | "spangle" | "wisp") {
                    continue;
                }
                if use_rt && matches!(name.as_str(), "brook" | "ford") {
                    continue;
                }
                if shadow
                    && matches!(
                        name.as_str(),
                        "path" | "pebble" | "spore" | "brook" | "ford"
                    )
                {
                    continue;
                }
                let end = if shadow { *shadow_end } else { range.end };
                if end > range.start {
                    draw(&mut pass, name, range.start..end, *base);
                }
            }
            if !shadow {
                if use_rt {
                    self.reflections.as_ref().unwrap().pass.set(&mut pass);
                    for (name, range, base, _) in &batches {
                        if matches!(name.as_str(), "brook" | "ford") {
                            draw(&mut pass, name, range.clone(), *base);
                        }
                    }
                }
                self.coat.draw(ctx, &mut pass);
                self.sky.set(&mut pass);
                pass.draw(0..3, 0..1);
                self.light_fx.set(&mut pass);
                for (name, range, base, _) in &batches {
                    if matches!(name.as_str(), "contact" | "spangle" | "wisp") {
                        draw(&mut pass, name, range.clone(), *base);
                    }
                }
            }
        }
        Ok(())
    }
    fn render(
        &mut self,
        out: &TextureView,
        s: &Session,
        mouse: Option<[f32; 2]>,
        touch: bool,
    ) -> Result<Overlay, String> {
        let mut encoder = self.ctx.device.create_command_encoder(&Default::default());
        let size = self.targets.size;
        let [w, h, _] = s.layout.view(size);
        if let Some((g, stride, surge)) = s.render_game() {
            if s.page == crate::session::Page::Play {
                let previous = self.budget.scale();
                let gpu = self.timer.as_mut().and_then(budget::Timer::sample);
                self.budget
                    .update(s.frame_interval_ms, s.frame_budget_ms, gpu);
                if previous != self.budget.scale() {
                    let mut q = self.scene.profiles[self.profile];
                    q.scale *= self.budget.scale();
                    self.targets = Targets::new(&self.ctx, &self.ui, size, q);
                }
            }
            self.detail
                .begin(g.seed, size[1], self.profile, self.budget.pressure());
            let frame = self.scene.compose(
                g,
                w / h,
                self.profile,
                stride,
                surge / self.scene.swirl.duration,
                std::mem::take(&mut self.detail),
            );
            self.world(&mut encoder, frame)?;
        }
        let mut overlay = self.ui.atlas.paint(s, [w, h], mouse, touch);
        let play = s.game.is_some();
        #[cfg(all(test, target_os = "macos"))]
        if play && std::env::var_os("GARTEN_HIDE_HUD").is_some() {
            overlay.vertices.clear();
        }
        overlay
            .vertices
            .splice(0..0, self.ui.background(size, play));
        {
            let verts = self.ui.stream.upload(&self.ctx, &overlay.vertices);
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Menü"),
                timestamp_writes: if play {
                    self.timer.as_ref().and_then(|t| t.writes(false))
                } else {
                    None
                },
                color_attachments: &[Some(attachment(out, None))],
                ..Default::default()
            });
            pass.set_pipeline(&self.ui.pipeline);
            pass.set_bind_group(
                0,
                if play {
                    &self.targets.group
                } else {
                    &self.ui.menu
                },
                &[],
            );
            pass.set_vertex_buffer(0, verts.slice(..));
            pass.draw(0..overlay.vertices.len() as u32, 0..1);
        }
        if play && let Some(timer) = &mut self.timer {
            timer.finish(&mut encoder);
        }
        self.ctx.queue.submit([encoder.finish()]);
        Ok(overlay)
    }
}
fn attachment<'a>(
    view: &'a TextureView,
    resolve_target: Option<&'a TextureView>,
) -> RenderPassColorAttachment<'a> {
    RenderPassColorAttachment {
        view,
        resolve_target,
        depth_slice: None,
        ops: Operations {
            load: LoadOp::Clear(Color::BLACK),
            store: if resolve_target.is_none() {
                StoreOp::Store
            } else {
                StoreOp::Discard
            },
        },
    }
}
pub struct Display {
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    r: Renderer,
}
impl Display {
    pub fn new(
        window: Arc<Window>,
        read: impl Fn(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        let i = instance();
        let surface = i.create_surface(window).map_err(|e| e.to_string())?;
        let ctx = Context::new(&i, Some(&surface))?;
        let mut config = surface
            .get_default_config(&ctx.adapter, size.width.max(1), size.height.max(1))
            .ok_or("Keine kompatible Anzeigefläche")?;
        if let Some(fmt) = surface
            .get_capabilities(&ctx.adapter)
            .formats
            .into_iter()
            .find(|f| {
                matches!(
                    f,
                    TextureFormat::Rgba8UnormSrgb | TextureFormat::Bgra8UnormSrgb
                )
            })
        {
            config.format = fmt;
        }
        surface.configure(&ctx.device, &config);
        let r = Renderer::new(ctx, config.format, [config.width, config.height], &read)?;
        Ok(Self { surface, config, r })
    }
    pub fn fps(&self) -> u32 {
        self.r.scene.profiles[self.r.profile].fps
    }
    pub fn duration(&self) -> f32 {
        self.r.scene.swirl.duration
    }
    pub fn resize(&mut self, size: [u32; 2]) {
        if size.contains(&0) {
            return;
        }
        self.config.width = size[0];
        self.config.height = size[1];
        self.surface.configure(&self.r.ctx.device, &self.config);
        if size != self.r.targets.size {
            self.r.budget = budget::Budget::default();
            self.r.targets = Targets::new(
                &self.r.ctx,
                &self.r.ui,
                size,
                self.r.scene.profiles[self.r.profile],
            );
        }
    }
    pub fn draw(
        &mut self,
        s: &Session,
        mouse: Option<[f32; 2]>,
        touch: bool,
    ) -> Result<Overlay, String> {
        use CurrentSurfaceTexture::*;
        let (st, resize) = match self.surface.get_current_texture() {
            Success(st) => (st, false),
            Suboptimal(st) => (st, true),
            Timeout | Occluded => return Ok(Overlay::default()),
            Lost | Outdated => {
                self.resize(self.r.targets.size);
                return Ok(Overlay::default());
            }
            Validation => return Err("GPU-Fehler bei der Bildausgabe".into()),
        };
        let overlay = self.r.render(
            &st.texture.create_view(&Default::default()),
            s,
            mouse,
            touch,
        )?;
        self.r.ctx.queue.present(st);
        if resize {
            self.resize(self.r.targets.size)
        }
        Ok(overlay)
    }
}
#[cfg(all(test, target_os = "macos"))]
impl Renderer {
    fn render_test(w: u32, h: u32, menu: bool) -> Result<Vec<u8>, String> {
        use crate::{controls::Layout, session::Page};
        use garden::{Config, Game, Store};
        let read = |name: &str| {
            std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("assets")
                    .join(name),
            )
            .map_err(|e| e.to_string())
        };
        let mut s = Session::new(
            Layout::parse(&read("ui/layout.json")?)?,
            Config::parse(&read("world.json")?)?,
            Store::new(std::env::temp_dir()),
        );
        let ctx = Context::new(&instance(), None)?;
        let format = TextureFormat::Rgba8UnormSrgb;
        let size = [w, h];
        let out = ctx.texture(
            size,
            format,
            1,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            None,
        );
        let mut r = Renderer::new(ctx, format, size, &read)?;
        let tour = std::env::var_os("GARTEN_TOUR").is_some();
        if !menu {
            let seed = std::env::var("GARTEN_SEED")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(102);
            if let Ok(value) = std::env::var("GARTEN_BLOOM") {
                let seconds: f32 = value
                    .parse()
                    .map_err(|_| "GARTEN_BLOOM erwartet Sekunden")?;
                let mut world = serde_json::to_value(&s.config).map_err(|e| e.to_string())?;
                world["change_seconds"] = serde_json::json!([seconds, seconds]);
                s.config = Config::parse(&serde_json::to_vec(&world).unwrap())?;
            }
            s.duration = r.scene.swirl.duration;
            let mut game = if tour {
                let folder =
                    std::env::temp_dir().join(format!("garten-aufnahme-{}", std::process::id()));
                std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                s.store = Store::new(folder);
                s.tour()?
            } else {
                Game::new(&s.config, 1, seed)?
            };
            let setting = |key| {
                std::env::var(key)
                    .ok()
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or_default()
            };
            for _ in 0..(setting("GARTEN_WAIT") as u32).min(3600) {
                game.step(1. / 60., 0., 0.);
            }
            for _ in 0..(setting("GARTEN_STEPS") as u32).min(600) {
                game.step(1. / 60., 1., 0.);
            }
            if let Some(item) = game.items.iter_mut().find(|i| i.travel().is_some()) {
                item.yaw += setting("GARTEN_SIDE").to_radians();
            }
            game.yaw += setting("GARTEN_TURN").to_radians();
            game.pitch += setting("GARTEN_TILT").to_radians();
            s.game = Some(game);
            s.page = Page::Play;
        }
        let bytes = r.read_frame(&out, &s)?;
        if let Ok(dir) = std::env::var("GARTEN_CAPTURE") {
            let path = std::path::Path::new(&dir).join(if menu { "menu.png" } else { "game.png" });
            let mut enc = png::Encoder::new(std::fs::File::create(path).unwrap(), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.write_header()
                .unwrap()
                .write_image_data(&bytes)
                .unwrap();
            if !menu
                && let Some(n) = std::env::var("GARTEN_FRAMES")
                    .ok()
                    .and_then(|v| v.parse::<u32>().ok())
            {
                use std::io::Write;
                let path = std::path::Path::new(&dir).join("game.rgba");
                let mut clip = std::fs::File::create(path).map_err(|e| e.to_string())?;
                clip.write_all(&bytes).map_err(|e| e.to_string())?;
                let follow = std::env::var("GARTEN_FOLLOW")
                    .ok()
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(u32::MAX);
                for frame in 1..n.min(600) {
                    if tour {
                        s.tour_input();
                    }
                    if frame >= follow {
                        s.controls.forward = 0.68;
                    }
                    s.tick(1. / 60.);
                    clip.write_all(&r.read_frame(&out, &s)?)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(bytes)
    }
    fn read_frame(&mut self, out: &Texture, s: &Session) -> Result<Vec<u8>, String> {
        self.render(&out.create_view(&Default::default()), s, None, false)?;
        let [w, h] = self.targets.size;
        let d = &self.ctx.device;
        let pitch = (w * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = d.create_buffer(&BufferDescriptor {
            label: None,
            size: u64::from(pitch * h),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = d.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            out.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buf,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pitch),
                    rows_per_image: None,
                },
            },
            out.size(),
        );
        self.ctx.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..)
            .map_async(MapMode::Read, move |res| tx.send(res).unwrap());
        d.poll(PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        rx.recv().unwrap().map_err(|e| e.to_string())?;
        let bytes: Vec<u8> = buf
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?
            .chunks_exact(pitch as usize)
            .flat_map(|row| row[..w as usize * 4].iter().copied())
            .collect();
        Ok(bytes)
    }
}
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Metal graphics device"]
    fn menu_and_game_render_distinct_pixels() {
        let l = crate::controls::Layout::parse(include_bytes!("../assets/ui/layout.json")).unwrap();
        let scale = if std::env::var_os("GARTEN_RETINA").is_some() {
            2
        } else {
            1
        };
        let [w, h] = l.design.map(|n| n as u32 * scale);
        let mut previous = Vec::new();
        for menu in [true, false] {
            let result = Renderer::render_test(w, h, menu);
            assert!(result.is_ok(), "{:?}", result.as_ref().err());
            let bytes = result.unwrap();
            assert!(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[1] > p[0] && p[1] > 50)
            );
            assert!(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] > 180 && p[0] > p[2])
            );
            assert_ne!(bytes.as_slice(), previous.as_slice());
            previous = bytes;
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "uses the Metal device and waits for each submitted frame"]
fn benchmark_moving_garden_and_transformation() -> Result<(), String> {
    use crate::{controls::Layout, metrics::Metrics, session::Page};
    use garden::{Config, Game, Store};
    let read = |name: &str| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(name),
        )
        .map_err(|e| e.to_string())
    };
    let mut world: serde_json::Value = serde_json::from_slice(&read("world.json")?).unwrap();
    // Force the first change after the warm-up and a second of exploration.
    world["change_seconds"] = serde_json::json!([2.5, 2.5]);
    let config = Config::parse(&serde_json::to_vec(&world).unwrap())?;
    let layout = Layout::parse(&read("ui/layout.json")?)?;
    let dir = std::env::temp_dir().join(format!("garten-frames-{}", std::process::id()));
    let mut s = Session::new(layout, config, Store::new(dir.clone()));
    let format = TextureFormat::Bgra8UnormSrgb;
    let size = s.layout.design.map(|n| 2 * n as u32);
    let ctx = Context::new(&instance(), None)?;
    let mut r = Renderer::new(ctx, format, size, &read)?;
    let out = r.ctx.view(size, format, 1, false);
    s.duration = r.scene.swirl.duration;
    s.game = Some(Game::new(&s.config, 3, 7)?);
    s.page = Page::Play;
    let mut metrics = Metrics::new();
    for frame in 0..240 {
        s.keys[0] = frame < 60;
        s.turn_keys[1] = frame >= 60;
        s.tick(1. / 60.);
        r.render(&out, &s, None, false)?;
        r.ctx
            .device
            .poll(PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        metrics.frame(true, s.surge > 0., None);
    }
    let report: serde_json::Value = serde_json::from_str(&metrics.report()).unwrap();
    println!(
        "Offscreen Metal {size:?}, CPU + GPU wait, play {}, surge {}",
        report["play"], report["surge"]
    );
    assert_eq!(s.game.as_ref().unwrap().changes, 1);
    for phase in ["play", "surge"] {
        assert!(report[phase]["slowest_45_fps"].is_number());
    }
    for profile in [1, 2] {
        let android = |name: &str| {
            let bytes = read(name)?;
            if name != "scene.json" {
                return Ok(bytes);
            }
            let mut scene: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            scene["profiles"][0] = scene["profiles"][profile].clone();
            serde_json::to_vec(&scene).map_err(|e| e.to_string())
        };
        r = Renderer::new(r.ctx, format, size, &android)?;
        let overlay = r.render(&out, &s, None, true)?;
        assert!(!overlay.hits.is_empty());
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn foliage_wraps_in_depth_and_presents_real_surface_normals() {
    let scene = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    for spray in &scene.planting.sprays {
        if spray.depth <= 0. {
            continue;
        }
        let (points, indices) = foliage(spray);
        assert!(indices.len() >= 24);
        assert!(points.iter().any(|p| p.position[2] > spray.depth * 0.40));
        assert!(points.iter().any(|p| p.normal[0].abs() > 0.05));
        for p in points {
            assert!(glam::Vec3::from(p.normal).is_normalized())
        }
    }
}
fn foliage(s: &crate::scene::planting::Spray) -> (Vec<Point>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let n = s.divisions;
    let [u0, v0, w, h] = s.atlas;
    // Curved crown with a sloping axis. Tangents are differentiated analytically.
    for j in 0..=n {
        for i in 0..=n {
            let u = i as f32 / n as f32;
            let v = j as f32 / n as f32;
            let x = (u - 0.5) * s.width;
            let y = 0.5 - v;
            let z = s.depth * (1. - 2.95 * ((u - 0.5).powi(2) + y * y)) + s.lean * y;
            let normal = glam::Vec3::new(
                5.9 * s.depth * (u - 0.5) / s.width,
                5.9 * s.depth * y - s.lean,
                1.,
            )
            .normalize();
            vertices.push(Point {
                position: [x, y, z],
                normal: normal.into(),
                color: [1.; 3],
                glow: 0.,
                surface: [u0 + w * u, v0 + h * v, s.material as f32],
            });
            if i < n && j < n {
                let a = j * (n + 1) + i;
                let b = a + n + 1;
                indices.extend([a, b, a + 1, b, b + 1, a + 1]);
            }
        }
    }
    (vertices, indices)
}
#[test]
fn sculpted_flowers_leaves_and_glowing_caps_have_their_own_materials() {
    let library = topiary::Library::load(|path| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(path),
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    for (name, kind) in [
        ("briar", 14.),
        ("lacecap", 14.),
        ("laurel", 15.),
        ("honeycaps", 13.),
    ] {
        let mesh = library.mesh(name, 0.).unwrap();
        assert!(
            points(&mesh.vertices, name, &vec![1.; mesh.vertices.len()])
                .iter()
                .all(|p| p.surface[2] == kind),
            "{name}"
        );
    }
}
#[test]
fn occlusion_shades_the_same_vertices_in_each_pose_and_preserves_glints() {
    let lib = topiary::Library::load(|path| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(path),
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    let mesh = lib.mesh("fox", 0.).unwrap();
    let access = vec![0.75; mesh.vertices.len()];
    for time in [0., 1.3] {
        let pose = lib.mesh("fox", time).unwrap();
        let painted = points(&pose.vertices, "fox", &access);
        assert_eq!(painted.len(), mesh.vertices.len());
        for (p, v) in painted.iter().zip(pose.vertices) {
            assert_eq!(p.color, v.color.map(|c| c * 0.75));
            assert_eq!(p.glow, v.glow);
        }
    }
}
#[test]
fn the_brook_is_a_connected_surface_with_upward_faces() {
    let s = Scene::parse(include_bytes!("../assets/scene.json")).unwrap();
    let (vertices, indices) = water_mesh(&s);
    assert_eq!(
        vertices.len(),
        ((s.brook.segments + 1) * (s.brook.strips + 1)) as usize
    );
    assert_eq!(
        indices.len(),
        (s.brook.segments * s.brook.strips * 6) as usize
    );
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| glam::Vec3::from(vertices[i as usize].position));
        assert!((b - a).cross(c - a).y > 0.);
    }
}
fn water_mesh(s: &Scene) -> (Vec<Point>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let b = &s.brook;
    for x in 0..=b.segments {
        let u = x as f32 / b.segments as f32;
        for z in 0..=b.strips {
            let v = 2. * (z as f32 / b.strips as f32) - 1.;
            vertices.push(Point {
                position: b.cross_section(u, v, s.cell).to_array(),
                normal: glam::Vec3::Y.to_array(),
                color: [1.; 3],
                glow: 0.,
                surface: [u, v, 16.],
            });
            if x < b.segments && z < b.strips {
                let a = x * (b.strips + 1) + z;
                let next = a + b.strips + 1;
                indices.extend([a, a + 1, next, next, a + 1, next + 1]);
            }
        }
    }
    (vertices, indices)
}

fn ford_mesh() -> (Vec<Point>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    const SLICES: u32 = 72;
    const RINGS: u32 = 12;
    for ring in 0..=RINGS {
        let v = ring as f32 / RINGS as f32;
        for i in 0..SLICES {
            let u = i as f32 / SLICES as f32;
            let a = u * std::f32::consts::TAU;
            let radius = v * (1. + 0.056 * (a * 5.).sin() + 0.037 * (a * 9.).cos());
            vertices.push(Point {
                position: [
                    radius * 0.94 * a.cos(),
                    0.018 - 0.023 * v.powi(9),
                    radius * 1.16 * a.sin(),
                ],
                normal: [0., 1., 0.],
                color: [1.; 3],
                glow: 0.,
                surface: [u, v, 16.],
            });
            if ring < RINGS {
                let b = ring * SLICES + i;
                let n = ring * SLICES + (i + 1) % SLICES;
                if ring > 0 {
                    indices.extend([b, n, b + SLICES]);
                }
                indices.extend([n, n + SLICES, b + SLICES]);
            }
        }
    }
    (vertices, indices)
}

fn ray_source(garden: &str, ray: &str) -> String {
    format!(
        "{ray}\n{}",
        garden.replace("fn mirror_sample(", "fn fallback_sample(")
    )
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "checks the startup error path and the optional Metal water pipeline"]
fn metal_startup_and_reflected_pixels() -> Result<(), String> {
    use crate::{controls::Layout, session::Page};
    use garden::{Config, Game, Store};
    let read = |name: &str| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets")
                .join(name),
        )
        .map_err(|e| e.to_string())
    };
    let partial = |name: &str| {
        if name == "shaders/fauna.wgsl" {
            Ok(Vec::new())
        } else {
            read(name)
        }
    };
    let size = [640, 400];
    let format = TextureFormat::Rgba8UnormSrgb;
    let broken = Renderer::new(Context::new(&instance(), None)?, format, size, &partial);
    assert!(matches!(broken,Err(ref message) if message.contains("animal_light")));
    let mut r = Renderer::new(Context::new(&instance(), None)?, format, size, &read)?;
    let mut session = Session::new(
        Layout::parse(&read("ui/layout.json")?)?,
        Config::parse(&read("world.json")?)?,
        Store::new(std::env::temp_dir()),
    );
    let mut game = Game::new(&session.config, 1, 1)?;
    game.pitch -= 6_f32.to_radians();
    session.game = Some(game);
    session.page = Page::Play;
    let out = r.ctx.texture(
        size,
        format,
        1,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        None,
    );
    let primary = r.read_frame(&out, &session)?;
    if r.reflections.take().is_some() {
        let fallback = r.read_frame(&out, &session)?;
        let count = (309..400)
            .flat_map(|y| (260..374).map(move |x| (y * 640 + x) * 4))
            .filter(|&i| primary[i].abs_diff(fallback[i]) > 10)
            .count();
        assert!(
            count > 200,
            "only {count} changed pixels in the fox reflection"
        );
    }
    // Freeze the game and change only the fine hair geometry. Check
    // each coat on Metal, with a bare-skinned frog as negative control.
    for (name, seed) in [
        ("rabbit", 7),
        ("squirrel", 0),
        ("stag", 19),
        ("fox", 1),
        ("bird", 6),
        ("frog", 25),
    ] {
        let mut game = Game::new(&session.config, 1, seed)?;
        for _ in 0..21 {
            game.step(1. / 60., 1., 0.);
        }
        game.pitch -= 18_f32.to_radians();
        session.game = Some(game);
        let full = r.read_frame(&out, &session)?;
        let strands = r.coat.strands();
        r.coat.disabled = true;
        let bare = r.read_frame(&out, &session)?;
        r.coat.disabled = false;
        let pixels = full
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bare.as_chunks::<4>().0)
            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 3))
            .count();
        println!("{name}: {strands} extra strands, {pixels} changed pixels");
        match name {
            "frog" => assert_eq!((strands, pixels), (0, 0)),
            "bird" => assert!(strands > 0 && pixels > 10),
            _ => assert!(strands > 1000 && pixels > 200, "{name} coat missing"),
        }
    }
    Ok(())
}
