use std::collections::{HashMap, HashSet};

/// Generador de terreno base para consultas deterministas en `ChunkStore`.
pub trait WorldGenerator: Send + Sync {
    /// Devuelve el `block_runtime_id` base en `(x, y, z)` cuando no existe override.
    fn base_block(&self, x: i32, y: i32, z: i32) -> u32;

    /// Devuelve el bioma de la columna `(x, z)` para serializar secciones de bioma por columna.
    fn biome_at_col(&self, _x: i32, _z: i32) -> Biome {
        Biome::Plains
    }

    /// Devuelve agua base en capa 1 para flora marina waterlogged (`y <= 62`) sin ocupar RAM en overrides.
    fn base_liquid_layer1(&self, _x: i32, _y: i32, _z: i32) -> Option<u32> {
        None
    }
}

/// Generador plano de spawn compatible con `build_spawn_chunk_payload_nbtx`:
/// piedra en `y = -64..=62`, superficie (`dirt`) en `y = 63` y aire fuera de ese rango.
#[derive(Debug, Clone, Copy)]
pub struct FlatSpawnGenerator {
    pub air_id: u32,
    pub stone_id: u32,
    pub surface_id: u32,
}

impl FlatSpawnGenerator {
    pub const MIN_Y: i32 = -64;
    pub const SURFACE_Y: i32 = 63;

    pub fn new(air_id: u32, stone_id: u32, surface_id: u32) -> Self {
        Self {
            air_id,
            stone_id,
            surface_id,
        }
    }
}

impl WorldGenerator for FlatSpawnGenerator {
    fn base_block(&self, _x: i32, y: i32, _z: i32) -> u32 {
        if !(Self::MIN_Y..=Self::SURFACE_Y).contains(&y) {
            self.air_id
        } else if y == Self::SURFACE_Y {
            self.surface_id
        } else {
            self.stone_id
        }
    }
}

/// Generador Overworld determinista por semilla (terreno ondulado, bedrock en `-64`, 13 biomas multi-ruido, cuevas 3D, árboles y vetas de minerales).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Biome {
    Plains,
    Forest,
    BirchForest,
    DarkForest,
    Taiga,
    SnowyPlains,
    Desert,
    Savanna,
    Jungle,
    Swamp,
    Badlands,
    Mountains,
    Ocean,
    // Ola 31 · Sub-biomas oceánicos
    WarmOcean,
    LukewarmOcean,
    DeepOcean,
    ColdOcean,
    FrozenOcean,
    // Ola 32 · Superficie y cuevas 1.21+
    CherryGrove,
    MangroveSwamp,
    PaleGarden,
    MushroomFields,
    LushCaves,
    DripstoneCaves,
    DeepDark,
}

impl Biome {
    /// ID numérico de bioma Bedrock Edition para serialización de secciones de bioma en chunks.
    pub fn bedrock_biome_id(self) -> i32 {
        match self {
            Biome::Ocean => 0,
            Biome::Plains => 1,
            Biome::Desert => 2,
            Biome::Mountains => 3,
            Biome::Forest => 4,
            Biome::Taiga => 5,
            Biome::Swamp => 6,
            Biome::FrozenOcean => 10,
            Biome::SnowyPlains => 12,
            Biome::MushroomFields => 14,
            Biome::Jungle => 21,
            Biome::DeepOcean => 24,
            Biome::BirchForest => 27,
            Biome::DarkForest => 29,
            Biome::Savanna => 35,
            Biome::Badlands => 37,
            Biome::WarmOcean => 40,
            Biome::LukewarmOcean => 42,
            Biome::ColdOcean => 44,
            Biome::LushCaves => 187,
            Biome::DripstoneCaves => 188,
            Biome::DeepDark => 189,
            Biome::MangroveSwamp => 191,
            Biome::CherryGrove => 192,
            Biome::PaleGarden => 193,
        }
    }

    pub fn is_ocean(self) -> bool {
        matches!(
            self,
            Biome::Ocean
                | Biome::WarmOcean
                | Biome::LukewarmOcean
                | Biome::DeepOcean
                | Biome::ColdOcean
                | Biome::FrozenOcean
        )
    }
}

/// Paleta extendida de `block_runtime_id` para Olas 31 y 32 (océanos, biomas 1.21.4, cuevas y deepslate).
#[derive(Debug, Clone, Default)]
pub struct BiomeBlockPalette {
    // Ola 31 · Mar
    pub kelp_id: u32,
    pub seagrass_id: u32,
    pub sea_pickle_id: u32,
    pub tube_coral_id: u32,
    pub brain_coral_id: u32,
    pub bubble_coral_id: u32,
    pub fire_coral_id: u32,
    pub horn_coral_id: u32,
    pub sponge_id: u32,
    pub packed_ice_id: u32,
    pub blue_ice_id: u32,
    pub gravel_id: u32,
    // Ola 32 · Deepslate y todas las menas
    pub deepslate_id: u32,
    pub copper_ore_id: u32,
    pub gold_ore_id: u32,
    pub diamond_ore_id: u32,
    pub emerald_ore_id: u32,
    pub lapis_ore_id: u32,
    pub deepslate_coal_ore_id: u32,
    pub deepslate_iron_ore_id: u32,
    pub deepslate_gold_ore_id: u32,
    pub deepslate_diamond_ore_id: u32,
    pub deepslate_emerald_ore_id: u32,
    pub deepslate_lapis_ore_id: u32,
    pub deepslate_redstone_ore_id: u32,
    pub deepslate_copper_ore_id: u32,
    // Ola 32 · Árboles y flora por bioma
    pub spruce_log_id: u32,
    pub spruce_leaves_id: u32,
    pub birch_log_id: u32,
    pub birch_leaves_id: u32,
    pub dark_oak_log_id: u32,
    pub dark_oak_leaves_id: u32,
    pub acacia_log_id: u32,
    pub acacia_leaves_id: u32,
    pub jungle_log_id: u32,
    pub jungle_leaves_id: u32,
    pub cherry_log_id: u32,
    pub cherry_leaves_id: u32,
    pub pink_petals_id: u32,
    pub mangrove_log_id: u32,
    pub mangrove_leaves_id: u32,
    pub mangrove_roots_id: u32,
    pub mud_id: u32,
    pub pale_oak_log_id: u32,
    pub pale_oak_leaves_id: u32,
    pub creaking_heart_id: u32,
    pub open_eyeblossom_id: u32,
    pub closed_eyeblossom_id: u32,
    pub mycelium_id: u32,
    pub red_mushroom_id: u32,
    pub brown_mushroom_id: u32,
    pub snow_id: u32,
    // Ola 32 · Cuevas Lush / Dripstone / Deep Dark
    pub moss_block_id: u32,
    pub azalea_id: u32,
    pub flowering_azalea_id: u32,
    pub glow_lichen_id: u32,
    pub spore_blossom_id: u32,
    pub dripstone_block_id: u32,
    pub pointed_dripstone_id: u32,
    pub sculk_id: u32,
    pub sculk_vein_id: u32,
    pub sculk_sensor_id: u32,
    pub sculk_catalyst_id: u32,
    pub sculk_shrieker_id: u32,
}

