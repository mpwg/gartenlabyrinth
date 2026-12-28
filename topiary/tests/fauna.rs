// SPDX-License-Identifier: AGPL-3.0-or-later
use glam::Vec3;
use topiary::{Finish, Library, Mesh};

// Measure the dark eye around its catchlight in the posed mesh. The ratio to
// the distance between the eyes stays the same when the animal is resized.
fn catchlight(mesh: &Mesh, side: f32) -> Vec3 {
    let highlights = mesh
        .vertices
        .iter()
        .filter(|v| v.position[0] * side > 0. && v.glow > 0.8 && v.color[2] > 0.9);
    let count = highlights.clone().count();
    assert!(count > 0, "missing eye reflection");
    highlights.map(|v| Vec3::from(v.position)).sum::<Vec3>() / count as f32
}

#[test]
fn forest_animals_have_small_eyes_with_paired_reflections() {
    let library =
        Library::load(|path| std::fs::read(format!("../assets/{path}")).map_err(|e| e.to_string()))
            .unwrap();
    for animal in ["rabbit", "fox", "squirrel", "bird"] {
        let mesh = library.mesh(animal, 0.).unwrap();
        let eyes = [-1., 1.].map(|side| catchlight(&mesh, side));
        let spacing = eyes[0].distance(eyes[1]);
        for eye in eyes {
            assert!(
                mesh.vertices
                    .iter()
                    .filter(|v| v.surface.finish == Finish::Strand)
                    .all(|v| Vec3::from(v.position).distance(eye) > spacing * 0.075),
                "{animal} has a strand across the catchlight"
            );
            let dark = mesh
                .vertices
                .iter()
                .filter(|v| v.color.iter().all(|&c| c < 0.3))
                .map(|v| Vec3::from(v.position))
                .filter(|p| p.distance(eye) < spacing * 0.42);
            let low = dark
                .clone()
                .reduce(Vec3::min)
                .expect("reflection outside eye");
            let high = dark.reduce(Vec3::max).unwrap();
            let ratio = (high - low).max_element() / spacing;
            assert!(
                (0.08..0.4).contains(&ratio),
                "{animal} eye diameter / spacing = {ratio}"
            );
        }
    }
}

#[test]
fn each_distance_uses_its_own_geometry_and_stable_groom_coordinates() {
    let library =
        Library::load(|path| std::fs::read(format!("../assets/{path}")).map_err(|e| e.to_string()))
            .unwrap();
    for (name, finish) in [
        ("fox", Finish::Tail),
        ("squirrel", Finish::Tail),
        ("rabbit", Finish::Fleece),
        ("stag", Finish::Horn),
        ("bird", Finish::Plume),
        ("frog", Finish::Skin),
    ] {
        let mut previous = (usize::MAX, usize::MAX);
        for lod in 0..4 {
            let mesh = library.mesh_at(name, 0., lod).unwrap();
            let other = library.mesh_at(name, 0.417, lod).unwrap();
            let triangles = mesh.indices.len() / 3;
            let vertices = mesh.vertices.len();
            println!("{name} detail {lod}: {triangles} triangles, {vertices} vertices");
            let budget = [21_000, 12_000, 6_000, 2_000][lod as usize];
            assert!(triangles <= budget && vertices <= budget);
            assert!(triangles < previous.0 && vertices < previous.1);
            assert_eq!(mesh.indices, other.indices);
            assert!(mesh.indices.iter().all(|&i| (i as usize) < vertices));
            let has = |kind| mesh.vertices.iter().any(|v| v.surface.finish == kind);
            assert!(has(finish) && has(Finish::Eye) && has(Finish::Iris));
            assert_eq!(has(Finish::Strand), name != "frog" && lod < 3);
            let mut moving = false;
            for (a, b) in mesh.vertices.iter().zip(&other.vertices) {
                moving |= a.position != b.position;
                assert!(Vec3::from(a.normal).is_normalized());
                assert_eq!(a.surface.finish, b.surface.finish);
                assert_eq!(a.surface.grain, b.surface.grain);
            }
            assert!(moving, "{name} stopped animating at level {lod}");
            previous = (triangles, vertices);
        }
        assert!(library.mesh_at(name, 0., 4).is_none());
    }
}
