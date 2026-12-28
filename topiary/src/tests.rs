// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use glam::Vec3;
use serde::Deserialize;

fn fixture(path: &str) -> Result<Vec<u8>, String> {
    let path = path.strip_prefix("models/").ok_or(path)?;
    std::fs::read(format!("tests/fixtures/{path}")).map_err(|e| e.to_string())
}

#[test]
fn transformed_profile_has_outward_faces_and_painted_tips() {
    #[derive(Deserialize)]
    struct Expected {
        min: [f32; 3],
        max: [f32; 3],
        tip: [f32; 3],
        color: [f32; 3],
        glow: f32,
    }
    let want: Expected = serde_json::from_slice(&fixture("models/expect.json").unwrap()).unwrap();
    let library = Library::load(fixture).unwrap();
    let mesh = library.mesh("ring", 0.).unwrap();
    assert_eq!(library.names(), ["ring"]);
    assert!(library.mesh("missing", 0.).is_none());
    let points = mesh.vertices.iter().map(|v| Vec3::from(v.position));
    assert!(
        points
            .clone()
            .reduce(Vec3::min)
            .unwrap()
            .abs_diff_eq(want.min.into(), 1e-5)
    );
    assert!(
        points
            .reduce(Vec3::max)
            .unwrap()
            .abs_diff_eq(want.max.into(), 1e-5)
    );
    let tip = mesh
        .vertices
        .iter()
        .find(|v| Vec3::from(v.position).abs_diff_eq(want.tip.into(), 1e-5))
        .unwrap();
    assert!(Vec3::from(tip.color).abs_diff_eq(want.color.into(), 1e-5));
    assert_eq!(tip.glow, want.glow);
    assert_eq!(mesh.indices.len(), 8 * 3);
    let center = Vec3::from(want.min).midpoint(want.max.into());
    for face in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] =
            [face[0], face[1], face[2]].map(|i| Vec3::from(mesh.vertices[i as usize].position));
        let normal = (b - a).cross(c - a);
        assert!(normal.dot(a - center) > 0.);
        for &i in face {
            let n = Vec3::from(mesh.vertices[i as usize].normal);
            assert!(n.is_normalized() && normal.dot(n) > 0.);
        }
    }
}

fn edit(name: &str, pointer: &str, replacement: &serde_json::Value) -> Result<Library, String> {
    Library::load(|path| {
        let bytes = fixture(path)?;
        if path != format!("models/{name}") {
            return Ok(bytes);
        }
        let mut data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        *data.pointer_mut(pointer).unwrap() = replacement.clone();
        Ok(serde_json::to_vec(&data).unwrap())
    })
}

#[test]
fn rejects_broken_assets_with_filename_and_object() {
    type Case = (String, String, serde_json::Value, String);
    let errors: Vec<Case> =
        serde_json::from_slice(&fixture("models/errors.json").unwrap()).unwrap();
    for (name, pointer, value, object) in errors {
        let error = edit(&name, &pointer, &value).expect_err(&pointer);
        assert!(
            error.contains(&name) && error.contains(&object),
            "{pointer} yielded {error}"
        );
    }
}

fn pose_data() -> serde_json::Value {
    serde_json::from_slice(&fixture("models/poses.json").unwrap()).unwrap()
}

fn posed_library(name: &str) -> Result<Library, String> {
    edit("sample.json", "/models/ring", &pose_data()[name])
}

fn contains_tip(mesh: &Mesh, key: &str) -> bool {
    let want: [f32; 3] = serde_json::from_value(pose_data()[key].clone()).unwrap();
    mesh.vertices
        .iter()
        .any(|v| Vec3::from(v.position).abs_diff_eq(want.into(), 1e-5) && v.color[0] == 1.)
}

#[test]
fn repetition_places_orbits_and_rows() {
    for (name, key) in [("crown", "crown_tip"), ("row", "row_tip")] {
        let mesh = posed_library(name).unwrap().mesh("ring", 0.).unwrap();
        assert_eq!(mesh.vertices.len(), 4 * 6);
        assert!(contains_tip(&mesh, key));
    }
}