pub struct OverworldGenerator {
    pub seed: i64,
    pub air_id: u32,
    pub bedrock_id: u32,
    pub stone_id: u32,
    pub surface_id: u32,
    pub oak_log_id: u32,
    pub oak_leaves_id: u32,
    pub coal_ore_id: u32,
    pub iron_ore_id: u32,
    pub redstone_ore_id: u32,
    pub sand_id: u32,
    pub sandstone_id: u32,
    pub water_id: u32,
    pub palette: BiomeBlockPalette,
}

impl OverworldGenerator {
    pub fn new(seed: i64, air_id: u32, bedrock_id: u32, stone_id: u32, surface_id: u32) -> Self {
        Self {
            seed,
            air_id,
            bedrock_id,
            stone_id,
            surface_id,
            oak_log_id: 0,
            oak_leaves_id: 0,
            coal_ore_id: 0,
            iron_ore_id: 0,
            redstone_ore_id: 0,
            sand_id: 0,
            sandstone_id: 0,
            water_id: 0,
            palette: BiomeBlockPalette::default(),
        }
    }

    pub fn with_survival_blocks(
        mut self,
        oak_log_id: u32,
        oak_leaves_id: u32,
        coal_ore_id: u32,
        iron_ore_id: u32,
        redstone_ore_id: u32,
    ) -> Self {
        self.oak_log_id = oak_log_id;
        self.oak_leaves_id = oak_leaves_id;
        self.coal_ore_id = coal_ore_id;
        self.iron_ore_id = iron_ore_id;
        self.redstone_ore_id = redstone_ore_id;
        self
    }

    pub fn with_biome_blocks(mut self, sand_id: u32, sandstone_id: u32, water_id: u32) -> Self {
        self.sand_id = sand_id;
        self.sandstone_id = sandstone_id;
        self.water_id = water_id;
        self
    }

    pub fn with_biome_palette(mut self, palette: BiomeBlockPalette) -> Self {
        self.palette = palette;
        self
    }

