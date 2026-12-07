use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
use crate::world::ChunkStore;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

pub const MAX_LIGHT_LEVEL: u8 = 15;
pub const LIGHT_BFS_RADIUS: i32 = 15;

#[derive(Debug, Clone, Copy)]
pub struct LightEmitters {
    pub torch_id: u32,
    pub lit_lamp_id: u32,
    pub lava_id: u32,
    pub lit_redstone_torch_id: u32,
}

struct VanillaLightTables {
    emissions: HashMap<u32, u8>,
    opacities: HashMap<u32, u8>,
}

fn vanilla_light_tables() -> &'static VanillaLightTables {
    static TABLES: OnceLock<VanillaLightTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut emissions = HashMap::new();
        let mut opacities = HashMap::new();

        for (name, lvl) in [
            ("minecraft:torch", 14u8),
            ("minecraft:soul_torch", 10),
            ("minecraft:redstone_torch", 7),
            ("minecraft:glowstone", 15),
            ("minecraft:sea_lantern", 15),
            ("minecraft:shroomlight", 15),
            ("minecraft:beacon", 15),
            ("minecraft:lit_redstone_lamp", 15),
            ("minecraft:lava", 15),
            ("minecraft:flowing_lava", 15),
            ("minecraft:lantern", 15),
            ("minecraft:soul_lantern", 10),
            ("minecraft:campfire", 15),
            ("minecraft:soul_campfire", 10),
            ("minecraft:end_rod", 14),
            ("minecraft:jack_o_lantern", 15),
            ("minecraft:lit_pumpkin", 15),
            ("minecraft:crying_obsidian", 10),
            ("minecraft:sea_pickle", 6),
            ("minecraft:magma", 3),
            ("minecraft:amethyst_cluster", 5),
        ] {
            let id = block_state_hash_nbtx_props(name, &[]);
            emissions.insert(id, lvl);
            opacities.insert(id, 1);
        }

        for (bulb_name, lvl) in [
            ("minecraft:copper_bulb", 15u8),
            ("minecraft:exposed_copper_bulb", 12),
            ("minecraft:weathered_copper_bulb", 8),
            ("minecraft:oxidized_copper_bulb", 4),
            ("minecraft:waxed_copper_bulb", 15),
            ("minecraft:waxed_exposed_copper_bulb", 12),
            ("minecraft:waxed_weathered_copper_bulb", 8),
            ("minecraft:waxed_oxidized_copper_bulb", 4),
        ] {
            let lit_id = block_state_hash_nbtx_props(bulb_name, &[NbtProp::Byte("lit", 1)]);
            emissions.insert(lit_id, lvl);
            opacities.insert(lit_id, 1);
        }

        for trans_name in [
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:ice",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:oak_leaves",
            "minecraft:spruce_leaves",
            "minecraft:birch_leaves",
            "minecraft:jungle_leaves",
            "minecraft:acacia_leaves",
            "minecraft:dark_oak_leaves",
            "minecraft:mangrove_leaves",
            "minecraft:cherry_leaves",
            "minecraft:pale_oak_leaves",
            "minecraft:azalea_leaves",
        ] {
            opacities.insert(block_state_hash_nbtx_props(trans_name, &[]), 2);
        }

        VanillaLightTables {
            emissions,
            opacities,
        }
    })
}

impl Default for LightEmitters {
    fn default() -> Self {
        Self::new()
    }
}

impl LightEmitters {
    pub fn new() -> Self {
        Self {
            torch_id: block_state_hash_nbtx_props("minecraft:torch", &[]),
            lit_lamp_id: block_state_hash_nbtx_props("minecraft:lit_redstone_lamp", &[]),
            lava_id: block_state_hash_nbtx_props("minecraft:lava", &[]),
            lit_redstone_torch_id: block_state_hash_nbtx_props("minecraft:redstone_torch", &[]),
        }
    }

    pub fn emission_level(&self, block_id: u32) -> u8 {
        if block_id == self.torch_id {
            14
        } else if block_id == self.lit_lamp_id || block_id == self.lava_id {
            15
        } else if block_id == self.lit_redstone_torch_id {
            7
        } else {
            vanilla_light_tables()
                .emissions
                .get(&block_id)
                .copied()
                .unwrap_or(0)
        }
    }

