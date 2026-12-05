use crate::redstone::block_state_hash_nbtx_props;
use crate::world::ChunkStore;
use std::collections::{HashMap, VecDeque};

pub const MAX_LIGHT_LEVEL: u8 = 15;
pub const LIGHT_BFS_RADIUS: i32 = 15;

#[derive(Debug, Clone, Copy)]
pub struct LightEmitters {
    pub torch_id: u32,
    pub lit_lamp_id: u32,
    pub lava_id: u32,
    pub lit_redstone_torch_id: u32,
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
            0
        }
    }
}

fn is_transparent_for_light(
    store: &ChunkStore,
    emitters: &LightEmitters,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let bid = store.get_block(x, y, z);
    bid == 0 || bid == store.air_id() || emitters.emission_level(bid) > 0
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
            if (nx - x).abs() + (ny - y).abs() + (nz - z).abs() > LIGHT_BFS_RADIUS {
                continue;
            }
            if !is_transparent_for_light(store, emitters, nx, ny, nz) {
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
}
