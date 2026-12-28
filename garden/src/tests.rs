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

#[test]
fn bloom_tracks_only_changed_walkable_links_without_persisting_effects() {
    let mut g = game(13, 1);
    let entrance = [g.x, g.z];
    assert_eq!(g.start(), entrance);
    assert_eq!(g.hint_elapsed(), None);
    use_item(&mut g, "bell");
    assert_eq!(g.hint_elapsed(), Some(0.));
    for _ in 0..2 {
        let before = g.clone();
        use_item(&mut g, "mushroom");
        assert_eq!(g.start(), entrance);
        assert_eq!(g.bloom.origin, [g.x, g.z]);
        assert!(!g.bloom.links.is_empty());
        for &[x, z] in &g.bloom.links {
            assert_ne!(before.tile(x, z).walkable(), g.tile(x, z).walkable());
        }
        assert!(serde_json::to_value(&g).unwrap().get("bloom").is_none());
    }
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
            matches!(g.tile(xx, zz), Tile::Path | Tile::Cut)
                && !g.items.iter().any(|i| {
                    i.x as i32 == xx
                        && i.z as i32 == zz
                        && matches!(
                            i.kind.as_str(),
                            "gate" | "mill" | "statue" | "willow" | "oak" | "fountain"
                        )
                })
        })
        .unwrap_or_else(|| panic!("no entrance seed {} size {} at {x},{z}", g.seed, g.size));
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

fn wildlife(i: &Item) -> bool {
    matches!(
        i.kind.as_str(),
        "fox" | "rabbit" | "squirrel" | "frog" | "bird"
    )
}

#[test]
fn starting_view_varies_but_always_faces_an_animal() {
    let source = game(0, 0);
    assert!((1..9).any(|s| (source.yaw - game(s, 0).yaw).abs() > 0.05));
    for size in 0..4 {
        for seed in 0..8 {
            let g = game(seed, size);
            let animal = g.items.iter().filter(|i| wildlife(i)).find(|i| {
                let (x, z) = (i.x - g.x, i.z - g.z);
                x.hypot(z) < 2. && (x * g.yaw.sin() - z * g.yaw.cos()) / x.hypot(z) > 0.9
            });
            assert!(animal.is_some(), "size {size}, seed {seed}");
        }
    }
}

fn steps_to(g: &Game, animal: &Item, goal: &Item) -> usize {
    use std::collections::{HashSet, VecDeque};
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([(animal.x.round() as i32, animal.z.round() as i32, 0)]);
    while let Some((x, z, d)) = queue.pop_front() {
        if (x as f32, z as f32) == (goal.x, goal.z) {
            return d;
        }
        if !seen.insert((x, z))
            || !matches!(g.tile(x, z), Tile::Path | Tile::Cut)
            || g.items.iter().any(|i| {
                i.x == x as f32
                    && i.z == z as f32
                    && matches!(
                        i.kind.as_str(),
                        "mill" | "fountain" | "statue" | "oak" | "willow" | "gate"
                    )
            })
        {
            continue;
        }
        queue.extend([
            (x - 1, z, d + 1),
            (x + 1, z, d + 1),
            (x, z - 1, d + 1),
            (x, z + 1, d + 1),
        ]);
    }
    panic!("goal inaccessible")
}

#[test]
fn a_nearby_animal_guides_along_walkable_paths_to_the_current_goal() {
    for goal in ["key", "gate"] {
        let mut g = game(47, 1);
        let (x, z) = (g.x, g.z);
        if goal == "gate" {
            use_item(&mut g, "key");
            (g.x, g.z) = (x, z);
        }
        let goal = find(&g, goal);
        let guide = g
            .items
            .iter()
            .filter(|i| wildlife(i))
            .min_by(|a, b| {
                let dist = |i: &Item| (i.x - x).hypot(i.z - z);
                dist(a).total_cmp(&dist(b))
            })
            .unwrap()
            .clone();
        let initial = steps_to(&g, &guide, &goal);
        let mut last = (guide.x, guide.z);
        for _ in 0..36 {
            g.step(0.1, 0., 0.);
            let animal = g.items.iter().find(|i| i.id == guide.id).unwrap();
            assert!(g.can_stand(animal.x, animal.z));
            assert!(
                (animal.x - last.0).hypot(animal.z - last.1) < 0.2,
                "teleported"
            );
            last = (animal.x, animal.z);
        }
        let animal = g.items.iter().find(|i| i.id == guide.id).unwrap();
        assert!(
            steps_to(&g, animal, &goal) < initial,
            "failed to guide towards {}",
            goal.kind
        );
    }
}

