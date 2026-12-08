use std::collections::{HashMap, VecDeque};

/// Generador de terreno base para consultas deterministas en `ChunkStore`.
pub trait WorldGenerator: Send + Sync {
    /// Devuelve el `block_runtime_id` base en `(x, y, z)` cuando no existe override.
    fn base_block(&self, x: i32, y: i32, z: i32) -> u32;

    /// Clona el generador para construir chunks fuera de locks globales.
    fn clone_box(&self) -> Box<dyn WorldGenerator>;

    /// ID numérico Bedrock del bioma real en la columna `(x, z)`.
    fn column_biome(&self, _x: i32, _z: i32) -> i32 {
        1
    }

    /// Altura de la superficie sólida en `(x, z)` para el spawn seguro (D-01).
    fn spawn_surface_y(&self, _x: i32, _z: i32) -> i32 {
        63
    }

    /// True si el generador depende de un blueprint custom (no puede usar la plantilla plana).
    fn uses_blueprint(&self) -> bool {
        false
    }

    /// ID numérico Bedrock del bioma 3D en `(x, y, z)` (superficie o cueva según `y`).
    fn biome_at_3d(&self, x: i32, _y: i32, z: i32) -> i32 {
        self.column_biome(x, z)
    }

    /// Precálculo por columna `[min_y..=max_y]` en una sola pasada (evita recalcular `surface_y`/`biome_at` por voxel).
    fn fill_chunk_column(&self, x: i32, z: i32, min_y: i32, max_y: i32, out: &mut [u32]) -> i32 {
        for (idx, y) in (min_y..=max_y).enumerate() {
            if idx < out.len() {
                out[idx] = self.base_block(x, y, z);
            }
        }
        self.column_biome(x, z)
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

    fn clone_box(&self) -> Box<dyn WorldGenerator> {
        Box::new(*self)
    }

    fn spawn_surface_y(&self, _x: i32, _z: i32) -> i32 {
        Self::SURFACE_Y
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
    WarmOcean,
    DeepOcean,
    ColdOcean,
    FrozenOcean,
    CherryGrove,
    MangroveSwamp,
    PaleGarden,
    MushroomFields,
    River,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaveBiome {
    Normal,
    LushCaves,
    DripstoneCaves,
    DeepDark,
    IceCaves,
    SulfurCaves,
    DappledForest,
}

impl CaveBiome {
    pub fn bedrock_id(self, surface_fallback: i32) -> i32 {
        match self {
            Self::Normal => surface_fallback,
            Self::LushCaves => 187,
            Self::DripstoneCaves => 188,
            Self::DeepDark => 189,
            Self::IceCaves => 194,
            Self::SulfurCaves => 195,
            Self::DappledForest => 196,
        }
    }
}

impl Biome {
    pub fn from_name(raw: &str) -> Option<Self> {
        let norm = raw
            .trim()
            .to_ascii_lowercase()
            .strip_prefix("minecraft:")
            .unwrap_or(raw.trim())
            .to_ascii_lowercase();
        match norm.as_str() {
            "plains" => Some(Self::Plains),
            "forest" => Some(Self::Forest),
            "birch_forest" => Some(Self::BirchForest),
            "dark_forest" | "roofed_forest" => Some(Self::DarkForest),
            "taiga" => Some(Self::Taiga),
            "snowy_plains" | "ice_plains" => Some(Self::SnowyPlains),
            "desert" => Some(Self::Desert),
            "savanna" => Some(Self::Savanna),
            "jungle" => Some(Self::Jungle),
            "swamp" | "swampland" => Some(Self::Swamp),
            "badlands" | "mesa" => Some(Self::Badlands),
            "mountains" | "extreme_hills" => Some(Self::Mountains),
            "ocean" => Some(Self::Ocean),
            "warm_ocean" => Some(Self::WarmOcean),
            "deep_ocean" => Some(Self::DeepOcean),
            "cold_ocean" => Some(Self::ColdOcean),
            "frozen_ocean" => Some(Self::FrozenOcean),
            "cherry_grove" => Some(Self::CherryGrove),
            "mangrove_swamp" => Some(Self::MangroveSwamp),
            "pale_garden" => Some(Self::PaleGarden),
            "mushroom_fields" | "mushroom_island" => Some(Self::MushroomFields),
            "river" => Some(Self::River),
            _ => None,
        }
    }

    pub fn is_ocean(self) -> bool {
        matches!(
            self,
            Self::Ocean | Self::WarmOcean | Self::DeepOcean | Self::ColdOcean | Self::FrozenOcean
        )
    }

    pub fn bedrock_id(self) -> i32 {
        match self {
            Self::Ocean => 0,
            Self::Plains => 1,
            Self::Desert => 2,
            Self::Mountains => 3,
            Self::Forest => 4,
            Self::Taiga => 5,
            Self::Swamp => 6,
            Self::FrozenOcean => 10,
            Self::SnowyPlains => 12,
            Self::MushroomFields => 14,
            Self::Jungle => 21,
            Self::DeepOcean => 24,
            Self::BirchForest => 27,
            Self::DarkForest => 29,
            Self::Savanna => 35,
            Self::Badlands => 37,
            Self::WarmOcean => 40,
            Self::ColdOcean => 46,
            Self::MangroveSwamp => 190,
            Self::CherryGrove => 192,
            Self::PaleGarden => 193,
            Self::River => 7,
        }
    }
}

#[derive(Debug, Clone)]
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
    pub lava_id: u32,
    pub kelp_id: u32,
    pub seagrass_id: u32,
    pub sea_pickle_id: u32,
    pub coral_block_ids: [u32; 5],
    pub sponge_id: u32,
    pub packed_ice_id: u32,
    pub blue_ice_id: u32,
    pub deepslate_id: u32,
    pub copper_ore_id: u32,
    pub gold_ore_id: u32,
    pub lapis_ore_id: u32,
    pub emerald_ore_id: u32,
    pub diamond_ore_id: u32,
    pub deepslate_ores: [u32; 8],
    pub mycelium_id: u32,
    pub red_mushroom_block_id: u32,
    pub mud_id: u32,
    pub moss_block_id: u32,
    pub dripstone_block_id: u32,
    pub sculk_id: u32,
    pub pale_oak_log_id: u32,
    pub pale_oak_leaves_id: u32,
    pub creaking_heart_id: u32,
    pub cherry_log_id: u32,
    pub cherry_leaves_id: u32,
    pub blueprint: Option<CompiledOverworldBlueprint>,
}

/// Propiedades NBTX por defecto para bloques que exigen estado en Bedrock 26.60.
fn blueprint_default_props(name: &str) -> &'static [crate::redstone::NbtProp<'static>] {
    use crate::redstone::NbtProp;
    const PILLAR_Y: &[NbtProp<'static>] = &[NbtProp::Str("pillar_axis", "y")];
    const SLAB_BOTTOM: &[NbtProp<'static>] = &[NbtProp::Str("minecraft:vertical_half", "bottom")];
    const STAIR_BASE: &[NbtProp<'static>] = &[
        NbtProp::Int("weirdo_direction", 0),
        NbtProp::Byte("upside_down_bit", 0),
    ];

    if matches!(
        name,
        "minecraft:deepslate"
            | "minecraft:basalt"
            | "minecraft:polished_basalt"
            | "minecraft:smooth_basalt"
            | "minecraft:quartz_pillar"
            | "minecraft:hay_block"
            | "minecraft:bamboo_block"
            | "minecraft:stripped_bamboo_block"
    ) || name.ends_with("_log")
        || name.ends_with("_stem")
        || name.ends_with("_wood")
        || name.ends_with("_hyphae")
        || name.contains("stripped_")
    {
        return PILLAR_Y;
    }
    if name.ends_with("_slab") || name.starts_with("minecraft:stone_block_slab") {
        return SLAB_BOTTOM;
    }
    if name.ends_with("_stairs") {
        return STAIR_BASE;
    }
    &[]
}

/// Resuelve cualquier nombre de bloque (`"minecraft:gold_block"`, `"sandstone"`, `"minecraft:water"`, etc.) al runtime hash V2225 real.
/// B-03: un nombre fuera del catalogo cae a `minecraft:stone` con warning (nunca un hash huerfano).
pub fn resolve_blueprint_block_id(name: &str, air_id: u32) -> u32 {
    let raw = name.trim().to_ascii_lowercase();
    if raw.is_empty() {
        return air_id;
    }
    let canon = if raw.contains(':') {
        raw
    } else {
        format!("minecraft:{}", raw)
    };
    if canon == "minecraft:air" {
        return air_id;
    }
    match canon.as_str() {
        "minecraft:water" | "minecraft:flowing_water" => {
            crate::redstone::block_state_hash_nbtx_props(
                "minecraft:water",
                &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
            )
        }
        "minecraft:lava" | "minecraft:flowing_lava" => {
            crate::redstone::block_state_hash_nbtx_props(
                "minecraft:lava",
                &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
            )
        }
        _ => {
            if !crate::block_catalog::is_known_block_name(&canon) {
                log::warn!(
                    "[WorldBlueprint] Bloque desconocido '{}' (original '{}'); usando minecraft:stone",
                    canon,
                    name
                );
                return crate::redstone::block_state_hash_nbtx_props("minecraft:stone", &[]);
            }
            crate::redstone::block_state_hash_nbtx_props(&canon, blueprint_default_props(&canon))
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompiledOreRule {
    pub block_id: u32,
    pub min_y: i32,
    pub max_y: i32,
    pub rarity: u64,
    pub salt: u64,
}

#[derive(Debug, Clone)]
pub struct CompiledOverworldBlueprint {
    pub preset: crate::packs::WorldPreset,
    pub sea_level: i32,
    pub base_height: i32,
    pub height_scale: f64,
    pub continent_freq: f64,
    pub caves_enabled: bool,
    pub cave_threshold: f32,
    pub aquifers_enabled: bool,
    pub tree_chance_pct: u64,
    pub allowed_biomes: Vec<Biome>,
    pub ores: Vec<CompiledOreRule>,
    pub bedrock_floor_y: i32,
    pub build_limit_y: i32,
    pub flat_layers: Vec<u32>,
}

const MAX_BLUEPRINT_FLAT_LAYERS: usize = 384;
const MAX_BLUEPRINT_ORES: usize = 64;
const MAX_BLUEPRINT_BIOMES: usize = 64;

impl CompiledOverworldBlueprint {
    pub fn from_blueprint(bp: &crate::packs::WorldBlueprint, air_id: u32) -> Self {
        // B-01: topes anti-DoS/OOM. Un .bdworld.json o un .bdpack es contenido no confiable.
        let bedrock_floor_y = bp.terrain.bedrock_floor_y.clamp(-64, 256);
        let build_limit_y = bp.terrain.build_limit_y.clamp(bedrock_floor_y + 16, 320);
        let base_height = bp
            .terrain
            .base_height
            .clamp(bedrock_floor_y + 1, build_limit_y - 4);
        let sea_level = bp
            .terrain
            .sea_level
            .clamp(bedrock_floor_y, build_limit_y - 1);

        let raw_layers = bp.terrain.flat_layers.as_deref().unwrap_or(&[]);
        if raw_layers.len() > MAX_BLUEPRINT_FLAT_LAYERS {
            log::warn!(
                "[WorldBlueprint] flat_layers recortado de {} a {} capas",
                raw_layers.len(),
                MAX_BLUEPRINT_FLAT_LAYERS
            );
        }
        let mut flat_layers: Vec<u32> = raw_layers
            .iter()
            .take(MAX_BLUEPRINT_FLAT_LAYERS)
            .map(|name| resolve_blueprint_block_id(name, air_id))
            .collect();
        if bp.terrain.preset == crate::packs::WorldPreset::Superflat && flat_layers.is_empty() {
            flat_layers = [
                "minecraft:bedrock",
                "minecraft:dirt",
                "minecraft:dirt",
                "minecraft:grass_block",
            ]
            .into_iter()
            .map(|name| resolve_blueprint_block_id(name, air_id))
            .collect();
        }
        let tree_chance = if bp.terrain.tree_chance.is_finite() {
            bp.terrain.tree_chance.clamp(0.0, 1.0)
        } else {
            0.45
        };
        let tree_chance_pct = if bp.structures.trees_enabled {
            (tree_chance * 100.0).round() as u64
        } else {
            0
        };
        let raw_biomes = bp.terrain.allowed_biomes.len();
        if raw_biomes > MAX_BLUEPRINT_BIOMES {
            log::warn!(
                "[WorldBlueprint] allowed_biomes recortado de {} a {} entradas",
                raw_biomes,
                MAX_BLUEPRINT_BIOMES
            );
        }
        let allowed_biomes = bp
            .terrain
            .allowed_biomes
            .iter()
            .take(MAX_BLUEPRINT_BIOMES)
            .filter_map(|s| Biome::from_name(s))
            .collect();
        let raw_ores = bp.ores.len();
        if raw_ores > MAX_BLUEPRINT_ORES {
            log::warn!(
                "[WorldBlueprint] ores recortado de {} a {} reglas",
                raw_ores,
                MAX_BLUEPRINT_ORES
            );
        }
        let ores = bp
            .ores
            .iter()
            .take(MAX_BLUEPRINT_ORES)
            .enumerate()
            .map(|(i, ore)| {
                let (min_y, max_y) = if ore.min_y <= ore.max_y {
                    (ore.min_y, ore.max_y)
                } else {
                    (ore.max_y, ore.min_y)
                };
                CompiledOreRule {
                    block_id: resolve_blueprint_block_id(&ore.block, air_id),
                    min_y,
                    max_y,
                    rarity: ore.effective_rarity().max(1),
                    salt: 0x4f52_4500u64.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9)),
                }
            })
            .collect();
        let raw_scale = bp.terrain.height_scale;
        let height_scale = if !raw_scale.is_finite() {
            1.0
        } else if bp.terrain.preset == crate::packs::WorldPreset::Amplified
            && (raw_scale - 1.0).abs() < 1e-6
        {
            2.2
        } else {
            raw_scale.clamp(0.0, 8.0)
        };
        Self {
            preset: bp.terrain.preset,
            sea_level,
            base_height,
            height_scale,
            continent_freq: if bp.terrain.continent_freq.is_finite() {
                bp.terrain.continent_freq.max(0.001)
            } else {
                0.008
            },
            caves_enabled: bp.terrain.caves_enabled,
            cave_threshold: if bp.terrain.cave_threshold.is_finite() {
                (bp.terrain.cave_threshold as f32).clamp(0.05, 0.99)
            } else {
                0.72
            },
            aquifers_enabled: bp.terrain.aquifers_enabled,
            tree_chance_pct,
            allowed_biomes,
            ores,
            bedrock_floor_y,
            build_limit_y,
            flat_layers,
        }
    }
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
            lava_id: 0,
            kelp_id: 0,
            seagrass_id: 0,
            sea_pickle_id: 0,
            coral_block_ids: [0; 5],
            sponge_id: 0,
            packed_ice_id: 0,
            blue_ice_id: 0,
            deepslate_id: 0,
            copper_ore_id: 0,
            gold_ore_id: 0,
            lapis_ore_id: 0,
            emerald_ore_id: 0,
            diamond_ore_id: 0,
            deepslate_ores: [0; 8],
            mycelium_id: 0,
            red_mushroom_block_id: 0,
            mud_id: 0,
            moss_block_id: 0,
            dripstone_block_id: 0,
            sculk_id: 0,
            pale_oak_log_id: 0,
            pale_oak_leaves_id: 0,
            creaking_heart_id: 0,
            cherry_log_id: 0,
            cherry_leaves_id: 0,
            blueprint: None,
        }
    }

    pub fn with_blueprint(mut self, bp: &crate::packs::WorldBlueprint) -> Self {
        self.blueprint = Some(CompiledOverworldBlueprint::from_blueprint(bp, self.air_id));
        self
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

    #[allow(clippy::too_many_arguments)]
    pub fn with_marine_blocks(
        mut self,
        kelp_id: u32,
        seagrass_id: u32,
        sea_pickle_id: u32,
        coral_block_ids: [u32; 5],
        sponge_id: u32,
        packed_ice_id: u32,
        blue_ice_id: u32,
    ) -> Self {
        self.kelp_id = kelp_id;
        self.seagrass_id = seagrass_id;
        self.sea_pickle_id = sea_pickle_id;
        self.coral_block_ids = coral_block_ids;
        self.sponge_id = sponge_id;
        self.packed_ice_id = packed_ice_id;
        self.blue_ice_id = blue_ice_id;
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_ola32_blocks(
        mut self,
        deepslate_id: u32,
        copper_ore_id: u32,
        gold_ore_id: u32,
        lapis_ore_id: u32,
        emerald_ore_id: u32,
        diamond_ore_id: u32,
        deepslate_ores: [u32; 8],
        mycelium_id: u32,
        red_mushroom_block_id: u32,
        mud_id: u32,
        moss_block_id: u32,
        dripstone_block_id: u32,
        sculk_id: u32,
        pale_oak_log_id: u32,
        pale_oak_leaves_id: u32,
        creaking_heart_id: u32,
        cherry_log_id: u32,
        cherry_leaves_id: u32,
    ) -> Self {
        self.deepslate_id = deepslate_id;
        self.copper_ore_id = copper_ore_id;
        self.gold_ore_id = gold_ore_id;
        self.lapis_ore_id = lapis_ore_id;
        self.emerald_ore_id = emerald_ore_id;
        self.diamond_ore_id = diamond_ore_id;
        self.deepslate_ores = deepslate_ores;
        self.mycelium_id = mycelium_id;
        self.red_mushroom_block_id = red_mushroom_block_id;
        self.mud_id = mud_id;
        self.moss_block_id = moss_block_id;
        self.dripstone_block_id = dripstone_block_id;
        self.sculk_id = sculk_id;
        self.pale_oak_log_id = pale_oak_log_id;
        self.pale_oak_leaves_id = pale_oak_leaves_id;
        self.creaking_heart_id = creaking_heart_id;
        self.cherry_log_id = cherry_log_id;
        self.cherry_leaves_id = cherry_leaves_id;
        self
    }

    pub fn with_lava_aquifer(mut self, lava_id: u32) -> Self {
        self.lava_id = lava_id;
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
    /// preservando `Plains` alrededor de spawn `(0, 0)`.
    pub fn biome_at_seed(seed: i64, x: i32, z: i32) -> Biome {
        if (-16..=16).contains(&x) && (-16..=16).contains(&z) {
            return Biome::Plains;
        }
        let cont = Self::smooth_noise_scaled(seed ^ 0x434f_4e54, x, z, 96.0);
        let temp = Self::smooth_noise_scaled(seed ^ 0x5445_4d50, x, z, 72.0);
        let hum = Self::smooth_noise_scaled(seed ^ 0x4855_4d49, x, z, 72.0);

        if cont < 0.24 {
            if temp >= 0.72 {
                return Biome::WarmOcean;
            }
            if temp < 0.22 {
                return Biome::FrozenOcean;
            }
            if temp < 0.42 {
                return Biome::ColdOcean;
            }
            if cont < 0.12 {
                return Biome::DeepOcean;
            }
            return Biome::Ocean;
        }
        if (0.24..0.27).contains(&cont) && hum > 0.84 {
            return Biome::MushroomFields;
        }
        let weirdness = Self::smooth_noise_scaled(seed ^ 0x5249_5645, x, z, 64.0);
        if (0.24..=0.78).contains(&cont) && (weirdness - 0.5).abs() < 0.032 {
            return Biome::River;
        }
        if cont > 0.80 {
            if (0.42..=0.62).contains(&temp) && hum >= 0.45 {
                return Biome::CherryGrove;
            }
            return Biome::Mountains;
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
            } else if hum < 0.72 {
                Biome::BirchForest
            } else if hum < 0.82 {
                Biome::DarkForest
            } else if hum < 0.89 {
                Biome::PaleGarden
            } else {
                Biome::Swamp
            }
        } else if temp < 0.75 {
            if hum < 0.38 {
                Biome::Savanna
            } else if hum < 0.64 {
                Biome::Plains
            } else if hum < 0.84 {
                Biome::Jungle
            } else {
                Biome::MangroveSwamp
            }
        } else if hum < 0.48 {
            Biome::Desert
        } else {
            Biome::Badlands
        }
    }

    pub fn cave_biome_at_seed(seed: i64, x: i32, y: i32, z: i32) -> CaveBiome {
        if y <= -8 {
            let dd = Self::smooth_noise_scaled(seed ^ 0x4444_4152, x, z, 48.0);
            if dd > 0.58 {
                return CaveBiome::DeepDark;
            }
        }
        let temp = Self::smooth_noise_scaled(seed ^ 0x4943_4533, x, z, 72.0);
        if y <= 40 && temp < 0.24 {
            return CaveBiome::IceCaves;
        }
        let weird = Self::smooth_noise_scaled(seed ^ 0x5355_4C46, x, z, 56.0);
        if y <= 10 && weird > 0.72 {
            return CaveBiome::SulfurCaves;
        }
        let hum = Self::smooth_noise_scaled(seed ^ 0x4341_5648, x, z, 64.0);
        if y >= 20 && hum > 0.76 {
            return CaveBiome::DappledForest;
        }
        if hum > 0.66 {
            CaveBiome::LushCaves
        } else if hum < 0.34 {
            CaveBiome::DripstoneCaves
        } else {
            CaveBiome::Normal
        }
    }

    pub fn biome_at(&self, x: i32, z: i32) -> Biome {
        let raw = Self::biome_at_seed(self.seed, x, z);
        if let Some(ref bp) = self.blueprint {
            if matches!(
                bp.preset,
                crate::packs::WorldPreset::SingleBiome | crate::packs::WorldPreset::VoidSkyblock
            ) {
                return bp.allowed_biomes.first().copied().unwrap_or(Biome::Plains);
            }
            if !bp.allowed_biomes.is_empty() && !bp.allowed_biomes.contains(&raw) {
                let pick = (Self::hash_2d_u64(self.seed ^ 0x4249_4f4d, x >> 5, z >> 5) as usize)
                    % bp.allowed_biomes.len();
                return bp.allowed_biomes[pick];
            }
        }
        raw
    }

    /// Ruido 3D determinista para tallar cuevas subterráneas en `y = -58..=52` (incluye DeepDark) sin tocar el spawn.
    pub fn is_cave(&self, x: i32, y: i32, z: i32) -> bool {
        let (caves_enabled, floor_y, cave_threshold) = if let Some(ref bp) = self.blueprint {
            (bp.caves_enabled, bp.bedrock_floor_y, bp.cave_threshold)
        } else {
            (true, -64, 0.72f32)
        };
        if !caves_enabled || y <= floor_y + 1 || y > 52 {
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
        noise > cave_threshold
    }

    fn effective_flat_layers(&self) -> Option<(i32, &[u32])> {
        let bp = self.blueprint.as_ref()?;
        if bp.flat_layers.is_empty() {
            None
        } else {
            Some((bp.bedrock_floor_y, &bp.flat_layers))
        }
    }

    fn is_void_skyblock(&self) -> bool {
        self.blueprint
            .as_ref()
            .is_some_and(|bp| bp.preset == crate::packs::WorldPreset::VoidSkyblock)
    }

    fn skyblock_block(&self, x: i32, y: i32, z: i32) -> u32 {
        if (-3..=3).contains(&x) && (-3..=3).contains(&z) {
            if x == 0 && z == 0 && y == 60 {
                return self.bedrock_id;
            }
            if (61..=62).contains(&y) {
                return self.stone_id;
            }
            if y == 63 {
                return self.surface_id;
            }
            if x == 2 && z == 2 && (64..=66).contains(&y) && self.oak_log_id != 0 {
                return self.oak_log_id;
            }
            if (1..=3).contains(&x)
                && (1..=3).contains(&z)
                && (67..=68).contains(&y)
                && self.oak_leaves_id != 0
            {
                return self.oak_leaves_id;
            }
        }
        self.air_id
    }

    pub fn surface_y(&self, x: i32, z: i32) -> i32 {
        if let Some((floor_y, layers)) = self.effective_flat_layers() {
            return floor_y + (layers.len() as i32) - 1;
        }
        if self.is_void_skyblock() {
            return if (-3..=3).contains(&x) && (-3..=3).contains(&z) {
                63
            } else {
                -64
            };
        }
        // D-02: el bioma se evalua siempre, tambien en Amplified/base_height custom.
        let biome = self.biome_at(x, z);
        let Some(ref bp) = self.blueprint else {
            // Sin blueprint: comportamiento historico.
            if (-4..=4).contains(&x) && (-4..=4).contains(&z) {
                return 63;
            }
            let n = self.smooth_noise(x, z);
            return match biome {
                Biome::DeepOcean => 43 + (n * 5.0).round() as i32,
                Biome::Ocean | Biome::WarmOcean | Biome::ColdOcean | Biome::FrozenOcean => {
                    52 + (n * 5.0).round() as i32
                }
                Biome::River => 57 + (n * 2.0).round() as i32,
                Biome::Swamp | Biome::MangroveSwamp => 60 + (n * 3.0).round() as i32,
                Biome::Desert | Biome::Savanna | Biome::MushroomFields => {
                    62 + (n * 4.0).round() as i32
                }
                Biome::Taiga | Biome::Jungle | Biome::PaleGarden => 62 + (n * 6.0).round() as i32,
                Biome::Badlands => 63 + (n * 7.0).round() as i32,
                Biome::Mountains | Biome::CherryGrove => 66 + (n * 16.0).round() as i32,
                Biome::Plains
                | Biome::Forest
                | Biome::BirchForest
                | Biome::DarkForest
                | Biome::SnowyPlains => 61 + (n * 5.0).round() as i32,
            };
        };

        let floor = bp.bedrock_floor_y + 1;
        let ceiling = bp.build_limit_y - 4;
        let default_profile = bp.preset != crate::packs::WorldPreset::Amplified
            && (bp.height_scale - 1.0).abs() <= 1e-6
            && bp.base_height == 61
            && (bp.continent_freq - 0.008).abs() <= 1e-6;

        if default_profile {
            if (-4..=4).contains(&x) && (-4..=4).contains(&z) {
                return 63.clamp(floor, ceiling);
            }
            let n = self.smooth_noise(x, z);
            let (base, amp) = match biome {
                Biome::DeepOcean => (43, 5.0),
                Biome::Ocean | Biome::WarmOcean | Biome::ColdOcean | Biome::FrozenOcean => {
                    (52, 5.0)
                }
                Biome::River => (57, 2.0),
                Biome::Swamp | Biome::MangroveSwamp => (60, 3.0),
                Biome::Desert | Biome::Savanna | Biome::MushroomFields => (62, 4.0),
                Biome::Taiga | Biome::Jungle | Biome::PaleGarden => (62, 6.0),
                Biome::Badlands => (63, 7.0),
                Biome::Mountains | Biome::CherryGrove => (66, 16.0),
                Biome::Plains
                | Biome::Forest
                | Biome::BirchForest
                | Biome::DarkForest
                | Biome::SnowyPlains => (61, 5.0),
            };
            return (base + (n * amp).round() as i32).clamp(floor, ceiling);
        }

        // Perfil custom: ruido escalado por continent_freq.
        let scale_px = ((0.128 / bp.continent_freq) as f32).clamp(4.0, 128.0);
        let n = Self::smooth_noise_scaled(self.seed, x, z, scale_px);
        let sea = bp.sea_level;

        // Oceanos y rios: lecho relativo a sea_level, siempre por debajo del agua.
        if biome.is_ocean() || biome == Biome::River {
            let offset = match biome {
                Biome::DeepOcean => -14.0,
                Biome::River => -5.0,
                _ => -8.0,
            };
            let amp = match biome {
                Biome::River => 2.0,
                _ => 5.0,
            };
            let raw = sea + (offset + n * amp).round() as i32;
            let hi = sea.saturating_sub(1).max(floor);
            return raw.clamp(floor.min(hi), hi).min(ceiling);
        }

        // Terrestre: perfil del bioma + desplazamiento de base_height + modulacion.
        let profile = match biome {
            Biome::Swamp | Biome::MangroveSwamp => 60,
            Biome::Desert | Biome::Savanna | Biome::MushroomFields => 62,
            Biome::Taiga | Biome::Jungle | Biome::PaleGarden => 62,
            Biome::Badlands => 63,
            Biome::Mountains | Biome::CherryGrove => 66,
            _ => 61,
        };
        let shift = bp.base_height - 61;
        let amp = 12.0f32 * bp.height_scale as f32;
        let raw = profile + shift + (n * amp).round() as i32;
        raw.clamp(floor, ceiling).max(bp.base_height)
    }

    fn tree_block_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let tree_chance_pct = self
            .blueprint
            .as_ref()
            .map(|bp| bp.tree_chance_pct)
            .unwrap_or(45);
        if tree_chance_pct == 0 || self.oak_log_id == 0 || self.oak_leaves_id == 0 {
            return None;
        }
        // Mantener el área inmediata del spawn libre de árboles.
        if (-8..=8).contains(&x) && (-8..=8).contains(&z) {
            return None;
        }
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);
        if cx == 0 && cz == 0 {
            return None;
        }
        let h = Self::hash_2d_u64(self.seed ^ 0x5452_4545, cx, cz);
        if (h % 100) >= tree_chance_pct {
            return None;
        }
        let tx = cx * 16 + 4 + ((h >> 8) % 8) as i32;
        let tz = cz * 16 + 4 + ((h >> 12) % 8) as i32;
        let dx = (x - tx).abs();
        let dz = (z - tz).abs();
        if dx > 2 || dz > 2 {
            return None;
        }
        let biome = self.biome_at(tx, tz);
        let (log_id, leaves_id) = match biome {
            Biome::PaleGarden if self.pale_oak_log_id != 0 && self.pale_oak_leaves_id != 0 => {
                (self.pale_oak_log_id, self.pale_oak_leaves_id)
            }
            Biome::CherryGrove if self.cherry_log_id != 0 && self.cherry_leaves_id != 0 => {
                (self.cherry_log_id, self.cherry_leaves_id)
            }
            Biome::MushroomFields if self.red_mushroom_block_id != 0 => {
                (self.oak_log_id, self.red_mushroom_block_id)
            }
            _ => (self.oak_log_id, self.oak_leaves_id),
        };
        let base_y = self.surface_y(tx, tz);
        let trunk_h = 4 + ((h >> 16) % 3) as i32;
        if dx == 0 && dz == 0 && y > base_y && y <= base_y + trunk_h {
            if biome == Biome::PaleGarden && self.creaking_heart_id != 0 && y == base_y + 2 {
                return Some(self.creaking_heart_id);
            }
            return Some(log_id);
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

    fn ore_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        let px = x >> 1;
        let py = y >> 1;
        let pz = z >> 1;
        let use_deepslate = y < 0
            || (y < 8 && (Self::hash_3d_u64(self.seed ^ 0x4445_4550, x, y, z) % 8) >= (y as u64));
        if let Some(ref bp) = self.blueprint {
            if !bp.ores.is_empty() {
                for ore in &bp.ores {
                    if ore.block_id != 0
                        && y >= ore.min_y
                        && y <= ore.max_y
                        && Self::hash_3d_u64(self.seed ^ (ore.salt as i64), px, py, pz)
                            .is_multiple_of(ore.rarity)
                    {
                        return ore.block_id;
                    }
                }
                return if use_deepslate && self.deepslate_id != 0 {
                    self.deepslate_id
                } else {
                    self.stone_id
                };
            }
        }
        let pick = |stone_ore: u32, deep_idx: usize| -> u32 {
            if use_deepslate && self.deepslate_ores[deep_idx] != 0 {
                self.deepslate_ores[deep_idx]
            } else {
                stone_ore
            }
        };
        if self.diamond_ore_id != 0
            && (-58..=16).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x4449_414d, px, py, pz).is_multiple_of(84)
        {
            return pick(self.diamond_ore_id, 7);
        }
        if self.emerald_ore_id != 0
            && (-16..=48).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x454d_4552, px, py, pz).is_multiple_of(96)
        {
            return pick(self.emerald_ore_id, 6);
        }
        if self.lapis_ore_id != 0
            && (-32..=32).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x4c41_5049, px, py, pz).is_multiple_of(68)
        {
            return pick(self.lapis_ore_id, 5);
        }
        if self.redstone_ore_id != 0
            && (-58..=16).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x5245_4453, px, py, pz).is_multiple_of(56)
        {
            return pick(self.redstone_ore_id, 4);
        }
        if self.gold_ore_id != 0
            && (-48..=32).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x474f_4c44, px, py, pz).is_multiple_of(64)
        {
            return pick(self.gold_ore_id, 3);
        }
        if self.copper_ore_id != 0
            && (-16..=64).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x434f_5050, px, py, pz).is_multiple_of(34)
        {
            return pick(self.copper_ore_id, 2);
        }
        if self.iron_ore_id != 0
            && (-32..=54).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x4952_4f4e, px, py, pz).is_multiple_of(40)
        {
            return pick(self.iron_ore_id, 1);
        }
        if self.coal_ore_id != 0
            && (0..=64).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x434f_414c, px, py, pz).is_multiple_of(24)
        {
            return pick(self.coal_ore_id, 0);
        }
        if use_deepslate && self.deepslate_id != 0 {
            self.deepslate_id
        } else {
            self.stone_id
        }
    }
    fn marine_block_at(&self, biome: Biome, x: i32, y: i32, z: i32, top: i32) -> Option<u32> {
        let sea_level = self.blueprint.as_ref().map(|bp| bp.sea_level).unwrap_or(62);
        if !biome.is_ocean() || y <= top {
            return None;
        }
        let col_hash = Self::hash_2d_u64(self.seed ^ 0x4d41_5249, x, z);
        if biome == Biome::FrozenOcean {
            let ice_noise = Self::smooth_noise_scaled(self.seed ^ 0x4943_4542, x, z, 20.0);
            if ice_noise > 0.66 && (sea_level..=sea_level + 2).contains(&y) {
                let id = if ice_noise > 0.78 && self.blue_ice_id != 0 {
                    self.blue_ice_id
                } else {
                    self.packed_ice_id
                };
                if id != 0 {
                    return Some(id);
                }
            }
        }
        if y > sea_level {
            return None;
        }
        if biome == Biome::WarmOcean {
            let reef_noise = Self::smooth_noise_scaled(self.seed ^ 0x434f_5241, x, z, 12.0);
            if reef_noise > 0.62 {
                let reef_h = 1 + ((col_hash >> 4) % 3) as i32;
                if y <= top + reef_h && y < sea_level - 1 {
                    if self.sponge_id != 0 && (col_hash & 0x3F) == 0 && y == top + 1 {
                        return Some(self.sponge_id);
                    }
                    let cid = self.coral_block_ids[(col_hash as usize) % 5];
                    if cid != 0 {
                        return Some(cid);
                    }
                } else if y == top + reef_h + 1
                    && y < sea_level
                    && self.sea_pickle_id != 0
                    && (col_hash & 0x0F) == 0
                {
                    return Some(self.sea_pickle_id);
                }
            }
        }
        if y == top + 1 && self.seagrass_id != 0 && col_hash.is_multiple_of(7) && y < sea_level {
            return Some(self.seagrass_id);
        }
        if matches!(biome, Biome::Ocean | Biome::DeepOcean | Biome::ColdOcean)
            && self.kelp_id != 0
            && col_hash.is_multiple_of(11)
        {
            let kelp_h = 1 + ((col_hash >> 8) % 4) as i32;
            if y <= top + kelp_h && y < sea_level {
                return Some(self.kelp_id);
            }
        }
        None
    }
}

