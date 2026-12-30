// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;

struct Program<'a> {
    module: &'a ShaderModule,
    vertex: &'a str,
    fragment: Option<&'a str>,
    buffers: &'a [Option<VertexBufferLayout<'a>>],
    output: TextureFormat,
    samples: u32,
    depth: Option<bool>,
}
impl Program<'_> {
    fn build(self, d: &Device) -> RenderPipeline {
        let targets = [Some(ColorTargetState {
            format: self.output,
            blend: match self.fragment {
                Some("glimmer") => Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                Some("color") => Some(BlendState::ALPHA_BLENDING),
                _ => None,
            },
            write_mask: if self.fragment == Some("glimmer") {
                ColorWrites::COLOR
            } else {
                ColorWrites::ALL
            },
        })];
        let vertex = VertexState {
            module: self.module,
            entry_point: Some(self.vertex),
            compilation_options: Default::default(),
            buffers: self.buffers,
        };
        let fragment = self.fragment.map(|name| FragmentState {
            module: self.module,
            entry_point: Some(name),
            compilation_options: Default::default(),
            targets: if name == "cast_leaf" { &[] } else { &targets },
        });
        d.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(self.vertex),
            layout: None,
            vertex,
            fragment,
            primitive: PrimitiveState::default(),
            depth_stencil: self.depth.map(|write| DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: self.samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}
fn shader(d: &Device, code: String) -> ShaderModule {
    d.create_shader_module(ShaderModuleDescriptor {
        label: None,
        source: ShaderSource::Wgsl(code.into()),
    })
}
pub(super) fn ui_pipeline(d: &Device, output: TextureFormat, source: String) -> RenderPipeline {
    let source = if matches!(
        output,
        TextureFormat::Bgra8UnormSrgb | TextureFormat::Rgba8UnormSrgb
    ) {
        source
    } else {
        source.replace("vec3f(2.2)", "vec3f(1.)")
    };
    let layout = VertexBufferLayout {
        array_stride: size_of::<Mark>() as u64,
        step_mode: VertexStepMode::Vertex,
        attributes: &vertex_attr_array![0=>Float32x2,1=>Float32x2,2=>Float32x4,3=>Float32x4],
    };
    Program {
        module: &shader(d, source),
        vertex: "vert",
        fragment: Some("color"),
        buffers: &[Some(layout)],
        output,
        samples: 1,
        depth: None,
    }
    .build(d)
}
pub(super) fn scene_pipelines(d: &Device, samples: u32, source: String) -> [RenderPipeline; 5] {
    let module = &shader(d, source);
    let buffers = &world_buffers();
    let lit = Program {
        module,
        vertex: "model",
        fragment: Some("paint"),
        buffers,
        output: COLOR,
        samples,
        depth: Some(true),
    };
    [
        Program {
            vertex: "shadow_vertex",
            fragment: Some("cast_leaf"),
            samples: 1,
            ..lit
        }
        .build(d),
        Program {
            vertex: "sky_vertex",
            fragment: Some("clouds"),
            buffers: &[],
            depth: Some(false),
            ..lit
        }
        .build(d),
        Program { ..lit }.build(d),
        Program {
            vertex: "model",
            fragment: Some("glimmer"),
            depth: Some(false),
            ..lit
        }
        .build(d),
        Program {
            vertex: "strands",
            buffers: &[Some(coat::Guide::layout())],
            ..lit
        }
        .build(d),
    ]
}
#[test]
fn validate_shaders_without_graphics_device() {
    use naga::valid::*;
    for source in [
        concat!(
            include_str!("../../assets/shaders/garden.wgsl"),
            "\n",
            include_str!("../../assets/shaders/fauna.wgsl"),
            "\n",
            include_str!("../../assets/shaders/coat.wgsl")
        ),
        include_str!("../../assets/shaders/ui.wgsl"),
    ] {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    }
}

#[test]
fn plant_and_gravel_maps_are_bound_in_the_garden_shader() {
    let module = naga::front::wgsl::parse_str(concat!(
        include_str!("../../assets/shaders/garden.wgsl"),
        "\n",
        include_str!("../../assets/shaders/fauna.wgsl"),
        "\n",
        include_str!("../../assets/shaders/coat.wgsl")
    ))
    .unwrap();
    for name in ["boxwood", "gravel", "botany", "canopy"] {
        assert!(
            module
                .global_variables
                .iter()
                .any(|(_, v)| v.name.as_deref() == Some(name) && v.binding.is_some()),
            "Missing {name}"
        );
    }
}

fn world_buffers() -> [Option<VertexBufferLayout<'static>>; 2] {
    [
        Some(VertexBufferLayout {
            array_stride: size_of::<Point>() as u64,
            step_mode: VertexStepMode::Vertex,
            attributes: &const {
                vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x4,5=>Float32x3]
            },
        }),
        Some(VertexBufferLayout {
            array_stride: size_of::<Placement>() as u64,
            step_mode: VertexStepMode::Instance,
            attributes: &const { vertex_attr_array![3=>Float32x4,4=>Float32x4] },
        }),
    ]
}
pub(super) fn water_pipeline(d: &Device, samples: u32, source: String) -> RenderPipeline {
    Program {
        module: &shader(d, source),
        vertex: "model",
        fragment: Some("paint"),
        buffers: &world_buffers(),
        output: COLOR,
        samples,
        depth: Some(true),
    }
    .build(d)
}

// Catch binding and pipeline mismatches at startup before a dependent
// operation such as get_bind_group_layout can touch an invalid pipeline.
pub(super) fn checked<T>(device: &Device, create: impl FnOnce() -> T) -> Result<T, String> {
    let scope = device.push_error_scope(ErrorFilter::Validation);
    let value = create();
    match pollster::block_on(scope.pop()) {
        Some(error) => Err(error.to_string()),
        None => Ok(value),
    }
}

/// Shader sources are editable assets. Reject an incompatible set before
/// wgpu's default error handler can unwind through the AppKit callback.
pub(super) fn validate(label: &str, source: &str, rt: bool) -> Result<(), String> {
    use naga::valid::*;
    let caps = if rt {
        Capabilities::RAY_QUERY
    } else {
        Capabilities::empty()
    };
    let m = naga::front::wgsl::parse_str(source)
        .map_err(|e| format!("{label}: {}", e.emit_to_string(source)))?;
    Validator::new(ValidationFlags::all(), caps)
        .validate(&m)
        .map_err(|e| format!("{label}: {}", e.emit_to_string(source)))?;
    Ok(())
}

#[test]
fn rejects_partial_shader_pack_without_panicking() {
    let bad = include_str!("../../assets/shaders/garden.wgsl");
    let reason = validate("Garten", bad, false).unwrap_err();
    assert!(reason.contains("animal_light"), "{reason}");
}

#[test]
fn validate_water_ray_queries() {
    let source = ray_source(
        concat!(
            include_str!("../../assets/shaders/garden.wgsl"),
            "\n",
            include_str!("../../assets/shaders/fauna.wgsl"),
            "\n",
            include_str!("../../assets/shaders/coat.wgsl")
        ),
        include_str!("../../assets/shaders/reflection.wgsl"),
    );
    validate("Bach", &source, true).unwrap();
}
