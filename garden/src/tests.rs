// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

const WORLD: &[u8] = include_bytes!("../../assets/world.json");

#[test]
fn the_packaged_world_can_start() {
    assert!(Config::parse(WORLD).is_ok());
}

#[test]
fn rejects_broken_world_data_before_generating() {
    for (path, bad) in [
        ("/version", "2"),
        ("/unit", "\"pixels\""),
        ("/sizes/0/rows", "0"),
        ("/sizes/0/landmarks", "99"),
        ("/sizes/0/weak", "500"),
        ("/sizes/0/animals", "9999"),
        ("/start/u", "1.1"),
        ("/gate/v", "0.5"),
        ("/animals/0", "\"unicorn\""),
        ("/radius", "0.5"),
        ("/biome_span", "0"),
        ("/change_seconds/1", "-1"),
    ] {
        let mut world: serde_json::Value = serde_json::from_slice(WORLD).unwrap();
        *world.pointer_mut(path).unwrap() = serde_json::from_str(bad).unwrap();
        let err = Config::parse(&serde_json::to_vec(&world).unwrap()).err();
        assert!(
            err.is_some_and(
                |s| s.contains("world.json") && s.contains(path.split('/').nth(1).unwrap())
            ),
            "{path}"
        );
    }
}

fn game(seed: u64, size: usize) -> Game {
    Game::new(&Config::parse(WORLD).unwrap(), size, seed).unwrap()
}

fn find(g: &Game, kind: &str) -> Item {
    g.items
        .iter()
        .find(|it| it.kind == kind)
        .unwrap_or_else(|| panic!("missing {kind}"))
        .clone()
}

#[test]
fn changing_only_start_data_changes_player_pose() {
    let source = game(0, 0);
    let mut world: serde_json::Value = serde_json::from_slice(WORLD).unwrap();
    world["start"]["u"] = world["gate"]["u"][0].clone();
    world["start"]["yaw"] = world["gate"]["yaw"].clone();
    let config = Config::parse(&serde_json::to_vec(&world).unwrap()).unwrap();
    let moved = Game::new(&config, source.size, source.seed).unwrap();
    assert_ne!(source.x, moved.x);
    assert_ne!(source.yaw, moved.yaw);
    assert_eq!(moved.tile(moved.x as i32, moved.z as i32), Tile::Path);
}

#[test]
fn generation_varies_planting_hedges_and_key_by_seed() {
    let a = game(1, 0);
    let b = game(2, 0);
    let c = game(1, 0);
    assert_eq!(
        serde_json::to_vec(&a).unwrap(),
        serde_json::to_vec(&c).unwrap()
    );
    assert_ne!(a.tiles, b.tiles);
    let key = |g: &Game| {
        let item = find(g, "key");
        (item.x, item.z)
    };
    assert_ne!(key(&a), key(&b));
    assert!(
        (0..a.width as i32).any(|x| (0..a.height as i32).any(|z| a.biome(x, z) != b.biome(x, z)))
    );
}

fn verify_paths(g: &Game) {
    use std::collections::{HashSet, VecDeque};
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([(g.x.round() as i32, g.z.round() as i32)]);
    let large: HashSet<_> = g
        .items
        .iter()
        .filter(|i| {
            matches!(
                i.kind.as_str(),
                "oak" | "mill" | "fountain" | "statue" | "willow" | "gate"
            )
        })
        .map(|i| (i.x as i32, i.z as i32))
        .collect();
    let path = |x, z| matches!(g.tile(x, z), Tile::Path | Tile::Cut);
    let mut edges = 0;
    while let Some((x, z)) = queue.pop_front() {
        assert!(path(x, z));
        if !seen.insert((x, z)) {
            continue;
        }
        assert!(x > 0 && z > 0 && x < g.width as i32 - 1 && z < g.height as i32 - 1);
        for pos in [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)] {
            if path(pos.0, pos.1) && !large.contains(&pos) {
                edges += 1;
                queue.push_back(pos);
            }
        }
    }
    assert!(edges / 2 >= seen.len(), "no alternative routes");
    for i in &g.items {
        let p = (i.x.round() as i32, i.z.round() as i32);
        if large.contains(&p) {
            let (x, z) = p;
            let entries = [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)]
                .into_iter()
                .filter(|nb| seen.contains(nb))
                .count();
            if i.kind == "gate" {
                assert_eq!(entries, 1)
            } else {
                assert_eq!(entries, 4)
            }
        } else {
            assert!(
                seen.contains(&p),
                "unreachable {} in seed {}",
                i.kind,
                g.seed
            );
        }
    }
    let mut weak = 0;
    for z in 0..g.height as i32 {
        for x in 0..g.width as i32 {
            if matches!(g.tile(x, z), Tile::Weak | Tile::Cut) {
                let sides = [
                    path(x - 1, z),
                    path(x + 1, z),
                    path(x, z - 1),
                    path(x, z + 1),
                ];
                assert!(
                    matches!(
                        sides,
                        [true, true, false, false] | [false, false, true, true]
                    ),
                    "{sides:?}"
                );
                weak += 1;
            }
        }
    }
    assert!(weak >= 2);
}