    fn hash_2d_u64(seed: i64, x: i32, z: i32) -> u64 {
        let mut h = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (x as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ (z as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 30;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 27;
        h
    }

    fn hash_3d_u64(seed: i64, x: i32, y: i32, z: i32) -> u64 {
        let mut h =
            Self::hash_2d_u64(seed, x, z) ^ (y as i64 as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        h ^= h >> 29;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 31;
        h
    }

    fn hash_2d(seed: i64, x: i32, z: i32) -> f32 {
        let h = Self::hash_2d_u64(seed, x, z);
        ((h & 0xFFFF) as f32) / 65535.0
    }

    fn smooth_noise_scaled(seed: i64, x: i32, z: i32, scale: f32) -> f32 {
        let fx = (x as f32) / scale;
        let fz = (z as f32) / scale;
        let x0 = fx.floor() as i32;
        let z0 = fz.floor() as i32;
        let tx = fx - x0 as f32;
        let tz = fz - z0 as f32;
        let u = tx * tx * (3.0 - 2.0 * tx);
        let v = tz * tz * (3.0 - 2.0 * tz);

        let a = Self::hash_2d(seed, x0, z0);
        let b = Self::hash_2d(seed, x0 + 1, z0);
        let c = Self::hash_2d(seed, x0, z0 + 1);
        let d = Self::hash_2d(seed, x0 + 1, z0 + 1);
        let ab = a + u * (b - a);
        let cd = c + u * (d - c);
        ab + v * (cd - ab)
    }

    fn smooth_noise(&self, x: i32, z: i32) -> f32 {
        Self::smooth_noise_scaled(self.seed, x, z, 16.0)
    }

    /// Clasifica una columna por temperatura, humedad y continentalidad multi-ruido determinísticas,
    /// incluyendo sub-biomas oceánicos (Ola 31) y Cherry/Mangrove/PaleGarden/MushroomFields (Ola 32).
    pub fn biome_at_seed(seed: i64, x: i32, z: i32) -> Biome {
        if (-16..=16).contains(&x) && (-16..=16).contains(&z) {
            return Biome::Plains;
        }
        let cont = Self::smooth_noise_scaled(seed ^ 0x434f_4e54, x, z, 96.0);
        let temp = Self::smooth_noise_scaled(seed ^ 0x5445_4d50, x, z, 72.0);
        let hum = Self::smooth_noise_scaled(seed ^ 0x4855_4d49, x, z, 72.0);
        let weird = Self::smooth_noise_scaled(seed ^ 0x5745_4952, x, z, 64.0);

        if cont < 0.24 {
            if cont < 0.11 {
                return Biome::DeepOcean;
            }
            return if temp < 0.20 {
                Biome::FrozenOcean
            } else if temp < 0.36 {
                Biome::ColdOcean
            } else if temp > 0.72 {
                Biome::WarmOcean
            } else if temp > 0.56 {
                Biome::LukewarmOcean
            } else {
                Biome::Ocean
            };
        }
        if cont > 0.80 {
            return Biome::Mountains;
        }
        if cont < 0.31 && hum > 0.86 {
            return Biome::MushroomFields;
        }
        if temp < 0.25 {
            if hum < 0.45 {
                Biome::SnowyPlains
            } else {
                Biome::Taiga
            }
        } else if temp < 0.52 {
            if hum < 0.35 {
                Biome::Plains
            } else if hum < 0.56 {
                Biome::Forest
            } else if hum < 0.70 {
                Biome::BirchForest
            } else if hum < 0.80 {
                if weird > 0.56 {
                    Biome::CherryGrove
                } else {
                    Biome::BirchForest
                }
            } else if hum < 0.90 {
                if weird > 0.52 {
                    Biome::PaleGarden
                } else {
                    Biome::DarkForest
                }
            } else {
                Biome::Swamp
            }
        } else if temp < 0.75 {
            if hum < 0.38 {
                Biome::Savanna
            } else if hum < 0.66 {
                Biome::Plains
            } else if hum > 0.82 {
                Biome::MangroveSwamp
            } else {
                Biome::Jungle
            }
        } else if hum < 0.48 {
            Biome::Desert
        } else {
            Biome::Badlands
        }
    }

    pub fn biome_at(&self, x: i32, z: i32) -> Biome {
        Self::biome_at_seed(self.seed, x, z)
    }

    /// Clasifica bioma subterráneo en cuevas (`LushCaves`, `DripstoneCaves`, `DeepDark`).
    pub fn cave_biome_at_seed(seed: i64, x: i32, y: i32, z: i32) -> Option<Biome> {
        if y > 48 || (-16..=16).contains(&x) && (-16..=16).contains(&z) {
            return None;
        }
        let hum = Self::smooth_noise_scaled(seed ^ 0x4341_5648, x, z, 56.0);
        let temp = Self::smooth_noise_scaled(seed ^ 0x4341_5654, x, z, 56.0);
        if y <= -16 && temp < 0.36 && hum > 0.58 {
            Some(Biome::DeepDark)
        } else if hum > 0.64 {
            Some(Biome::LushCaves)
        } else if temp > 0.64 && hum < 0.40 {
            Some(Biome::DripstoneCaves)
        } else {
            None
        }
    }

    pub fn cave_biome_at(&self, x: i32, y: i32, z: i32) -> Option<Biome> {
        Self::cave_biome_at_seed(self.seed, x, y, z)
    }

    /// Ruido 3D determinista para tallar cuevas subterráneas en `y = -48..=52` sin tocar el spawn.
    pub fn is_cave(&self, x: i32, y: i32, z: i32) -> bool {
        if !(-48..=52).contains(&y) {
            return false;
        }
        if (-4..=4).contains(&x) && (-4..=4).contains(&z) {
            return false;
        }
        let fx = (x as f32) / 6.0;
        let fy = (y as f32) / 4.0;
        let fz = (z as f32) / 6.0;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let z0 = fz.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let tz = fz - z0 as f32;
        let u = tx * tx * (3.0 - 2.0 * tx);
        let v = ty * ty * (3.0 - 2.0 * ty);
        let w = tz * tz * (3.0 - 2.0 * tz);

        let val = |ix: i32, iy: i32, iz: i32| -> f32 {
            ((Self::hash_3d_u64(self.seed ^ 0x4341_5645, ix, iy, iz) & 0xFFFF) as f32) / 65535.0
        };
        let c000 = val(x0, y0, z0);
        let c100 = val(x0 + 1, y0, z0);
        let c010 = val(x0, y0 + 1, z0);
        let c110 = val(x0 + 1, y0 + 1, z0);
        let c001 = val(x0, y0, z0 + 1);
        let c101 = val(x0 + 1, y0, z0 + 1);
        let c011 = val(x0, y0 + 1, z0 + 1);
        let c111 = val(x0 + 1, y0 + 1, z0 + 1);

        let x00 = c000 + u * (c100 - c000);
        let x10 = c010 + u * (c110 - c010);
        let x01 = c001 + u * (c101 - c001);
        let x11 = c011 + u * (c111 - c011);
        let y0v = x00 + v * (x10 - x00);
        let y1v = x01 + v * (x11 - x01);
        let noise = y0v + w * (y1v - y0v);
        noise > 0.72
    }

    pub fn surface_y(&self, x: i32, z: i32) -> i32 {
        // Mantener (0, 0) en y=63 para que el spawn inicial coincida con SPAWN_EYE_Y.
        if (-4..=4).contains(&x) && (-4..=4).contains(&z) {
            return 63;
        }
        let n = self.smooth_noise(x, z);
        match self.biome_at(x, z) {
            Biome::DeepOcean => 38 + (n * 5.0).round() as i32,
            Biome::Ocean
            | Biome::WarmOcean
            | Biome::LukewarmOcean
            | Biome::ColdOcean
            | Biome::FrozenOcean => 48 + (n * 6.0).round() as i32,
            Biome::Swamp | Biome::MangroveSwamp => 60 + (n * 3.0).round() as i32,
            Biome::Desert | Biome::Savanna => 62 + (n * 4.0).round() as i32,
            Biome::Taiga | Biome::Jungle => 62 + (n * 6.0).round() as i32,
            Biome::Badlands => 63 + (n * 7.0).round() as i32,
            Biome::Mountains => 66 + (n * 16.0).round() as i32,
            Biome::Plains
            | Biome::Forest
            | Biome::BirchForest
            | Biome::DarkForest
            | Biome::SnowyPlains
            | Biome::CherryGrove
            | Biome::PaleGarden
            | Biome::MushroomFields
            | Biome::LushCaves
            | Biome::DripstoneCaves
            | Biome::DeepDark => 61 + (n * 5.0).round() as i32,
        }
    }

    fn tree_ids_for_biome(&self, biome: Biome) -> Option<(u32, u32)> {
        let pick = |log: u32, leaves: u32| -> Option<(u32, u32)> {
            if log != 0 && leaves != 0 {
                Some((log, leaves))
            } else if self.oak_log_id != 0 && self.oak_leaves_id != 0 {
                Some((self.oak_log_id, self.oak_leaves_id))
            } else {
                None
            }
        };
        match biome {
            Biome::Desert | Biome::Badlands | Biome::MushroomFields => None,
            b if b.is_ocean() => None,
            Biome::BirchForest => pick(self.palette.birch_log_id, self.palette.birch_leaves_id),
            Biome::Taiga | Biome::SnowyPlains => {
                pick(self.palette.spruce_log_id, self.palette.spruce_leaves_id)
            }
            Biome::DarkForest => pick(
                self.palette.dark_oak_log_id,
                self.palette.dark_oak_leaves_id,
            ),
            Biome::Savanna => pick(self.palette.acacia_log_id, self.palette.acacia_leaves_id),
            Biome::Jungle => pick(self.palette.jungle_log_id, self.palette.jungle_leaves_id),
            Biome::CherryGrove => pick(self.palette.cherry_log_id, self.palette.cherry_leaves_id),
            Biome::MangroveSwamp => pick(
                self.palette.mangrove_log_id,
                self.palette.mangrove_leaves_id,
            ),
            Biome::PaleGarden => pick(
                self.palette.pale_oak_log_id,
                self.palette.pale_oak_leaves_id,
            ),
            _ => pick(self.oak_log_id, self.oak_leaves_id),
        }
    }

    fn tree_block_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        if (-8..=8).contains(&x) && (-8..=8).contains(&z) {
            return None;
        }
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);
        if cx == 0 && cz == 0 {
            return None;
        }
        let h = Self::hash_2d_u64(self.seed ^ 0x5452_4545, cx, cz);
        if (h % 100) >= 48 {
            return None;
        }
        let tx = cx * 16 + 4 + ((h >> 8) % 8) as i32;
        let tz = cz * 16 + 4 + ((h >> 12) % 8) as i32;
        let biome = self.biome_at(tx, tz);
        let (log_id, leaves_id) = self.tree_ids_for_biome(biome)?;
        let dx = (x - tx).abs();
        let dz = (z - tz).abs();
        if dx > 2 || dz > 2 {
            return None;
        }
        let base_y = self.surface_y(tx, tz);
        let trunk_h = 4 + ((h >> 16) % 3) as i32;
        if dx == 0 && dz == 0 && y > base_y && y <= base_y + trunk_h {
            if biome == Biome::PaleGarden
                && y == base_y + 2
                && self.palette.creaking_heart_id != 0
                && (h >> 20).is_multiple_of(3)
            {
                return Some(self.palette.creaking_heart_id);
            }
            return Some(log_id);
        }
        if biome == Biome::MangroveSwamp
            && y == base_y + 1
            && (dx + dz == 1)
            && self.palette.mangrove_roots_id != 0
        {
            return Some(self.palette.mangrove_roots_id);
        }
        let top_y = base_y + trunk_h;
        if y == top_y - 2 || y == top_y - 1 {
            if !(dx == 2 && dz == 2) {
                return Some(leaves_id);
            }
        } else if y == top_y {
            if dx <= 1 && dz <= 1 {
                return Some(leaves_id);
            }
        } else if y == top_y + 1 && dx + dz <= 1 {
            return Some(leaves_id);
        }
        None
    }

    fn ocean_feature_at(&self, biome: Biome, x: i32, y: i32, z: i32, top: i32) -> Option<u32> {
        let h = Self::hash_2d_u64(self.seed ^ 0x4f43_4541, x, z);
        if biome == Biome::FrozenOcean && y >= 62 && y <= 66 && (h % 97) < 4 {
            let ice = if self.palette.blue_ice_id != 0 && y >= 65 {
                self.palette.blue_ice_id
            } else {
                self.palette.packed_ice_id
            };
            if ice != 0 {
                return Some(ice);
            }
        }
        if y > top && y <= 61 {
            if biome == Biome::WarmOcean && y <= top + 3 && (h % 29) < 3 {
                let corals = [
                    self.palette.tube_coral_id,
                    self.palette.brain_coral_id,
                    self.palette.bubble_coral_id,
                    self.palette.fire_coral_id,
                    self.palette.horn_coral_id,
                ];
                let chosen = corals[((h >> 8) as usize) % corals.len()];
                if y == top + 1 && chosen != 0 {
                    return Some(chosen);
                }
                if y == top + 2 && self.palette.sea_pickle_id != 0 && (h % 11) == 0 {
                    return Some(self.palette.sea_pickle_id);
                }
            }
            if y == top + 1 && self.palette.seagrass_id != 0 && (h % 7) == 0 {
                return Some(self.palette.seagrass_id);
            }
            let kelp_h = 2 + ((h >> 12) % 5) as i32;
            if self.palette.kelp_id != 0
                && !matches!(biome, Biome::FrozenOcean | Biome::WarmOcean)
                && (h % 19) == 0
                && y <= top + kelp_h
                && y <= 61
            {
                return Some(self.palette.kelp_id);
            }
        }
        None
    }

    fn surface_flora_at(&self, biome: Biome, x: i32, y: i32, z: i32, top: i32) -> Option<u32> {
        if y != top + 1 {
            return None;
        }
        let h = Self::hash_2d_u64(self.seed ^ 0x464c_4f52, x, z);
        match biome {
            Biome::CherryGrove if self.palette.pink_petals_id != 0 && (h % 9) == 0 => {
                Some(self.palette.pink_petals_id)
            }
            Biome::PaleGarden if self.palette.closed_eyeblossom_id != 0 && (h % 13) == 0 => {
                Some(self.palette.closed_eyeblossom_id)
            }
            Biome::MushroomFields if (h % 11) == 0 => {
                let mid = if (h % 2) == 0 {
                    self.palette.red_mushroom_id
                } else {
                    self.palette.brown_mushroom_id
                };
                if mid != 0 {
                    Some(mid)
                } else {
                    None
                }
            }
            Biome::SnowyPlains if self.palette.snow_id != 0 && (h % 3) == 0 => {
                Some(self.palette.snow_id)
            }
            _ => None,
        }
    }

    fn ore_block_at(&self, biome: Biome, x: i32, y: i32, z: i32) -> u32 {
        let is_deepslate = y < 0 && self.palette.deepslate_id != 0;
        let base_rock = if is_deepslate {
            self.palette.deepslate_id
        } else {
            self.stone_id
        };
        let px = x >> 1;
        let py = y >> 1;
        let pz = z >> 1;
        let or_zero = |ds_id: u32, st_id: u32| -> u32 {
            if is_deepslate && ds_id != 0 {
                ds_id
            } else {
                st_id
            }
        };

        if (-58..=14).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x4449_414d, px, py, pz).is_multiple_of(89)
        {
            let id = or_zero(
                self.palette.deepslate_diamond_ore_id,
                self.palette.diamond_ore_id,
            );
            if id != 0 {
                return id;
            }
        }
        if biome == Biome::Mountains
            && (-16..=60).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x454d_4552, px, py, pz).is_multiple_of(79)
        {
            let id = or_zero(
                self.palette.deepslate_emerald_ore_id,
                self.palette.emerald_ore_id,
            );
            if id != 0 {
                return id;
            }
        }
        if (-32..=30).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x4c41_5049, px, py, pz).is_multiple_of(67)
        {
            let id = or_zero(
                self.palette.deepslate_lapis_ore_id,
                self.palette.lapis_ore_id,
            );
            if id != 0 {
                return id;
            }
        }
        if (-48..=32).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x474f_4c44, px, py, pz).is_multiple_of(59)
        {
            let id = or_zero(self.palette.deepslate_gold_ore_id, self.palette.gold_ore_id);
            if id != 0 {
                return id;
            }
        }
        if (-48..=16).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x5245_4453, px, py, pz).is_multiple_of(56)
        {
            let id = or_zero(self.palette.deepslate_redstone_ore_id, self.redstone_ore_id);
            if id != 0 {
                return id;
            }
        }
        if (0..=64).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x434f_5050, px, py, pz).is_multiple_of(34)
        {
            let id = or_zero(
                self.palette.deepslate_copper_ore_id,
                self.palette.copper_ore_id,
            );
            if id != 0 {
                return id;
            }
        }
        if (-32..=54).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x4952_4f4e, px, py, pz).is_multiple_of(40)
        {
            let id = or_zero(self.palette.deepslate_iron_ore_id, self.iron_ore_id);
            if id != 0 {
                return id;
            }
        }
        if (5..=64).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x434f_414c, px, py, pz).is_multiple_of(24)
        {
            let id = or_zero(self.palette.deepslate_coal_ore_id, self.coal_ore_id);
            if id != 0 {
                return id;
            }
        }
        base_rock
    }

    fn is_underwater_flora_id(&self, id: u32) -> bool {
        id != 0
            && (id == self.palette.kelp_id
                || id == self.palette.seagrass_id
                || id == self.palette.sea_pickle_id
                || id == self.palette.tube_coral_id
                || id == self.palette.brain_coral_id
                || id == self.palette.bubble_coral_id
                || id == self.palette.fire_coral_id
                || id == self.palette.horn_coral_id)
    }
}