#[test]
fn the_guide_waits_for_the_visitor_to_clear_its_landing() {
    let mut g = game(1, 1);
    let index = g.items.iter().position(wildlife).unwrap();
    let z = g.items[index].z;
    for _ in 0..180 {
        g.step(1. / 60., 0., 0.);
        assert_eq!(g.items[index].z, z);
    }
    // Step aside into an open side branch.
    let side = if g.can_stand(g.x + 1., g.z) { 1. } else { -1. };
    assert!(g.can_stand(g.x + side, g.z));
    g.x += side;
    // The fox first pivots out of its greeting pose without advancing.
    for _ in 0..18 {
        g.step(1. / 60., 0., 0.);
        let guide = &g.items[index];
        if guide.travel().unwrap().turn == 0. {
            break;
        }
        assert_eq!(guide.z, z);
    }
    assert_eq!(g.items[index].travel().unwrap().turn, 0.);
    for _ in 0..69 {
        g.step(1. / 60., 0., 0.);
    }
    assert_eq!(g.items[index].z, z + 1.);
}

#[test]
fn guides_turn_in_place_then_walk_exactly_one_tile_before_resting() {
    for (dx, dz) in [(0., -1.), (1., 0.), (0., 1.), (-1., 0.)] {
        let mut g = game(47, 1);
        let index = g.items.iter().position(wildlife).unwrap();
        let (x, z) = (0..g.tiles.len())
            .map(|cell| ((cell % g.width) as f32, (cell / g.width) as f32))
            .find(|&(x, z)| g.can_stand(x, z) && g.can_stand(x + dx, z + dz))
            .unwrap();
        let guide = &mut g.items[index];
        (guide.x, guide.z) = (x, z);
        guide.yaw = (-dx).atan2(dz);
        let end = (x + dx, z + dz);
        guide.motion = Some(animals::Motion::default());
        guide.motion.as_mut().unwrap().to = Some(end.0 as usize + end.1 as usize * g.width);
        let mut turns = vec![];
        let mut steps = vec![];
        let mut last = 0.;
        let dt = 1. / 60.;
        for _ in 0..120 {
            g.step(dt, 0., 0.);
            let i = &g.items[index];
            let travel = i.travel().unwrap();
            if travel.turn != 0. {
                assert_eq!((i.x, i.z), (x, z));
                assert_eq!(travel.progress, 0.);
                turns.push(travel.turn.abs());
                continue;
            }
            assert!((i.yaw.sin() - dx).abs() < 0.00001);
            assert!((-i.yaw.cos() - dz).abs() < 0.00001);
            let distance = (i.x - x).hypot(i.z - z);
            assert!(distance > last);
            steps.push(distance - last);
            last = distance;
            if (i.x, i.z) == end {
                assert_eq!(travel, Travel::default());
                break;
            }
            assert_eq!(travel.progress, distance);
        }
        assert_eq!(last, 1.);
        assert!(turns[0] < 0.5 && turns[turns.len() / 2] == 1.);
        assert!(steps[0] < 0.5 * steps[steps.len() / 2]);
        assert!(*steps.last().unwrap() < 0.5 * steps[steps.len() / 2]);
        assert!((steps.len() as f32 * dt - 1. / g.config.animal_speed).abs() <= dt);
    }
}