    /// Opacidad real del bloque (`1` aire/emisores, `2` agua/hielo/hojas, `15` sólido opaco).
    pub fn light_opacity(&self, store: &ChunkStore, block_id: u32) -> u8 {
        if block_id == 0 || block_id == store.air_id() || self.emission_level(block_id) > 0 {
            return 1;
        }
        vanilla_light_tables()
            .opacities
            .get(&block_id)
            .copied()
            .unwrap_or(MAX_LIGHT_LEVEL)
    }
}

/// Mapa de luz cacheado por subchunk (4096 entradas para block-light y sky-light).
#[derive(Debug, Clone)]
pub struct SubChunkLightMap {
    pub block_light: [u8; 4096],
    pub sky_light: [u8; 4096],
    pub block_initialized: bool,
}

impl Default for SubChunkLightMap {
    fn default() -> Self {
        Self {
            block_light: [0u8; 4096],
            sky_light: [0u8; 4096],
            block_initialized: false,
        }
    }
}

impl SubChunkLightMap {
    #[inline]
    fn idx(lx: usize, ly: usize, lz: usize) -> usize {
        (lx << 8) | (lz << 4) | ly
    }

    pub fn get_block(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        self.block_light[Self::idx(lx, ly, lz)]
    }

    pub fn set_block(&mut self, lx: usize, ly: usize, lz: usize, lvl: u8) {
        self.block_light[Self::idx(lx, ly, lz)] = lvl.min(MAX_LIGHT_LEVEL);
        self.block_initialized = true;
    }

    pub fn get_sky(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        self.sky_light[Self::idx(lx, ly, lz)]
    }

    pub fn set_sky(&mut self, lx: usize, ly: usize, lz: usize, lvl: u8) {
        self.sky_light[Self::idx(lx, ly, lz)] = lvl.min(MAX_LIGHT_LEVEL);
    }
}

/// Motor de iluminación incremental cacheada por subchunk (con límite RAM).
#[derive(Debug, Default)]
pub struct LightEngine {
    pub subchunks: HashMap<(i32, i32, i32), SubChunkLightMap>,
    pub sky_columns: HashSet<(i32, i32)>,
    pub emitters: LightEmitters,
}

