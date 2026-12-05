use crate::world::ChunkStore;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

pub const MAX_OPEN_NODES: usize = 128;
pub const MAX_PATH_RADIUS: i32 = 16;
pub const PATH_CACHE_TICKS: u64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Node {
    f: i32,
    g: i32,
    pos: (i32, i32, i32),
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.cmp(&self.f).then_with(|| other.g.cmp(&self.g))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn heuristic(a: (i32, i32, i32), b: (i32, i32, i32)) -> i32 {
    (a.0 - b.0).abs() + (a.1 - b.1).abs() + (a.2 - b.2).abs()
}

pub fn is_walkable_at(store: &ChunkStore, x: i32, y: i32, z: i32, lava_id: u32) -> bool {
    let below = store.get_block(x, y - 1, z);
    if !store.is_solid(x, y - 1, z) || (lava_id != 0 && below == lava_id) {
        return false;
    }
    let body = store.get_block(x, y, z);
    let head = store.get_block(x, y + 1, z);
    !store.is_solid(x, y, z)
        && !store.is_solid(x, y + 1, z)
        && (lava_id == 0 || (body != lava_id && head != lava_id))
}

pub type PathGridPos = (i32, i32, i32);

/// A* 3D acotado (`MAX_OPEN_NODES = 128`, radio `<= 16`), con escalón `+1` / bajada `-1` evitando lava y muros.
pub fn find_path_3d(
    store: &ChunkStore,
    start: PathGridPos,
    goal: PathGridPos,
    lava_id: u32,
) -> Option<(Vec<PathGridPos>, usize)> {
    if (start.0 - goal.0).abs() > MAX_PATH_RADIUS
        || (start.2 - goal.2).abs() > MAX_PATH_RADIUS
        || (start.1 - goal.1).abs() > MAX_PATH_RADIUS
    {
        return None;
    }
    if start == goal {
        return Some((vec![start], 1));
    }

    let mut open = BinaryHeap::new();
    let mut g_score: HashMap<(i32, i32, i32), i32> = HashMap::new();
    let mut came_from: HashMap<(i32, i32, i32), (i32, i32, i32)> = HashMap::new();
    let mut opened_nodes = 1usize;

    g_score.insert(start, 0);
    open.push(Node {
        f: heuristic(start, goal),
        g: 0,
        pos: start,
    });

    while let Some(curr) = open.pop() {
        if curr.pos == goal {
            let mut path = vec![goal];
            let mut p = goal;
            while let Some(&prev) = came_from.get(&p) {
                path.push(prev);
                p = prev;
                if p == start {
                    break;
                }
            }
            path.reverse();
            return Some((path, opened_nodes));
        }

        let curr_g = g_score.get(&curr.pos).copied().unwrap_or(i32::MAX);
        if curr.g > curr_g {
            continue;
        }

        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            for dy in [0, 1, -1] {
                let nx = curr.pos.0 + dx;
                let ny = curr.pos.1 + dy;
                let nz = curr.pos.2 + dz;
                if (nx - start.0).abs() > MAX_PATH_RADIUS || (nz - start.2).abs() > MAX_PATH_RADIUS
                {
                    continue;
                }
                if dy == 1 && store.is_solid(curr.pos.0, curr.pos.1 + 2, curr.pos.2) {
                    continue;
                }
                if !is_walkable_at(store, nx, ny, nz, lava_id) {
                    continue;
                }
                let next_pos = (nx, ny, nz);
                let tentative_g = curr_g + 1;
                if tentative_g < g_score.get(&next_pos).copied().unwrap_or(i32::MAX) {
                    if !g_score.contains_key(&next_pos) {
                        if opened_nodes >= MAX_OPEN_NODES {
                            return None;
                        }
                        opened_nodes += 1;
                    }
                    came_from.insert(next_pos, curr.pos);
                    g_score.insert(next_pos, tentative_g);
                    open.push(Node {
                        f: tentative_g + heuristic(next_pos, goal),
                        g: tentative_g,
                        pos: next_pos,
                    });
                }
            }
        }
    }

    None
}

#[derive(Debug, Clone)]
struct CachedPath {
    tick: u64,
    goal: (i32, i32, i32),
    waypoints: Vec<(i32, i32, i32)>,
}

/// Caché de ruta de 10 ticks por mob para mantener baja la CPU en Android.
#[derive(Debug, Default)]
pub struct PathCache {
    entries: HashMap<u64, CachedPath>,
}

impl PathCache {
    pub fn remove_mob(&mut self, mob_id: u64) {
        self.entries.remove(&mob_id);
    }

    pub fn next_waypoint(
        &mut self,
        mob_id: u64,
        tick: u64,
        store: &ChunkStore,
        start: (i32, i32, i32),
        goal: (i32, i32, i32),
        lava_id: u32,
    ) -> Option<(i32, i32, i32)> {
        let needs_recompute = match self.entries.get(&mob_id) {
            Some(c) => {
                tick.saturating_sub(c.tick) >= PATH_CACHE_TICKS
                    || heuristic(c.goal, goal) > 2
                    || c.waypoints.is_empty()
            }
            None => true,
        };
        if needs_recompute {
            if let Some((path, _)) = find_path_3d(store, start, goal, lava_id) {
                self.entries.insert(
                    mob_id,
                    CachedPath {
                        tick,
                        goal,
                        waypoints: path,
                    },
                );
            } else {
                self.entries.remove(&mob_id);
                return None;
            }
        }
        let entry = self.entries.get_mut(&mob_id)?;
        while entry.waypoints.first().copied() == Some(start) {
            entry.waypoints.remove(0);
        }
        entry.waypoints.first().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn astar_navigates_around_wall_within_128_nodes() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2); // sólido en y <= 63
                                                            // Muro sólido de z = -2..=2 en x = 2, más bloque de lava en (1, 63, 3)
        for z in -2..=2 {
            store.set_block(2, 64, z, 1);
            store.set_block(2, 65, z, 1);
        }
        const LAVA: u32 = 11;
        store.set_block(1, 63, 3, LAVA);

        let (path, opened) =
            find_path_3d(&store, (0, 64, 0), (4, 64, 0), LAVA).expect("debe encontrar ruta");
        assert!(opened <= MAX_OPEN_NODES);
        assert_eq!(path.first().copied(), Some((0, 64, 0)));
        assert_eq!(path.last().copied(), Some((4, 64, 0)));
        assert!(!path.contains(&(1, 64, 3)), "debe evitar la lava");
        for z in -2..=2 {
            assert!(!path.contains(&(2, 64, z)), "no debe atravesar el muro");
        }
    }
}
