//! Macro-grid pathfinding for bots.
//!
//! The arena is 26x26 tiles; tanks are 2x2. Bots plan on 13x13 macro cells.
//! Steel, water, base, and arena bounds block a macro cell. Brick is passable
//! at an extra cost because bots can shoot it open.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use bevy::math::IVec2;

use crate::arena::{ArenaGrid, GRID_H, GRID_W, Tile};

pub const MACRO_W: i32 = (GRID_W / 2) as i32;
pub const MACRO_H: i32 = (GRID_H / 2) as i32;
const BRICK_COST: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Node {
    cell: IVec2,
    cost: u32,
    estimate: u32,
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .estimate
            .cmp(&self.estimate)
            .then_with(|| other.cost.cmp(&self.cost))
            .then_with(|| other.cell.x.cmp(&self.cell.x))
            .then_with(|| other.cell.y.cmp(&self.cell.y))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub fn macro_cell_of(center: bevy::math::Vec2) -> IVec2 {
    IVec2::new(
        (center.x / 32.0).floor() as i32,
        (center.y / 32.0).floor() as i32,
    )
}

pub fn macro_center(cell: IVec2) -> bevy::math::Vec2 {
    bevy::math::Vec2::new(cell.x as f32 * 32.0 + 16.0, cell.y as f32 * 32.0 + 16.0)
}

pub fn macro_cell_cost(grid: &ArenaGrid, cell: IVec2) -> Option<u32> {
    if cell.x < 0 || cell.y < 0 || cell.x >= MACRO_W || cell.y >= MACRO_H {
        return None;
    }
    let mut cost = 1;
    for dy in 0..2 {
        for dx in 0..2 {
            let x = cell.x * 2 + dx;
            let y = cell.y * 2 + dy;
            match grid.tile(x, y)? {
                Tile::Steel | Tile::Water | Tile::Base => return None,
                Tile::Brick => cost += BRICK_COST,
                _ => {}
            }
        }
    }
    Some(cost)
}

pub fn walkable_macro(grid: &ArenaGrid, cell: IVec2) -> bool {
    macro_cell_cost(grid, cell).is_some()
}

/// Returns a path including the start and goal cells.
pub fn find_path(grid: &ArenaGrid, start: IVec2, goal: IVec2) -> Option<Vec<IVec2>> {
    if start == goal {
        return walkable_macro(grid, start).then_some(vec![start]);
    }
    if !walkable_macro(grid, start) || !walkable_macro(grid, goal) {
        return None;
    }
    let mut open = BinaryHeap::new();
    let mut costs: HashMap<IVec2, u32> = HashMap::new();
    let mut parents: HashMap<IVec2, IVec2> = HashMap::new();
    costs.insert(start, 1);
    open.push(Node {
        cell: start,
        cost: 1,
        estimate: heuristic(start, goal),
    });
    while let Some(Node { cell, cost, .. }) = open.pop() {
        if cell == goal {
            let mut path = vec![goal];
            let mut current = goal;
            while let Some(parent) = parents.get(&current) {
                path.push(*parent);
                current = *parent;
            }
            path.reverse();
            return Some(path);
        }
        if cost > *costs.get(&cell).unwrap_or(&u32::MAX) {
            continue;
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let next = cell + IVec2::new(dx, dy);
            let Some(step_cost) = macro_cell_cost(grid, next) else {
                continue;
            };
            let next_cost = cost + step_cost;
            if next_cost < *costs.get(&next).unwrap_or(&u32::MAX) {
                costs.insert(next, next_cost);
                parents.insert(next, cell);
                open.push(Node {
                    cell: next,
                    cost: next_cost,
                    estimate: next_cost + heuristic(next, goal),
                });
            }
        }
    }
    None
}

fn heuristic(a: IVec2, b: IVec2) -> u32 {
    (a.x - b.x).unsigned_abs() + (a.y - b.y).unsigned_abs()
}

pub fn adjacent_walkable(grid: &ArenaGrid, center: IVec2) -> Vec<IVec2> {
    [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .map(|(dx, dy)| center + IVec2::new(dx, dy))
        .filter(|cell| walkable_macro(grid, *cell))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::{ArenaDef, CONTENT_VERSION, GridPos, load_arena};

    fn arena(rows: Vec<String>) -> ArenaGrid {
        let def = ArenaDef {
            version: CONTENT_VERSION,
            id: "test".into(),
            name: "Test".into(),
            tiles: open_rows(),
            spawns: vec![
                GridPos::new(8, 0),
                GridPos::new(16, 0),
                GridPos::new(8, 24),
                GridPos::new(16, 24),
            ],
            theme: "test".into(),
        };
        let mut grid = load_arena(ron::ser::to_string(&def).unwrap().as_bytes())
            .unwrap()
            .grid;
        for (y, row) in rows.iter().enumerate() {
            for (x, symbol) in row.chars().enumerate() {
                grid.set_tile(
                    x as i32,
                    GRID_H as i32 - 1 - y as i32,
                    Tile::from_char(symbol).unwrap(),
                );
            }
        }
        grid
    }

    fn open_rows() -> Vec<String> {
        vec![".".repeat(GRID_W); GRID_H]
    }

    #[test]
    fn finds_a_direct_path() {
        let grid = arena(open_rows());
        let path = find_path(&grid, IVec2::new(1, 1), IVec2::new(10, 10)).unwrap();
        assert_eq!(path.first(), Some(&IVec2::new(1, 1)));
        assert_eq!(path.last(), Some(&IVec2::new(10, 10)));
    }

    #[test]
    fn routes_around_water_and_steel() {
        let mut rows = open_rows();
        for row in rows.iter_mut().take(11).skip(2) {
            row.replace_range(6..8, "WW");
        }
        let grid = arena(rows);
        let path = find_path(&grid, IVec2::new(4, 6), IVec2::new(9, 6)).unwrap();
        assert!(!path.is_empty());
        assert!(path.iter().all(|cell| walkable_macro(&grid, *cell)));
    }

    #[test]
    fn returns_none_for_blocked_goal() {
        let mut rows = open_rows();
        for row in rows.iter_mut().take(26) {
            row.replace_range(12..14, "SS");
        }
        let grid = arena(rows);
        assert!(find_path(&grid, IVec2::new(1, 1), IVec2::new(10, 10)).is_none());
    }

    #[test]
    fn brick_is_traversable_with_extra_cost() {
        let mut rows = open_rows();
        rows[8].replace_range(6..8, "BB");
        let grid = arena(rows);
        let cell = IVec2::new(3, 8);
        assert_eq!(macro_cell_cost(&grid, cell), Some(11));
        assert!(find_path(&grid, IVec2::new(1, 1), IVec2::new(10, 10)).is_some());
    }
}