impl WorldGenerator for OverworldGenerator {
    fn base_block(&self, x: i32, y: i32, z: i32) -> u32 {
        if y < -64 {
            return self.air_id;
        }
        if y == -64 {
            return self.bedrock_id;
        }
        let top = self.surface_y(x, z);
        let biome = self.biome_at(x, z);
        if y > top {
            if biome.is_ocean() {
                if let Some(feat) = self.ocean_feature_at(biome, x, y, z, top) {
                    return feat;
                }
                if y <= 62 && self.water_id != 0 {
                    return self.water_id;
                }
                return self.air_id;
            }
            if biome == Biome::Desert {
                return self.air_id;
            }
            if let Some(tree_blk) = self.tree_block_at(x, y, z) {
                return tree_blk;
            }
            self.surface_flora_at(biome, x, y, z, top)
                .unwrap_or(self.air_id)
        } else if y == top {
            match biome {
                Biome::Desert | Biome::WarmOcean | Biome::LukewarmOcean if self.sand_id != 0 => {
                    self.sand_id
                }
                Biome::Ocean if self.sand_id != 0 => self.sand_id,
                Biome::ColdOcean | Biome::FrozenOcean | Biome::DeepOcean
                    if self.palette.gravel_id != 0 =>
                {
                    self.palette.gravel_id
                }
                Biome::MangroveSwamp if self.palette.mud_id != 0 => self.palette.mud_id,
                Biome::MushroomFields if self.palette.mycelium_id != 0 => self.palette.mycelium_id,
                _ => self.surface_id,
            }
        } else {
            if y < top - 3 && self.is_cave(x, y, z) {
                if let Some(cb) = self.cave_biome_at(x, y, z) {
                    let above_solid = !self.is_cave(x, y + 1, z);
                    let below_solid = !self.is_cave(x, y - 1, z);
                    let ch = Self::hash_3d_u64(self.seed ^ 0x4341_5646, x, y, z);
                    match cb {
                        Biome::LushCaves => {
                            if above_solid && self.palette.spore_blossom_id != 0 && (ch % 23) == 0 {
                                return self.palette.spore_blossom_id;
                            }
                            if below_solid
                                && self.palette.flowering_azalea_id != 0
                                && (ch % 17) == 0
                            {
                                return self.palette.flowering_azalea_id;
                            }
                        }
                        Biome::DripstoneCaves => {
                            if (above_solid || below_solid)
                                && self.palette.pointed_dripstone_id != 0
                                && (ch % 11) == 0
                            {
                                return self.palette.pointed_dripstone_id;
                            }
                        }
                        Biome::DeepDark => {
                            if below_solid && self.palette.sculk_shrieker_id != 0 && (ch % 41) == 0
                            {
                                return self.palette.sculk_shrieker_id;
                            }
                            if below_solid && self.palette.sculk_sensor_id != 0 && (ch % 29) == 0 {
                                return self.palette.sculk_sensor_id;
                            }
                        }
                        _ => {}
                    }
                }
                return self.air_id;
            }
            if y < top - 3 {
                if let Some(cb) = self.cave_biome_at(x, y, z) {
                    if self.is_cave(x, y + 1, z) {
                        match cb {
                            Biome::LushCaves if self.palette.moss_block_id != 0 => {
                                return self.palette.moss_block_id;
                            }
                            Biome::DripstoneCaves if self.palette.dripstone_block_id != 0 => {
                                return self.palette.dripstone_block_id;
                            }
                            Biome::DeepDark if self.palette.sculk_id != 0 => {
                                return self.palette.sculk_id;
                            }
                            _ => {}
                        }
                    }
                }
            }
            if biome == Biome::Desert && y >= top - 3 && self.sandstone_id != 0 {
                return self.sandstone_id;
            }
            self.ore_block_at(biome, x, y, z)
        }
    }