impl LightEngine {
    pub const DEFAULT_SUBCHUNK_CAP: usize = 4096;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.subchunks.clear();
        self.sky_columns.clear();
    }

    pub fn evict_if_over_cap(&mut self, max_subchunks: usize) {
        if max_subchunks == 0 {
            self.clear();
            return;
        }
        while self.subchunks.len() > max_subchunks {
            if let Some(&key) = self.subchunks.keys().next() {
                self.subchunks.remove(&key);
            } else {
                break;
            }
        }
    }

    pub fn get_sky_light(&self, pos: (i32, i32, i32)) -> Option<u8> {
        if !self.sky_columns.contains(&(pos.0, pos.2)) {
            return None;
        }
        let (sc, (lx, ly, lz)) = Self::split_coords(pos);
        self.subchunks.get(&sc).map(|m| m.get_sky(lx, ly, lz))
    }

    /// Recalcula incrementalmente la columna de `sky_light` en `(x, z)` de `y = 319` hasta `-64`.
    pub fn update_sky_column(&mut self, store: &ChunkStore, x: i32, z: i32) {
        let mut sky = MAX_LIGHT_LEVEL;
        let lx = x.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);

        for sy in (-4..=19).rev() {
            let sub_entry = self.subchunks.entry((cx, sy, cz)).or_default();
            let base_y = sy * 16;
            for ly in (0..16).rev() {
                let wy = base_y + ly;
                let bid = store.get_block(x, wy, z);
                let opacity = self.emitters.light_opacity(store, bid);
                if opacity > 1 {
                    if opacity >= MAX_LIGHT_LEVEL {
                        sky = 0;
                    } else {
                        sky = sky.saturating_sub(opacity);
                    }
                }
                sub_entry.set_sky(lx, ly as usize, lz, sky);
            }
        }
        self.sky_columns.insert((x, z));
        self.evict_if_over_cap(Self::DEFAULT_SUBCHUNK_CAP);
    }

    /// Actualización incremental ante cambio de bloque conocido `(prev_id -> new_id)`.
    pub fn on_block_changed(
        &mut self,
        store: &ChunkStore,
        pos: (i32, i32, i32),
        prev_id: u32,
        new_id: u32,
    ) {
        let prev_em = self.emitters.emission_level(prev_id);
        let new_em = self.emitters.emission_level(new_id);
        let prev_op = self.emitters.light_opacity(store, prev_id);
        let new_op = self.emitters.light_opacity(store, new_id);

        if (prev_em > 0 && new_em < prev_em) || (new_op > prev_op && self.get_block_light(pos) > 0)
        {
            self.on_block_light_removed(store, pos);
        }

        if new_em > 0 {
            self.on_block_light_added(store, pos, new_em);
        } else if new_op < prev_op {
            let mut q = VecDeque::new();
            for (ox, oy, oz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let nb = (pos.0 + ox, pos.1 + oy, pos.2 + oz);
                let nl = self.get_block_light(nb);
                if nl > 1 {
                    q.push_back((nb, nl));
                }
            }
            if !q.is_empty() {
                self.propagate_block_queue(store, &mut q);
            }
        }

        if prev_op != new_op {
            self.update_sky_column(store, pos.0, pos.2);
        }
        self.evict_if_over_cap(Self::DEFAULT_SUBCHUNK_CAP);
    }

    /// Actualización incremental tras mutación ya escrita en `store` (por ejemplo updates de redstone).
    pub fn on_post_set_block_changed(
        &mut self,
        store: &ChunkStore,
        pos: (i32, i32, i32),
        new_id: u32,
    ) {
        let new_em = self.emitters.emission_level(new_id);
        if new_em > 0 {
            self.on_block_light_added(store, pos, new_em);
        } else {
            self.on_block_light_removed(store, pos);
        }
        self.update_sky_column(store, pos.0, pos.2);
        self.evict_if_over_cap(Self::DEFAULT_SUBCHUNK_CAP);
    }

    /// Nibble array Java (2048 bytes) para `block_light` usando la caché si la subchunk fue actualizada.
    pub fn build_java_section_block_light_cached(
        &self,
        store: &ChunkStore,
        cx: i32,
        cz: i32,
        section_y: i32,
    ) -> [u8; 2048] {
        if let Some(sub) = self.subchunks.get(&(cx, section_y, cz)) {
            if sub.block_initialized {
                let mut arr = [0u8; 2048];
                for ly in 0..16usize {
                    for lz in 0..16usize {
                        for lx in 0..16usize {
                            let bl = sub.get_block(lx, ly, lz);
                            if bl > 0 {
                                let idx = (ly * 16 + lz) * 16 + lx;
                                let byte_idx = idx >> 1;
                                if (idx & 1) == 0 {
                                    arr[byte_idx] |= bl & 0x0f;
                                } else {
                                    arr[byte_idx] |= (bl & 0x0f) << 4;
                                }
                            }
                        }
                    }
                }
                return arr;
            }
        }
        build_java_section_block_light(store, cx, cz, section_y)
    }

    #[inline]
    fn split_coords(pos: (i32, i32, i32)) -> ((i32, i32, i32), (usize, usize, usize)) {
        let sc = (
            pos.0.div_euclid(16),
            pos.1.div_euclid(16),
            pos.2.div_euclid(16),
        );
        let local = (
            pos.0.rem_euclid(16) as usize,
            pos.1.rem_euclid(16) as usize,
            pos.2.rem_euclid(16) as usize,
        );
        (sc, local)
    }

    pub fn get_block_light(&self, pos: (i32, i32, i32)) -> u8 {
        let (sc, (lx, ly, lz)) = Self::split_coords(pos);
        self.subchunks
            .get(&sc)
            .map(|m| m.get_block(lx, ly, lz))
            .unwrap_or(0)
    }

    pub fn set_block_light(&mut self, pos: (i32, i32, i32), lvl: u8) {
        let (sc, (lx, ly, lz)) = Self::split_coords(pos);
        self.subchunks
            .entry(sc)
            .or_default()
            .set_block(lx, ly, lz, lvl);
    }

    /// Propagación incremental de luz de bloque al añadir un emisor.
    pub fn on_block_light_added(&mut self, store: &ChunkStore, pos: (i32, i32, i32), level: u8) {
        let lvl = level.min(MAX_LIGHT_LEVEL);
        if lvl == 0 {
            return;
        }
        let mut queue = VecDeque::new();
        if self.get_block_light(pos) < lvl {
            self.set_block_light(pos, lvl);
            queue.push_back((pos, lvl));
        }
        self.propagate_block_queue(store, &mut queue);
    }

    /// Remoción incremental + re-propagación de bordes al retirar un emisor o bloquear luz.
    pub fn on_block_light_removed(&mut self, store: &ChunkStore, pos: (i32, i32, i32)) {
        let old = self.get_block_light(pos);
        if old == 0 {
            return;
        }
        let mut remove_q = VecDeque::new();
        let mut reprop_q = VecDeque::new();
        self.set_block_light(pos, 0);
        remove_q.push_back((pos, old));

        while let Some(((cx, cy, cz), clvl)) = remove_q.pop_front() {
            for (ox, oy, oz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let nb = (cx + ox, cy + oy, cz + oz);
                let nb_lvl = self.get_block_light(nb);
                if nb_lvl == 0 {
                    continue;
                }
                if nb_lvl < clvl {
                    self.set_block_light(nb, 0);
                    remove_q.push_back((nb, nb_lvl));
                    let em = self
                        .emitters
                        .emission_level(store.get_block(nb.0, nb.1, nb.2));
                    if em > 0 {
                        self.set_block_light(nb, em);
                        reprop_q.push_back((nb, em));
                    }
                } else {
                    reprop_q.push_back((nb, nb_lvl));
                }
            }
        }
        self.propagate_block_queue(store, &mut reprop_q);
    }

    fn propagate_block_queue(
        &mut self,
        store: &ChunkStore,
        queue: &mut VecDeque<((i32, i32, i32), u8)>,
    ) {
        while let Some(((cx, cy, cz), lvl)) = queue.pop_front() {
            if lvl <= 1 {
                continue;
            }
            for (ox, oy, oz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let nb = (cx + ox, cy + oy, cz + oz);
                let bid = store.get_block(nb.0, nb.1, nb.2);
                let opacity = self.emitters.light_opacity(store, bid);
                if opacity >= lvl {
                    continue;
                }
                let next_lvl = lvl - opacity;
                if self.get_block_light(nb) < next_lvl {
                    self.set_block_light(nb, next_lvl);
                    queue.push_back((nb, next_lvl));
                }
            }
        }
    }
}

