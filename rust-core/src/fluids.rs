use crate::dimensions::DimensionId;
use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
use crate::world::ChunkStore;
use std::collections::{HashMap, HashSet, VecDeque};

pub const WATER_TICK_DELAY: u64 = 5;
pub const LAVA_TICK_DELAY: u64 = 30;
pub const WATER_MAX_DEPTH: u8 = 7;
pub const LAVA_MAX_DEPTH: u8 = 3;
pub const MAX_FLUID_UPDATES_PER_TICK: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluidKind {
    Water,
    Lava,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluidUpdate {
    pub pos: (i32, i32, i32),
    pub runtime_id: u32,
}

pub struct FluidTable {
    pub air_id: u32,
    pub cobblestone_id: u32,
    pub obsidian_id: u32,
    pub water_states: [u32; 8],
    pub lava_states: [u32; 8],
    by_id: HashMap<u32, (FluidKind, u8)>,
}

impl Default for FluidTable {
    fn default() -> Self {
        Self::new()
    }
}

impl FluidTable {
    pub fn new() -> Self {
        let air_id = block_state_hash_nbtx_props("minecraft:air", &[]);
        let cobblestone_id = block_state_hash_nbtx_props("minecraft:cobblestone", &[]);
        let obsidian_id = block_state_hash_nbtx_props("minecraft:obsidian", &[]);
        let mut water_states = [0u32; 8];
        let mut lava_states = [0u32; 8];
        let mut by_id = HashMap::with_capacity(16);

        for depth in 0..=7u8 {
            let wid = block_state_hash_nbtx_props(
                "minecraft:water",
                &[NbtProp::Int("liquid_depth", i32::from(depth))],
            );
            let lid = block_state_hash_nbtx_props(
                "minecraft:lava",
                &[NbtProp::Int("liquid_depth", i32::from(depth))],
            );
            water_states[depth as usize] = wid;
            lava_states[depth as usize] = lid;
            by_id.insert(wid, (FluidKind::Water, depth));
            by_id.insert(lid, (FluidKind::Lava, depth));
        }

        Self {
            air_id,
            cobblestone_id,
            obsidian_id,
            water_states,
            lava_states,
            by_id,
        }
    }

    pub fn classify(&self, runtime_id: u32) -> Option<(FluidKind, u8)> {
        self.by_id.get(&runtime_id).copied()
    }

    pub fn state_id(&self, kind: FluidKind, depth: u8) -> u32 {
        let d = (depth as usize).min(7);
        match kind {
            FluidKind::Water => self.water_states[d],
            FluidKind::Lava => self.lava_states[d],
        }
    }

    #[inline]
    pub fn is_air(&self, runtime_id: u32) -> bool {
        runtime_id == 0 || runtime_id == self.air_id
    }
}

pub const MAX_FLUID_QUEUE: usize = 4096;

#[derive(Default)]
struct DimFluidQueues {
    water_queue: VecDeque<(DimensionId, i32, i32, i32)>,
    water_queued: HashSet<(DimensionId, i32, i32, i32)>,
    lava_queue: VecDeque<(DimensionId, i32, i32, i32)>,
    lava_queued: HashSet<(DimensionId, i32, i32, i32)>,
}

pub struct FluidEngine {
    pub table: FluidTable,
    current_tick: u64,
    by_dim: HashMap<DimensionId, DimFluidQueues>,
}

impl Default for FluidEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl FluidEngine {
    pub fn new() -> Self {
        Self {
            table: FluidTable::new(),
            current_tick: 0,
            by_dim: HashMap::new(),
        }
    }

    fn enqueue(&mut self, dim: DimensionId, kind: FluidKind, pos: (i32, i32, i32)) {
        let q = self.by_dim.entry(dim).or_default();
        let key = (dim, pos.0, pos.1, pos.2);
        match kind {
            FluidKind::Water => {
                if q.water_queue.len() < MAX_FLUID_QUEUE && q.water_queued.insert(key) {
                    q.water_queue.push_back(key);
                }
            }
            FluidKind::Lava => {
                if q.lava_queue.len() < MAX_FLUID_QUEUE && q.lava_queued.insert(key) {
                    q.lava_queue.push_back(key);
                }
            }
        }
    }

    /// Notifica un cambio en `pos` en una dimensión específica para agendar flujo aislado por `DimensionId`.
    pub fn on_block_changed_in_dim(
        &mut self,
        dim: DimensionId,
        store: &ChunkStore,
        pos: (i32, i32, i32),
    ) {
        let (x, y, z) = pos;
        let candidates = [
            (x, y, z),
            (x, y + 1, z),
            (x, y - 1, z),
            (x + 1, y, z),
            (x - 1, y, z),
            (x, y, z + 1),
            (x, y, z - 1),
        ];
        for c in candidates {
            if let Some((kind, _)) = self.table.classify(store.get_block(c.0, c.1, c.2)) {
                self.enqueue(dim, kind, c);
            }
        }
    }

    /// Notifica un cambio en `pos` (Overworld por defecto) para agendar flujo.
    pub fn on_block_changed(&mut self, store: &ChunkStore, pos: (i32, i32, i32)) {
        self.on_block_changed_in_dim(DimensionId::Overworld, store, pos);
    }

    /// Avanza 1 tick (20 TPS) en una dimensión específica.
    pub fn drain_tick_in_dim(
        &mut self,
        dim: DimensionId,
        store: &mut ChunkStore,
    ) -> Vec<FluidUpdate> {
        self.drain_tick_in_dim_with_intervals(dim, store, WATER_TICK_DELAY, LAVA_TICK_DELAY)
    }

    /// Avanza 1 tick con intervalos configurables (usado por `HardwareTier` Eco/Standard/Full).
    pub fn drain_tick_in_dim_with_intervals(
        &mut self,
        dim: DimensionId,
        store: &mut ChunkStore,
        water_delay: u64,
        lava_delay: u64,
    ) -> Vec<FluidUpdate> {
        if dim == DimensionId::Overworld {
            self.current_tick = self.current_tick.saturating_add(1);
        }
        let tick = self.current_tick.max(1);
        let mut updates = Vec::new();
        let w_delay = water_delay.max(1);
        let l_delay = lava_delay.max(1);

        if tick.is_multiple_of(w_delay) {
            self.step_kind(dim, store, FluidKind::Water, &mut updates);
        }
        if tick.is_multiple_of(l_delay) && updates.len() < MAX_FLUID_UPDATES_PER_TICK {
            self.step_kind(dim, store, FluidKind::Lava, &mut updates);
        }

        updates
    }

    /// Avanza 1 tick (20 TPS) procesando agua cada 5 ticks y lava cada 30 ticks (tope 64 cambios/tick).
    pub fn drain_tick(&mut self, store: &mut ChunkStore) -> Vec<FluidUpdate> {
        self.drain_tick_in_dim(DimensionId::Overworld, store)
    }

    fn step_kind(
        &mut self,
        dim: DimensionId,
        store: &mut ChunkStore,
        kind: FluidKind,
        updates: &mut Vec<FluidUpdate>,
    ) {
        let max_depth = match kind {
            FluidKind::Water => WATER_MAX_DEPTH,
            FluidKind::Lava => LAVA_MAX_DEPTH,
        };
        let batch_len = self
            .by_dim
            .get(&dim)
            .map(|q| match kind {
                FluidKind::Water => q.water_queue.len(),
                FluidKind::Lava => q.lava_queue.len(),
            })
            .unwrap_or(0);

        for _ in 0..batch_len {
            if updates.len() >= MAX_FLUID_UPDATES_PER_TICK {
                break;
            }
            let pos = {
                let Some(q) = self.by_dim.get_mut(&dim) else {
                    break;
                };
                match kind {
                    FluidKind::Water => {
                        let Some(k) = q.water_queue.pop_front() else {
                            break;
                        };
                        q.water_queued.remove(&k);
                        (k.1, k.2, k.3)
                    }
                    FluidKind::Lava => {
                        let Some(k) = q.lava_queue.pop_front() else {
                            break;
                        };
                        q.lava_queued.remove(&k);
                        (k.1, k.2, k.3)
                    }
                }
            };

            let cur_id = store.get_block(pos.0, pos.1, pos.2);
            let Some((cur_kind, depth)) = self.table.classify(cur_id) else {
                continue;
            };
            if cur_kind != kind {
                continue;
            }

            // 0. Si depth > 0, verificar soporte desde arriba o vecinos con menor profundidad; si perdió soporte, drenar a air.
            if depth > 0 {
                let above_has_same = pos.1 < 319
                    && self
                        .table
                        .classify(store.get_block(pos.0, pos.1 + 1, pos.2))
                        .is_some_and(|(k, _)| k == kind);
                let expected_depth = if above_has_same {
                    Some(1u8)
                } else {
                    let mut min_nb: Option<u8> = None;
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        if let Some((k, d)) =
                            self.table
                                .classify(store.get_block(pos.0 + dx, pos.1, pos.2 + dz))
                        {
                            if k == kind && d < max_depth {
                                min_nb = Some(min_nb.map_or(d, |m| m.min(d)));
                            }
                        }
                    }
                    min_nb.map(|d| d + 1)
                };
                if expected_depth.is_none_or(|exp| exp > depth) {
                    store.set_block(pos.0, pos.1, pos.2, self.table.air_id);
                    updates.push(FluidUpdate {
                        pos,
                        runtime_id: self.table.air_id,
                    });
                    for nb in [
                        (pos.0 + 1, pos.1, pos.2),
                        (pos.0 - 1, pos.1, pos.2),
                        (pos.0, pos.1, pos.2 + 1),
                        (pos.0, pos.1, pos.2 - 1),
                        (pos.0, pos.1 - 1, pos.2),
                    ] {
                        if self
                            .table
                            .classify(store.get_block(nb.0, nb.1, nb.2))
                            .is_some_and(|(k, _)| k == kind)
                        {
                            self.enqueue(dim, kind, nb);
                        }
                    }
                    continue;
                }
            }

            // 1. Priorizar caída vertical (y - 1).
            if pos.1 > -63 {
                let below = (pos.0, pos.1 - 1, pos.2);
                let below_id = store.get_block(below.0, below.1, below.2);
                if let Some((other_kind, other_depth)) = self.table.classify(below_id) {
                    if other_kind != kind {
                        let hardened = if kind == FluidKind::Water && other_depth == 0 {
                            self.table.obsidian_id
                        } else {
                            self.table.cobblestone_id
                        };
                        store.set_block(below.0, below.1, below.2, hardened);
                        updates.push(FluidUpdate {
                            pos: below,
                            runtime_id: hardened,
                        });
                        continue;
                    }
                    // Si ya hay fluido igual abajo, no expandir horizontalmente desde este bloque en caída libre.
                    continue;
                } else if self.table.is_air(below_id) {
                    let fall_id = self.table.state_id(kind, 1);
                    store.set_block(below.0, below.1, below.2, fall_id);
                    updates.push(FluidUpdate {
                        pos: below,
                        runtime_id: fall_id,
                    });
                    self.enqueue(dim, kind, below);
                    continue;
                }
            }

            // 2. Expansión horizontal en los 4 ejes si depth < max_depth.
            if depth >= max_depth {
                continue;
            }
            let next_depth = depth + 1;
            let next_id = self.table.state_id(kind, next_depth);
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if updates.len() >= MAX_FLUID_UPDATES_PER_TICK {
                    break;
                }
                let nb = (pos.0 + dx, pos.1, pos.2 + dz);
                let nb_id = store.get_block(nb.0, nb.1, nb.2);
                if let Some((other_kind, other_depth)) = self.table.classify(nb_id) {
                    if other_kind != kind {
                        let hardened = if kind == FluidKind::Water && other_depth == 0 {
                            self.table.obsidian_id
                        } else {
                            self.table.cobblestone_id
                        };
                        store.set_block(nb.0, nb.1, nb.2, hardened);
                        updates.push(FluidUpdate {
                            pos: nb,
                            runtime_id: hardened,
                        });
                    } else if other_depth > next_depth {
                        store.set_block(nb.0, nb.1, nb.2, next_id);
                        updates.push(FluidUpdate {
                            pos: nb,
                            runtime_id: next_id,
                        });
                        self.enqueue(dim, kind, nb);
                    }
                } else if self.table.is_air(nb_id) {
                    store.set_block(nb.0, nb.1, nb.2, next_id);
                    updates.push(FluidUpdate {
                        pos: nb,
                        runtime_id: next_id,
                    });
                    self.enqueue(dim, kind, nb);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BubbleColumnKind {
    Upward,
    Whirlpool,
}

/// Clasifica si `(x, y, z)` pertenece a una columna de burbujas sobre `soul_sand` o `magma`.
pub fn classify_bubble_column(
    store: &ChunkStore,
    pos: (i32, i32, i32),
    water_id: u32,
    soul_sand_id: u32,
    magma_id: u32,
) -> Option<BubbleColumnKind> {
    let at_pos_water = store.get_block(pos.0, pos.1, pos.2) == water_id
        || store.get_liquid_layer1(pos.0, pos.1, pos.2) == Some(water_id);
    if !at_pos_water {
        return None;
    }
    let mut y = pos.1 - 1;
    while y >= -64 {
        let b = store.get_block(pos.0, y, pos.2);
        if b == soul_sand_id && soul_sand_id != 0 {
            return Some(BubbleColumnKind::Upward);
        }
        if b == magma_id && magma_id != 0 {
            return Some(BubbleColumnKind::Whirlpool);
        }
        if b != water_id && store.get_liquid_layer1(pos.0, y, pos.2) != Some(water_id) {
            return None;
        }
        y -= 1;
    }
    None
}

/// Velocidad vertical inducida por la columna de burbujas (`+` sube, `-` hunde).
pub fn bubble_column_vertical_velocity(kind: BubbleColumnKind) -> f32 {
    match kind {
        BubbleColumnKind::Upward => 0.35,
        BubbleColumnKind::Whirlpool => -0.28,
    }
}

/// Verifica si un bloque es waterloggeable o al romperse restaura líquido de capa 1.
pub fn break_waterlogged_block(store: &mut ChunkStore, pos: (i32, i32, i32)) -> u32 {
    let restore_liquid = store.clear_waterlogged(pos.0, pos.1, pos.2);
    let next_id = restore_liquid.unwrap_or(store.air_id());
    store.set_block(pos.0, pos.1, pos.2, next_id);
    next_id
}

/// Evalúa el marco de prismarina/sea_lantern alrededor de un Conduit en `pos`.
/// Exige que la caja 3x3x3 inmediata esté sumergida en agua y devuelve la cantidad
/// de bloques válidos en los 3 anillos 5x5 (mínimo 16 para activar).
pub fn check_conduit_frame(
    store: &ChunkStore,
    pos: (i32, i32, i32),
    prismarine_ids: &[u32],
    water_id: u32,
) -> u8 {
    let is_submerged = |x: i32, y: i32, z: i32| -> bool {
        let b = store.get_block(x, y, z);
        b == water_id || store.get_liquid_layer1(x, y, z) == Some(water_id)
    };
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                if !is_submerged(pos.0 + dx, pos.1 + dy, pos.2 + dz) {
                    return 0;
                }
            }
        }
    }
    let mut count = 0u8;
    for dx in -2..=2i32 {
        for dy in -2..=2i32 {
            for dz in -2..=2i32 {
                let ax = dx.abs();
                let ay = dy.abs();
                let az = dz.abs();
                let on_ring = (ax == 0 && (ay == 2 || az == 2) && !(ay == 2 && az == 2))
                    || (ay == 0 && (ax == 2 || az == 2) && !(ax == 2 && az == 2))
                    || (az == 0 && (ax == 2 || ay == 2) && !(ax == 2 && ay == 2));
                if !on_ring {
                    continue;
                }
                let b = store.get_block(pos.0 + dx, pos.1 + dy, pos.2 + dz);
                if b != 0 && prismarine_ids.contains(&b) {
                    count = count.saturating_add(1);
                }
            }
        }
    }
    if count >= 16 {
        count
    } else {
        0
    }
}

/// Radio efectivo de Conduit Power según los bloques del marco (`0.0` si < 16).
pub fn conduit_effect_radius(frame_blocks: u8) -> f32 {
    if frame_blocks < 16 {
        0.0
    } else {
        ((f32::from(frame_blocks) / 7.0).floor() * 16.0).clamp(32.0, 96.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_flows_horizontally_up_to_depth_7() {
        let mut fe = FluidEngine::new();
        let mut store = ChunkStore::flat_for_test(fe.table.air_id, 1, 2);
        let src_id = fe.table.state_id(FluidKind::Water, 0);
        store.set_block(0, 64, 0, src_id);
        fe.on_block_changed(&store, (0, 64, 0));

        // 7 saltos * 5 ticks = 35 ticks (+ margen).
        for _ in 0..45 {
            let _ = fe.drain_tick(&mut store);
        }

        for d in 0..=7 {
            assert_eq!(
                store.get_block(d, 64, 0),
                fe.table.state_id(FluidKind::Water, d as u8),
                "esperaba profundidad {} en x={}",
                d,
                d
            );
        }
        // Más allá de 7 no debe expandirse.
        assert_eq!(store.get_block(8, 64, 0), fe.table.air_id);
    }

    #[test]
    fn water_falls_down_before_spreading_horizontally() {
        let mut fe = FluidEngine::new();
        let mut store = ChunkStore::flat_for_test(fe.table.air_id, 1, 2);
        let src_id = fe.table.state_id(FluidKind::Water, 0);
        store.set_block(0, 66, 0, src_id);
        fe.on_block_changed(&store, (0, 66, 0));

        for _ in 0..5 {
            let _ = fe.drain_tick(&mut store);
        }

        // Debe caer a (0, 65, 0) primero y no expandirse horizontalmente en y=66.
        assert_eq!(
            store.get_block(0, 65, 0),
            fe.table.state_id(FluidKind::Water, 1)
        );
        assert_eq!(store.get_block(1, 66, 0), fe.table.air_id);
    }

    #[test]
    fn water_and_lava_form_cobblestone_or_obsidian() {
        let mut fe = FluidEngine::new();
        let mut store = ChunkStore::flat_for_test(fe.table.air_id, 1, 2);
        let water_src = fe.table.state_id(FluidKind::Water, 0);
        let lava_src = fe.table.state_id(FluidKind::Lava, 0);
        let lava_flow = fe.table.state_id(FluidKind::Lava, 1);

        // Agua fluyendo hacia lava fuente -> obsidian.
        store.set_block(0, 64, 0, water_src);
        store.set_block(1, 64, 0, lava_src);
        // Agua fluyendo hacia lava en movimiento -> cobblestone.
        store.set_block(0, 64, 5, water_src);
        store.set_block(1, 64, 5, lava_flow);

        fe.on_block_changed(&store, (0, 64, 0));
        fe.on_block_changed(&store, (0, 64, 5));

        for _ in 0..5 {
            let _ = fe.drain_tick(&mut store);
        }

        assert_eq!(store.get_block(1, 64, 0), fe.table.obsidian_id);
        assert_eq!(store.get_block(1, 64, 5), fe.table.cobblestone_id);
    }

    #[test]
    fn water_drains_completely_when_source_is_removed() {
        let mut fe = FluidEngine::new();
        let mut store = ChunkStore::flat_for_test(fe.table.air_id, 1, 2);
        let src_id = fe.table.state_id(FluidKind::Water, 0);
        store.set_block(0, 64, 0, src_id);
        fe.on_block_changed(&store, (0, 64, 0));

        for _ in 0..45 {
            let _ = fe.drain_tick(&mut store);
        }
        assert!(fe.table.classify(store.get_block(3, 64, 0)).is_some());

        // Quitar la fuente y esperar drenaje progresivo hasta air.
        store.set_block(0, 64, 0, fe.table.air_id);
        fe.on_block_changed(&store, (0, 64, 0));
        for _ in 0..80 {
            let _ = fe.drain_tick(&mut store);
        }
        for d in 0..=7 {
            assert_eq!(
                store.get_block(d, 64, 0),
                fe.table.air_id,
                "esperaba air tras drenar en x={}",
                d
            );
        }
    }

    #[test]
    fn bubble_columns_and_conduit_frame_mechanics_work() {
        let fe = FluidEngine::new();
        let water = fe.table.state_id(FluidKind::Water, 0);
        let mut store = ChunkStore::flat_for_test(fe.table.air_id, 1, 2);
        let soul_sand = 501;
        let magma = 502;
        store.set_block(0, 60, 0, soul_sand);
        store.set_block(0, 61, 0, water);
        store.set_block(0, 62, 0, water);
        assert_eq!(
            classify_bubble_column(&store, (0, 62, 0), water, soul_sand, magma),
            Some(BubbleColumnKind::Upward)
        );
        assert!(bubble_column_vertical_velocity(BubbleColumnKind::Upward) > 0.0);

        store.set_block(4, 60, 4, magma);
        store.set_block(4, 61, 4, water);
        assert_eq!(
            classify_bubble_column(&store, (4, 61, 4), water, soul_sand, magma),
            Some(BubbleColumnKind::Whirlpool)
        );
        assert!(bubble_column_vertical_velocity(BubbleColumnKind::Whirlpool) < 0.0);

        // Conduit en (20, 64, 20) rodeado de agua 3x3x3 y 16 prismarines en anillo 5x5
        let prismarine = 600;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    store.set_block(20 + dx, 64 + dy, 20 + dz, water);
                }
            }
        }
        store.set_block(20, 64, 20, 601); // conduit
        let mut placed = 0;
        for dx in -2..=2i32 {
            for dz in -2..=2i32 {
                if (dx.abs() == 2) ^ (dz.abs() == 2) {
                    store.set_block(20 + dx, 64, 20 + dz, prismarine);
                    placed += 1;
                }
            }
        }
        for dy in -2..=2i32 {
            if dy.abs() == 2 {
                for dx in -1..=1i32 {
                    store.set_block(20 + dx, 64 + dy, 20, prismarine);
                    placed += 1;
                }
            }
        }
        assert!(placed >= 16);
        let frame = check_conduit_frame(&store, (20, 64, 20), &[prismarine], water);
        assert!(frame >= 16);
        assert!(conduit_effect_radius(frame) >= 32.0);
    }
}
