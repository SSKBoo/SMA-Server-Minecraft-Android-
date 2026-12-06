use crate::dimensions::DimensionId;
use crate::inventory::InvSlot;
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
    Shipwreck,
    OceanRuin,
    BuriedTreasure,
    AncientCity,
    WoodlandMansion,
    TrialChambers,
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
            "shipwreck" | "naufragio" => Some(Self::Shipwreck),
            "ocean_ruin" | "ruins" => Some(Self::OceanRuin),
            "buried_treasure" | "treasure" => Some(Self::BuriedTreasure),
            "ancient_city" => Some(Self::AncientCity),
            "woodland_mansion" | "mansion" => Some(Self::WoodlandMansion),
            "trial_chambers" => Some(Self::TrialChambers),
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
            | Self::Shipwreck
            | Self::OceanRuin
            | Self::BuriedTreasure
            | Self::AncientCity
            | Self::WoodlandMansion
            | Self::TrialChambers => DimensionId::Overworld,
            Self::Fortress | Self::Bastion => DimensionId::Nether,
        }
    }

    pub fn region_size_chunks(self) -> i32 {
        match self {
            Self::Dungeon | Self::BuriedTreasure => 8,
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
            Self::OceanRuin => 0x4f43_4541_4e52_550d,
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
        StructureKind::OceanMonument => 48,
        StructureKind::Shipwreck => 56,
        StructureKind::OceanRuin => 52,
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
    pub iron_golem_spawns: Vec<(f32, f32, f32)>,
    pub cat_spawns: Vec<(f32, f32, f32)>,
    pub mob_spawns: Vec<(&'static str, f32, f32, f32)>,
    pub blaze_spawners: Vec<(i32, i32, i32)>,
    pub portal_frames: Vec<(i32, i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VillageStyle {
    Plains,
    Desert,
    Taiga,
    Savanna,
    Snowy,
}

impl VillageStyle {
    pub fn from_biome(b: crate::world::Biome) -> Self {
        match b {
            crate::world::Biome::Desert | crate::world::Biome::Badlands => Self::Desert,
            crate::world::Biome::Taiga => Self::Taiga,
            crate::world::Biome::Savanna => Self::Savanna,
            crate::world::Biome::SnowyPlains | crate::world::Biome::FrozenOcean => Self::Snowy,
            _ => Self::Plains,
        }
    }
}

fn terrain_surface_y(store: &ChunkStore, x: i32, z: i32) -> i32 {
    for y in (40..=96).rev() {
        if store.is_solid(x, y, z) {
            return y;
        }
    }
    63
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

pub fn loot_for_structure_seeded(
    seed: i64,
    kind: StructureKind,
    cpos: (i32, i32, i32),
) -> Vec<InvSlot> {
    use crate::item_catalog::*;
    let mut h = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (cpos.0 as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (cpos.1 as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB)
        ^ (cpos.2 as i64 as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    h ^= h >> 29;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);

    match kind {
        StructureKind::AncientCity => {
            let mut swift_book = slot(ITEM_ENCHANTED_BOOK, 1);
            swift_book.enchants[0] = Some(crate::enchanting::Enchantment {
                id: crate::enchanting::EnchantId::Unbreaking,
                level: 3,
            });
            let trim = if (h & 1) == 0 {
                ITEM_TRIM_WARD
            } else {
                ITEM_TRIM_SILENCE
            };
            vec![
                slot(ITEM_ECHO_SHARD, 1 + ((h % 3) as u16)),
                slot(ITEM_DISC_FRAGMENT_5, 1 + (((h >> 4) % 3) as u16)),
                swift_book,
                slot(ITEM_ENCHANTED_GOLDEN_APPLE, 1),
                slot(trim, 1),
            ]
        }
        StructureKind::TrialChambers => {
            let trim = if (h & 1) == 0 {
                ITEM_TRIM_FLOW
            } else {
                ITEM_TRIM_BOLT
            };
            let mut items = vec![
                slot(ITEM_WIND_CHARGE, 4 + ((h % 9) as u16)),
                slot(ITEM_BREEZE_ROD, 2 + (((h >> 4) % 3) as u16)),
                slot(ITEM_OMINOUS_BOTTLE, 1 + (((h >> 8) % 2) as u16)),
                slot(trim, 1),
            ];
            if (h >> 12).is_multiple_of(10) {
                items.push(slot(ITEM_HEAVY_CORE, 1));
            }
            items
        }
        StructureKind::WoodlandMansion => vec![
            slot(ITEM_TOTEM_OF_UNDYING, 1),
            slot(ITEM_DIAMOND_HOE, 1),
            slot(ITEM_ENCHANTED_BOOK, 1),
            slot(ITEM_EMERALD, 6),
        ],
        StructureKind::OceanMonument => vec![
            slot(ITEM_WET_SPONGE, 2 + ((h % 4) as u16)),
            slot(ITEM_GOLD_BLOCK, 1 + (((h >> 4) % 2) as u16)),
            slot(ITEM_PRISMARINE_SHARD, 8),
            slot(ITEM_PRISMARINE_CRYSTALS, 4),
        ],
        _ => loot_for_structure(kind),
    }
}

pub fn loot_for_structure(kind: StructureKind) -> Vec<InvSlot> {
    match kind {
        StructureKind::Village => vec![slot(297, 4), slot(388, 2), slot(305, 3)], // bread, emerald, iron_ingot
        StructureKind::Temple => vec![slot(306, 2), slot(266, 6), slot(388, 3)], // diamond, gold_ingot, emerald
        StructureKind::Dungeon => vec![slot(305, 5), slot(297, 3), slot(331, 6)], // iron, bread, redstone
        StructureKind::Stronghold => vec![slot(381, 2), slot(306, 2), slot(368, 3)], // eye_of_ender, diamond, ender_pearl
        StructureKind::Fortress => vec![slot(369, 2), slot(266, 5), slot(372, 6)], // blaze_rod, gold, nether_wart
        StructureKind::Bastion => vec![slot(741, 1), slot(742, 1), slot(266, 8)], // netherite_upgrade_template, netherite_ingot, gold
        StructureKind::PillagerOutpost => vec![slot(471, 1), slot(388, 3), slot(305, 4)], // crossbow, emerald, iron
        StructureKind::OceanMonument => vec![slot(409, 8), slot(410, 4), slot(266, 8)], // prismarine, crystals, gold
        StructureKind::Shipwreck => vec![slot(388, 5), slot(305, 8), slot(266, 4)], // emerald, iron, gold
        StructureKind::OceanRuin => vec![slot(388, 3), slot(296, 6), slot(305, 4)], // emerald, wheat, iron
        StructureKind::BuriedTreasure => vec![slot(306, 2), slot(266, 8), slot(388, 6)], // diamond, gold, emerald
        StructureKind::AncientCity => vec![slot(306, 3), slot(403, 1), slot(388, 5)], // diamond, enchanted_book, emerald
        StructureKind::WoodlandMansion => vec![slot(449, 1), slot(306, 2), slot(388, 6)], // totem, diamond, emerald
        StructureKind::TrialChambers => vec![slot(760, 2), slot(306, 2), slot(388, 4)], // breeze_rod, diamond, emerald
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
            StructureKind::Shipwreck,
            StructureKind::OceanRuin,
            StructureKind::BuriedTreasure,
            StructureKind::AncientCity,
            StructureKind::WoodlandMansion,
            StructureKind::TrialChambers,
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
                let biome = crate::world::OverworldGenerator::biome_at_seed(seed, bx + 8, bz + 8);
                let style = VillageStyle::from_biome(biome);
                let (wall_name, log_name, floor_name, path_name) = match style {
                    VillageStyle::Desert => (
                        "minecraft:sandstone",
                        "minecraft:sandstone",
                        "minecraft:sandstone",
                        "minecraft:sandstone",
                    ),
                    VillageStyle::Taiga => (
                        "minecraft:spruce_planks",
                        "minecraft:spruce_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                    VillageStyle::Savanna => (
                        "minecraft:acacia_planks",
                        "minecraft:acacia_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                    VillageStyle::Snowy => (
                        "minecraft:spruce_planks",
                        "minecraft:spruce_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                    VillageStyle::Plains => (
                        "minecraft:oak_planks",
                        "minecraft:oak_log",
                        "minecraft:cobblestone",
                        "minecraft:dirt_path",
                    ),
                };
                let floor = block_state_hash_nbtx_props(floor_name, &[]);
                let planks = block_state_hash_nbtx_props(wall_name, &[]);
                let log = block_state_hash_nbtx_props(log_name, &[]);
                let path_blk = block_state_hash_nbtx_props(path_name, &[]);
                let glass = block_state_hash_nbtx_props("minecraft:glass", &[]);
                let farmland = block_state_hash_nbtx_props("minecraft:farmland", &[]);
                let wheat = block_state_hash_nbtx_props("minecraft:wheat", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                let bell = block_state_hash_nbtx_props("minecraft:bell", &[]);
                let furnace = block_state_hash_nbtx_props("minecraft:furnace", &[]);

                // Casa 1 (residencial) adaptada al terreno
                let h1_y = terrain_surface_y(store, bx + 4, bz + 4);
                for dx in 1..=5 {
                    for dz in 1..=5 {
                        store.set_block(bx + dx, h1_y, bz + dz, floor);
                        for dy in (h1_y + 1)..=(h1_y + 3) {
                            let is_wall = dx == 1 || dx == 5 || dz == 1 || dz == 5;
                            if is_wall {
                                let is_corner = (dx == 1 || dx == 5) && (dz == 1 || dz == 5);
                                let b = if is_corner {
                                    log
                                } else if dy == h1_y + 2 && (dx == 3 || dz == 3) {
                                    glass
                                } else {
                                    planks
                                };
                                store.set_block(bx + dx, dy, bz + dz, b);
                            } else {
                                store.set_block(bx + dx, dy, bz + dz, air);
                            }
                        }
                        store.set_block(bx + dx, h1_y + 4, bz + dz, planks);
                    }
                }
                store.set_block(bx + 3, h1_y + 1, bz + 5, air);
                store.set_block(bx + 3, h1_y + 2, bz + 5, air);

                // Casa 2 (herrería / taller)
                let h2_y = terrain_surface_y(store, bx + 11, bz + 3);
                for dx in 9..=13 {
                    for dz in 1..=5 {
                        store.set_block(bx + dx, h2_y, bz + dz, floor);
                        for dy in (h2_y + 1)..=(h2_y + 3) {
                            let is_wall = dx == 9 || dx == 13 || dz == 1 || dz == 5;
                            store.set_block(
                                bx + dx,
                                dy,
                                bz + dz,
                                if is_wall { planks } else { air },
                            );
                        }
                        store.set_block(bx + dx, h2_y + 4, bz + dz, floor);
                    }
                }
                store.set_block(bx + 11, h2_y + 1, bz + 5, air);
                store.set_block(bx + 11, h2_y + 2, bz + 5, air);
                store.set_block(bx + 10, h2_y + 1, bz + 2, furnace);
                let cpos = (bx + 12, h2_y + 1, bz + 2);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));

                // Plaza central con campana + caminos dirt_path
                let plaza_y = terrain_surface_y(store, bx + 7, bz + 8);
                for dx in 3..=12 {
                    store.set_block(bx + dx, plaza_y, bz + 7, path_blk);
                    store.set_block(bx + dx, plaza_y, bz + 8, path_blk);
                }
                store.set_block(bx + 7, plaza_y + 1, bz + 8, bell);

                // Cultivo comunal
                let farm_y = terrain_surface_y(store, bx + 10, bz + 12);
                for dx in 8..=12 {
                    for dz in 10..=13 {
                        store.set_block(bx + dx, farm_y, bz + dz, farmland);
                        store.set_block(bx + dx, farm_y + 1, bz + dz, wheat);
                    }
                }

                out.villager_spawns
                    .push((bx as f32 + 4.5, (plaza_y + 1) as f32, bz as f32 + 8.5));
                out.villager_spawns
                    .push((bx as f32 + 10.5, (plaza_y + 1) as f32, bz as f32 + 8.5));
                out.iron_golem_spawns.push((
                    bx as f32 + 7.5,
                    (plaza_y + 1) as f32,
                    bz as f32 + 7.5,
                ));
                out.cat_spawns
                    .push((bx as f32 + 3.5, (h1_y + 1) as f32, bz as f32 + 6.5));
                out.cat_spawns
                    .push((bx as f32 + 9.5, (h2_y + 1) as f32, bz as f32 + 6.5));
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
                let sponge = block_state_hash_nbtx_props("minecraft:sponge", &[]);
                let wet_sponge = block_state_hash_nbtx_props("minecraft:wet_sponge", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 3..=12 {
                    for dz in 3..=12 {
                        store.set_block(bx + dx, 48, bz + dz, prismarine);
                    }
                }
                store.set_block(bx + 7, 49, bz + 7, gold);
                store.set_block(bx + 5, 49, bz + 5, sponge);
                store.set_block(bx + 6, 49, bz + 5, wet_sponge);
                let cpos = (bx + 8, 49, bz + 8);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests
                    .push((cpos, loot_for_structure_seeded(seed, kind, cpos)));
                out.mob_spawns.push((
                    "minecraft:elder_guardian",
                    bx as f32 + 7.5,
                    50.0,
                    bz as f32 + 7.5,
                ));
            }
            StructureKind::Shipwreck => {
                let planks = block_state_hash_nbtx_props("minecraft:oak_planks", &[]);
                let log = block_state_hash_nbtx_props("minecraft:spruce_log", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 4..=11 {
                    for dz in 5..=9 {
                        store.set_block(bx + dx, 55, bz + dz, planks);
                    }
                }
                for dy in 56..=60 {
                    store.set_block(bx + 7, dy, bz + 7, log);
                }
                let cpos = (bx + 8, 56, bz + 7);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::OceanRuin => {
                let stone_bricks = block_state_hash_nbtx_props("minecraft:stone_bricks", &[]);
                let lantern = block_state_hash_nbtx_props("minecraft:sea_lantern", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                for dx in 5..=10 {
                    for dz in 5..=10 {
                        store.set_block(bx + dx, 51, bz + dz, stone_bricks);
                    }
                }
                store.set_block(bx + 5, 52, bz + 5, lantern);
                let cpos = (bx + 7, 52, bz + 7);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                out.loot_chests.push((cpos, loot_for_structure(kind)));
            }
            StructureKind::BuriedTreasure => {
                let sand = block_state_hash_nbtx_props("minecraft:sand", &[]);
                let chest = block_state_hash_nbtx_props("minecraft:chest", &[]);
                let cpos = (bx + 8, 58, bz + 8);
                store.set_block(cpos.0, cpos.1, cpos.2, chest);
                store.set_block(cpos.0, cpos.1 + 1, cpos.2, sand);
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
                out.loot_chests
                    .push((cpos, loot_for_structure_seeded(seed, kind, cpos)));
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
                out.loot_chests
                    .push((cpos, loot_for_structure_seeded(seed, kind, cpos)));
                out.mob_spawns
                    .push(("minecraft:allay", bx as f32 + 5.5, 64.0, bz as f32 + 5.5));
                out.mob_spawns.push((
                    "minecraft:vindicator",
                    bx as f32 + 9.5,
                    64.0,
                    bz as f32 + 9.5,
                ));
                out.mob_spawns
                    .push(("minecraft:evoker", bx as f32 + 11.5, 64.0, bz as f32 + 7.5));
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
                out.loot_chests
                    .push((cpos, loot_for_structure_seeded(seed, kind, cpos)));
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
        assert!(v_gen.villager_spawns.len() >= 2);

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

        // Bastión en Nether con Netherite Upgrade Template (741)
        let mut ne = ChunkStore::flat_for_test(0, 1, 2);
        let b_gen = generate_structure_for_chunk(
            seed,
            DimensionId::Nether,
            bastion.chunk_x,
            bastion.chunk_z,
            &mut ne,
        );
        assert!(!b_gen.loot_chests.is_empty());
        assert!(b_gen
            .loot_chests
            .iter()
            .any(|(_, items)| items.iter().any(|s| s.network_id == 741)));
    }

    #[test]
    fn minor_structures_trial_chambers_monument_and_ancient_city_work() {
        let seed = 20260401i64;
        let mut ow = ChunkStore::flat_for_test(0, 1, 2);

        for kind in [
            StructureKind::PillagerOutpost,
            StructureKind::OceanMonument,
            StructureKind::Shipwreck,
            StructureKind::OceanRuin,
            StructureKind::BuriedTreasure,
            StructureKind::AncientCity,
            StructureKind::WoodlandMansion,
            StructureKind::TrialChambers,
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

        assert_eq!(trial_spawner_mob_count(1), 4);
        assert_eq!(trial_spawner_mob_count(3), 8);
        assert_eq!(trial_spawner_mob_count(10), 12);

        let mut vault = TrialVault::default();
        assert!(vault.open_with_key("Steve", false).is_none());
        assert!(vault.open_with_key("Steve", true).is_some());
        assert!(vault.open_with_key("Steve", true).is_none());
    }

    #[test]
    fn marine_structures_shipwreck_ruin_and_treasure_locate_and_generate() {
        for kind in [
            StructureKind::Shipwreck,
            StructureKind::OceanRuin,
            StructureKind::BuriedTreasure,
            StructureKind::OceanMonument,
        ] {
            let p = locate_nearest_structure(999, kind, 0, 0);
            assert_eq!(p.kind, kind);
            let mut store = ChunkStore::flat_for_test(0, 1, 2);
            let gen = generate_structure_for_chunk(
                999,
                DimensionId::Overworld,
                p.chunk_x,
                p.chunk_z,
                &mut store,
            );
            assert!(!gen.loot_chests.is_empty());
        }
    }

    #[test]
    fn biome_villages_generate_bell_plaza_blacksmith_and_spawns() {
        let p = locate_nearest_structure(2026, StructureKind::Village, 0, 0);
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let gen = generate_structure_for_chunk(
            2026,
            DimensionId::Overworld,
            p.chunk_x,
            p.chunk_z,
            &mut store,
        );
        assert!(gen.villager_spawns.len() >= 2);
        assert!(!gen.iron_golem_spawns.is_empty());
        assert!(!gen.cat_spawns.is_empty());
        assert!(!gen.loot_chests.is_empty());
    }

    #[test]
    fn major_structures_seeded_loot_tables_and_spawns_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        for (kind, expected_item) in [
            (
                StructureKind::AncientCity,
                crate::item_catalog::ITEM_ECHO_SHARD,
            ),
            (
                StructureKind::TrialChambers,
                crate::item_catalog::ITEM_WIND_CHARGE,
            ),
            (
                StructureKind::WoodlandMansion,
                crate::item_catalog::ITEM_TOTEM_OF_UNDYING,
            ),
            (
                StructureKind::OceanMonument,
                crate::item_catalog::ITEM_WET_SPONGE,
            ),
        ] {
            let loc = locate_nearest_structure(4242, kind, 0, 0);
            let gen = generate_structure_for_chunk(
                4242,
                DimensionId::Overworld,
                loc.chunk_x,
                loc.chunk_z,
                &mut store,
            );
            assert!(!gen.loot_chests.is_empty(), "{:?} debe generar cofre", kind);
            assert!(
                gen.loot_chests
                    .iter()
                    .any(|(_, items)| items.iter().any(|s| s.network_id == expected_item)),
                "{:?} debe contener item {}",
                kind,
                expected_item
            );
            if matches!(
                kind,
                StructureKind::WoodlandMansion | StructureKind::OceanMonument
            ) {
                assert!(!gen.mob_spawns.is_empty(), "{:?} debe spawnear mobs", kind);
            }
        }
    }
}