#[test]
fn scatter_varies_each_copy_but_reloads_deterministically() {
    let spray = || posed_library("spray").unwrap().mesh("ring", 0.).unwrap();
    let a = spray();
    let b = spray();
    for (a, b) in a.vertices.iter().zip(&b.vertices) {
        assert_eq!(a.position, b.position);
    }
    let mut tips = a
        .vertices
        .as_chunks::<6>()
        .0
        .iter()
        .map(|p| p.last().unwrap());
    let first = tips.next().unwrap();
    assert!(tips.clone().any(|v| v.position != first.position));
    assert!(tips.clone().any(|v| v.color != first.color));
    assert!(tips.any(|v| v.normal != first.normal));
    let other = Library::load(|path| {
        let data = fixture(path)?;
        if path.ends_with("index.json") {
            let mut index: serde_json::Value = serde_json::from_slice(&data).unwrap();
            index["seed"] = serde_json::Value::from(1u64);
            return Ok(serde_json::to_vec(&index).unwrap());
        }
        let mut scene: serde_json::Value = serde_json::from_slice(&data).unwrap();
        scene["models"]["ring"] = pose_data()["spray"].clone();
        Ok(serde_json::to_vec(&scene).unwrap())
    })
    .unwrap()
    .mesh("ring", 0.)
    .unwrap();
    assert_ne!(other.vertices[0].position, a.vertices[0].position);
}

#[test]
fn rotating_and_swinging_parent_moves_child_and_loops() {
    let [start, quarter, end]: [f32; 3] =
        serde_json::from_value(pose_data()["times"].clone()).unwrap();
    for (name, key) in [("arm", "swing_tip"), ("wheel", "wheel_tip")] {
        let library = posed_library(name).unwrap();
        let initial = library.mesh("ring", start).unwrap();
        let moving = library.mesh("ring", quarter).unwrap();
        let final_pose = library.mesh("ring", end).unwrap();
        assert!(contains_tip(&moving, key));
        assert!(!contains_tip(&initial, key));
        assert_ne!(moving.vertices[0].normal, initial.vertices[0].normal);
        for (a, b) in initial.vertices.iter().zip(&final_pose.vertices) {
            assert!(Vec3::from(a.position).abs_diff_eq(b.position.into(), 1e-5));
        }
    }
}

#[test]
fn invalid_motion_or_scatter_is_rejected_at_load() {
    for name in ["empty", "excess", "broken"] {
        let error = posed_library(name).unwrap_err();
        assert!(
            error.contains("sample.json") && error.contains("ring"),
            "{error}"
        )
    }
}

#[derive(Deserialize)]
struct Catalog {
    budgets: Vec<(usize, Vec<String>)>,
    moving: Vec<String>,
    poses: [f32; 3],
    hedges: Vec<String>,
    flowers: Vec<String>,
    width: f32,
    height: f32,
}

fn garden() -> (Library, Catalog) {
    let catalog: Catalog =
        serde_json::from_slice(&fixture("models/catalog.json").unwrap()).unwrap();
    let library =
        Library::load(|path| std::fs::read(format!("../assets/{path}")).map_err(|e| e.to_string()))
            .unwrap();
    (library, catalog)
}