#[test]
fn a_saved_turn_resumes_at_the_same_speed_and_older_gardens_start_from_rest() {
    let mut g = game(1, 0);
    let index = g.items.iter().position(wildlife).unwrap();
    assert!(g.items[0].travel().is_none());
    for _ in 0..120 {
        g.step(1. / 60., 0., 0.);
        if g.items[index].travel().unwrap().turn != 0. {
            break;
        }
    }
    let first = g.items[index].travel().unwrap();
    assert!(first.turn.abs() > 0.);
    let mut data = serde_json::to_value(&g).unwrap();
    let mut restored: Game = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(restored.items[index].travel(), Some(first));
    for game in [&mut g, &mut restored] {
        game.step(1. / 60., 0., 0.);
    }
    assert_eq!(restored.items[index].yaw, g.items[index].yaw);
    data["items"][index]["motion"]
        .as_object_mut()
        .unwrap()
        .remove("turn");
    let old: Game = serde_json::from_value(data).unwrap();
    assert_eq!(old.items[index].travel(), Some(Travel::default()));
}

#[test]
fn moving_animals_keep_their_footing_through_a_change_and_save() {
    let mut g = game(33, 0);
    for _ in 0..60 {
        g.step(0.1, 0., 0.);
        if g.items
            .iter()
            .any(|i| i.travel().is_some_and(|t| t.progress > 0.35))
        {
            break;
        }
    }
    assert!(
        g.items
            .iter()
            .any(|i| wildlife(i) && (i.x.fract() != 0. || i.z.fract() != 0.))
    );
    use_item(&mut g, "mushroom");
    let dir = TempDir::new("animals");
    let store = Store::new(dir.0.clone());
    store.save(&g).unwrap();
    let mut reload = store.load(g.seed).unwrap();
    for _ in 0..30 {
        g.step(0.1, 0., 0.);
        reload.step(0.1, 0., 0.);
        for animal in g.items.iter().filter(|i| wildlife(i)) {
            assert!(g.can_stand(animal.x, animal.z));
        }
    }
    assert_eq!(
        serde_json::to_string(&g).unwrap(),
        serde_json::to_string(&reload).unwrap()
    );
}

#[test]
fn rejects_broken_boundaries_or_invalid_destinations_in_saved_gardens() {
    let dir = TempDir::new("damaged");
    let store = Store::new(dir.0.clone());
    let g = game(40, 0);
    store.save(&g).unwrap();
    let file = dir.0.join(format!("{}.json", g.seed));
    let bytes = std::fs::read(&file).unwrap();
    let mut broken: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let moving = broken["game"]["items"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|it| it["motion"].is_object())
        .unwrap();
    moving["motion"]["to"] = g.tiles.len().into();
    std::fs::write(&file, serde_json::to_vec(&broken).unwrap()).unwrap();
    assert!(store.load(g.seed).is_err(), "animal walks off the map");
    let mut broken: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let gate = find(&g, "gate");
    let edge = gate.x as usize;
    broken["game"]["tiles"][edge] = "Path".into();
    std::fs::write(&file, serde_json::to_vec(&broken).unwrap()).unwrap();
    assert!(store.load(g.seed).is_err(), "outer wall missing");
}

#[test]
fn slot_labels_distinguish_seeds_with_matching_clock_precision() {
    let dir = TempDir::new("labels");
    let store = Store::new(dir.0.clone());
    for seed in [10_000_000, 20_000_000] {
        store.save(&game(seed, 0)).unwrap();
    }
    let slots = store.list().unwrap();
    assert_ne!(slots[0].name, slots[1].name);
}

#[test]
fn no_grabbing_the_key_through_a_diagonal_gap_between_hedges() {
    for seed in 0..100 {
        let mut g = game(seed, 0);
        let key = find(&g, "key");
        let (x, z) = (key.x as i32, key.z as i32);
        for nx in [x - 1, x + 1] {
            for nz in [z - 1, z + 1] {
                if g.can_stand(nx as f32, nz as f32)
                    && !g.tile(x, nz).walkable()
                    && !g.tile(nx, z).walkable()
                {
                    g.x = nx as f32;
                    g.z = nz as f32;
                    g.yaw = (key.x - g.x).atan2(g.z - key.z);
                    g.interact(key.id);
                    assert!(!g.key, "key reached through solid hedges, seed {seed}");
                    return;
                }
            }
        }
    }
    panic!("missing corner case")
}

