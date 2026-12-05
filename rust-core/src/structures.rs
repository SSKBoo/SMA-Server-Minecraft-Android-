use crate::dimensions::DimensionId;
use crate::inventory::InvSlot;
use crate::item_catalog::*;
use crate::redstone::block_state_hash_nbtx_props;
use crate::world::ChunkStore;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StructureKind {
    Village,
    Temple,
    Dungeon,
    Stronghold,
    Fortress,
    Bastion,
    PillagerOutpost,
    OceanMonument,
    AncientCity,
    WoodlandMansion,
    TrialChambers,
    Shipwreck,
    OceanRuins,
    BuriedTreasure,
}

impl StructureKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "village" | "aldea" => Some(Self::Village),
            "temple" | "templo" | "desert_pyramid" => Some(Self::Temple),
            "dungeon" | "spawner" => Some(Self::Dungeon),
            "stronghold" => Some(Self::Stronghold),
            "fortress" | "fortaleza" => Some(Self::Fortress),
            "bastion" => Some(Self::Bastion),
            "pillager_outpost" | "outpost" => Some(Self::PillagerOutpost),
            "ocean_monument" | "monument" => Some(Self::OceanMonument),
            "ancient_city" => Some(Self::AncientCity),
            "woodland_mansion" | "mansion" => Some(Self::WoodlandMansion),
            "trial_chambers" => Some(Self::TrialChambers),
            "shipwreck" | "barco" => Some(Self::Shipwreck),
            "ocean_ruins" | "ocean_ruin" | "ruinas" => Some(Self::OceanRuins),
            "buried_treasure" | "treasure" | "tesoro" => Some(Self::BuriedTreasure),
            _ => None,
        }
    }

    pub fn dimension(self) -> DimensionId {
        match self {
            Self::Village
            | Self::Temple
            | Self::Dungeon
            | Self::Stronghold
            | Self::PillagerOutpost
            | Self::OceanMonument
            | Self::AncientCity
            | Self::WoodlandMansion
            | Self::TrialChambers
            | Self::Shipwreck
            | Self::OceanRuins
            | Self::BuriedTreasure => DimensionId::Overworld,
            Self::Fortress | Self::Bastion => DimensionId::Nether,
        }
    }

    pub fn region_size_chunks(self) -> i32 {
        match self {
            Self::Dungeon => 8,
            Self::BuriedTreasure => 12,
            Self::Stronghold | Self::WoodlandMansion | Self::AncientCity => 32,
            _ => 16,
        }
    }

    fn salt(self) -> u64 {
        match self {
            Self::Village => 0x5649_4c4c_4147_4501,
            Self::Temple => 0x5445_4d50_4c45_0002,
            Self::Dungeon => 0x4455_4e47_454f_4e03,
            Self::Stronghold => 0x5354_524f_4e47_0004,
            Self::Fortress => 0x464f_5254_5245_5305,
            Self::Bastion => 0x4241_5354_494f_4e06,
            Self::PillagerOutpost => 0x5049_4c4c_4147_4507,
            Self::OceanMonument => 0x4d4f_4e55_4d45_4e08,
            Self::AncientCity => 0x414e_4349_454e_5409,
            Self::WoodlandMansion => 0x4d41_4e53_494f_4e0a,
            Self::TrialChambers => 0x5452_4941_4c43_480b,
            Self::Shipwreck => 0x5348_4950_5752_450c,
            Self::OceanRuins => 0x4f43_4541_4e52_550d,
            Self::BuriedTreasure => 0x4255_5249_4544_540e,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StructurePlacement {
    pub kind: StructureKind,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub block_x: i32,
    pub block_y: i32,
    pub block_z: i32,
}

fn region_hash(seed: i64, kind: StructureKind, rx: i32, rz: i32) -> u64 {
    let mut h = (seed as u64)
        ^ kind.salt()
        ^ (rx as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (rz as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 30;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 27;
    h
}

/// Ubicación determinística de una estructura dentro de su celda de región `(rx, rz)`.
pub fn structure_in_region(seed: i64, kind: StructureKind, rx: i32, rz: i32) -> StructurePlacement {
    let reg = kind.region_size_chunks();
    let h = region_hash(seed, kind, rx, rz);
    let span = (reg - 2).max(1) as u64;
    let mut ox = 1 + (h % span) as i32;
    let oz = 1 + ((h >> 16) % span) as i32;
    if rx == 0 && rz == 0 && ox <= 1 && oz <= 1 {
        ox = (ox + 3).min(reg - 1);
    }
    let cx = rx * reg + ox;
    let cz = rz * reg + oz;
    let by = match kind {
        StructureKind::Dungeon => 36,
        StructureKind::Stronghold => 40,
        StructureKind::AncientCity => -50,
        StructureKind::TrialChambers => -20,
        StructureKind::OceanMonument | StructureKind::Shipwreck | StructureKind::OceanRuins => 48,
        StructureKind::BuriedTreasure => 58,
        StructureKind::Fortress | StructureKind::Bastion => 64,
        _ => 64,
    };
    StructurePlacement {
        kind,
        chunk_x: cx,
        chunk_z: cz,
        block_x: cx * 16 + 8,
        block_y: by,
        block_z: cz * 16 + 8,
    }
}

/// Encuentra la estructura más cercana de tipo `kind` alrededor de `(from_x, from_z)`.
pub fn locate_nearest_structure(
    seed: i64,
    kind: StructureKind,
    from_x: i32,
    from_z: i32,
) -> StructurePlacement {
    let reg = kind.region_size_chunks();
    let from_cx = from_x.div_euclid(16);
    let from_cz = from_z.div_euclid(16);
    let rx0 = from_cx.div_euclid(reg);
    let rz0 = from_cz.div_euclid(reg);

    let mut best = structure_in_region(seed, kind, rx0, rz0);
    let mut best_d2 = i64::MAX;
    for drx in -1..=1 {
        for drz in -1..=1 {
            let p = structure_in_region(seed, kind, rx0 + drx, rz0 + drz);
            let dx = i64::from(p.block_x - from_x);
            let dz = i64::from(p.block_z - from_z);
            let d2 = dx * dx + dz * dz;
            if d2 < best_d2 {
                best_d2 = d2;
                best = p;
            }
        }
    }
    best
}

#[derive(Debug, Default)]
pub struct GeneratedStructureChunk {
    pub loot_chests: Vec<((i32, i32, i32), Vec<InvSlot>)>,
    pub villager_spawns: Vec<(f32, f32, f32)>,
    pub villager_roles: Vec<((f32, f32, f32), (i32, i32, i32), &'static str)>,
    pub iron_golem_spawns: Vec<(f32, f32, f32)>,
    pub cat_spawns: Vec<(f32, f32, f32)>,
    pub village_bell: Option<(i32, i32, i32)>,
    pub blaze_spawners: Vec<(i32, i32, i32)>,
    pub portal_frames: Vec<(i32, i32, i32)>,
}

fn terrain_ground_y(store: &ChunkStore, x: i32, z: i32, fallback: i32) -> i32 {
    let air = store.air_id();
    for y in (40..=110).rev() {
        let b = store.get_block(x, y, z);
        if b != 0 && b != air && store.is_solid(x, y, z) {
            return y;
        }
    }
    fallback
}

fn slot(network_id: i32, count: u16) -> InvSlot {
    InvSlot {
        network_id,
        count,
        block_runtime_id: 0,
        stack_network_id: 1,
        damage: 0,
        enchants: [None; 3],
    }
}

pub fn loot_for_structure(kind: StructureKind) -> Vec<InvSlot> {
    match kind {
        StructureKind::Village => vec![
            slot(ITEM_BREAD, 4),
            slot(ITEM_EMERALD, 2),
            slot(ITEM_IRON_INGOT, 3),
        ],
        StructureKind::Temple => vec![
            slot(ITEM_DIAMOND, 2),
            slot(ITEM_GOLD_INGOT, 6),
            slot(ITEM_EMERALD, 3),
        ],
        StructureKind::Dungeon => vec![
            slot(ITEM_IRON_INGOT, 5),
            slot(ITEM_BREAD, 3),
            slot(ITEM_REDSTONE, 6),
        ],
        StructureKind::Stronghold => vec![
            slot(ITEM_ENDER_EYE, 2),
            slot(ITEM_DIAMOND, 2),
            slot(ITEM_ENDER_PEARL, 3),
        ],
        StructureKind::Fortress => vec![
            slot(ITEM_BLAZE_ROD, 2),
            slot(ITEM_GOLD_INGOT, 5),
            slot(ITEM_NETHER_WART, 6),
        ],
        StructureKind::Bastion => vec![
            slot(ITEM_NETHERITE_UPGRADE_TEMPLATE, 1),
            slot(ITEM_NETHERITE_INGOT, 1),
            slot(ITEM_GOLD_INGOT, 8),
        ],
        StructureKind::PillagerOutpost => vec![
            slot(ITEM_CROSSBOW, 1),
            slot(ITEM_EMERALD, 3),
            slot(ITEM_IRON_INGOT, 4),
        ],
        StructureKind::OceanMonument => vec![
            slot(ITEM_PRISMARINE_SHARD, 8),
            slot(ITEM_PRISMARINE_CRYSTALS, 4),
            slot(ITEM_GOLD_INGOT, 8),
        ],
        StructureKind::AncientCity => vec![
            slot(ITEM_DIAMOND, 3),
            slot(ITEM_ENCHANTED_BOOK, 1),
            slot(ITEM_EMERALD, 5),
            slot(ITEM_ECHO_SHARD, 2),
        ],
        StructureKind::WoodlandMansion => vec![
            slot(ITEM_TOTEM_OF_UNDYING, 1),
            slot(ITEM_DIAMOND, 2),
            slot(ITEM_EMERALD, 6),
        ],
        StructureKind::TrialChambers => vec![
            slot(ITEM_BREEZE_ROD, 2),
            slot(ITEM_DIAMOND, 2),
            slot(ITEM_EMERALD, 4),
            slot(ITEM_TRIAL_KEY, 1),
        ],
        StructureKind::Shipwreck => vec![
            slot(ITEM_IRON_INGOT, 6),
            slot(ITEM_GOLD_INGOT, 3),
            slot(ITEM_EMERALD, 2),
            slot(ITEM_EMPTY_MAP, 1),
        ],
        StructureKind::OceanRuins => vec![
            slot(ITEM_COAL, 6),
            slot(ITEM_FISHING_ROD, 1),
            slot(ITEM_GOLD_NUGGET, 5),
            slot(ITEM_PRISMARINE_CRYSTALS, 4),
        ],
        StructureKind::BuriedTreasure => vec![
            slot(ITEM_HEART_OF_THE_SEA, 1),
            slot(ITEM_DIAMOND, 2),
            slot(ITEM_IRON_INGOT, 8),
            slot(ITEM_GOLD_INGOT, 5),
        ],
    }
}

/// Genera en `store` las estructuras determinísticas que caen exactamente dentro del chunk `(cx, cz)`.
pub fn generate_structure_for_chunk(
    seed: i64,
    dim: DimensionId,
    cx: i32,
    cz: i32,
    store: &mut ChunkStore,
) -> GeneratedStructureChunk {
    let mut out = GeneratedStructureChunk::default();
    let kinds: &[StructureKind] = match dim {
        DimensionId::Overworld => &[
            StructureKind::Village,
            StructureKind::Temple,
            StructureKind::Dungeon,
            StructureKind::Stronghold,
            StructureKind::PillagerOutpost,
            StructureKind::OceanMonument,
            StructureKind::AncientCity,
            StructureKind::WoodlandMansion,
            StructureKind::TrialChambers,
            StructureKind::Shipwreck,
            StructureKind::OceanRuins,
            StructureKind::BuriedTreasure,
        ],
        DimensionId::Nether => &[StructureKind::Fortress, StructureKind::Bastion],
        DimensionId::TheEnd => &[],
    };

    let bx = cx * 16;
    let bz = cz * 16;

    for &kind in kinds {
        let reg = kind.region_size_chunks();
        let rx = cx.div_euclid(reg);
        let rz = cz.div_euclid(reg);
        let place = structure_in_region(seed, kind, rx, rz);
        if place.chunk_x != cx || place.chunk_z != cz {
            continue;
        }
        let air = store.air_id();
        match kind {
            StructureKind::Village => {
                let biome = store.biome_at(bx + 8, bz + 8);
                let (wall_name, trim_name, base_name, path_name) = match biome {
                    crate::world::Biome::Desert => (
                        "minecraft:smooth_sandstone",
                        "minecraft:sandstone",
                        "minecraft:sandstone",
                        "minecraft:sand",
                    ),
                    crate::world::Biome::Taiga | crate::world::Biome::SnowyPlains => (
                        "minecraft:spruce_planks",
                        "minecraft:spruce_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                    crate::world::Biome::Savanna => (
                        "minecraft:acacia_planks",
                        "minecraft:acacia_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                    crate::world::Biome::CherryGrove => (
                        "minecraft:cherry_planks",
                        "minecraft:cherry_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                    _ => (
                        "minecraft:oak_planks",
                        "minecraft:oak_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                };
                let cobble = block_state_hash_nbtx_props(base_name, &[]);
                let planks = block_state_hash_nbtx_props(wall_name, &[]);
                let log = block_state_hash_nbtx_props(trim_name, &[]);
                let path_blk = block_state_hash_nbtx_props(path_name, &[]);
                let glass = block_state_hash_nbtx_props("minecraft:glass", &[]);
                let farmland = block_state_hash_nbtx_props("minecraft:farmland", &[]);
                let wheat = block_state_hash_nbtx_props("minecraft:wheat", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                let bell = block_state_hash_nbtx_props("minecraft:bell", &[]);
                let composter = block_state_hash_nbtx_props("minecraft:composter", &[]);
                let lectern = block_state_hash_nbtx_props("minecraft:lectern", &[]);
                let blast_furnace = block_state_hash_nbtx_props("minecraft:blast_furnace", &[]);
                let anvil = block_state_hash_nbtx_props("minecraft:anvil", &[]);
                let base_y = terrain_ground_y(store, bx + 8, bz + 8, 63).clamp(58, 96);

                // Caminos de aldea y plaza central con campana
                for dz in 1..=14 {
                    store.set_block(bx + 7, base_y, bz + dz, path_blk);
                    store.set_block(bx + 8, base_y, bz + dz, path_blk);
                    store.set_block(bx + 7, base_y + 1, bz + dz, air);
                    store.set_block(bx + 8, base_y + 1, bz + dz, air);
                }
                for dx in 1..=14 {
                    store.set_block(bx + dx, base_y, bz + 7, path_blk);
                    store.set_block(bx + dx, base_y + 1, bz + 7, air);
                }
                let bell_pos = (bx + 8, base_y + 1, bz + 8);
                store.set_block(bell_pos.0, base_y, bell_pos.2, cobble);
                store.set_block(bell_pos.0, bell_pos.1, bell_pos.2, bell);
                out.village_bell = Some(bell_pos);

                // Casa 1 (Granjero): (bx+1..=bx+5, bz+1..=bz+5)
                for dx in 1..=5 {
                    for dz in 1..=5 {
                        store.set_block(bx + dx, base_y, bz + dz, cobble);
                        for dy in (base_y + 1)..=(base_y + 3) {
                            let is_wall = dx == 1 || dx == 5 || dz == 1 || dz == 5;
                            if is_wall {
                                let is_corner = (dx == 1 || dx == 5) && (dz == 1 || dz == 5);
                                let b = if is_corner {
                                    log
                                } else if dy == base_y + 2 && (dx == 3 || dz == 3) {
                                    glass
                                } else {
                                    planks
                                };
                                store.set_block(bx + dx, dy, bz + dz, b);
                            } else {
                                store.set_block(bx + dx, dy, bz + dz, air);
                            }
                        }
                        store.set_block(bx + dx, base_y + 4, bz + dz, planks);
                    }
                }
                store.set_block(bx + 3, base_y + 1, bz + 5, air);
                store.set_block(bx + 3, base_y + 2, bz + 5, air);
                let cpos1 = (bx + 2, base_y + 1, bz + 2);
                store.set_block(cpos1.0, cpos1.1, cpos1.2, chest);
                out.loot_chests.push((cpos1, loot_for_structure(kind)));

                // Parcela de cultivo + composter junto a Casa 1
                for dx in 10..=14 {
                    for dz in 1..=5 {
                        store.set_block(bx + dx, base_y, bz + dz, farmland);
                        store.set_block(bx + dx, base_y + 1, bz + dz, wheat);
                    }
                }
                let farm_ws = (bx + 9, base_y + 1, bz + 3);
                store.set_block(farm_ws.0, base_y, farm_ws.2, cobble);
                store.set_block(farm_ws.0, farm_ws.1, farm_ws.2, composter);

                // Casa 2 (Bibliotecario con lectern): (bx+1..=bx+5, bz+10..=bz+14)
                for dx in 1..=5 {
                    for dz in 10..=14 {
                        store.set_block(bx + dx, base_y, bz + dz, cobble);
                        for dy in (base_y + 1)..=(base_y + 3) {
                            let is_wall = dx == 1 || dx == 5 || dz == 10 || dz == 14;
                            if is_wall {
                                let is_corner = (dx == 1 || dx == 5) && (dz == 10 || dz == 14);
                                let b = if is_corner {
                                    log
                                } else if dy == base_y + 2 && (dx == 3 || dz == 12) {
                                    glass
                                } else {
                                    planks
                                };
                                store.set_block(bx + dx, dy, bz + dz, b);
                            } else {
                                store.set_block(bx + dx, dy, bz + dz, air);
                            }
                        }
                        store.set_block(bx + dx, base_y + 4, bz + dz, planks);
                    }
                }
                store.set_block(bx + 5, base_y + 1, bz + 12, air);
                store.set_block(bx + 5, base_y + 2, bz + 12, air);
                let lib_ws = (bx + 2, base_y + 1, bz + 12);
                store.set_block(lib_ws.0, lib_ws.1, lib_ws.2, lectern);

                // Herrería (Armero / Herrero con alto horno, yunque y cofre de herrería)
                for dx in 10..=14 {
                    for dz in 9..=14 {
                        store.set_block(bx + dx, base_y, bz + dz, cobble);
                        for dy in (base_y + 1)..=(base_y + 3) {
                            let is_wall = (dx == 14 || dz == 14) || (dx == 10 && dz >= 12);
                            store.set_block(
                                bx + dx,
                                dy,
                                bz + dz,
                                if is_wall { cobble } else { air },
                            );
                        }
                        store.set_block(bx + dx, base_y + 4, bz + dz, cobble);
                    }
                }
                let smith_ws = (bx + 13, base_y + 1, bz + 10);
                store.set_block(smith_ws.0, smith_ws.1, smith_ws.2, blast_furnace);
                store.set_block(bx + 13, base_y + 1, bz + 12, anvil);
                let cpos2 = (bx + 11, base_y + 1, bz + 13);
                store.set_block(cpos2.0, cpos2.1, cpos2.2, chest);
                out.loot_chests.push((
                    cpos2,
                    vec![
                        slot(ITEM_IRON_INGOT, 4),
                        slot(ITEM_IRON_PICKAXE, 1),
                        slot(ITEM_BREAD, 3),
                        slot(ITEM_EMERALD, 2),
                    ],
                ));

                // Aldeanos con profesión, Iron Golem guardián y gato de aldea
                let v1 = (bx as f32 + 9.5, (base_y + 1) as f32, bz as f32 + 6.5);
                let v2 = (bx as f32 + 6.5, (base_y + 1) as f32, bz as f32 + 12.5);
                let v3 = (bx as f32 + 9.5, (base_y + 1) as f32, bz as f32 + 10.5);
                out.villager_spawns.extend([v1, v2, v3]);
                out.villager_roles.push((v1, farm_ws, "farmer"));
                out.villager_roles.push((v2, lib_ws, "librarian"));
                out.villager_roles.push((v3, smith_ws, "armorer"));
                out.iron_golem_spawns
                    .push((bx as f32 + 7.5, (base_y + 1) as f32, bz as f32 + 8.5));
                out.cat_spawns
                    .push((bx as f32 + 4.5, (base_y + 1) as f32, bz as f32 + 8.5));
            }
            StructureKind::Temple => {
                let sandstone = block_state_hash_nbtx_props("minecraft:sandstone", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for layer in 0..=4 {
                    let y = 63 + layer;
                    for dx in (3 + layer)..=(12 - layer) {
                        for dz in (3 + layer)..=(12 - layer) {
                            let is_edge = dx == 3 + layer
                                || dx == 12 - layer
                                || dz == 3 + layer
                                || dz == 12 - layer;
                            let b = if layer == 0 || is_edge {
                                sandstone
                            } else {
                                air
                            };
                            store.set_block(bx + dx, y, bz + dz, b);
                        }
                    }
                }
                let cpos = (bx + 8, 64, bz + 8);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::Dungeon => {
                let cobble = block_state_hash_nbtx_props("minecraft:cobblestone", &[]);
                let mossy = block_state_hash_nbtx_props("minecraft:mossy_cobblestone", &[]);
                let spawner = block_state_hash_nbtx_props("minecraft:mob_spawner", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 4..=10 {
                    for dz in 4..=10 {
                        store.set_block(bx + dx, 35, bz + dz, mossy);
                        for dy in 36..=39 {
                            let wall = dx == 4 || dx == 10 || dz == 4 || dz == 10;
                            store.set_block(bx + dx, dy, bz + dz, if wall { cobble } else { air });
                        }
                        store.set_block(bx + dx, 40, bz + dz, cobble);
                    }
                }
                store.set_block(bx + 7, 36, bz + 7, spawner);
                let cpos = (bx + 5, 36, bz + 5);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::Stronghold => {
                let bricks = block_state_hash_nbtx_props("minecraft:stone_bricks", &[]);
                let frame = block_state_hash_nbtx_props("minecraft:end_portal_frame", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 3..=13 {
                    for dz in 3..=13 {
                        store.set_block(bx + dx, 39, bz + dz, bricks);
                        for dy in 40..=44 {
                            let wall = dx == 3 || dx == 13 || dz == 3 || dz == 13;
                            store.set_block(bx + dx, dy, bz + dz, if wall { bricks } else { air });
                        }
                        store.set_block(bx + dx, 45, bz + dz, bricks);
                    }
                }
                // Anillo 5x5 de 12 marcos end_portal_frame centrado en (bx+8, 40, bz+8)
                for (rx, rz) in end_portal_ring_offsets() {
                    let fx = bx + 8 + rx;
                    let fz = bz + 8 + rz;
                    store.set_block(fx, 40, fz, frame);
                    out.portal_frames.push((fx, 40, fz));
                }
                let cpos = (bx + 4, 40, bz + 4);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::Fortress => {
                let nbricks = block_state_hash_nbtx_props("minecraft:nether_bricks", &[]);
                let spawner = block_state_hash_nbtx_props("minecraft:mob_spawner", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 2..=13 {
                    for dz in 5..=10 {
                        store.set_block(bx + dx, 63, bz + dz, nbricks);
                        for dy in 64..=67 {
                            let fence_edge = dz == 5 || dz == 10;
                            store.set_block(
                                bx + dx,
                                dy,
                                bz + dz,
                                if fence_edge && dy == 64 { nbricks } else { air },
                            );
                        }
                    }
                }
                let sp = (bx + 8, 64, bz + 8);
                store.set_block(sp.0, sp.1, sp.2, spawner);
                out.blaze_spawners.push(sp);
                let cpos = (bx + 4, 64, bz + 7);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::Bastion => {
                let blackstone = block_state_hash_nbtx_props("minecraft:blackstone", &[]);
                let pblack = block_state_hash_nbtx_props("minecraft:polished_blackstone", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 3..=12 {
                    for dz in 3..=12 {
                        store.set_block(bx + dx, 63, bz + dz, blackstone);
                        for dy in 64..=69 {
                            let wall = dx == 3 || dx == 12 || dz == 3 || dz == 12;
                            store.set_block(bx + dx, dy, bz + dz, if wall { pblack } else { air });
                        }
                    }
                }
                let cpos = (bx + 8, 64, bz + 8);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::PillagerOutpost => {
                let cobble = block_state_hash_nbtx_props("minecraft:cobblestone", &[]);
                let planks = block_state_hash_nbtx_props("minecraft:dark_oak_planks", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 4..=10 {
                    for dz in 4..=10 {
                        store.set_block(bx + dx, 63, bz + dz, cobble);
                        for dy in 64..=71 {
                            let wall = dx == 4 || dx == 10 || dz == 4 || dz == 10;
                            store.set_block(bx + dx, dy, bz + dz, if wall { planks } else { air });
                        }
                    }
                }
                let cpos = (bx + 7, 72, bz + 7);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::OceanMonument => {
                let prismarine = block_state_hash_nbtx_props("minecraft:prismarine", &[]);
                let gold = block_state_hash_nbtx_props("minecraft:gold_block", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 3..=12 {
                    for dz in 3..=12 {
                        store.set_block(bx + dx, 48, bz + dz, prismarine);
                    }
                }
                store.set_block(bx + 7, 49, bz + 7, gold);
                let cpos = (bx + 8, 49, bz + 8);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::AncientCity => {
                let sculk = block_state_hash_nbtx_props("minecraft:sculk", &[]);
                let deepslate = block_state_hash_nbtx_props("minecraft:deepslate_bricks", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 3..=12 {
                    for dz in 3..=12 {
                        store.set_block(bx + dx, -50, bz + dz, deepslate);
                    }
                }
                store.set_block(bx + 6, -49, bz + 6, sculk);
                let cpos = (bx + 8, -49, bz + 8);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::WoodlandMansion => {
                let dark_oak = block_state_hash_nbtx_props("minecraft:dark_oak_planks", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 2..=13 {
                    for dz in 2..=13 {
                        store.set_block(bx + dx, 63, bz + dz, dark_oak);
                    }
                }
                let cpos = (bx + 7, 64, bz + 7);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::TrialChambers => {
                let tuff = block_state_hash_nbtx_props("minecraft:tuff_bricks", &[]);
                let copper = block_state_hash_nbtx_props("minecraft:copper_block", &[]);
                let spawner = block_state_hash_nbtx_props("minecraft:trial_spawner", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 3..=12 {
                    for dz in 3..=12 {
                        store.set_block(bx + dx, -20, bz + dz, tuff);
                    }
                }
                store.set_block(bx + 7, -19, bz + 7, spawner);
                store.set_block(bx + 6, -19, bz + 6, copper);
                let cpos = (bx + 9, -19, bz + 9);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::Shipwreck => {
                let planks = block_state_hash_nbtx_props("minecraft:oak_planks", &[]);
                let log = block_state_hash_nbtx_props("minecraft:oak_log", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 3..=11 {
                    for dz in 5..=9 {
                        store.set_block(bx + dx, 48, bz + dz, planks);
                    }
                }
                for dy in 49..=55 {
                    store.set_block(bx + 7, dy, bz + 7, log);
                }
                let cpos = (bx + 5, 49, bz + 7);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::OceanRuins => {
                let bricks = block_state_hash_nbtx_props("minecraft:stone_bricks", &[]);
                let lantern = block_state_hash_nbtx_props("minecraft:sea_lantern", &[]);
                let magma = block_state_hash_nbtx_props("minecraft:magma", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 5..=10 {
                    for dz in 5..=10 {
                        store.set_block(bx + dx, 48, bz + dz, bricks);
                    }
                }
                store.set_block(bx + 6, 49, bz + 6, magma);
                store.set_block(bx + 9, 49, bz + 9, lantern);
                let cpos = (bx + 7, 49, bz + 7);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::BuriedTreasure => {
                let sand = block_state_hash_nbtx_props("minecraft:sand", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                let cpos = (bx + 9, 58, bz + 9);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                store.set_block(cpos.0, 59, cpos.2, sand);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
        }
    }
    out
}

pub fn trial_spawner_mob_count(nearby_players: usize) -> usize {
    (2 + nearby_players.saturating_mul(2)).min(12)
}

#[derive(Debug, Default, Clone)]
pub struct TrialVault {
    pub unlocked_players: HashSet<String>,
}

impl TrialVault {
    pub fn open_with_key(&mut self, player: &str, has_trial_key: bool) -> Option<Vec<InvSlot>> {
        if !has_trial_key || self.unlocked_players.contains(player) {
            return None;
        }
        self.unlocked_players.insert(player.to_string());
        Some(loot_for_structure(StructureKind::TrialChambers))
    }
}

pub fn end_portal_ring_offsets() -> [(i32, i32); 12] {
    [
        (-1, -2),
        (0, -2),
        (1, -2),
        (-1, 2),
        (0, 2),
        (1, 2),
        (-2, -1),
        (-2, 0),
        (-2, 1),
        (2, -1),
        (2, 0),
        (2, 1),
    ]
}

/// Activa el portal 3×3 al End si los 12 marcos del anillo alrededor de un centro candidato tienen Ojo de Ender.
pub fn try_activate_end_portal(
    store: &mut ChunkStore,
    frame_x: i32,
    frame_y: i32,
    frame_z: i32,
    eye_frames: &HashSet<(i32, i32, i32)>,
) -> Vec<(i32, i32, i32)> {
    let frame_id = block_state_hash_nbtx_props("minecraft:end_portal_frame", &[]);
    let end_portal_id = block_state_hash_nbtx_props("minecraft:end_portal", &[]);

    for &(ox, oz) in &end_portal_ring_offsets() {
        let cx = frame_x - ox;
        let cz = frame_z - oz;
        let all_ready = end_portal_ring_offsets().iter().all(|&(dx, dz)| {
            let p = (cx + dx, frame_y, cz + dz);
            eye_frames.contains(&p) && store.get_block(p.0, p.1, p.2) == frame_id
        });
        if all_ready {
            let mut lit = Vec::with_capacity(9);
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let px = cx + dx;
                    let pz = cz + dz;
                    store.set_block(px, frame_y, pz, end_portal_id);
                    lit.push((px, frame_y, pz));
                }
            }
            return lit;
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_and_generates_stronghold_village_bastion_and_end_portal() {
        let seed = 20260401i64;
        let village = locate_nearest_structure(seed, StructureKind::Village, 0, 0);
        let stronghold = locate_nearest_structure(seed, StructureKind::Stronghold, 0, 0);
        let bastion = locate_nearest_structure(seed, StructureKind::Bastion, 0, 0);
        assert_eq!(village.kind, StructureKind::Village);
        assert_eq!(stronghold.kind, StructureKind::Stronghold);
        assert_eq!(bastion.kind, StructureKind::Bastion);

        // Generación de Aldea
        let mut ow = ChunkStore::flat_for_test(0, 1, 2);
        let v_gen = generate_structure_for_chunk(
            seed,
            DimensionId::Overworld,
            village.chunk_x,
            village.chunk_z,
            &mut ow,
        );
        assert!(!v_gen.loot_chests.is_empty());
        assert!(v_gen.villager_spawns.len() >= 3);
        assert_eq!(v_gen.villager_roles.len(), 3);
        assert!(!v_gen.iron_golem_spawns.is_empty());
        assert!(!v_gen.cat_spawns.is_empty());
        assert!(v_gen.village_bell.is_some());

        // Generación de Stronghold + activación de Portal al End con 12 ojos
        let s_gen = generate_structure_for_chunk(
            seed,
            DimensionId::Overworld,
            stronghold.chunk_x,
            stronghold.chunk_z,
            &mut ow,
        );
        assert_eq!(s_gen.portal_frames.len(), 12);
        let mut eyes = HashSet::new();
        for &p in &s_gen.portal_frames[..11] {
            eyes.insert(p);
        }
        let last = s_gen.portal_frames[11];
        assert!(try_activate_end_portal(&mut ow, last.0, last.1, last.2, &eyes).is_empty());
        eyes.insert(last);
        let lit = try_activate_end_portal(&mut ow, last.0, last.1, last.2, &eyes);
        assert_eq!(lit.len(), 9);

        // Bastión en Nether con Netherite Upgrade Template
        let mut ne = ChunkStore::flat_for_test(0, 1, 2);
        let b_gen = generate_structure_for_chunk(
            seed,
            DimensionId::Nether,
            bastion.chunk_x,
            bastion.chunk_z,
            &mut ne,
        );
        assert!(!b_gen.loot_chests.is_empty());
        assert!(b_gen.loot_chests.iter().any(|(_, items)| items
            .iter()
            .any(|s| s.network_id == ITEM_NETHERITE_UPGRADE_TEMPLATE)));
    }

    #[test]
    fn minor_structures_trial_chambers_monument_and_ancient_city_work() {
        let seed = 20260401i64;
        let mut ow = ChunkStore::flat_for_test(0, 1, 2);

        for kind in [
            StructureKind::PillagerOutpost,
            StructureKind::OceanMonument,
            StructureKind::AncientCity,
            StructureKind::WoodlandMansion,
            StructureKind::TrialChambers,
            StructureKind::Shipwreck,
            StructureKind::OceanRuins,
            StructureKind::BuriedTreasure,
        ] {
            let p = locate_nearest_structure(seed, kind, 0, 0);
            let gen = generate_structure_for_chunk(
                seed,
                DimensionId::Overworld,
                p.chunk_x,
                p.chunk_z,
                &mut ow,
            );
            assert!(!gen.loot_chests.is_empty(), "falta botín en {:?}", kind);
        }

        let treasure = locate_nearest_structure(seed, StructureKind::BuriedTreasure, 0, 0);
        let tgen = generate_structure_for_chunk(
            seed,
            DimensionId::Overworld,
            treasure.chunk_x,
            treasure.chunk_z,
            &mut ow,
        );
        assert!(tgen.loot_chests[0]
            .1
            .iter()
            .any(|s| s.network_id == ITEM_HEART_OF_THE_SEA));

        assert_eq!(trial_spawner_mob_count(1), 4);
        assert_eq!(trial_spawner_mob_count(3), 8);
        assert_eq!(trial_spawner_mob_count(10), 12);

        let mut vault = TrialVault::default();
        assert!(vault.open_with_key("Steve", false).is_none());
        assert!(vault.open_with_key("Steve", true).is_some());
        assert!(vault.open_with_key("Steve", true).is_none());
    }
}