impl WorldGenerator for OverworldGenerator {
    fn spawn_surface_y(&self, x: i32, z: i32) -> i32 {
        self.surface_y(x, z)
    }

    fn uses_blueprint(&self) -> bool {
        self.blueprint.is_some()
    }

    fn biome_at_3d(&self, x: i32, y: i32, z: i32) -> i32 {
        let surface = self.biome_at(x, z).bedrock_id();
        if let Some(ref bp) = self.blueprint {
            if !bp.caves_enabled
                || !bp.flat_layers.is_empty()
                || matches!(
                    bp.preset,
                    crate::packs::WorldPreset::Superflat
                        | crate::packs::WorldPreset::VoidSkyblock
                        | crate::packs::WorldPreset::SingleBiome
                )
            {
                return surface;
            }
        }
        if y < 48 {
            Self::cave_biome_at_seed(self.seed, x, y, z).bedrock_id(surface)
        } else {
            surface
        }
    }

    fn base_block(&self, x: i32, y: i32, z: i32) -> u32 {
        if let Some((floor_y, layers)) = self.effective_flat_layers() {
            if y < floor_y {
                return self.air_id;
            }
            let idx = (y - floor_y) as usize;
            return layers.get(idx).copied().unwrap_or(self.air_id);
        }
        if self.is_void_skyblock() {
            return self.skyblock_block(x, y, z);
        }
        let (floor_y, sea_level, aquifers_enabled) = self
            .blueprint
            .as_ref()
            .map(|bp| (bp.bedrock_floor_y, bp.sea_level, bp.aquifers_enabled))
            .unwrap_or((-64, 62, true));
        if y < floor_y {
            return self.air_id;
        }
        if y == floor_y {
            return self.bedrock_id;
        }
        let top = self.surface_y(x, z);
        let biome = self.biome_at(x, z);
        if y > top {
            if let Some(marine_id) = self.marine_block_at(biome, x, y, z, top) {
                return marine_id;
            }
            if (biome.is_ocean() || biome == Biome::River) && y <= sea_level && self.water_id != 0 {
                return self.water_id;
            }
            if biome == Biome::Desert || biome.is_ocean() || biome == Biome::River {
                return self.air_id;
            }
            self.tree_block_at(x, y, z).unwrap_or(self.air_id)
        } else if y == top {
            if (biome == Biome::Desert || biome.is_ocean() || biome == Biome::River)
                && self.sand_id != 0
            {
                self.sand_id
            } else if biome == Biome::MushroomFields && self.mycelium_id != 0 {
                self.mycelium_id
            } else if biome == Biome::MangroveSwamp && self.mud_id != 0 {
                self.mud_id
            } else {
                self.surface_id
            }
        } else {
            if y < top - 3 && self.is_cave(x, y, z) {
                if aquifers_enabled
                    && y < 0
                    && !((-16..=16).contains(&x) && (-16..=16).contains(&z))
                {
                    let aq = Self::smooth_noise_scaled(self.seed ^ 0x4151_5549, x, z, 28.0);
                    if y <= -48 && aq < 0.28 && self.lava_id != 0 {
                        return self.lava_id;
                    }
                    if y <= -16 && aq > 0.72 && self.water_id != 0 {
                        return self.water_id;
                    }
                }
                return self.air_id;
            }
            if y < top - 4 && self.is_cave(x, y + 1, z) {
                match Self::cave_biome_at_seed(self.seed, x, y, z) {
                    CaveBiome::LushCaves if self.moss_block_id != 0 => return self.moss_block_id,
                    CaveBiome::DripstoneCaves if self.dripstone_block_id != 0 => {
                        return self.dripstone_block_id;
                    }
                    CaveBiome::DeepDark if self.sculk_id != 0 => return self.sculk_id,
                    _ => {}
                }
            }
            if biome == Biome::Desert && y >= top - 3 && self.sandstone_id != 0 {
                return self.sandstone_id;
            }
            self.ore_block_at(x, y, z)
        }
    }