#[test]
fn every_size_solvable_before_using_tools() {
    let mut area = 0;
    for size in 0..4 {
        for seed in 0..12 {
            let g = game(seed, size);
            assert!(g.width * g.height > area);
            for k in ["saw", "key", "bell", "gate", "fuel", "mushroom"] {
                find(&g, k);
            }
            assert!(!g.saw && !g.key && !g.won);
            verify_paths(&g);
        }
        let g = game(0, size);
        area = g.width * g.height;
    }
}

fn face(g: &mut Game, x: f32, z: f32) {
    let (a, b) = (x as i32, z as i32);
    let (px, pz) = [(a, b + 1), (a, b - 1), (a - 1, b), (a + 1, b)]
        .into_iter()
        .find(|&(xx, zz)| {
            g.tile(xx, zz) == Tile::Path
                && !g.items.iter().any(|i| {
                    i.x as i32 == xx
                        && i.z as i32 == zz
                        && matches!(
                            i.kind.as_str(),
                            "gate" | "mill" | "statue" | "willow" | "oak" | "fountain"
                        )
                })
        })
        .unwrap();
    g.x = px as f32;
    g.z = pz as f32;
    g.yaw = (x - g.x).atan2(g.z - z);
}

fn use_item(g: &mut Game, kind: &str) -> String {
    let i = find(g, kind);
    face(g, i.x, i.z);
    assert_eq!(g.target().map(|t| t.0), Some(i.id), "{kind}");
    g.interact(i.id)
}

#[test]
fn gate_blocks_until_key_is_used_and_clue_names_its_landmark() {
    let mut g = game(10, 0);
    let locked = use_item(&mut g, "gate");
    assert!(!g.won);
    let key = find(&g, "key");
    let place = g
        .items
        .iter()
        .find(|i| {
            (i.x - key.x).abs() == 1.
                && (i.z - key.z).abs() == 1.
                && matches!(
                    i.kind.as_str(),
                    "mill" | "statue" | "willow" | "oak" | "fountain"
                )
        })
        .unwrap();
    let name = match place.kind.as_str() {
        "mill" => "Mühle",
        "willow" => "Weide",
        "fountain" => "Brunnen",
        "statue" => "Statue",
        "oak" => "Eiche",
        _ => unreachable!(),
    };
    assert!(g.clue().contains(name) && locked.contains(name));
    use_item(&mut g, "key");
    assert!(g.key && !g.won);
    assert!(!g.items.iter().any(|i| i.id == key.id));
    use_item(&mut g, "gate");
    assert!(g.won);
}

#[test]
fn movement_uses_pose_and_cannot_pass_gate_or_hedges() {
    let mut g = game(90, 1);
    let before = g.z;
    g.step(0.1, 1., 0.);
    assert!(g.z < before);
    let gate = find(&g, "gate");
    face(&mut g, gate.x, gate.z);
    for _ in 0..50 {
        g.step(0.1, 1., 0.);
    }
    assert!(g.z > gate.z + g.config.radius);
    g.yaw += std::f32::consts::FRAC_PI_2;
    for _ in 0..50 {
        g.step(0.1, 1., 0.);
    }
    assert!((g.x - gate.x).abs() < 0.5);
}

#[test]
fn looking_away_or_leaving_reach_cancels_the_action() {
    let mut g = game(3, 1);
    let item = find(&g, "saw");
    g.interact(item.id);
    assert!(!g.saw);
    face(&mut g, item.x, item.z);
    assert_eq!(g.target().map(|t| t.0), Some(item.id));
    g.yaw += std::f32::consts::PI;
    assert_ne!(g.target().map(|t| t.0), Some(item.id));
    g.interact(item.id);
    assert!(!g.saw);
    use_item(&mut g, "saw");
    assert!(g.saw);
    g.interact(item.id);
    assert_eq!(g.fuel, 1);
}

fn weak(g: &Game) -> (f32, f32) {
    let idx = g.tiles.iter().position(|t| *t == Tile::Weak).unwrap();
    ((idx % g.width) as f32, (idx / g.width) as f32)
}

fn try_cut(g: &mut Game) -> Tile {
    let (x, z) = weak(g);
    face(g, x, z);
    let (id, _) = g.target().expect("weak point in reach");
    g.interact(id);
    g.tile(x as i32, z as i32)
}

#[test]
fn one_cut_per_tank_and_no_cuts_without_saw() {
    let mut g = game(3, 0);
    assert_eq!(try_cut(&mut g), Tile::Weak);
    use_item(&mut g, "saw");
    assert_eq!(try_cut(&mut g), Tile::Cut);
    assert_eq!(try_cut(&mut g), Tile::Weak);
    use_item(&mut g, "fuel");
    assert_eq!(try_cut(&mut g), Tile::Cut);
    assert_eq!(try_cut(&mut g), Tile::Weak);
    let mut g = game(4, 0);
    use_item(&mut g, "fuel");
    assert_eq!(try_cut(&mut g), Tile::Weak);
    use_item(&mut g, "saw");
    assert_eq!(g.fuel, 2);
}

