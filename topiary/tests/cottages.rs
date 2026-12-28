// SPDX-License-Identifier: AGPL-3.0-or-later
use glam::Vec3;
use topiary::Library;

#[test]
fn cottages_fit_the_verge_with_lit_windows_facing_the_path() {
    let garden =
        Library::load(|path| std::fs::read(format!("../assets/{path}")).map_err(|e| e.to_string()))
            .unwrap();
    for name in ["star_cottage", "bell_cottage"] {
        let mesh = garden.mesh(name, 0.).unwrap();
        let points = mesh.vertices.iter().map(|v| Vec3::from(v.position));
        let min = points.clone().reduce(Vec3::min).unwrap();
        let max = points.reduce(Vec3::max).unwrap();
        assert!(mesh.indices.len() <= 6000 * 3, "{name} over budget");
        assert!(min.y <= 0. && (1.4..1.55).contains(&max.y), "{name}");
        assert!(min.x >= -0.46 && max.x <= 0.46 && max.z <= 0.46, "{name}");
        // Only the steps project beyond the eaves on the path side.
        assert!((-0.53..-0.46).contains(&min.z), "{name}");
        assert!(
            mesh.vertices
                .iter()
                .all(|v| v.position[2] >= -0.46 || v.position[1] < 0.12),
            "{name}"
        );
        let door = Vec3::new(0., 0.39, -0.37);
        assert!(
            mesh.vertices.iter().any(|v| {
                let [r, g, b] = v.color;
                v.glow > 0.9 && r > 0.9 && g > b && door.distance(v.position.into()) < 0.05
            }),
            "{name} has no light in the front door"
        );
    }
}