    fn biome_at_col(&self, x: i32, z: i32) -> Biome {
        self.biome_at(x, z)
    }

    fn base_liquid_layer1(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        if self.water_id == 0 || y > 62 || y < 32 {
            return None;
        }
        let blk = self.base_block(x, y, z);
        if self.is_underwater_flora_id(blk) {
            Some(self.water_id)
        } else {
            None
        }
    }
}

/// Fuente única de verdad para el estado de bloques del mundo (generador base + overrides + capa 1 waterlog).
pub struct ChunkStore {
    air_id: u32,
    generator: Box<dyn WorldGenerator>,
    overrides: HashMap<(i32, i32, i32), u32>,
    layer1_liquids: HashMap<(i32, i32, i32), u32>,
    dirty_chunks: HashSet<(i32, i32)>,
}

impl ChunkStore {
    pub fn new(air_id: u32, generator: Box<dyn WorldGenerator>) -> Self {
        Self {
            air_id,
            generator,
            overrides: HashMap::new(),
            layer1_liquids: HashMap::new(),
            dirty_chunks: HashSet::new(),
        }
    }

    /// Crea un `ChunkStore` plano con ids simbólicos para tests sin depender del hash NBTX.
    pub fn flat_for_test(air_id: u32, stone_id: u32, surface_id: u32) -> Self {
        Self::new(
            air_id,
            Box::new(FlatSpawnGenerator::new(air_id, stone_id, surface_id)),
        )
    }

    pub fn air_id(&self) -> u32 {
        self.air_id
    }