#[test]
fn no_hedge_grows_through_an_animal_mid_step() {
    for seed in 0..60 {
        let mut g = game(seed, 0);
        for _ in 0..6 {
            g.step(0.1, 0., 0.);
        }
        use_item(&mut g, "mushroom");
        for i in g.items.iter().filter(|i| wildlife(i)) {
            assert!(
                g.can_stand(i.x, i.z),
                "{} in seed {} caught in hedge during transformation",
                i.kind,
                seed
            );
        }
    }
}

#[test]
fn rejects_a_corrupted_saw_cut_without_two_open_ends() {
    let dir = TempDir::new("cut");
    let store = Store::new(dir.0.clone());
    let mut g = game(42, 0);
    use_item(&mut g, "saw");
    assert_eq!(try_cut(&mut g), Tile::Cut);
    let old = g.tiles.iter().position(|t| *t == Tile::Cut).unwrap();
    let gate = find(&g, "gate");
    let broken = gate.z as usize * g.width + gate.x as usize;
    g.tiles.swap(old, broken);
    assert!(store.save(&g).is_err());
}

#[test]
fn garden_names_refer_to_a_landmark_other_than_the_hiding_place() {
    let dir = TempDir::new("place");
    let store = Store::new(dir.0.clone());
    for seed in 0..15 {
        let mut g = game(seed, 0);
        store.save(&g).unwrap();
        let name = store.list().unwrap().remove(0).name;
        let mentions = |s: &str| name.to_lowercase().contains(s);
        let mut found = false;
        for (kind, text) in [
            ("mill", "mühle"),
            ("oak", "eiche"),
            ("statue", "statue"),
            ("willow", "weide"),
            ("fountain", "brunnen"),
        ] {
            if mentions(text) {
                let item = find(&g, kind);
                let key = find(&g, "key");
                assert!(
                    (item.x - key.x).hypot(item.z - key.z) > 2.,
                    "name revealed the key"
                );
                found = true;
            }
        }
        assert!(found, "missing real landmark in {name}");
        use_item(&mut g, "mushroom");
        use_item(&mut g, "key");
        store.save(&g).unwrap();
        assert_eq!(store.list().unwrap().remove(0).name, name);
        store.delete(seed).unwrap();
    }
}

