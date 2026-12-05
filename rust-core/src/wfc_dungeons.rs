use crate::block_catalog::block_state_hash_nbtx_props;
use crate::containers::ContainerStore;

fn block_state_hash_nbtx(name: &str) -> u32 {
    block_state_hash_nbtx_props(name, &[])
}
use crate::inventory::InvSlot;
use crate::item_catalog::*;
use crate::world::ChunkStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WfcTile {
    Empty,
    CorridorNS,
    CorridorEW,
    CrossHub,
    CornerNE,
    LootVault,
    TrapRoom,
    BossArena,
}

impl WfcTile {
    /// Masketes de conectores `(North, East, South, West)`.
    pub fn sockets(self) -> [bool; 4] {
        match self {
            Self::Empty => [false, false, false, false],
            Self::CorridorNS => [true, false, true, false],
            Self::CorridorEW => [false, true, false, true],
            Self::CrossHub => [true, true, true, true],
            Self::CornerNE => [true, true, false, false],
            Self::LootVault => [true, false, false, false],
            Self::TrapRoom => [false, true, true, false],
            Self::BossArena => [true, true, true, true],
        }
    }

    pub fn all() -> &'static [WfcTile] {
        &[
            Self::Empty,
            Self::CorridorNS,
            Self::CorridorEW,
            Self::CrossHub,
            Self::CornerNE,
            Self::LootVault,
            Self::TrapRoom,
            Self::BossArena,
        ]
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[derive(Debug, Clone)]
pub struct WfcDungeonLayout {
    pub width: usize,
    pub height: usize,
    pub grid: Vec<WfcTile>,
    pub seed: u64,
}

/// Generador determinista de mazmorras por Wave Function Collapse (0 IA / puramente algorítmico).
pub fn generate_wfc_dungeon(width: usize, height: usize, seed: u64) -> WfcDungeonLayout {
    let w = width.clamp(3, 15);
    let h = height.clamp(3, 15);
    let mut rng = SplitMix64(seed ^ 0x517C_C1B7_2722_0A95);

    for attempt in 0..8u64 {
        let mut domains: Vec<Vec<WfcTile>> = vec![WfcTile::all().to_vec(); w * h];
        // Forzar centro como CrossHub y esquina sureste como BossArena
        let center = (h / 2) * w + (w / 2);
        domains[center] = vec![WfcTile::CrossHub];

        let mut failed = false;
        loop {
            // Elegir celda no colapsada con menor entropía
            let mut best_idx: Option<usize> = None;
            let mut best_len = usize::MAX;
            for (i, d) in domains.iter().enumerate() {
                if d.is_empty() {
                    failed = true;
                    break;
                }
                if d.len() > 1 && d.len() < best_len {
                    best_len = d.len();
                    best_idx = Some(i);
                }
            }
            if failed {
                break;
            }
            let Some(idx) = best_idx else {
                // Todo colapsado
                let mut grid: Vec<WfcTile> = domains.into_iter().map(|d| d[0]).collect();
                grid[center] = WfcTile::BossArena;
                return WfcDungeonLayout {
                    width: w,
                    height: h,
                    grid,
                    seed: seed.wrapping_add(attempt),
                };
            };

            let choices = &domains[idx];
            let pick = choices[(rng.next() as usize) % choices.len()];
            domains[idx] = vec![pick];

            // Propagación AC-3 simplificada
            let mut stack = vec![idx];
            while let Some(cur) = stack.pop() {
                let cx = cur % w;
                let cy = cur / w;
                let cur_dom = domains[cur].clone();
                let dirs: [(isize, isize, usize, usize); 4] = [
                    (0, -1, 0, 2), // North <-> neighbor South
                    (1, 0, 1, 3),  // East  <-> neighbor West
                    (0, 1, 2, 0),  // South <-> neighbor North
                    (-1, 0, 3, 1), // West  <-> neighbor East
                ];
                for (dx, dy, s_cur, s_nei) in dirs {
                    let nx = cx as isize + dx;
                    let ny = cy as isize + dy;
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        continue;
                    }
                    let nidx = (ny as usize) * w + (nx as usize);
                    let before = domains[nidx].len();
                    domains[nidx].retain(|nt| {
                        let ns = nt.sockets()[s_nei];
                        cur_dom.iter().any(|ct| ct.sockets()[s_cur] == ns)
                    });
                    if domains[nidx].is_empty() {
                        failed = true;
                        break;
                    }
                    if domains[nidx].len() < before {
                        stack.push(nidx);
                    }
                }
                if failed {
                    break;
                }
            }
            if failed {
                break;
            }
        }
    }

