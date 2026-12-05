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

pub struct FluidEngine {
    pub table: FluidTable,
    current_tick: u64,
    water_queue: VecDeque<(i32, i32, i32)>,
    water_queued: HashSet<(i32, i32, i32)>,
    lava_queue: VecDeque<(i32, i32, i32)>,
    lava_queued: HashSet<(i32, i32, i32)>,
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
            water_queue: VecDeque::new(),
            water_queued: HashSet::new(),
            lava_queue: VecDeque::new(),
            lava_queued: HashSet::new(),
        }
    }

    fn enqueue(&mut self, kind: FluidKind, pos: (i32, i32, i32)) {
        match kind {
            FluidKind::Water => {
                if self.water_queue.len() < MAX_FLUID_QUEUE && self.water_queued.insert(pos) {
                    self.water_queue.push_back(pos);
                }
            }
            FluidKind::Lava => {
                if self.lava_queue.len() < MAX_FLUID_QUEUE && self.lava_queued.insert(pos) {
                    self.lava_queue.push_back(pos);
                }
            }
        }
    }

    /// Notifica un cambio en `pos` (colocación de agua/lava o rotura adyacente) para agendar flujo.
    pub fn on_block_changed(&mut self, store: &ChunkStore, pos: (i32, i32, i32)) {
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
                self.enqueue(kind, c);
            }
        }
    }

    /// Avanza 1 tick (20 TPS) procesando agua cada 5 ticks y lava cada 30 ticks (tope 64 cambios/tick).
    pub fn drain_tick(&mut self, store: &mut ChunkStore) -> Vec<FluidUpdate> {
        self.current_tick = self.current_tick.saturating_add(1);
        let mut updates = Vec::new();

        if self.current_tick.is_multiple_of(WATER_TICK_DELAY) {
            self.step_kind(store, FluidKind::Water, &mut updates);
        }
        if self.current_tick.is_multiple_of(LAVA_TICK_DELAY)
            && updates.len() < MAX_FLUID_UPDATES_PER_TICK
        {
            self.step_kind(store, FluidKind::Lava, &mut updates);
        }

        updates
    }

    fn step_kind(
        &mut self,
        store: &mut ChunkStore,
        kind: FluidKind,
        updates: &mut Vec<FluidUpdate>,
    ) {
        let max_depth = match kind {
            FluidKind::Water => WATER_MAX_DEPTH,
            FluidKind::Lava => LAVA_MAX_DEPTH,
        };
        let batch_len = match kind {
            FluidKind::Water => self.water_queue.len(),
            FluidKind::Lava => self.lava_queue.len(),
        };

        for _ in 0..batch_len {
            if updates.len() >= MAX_FLUID_UPDATES_PER_TICK {
                break;
            }
            let pos = match kind {
                FluidKind::Water => {
                    let Some(p) = self.water_queue.pop_front() else {
                        break;
                    };
                    self.water_queued.remove(&p);
                    p
                }
                FluidKind::Lava => {
                    let Some(p) = self.lava_queue.pop_front() else {
                        break;
                    };
                    self.lava_queued.remove(&p);
                    p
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
                            self.enqueue(kind, nb);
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
                    self.enqueue(kind, below);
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
                        self.enqueue(kind, nb);
                    }
                } else if self.table.is_air(nb_id) {
                    store.set_block(nb.0, nb.1, nb.2, next_id);
                    updates.push(FluidUpdate {
                        pos: nb,
                        runtime_id: next_id,
                    });
                    self.enqueue(kind, nb);
                }
            }
        }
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
    fn bubble_columns_and_conduit_frame_detect_correctly() {
        let fe = FluidEngine::new();
        let mut store = ChunkStore::flat_for_test(fe.table.air_id, 1, 2);
        let water_src = fe.table.state_id(FluidKind::Water, 0);
        let soul_sand = block_state_hash_nbtx_props("minecraft:soul_sand", &[]);
        let magma = block_state_hash_nbtx_props("minecraft:magma", &[]);

        store.set_block(0, 50, 0, soul_sand);
        store.set_block(2, 50, 0, magma);
        for y in 51..=60 {
            store.set_block(0, y, 0, water_src);
            store.set_block(2, y, 0, water_src);
        }
        assert_eq!(
            detect_bubble_column(&store, &fe.table, 0, 58, 0),
            Some(BubbleColumnKind::Upward)
        );
        assert_eq!(
            detect_bubble_column(&store, &fe.table, 2, 58, 0),
            Some(BubbleColumnKind::Downward)
        );

        let conduit = block_state_hash_nbtx_props("minecraft:conduit", &[]);
        let prismarine = block_state_hash_nbtx_props("minecraft:prismarine", &[]);
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    store.set_block(20 + dx, 55 + dy, 20 + dz, water_src);
                }
            }
        }
        store.set_block(20, 55, 20, conduit);
        assert_eq!(check_conduit_frame(&store, &fe.table, 20, 55, 20), 0);
        for d in -2..=2 {
            store.set_block(20 + d, 53, 20, prismarine);
            store.set_block(20 + d, 57, 20, prismarine);
            store.set_block(22, 55 + d, 20, prismarine);
            store.set_block(18, 55 + d, 20, prismarine);
        }
        let tier = check_conduit_frame(&store, &fe.table, 20, 55, 20);
        assert!(tier >= 1, "se esperaba conduit activo (tier={})", tier);
        assert!(conduit_effect_radius(tier) >= 32.0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BubbleColumnKind {
    Upward,
    Downward,
}

fn is_water_or_waterlogged(store: &ChunkStore, table: &FluidTable, x: i32, y: i32, z: i32) -> bool {
    if matches!(
        table.classify(store.get_block(x, y, z)),
        Some((FluidKind::Water, _))
    ) {
        return true;
    }
    store
        .get_liquid_layer1(x, y, z)
        .is_some_and(|l| matches!(table.classify(l), Some((FluidKind::Water, _))))
}

/// Detecta columna de burbujas (Soul Sand ascendente / Magma descendente) bajo agua en `(x, y, z)`.
pub fn detect_bubble_column(
    store: &ChunkStore,
    table: &FluidTable,
    x: i32,
    y: i32,
    z: i32,
) -> Option<BubbleColumnKind> {
    if !is_water_or_waterlogged(store, table, x, y, z) {
        return None;
    }
    let soul_sand = block_state_hash_nbtx_props("minecraft:soul_sand", &[]);
    let magma = block_state_hash_nbtx_props("minecraft:magma", &[]);
    let mut cy = y - 1;
    while cy >= -64 && cy >= y - 64 {
        if is_water_or_waterlogged(store, table, x, cy, z) {
            cy -= 1;
            continue;
        }
        let base = store.get_block(x, cy, z);
        if base == soul_sand {
            return Some(BubbleColumnKind::Upward);
        }
        if base == magma {
            return Some(BubbleColumnKind::Downward);
        }
        return None;
    }
    None
}

/// Valida si `(x, y, z)` contiene un Conduit sumergido rodeado por >= 16 bloques de prismarina (tier 1..=6).
pub fn check_conduit_frame(store: &ChunkStore, table: &FluidTable, x: i32, y: i32, z: i32) -> u8 {
    let conduit = block_state_hash_nbtx_props("minecraft:conduit", &[]);
    if store.get_block(x, y, z) != conduit {
        return 0;
    }
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                if !is_water_or_waterlogged(store, table, x + dx, y + dy, z + dz) {
                    return 0;
                }
            }
        }
    }
    let prismarine = block_state_hash_nbtx_props("minecraft:prismarine", &[]);
    let p_bricks = block_state_hash_nbtx_props("minecraft:prismarine_bricks", &[]);
    let dark_p = block_state_hash_nbtx_props("minecraft:dark_prismarine", &[]);
    let lantern = block_state_hash_nbtx_props("minecraft:sea_lantern", &[]);
    let mut count = 0u32;
    for dx in -2..=2i32 {
        for dy in -2..=2i32 {
            for dz in -2..=2i32 {
                let on_ring = (dx == 0 && (dy.abs() == 2 || dz.abs() == 2))
                    || (dy == 0 && (dx.abs() == 2 || dz.abs() == 2))
                    || (dz == 0 && (dx.abs() == 2 || dy.abs() == 2));
                if !on_ring {
                    continue;
                }
                let blk = store.get_block(x + dx, y + dy, z + dz);
                if blk == prismarine || blk == p_bricks || blk == dark_p || blk == lantern {
                    count += 1;
                }
            }
        }
    }
    if count < 16 {
        0
    } else {
        (count / 7).clamp(1, 6) as u8
    }
}

pub fn conduit_effect_radius(tier: u8) -> f32 {
    if tier == 0 {
        0.0
    } else {
        (f32::from(tier) * 16.0).clamp(32.0, 96.0)
    }
}
