// SPDX-License-Identifier: AGPL-3.0-or-later
use super::{BTreeMap, Device, Geometry, Library, Point, occlusion};
use glam::Vec3;
use topiary::{Finish, Vertex};

pub(super) fn key(name: &str, lod: u8) -> String {
    if lod == 0 {
        name.into()
    } else {
        format!("{name}#{lod}")
    }
}

pub(super) fn load(
    device: &Device,
    library: &Library,
    name: &str,
    geometry: &mut BTreeMap<String, Geometry>,
) -> Result<(), String> {
    for lod in 0..4 {
        let mesh = library
            .mesh_at(name, 0., lod)
            .ok_or_else(|| format!("{name}: Detailstufe {lod} fehlt"))?;
        let access = occlusion::accessibility(&mesh);
        let mut points = Vec::new();
        append(&mut points, &mesh.vertices, &access, 180.);
        let mut model = Geometry::new(device, &points, &mesh.indices, false);
        model.accessibility = access;
        geometry.insert(key(name, lod), model);
    }
    Ok(())
}

pub(super) fn append(out: &mut Vec<Point>, vertices: &[Vertex], access: &[f32], pixels: f32) {
    assert_eq!(access.len(), vertices.len());
    // At small scales avoid closing up the tiny cavities around the eyes.
    let depth = 0.55 + 0.45 * (pixels / 110.).clamp(0., 1.);
    // A strand is one triangle with two embedded roots followed by
    // its tip. Settle the tip into the coat before it becomes subpixel.
    let loft = ((pixels - 32.) / 126.).clamp(0., 1.);
    let loft = loft * loft * (3. - 2. * loft);
    out.extend(
        vertices
            .iter()
            .zip(access)
            .enumerate()
            .map(|(index, (v, &a))| {
                let [u, w] = v.surface.grain;
                let kind = match v.surface.finish {
                    Finish::Plain => 32.,
                    Finish::Fur => 33.,
                    Finish::Fleece => 34.,
                    Finish::Tail => 35.,
                    Finish::Brow => 36.,
                    Finish::Cheek => 37.,
                    Finish::Ear => 38.,
                    Finish::Eye => 39.,
                    Finish::Nose => 40.,
                    Finish::Horn => 41.,
                    Finish::Plume => 42.,
                    Finish::Skin => 43.,
                    Finish::Strand => 44.,
                    Finish::Iris => 45.,
                    Finish::Down => 46.,
                    Finish::Guard => 47.,
                };
                let shade = 1. - (1. - a) * depth * (1. - v.glow);
                let mut position = v.position;
                if v.surface.finish == Finish::Strand && w == 1. && loft < 1. && index >= 2 {
                    let root = (Vec3::from(vertices[index - 2].position)
                        + Vec3::from(vertices[index - 1].position))
                        * 0.5;
                    position = root.lerp(Vec3::from(position), loft).into();
                }
                Point {
                    position,
                    normal: v.normal,
                    color: v.color.map(|c| c * shade),
                    glow: v.glow,
                    surface: [u, w, kind],
                }
            }),
    );
}