    fn clone_box(&self) -> Box<dyn WorldGenerator> {
        Box::new(self.clone())
    }

    fn column_biome(&self, x: i32, z: i32) -> i32 {
        self.biome_at(x, z).bedrock_id()
    }

    fn fill_chunk_column(&self, x: i32, z: i32, min_y: i32, max_y: i32, out: &mut [u32]) -> i32 {
        let biome = self.biome_at(x, z);
        if let Some((floor_y, layers)) = self.effective_flat_layers() {
            for (idx, y) in (min_y..=max_y).enumerate() {
                if idx >= out.len() {
                    break;
                }
                out[idx] = if y < floor_y {
                    self.air_id
                } else {
                    layers
                        .get((y - floor_y) as usize)
                        .copied()
                        .unwrap_or(self.air_id)
                };
            }
            return biome.bedrock_id();
        }
        if self.is_void_skyblock() {
            for (idx, y) in (min_y..=max_y).enumerate() {
                if idx >= out.len() {
                    break;
                }
                out[idx] = self.skyblock_block(x, y, z);
            }
            return biome.bedrock_id();
        }

        let (floor_y, sea_level, aquifers_enabled) = self
            .blueprint
            .as_ref()
            .map(|bp| (bp.bedrock_floor_y, bp.sea_level, bp.aquifers_enabled))
            .unwrap_or((-64, 62, true));
        let top = self.surface_y(x, z);
        let is_desert = biome == Biome::Desert;
        let is_ocean = biome.is_ocean();
        let is_aquatic = is_ocean || biome == Biome::River;
        let aq = Self::smooth_noise_scaled(self.seed ^ 0x4151_5549, x, z, 28.0);
        let in_spawn_safe = (-16..=16).contains(&x) && (-16..=16).contains(&z);
        let top_block = if (is_desert || is_aquatic) && self.sand_id != 0 {
            self.sand_id
        } else if biome == Biome::MushroomFields && self.mycelium_id != 0 {
            self.mycelium_id
        } else if biome == Biome::MangroveSwamp && self.mud_id != 0 {
            self.mud_id
        } else {
            self.surface_id
        };

        for (idx, y) in (min_y..=max_y).enumerate() {
            if idx >= out.len() {
                break;
            }
            out[idx] = if y < floor_y {
                self.air_id
            } else if y == floor_y {
                self.bedrock_id
            } else if y > top {
                if let Some(marine_id) = self.marine_block_at(biome, x, y, z, top) {
                    marine_id
                } else if is_aquatic && y <= sea_level && self.water_id != 0 {
                    self.water_id
                } else if is_desert || is_aquatic {
                    self.air_id
                } else {
                    self.tree_block_at(x, y, z).unwrap_or(self.air_id)
                }
            } else if y == top {
                top_block
            } else if y < top - 3 && self.is_cave(x, y, z) {
                if aquifers_enabled && y < 0 && !in_spawn_safe {
                    if y <= -48 && aq < 0.28 && self.lava_id != 0 {
                        self.lava_id
                    } else if y <= -16 && aq > 0.72 && self.water_id != 0 {
                        self.water_id
                    } else {
                        self.air_id
                    }
                } else {
                    self.air_id
                }
            } else if y < top - 4 && self.is_cave(x, y + 1, z) {
                match Self::cave_biome_at_seed(self.seed, x, y, z) {
                    CaveBiome::LushCaves if self.moss_block_id != 0 => self.moss_block_id,
                    CaveBiome::DripstoneCaves if self.dripstone_block_id != 0 => {
                        self.dripstone_block_id
                    }
                    CaveBiome::DeepDark if self.sculk_id != 0 => self.sculk_id,
                    _ if is_desert && y >= top - 3 && self.sandstone_id != 0 => self.sandstone_id,
                    _ => self.ore_block_at(x, y, z),
                }
            } else if is_desert && y >= top - 3 && self.sandstone_id != 0 {
                self.sandstone_id
            } else {
                self.ore_block_at(x, y, z)
            };
        }
        biome.bedrock_id()
    }
}

