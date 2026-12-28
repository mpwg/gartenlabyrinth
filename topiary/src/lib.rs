// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bake external, metre-based garden models into indexed, right-handed meshes.
//! Positive Y points up. Faces wind counterclockwise, animals face negative Z.

use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::Deserialize;
use std::collections::BTreeMap;

mod pose;
mod profile;
mod surface;
use pose::{Frame, Joint, Motion, Repeat, Seed};
use surface::Groom;
pub use surface::{Finish, Surface};
#[cfg(test)]
mod tests;

use profile::Profile;

#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB in the range [0,1].
    pub color: [f32; 3],
    pub glow: f32,
    /// Binding-space grain stays attached to the skin during joint motion.
    pub surface: Surface,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

#[derive(Debug)]
pub struct Library(BTreeMap<String, Vec<Model>>);

#[derive(Debug, Default)]
struct Model {
    mesh: Mesh,
    joints: Vec<Joint>,
}

#[derive(Deserialize)]
struct Index {
    version: u32,
    seed: u64,
    units: String,
    scenes: Vec<String>,
    paints: BTreeMap<String, Vec<String>>,
    profiles: BTreeMap<String, Profile>,
}

#[derive(Deserialize)]
struct Scene {
    parts: BTreeMap<String, Vec<Node>>,
    models: BTreeMap<String, Vec<Node>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    #[serde(rename = "use")]
    item: String,
    #[serde(default)]
    at: [f32; 3],
    size: Option<[f32; 3]>,
    #[serde(default)]
    turn: [f32; 3],
    paint: Option<String>,
    repeat: Option<Repeat>,
    motion: Option<Motion>,
    bone: Option<String>,
    surface: Option<Finish>,
    groom: Option<Groom>,
    through: Option<u8>,
    #[serde(default)]
    glow: f32,
}

struct Workshop {
    profiles: BTreeMap<String, Profile>,
    paints: BTreeMap<String, Vec<Vec3>>,
    parts: BTreeMap<String, (String, Vec<Node>)>,
}