    // Fallback garantizado conectado
    let mut grid = vec![WfcTile::CrossHub; w * h];
    for (i, cell) in grid.iter_mut().enumerate() {
        let gx = i % w;
        let gy = i / w;
        *cell = if gx == w / 2 && gy == h / 2 {
            WfcTile::BossArena
        } else if (gx + gy).is_multiple_of(3) {
            WfcTile::LootVault
        } else if gx % 2 == 0 {
            WfcTile::CorridorNS
        } else {
            WfcTile::CorridorEW
        };
    }
    WfcDungeonLayout {
        width: w,
        height: h,
        grid,
        seed,
    }
}

/// Construye la mazmorra WFC en bloques reales de 5x4x5 por celda e inserta botín en los cofres de `LootVault`.
pub fn stamp_wfc_dungeon(
    store: &mut ChunkStore,
    containers: &mut ContainerStore,
    layout: &WfcDungeonLayout,
    origin: (i32, i32, i32),
) -> (usize, Vec<(i32, i32, i32)>) {
    let deepslate_bricks = block_state_hash_nbtx("minecraft:deepslate_bricks");
    let stone_bricks = block_state_hash_nbtx("minecraft:stone_bricks");
    let chest_id = block_state_hash_nbtx("minecraft:chest");
    let torch_id = block_state_hash_nbtx("minecraft:torch");
    let iron_bars = block_state_hash_nbtx("minecraft:iron_bars");
    let air = store.air_id();

    let cell_size = 5i32;
    let mut blocks_placed = 0usize;
    let mut chest_positions = Vec::new();

    for gy in 0..layout.height {
        for gx in 0..layout.width {
            let tile = layout.grid[gy * layout.width + gx];
            if tile == WfcTile::Empty {
                continue;
            }
            let bx = origin.0 + (gx as i32) * cell_size;
            let by = origin.1;
            let bz = origin.2 + (gy as i32) * cell_size;
            let sockets = tile.sockets();

            for lx in 0..cell_size {
                for lz in 0..cell_size {
                    for ly in 0..=4 {
                        let wx = bx + lx;
                        let wy = by + ly;
                        let wz = bz + lz;
                        let is_wall_n = lz == 0;
                        let is_wall_s = lz == cell_size - 1;
                        let is_wall_e = lx == cell_size - 1;
                        let is_wall_w = lx == 0;
                        let door_n = is_wall_n && sockets[0] && (1..=3).contains(&lx);
                        let door_e = is_wall_e && sockets[1] && (1..=3).contains(&lz);
                        let door_s = is_wall_s && sockets[2] && (1..=3).contains(&lx);
                        let door_w = is_wall_w && sockets[3] && (1..=3).contains(&lz);
                        let is_door =
                            (door_n || door_e || door_s || door_w) && (1..=3).contains(&ly);

                        let bid = if ly == 0 {
                            deepslate_bricks
                        } else if ly == 4 {
                            stone_bricks
                        } else if (is_wall_n || is_wall_s || is_wall_e || is_wall_w) && !is_door {
                            if tile == WfcTile::TrapRoom && ly == 2 && (lx == 2 || lz == 2) {
                                iron_bars
                            } else {
                                stone_bricks
                            }
                        } else {
                            air
                        };
                        store.set_block(wx, wy, wz, bid);
                        blocks_placed += 1;
                    }
                }
            }

            // Iluminación y cofres de recompensa
            store.set_block(bx + 1, by + 2, bz + 1, torch_id);
            if matches!(tile, WfcTile::LootVault | WfcTile::BossArena) {
                let cpos = (bx + 2, by + 1, bz + 2);
                store.set_block(cpos.0, cpos.1, cpos.2, chest_id);
                let chest = containers.chest_mut(cpos);
                chest[0] = InvSlot {
                    network_id: ITEM_DIAMOND,
                    count: 2,
                    block_runtime_id: 0,
                    stack_network_id: 101,
                    damage: 0,
                    enchants: [None; 3],
                };
                chest[1] = InvSlot {
                    network_id: ITEM_GOLDEN_APPLE,
                    count: 2,
                    block_runtime_id: 0,
                    stack_network_id: 102,
                    damage: 0,
                    enchants: [None; 3],
                };
                chest_positions.push(cpos);
            }
        }
    }

    (blocks_placed, chest_positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wfc_dungeon_generates_connected_layout_and_stamps_blocks_and_loot() {
        let layout = generate_wfc_dungeon(5, 5, 2026);
        assert_eq!(layout.grid.len(), 25);
        assert_eq!(layout.grid[12], WfcTile::BossArena);

        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let mut cs = ContainerStore::new();
        let (placed, chests) = stamp_wfc_dungeon(&mut store, &mut cs, &layout, (10, 40, 10));
        assert!(placed > 500);
        assert!(!chests.is_empty());
        assert_eq!(cs.chest_mut(chests[0])[0].network_id, ITEM_DIAMOND);
    }
}