/// Fuente única de verdad para el estado de bloques del mundo (generador base + overrides).
pub struct ChunkStore {
    air_id: u32,
    generator: Box<dyn WorldGenerator>,
    overrides: HashMap<(i32, i32, i32), u32>,
    liquid_layer1: HashMap<(i32, i32, i32), u32>,
}

impl ChunkStore {
    pub fn new(air_id: u32, generator: Box<dyn WorldGenerator>) -> Self {
        Self {
            air_id,
            generator,
            overrides: HashMap::new(),
            liquid_layer1: HashMap::new(),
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

    /// D-01: altura de superficie del generador para calcular el spawn seguro.
    pub fn spawn_surface_y(&self, x: i32, z: i32) -> i32 {
        self.generator.spawn_surface_y(x, z)
    }

    /// True si el generador usa un blueprint: el chunk no puede salir de la plantilla fija.
    pub fn uses_blueprint(&self) -> bool {
        self.generator.uses_blueprint()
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
    }

    /// Devuelve el ID numérico Bedrock del bioma 3D real en `(x, y, z)` (superficie o cueva).
    pub fn biome_at_3d(&self, x: i32, y: i32, z: i32) -> i32 {
        self.generator.biome_at_3d(x, y, z)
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

    pub fn get_liquid_layer1(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        self.liquid_layer1.get(&(x, y, z)).copied()
    }

    pub fn set_waterlogged(&mut self, x: i32, y: i32, z: i32, liquid_id: u32) {
        if !(-64..=319).contains(&y) || liquid_id == 0 || liquid_id == self.air_id {
            return;
        }
        self.liquid_layer1.insert((x, y, z), liquid_id);
    }

    pub fn clear_waterlogged(&mut self, x: i32, y: i32, z: i32) -> Option<u32> {
        self.liquid_layer1.remove(&(x, y, z))
    }

    pub fn liquid_layer1_map(&self) -> &HashMap<(i32, i32, i32), u32> {
        &self.liquid_layer1
    }

    pub fn liquid_layer1_map_mut(&mut self) -> &mut HashMap<(i32, i32, i32), u32> {
        &mut self.liquid_layer1
    }
}

/// Snapshot ligero de un chunk `(cx, cz)` para construir el payload fuera del Mutex global de `world_store()`.
pub struct ChunkBuildSnapshot {
    pub cx: i32,
    pub cz: i32,
    pub air_id: u32,
    pub generator: Box<dyn WorldGenerator>,
    pub overrides: Vec<((i32, i32, i32), u32)>,
    pub liquid_layer1: Vec<((i32, i32, i32), u32)>,
}

impl ChunkBuildSnapshot {
    pub fn build_chunk_payload_for_dim(&self, biome_fallback: i32, dim_id: i32) -> Vec<u8> {
        let (sub_start, sub_end, biome_sections) = match dim_id {
            1 => (0i8, 7i8, 8usize),
            2 => (0i8, 15i8, 16usize),
            _ => (-4i8, 19i8, 24usize),
        };
        let min_y = i32::from(sub_start) * 16;
        let max_y = i32::from(sub_end) * 16 + 15;
        let height = (max_y - min_y + 1) as usize;
        let base_x = self.cx * 16;
        let base_z = self.cz * 16;

        // 1. Precálculo único de las 256 columnas (bloque base + bioma real), sin HashMap por voxel.
        let mut columns = vec![self.air_id; 256 * height];
        let mut col_biomes = [biome_fallback; 256];
        for lx in 0..16usize {
            for lz in 0..16usize {
                let col_idx = (lx << 4) | lz;
                let start = col_idx * height;
                let col_slice = &mut columns[start..start + height];
                let real_biome = self.generator.fill_chunk_column(
                    base_x + lx as i32,
                    base_z + lz as i32,
                    min_y,
                    max_y,
                    col_slice,
                );
                col_biomes[col_idx] = if dim_id == 0 {
                    real_biome
                } else {
                    biome_fallback.max(real_biome)
                };
            }
        }

        // 2. Aplicar overrides dispersos de este chunk directamente al buffer precalculado.
        for &((wx, wy, wz), bid) in &self.overrides {
            if (min_y..=max_y).contains(&wy) {
                let lx = (wx - base_x) as usize;
                let lz = (wz - base_z) as usize;
                if lx < 16 && lz < 16 {
                    let col_idx = (lx << 4) | lz;
                    columns[col_idx * height + (wy - min_y) as usize] =
                        if bid == 0 { self.air_id } else { bid };
                }
            }
        }

        // Indexar liquid_layer1 por subchunk en O(K) en vez de 4096 lookups por subchunk.
        let mut sub_liquids: HashMap<i8, Vec<(usize, u32)>> = HashMap::new();
        for &((wx, wy, wz), lid) in &self.liquid_layer1 {
            if (min_y..=max_y).contains(&wy) {
                let lx = (wx - base_x) as usize;
                let lz = (wz - base_z) as usize;
                if lx < 16 && lz < 16 {
                    let sub_y = wy.div_euclid(16) as i8;
                    let ly = wy.rem_euclid(16) as usize;
                    let idx = (lx << 8) | (lz << 4) | ly;
                    sub_liquids.entry(sub_y).or_default().push((idx, lid));
                }
            }
        }

        let mut out = Vec::with_capacity(19200);
        for sub_y in sub_start..=sub_end {
            let sub_y_offset = (i32::from(sub_y) * 16 - min_y) as usize;
            let layer1_entries = sub_liquids.get(&sub_y);
            let has_layer1 = layer1_entries.is_some_and(|v| !v.is_empty());

            out.push(0x09); // SubChunk v9
            out.push(if has_layer1 { 0x02 } else { 0x01 });
            out.push(sub_y as u8);

            // Capa 0: bloques desde el buffer precalculado
            write_subchunk_layer_from_fn(&mut out, |lx, lz, ly| {
                let col_idx = (lx << 4) | lz;
                columns[col_idx * height + sub_y_offset + ly]
            });

            // Capa 1 (waterlogging) solo si hay líquidos en este subchunk
            if let Some(entries) = layer1_entries {
                if !entries.is_empty() {
                    let mut l1 = [self.air_id; 4096];
                    for &(idx, lid) in entries {
                        l1[idx] = lid;
                    }
                    write_subchunk_layer_from_fn(&mut out, |lx, lz, ly| {
                        l1[(lx << 8) | (lz << 4) | ly]
                    });
                }
            }
        }

        // 3. Secciones de bioma 3D reales por subchunk (superficie vs biomas de cuevas según Y).
        let base_wx = self.cx * 16;
        let base_wz = self.cz * 16;
        let _ = &col_biomes;
        for sec_idx in 0..biome_sections {
            let sec_mid_y = (i32::from(sub_start) + sec_idx as i32) * 16 + 8;
            let mut sec_biomes = [0i32; 256];
            for lx in 0..16usize {
                for lz in 0..16usize {
                    let b3d = self.generator.biome_at_3d(
                        base_wx + lx as i32,
                        sec_mid_y,
                        base_wz + lz as i32,
                    );
                    sec_biomes[(lx << 4) | lz] = if dim_id == 0 {
                        b3d
                    } else {
                        biome_fallback.max(b3d)
                    };
                }
            }
            let first_biome = sec_biomes[0];
            let uniform = sec_biomes.iter().all(|&b| b == first_biome);
            if uniform {
                out.push(0x01);
                encode_varuint32(zigzag32(first_biome), &mut out);
            } else {
                let mut b_palette: Vec<i32> = Vec::with_capacity(8);
                let mut b_map: HashMap<i32, u16> = HashMap::with_capacity(8);
                let mut col_p_idx = [0u16; 256];
                for (c_i, &b) in sec_biomes.iter().enumerate() {
                    let p_idx = if let Some(&idx) = b_map.get(&b) {
                        idx
                    } else {
                        let idx = b_palette.len() as u16;
                        b_palette.push(b);
                        b_map.insert(b, idx);
                        idx
                    };
                    col_p_idx[c_i] = p_idx;
                }
                let bpb: u8 = match b_palette.len() {
                    0..=2 => 1,
                    3..=4 => 2,
                    5..=8 => 3,
                    9..=16 => 4,
                    17..=32 => 5,
                    33..=64 => 6,
                    65..=256 => 8,
                    _ => 16,
                };
                let blocks_per_word = 32usize / usize::from(bpb);
                let words_count = 4096usize.div_ceil(blocks_per_word);
                let mask = (1u32 << bpb) - 1;
                out.push((bpb << 1) | 1);
                let mut indices = [0u16; 4096];
                for lx in 0..16usize {
                    for lz in 0..16usize {
                        let p_idx = col_p_idx[(lx << 4) | lz];
                        let base = (lx << 8) | (lz << 4);
                        for ly in 0..16usize {
                            indices[base | ly] = p_idx;
                        }
                    }
                }
                for w in 0..words_count {
                    let mut word = 0u32;
                    let base_i = w * blocks_per_word;
                    for slot in 0..blocks_per_word {
                        if let Some(&p_idx) = indices.get(base_i + slot) {
                            word |= (u32::from(p_idx) & mask) << (slot * usize::from(bpb));
                        }
                    }
                    out.extend_from_slice(&word.to_le_bytes());
                }
                encode_varuint32(zigzag32(b_palette.len() as i32), &mut out);
                for &bid in &b_palette {
                    encode_varuint32(zigzag32(bid), &mut out);
                }
            }
        }
        out.push(0x00); // border_blocks = 0
        out
    }
}

fn write_subchunk_layer_from_fn<F>(out: &mut Vec<u8>, mut get_id: F)
where
    F: FnMut(usize, usize, usize) -> u32,
{
    let mut palette: Vec<u32> = Vec::with_capacity(8);
    let mut palette_map: HashMap<u32, u16> = HashMap::with_capacity(8);
    let mut indices = [0u16; 4096];

    for lx in 0..16usize {
        for lz in 0..16usize {
            for ly in 0..16usize {
                let id = get_id(lx, lz, ly);
                let p_idx = if let Some(&idx) = palette_map.get(&id) {
                    idx
                } else {
                    let idx = palette.len() as u16;
                    palette.push(id);
                    palette_map.insert(id, idx);
                    idx
                };
                indices[(lx << 8) | (lz << 4) | ly] = p_idx;
            }
        }
    }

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
    let blocks_per_word = 32usize / usize::from(bits_per_block);
    let words_count = 4096usize.div_ceil(blocks_per_word);

    out.push((bits_per_block << 1) | 1);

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
                word |= (u32::from(p_idx) & mask) << (slot * usize::from(bits_per_block));
            }
        }
        out.extend_from_slice(&word.to_le_bytes());
    }