#[test]
fn last_visit_is_relative_to_the_save_timestamp() {
    let dir = TempDir::new("time");
    let store = Store::new(dir.0.clone());
    let g = game(716, 0);
    store.save(&g).unwrap();
    let file = dir.0.join(format!("{}.json", g.seed));
    let mut snapshot: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let now = snapshot["updated"].as_u64().unwrap();
    for (age, expected) in [
        (0, "gerade eben"),
        (95, "vor 1 Min."),
        (900, "vor 15 Min."),
        (3 * 3600 + 40, "vor 3 Std."),
        (90000, "vor 1 Tag"),
        (180000, "vor 2 Tagen"),
    ] {
        snapshot["updated"] = (now - age * 1_000_000_000u64).into();
        std::fs::write(&file, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        assert_eq!(store.list().unwrap()[0].last_visit, expected);
    }
}

#[test]
fn remembering_a_gate_clue_survives_changes_and_loading_until_the_key_is_found() {
    let dir = TempDir::new("clue");
    let store = Store::new(dir.0.clone());
    let mut g = game(19, 1);
    assert!(g.known_clue().is_none());
    let clue = use_item(&mut g, "gate");
    use_item(&mut g, "bell");
    use_item(&mut g, "mushroom");
    for _ in 0..35 {
        g.step(0.1, 0., 0.);
    }
    store.save(&g).unwrap();
    let mut loaded = store.load(g.seed).unwrap();
    assert_eq!(loaded.known_clue(), Some(clue));
    assert!(loaded.hint().is_some());
    for _ in 0..=(g.config.hint_seconds * 10.) as usize {
        assert_eq!(g.hint(), loaded.hint());
        g.step(0.1, 0., 0.);
        loaded.step(0.1, 0., 0.);
    }
    use_item(&mut loaded, "key");
    assert!(loaded.known_clue().is_none());
    let file = dir.0.join(format!("{}.json", g.seed));
    let mut snapshot: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    snapshot["game"]
        .as_object_mut()
        .unwrap()
        .remove("gate_visited");
    std::fs::write(&file, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    assert!(store.load(g.seed).unwrap().known_clue().is_none());
}

// Which rooms are actually reachable in one corridor after emerging from the cut?
fn exits(g: &Game, cut: usize, room: usize) -> Vec<usize> {
    let walk = |index: usize| g.can_stand((index % g.width) as f32, (index / g.width) as f32);
    [room - 1, room + 1, room - g.width, room + g.width]
        .into_iter()
        .filter(|&link| link != cut && walk(link))
        .map(|link| link * 2 - room)
        .filter(|&other| walk(other))
        .collect()
}

fn assert_new_exits(before: &Game, g: &Game) {
    for (cut, t) in before.tiles.iter().enumerate() {
        if *t != Tile::Cut {
            continue;
        }
        assert_eq!(g.tiles[cut], Tile::Cut);
        let axis = if before.tiles[cut - 1].walkable() {
            1
        } else {
            g.width
        };
        for room in [cut - axis, cut + axis] {
            let old = exits(before, cut, room);
            let new = exits(g, cut, room);
            assert!(
                new.iter().any(|other| !old.contains(other)),
                "no new destination after crossing cut {cut} to {room} (seed {}, change {}): {old:?} -> {new:?}",
                g.seed,
                g.changes
            );
        }
    }
}

#[test]
fn after_crossing_a_cut_the_next_corridor_leads_to_a_new_room_even_after_loading() {
    let dir = TempDir::new("reroute");
    let store = Store::new(dir.0.clone());
    for seed in 0..24 {
        let mut g = game(seed, 0);
        use_item(&mut g, "saw");
        use_item(&mut g, "fuel");
        assert_eq!(try_cut(&mut g), Tile::Cut);
        assert_eq!(try_cut(&mut g), Tile::Cut);
        for _ in 0..2 {
            store.save(&g).unwrap();
            let mut loaded = store.load(g.seed).unwrap();
            let before = g.clone();
            use_item(&mut g, "mushroom");
            use_item(&mut loaded, "mushroom");
            assert_eq!(g.tiles, loaded.tiles, "replayed routes diverge");
            assert_new_exits(&before, &g);
        }
    }
}

#[test]
fn overlapping_cuts_and_moving_animals_cannot_block_new_exits() {
    // Includes facing cuts, the starting animal on a connecting path,
    // a player standing next to a cut and two guides approaching a fork.
    for seed in [
        17, 24, 58, 59, 74, 99, 490, 571, 945, 956, 1442, 1548, 1878, 3322, 3398, 3764, 3860,
    ] {
        let mut g = game(seed, 0);
        use_item(&mut g, "saw");
        use_item(&mut g, "fuel");
        assert_eq!(try_cut(&mut g), Tile::Cut);
        assert_eq!(try_cut(&mut g), Tile::Cut);
        for _ in 0..5 {
            for _ in 0..seed % 15 {
                g.step(0.1, 0., 0.);
            }
            let before = g.clone();
            if g.items.iter().any(|i| i.kind == "mushroom") {
                use_item(&mut g, "mushroom");
            } else {
                g.transform();
            }
            for actor in g.items.iter().filter(|i| wildlife(i)) {
                assert!(g.can_stand(actor.x, actor.z), "seed {seed}");
            }
            assert_new_exits(&before, &g);
        }
    }
}

#[test]
fn looking_into_the_sky_cannot_activate_a_pickup_below_the_view() {
    let mut g = game(3, 1);
    let saw = find(&g, "saw");
    face(&mut g, saw.x, saw.z);
    assert_eq!(g.target().unwrap().0, saw.id);
    g.pitch = g.config.view_angle_degrees.to_radians() * 2.;
    assert!(g.target().is_none());
    g.interact(saw.id);
    assert!(!g.saw);
}