/// Calcula `block_light` (0..=15) en `(x, y, z)` mediante BFS acotado desde emisores cercanos.
pub fn block_light_at_with(
    store: &ChunkStore,
    emitters: &LightEmitters,
    x: i32,
    y: i32,
    z: i32,
) -> u8 {
    let mut best: HashMap<(i32, i32, i32), u8> = HashMap::new();
    let mut queue: VecDeque<((i32, i32, i32), u8)> = VecDeque::new();

    for dx in -LIGHT_BFS_RADIUS..=LIGHT_BFS_RADIUS {
        for dy in -LIGHT_BFS_RADIUS..=LIGHT_BFS_RADIUS {
            for dz in -LIGHT_BFS_RADIUS..=LIGHT_BFS_RADIUS {
                let manhattan = dx.abs() + dy.abs() + dz.abs();
                if manhattan > LIGHT_BFS_RADIUS {
                    continue;
                }
                let px = x + dx;
                let py = y + dy;
                let pz = z + dz;
                let em = emitters.emission_level(store.get_block(px, py, pz));
                if em > manhattan as u8 {
                    best.insert((px, py, pz), em);
                    queue.push_back(((px, py, pz), em));
                }
            }
        }
    }

    while let Some(((cx, cy, cz), lvl)) = queue.pop_front() {
        if lvl <= 1 {
            continue;
        }
        for (ox, oy, oz) in [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let nx = cx + ox;
            let ny = cy + oy;
            let nz = cz + oz;
            if (nx - x).abs() + (ny - y).abs() + (nz - z).abs() > LIGHT_BFS_RADIUS {
                continue;
            }
            let opacity = emitters.light_opacity(store, store.get_block(nx, ny, nz));
            if opacity >= lvl {
                continue;
            }
            let next_lvl = lvl - opacity;
            if best.get(&(nx, ny, nz)).copied().unwrap_or(0) < next_lvl {
                best.insert((nx, ny, nz), next_lvl);
                queue.push_back(((nx, ny, nz), next_lvl));
            }
        }
    }

    best.get(&(x, y, z)).copied().unwrap_or(0)
}