    /// Devuelve el `block_runtime_id` efectivo en `(x, y, z)`.
    /// La convención histórica `0` en overrides se normaliza a `air_id`.
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u32 {
        match self.overrides.get(&(x, y, z)) {
            Some(&0) => self.air_id,
            Some(&id) => id,
            None => self.generator.base_block(x, y, z),
        }
    }

    /// Devuelve el bioma de columna `(x, z)` según el generador del mundo.
    pub fn biome_at(&self, x: i32, z: i32) -> Biome {
        self.generator.biome_at_col(x, z)
    }

    /// Mutación única de bloque en `(x, y, z)` dentro de los límites Overworld `(-64..=319)`.
    /// Si el bloque coincide con el bloque base del generador, elimina el override redundante.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, runtime_id: u32) {
        if !(-64..=319).contains(&y) {
            return;
        }
        let effective = if runtime_id == 0 {
            self.air_id
        } else {
            runtime_id
        };
        if effective == self.generator.base_block(x, y, z) {
            self.overrides.remove(&(x, y, z));
        } else {
            self.overrides.insert((x, y, z), effective);
        }
        if effective == self.air_id {
            self.layer1_liquids.remove(&(x, y, z));
        }
        self.mark_chunk_dirty(x.div_euclid(16), z.div_euclid(16));
    }

    /// Registra líquido en capa 1 (waterlogging) para `(x, y, z)` y marca el chunk sucio.
    pub fn set_waterlogged(&mut self, x: i32, y: i32, z: i32, liquid_runtime_id: u32) {
        if !(-64..=319).contains(&y) || liquid_runtime_id == 0 || liquid_runtime_id == self.air_id {
            return;
        }
        self.layer1_liquids.insert((x, y, z), liquid_runtime_id);
        self.mark_chunk_dirty(x.div_euclid(16), z.div_euclid(16));
    }

    /// Elimina el waterlogging de capa 1 en `(x, y, z)`.
    pub fn clear_waterlogged(&mut self, x: i32, y: i32, z: i32) {
        if self.layer1_liquids.remove(&(x, y, z)).is_some() {
            self.mark_chunk_dirty(x.div_euclid(16), z.div_euclid(16));
        }
    }

    /// Devuelve el líquido de capa 1 en `(x, y, z)` si el bloque está waterlogged (explícito o flora marina base).
    pub fn get_liquid_layer1(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        if let Some(&liq) = self.layer1_liquids.get(&(x, y, z)) {
            return Some(liq);
        }
        if self.overrides.contains_key(&(x, y, z)) {
            return None;
        }
        self.generator.base_liquid_layer1(x, y, z)
    }

    pub fn is_waterlogged(&self, x: i32, y: i32, z: i32) -> bool {
        self.get_liquid_layer1(x, y, z).is_some()
    }

    pub fn waterlogged_map(&self) -> &HashMap<(i32, i32, i32), u32> {
        &self.layer1_liquids
    }

    pub fn waterlogged_map_mut(&mut self) -> &mut HashMap<(i32, i32, i32), u32> {
        &mut self.layer1_liquids
    }

    pub fn mark_chunk_dirty(&mut self, cx: i32, cz: i32) {
        self.dirty_chunks.insert((cx, cz));
    }

    pub fn has_dirty_chunks(&self) -> bool {
        !self.dirty_chunks.is_empty()
    }

    pub fn take_dirty_chunks(&mut self) -> Vec<(i32, i32)> {
        self.dirty_chunks.drain().collect()
    }

    /// Indica si el bloque en `(x, y, z)` es sólido para colisiones AABB.
    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        let id = self.get_block(x, y, z);
        id != 0 && id != self.air_id
    }

    pub fn overrides_map(&self) -> &HashMap<(i32, i32, i32), u32> {
        &self.overrides
    }

    pub fn overrides_map_mut(&mut self) -> &mut HashMap<(i32, i32, i32), u32> {
        &mut self.overrides
    }

    fn encode_paletted_storage(indices: &[u16; 4096], palette: &[u32], out: &mut Vec<u8>) {
        let bits_per_block: u8 = match palette.len() {
            0..=2 => 1,
            3..=4 => 2,
            5..=8 => 3,
            9..=16 => 4,
            17..=32 => 5,
            33..=64 => 6,
            65..=256 => 8,
            _ => 16,
        };
        let blocks_per_word = 32usize / (bits_per_block as usize);
        let words_count = 4096usize.div_ceil(blocks_per_word);

        out.push((bits_per_block << 1) | 1); // network Little-Endian

        let mask = if bits_per_block >= 32 {
            u32::MAX
        } else {
            (1u32 << bits_per_block) - 1
        };
        for w in 0..words_count {
            let mut word = 0u32;
            let base_i = w * blocks_per_word;
            for slot in 0..blocks_per_word {
                if let Some(&p_idx) = indices.get(base_i + slot) {
                    word |= (u32::from(p_idx) & mask) << (slot * (bits_per_block as usize));
                }
            }
            out.extend_from_slice(&word.to_le_bytes());
        }

        encode_varuint32(zigzag32(palette.len() as i32), out);
        for &pid in palette {
            encode_varuint32(zigzag32(pid as i32), out);
        }
    }

    /// Serializa un chunk `(cx, cz)` completo (subchunks por dimensión + biomas por columna + border_blocks=0)
    /// directamente desde `ChunkStore` (generador + overrides + capa 1 waterlog).
    pub fn build_chunk_payload(&self, cx: i32, cz: i32, biome_id: i32) -> Vec<u8> {
        self.build_chunk_payload_for_dim(cx, cz, biome_id, 0)
    }

    pub fn build_chunk_payload_for_dim(
        &self,
        cx: i32,
        cz: i32,
        biome_id: i32,
        dim_id: i32,
    ) -> Vec<u8> {
        let (sub_start, sub_end, biome_sections) = match dim_id {
            1 => (0i8, 7i8, 8usize),
            2 => (0i8, 15i8, 16usize),
            _ => (-4i8, 19i8, 24usize),
        };
        let mut out = Vec::with_capacity(19200);
        let base_x = cx * 16;
        let base_z = cz * 16;

        let mut waterlogged_subs: HashSet<i8> = HashSet::new();
        for &(wx, wy, wz) in self.layer1_liquids.keys() {
            if wx.div_euclid(16) == cx && wz.div_euclid(16) == cz {
                waterlogged_subs.insert(wy.div_euclid(16) as i8);
            }
        }

        for sub_y in sub_start..=sub_end {
            let base_y = (sub_y as i32) * 16;
            let mut palette: Vec<u32> = Vec::with_capacity(8);
            let mut palette_map: HashMap<u32, u16> = HashMap::with_capacity(8);
            let mut indices = [0u16; 4096];

            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    for ly in 0..16i32 {
                        let id = self.get_block(base_x + lx, base_y + ly, base_z + lz);
                        let p_idx = if let Some(&idx) = palette_map.get(&id) {
                            idx
                        } else {
                            let idx = palette.len() as u16;
                            palette.push(id);
                            palette_map.insert(id, idx);
                            idx
                        };
                        let idx = ((lx as usize) << 8) | ((lz as usize) << 4) | (ly as usize);
                        indices[idx] = p_idx;
                    }
                }
            }

            let mut has_layer1 = waterlogged_subs.contains(&sub_y);
            let mut l1_palette: Vec<u32> = Vec::with_capacity(2);
            let mut l1_map: HashMap<u32, u16> = HashMap::with_capacity(2);
            let mut l1_indices = [0u16; 4096];
            if has_layer1 || (dim_id == 0 && (2..=3).contains(&sub_y)) {
                let mut found_liquid = false;
                for lx in 0..16i32 {
                    for lz in 0..16i32 {
                        for ly in 0..16i32 {
                            let liq = self.get_liquid_layer1(base_x + lx, base_y + ly, base_z + lz);
                            if liq.is_some() {
                                found_liquid = true;
                            }
                            let id = liq.unwrap_or(self.air_id);
                            let p_idx = if let Some(&idx) = l1_map.get(&id) {
                                idx
                            } else {
                                let idx = l1_palette.len() as u16;
                                l1_palette.push(id);
                                l1_map.insert(id, idx);
                                idx
                            };
                            let idx = ((lx as usize) << 8) | ((lz as usize) << 4) | (ly as usize);
                            l1_indices[idx] = p_idx;
                        }
                    }
                }
                has_layer1 = found_liquid;
            }

            out.push(0x09); // SubChunk v9
            out.push(if has_layer1 { 0x02 } else { 0x01 });
            out.push(sub_y as u8);
            Self::encode_paletted_storage(&indices, &palette, &mut out);

            if has_layer1 {
                Self::encode_paletted_storage(&l1_indices, &l1_palette, &mut out);
            }
        }

        // Secciones de bioma por dimensión (paletizadas por columna cuando hay mezcla) + border_blocks = 0.
        if dim_id == 0 {
            let mut b_palette: Vec<u32> = Vec::with_capacity(4);
            let mut b_map: HashMap<u32, u16> = HashMap::with_capacity(4);
            let mut b_indices = [0u16; 4096];
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    let bid = self
                        .generator
                        .biome_at_col(base_x + lx, base_z + lz)
                        .bedrock_biome_id() as u32;
                    let p_idx = if let Some(&idx) = b_map.get(&bid) {
                        idx
                    } else {
                        let idx = b_palette.len() as u16;
                        b_palette.push(bid);
                        b_map.insert(bid, idx);
                        idx
                    };
                    for ly in 0..16usize {
                        let idx = ((lx as usize) << 8) | ((lz as usize) << 4) | ly;
                        b_indices[idx] = p_idx;
                    }
                }
            }
            if b_palette.len() <= 1 {
                let single_id = b_palette.first().copied().unwrap_or(biome_id as u32) as i32;
                for _ in 0..biome_sections {
                    out.push(0x01);
                    encode_varuint32(zigzag32(single_id), &mut out);
                }
            } else {
                let mut section_bytes = Vec::with_capacity(560);
                Self::encode_paletted_storage(&b_indices, &b_palette, &mut section_bytes);
                for _ in 0..biome_sections {
                    out.extend_from_slice(&section_bytes);
                }
            }
        } else {
            for _ in 0..biome_sections {
                out.push(0x01);
                encode_varuint32(zigzag32(biome_id), &mut out);
            }
        }
        out.push(0x00);
        out
    }
}