#[test]
fn garden_catalog_builds_renderable_models_within_budget() {
    let (library, catalog) = garden();
    let mut violations = vec![];
    for (budget, ids) in catalog.budgets {
        for id in ids {
            let Some(mesh) = library.mesh(&id, catalog.poses[0]) else {
                violations.push(format!("missing {id}"));
                continue;
            };
            let count = mesh.indices.len() / 3;
            if count == 0 || count > budget {
                violations.push(format!("{id}: {count} triangles, budget {budget}"))
            }
            let points = mesh.vertices.iter().map(|v| Vec3::from(v.position));
            let min = points.clone().reduce(Vec3::min).unwrap();
            let max = points.reduce(Vec3::max).unwrap();
            println!("{id}: {count}, {min:.2} .. {max:.2}");
            if catalog.hedges.contains(&id) {
                assert!(
                    min.y <= 0.
                        && max.y >= catalog.height
                        && (max - min).x >= catalog.width
                        && (max - min).z >= catalog.width
                );
            }
            if catalog.moving.contains(&id) {
                for time in &catalog.poses[1..] {
                    let other = library.mesh(&id, *time).unwrap();
                    assert!(
                        mesh.vertices
                            .iter()
                            .zip(&other.vertices)
                            .any(|(a, b)| a.position != b.position),
                        "{id} does not move"
                    );
                    assert_eq!(mesh.indices, other.indices);
                }
            }
            for face in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [face[0], face[1], face[2]]
                    .map(|i| Vec3::from(mesh.vertices[i as usize].position));
                assert!((b - a).cross(c - a).length_squared() > 0.0, "{id}");
            }
            for v in &mesh.vertices {
                assert!(Vec3::from(v.position).is_finite() && Vec3::from(v.normal).is_normalized());
                assert!(v.color.iter().all(|c| (0.0..=1.0).contains(c)));
            }
        }
    }
    assert!(violations.is_empty(), "{violations:?}");
}

#[test]
fn folded_leaf_has_a_crease_and_no_hidden_back_faces() {
    let fold: serde_json::Value =
        serde_json::from_slice(&fixture("models/fold.json").unwrap()).unwrap();
    let library = edit("index.json", "/profiles/kite", &fold["profile"]).unwrap();
    let mesh = library.mesh("ring", 0.).unwrap();
    assert_eq!(mesh.indices.len(), 4 * 3);
    for key in ["front", "back"] {
        let expected: [f32; 3] = serde_json::from_value(fold[key].clone()).unwrap();
        let extreme = mesh.vertices.iter().map(|v| v.position[0]);
        let x = if key == "front" {
            extreme.reduce(f32::min)
        } else {
            extreme.reduce(f32::max)
        };
        assert!((x.unwrap() - expected[0]).abs() < 1e-5);
    }
}

#[test]
fn verge_species_are_distinct_even_without_color() {
    let (library, catalog) = garden();
    let mut shapes = Vec::new();
    for id in catalog.flowers {
        let mesh = library.mesh(&id, catalog.poses[0]).unwrap();
        let shape: Vec<_> = mesh.vertices.iter().map(|v| v.position).collect();
        assert!(
            !shapes.contains(&shape),
            "{id} repeats another species' silhouette"
        );
        shapes.push(shape);
    }
}

#[test]
fn external_pose_moves_only_the_named_subtree_and_keeps_the_template_intact() {
    let model = serde_json::json!([
        {"use":"kite","paint":"ruby","bone":"tip","at":[0., 1., 0.],
         "motion":{"period":2.,"wave":[0.,0.,90.]}},
        {"use":"kite","paint":"ruby"}
    ]);
    let library = edit("sample.json", "/models/ring", &model).unwrap();
    let rest = library.mesh("ring", 0.5).unwrap();
    let mut calls = 0;
    let posed = library
        .pose("ring", 0.5, |bone, at, vertices| {
            assert_eq!(bone, "tip");
            assert_eq!(at, Vec3::Y);
            assert_eq!(vertices.len(), rest.vertices.len() / 2);
            for v in vertices {
                v.position[0] += 1.;
            }
            calls += 1;
        })
        .unwrap();
    assert_eq!(calls, 1);
    let unchanged = library.mesh("ring", 0.5).unwrap();
    for (i, v) in posed.iter().enumerate() {
        let p = rest.vertices[i].position;
        assert_eq!(p, unchanged.vertices[i].position);
        assert_eq!(
            v.position[0],
            p[0] + if i < posed.len() / 2 { 1. } else { 0. }
        );
    }
}