/// Calcula `sky_light` (0..=15) en `(x, y, z)`: 15 si tiene cielo abierto arriba, o propagado desde cielo cercano.
pub fn sky_light_at(store: &ChunkStore, x: i32, y: i32, z: i32) -> u8 {
    let has_sky = |cx: i32, cy: i32, cz: i32| -> bool {
        for sy in (cy + 1)..=128 {
            if store.is_solid(cx, sy, cz) {
                return false;
            }
        }
        true
    };
    if !store.is_solid(x, y, z) && has_sky(x, y, z) {
        return MAX_LIGHT_LEVEL;
    }

    let mut best: HashMap<(i32, i32, i32), u8> = HashMap::new();
    let mut queue: VecDeque<((i32, i32, i32), u8)> = VecDeque::new();
    for dx in -6..=6 {
        for dy in -6..=6 {
            for dz in -6..=6 {
                let px = x + dx;
                let py = y + dy;
                let pz = z + dz;
                if !store.is_solid(px, py, pz) && has_sky(px, py, pz) {
                    best.insert((px, py, pz), MAX_LIGHT_LEVEL);
                    queue.push_back(((px, py, pz), MAX_LIGHT_LEVEL));
                }
            }
        }
    }

    while let Some(((cx, cy, cz), lvl)) = queue.pop_front() {
        if lvl <= 1 {
            continue;
        }
        let next_lvl = lvl - 1;
        for (ox, oy, oz) in [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let nx = cx + ox;
            let ny = cy + oy;
            let nz = cz + oz;
            if (nx - x).abs() > 8 || (ny - y).abs() > 8 || (nz - z).abs() > 8 {
                continue;
            }
            if store.is_solid(nx, ny, nz) {
                continue;
            }
            if best.get(&(nx, ny, nz)).copied().unwrap_or(0) < next_lvl {
                best.insert((nx, ny, nz), next_lvl);
                queue.push_back(((nx, ny, nz), next_lvl));
            }
        }
    }

    best.get(&(x, y, z)).copied().unwrap_or(0)
}

/// Devuelve `(sky_light, block_light)` en `(x, y, z)`.
pub fn light_at(store: &ChunkStore, x: i32, y: i32, z: i32) -> (u8, u8) {
    let emitters = LightEmitters::new();
    (
        sky_light_at(store, x, y, z),
        block_light_at_with(store, &emitters, x, y, z),
    )
}

/// Calcula `block_light` usando los IDs por defecto de emisores.
pub fn block_light_at(store: &ChunkStore, x: i32, y: i32, z: i32) -> u8 {
    let emitters = LightEmitters::new();
    block_light_at_with(store, &emitters, x, y, z)
}

