// SPDX-License-Identifier: AGPL-3.0-or-later
use glam::Vec3;
use topiary::{Library, Mesh};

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
