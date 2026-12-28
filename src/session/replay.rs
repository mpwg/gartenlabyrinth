// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use garden::Tile;
use std::collections::{HashSet, VecDeque};

type Cell = (i32, i32);

fn game(s: &Session) -> &Game {
    s.game.as_ref().expect("active garden")
}

fn neighbours((x, z): Cell) -> [Cell; 4] {
    [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)]
}

fn position(s: &Session) -> Cell {
    let g = game(s);
    (g.x.round() as i32, g.z.round() as i32)
}

// Find an approach to the object, without walking through a landmark or the gate.
fn approach(s: &Session, goal: Cell) -> Vec<Cell> {
    let g = game(s);
    let config = serde_json::to_value(&s.config).unwrap();
    let landmarks = config["landmarks"].as_array().unwrap();
    let mut seen: HashSet<_> = g
        .items
        .iter()
        .filter(|i| i.kind == "gate" || landmarks.iter().any(|k| k == &i.kind))
        .map(|i| (i.x as i32, i.z as i32))
        .collect();
    let start = position(s);
    seen.insert(start);
    let mut paths = VecDeque::from([vec![start]]);
    while let Some(path) = paths.pop_front() {
        let next = neighbours(*path.last().unwrap());
        if next.contains(&goal) {
            return path;
        }
        for cell @ (x, z) in next {
            if matches!(g.tile(x, z), Tile::Path | Tile::Cut) && seen.insert(cell) {
                let mut branch = path.clone();
                branch.push(cell);
                paths.push_back(branch);
            }
        }
    }
    panic!("No route to {goal:?}");
}

fn face(s: &mut Session, (x, z): Cell) -> f32 {
    let g = game(s);
    let (dx, dz) = (x as f32 - g.x, z as f32 - g.z);
    s.controls.turn = dx.atan2(-dz) - g.yaw;
    dx.hypot(dz)
}

fn use_item(s: &mut Session, hz: u32, kind: &str) {
    let dt = 1. / f64::from(hz);
    let item = game(s).items.iter().find(|i| i.kind == kind).unwrap();
    let (id, goal) = (item.id, (item.x as i32, item.z as i32));
    for cell in approach(s, goal) {
        s.keys[0] = true;
        for _ in 0..hz * 2 {
            if face(s, cell) < 0.05 {
                break;
            }
            s.tick(dt);
        }
        s.keys[0] = false;
        assert_eq!(position(s), cell, "blocked on the way to {kind} at {hz} Hz");
    }
    face(s, goal);
    s.tick(dt);
    assert_eq!(game(s).target().map(|t| t.0), Some(id), "{kind} at {hz} Hz");
    s.action(Action::Use);
    s.tick(dt);
}

#[test]
fn walk_ring_transform_and_unlock_across_restarts_at_all_frame_rates() {
    let seed = 42;
    for hz in [30, 45, 60] {
        let dir = std::env::temp_dir().join(format!("garten-replay-{}-{hz}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let fresh = || {
            Session::new(
                Layout::parse(include_bytes!("../../assets/ui/layout.json")).unwrap(),
                Config::parse(include_bytes!("../../assets/world.json")).unwrap(),
                Store::new(dir.clone()),
            )
        };
        let mut s = fresh();
        s.store
            .save(&Game::new(&s.config, 0, seed).unwrap())
            .unwrap();
        s.action(Action::Load(seed));
        assert_eq!(s.page, Page::Play, "{}", s.message);

        let start = position(&s);
        let wall = neighbours(start)
            .into_iter()
            .find(|&(x, z)| game(&s).tile(x, z) == Tile::Wall)
            .unwrap();
        face(&mut s, wall);
        s.keys[0] = true;
        for _ in 0..hz {
            s.tick(1. / f64::from(hz));
        }
        s.keys[0] = false;
        assert_eq!(position(&s), start, "walked through a hedge at {hz} Hz");
        use_item(&mut s, hz, "bell");
        assert!(game(&s).hint().is_some());
        use_item(&mut s, hz, "mushroom");
        assert_eq!(s.cue, Cue::Magic);
        use_item(&mut s, hz, "key");
        assert!(game(&s).key);

        s = fresh();
        s.action(Action::Load(seed));
        assert_eq!(s.page, Page::Play, "{}", s.message);
        assert!(game(&s).key && game(&s).changes > 0);
        use_item(&mut s, hz, "gate");
        assert_eq!(s.page, Page::Win);
        assert_eq!(s.cue, Cue::Unlock);
        s = fresh();
        s.action(Action::Load(seed));
        assert_eq!(s.page, Page::Win, "{}", s.message);
        assert!(s.game.unwrap().won);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