fn encode_varuint32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

#[inline]
fn zigzag32(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overworld_generator_keeps_spawn_flat_and_varies_elsewhere() {
        let gen = OverworldGenerator::new(12345, 0, 7, 1, 2);
        assert_eq!(gen.base_block(0, 63, 0), 2);
        assert_eq!(gen.base_block(0, 64, 0), 0);
        assert_eq!(gen.base_block(0, -64, 0), 7);
        let y_far = gen.surface_y(64, 64);
        assert!((61..=66).contains(&y_far));
    }

    #[test]
    fn overworld_generator_places_trees_and_ore_veins_deterministically() {
        let gen =
            OverworldGenerator::new(12345, 0, 7, 1, 2).with_survival_blocks(17, 18, 16, 15, 73);
        // Spawn inmediato sigue libre de árboles.
        for x in -2..=2 {
            for z in -2..=2 {
                assert_eq!(gen.base_block(x, 63, z), 2);
                assert_eq!(gen.base_block(x, 64, z), 0);
            }
        }
        // En varios chunks alrededor debe haber árboles (tronco y hojas).
        let mut saw_log = false;
        let mut saw_leaves = false;
        for cx in 1..=8 {
            for cz in 1..=8 {
                for lx in 0..16 {
                    for lz in 0..16 {
                        let wx = cx * 16 + lx;
                        let wz = cz * 16 + lz;
                        for y in 62..=74 {
                            let b = gen.base_block(wx, y, wz);
                            if b == 17 {
                                saw_log = true;
                            } else if b == 18 {
                                saw_leaves = true;
                            }
                        }
                    }
                }
            }
        }
        assert!(saw_log, "se esperaba al menos un tronco oak_log");
        assert!(saw_leaves, "se esperaban hojas oak_leaves");

        // Debajo de la superficie deben existir vetas de coal, iron y redstone.
        let mut saw_coal = false;
        let mut saw_iron = false;
        let mut saw_redstone = false;
        for x in -32..=32 {
            for z in -32..=32 {
                for y in 1..=60 {
                    let b = gen.base_block(x, y, z);
                    if b == 16 {
                        saw_coal = true;
                    } else if b == 15 {
                        saw_iron = true;
                    } else if b == 73 {
                        saw_redstone = true;
                    }
                }
            }
        }
        assert!(saw_coal, "se esperaba coal_ore en y=5..60");
        assert!(saw_iron, "se esperaba iron_ore en y=5..54");
        assert!(saw_redstone, "se esperaba redstone_ore en y=1..16");
    }

    #[test]
    fn chunk_store_serializes_real_chunk_with_overrides() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        store.set_block(1, 64, 1, 5);
        assert_eq!(store.get_block(1, 64, 1), 5);
        // Restaurar al bloque base (aire=0) limpia el override redundante.
        store.set_block(1, 64, 1, 0);
        assert!(store.overrides_map().is_empty());
        // Fuera de rango (-64..=319) no muta overrides.
        store.set_block(1, -65, 1, 5);
        store.set_block(1, 320, 1, 5);
        assert!(store.overrides_map().is_empty());

        store.set_block(1, 64, 1, 5);
        let payload = store.build_chunk_payload(0, 0, 1);
        assert!(payload.len() > 4000);
    }

    #[test]
    fn biomes_and_3d_caves_preserve_spawn() {
        let gen = OverworldGenerator::new(20260401, 0, 7, 1, 2)
            .with_survival_blocks(17, 18, 16, 15, 73)
            .with_biome_blocks(12, 24, 9);

        // Spawn (0, 64, 0) intacto y plano en Plains
        assert_eq!(gen.biome_at(0, 0), Biome::Plains);
        assert_eq!(gen.surface_y(0, 0), 63);
        assert_eq!(gen.base_block(0, 63, 0), 2);
        assert_eq!(gen.base_block(0, 64, 0), 0);

        let mut seen = std::collections::HashSet::new();
        let mut saw_sand = false;
        let mut saw_sandstone = false;
        let mut saw_water = false;
        let mut saw_cave = false;

        for x in (-200..=200).step_by(8) {
            for z in (-200..=200).step_by(8) {
                let b = gen.biome_at(x, z);
                seen.insert(b);
                if b == Biome::Desert {
                    let top = gen.surface_y(x, z);
                    if gen.base_block(x, top, z) == 12 {
                        saw_sand = true;
                    }
                    if gen.base_block(x, top - 1, z) == 24 {
                        saw_sandstone = true;
                    }
                } else if b.is_ocean() && gen.base_block(x, 62, z) == 9 {
                    saw_water = true;
                }
            }
        }
        for x in -48..=48 {
            for z in -48..=48 {
                for y in 12..=48 {
                    if gen.is_cave(x, y, z) && gen.base_block(x, y, z) == 0 {
                        saw_cave = true;
                        break;
                    }
                }
                if saw_cave {
                    break;
                }
            }
        }

        assert!(
            seen.len() >= 5,
            "deben aparecer al menos 5 biomas multi-ruido (vistos={})",
            seen.len()
        );
        assert!(saw_sand, "el desierto debe generar sand");
        assert!(saw_sandstone, "el desierto debe generar sandstone");
        assert!(saw_water, "el océano debe generar agua hasta y=62");
        assert!(saw_cave, "deben existir cuevas 3D en y=10..52");
    }

    #[test]
    fn waterlogged_layer1_emits_two_storages_and_dirty_chunks_drain() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        assert!(!store.has_dirty_chunks());
        store.set_block(17, 64, 17, 50);
        store.set_waterlogged(17, 64, 17, 9);
        assert!(store.is_waterlogged(17, 64, 17));
        assert_eq!(store.get_liquid_layer1(17, 64, 17), Some(9));

        let dirty = store.take_dirty_chunks();
        assert_eq!(dirty, vec![(1, 1)]);
        assert!(!store.has_dirty_chunks());

        let payload = store.build_chunk_payload(1, 1, 1);
        // Subchunk y=4 (sub_y=4) es el índice 4 - (-4) = 8; verificamos que haya al menos una cabecera [0x09, 0x02, 4]
        assert!(
            payload.windows(3).any(|w| w == [0x09, 0x02, 4]),
            "el subchunk con bloque waterlogged debe emitir num_storages=2"
        );
    }

    #[test]
    fn ola31_and_ola32_ocean_subbiomes_deepslate_ores_and_caves_generate() {
        let palette = BiomeBlockPalette {
            kelp_id: 201,
            seagrass_id: 202,
            sea_pickle_id: 203,
            tube_coral_id: 204,
            brain_coral_id: 205,
            bubble_coral_id: 206,
            fire_coral_id: 207,
            horn_coral_id: 208,
            packed_ice_id: 209,
            blue_ice_id: 210,
            gravel_id: 211,
            deepslate_id: 300,
            copper_ore_id: 301,
            gold_ore_id: 302,
            diamond_ore_id: 303,
            deepslate_diamond_ore_id: 304,
            cherry_log_id: 400,
            cherry_leaves_id: 401,
            pale_oak_log_id: 402,
            pale_oak_leaves_id: 403,
            creaking_heart_id: 404,
            moss_block_id: 405,
            dripstone_block_id: 406,
            sculk_id: 407,
            ..BiomeBlockPalette::default()
        };
        let gen = OverworldGenerator::new(20260401, 0, 7, 1, 2)
            .with_survival_blocks(17, 18, 16, 15, 73)
            .with_biome_blocks(12, 24, 9)
            .with_biome_palette(palette);

        assert_eq!(gen.base_block(0, -10, 0), 300); // Deepslate bajo y=0
        let mut saw_ds_diamond = false;
        let mut saw_copper = false;
        let mut saw_ocean_sub = false;
        let mut saw_underwater_waterlog = false;
        for x in (-384..=384).step_by(12) {
            for z in (-384..=384).step_by(12) {
                let b = gen.biome_at(x, z);
                if matches!(
                    b,
                    Biome::WarmOcean | Biome::ColdOcean | Biome::FrozenOcean | Biome::DeepOcean
                ) {
                    saw_ocean_sub = true;
                }
                if b.is_ocean() {
                    let top = gen.surface_y(x, z);
                    for y in (top + 1)..=61 {
                        if gen.base_liquid_layer1(x, y, z) == Some(9) {
                            saw_underwater_waterlog = true;
                            break;
                        }
                    }
                }
            }
        }
        for x in -32..=32 {
            for z in -32..=32 {
                for y in -50..=40 {
                    let b = gen.base_block(x, y, z);
                    if b == 304 {
                        saw_ds_diamond = true;
                    } else if b == 301 {
                        saw_copper = true;
                    }
                }
            }
        }
        assert!(saw_ocean_sub, "se esperaban sub-biomas oceánicos Ola 31");
        assert!(
            saw_underwater_waterlog,
            "se esperaba flora marina waterlogged en capa 1"
        );
        assert!(saw_ds_diamond, "se esperaba deepslate_diamond_ore bajo y=0");
        assert!(saw_copper, "se esperaba copper_ore en Overworld");
    }
}