/// Construye el nibble array (2048 bytes) de `sky_light` para una sección Java `sy` (-4..=19).
pub fn build_java_section_sky_light(
    store: &ChunkStore,
    cx: i32,
    cz: i32,
    section_y: i32,
) -> [u8; 2048] {
    let mut arr = [0u8; 2048];
    let base_x = cx * 16;
    let base_y = section_y * 16;
    let base_z = cz * 16;
    // Calcular techo sólido por columna para hacer O(256) en lugar de BFS completo por bloque.
    let mut top_solid = [-65i32; 256];
    for lx in 0..16 {
        for lz in 0..16 {
            let wx = base_x + lx;
            let wz = base_z + lz;
            let mut highest = -65;
            for wy in (-64..=128).rev() {
                if store.is_solid(wx, wy, wz) {
                    highest = wy;
                    break;
                }
            }
            top_solid[(lz * 16 + lx) as usize] = highest;
        }
    }
    for ly in 0..16 {
        let wy = base_y + ly;
        for lz in 0..16 {
            for lx in 0..16 {
                let sky = if wy > top_solid[(lz * 16 + lx) as usize] {
                    15u8
                } else {
                    0u8
                };
                let idx = ((ly * 16 + lz) * 16 + lx) as usize;
                let byte_idx = idx >> 1;
                if (idx & 1) == 0 {
                    arr[byte_idx] |= sky & 0x0f;
                } else {
                    arr[byte_idx] |= (sky & 0x0f) << 4;
                }
            }
        }
    }
    arr
}

