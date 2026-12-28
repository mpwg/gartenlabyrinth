// SPDX-License-Identifier: AGPL-3.0-or-later
use glam::Vec3;
use topiary::{Library, Mesh};

fn garden() -> Library {
    Library::load(|path| std::fs::read(format!("../assets/{path}")).map_err(|e| e.to_string()))
        .unwrap()
}

fn bounds(mesh: &Mesh) -> (Vec3, Vec3) {
    let points = mesh.vertices.iter().map(|v| Vec3::from(v.position));
    (
        points.clone().reduce(Vec3::min).unwrap(),
        points.reduce(Vec3::max).unwrap(),
    )
}

#[test]
fn rose_arch_bridges_a_path_along_z() {
    let arch = garden().mesh("rose_arch", 0.).unwrap();
    let (min, max) = bounds(&arch);
    assert!(min.x <= -1.6 && max.x >= 1.6 && (3.15..3.8).contains(&max.y));
    // Both feet must touch the ground and the central walkway must stay clear.
    for sign in [-1., 1.] {
        assert!(arch.vertices.iter().any(|v| {
            let [x, y, _] = v.position;
            sign * x > 1.3 && y <= 0.
        }));
    }
    for face in arch.indices.as_chunks::<3>().0 {
        let triangle = face.map(|i| arch.vertices[i as usize].position);
        assert!(
            triangle.iter().all(|p| p[0] <= -1.)
                || triangle.iter().all(|p| p[0] >= 1.)
                || triangle.iter().all(|p| p[1] >= 2.),
            "obstructed path at {triangle:?}"
        );
    }
}

#[test]
fn warm_lights_mark_the_path_and_rise_above_the_hedge() {
    let library = garden();
    for (name, height) in [
        ("garden_lamp", 0.9..1.6),
        ("rose_arch", 3.15..3.8),
        ("giant_cap", 5.0..6.1),
    ] {
        let mesh = library.mesh(name, 0.).unwrap();
        let (min, max) = bounds(&mesh);
        assert!(
            min.y <= 0. && height.contains(&max.y),
            "{name}: {min}..{max}"
        );
        assert!(
            mesh.vertices.iter().any(|v| {
                let [r, g, b] = v.color;
                v.position[1] > max.y * 0.5 && v.glow > 0.8 && r > 0.9 && g > b
            }),
            "{name} lacks a warm highlight"
        );
    }
}

#[test]
fn ground_cover_fits_the_verge_and_daisy_budget() {
    let library = garden();
    let daisies = library.mesh("daisies", 0.).unwrap();
    assert!(daisies.indices.len() <= 500 * 3);
    let (min, max) = bounds(&daisies);
    assert!(min.y <= 0. && (0.25..0.6).contains(&max.y));

    let (min, max) = bounds(&library.mesh("mossrock", 0.).unwrap());
    assert!(min.y <= 0. && (0.36..0.55).contains(&(max.x - min.x)));

    let (min, max) = bounds(&library.mesh("petals", 0.).unwrap());
    assert!(min.y >= 0. && max.y < 0.05, "floating or buried petals");
    for span in [max.x - min.x, max.z - min.z] {
        assert!((1.9..2.7).contains(&span), "scatter spans {span} m");
    }
}