    encode_varuint32(zigzag32(palette.len() as i32), out);
    for &pid in &palette {
        encode_varuint32(zigzag32(pid as i32), out);
    }
}

impl ChunkStore {
    /// Captura un snapshot ligero del chunk `(cx, cz)` para construir su payload fuera del lock global.
    pub fn snapshot_chunk_build(&self, cx: i32, cz: i32) -> ChunkBuildSnapshot {
        let min_x = cx * 16;
        let max_x = min_x + 15;
        let min_z = cz * 16;
        let max_z = min_z + 15;
        let overrides = self
            .overrides
            .iter()
            .filter(|(&(x, _, z), _)| (min_x..=max_x).contains(&x) && (min_z..=max_z).contains(&z))
            .map(|(&pos, &id)| (pos, id))
            .collect();
        let liquid_layer1 = self
            .liquid_layer1
            .iter()
            .filter(|(&(x, _, z), _)| (min_x..=max_x).contains(&x) && (min_z..=max_z).contains(&z))
            .map(|(&pos, &id)| (pos, id))
            .collect();
        ChunkBuildSnapshot {
            cx,
            cz,
            air_id: self.air_id,
            generator: self.generator.clone_box(),
            overrides,
            liquid_layer1,
        }
    }

    /// Serializa un chunk `(cx, cz)` completo (subchunks + biomas reales + border_blocks=0)
    /// directamente desde `ChunkStore` (generador + overrides).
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
        self.snapshot_chunk_build(cx, cz)
            .build_chunk_payload_for_dim(biome_id, dim_id)
    }
}