/// Construye el nibble array (2048 bytes) de `block_light` para una sección Java `sy` (-4..=19).
pub fn build_java_section_block_light(
    store: &ChunkStore,
    cx: i32,
    cz: i32,
    section_y: i32,
) -> [u8; 2048] {
    let mut arr = [0u8; 2048];
    let emitters = LightEmitters::new();
    let base_x = cx * 16;
    let base_y = section_y * 16;
    let base_z = cz * 16;
    let mut has_any_emitter = false;
    'scan: for ly in -14..30 {
        for lz in -14..30 {
            for lx in -14..30 {
                if emitters.emission_level(store.get_block(base_x + lx, base_y + ly, base_z + lz))
                    > 0
                {
                    has_any_emitter = true;
                    break 'scan;
                }
            }
        }
    }
    if !has_any_emitter {
        return arr;
    }
    for ly in 0..16 {
        let wy = base_y + ly;
        for lz in 0..16 {
            let wz = base_z + lz;
            for lx in 0..16 {
                let bl = block_light_at_with(store, &emitters, base_x + lx, wy, wz);
                if bl > 0 {
                    let idx = ((ly * 16 + lz) * 16 + lx) as usize;
                    let byte_idx = idx >> 1;
                    if (idx & 1) == 0 {
                        arr[byte_idx] |= bl & 0x0f;
                    } else {
                        arr[byte_idx] |= (bl & 0x0f) << 4;
                    }
                }
            }
        }
    }
    arr
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torch_attenuates_by_one_and_cave_is_dark() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2); // sólido en y <= 63
        let emitters = LightEmitters {
            torch_id: 50,
            lit_lamp_id: 124,
            lava_id: 11,
            lit_redstone_torch_id: 76,
        };

        store.set_block(0, 64, 0, emitters.torch_id);
        assert_eq!(block_light_at_with(&store, &emitters, 0, 64, 0), 14);
        assert_eq!(block_light_at_with(&store, &emitters, 3, 64, 0), 11);
        assert_eq!(block_light_at_with(&store, &emitters, 14, 64, 0), 0);

        // Cueva cerrada en y = 30..32 (rodeada de piedra, hueco interno sin cielo ni antorchas)
        for cx in 18..=22 {
            for cy in 29..=33 {
                for cz in 18..=22 {
                    if cx == 20 && cy == 31 && cz == 20 {
                        store.set_block(cx, cy, cz, 0);
                    } else {
                        store.set_block(cx, cy, cz, 1);
                    }
                }
            }
        }
        assert_eq!(sky_light_at(&store, 20, 31, 20), 0);
        assert_eq!(block_light_at_with(&store, &emitters, 20, 31, 20), 0);
    }

    #[test]
    fn incremental_light_add_and_remove_updates_subchunk_cache() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = LightEngine::new();
        let torch = block_state_hash_nbtx_props("minecraft:torch", &[]);
        store.set_block(4, 64, 4, torch);
        engine.on_block_light_added(&store, (4, 64, 4), 14);
        assert_eq!(engine.get_block_light((4, 64, 4)), 14);
        assert_eq!(engine.get_block_light((7, 64, 4)), 11);

        // Quitar la antorcha limpia el subchunk cacheado incrementalmente
        store.set_block(4, 64, 4, 0);
        engine.on_block_light_removed(&store, (4, 64, 4));
        assert_eq!(engine.get_block_light((4, 64, 4)), 0);
        assert_eq!(engine.get_block_light((7, 64, 4)), 0);
    }

    #[test]
    fn lighting_1_26_emitters_and_water_leaves_attenuation_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let emitters = LightEmitters::new();

        assert_eq!(
            emitters.emission_level(block_state_hash_nbtx_props("minecraft:soul_torch", &[])),
            10
        );
        assert_eq!(
            emitters.emission_level(block_state_hash_nbtx_props("minecraft:shroomlight", &[])),
            15
        );
        assert_eq!(
            emitters.emission_level(block_state_hash_nbtx_props(
                "minecraft:amethyst_cluster",
                &[]
            )),
            5
        );
        assert_eq!(
            emitters.emission_level(block_state_hash_nbtx_props(
                "minecraft:weathered_copper_bulb",
                &[NbtProp::Byte("lit", 1)]
            )),
            8
        );

        let sea_lantern = block_state_hash_nbtx_props("minecraft:sea_lantern", &[]);
        let water = block_state_hash_nbtx_props("minecraft:water", &[]);
        let leaves = block_state_hash_nbtx_props("minecraft:oak_leaves", &[]);

        store.set_block(0, 64, 0, sea_lantern);
        store.set_block(1, 64, 0, water);
        store.set_block(2, 64, 0, leaves);
        let mut engine = LightEngine::new();
        engine.on_block_light_added(&store, (0, 64, 0), 15);
        // Agua atenúa 2 (15 -> 13) y hojas atenúan 2 (13 -> 11)
        assert_eq!(engine.get_block_light((1, 64, 0)), 13);
        assert_eq!(engine.get_block_light((2, 64, 0)), 11);
    }

    #[test]
    fn on_block_changed_sky_cap_and_cached_java_section_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let mut engine = LightEngine::new();
        let torch = block_state_hash_nbtx_props("minecraft:torch", &[]);

        // Colocar antorcha incrementalmente y comprobar caché Java 2048B.
        store.set_block(2, 64, 3, torch);
        engine.on_block_changed(&store, (2, 64, 3), 0, torch);
        assert_eq!(engine.get_block_light((2, 64, 3)), 14);
        assert_eq!(engine.get_block_light((4, 64, 3)), 12);
        let cached = engine.build_java_section_block_light_cached(&store, 0, 0, 4);
        let idx = 3 * 16 + 2; // ly=0, lz=3, lx=2 (64 % 16 == 0)
        let nib = if (idx & 1) == 0 {
            cached[idx >> 1] & 0x0f
        } else {
            (cached[idx >> 1] >> 4) & 0x0f
        };
        assert_eq!(nib, 14);

        // Colocar techo opaco en y=70 oscurece sky_light debajo; quitarlo restaura 15.
        store.set_block(2, 70, 3, 1);
        engine.on_block_changed(&store, (2, 70, 3), 0, 1);
        assert_eq!(engine.get_sky_light((2, 65, 3)), Some(0));
        assert_eq!(engine.get_sky_light((2, 71, 3)), Some(15));

        store.set_block(2, 70, 3, 0);
        engine.on_block_changed(&store, (2, 70, 3), 1, 0);
        assert_eq!(engine.get_sky_light((2, 65, 3)), Some(15));

        // Quitar antorcha limpia block_light.
        store.set_block(2, 64, 3, 0);
        engine.on_block_changed(&store, (2, 64, 3), torch, 0);
        assert_eq!(engine.get_block_light((2, 64, 3)), 0);
        assert_eq!(engine.get_block_light((4, 64, 3)), 0);

        // Cap de evicción acota subchunks en RAM.
        for sc_x in 0..8 {
            engine.set_block_light((sc_x * 16, 64, 0), 10);
        }
        engine.evict_if_over_cap(4);
        assert!(engine.subchunks.len() <= 4);
    }
}
