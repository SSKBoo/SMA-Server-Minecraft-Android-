//! Optimizaciones Estudio Globo: SpatialHashGrid O(1) (16x16), scratch arena por tick y cola acotada red -> tick.

use std::collections::{HashMap, VecDeque};

pub const SPATIAL_CELL_SIZE: f32 = 16.0;

#[inline]
fn cell_coord(v: f32) -> i32 {
    (v / SPATIAL_CELL_SIZE).floor() as i32
}

type SpatialBucket = Vec<(u64, f32, f32)>;

/// Rejilla espacial hash O(1) con celdas de 16x16 bloques para entidades, proyectiles, jefes y sculk.
#[derive(Debug, Default)]
pub struct SpatialHashGrid {
    cells: HashMap<(i32, i32), SpatialBucket>,
}

impl SpatialHashGrid {
    pub fn new() -> Self {
        Self {
            cells: HashMap::with_capacity(64),
        }
    }

    pub fn clear(&mut self) {
        for bucket in self.cells.values_mut() {
            bucket.clear();
        }
    }

    pub fn insert(&mut self, id: u64, x: f32, z: f32) {
        if !x.is_finite() || !z.is_finite() {
            return;
        }
        let key = (cell_coord(x), cell_coord(z));
        self.cells.entry(key).or_default().push((id, x, z));
    }

    /// Consulta O(1) amortizada de entidades dentro de `radius` usando un scratch `Vec<u64>`.
    pub fn query_radius(&self, x: f32, z: f32, radius: f32, out: &mut Vec<u64>) {
        out.clear();
        if !x.is_finite() || !z.is_finite() || radius < 0.0 {
            return;
        }
        let r2 = radius * radius;
        let min_cx = cell_coord(x - radius);
        let max_cx = cell_coord(x + radius);
        let min_cz = cell_coord(z - radius);
        let max_cz = cell_coord(z + radius);
        for cx in min_cx..=max_cx {
            for cz in min_cz..=max_cz {
                if let Some(bucket) = self.cells.get(&(cx, cz)) {
                    for &(id, ex, ez) in bucket {
                        let dx = ex - x;
                        let dz = ez - z;
                        if dx * dx + dz * dz <= r2 {
                            out.push(id);
                        }
                    }
                }
            }
        }
    }
}

/// Arena/scratch buffers preasignados reutilizados en el hot-loop de cada tick.
#[derive(Debug)]
pub struct TickScratchArena {
    pub nearby_ids: Vec<u64>,
    pub block_deltas: Vec<(i32, i32, i32, u32)>,
    pub packet_buf: Vec<u8>,
}

impl Default for TickScratchArena {
    fn default() -> Self {
        Self::new()
    }
}

impl TickScratchArena {
    pub fn new() -> Self {
        Self {
            nearby_ids: Vec::with_capacity(128),
            block_deltas: Vec::with_capacity(256),
            packet_buf: Vec::with_capacity(4096),
        }
    }

    pub fn reset(&mut self) {
        self.nearby_ids.clear();
        self.block_deltas.clear();
        self.packet_buf.clear();
    }
}

/// Cola acotada red -> tick para desacoplar recepción UDP/TCP de locks del mundo.
#[derive(Debug)]
pub struct BoundedNetEventQueue<T> {
    cap: usize,
    queue: VecDeque<T>,
}

impl<T> BoundedNetEventQueue<T> {
    pub fn with_capacity(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            cap,
            queue: VecDeque::with_capacity(cap.min(4096)),
        }
    }

    pub fn push_bounded(&mut self, item: T) -> bool {
        if self.queue.len() >= self.cap {
            return false;
        }
        self.queue.push_back(item);
        true
    }

    pub fn drain_into(&mut self, dst: &mut Vec<T>, max_items: usize) {
        let n = max_items.min(self.queue.len());
        dst.reserve(n);
        for _ in 0..n {
            if let Some(v) = self.queue.pop_front() {
                dst.push(v);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spatial_hash_grid_scratch_arena_and_bounded_queue_work() {
        let mut grid = SpatialHashGrid::new();
        grid.insert(1, 2.0, 2.0);
        grid.insert(2, 10.0, 10.0);
        grid.insert(3, 50.0, 50.0);

        let mut arena = TickScratchArena::new();
        grid.query_radius(0.0, 0.0, 16.0, &mut arena.nearby_ids);
        assert!(arena.nearby_ids.contains(&1));
        assert!(arena.nearby_ids.contains(&2));
        assert!(!arena.nearby_ids.contains(&3));

        arena.reset();
        assert!(arena.nearby_ids.is_empty());
        assert!(arena.nearby_ids.capacity() >= 128);

        let mut q = BoundedNetEventQueue::with_capacity(2);
        assert!(q.push_bounded(10u32));
        assert!(q.push_bounded(20u32));
        assert!(!q.push_bounded(30u32));
        let mut drained = Vec::new();
        q.drain_into(&mut drained, 8);
        assert_eq!(drained, vec![10, 20]);
    }
}