fn read_json<T: serde::de::DeserializeOwned>(
    read: &impl Fn(&str) -> Result<Vec<u8>, String>,
    path: &str,
) -> Result<T, String> {
    let bytes = read(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
}

const INDEX: &str = "models/index.json";

impl Library {
    pub fn load(read: impl Fn(&str) -> Result<Vec<u8>, String>) -> Result<Self, String> {
        let index: Index = read_json(&read, INDEX)?;
        if index.version != 1 {
            return Err(format!("{INDEX}: unsupported version {}", index.version));
        }
        if index.units != "m" {
            return Err(format!("{INDEX}: unsupported units {}", index.units));
        }
        for (name, shape) in &index.profiles {
            shape
                .validate()
                .map_err(|e| format!("{INDEX}: {name}: {e}"))?;
        }
        let mut paints = BTreeMap::new();
        for (name, palette) in index.paints {
            if palette.is_empty() {
                return Err(format!("{INDEX}: empty paint {name}"));
            }
            let mut colors = vec![];
            for hex in palette {
                let rgb = u32::from_str_radix(&hex, 16)
                    .ok()
                    .filter(|_| hex.len() == 6)
                    .ok_or_else(|| format!("{INDEX}: {name}: invalid sRGB {hex}"))?;
                let [_, r, g, b] = rgb.to_be_bytes();
                colors.push(Vec3::from([r, g, b].map(f32::from)) / 255.);
            }
            paints.insert(name, colors);
        }
        let mut parts = BTreeMap::new();
        let mut definitions = BTreeMap::new();
        for file in index.scenes {
            if file.contains(['/', '\\']) || !file.ends_with(".json") {
                return Err(format!("{INDEX}: invalid scene {file}"));
            }
            let path = format!("models/{file}");
            let scene: Scene = read_json(&read, &path)?;
            for (dest, objects) in [(&mut parts, scene.parts), (&mut definitions, scene.models)] {
                for (id, nodes) in objects {
                    if id.is_empty()
                        || nodes.is_empty()
                        || dest.insert(id.clone(), (path.clone(), nodes)).is_some()
                    {
                        return Err(format!("{path}: empty or duplicate object {id}"));
                    }
                }
            }
        }
        let workshop = Workshop {
            profiles: index.profiles,
            paints,
            parts,
        };
        let mut models = BTreeMap::new();
        for (name, (path, nodes)) in definitions {
            let levels = if nodes.iter().any(|n| n.surface.is_some()) {
                4
            } else {
                1
            };
            let mut variants = Vec::new();
            for lod in 0..levels {
                let mut model = Model::default();
                let frame = Frame {
                    base: Mat4::IDENTITY,
                    paint: None,
                    brightness: 1.,
                    depth: 0,
                    lod,
                    finish: Finish::Plain,
                };
                workshop
                    .build(&nodes, frame, &mut Seed(index.seed), &mut model)
                    .map_err(|e| format!("{path}: {name}: {e}"))?;
                variants.push(model);
            }
            models.insert(name, variants);
        }
        Ok(Self(models))
    }
    pub fn names(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
    pub fn mesh(&self, name: &str, time: f32) -> Option<Mesh> {
        self.mesh_at(name, time, 0)
    }

    pub fn mesh_at(&self, name: &str, time: f32, lod: u8) -> Option<Mesh> {
        let model = self.0.get(name)?.get(lod as usize)?;
        Some(Mesh {
            indices: model.mesh.indices.clone(),
            vertices: self.pose_at(name, time, lod, |_, _, _| {})?,
        })
    }

    /// Pose a single instance, visiting named bones in child-to-parent order.
    /// Pivots and vertex positions are in metres in the model's rest space.
    pub fn pose(
        &self,
        name: &str,
        time: f32,
        bend: impl FnMut(&str, Vec3, &mut [Vertex]),
    ) -> Option<Vec<Vertex>> {
        self.pose_at(name, time, 0, bend)
    }

    /// Each resolution owns a matching set of vertex ranges for the same joints.
    pub fn pose_at(
        &self,
        name: &str,
        time: f32,
        lod: u8,
        mut bend: impl FnMut(&str, Vec3, &mut [Vertex]),
    ) -> Option<Vec<Vertex>> {
        let model = self.0.get(name)?.get(lod as usize)?;
        let mut vertices = model.mesh.vertices.clone();
        for joint in &model.joints {
            joint.pose(&mut vertices, time, &mut bend);
        }
        Some(vertices)
    }
}

fn rotation(degrees: Vec3) -> Quat {
    let v = degrees.map(f32::to_radians);
    Quat::from_euler(EulerRot::YXZ, v.y, v.x, v.z)
}

impl Workshop {
    fn build<'a>(
        &'a self,
        nodes: &'a [Node],
        frame: Frame<'a>,
        seed: &mut Seed,
        model: &mut Model,
    ) -> Result<(), String> {
        for node in nodes {
            let item = &node.item;
            for child in frame
                .children(node, seed)
                .map_err(|e| format!("{item}: {e}"))?
            {
                let start = model.mesh.vertices.len();
                if let Some(profile) = self.profiles.get(item) {
                    if node.through.is_some_and(|limit| limit > 3) {
                        return Err(format!("{item}: invalid detail level"));
                    }
                    if node.through.is_some_and(|limit| child.lod > limit) {
                        continue;
                    }
                    let first = model.mesh.indices.len();
                    let key = child
                        .paint
                        .ok_or_else(|| format!("{item}: missing paint"))?;
                    let colors = self
                        .paints
                        .get(key)
                        .ok_or_else(|| format!("{item}: unknown paint {key}"))?;
                    profile
                        .append(&mut model.mesh, child, colors, node.glow)
                        .map_err(|e| format!("{item}: {e}"))?;
                    if let Some(groom) = &node.groom {
                        groom
                            .grow(&mut model.mesh, child, first, profile)
                            .map_err(|e| format!("{item}: {e}"))?;
                    }
                } else {
                    if node.groom.is_some() || node.through.is_some() {
                        return Err(format!("{item}: expected a single profile"));
                    }
                    let (path, children) = self
                        .parts
                        .get(item)
                        .ok_or_else(|| format!("unknown shape {item}"))?;
                    self.build(children, child, seed, model)
                        .map_err(|e| format!("{path}: {item}: {e}"))?;
                }
                // Children append their joints first so parent rotation carries the whole subtree.
                if let Some(motion) = node.motion {
                    model.joints.push(Joint::new(
                        motion,
                        start..model.mesh.vertices.len(),
                        child.base,
                    )?);
                }
                if let Some(bone) = &node.bone {
                    if bone.is_empty() {
                        return Err(format!("{item}: missing bone name"));
                    }
                    model.joints.push(Joint::Bone {
                        name: bone.clone(),
                        span: start..model.mesh.vertices.len(),
                        pivot: child.base.transform_point3(Vec3::ZERO),
                    });
                }
            }
        }
        Ok(())
    }
}