#[test]
fn bell_temporarily_points_to_gate() {
    let mut g = game(82, 0);
    let gate = find(&g, "gate");
    assert!(g.hint().is_none());
    use_item(&mut g, "bell");
    assert_eq!(g.hint(), Some([gate.x, gate.z]));
    for _ in 0..=(g.config.hint_seconds * 10.) as usize {
        g.step(0.1, 0., 0.);
    }
    assert!(g.hint().is_none());
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("gartenlabyrinth-{}-{name}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn saves_replace_only_one_slot_and_continue_exactly_after_loading() {
    let dir = TempDir::new("slots");
    let store = Store::new(dir.0.clone());
    let mut garden = game(72, 2);
    let other = game(91, 1);
    store.save(&garden).unwrap();
    store.save(&other).unwrap();
    use_item(&mut garden, "saw");
    try_cut(&mut garden);
    use_item(&mut garden, "key");
    garden.step(0.06, 1., 0.3);
    store.save(&garden).unwrap();
    let slots = store.list().unwrap();
    assert_eq!(
        slots.iter().map(|s| s.seed).collect::<Vec<_>>(),
        [garden.seed, other.seed]
    );
    assert!(slots[0].key && !slots[1].key && !slots[0].name.is_empty());
    let mut reloaded = store.load(garden.seed).unwrap();
    for g in [&mut reloaded, &mut garden] {
        g.step(0.1, 0., 1.);
    }
    assert_eq!(
        serde_json::to_string(&garden).unwrap(),
        serde_json::to_string(&reloaded).unwrap()
    );
    store.delete(other.seed).unwrap();
    assert!(store.load(other.seed).is_err());
    assert_eq!(store.list().unwrap().len(), 1);
}

#[test]
fn invalid_local_slot_cannot_damage_or_hide_other_saves() {
    let dir = TempDir::new("invalid");
    let store = Store::new(dir.0.clone());
    let good = game(12, 1);
    let mut bad = game(13, 0);
    store.save(&good).unwrap();
    std::fs::write(dir.0.join(format!("{}.json", bad.seed)), b"{").unwrap();
    assert!(store.load(bad.seed).is_err());
    assert_eq!(store.list().unwrap().len(), 1);
    bad.width += 1;
    assert!(store.save(&bad).is_err());
    assert!(store.load(good.seed).is_ok());
}

fn branches(g: &Game, cut: usize) -> Vec<bool> {
    let w = g.width;
    let d = if g.tiles[cut + 1].walkable() { 1 } else { w };
    [cut - d, cut + d]
        .into_iter()
        .flat_map(|cell| [cell - 1, cell + 1, cell - w, cell + w])
        .map(|i| g.tiles[i].walkable())
        .collect()
}

#[test]
fn mushroom_reshapes_routes_around_existing_cuts_without_moving_landmarks() {
    for size in 0..4 {
        for seed in 0..10 {
            let mut g = game(seed, size);
            use_item(&mut g, "saw");
            use_item(&mut g, "fuel");
            assert_eq!(try_cut(&mut g), Tile::Cut);
            assert_eq!(try_cut(&mut g), Tile::Cut);
            for _ in 0..2 {
                let old = g.clone();
                let id = find(&g, "mushroom").id;
                use_item(&mut g, "mushroom");
                assert_eq!(g.changes, old.changes + 1);
                assert!(!g.items.iter().any(|i| i.id == id));
                for i in old.items.iter().filter(|i| i.id != id) {
                    let same = g.items.iter().find(|it| it.id == i.id).unwrap();
                    assert_eq!((i.x, i.z, i.yaw), (same.x, same.z, same.yaw));
                }
                let mut changed = 0;
                let mut replanted = 0;
                for (idx, t) in old.tiles.iter().enumerate() {
                    let (x, z) = ((idx % g.width) as i32, (idx / g.width) as i32);
                    changed += usize::from(t.walkable() != g.tiles[idx].walkable());
                    replanted += usize::from(g.biome(x, z) != old.biome(x, z));
                    if *t == Tile::Cut {
                        assert_eq!(g.tiles[idx], Tile::Cut);
                        assert_ne!(
                            branches(&old, idx),
                            branches(&g, idx),
                            "seed {seed}, size {size}, cut {idx}"
                        );
                    }
                }
                assert!(changed > g.tiles.len() / 20 && replanted > g.tiles.len() / 4);
                verify_paths(&g);
            }
        }
    }
}

#[test]
fn spontaneous_change_during_walk_keeps_current_passage_open() {
    let mut g = game(10, 1);
    let initial = g.z;
    for _ in 0..8 {
        g.step(0.1, 1., 0.);
    }
    assert!((g.z - initial).abs() > 0.5);
    let (x, z) = (g.x, g.z);
    let mut change = None;
    for _ in 0..=(g.config.change_seconds[1] * 10.) as usize {
        change = g.step(0.1, 0., 0.);
        if change.is_some() {
            break;
        }
    }
    assert!(change.is_some());
    assert_eq!(g.changes, 1);
    assert_eq!((g.x, g.z), (x, z));
    assert!(g.can_stand(x, z));
    verify_paths(&g);
}