/// Traduce un ID numérico de bioma Bedrock a un nombre legible para logs y `/biome`.
pub fn biome_id_name(id: i32) -> &'static str {
    match id {
        0 => "ocean",
        1 => "plains",
        2 => "desert",
        3 => "windswept_hills",
        4 => "forest",
        5 => "taiga",
        6 => "swampland",
        7 => "river",
        8 => "nether_wastes",
        9 => "the_end",
        10 => "frozen_ocean",
        12 => "snowy_plains",
        14 => "mushroom_fields",
        16 => "beach",
        21 => "jungle",
        24 => "deep_ocean",
        27 => "birch_forest",
        29 => "dark_forest",
        35 => "savanna",
        37 => "badlands",
        40 => "warm_ocean",
        46 => "cold_ocean",
        178 => "soul_sand_valley",
        179 => "crimson_forest",
        180 => "warped_forest",
        181 => "basalt_deltas",
        182 => "meadow",
        183 => "grove",
        184 => "snowy_slopes",
        185 => "jagged_peaks",
        186 => "frozen_peaks",
        187 => "lush_caves",
        188 => "dripstone_caves",
        189 => "deep_dark",
        190 => "mangrove_swamp",
        191 => "mangrove_swamp_alt",
        192 => "cherry_grove",
        193 => "pale_garden",
        194 => "ice_caves",
        195 => "sulfur_caves",
        196 => "dappled_forest",
        _ => "unknown",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChunkCacheFormat {
    Bedrock,
    Java,
}

type ChunkCacheKey = (i32, i32, i32, ChunkCacheFormat);

/// Caché LRU acotada en RAM de payloads de chunks ya serializados/comprimidos.
#[derive(Debug)]
pub struct ChunkPayloadCache {
    max_entries: usize,
    order: VecDeque<ChunkCacheKey>,
    map: HashMap<ChunkCacheKey, Vec<u8>>,
    hits: u64,
    misses: u64,
}

impl ChunkPayloadCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(9),
            order: VecDeque::new(),
            map: HashMap::new(),
            hits: 0,
            misses: 0,
        }
    }

    pub fn for_tier(tier: crate::config::HardwareTier) -> Self {
        let cap = match tier {
            crate::config::HardwareTier::Eco | crate::config::HardwareTier::Auto => 64,
            crate::config::HardwareTier::Standard => 128,
            crate::config::HardwareTier::Full => 256,
        };
        Self::new(cap)
    }

    pub fn set_max_entries(&mut self, max_entries: usize) {
        self.max_entries = max_entries.max(9);
        while self.map.len() > self.max_entries {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn capacity(&self) -> usize {
        self.max_entries
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn stats(&self) -> (u64, u64) {
        (self.hits, self.misses)
    }

    pub fn clear(&mut self) {
        self.order.clear();
        self.map.clear();
    }

    pub fn get(
        &mut self,
        dim_id: i32,
        cx: i32,
        cz: i32,
        format: ChunkCacheFormat,
    ) -> Option<Vec<u8>> {
        let key = (dim_id, cx, cz, format);
        if let Some(bytes) = self.map.get(&key).cloned() {
            self.hits = self.hits.saturating_add(1);
            if let Some(pos) = self.order.iter().position(|k| *k == key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            Some(bytes)
        } else {
            self.misses = self.misses.saturating_add(1);
            None
        }
    }

    pub fn insert(
        &mut self,
        dim_id: i32,
        cx: i32,
        cz: i32,
        format: ChunkCacheFormat,
        payload: Vec<u8>,
    ) {
        let key = (dim_id, cx, cz, format);
        if self.map.contains_key(&key) {
            if let Some(pos) = self.order.iter().position(|k| *k == key) {
                self.order.remove(pos);
            }
        } else {
            while self.map.len() >= self.max_entries {
                if let Some(oldest) = self.order.pop_front() {
                    self.map.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        self.order.push_back(key);
        self.map.insert(key, payload);
    }

    pub fn invalidate_chunk(&mut self, dim_id: i32, cx: i32, cz: i32) {
        for fmt in [ChunkCacheFormat::Bedrock, ChunkCacheFormat::Java] {
            let key = (dim_id, cx, cz, fmt);
            if self.map.remove(&key).is_some() {
                if let Some(pos) = self.order.iter().position(|k| *k == key) {
                    self.order.remove(pos);
                }
            }
        }
    }

    pub fn invalidate_block(&mut self, dim_id: i32, bx: i32, bz: i32) {
        self.invalidate_chunk(dim_id, bx.div_euclid(16), bz.div_euclid(16));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TickingArea {
    pub name: String,
    pub dim_id: i32,
    pub min_cx: i32,
    pub max_cx: i32,
    pub min_cz: i32,
    pub max_cz: i32,
}

impl TickingArea {
    pub fn contains_chunk(&self, dim_id: i32, cx: i32, cz: i32) -> bool {
        self.dim_id == dim_id
            && (self.min_cx..=self.max_cx).contains(&cx)
            && (self.min_cz..=self.max_cz).contains(&cz)
    }
}

/// Administrador de `/tickingarea` acotado por `HardwareTier`.
#[derive(Debug, Default)]
pub struct TickingAreaManager {
    max_areas: usize,
    areas: Vec<TickingArea>,
}

impl TickingAreaManager {
    pub fn for_tier(tier: crate::config::HardwareTier) -> Self {
        let max_areas = match tier {
            crate::config::HardwareTier::Eco | crate::config::HardwareTier::Auto => 2,
            crate::config::HardwareTier::Standard => 4,
            crate::config::HardwareTier::Full => 8,
        };
        Self {
            max_areas,
            areas: Vec::new(),
        }
    }

    pub fn set_max_areas(&mut self, max_areas: usize) {
        self.max_areas = max_areas.max(1);
    }

    pub fn max_areas(&self) -> usize {
        self.max_areas
    }

    pub fn add(
        &mut self,
        name: &str,
        dim_id: i32,
        cx1: i32,
        cz1: i32,
        cx2: i32,
        cz2: i32,
    ) -> Result<TickingArea, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("El nombre de la tickingarea no puede estar vacío.".to_string());
        }
        let cap = self.max_areas.max(1);
        if self.areas.len() >= cap {
            return Err(format!(
                "Límite de tickingareas alcanzado ({}/{} para el tier actual).",
                self.areas.len(),
                cap
            ));
        }
        if self
            .areas
            .iter()
            .any(|a| a.name.eq_ignore_ascii_case(trimmed))
        {
            return Err(format!("Ya existe una tickingarea llamada '{}'.", trimmed));
        }
        let min_cx = cx1.min(cx2);
        let max_cx = cx1.max(cx2).min(min_cx.saturating_add(3));
        let min_cz = cz1.min(cz2);
        let max_cz = cz1.max(cz2).min(min_cz.saturating_add(3));
        let area = TickingArea {
            name: trimmed.to_string(),
            dim_id,
            min_cx,
            max_cx,
            min_cz,
            max_cz,
        };
        self.areas.push(area.clone());
        Ok(area)
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.areas.len();
        self.areas
            .retain(|a| !a.name.eq_ignore_ascii_case(name.trim()));
        self.areas.len() != before
    }

    pub fn list(&self) -> &[TickingArea] {
        &self.areas
    }

    pub fn is_chunk_ticking(&self, dim_id: i32, cx: i32, cz: i32) -> bool {
        self.areas.iter().any(|a| a.contains_chunk(dim_id, cx, cz))
    }

    pub fn active_chunks_in_dim(&self, dim_id: i32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for a in &self.areas {
            if a.dim_id != dim_id {
                continue;
            }
            for cx in a.min_cx..=a.max_cx {
                for cz in a.min_cz..=a.max_cz {
                    if !out.contains(&(cx, cz)) {
                        out.push((cx, cz));
                    }
                }
            }
        }
        out
    }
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
                } else if b == Biome::Ocean && gen.base_block(x, 62, z) == 9 {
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
    fn ocean_sub_biomes_and_waterlogging_layer1_roundtrip() {
        let mut saw_sub = std::collections::HashSet::new();
        for x in (-640..=640).step_by(32) {
            for z in (-640..=640).step_by(32) {
                let b = OverworldGenerator::biome_at_seed(777, x, z);
                if b.is_ocean() {
                    saw_sub.insert(b);
                }
            }
        }
        assert!(
            saw_sub.len() >= 3,
            "deben generarse múltiples sub-biomas oceánicos (vistos={})",
            saw_sub.len()
        );

        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        store.set_block(2, 64, 3, 99);
        store.set_waterlogged(2, 64, 3, 86);
        assert_eq!(store.get_liquid_layer1(2, 64, 3), Some(86));
        let payload = store.build_chunk_payload(0, 0, 0);
        assert!(payload.len() > 100);
        assert_eq!(store.clear_waterlogged(2, 64, 3), Some(86));
        assert_eq!(store.get_liquid_layer1(2, 64, 3), None);
    }

    #[test]
    fn ola32_biomes_caves_and_deepslate_ores_work() {
        let mut gen = OverworldGenerator::new(2026, 0, 7, 1, 2)
            .with_survival_blocks(10, 11, 20, 21, 22)
            .with_ola32_blocks(
                30,
                23,
                24,
                25,
                26,
                27,
                [40, 41, 42, 43, 44, 45, 46, 47],
                50,
                51,
                52,
                53,
                54,
                55,
                60,
                61,
                62,
                63,
                64,
            );
        gen.coal_ore_id = 20;
        let mut saw_deepslate = false;
        let mut saw_deep_ore = false;
        for x in -16..=16 {
            for z in -16..=16 {
                let b = gen.base_block(x, -20, z);
                if b == 30 {
                    saw_deepslate = true;
                }
                if (40..=47).contains(&b) {
                    saw_deep_ore = true;
                }
            }
        }
        assert!(saw_deepslate);
        assert!(saw_deep_ore);

        let mut saw_caves = std::collections::HashSet::new();
        for x in (-512..=512).step_by(32) {
            for z in (-512..=512).step_by(32) {
                saw_caves.insert(OverworldGenerator::cave_biome_at_seed(2026, x, -20, z));
            }
        }
        assert!(saw_caves.contains(&CaveBiome::DeepDark));
        assert!(saw_caves.len() >= 2);
        let mut saw_deep_cave = false;
        for x in 8..=64 {
            for z in 8..=64 {
                if gen.is_cave(x, -24, z) {
                    saw_deep_cave = true;
                    break;
                }
            }
            if saw_deep_cave {
                break;
            }
        }
        assert!(saw_deep_cave, "DeepDark debe tallar cuevas en y <= -8");
    }

    #[test]
    fn rivers_and_deep_aquifers_generate_deterministically_preserving_spawn() {
        let mut gen = OverworldGenerator::new(77777, 0, 7, 1, 2).with_lava_aquifer(11);
        gen.water_id = 9;
        gen.sand_id = 12;

        // Spawn (0, 0) remains Plains at y=63
        assert_eq!(gen.biome_at(0, 0), Biome::Plains);
        assert_eq!(gen.surface_y(0, 0), 63);

        let mut saw_river = false;
        let mut saw_water_aquifer = false;
        let mut saw_lava_aquifer = false;
        'outer: for x in (-512..=512).step_by(4) {
            for z in (-512..=512).step_by(4) {
                if gen.biome_at(x, z) == Biome::River {
                    saw_river = true;
                    assert_eq!(gen.base_block(x, 62, z), 9);
                }
                if gen.base_block(x, -24, z) == 9 {
                    saw_water_aquifer = true;
                }
                if gen.base_block(x, -52, z) == 11 {
                    saw_lava_aquifer = true;
                }
                if saw_river && saw_water_aquifer && saw_lava_aquifer {
                    break 'outer;
                }
            }
        }
        assert!(saw_river, "debe generar ríos continuos");
        assert!(saw_water_aquifer, "debe generar acuíferos de agua en y < 0");
        assert!(saw_lava_aquifer, "debe generar acuíferos de lava profundos");
    }

    #[test]
    fn chunk_payload_cache_lru_tiers_and_invalidation_work() {
        let eco = ChunkPayloadCache::for_tier(crate::config::HardwareTier::Eco);
        assert_eq!(eco.capacity(), 64);
        assert_eq!(
            ChunkPayloadCache::for_tier(crate::config::HardwareTier::Standard).capacity(),
            128
        );
        assert_eq!(
            ChunkPayloadCache::for_tier(crate::config::HardwareTier::Full).capacity(),
            256
        );

        let mut small = ChunkPayloadCache::new(9);
        for i in 0..10 {
            small.insert(0, i, 0, ChunkCacheFormat::Bedrock, vec![i as u8]);
        }
        assert_eq!(small.len(), 9);
        assert!(small.get(0, 0, 0, ChunkCacheFormat::Bedrock).is_none());
        assert_eq!(small.get(0, 1, 0, ChunkCacheFormat::Bedrock), Some(vec![1]));
        // Invalidar bloque en (-1, 64, 0) limpia chunk (-1, 0), pero bloque (16, 64, 0) limpia chunk (1, 0)
        small.invalidate_block(0, 16, 0);
        assert!(small.get(0, 1, 0, ChunkCacheFormat::Bedrock).is_none());
    }

    #[test]
    fn ticking_area_manager_respects_tier_quota_and_remove() {
        let mut mgr = TickingAreaManager::for_tier(crate::config::HardwareTier::Eco);
        assert_eq!(mgr.max_areas(), 2);
        assert!(mgr.add("iron_farm", 0, 0, 0, 1, 1).is_ok());
        assert!(mgr.is_chunk_ticking(0, 1, 1));
        assert!(mgr.add("crop_farm", 0, 4, 4, 5, 5).is_ok());
        assert!(mgr.add("overflow", 0, 8, 8, 9, 9).is_err());
        assert!(mgr.remove("iron_farm"));
        assert!(!mgr.is_chunk_ticking(0, 1, 1));
    }

    #[test]
    fn overworld_3d_biomes_serialize_distinct_surface_and_cave_sections() {
        let gen = OverworldGenerator::new(12345, 0, 7, 1, 2);
        let mut saw_ice = false;
        let mut saw_sulfur = false;
        let mut saw_dappled = false;
        let mut deep_chunk = None;
        'search: for cx in -32..=32 {
            for cz in -32..=32 {
                let wx = cx * 16 + 8;
                let wz = cz * 16 + 8;
                match OverworldGenerator::cave_biome_at_seed(12345, wx, 24, wz) {
                    CaveBiome::IceCaves => saw_ice = true,
                    CaveBiome::DappledForest => saw_dappled = true,
                    _ => {}
                }
                if OverworldGenerator::cave_biome_at_seed(12345, wx, -24, wz)
                    == CaveBiome::SulfurCaves
                {
                    saw_sulfur = true;
                    if deep_chunk.is_none() {
                        deep_chunk = Some((cx, cz));
                    }
                }
                if saw_ice && saw_sulfur && saw_dappled && deep_chunk.is_some() {
                    break 'search;
                }
            }
        }
        assert!(saw_ice || saw_sulfur || saw_dappled);
        let (dcx, dcz) = deep_chunk.unwrap_or((10, 10));
        assert_ne!(
            gen.biome_at_3d(dcx * 16 + 8, -24, dcz * 16 + 8),
            gen.biome_at_3d(dcx * 16 + 8, 72, dcz * 16 + 8)
        );
        let store = ChunkStore::new(0, Box::new(gen));
        assert_ne!(
            store.biome_at_3d(dcx * 16 + 8, -24, dcz * 16 + 8),
            store.biome_at_3d(dcx * 16 + 8, 72, dcz * 16 + 8)
        );
        let cave_id = store.biome_at_3d(dcx * 16 + 8, -24, dcz * 16 + 8);
        assert_ne!(biome_id_name(cave_id), "unknown");
        let payload = store.build_chunk_payload_for_dim(dcx, dcz, 1, 0);
        assert!(payload.len() > 200);
    }

    #[test]
    fn chunk_store_biome_at_3d_reports_cave_and_dimension_biomes() {
        let mut store = ChunkStore::new(0, Box::new(OverworldGenerator::new(20260401, 0, 1, 2, 3)));
        let mut found_cave = false;
        'outer: for x in (-512..=512).step_by(32) {
            for z in (-512..=512).step_by(32) {
                let surf = store.biome_at_3d(x, 72, z);
                let deep = store.biome_at_3d(x, -32, z);
                if surf != deep && (187..=196).contains(&deep) {
                    found_cave = true;
                    assert_ne!(biome_id_name(deep), "unknown");
                    break 'outer;
                }
            }
        }
        assert!(
            found_cave,
            "se esperaba al menos un bioma de cueva 3D distinto en Overworld"
        );

        // Verificar también Nether y End vía NetherGenerator/TheEndGenerator en ChunkStore.
        let nether = ChunkStore::new(
            0,
            Box::new(crate::dimensions::NetherGenerator::new(
                20260401, 0, 1, 2, 3, 4,
            )),
        );
        let nb = nether.biome_at_3d(16, 48, 16);
        assert!(nb == 8 || (178..=181).contains(&nb), "nether biome id={nb}");
        assert_ne!(biome_id_name(nb), "unknown");

        let end = ChunkStore::new(
            0,
            Box::new(crate::dimensions::TheEndGenerator::new(0, 1, 2)),
        );
        assert_eq!(end.biome_at_3d(0, 64, 0), 9);
        assert_eq!(biome_id_name(9), "the_end");
        let _ = &mut store;
    }

    #[test]
    fn world_blueprint_superflat_vs_amplified_produces_distinct_terrain() {
        let air = crate::redstone::block_state_hash_nbtx_props("minecraft:air", &[]);
        let bedrock = crate::redstone::block_state_hash_nbtx_props("minecraft:bedrock", &[]);
        let gold = crate::redstone::block_state_hash_nbtx_props("minecraft:gold_block", &[]);
        let glass = crate::redstone::block_state_hash_nbtx_props("minecraft:glass", &[]);
        let sandstone = crate::redstone::block_state_hash_nbtx_props("minecraft:sandstone", &[]);

        let flat_bp = crate::packs::WorldBlueprint {
            id: "superflat_custom".to_string(),
            terrain: crate::packs::TerrainBlueprint {
                preset: crate::packs::WorldPreset::Superflat,
                flat_layers: Some(vec![
                    "minecraft:bedrock".to_string(),
                    "minecraft:gold_block".to_string(),
                    "minecraft:glass".to_string(),
                    "minecraft:sandstone".to_string(),
                ]),
                ..Default::default()
            },
            ..Default::default()
        };
        let flat_gen = OverworldGenerator::new(12345, air, bedrock, 2, 3).with_blueprint(&flat_bp);
        assert_eq!(flat_gen.surface_y(0, 0), -61);
        assert_eq!(flat_gen.surface_y(40, -35), -61);
        assert_eq!(flat_gen.base_block(40, -64, -35), bedrock);
        assert_eq!(flat_gen.base_block(40, -63, -35), gold);
        assert_eq!(flat_gen.base_block(40, -62, -35), glass);
        assert_eq!(flat_gen.base_block(40, -61, -35), sandstone);
        assert_eq!(flat_gen.base_block(40, -60, -35), air);

        let mut col = vec![0u32; 6];
        flat_gen.fill_chunk_column(40, -35, -64, -59, &mut col);
        assert_eq!(col, vec![bedrock, gold, glass, sandstone, air, air]);

        let amp_bp = crate::packs::WorldBlueprint {
            id: "amplified".to_string(),
            terrain: crate::packs::TerrainBlueprint {
                preset: crate::packs::WorldPreset::Amplified,
                base_height: 76,
                height_scale: 2.35,
                ..Default::default()
            },
            ..Default::default()
        };
        let amp_gen = OverworldGenerator::new(12345, air, bedrock, 2, 3).with_blueprint(&amp_bp);
        let amp_h = amp_gen.surface_y(40, -35);
        assert!(amp_h >= 76, "amplified height={} should be >= 76", amp_h);
        assert_ne!(amp_h, -61);
    }

    #[test]
    fn world_blueprint_presets_and_params_work_end_to_end() {
        let air = crate::redstone::block_state_hash_nbtx_props("minecraft:air", &[]);
        let bedrock = crate::redstone::block_state_hash_nbtx_props("minecraft:bedrock", &[]);
        let stone = crate::redstone::block_state_hash_nbtx_props("minecraft:stone", &[]);
        let dirt = crate::redstone::block_state_hash_nbtx_props("minecraft:dirt", &[]);
        let sand = crate::redstone::block_state_hash_nbtx_props("minecraft:sand", &[]);
        let sandstone = crate::redstone::block_state_hash_nbtx_props("minecraft:sandstone", &[]);
        let water = crate::redstone::block_state_hash_nbtx_props(
            "minecraft:water",
            &[crate::redstone::NbtProp::Int("liquid_depth", 0)],
        );
        let emerald_block =
            crate::redstone::block_state_hash_nbtx_props("minecraft:emerald_block", &[]);

        // 1. VoidSkyblock: isla central en (0,63,0), vacío fuera de (-3..=3)
        let sky_bp = crate::packs::WorldBlueprint {
            id: "sky".to_string(),
            terrain: crate::packs::TerrainBlueprint {
                preset: crate::packs::WorldPreset::VoidSkyblock,
                allowed_biomes: vec!["plains".to_string()],
                ..Default::default()
            },
            ..Default::default()
        };
        let sky_gen =
            OverworldGenerator::new(77, air, bedrock, stone, dirt).with_blueprint(&sky_bp);
        assert_eq!(sky_gen.base_block(0, 60, 0), bedrock);
        assert_eq!(sky_gen.base_block(0, 62, 0), stone);
        assert_eq!(sky_gen.base_block(0, 63, 0), dirt);
        assert_eq!(sky_gen.base_block(32, 63, 32), air);
        let mut sky_col = vec![0u32; 5];
        sky_gen.fill_chunk_column(32, 32, 60, 64, &mut sky_col);
        assert_eq!(sky_col, vec![air, air, air, air, air]);

        // 2. SingleBiome + caves_enabled=false + aquifers_enabled=false + tree_chance=0 + ores custom
        let custom_bp = crate::packs::WorldBlueprint {
            id: "desert_rich".to_string(),
            terrain: crate::packs::TerrainBlueprint {
                preset: crate::packs::WorldPreset::SingleBiome,
                caves_enabled: false,
                aquifers_enabled: false,
                tree_chance: 0.0,
                allowed_biomes: vec!["desert".to_string()],
                ..Default::default()
            },
            ores: vec![crate::packs::OreRule {
                block: "minecraft:emerald_block".to_string(),
                min_y: 10,
                max_y: 20,
                vein_size: 8,
                veins_per_chunk: 8,
                rarity: 1,
            }],
            ..Default::default()
        };
        let gen = OverworldGenerator::new(12345, air, bedrock, stone, dirt)
            .with_biome_blocks(sand, sandstone, water)
            .with_blueprint(&custom_bp);
        assert_eq!(gen.biome_at(0, 0), Biome::Desert);
        assert_eq!(gen.biome_at(240, -180), Biome::Desert);
        assert!(!gen.is_cave(40, 15, 40));
        assert_eq!(gen.base_block(40, 15, 40), emerald_block);
        assert_eq!(gen.base_block(40, 5, 40), stone);
    }

    #[test]
    fn malicious_world_blueprint_payload_is_clamped_without_panic() {
        let mut bp = crate::packs::WorldBlueprint::default();
        bp.terrain.bedrock_floor_y = -500;
        bp.terrain.build_limit_y = 2_000_000_000;
        bp.terrain.base_height = 1_000_000;
        bp.terrain.sea_level = -999_999;
        bp.terrain.height_scale = f64::NAN;
        bp.terrain.flat_layers = Some(vec!["minecraft:stone".to_string(); 2000]);
        bp.terrain.allowed_biomes = vec!["plains".to_string(); 200];
        bp.ores = (0..200)
            .map(|_| crate::packs::OreRule {
                block: "minecraft:stone".to_string(),
                min_y: 0,
                max_y: 16,
                ..Default::default()
            })
            .collect();

        let compiled = CompiledOverworldBlueprint::from_blueprint(&bp, 0);
        assert_eq!(compiled.bedrock_floor_y, -64);
        assert!(compiled.build_limit_y <= 320);
        assert!(compiled.build_limit_y >= compiled.bedrock_floor_y + 16);
        assert!(compiled.base_height > compiled.bedrock_floor_y);
        assert!(compiled.base_height <= compiled.build_limit_y - 4);
        assert!(compiled.sea_level >= compiled.bedrock_floor_y);
        assert!(compiled.sea_level < compiled.build_limit_y);
        assert_eq!(compiled.height_scale, 1.0);
        assert_eq!(compiled.flat_layers.len(), 384);
        assert_eq!(compiled.ores.len(), 64);
        assert_eq!(compiled.allowed_biomes.len(), 64);

        // Un Amplified legítimo (height_scale = 1.0) sigue recibiendo el default 2.2.
        let mut amp = crate::packs::WorldBlueprint::default();
        amp.terrain.preset = crate::packs::WorldPreset::Amplified;
        amp.terrain.height_scale = 1.0;
        let amp_compiled = CompiledOverworldBlueprint::from_blueprint(&amp, 0);
        assert_eq!(amp_compiled.height_scale, 2.2);
    }

    #[test]
    fn resolve_blueprint_block_id_validates_and_applies_default_props() {
        use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
        let air = 0xDEAD_BEEF;
        let stone = block_state_hash_nbtx_props("minecraft:stone", &[]);

        // Typo o nombre inventado: cae a stone, nunca a aire ni a un hash huerfano.
        assert_eq!(
            resolve_blueprint_block_id("minecraft:gold_blok", air),
            stone
        );
        assert_eq!(
            resolve_blueprint_block_id("minecraft:bloque_inventado", air),
            stone
        );
        assert_ne!(resolve_blueprint_block_id("minecraft:gold_blok", air), air);

        // Sin namespace se normaliza a minecraft:.
        assert_eq!(
            resolve_blueprint_block_id("gold_block", air),
            block_state_hash_nbtx_props("minecraft:gold_block", &[])
        );

        // Propiedades NBTX por defecto.
        assert_eq!(
            resolve_blueprint_block_id("minecraft:oak_log", air),
            block_state_hash_nbtx_props("minecraft:oak_log", &[NbtProp::Str("pillar_axis", "y")])
        );
        assert_eq!(
            resolve_blueprint_block_id("minecraft:deepslate", air),
            block_state_hash_nbtx_props("minecraft:deepslate", &[NbtProp::Str("pillar_axis", "y")])
        );
        assert_eq!(
            resolve_blueprint_block_id("minecraft:water", air),
            block_state_hash_nbtx_props("minecraft:water", &[NbtProp::Int("liquid_depth", 0)])
        );
    }

    #[test]
    fn amplified_keeps_oceans_and_rivers_below_sea_level() {
        use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
        let air = 0;
        let bedrock = 1;
        let stone = 2;
        let surface = 3;
        let sand = 4;
        let sandstone = 5;
        let water =
            block_state_hash_nbtx_props("minecraft:water", &[NbtProp::Int("liquid_depth", 0)]);

        let mut bp = crate::packs::WorldBlueprint::default();
        bp.terrain.preset = crate::packs::WorldPreset::Amplified;
        bp.terrain.base_height = 76;
        bp.terrain.height_scale = 2.35;
        bp.terrain.sea_level = 62;

        let gen = OverworldGenerator::new(2024, air, bedrock, stone, surface)
            .with_biome_blocks(sand, sandstone, water)
            .with_blueprint(&bp);

        let sea = 62;
        let mut terrestrial_ok = false;
        let mut aquatic = 0;
        for x in -64..=64 {
            for z in -64..=64 {
                let biome = gen.biome_at(x, z);
                let sy = gen.surface_y(x, z);
                if biome.is_ocean() || biome == Biome::River {
                    assert!(
                        sy < sea,
                        "bioma {:?} en ({},{}) con surface={} >= sea_level",
                        biome,
                        x,
                        z,
                        sy
                    );
                    let at_sea = gen.base_block(x, sea, z);
                    // FrozenOcean puede legitimamente devolver hielo en la superficie.
                    assert!(
                        at_sea == water || (biome == Biome::FrozenOcean && at_sea != air),
                        "sin agua en {:?} ({},{})",
                        biome,
                        x,
                        z
                    );
                    aquatic += 1;
                } else if sy >= bp.terrain.base_height {
                    terrestrial_ok = true;
                }
            }
        }
        assert!(aquatic > 0, "la semilla debe producir oceanos o rios");
        assert!(terrestrial_ok, "debe haber columnas terrestres >= 76");
    }

    #[test]
    fn superflat_spawn_chunk_is_not_the_flat_template() {
        let air = 0u32;
        let bedrock = 1u32;
        let stone = 2u32;
        let surface = 3u32;

        let mut bp = crate::packs::WorldBlueprint::default();
        bp.terrain.preset = crate::packs::WorldPreset::Superflat;
        bp.terrain.bedrock_floor_y = -64;
        bp.terrain.flat_layers = Some(vec![
            "minecraft:bedrock".to_string(),
            "minecraft:stone".to_string(),
            "minecraft:stone".to_string(),
            "minecraft:grass_block".to_string(),
        ]);

        let gen = OverworldGenerator::new(99, air, bedrock, stone, surface).with_blueprint(&bp);
        let store = ChunkStore::new(air, Box::new(gen));
        assert_eq!(store.spawn_surface_y(0, 0), -61);

        let custom = store
            .snapshot_chunk_build(0, 0)
            .build_chunk_payload_for_dim(1, 0);
        let template = crate::runtime::build_spawn_chunk_payload_nbtx();
        assert_ne!(
            custom, template,
            "el chunk (0,0) de Superflat no debe ser el template plano y=63"
        );
    }
}
