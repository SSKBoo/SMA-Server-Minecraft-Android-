use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorldPreset {
    #[default]
    Overworld,
    Superflat,
    Amplified,
    SingleBiome,
    VoidSkyblock,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TerrainBlueprint {
    pub preset: WorldPreset,
    pub sea_level: i32,
    pub base_height: i32,
    pub height_scale: f64,
    pub continent_freq: f64,
    pub erosion_freq: f64,
    pub caves_enabled: bool,
    pub cave_threshold: f64,
    pub aquifers_enabled: bool,
    pub tree_chance: f64,
    pub allowed_biomes: Vec<String>,
    pub bedrock_floor_y: i32,
    pub build_limit_y: i32,
    pub flat_layers: Option<Vec<String>>,
}

impl Default for TerrainBlueprint {
    fn default() -> Self {
        Self {
            preset: WorldPreset::Overworld,
            sea_level: 62,
            base_height: 61,
            height_scale: 1.0,
            continent_freq: 0.008,
            erosion_freq: 0.02,
            caves_enabled: true,
            cave_threshold: 0.72,
            aquifers_enabled: true,
            tree_chance: 0.45,
            allowed_biomes: Vec::new(),
            bedrock_floor_y: -64,
            build_limit_y: 319,
            flat_layers: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BiomeRule {
    pub id: String,
    pub surface_block: String,
    pub subsurface_block: String,
    pub tree_density: f64,
    pub cave_biome: String,
}

impl Default for BiomeRule {
    fn default() -> Self {
        Self {
            id: "plains".to_string(),
            surface_block: "minecraft:grass_block".to_string(),
            subsurface_block: "minecraft:dirt".to_string(),
            tree_density: 0.05,
            cave_biome: "lush_caves".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OreRule {
    pub block: String,
    pub min_y: i32,
    pub max_y: i32,
    pub vein_size: u8,
    pub veins_per_chunk: u8,
    pub rarity: u32,
}

impl Default for OreRule {
    fn default() -> Self {
        Self {
            block: "minecraft:iron_ore".to_string(),
            min_y: -24,
            max_y: 56,
            vein_size: 8,
            veins_per_chunk: 6,
            rarity: 0,
        }
    }
}

impl OreRule {
    pub fn effective_rarity(&self) -> u64 {
        if self.rarity > 0 {
            u64::from(self.rarity)
        } else {
            u64::from((128u32 / u32::from(self.veins_per_chunk).max(1)).clamp(8, 128))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct NetherBlueprint {
    pub lava_level: i32,
    pub floor_height: i32,
    pub ceiling_height: i32,
    pub quartz_rarity: u32,
    pub flat_layers: Option<Vec<String>>,
}

impl Default for NetherBlueprint {
    fn default() -> Self {
        Self {
            lava_level: 31,
            floor_height: 58,
            ceiling_height: 75,
            quartz_rarity: 41,
            flat_layers: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TheEndBlueprint {
    pub main_island_radius: i32,
    pub pillars_enabled: bool,
    pub outer_islands_enabled: bool,
    pub outer_island_radius: i32,
    pub flat_layers: Option<Vec<String>>,
}

impl Default for TheEndBlueprint {
    fn default() -> Self {
        Self {
            main_island_radius: 24,
            pillars_enabled: true,
            outer_islands_enabled: true,
            outer_island_radius: 14,
            flat_layers: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct StructuresBlueprint {
    pub trees_enabled: bool,
    pub villages_enabled: bool,
    pub dungeons_enabled: bool,
    pub ruined_portals_enabled: bool,
}

impl Default for StructuresBlueprint {
    fn default() -> Self {
        Self {
            trees_enabled: true,
            villages_enabled: true,
            dungeons_enabled: true,
            ruined_portals_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WorldRulesBlueprint {
    pub gamemode: String,
    pub difficulty: String,
    pub keep_inventory: bool,
    pub pvp: bool,
    pub day_cycle: bool,
}

impl Default for WorldRulesBlueprint {
    fn default() -> Self {
        Self {
            gamemode: "survival".to_string(),
            difficulty: "normal".to_string(),
            keep_inventory: false,
            pvp: true,
            day_cycle: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WorldBlueprint {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub seed: Option<i64>,
    pub terrain: TerrainBlueprint,
    pub biomes: Vec<BiomeRule>,
    pub ores: Vec<OreRule>,
    pub structures: StructuresBlueprint,
    pub rules: WorldRulesBlueprint,
    pub nether: Option<NetherBlueprint>,
    pub the_end: Option<TheEndBlueprint>,
}

impl Default for WorldBlueprint {
    fn default() -> Self {
        Self {
            schema_version: 1,
            id: "vanilla_26_60".to_string(),
            name: "Vanilla 26.60".to_string(),
            seed: None,
            terrain: TerrainBlueprint::default(),
            biomes: vec![
                BiomeRule::default(),
                BiomeRule {
                    id: "forest".to_string(),
                    surface_block: "minecraft:grass_block".to_string(),
                    subsurface_block: "minecraft:dirt".to_string(),
                    tree_density: 0.45,
                    cave_biome: "dripstone_caves".to_string(),
                },
            ],
            ores: Vec::new(),
            structures: StructuresBlueprint::default(),
            rules: WorldRulesBlueprint::default(),
            nether: None,
            the_end: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BedrockEditionPack {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub protocol_version: u32,
    pub game_version: String,
    pub motd_suffix: String,
    pub max_players: usize,
    pub view_distance: u8,
    pub simulation_distance: u8,
    pub via_version_min_protocol: u32,
    pub via_version_max_protocol: u32,
    pub gamerule_overrides: BTreeMap<String, String>,
    pub spawn_weight_overrides: BTreeMap<String, u32>,
}

impl Default for BedrockEditionPack {
    fn default() -> Self {
        let mut gamerules = BTreeMap::new();
        gamerules.insert("showcoordinates".to_string(), "true".to_string());
        let mut weights = BTreeMap::new();
        weights.insert("sheep".to_string(), 12);
        weights.insert("cow".to_string(), 10);
        Self {
            schema_version: 1,
            id: "bedrock_26_60_default".to_string(),
            name: "Bedrock 26.60 Default".to_string(),
            protocol_version: 2225,
            game_version: "1.26.60".to_string(),
            motd_suffix: String::new(),
            max_players: 10,
            view_distance: 8,
            simulation_distance: 4,
            via_version_min_protocol: 2100,
            via_version_max_protocol: 2400,
            gamerule_overrides: gamerules,
            spawn_weight_overrides: weights,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct JavaEditionPack {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub protocol_version: i32,
    pub game_version: String,
    pub brand: String,
    pub motd_description: String,
    pub max_players: usize,
    pub view_distance: u8,
    pub floodgate_prefix: String,
    pub floodgate_enabled: bool,
    pub via_version_min_protocol: i32,
    pub via_version_max_protocol: i32,
    pub block_translation_overrides: BTreeMap<String, String>,
}

impl Default for JavaEditionPack {
    fn default() -> Self {
        Self {
            schema_version: 1,
            id: "java_1_21_4_paper".to_string(),
            name: "Java 1.21.4 Paper".to_string(),
            protocol_version: 769,
            game_version: "1.21.4".to_string(),
            brand: "Paper".to_string(),
            motd_description: String::new(),
            max_players: 20,
            view_distance: 8,
            floodgate_prefix: ".".to_string(),
            floodgate_enabled: true,
            via_version_min_protocol: 763,
            via_version_max_protocol: 775,
            block_translation_overrides: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ActivePacksSelection {
    pub worlds: String,
    pub bedrock: String,
    pub java: String,
}

impl Default for ActivePacksSelection {
    fn default() -> Self {
        Self {
            worlds: "vanilla_26_60.bdworld.json".to_string(),
            bedrock: "bedrock_26_60_default.bdbedrock.json".to_string(),
            java: "java_1_21_4_paper.bdjava.json".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackSummary {
    pub filename: String,
    pub id: String,
    pub name: String,
    pub active: bool,
}

static ACTIVE_WORLD_BLUEPRINT: OnceLock<RwLock<Option<WorldBlueprint>>> = OnceLock::new();
static ACTIVE_BEDROCK_PACK: OnceLock<RwLock<BedrockEditionPack>> = OnceLock::new();
static ACTIVE_JAVA_PACK: OnceLock<RwLock<JavaEditionPack>> = OnceLock::new();
static ACTIVE_PACK_ENGINE_DIR: OnceLock<RwLock<String>> = OnceLock::new();

pub fn active_world_blueprint() -> Option<WorldBlueprint> {
    let lock = ACTIVE_WORLD_BLUEPRINT.get_or_init(|| RwLock::new(None));
    lock.read().ok().and_then(|g| g.clone())
}

pub fn set_active_world_blueprint(bp: Option<WorldBlueprint>) {
    let lock = ACTIVE_WORLD_BLUEPRINT.get_or_init(|| RwLock::new(None));
    if let Ok(mut g) = lock.write() {
        *g = bp;
    }
}

pub fn active_bedrock_pack() -> BedrockEditionPack {
    let lock = ACTIVE_BEDROCK_PACK.get_or_init(|| RwLock::new(BedrockEditionPack::default()));
    lock.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn set_active_bedrock_pack(pack: BedrockEditionPack) {
    let lock = ACTIVE_BEDROCK_PACK.get_or_init(|| RwLock::new(BedrockEditionPack::default()));
    if let Ok(mut g) = lock.write() {
        *g = pack;
    }
}

pub fn active_java_pack() -> JavaEditionPack {
    let lock = ACTIVE_JAVA_PACK.get_or_init(|| RwLock::new(JavaEditionPack::default()));
    lock.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn set_active_java_pack(pack: JavaEditionPack) {
    let lock = ACTIVE_JAVA_PACK.get_or_init(|| RwLock::new(JavaEditionPack::default()));
    if let Ok(mut g) = lock.write() {
        *g = pack;
    }
}

pub fn set_active_packs_engine_dir(engine_dir: &str) {
    let lock = ACTIVE_PACK_ENGINE_DIR.get_or_init(|| RwLock::new(String::new()));
    if let Ok(mut g) = lock.write() {
        *g = engine_dir.trim().to_string();
    }
}

pub fn current_packs_engine_dir() -> String {
    let lock = ACTIVE_PACK_ENGINE_DIR.get_or_init(|| RwLock::new(String::new()));
    lock.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn normalize_area(area: &str) -> Result<&'static str, String> {
    match area.trim().to_ascii_lowercase().as_str() {
        "worlds" | "world" => Ok("worlds"),
        "bedrock" => Ok("bedrock"),
        "java" => Ok("java"),
        other => Err(format!("área de pack inválida: {}", other)),
    }
}

pub fn validate_pack_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("nombre de archivo vacío".to_string());
    }
    if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("path traversal rechazado en nombre de pack".to_string());
    }
    if !trimmed.ends_with(".json") {
        return Err("el archivo debe terminar en .json".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
    {
        return Err("caracteres no permitidos en nombre de archivo".to_string());
    }
    Ok(trimmed.to_string())
}

fn packs_root(engine_dir: &str) -> Result<PathBuf, String> {
    let dir = engine_dir.trim();
    if dir.is_empty() {
        return Err("engine_dir vacío".to_string());
    }
    Ok(Path::new(dir).join("packs"))
}

fn area_dir(engine_dir: &str, area: &str) -> Result<PathBuf, String> {
    let canon_area = normalize_area(area)?;
    Ok(packs_root(engine_dir)?.join(canon_area))
}

fn write_if_missing<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| format!("serialize default pack: {}", e))?;
    fs::write(path, json).map_err(|e| format!("write {:?}: {}", path, e))
}

pub fn ensure_default_packs(engine_dir: &str) -> Result<(), String> {
    let worlds_dir = area_dir(engine_dir, "worlds")?;
    let bedrock_dir = area_dir(engine_dir, "bedrock")?;
    let java_dir = area_dir(engine_dir, "java")?;
    fs::create_dir_all(&worlds_dir).map_err(|e| format!("mkdir worlds: {}", e))?;
    fs::create_dir_all(&bedrock_dir).map_err(|e| format!("mkdir bedrock: {}", e))?;
    fs::create_dir_all(&java_dir).map_err(|e| format!("mkdir java: {}", e))?;

    let vanilla = WorldBlueprint::default();
    let amplified = WorldBlueprint {
        id: "amplified".to_string(),
        name: "Amplified Peaks".to_string(),
        terrain: TerrainBlueprint {
            preset: WorldPreset::Amplified,
            sea_level: 62,
            base_height: 76,
            height_scale: 2.35,
            continent_freq: 0.012,
            erosion_freq: 0.028,
            cave_threshold: 0.68,
            ..TerrainBlueprint::default()
        },
        ..WorldBlueprint::default()
    };
    let superflat = WorldBlueprint {
        id: "superflat_redstone".to_string(),
        name: "Superflat Redstone".to_string(),
        terrain: TerrainBlueprint {
            preset: WorldPreset::Superflat,
            sea_level: 0,
            base_height: 4,
            height_scale: 0.0,
            caves_enabled: false,
            aquifers_enabled: false,
            tree_chance: 0.0,
            bedrock_floor_y: -64,
            flat_layers: Some(vec![
                "minecraft:bedrock".to_string(),
                "minecraft:sandstone".to_string(),
                "minecraft:sandstone".to_string(),
                "minecraft:sandstone".to_string(),
            ]),
            ..TerrainBlueprint::default()
        },
        structures: StructuresBlueprint {
            trees_enabled: false,
            villages_enabled: false,
            dungeons_enabled: false,
            ruined_portals_enabled: false,
        },
        rules: WorldRulesBlueprint {
            gamemode: "creative".to_string(),
            difficulty: "peaceful".to_string(),
            keep_inventory: true,
            pvp: false,
            day_cycle: false,
        },
        ..WorldBlueprint::default()
    };
    let cave_survival = WorldBlueprint {
        id: "cave_survival".to_string(),
        name: "Cave Survival".to_string(),
        terrain: TerrainBlueprint {
            preset: WorldPreset::Overworld,
            sea_level: 40,
            base_height: 82,
            height_scale: 1.4,
            cave_threshold: 0.54,
            ..TerrainBlueprint::default()
        },
        ores: vec![
            OreRule {
                block: "minecraft:coal_ore".to_string(),
                min_y: -32,
                max_y: 96,
                vein_size: 14,
                veins_per_chunk: 12,
                rarity: 16,
            },
            OreRule {
                block: "minecraft:iron_ore".to_string(),
                min_y: -48,
                max_y: 72,
                vein_size: 10,
                veins_per_chunk: 10,
                rarity: 24,
            },
            OreRule {
                block: "minecraft:diamond_ore".to_string(),
                min_y: -60,
                max_y: 24,
                vein_size: 6,
                veins_per_chunk: 5,
                rarity: 48,
            },
        ],
        ..WorldBlueprint::default()
    };
    let void_skyblock = WorldBlueprint {
        id: "void_skyblock".to_string(),
        name: "Void Skyblock".to_string(),
        terrain: TerrainBlueprint {
            preset: WorldPreset::VoidSkyblock,
            sea_level: 0,
            base_height: 64,
            height_scale: 0.0,
            caves_enabled: false,
            aquifers_enabled: false,
            tree_chance: 0.0,
            allowed_biomes: vec!["plains".to_string()],
            ..TerrainBlueprint::default()
        },
        structures: StructuresBlueprint {
            trees_enabled: false,
            villages_enabled: false,
            dungeons_enabled: false,
            ruined_portals_enabled: false,
        },
        ..WorldBlueprint::default()
    };

    write_if_missing(&worlds_dir.join("vanilla_26_60.bdworld.json"), &vanilla)?;
    write_if_missing(&worlds_dir.join("amplified.bdworld.json"), &amplified)?;
    write_if_missing(
        &worlds_dir.join("superflat_redstone.bdworld.json"),
        &superflat,
    )?;
    write_if_missing(
        &worlds_dir.join("cave_survival.bdworld.json"),
        &cave_survival,
    )?;
    write_if_missing(
        &worlds_dir.join("void_skyblock.bdworld.json"),
        &void_skyblock,
    )?;

    let bedrock_def = BedrockEditionPack::default();
    write_if_missing(
        &bedrock_dir.join("bedrock_26_60_default.bdbedrock.json"),
        &bedrock_def,
    )?;

    let java_def = JavaEditionPack::default();
    write_if_missing(&java_dir.join("java_1_21_4_paper.bdjava.json"), &java_def)?;

    let active_path = packs_root(engine_dir)?.join("active_packs.json");
    write_if_missing(&active_path, &ActivePacksSelection::default())?;
    Ok(())
}

pub fn load_active_packs(engine_dir: &str) -> Result<ActivePacksSelection, String> {
    ensure_default_packs(engine_dir)?;
    let path = packs_root(engine_dir)?.join("active_packs.json");
    let raw = fs::read_to_string(&path).map_err(|e| format!("read active_packs: {}", e))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse active_packs: {}", e))
}

pub fn list_packs(engine_dir: &str, area: &str) -> Result<Vec<PackSummary>, String> {
    let canon_area = normalize_area(area)?;
    let sel = load_active_packs(engine_dir)?;
    let active_name = match canon_area {
        "worlds" => sel.worlds,
        "bedrock" => sel.bedrock,
        _ => sel.java,
    };
    let dir = area_dir(engine_dir, canon_area)?;
    let mut out = Vec::new();
    let entries = fs::read_dir(&dir).map_err(|e| format!("read_dir {:?}: {}", dir, e))?;
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().to_string();
        if !fname.ends_with(".json") {
            continue;
        }
        let raw = fs::read_to_string(entry.path()).unwrap_or_default();
        let (id, name) = match canon_area {
            "worlds" => serde_json::from_str::<WorldBlueprint>(&raw)
                .map(|p| (p.id, p.name))
                .unwrap_or_else(|_| (fname.clone(), fname.clone())),
            "bedrock" => serde_json::from_str::<BedrockEditionPack>(&raw)
                .map(|p| (p.id, p.name))
                .unwrap_or_else(|_| (fname.clone(), fname.clone())),
            _ => serde_json::from_str::<JavaEditionPack>(&raw)
                .map(|p| (p.id, p.name))
                .unwrap_or_else(|_| (fname.clone(), fname.clone())),
        };
        out.push(PackSummary {
            active: fname == active_name,
            filename: fname,
            id,
            name,
        });
    }
    out.sort_by(|a, b| a.filename.cmp(&b.filename));
    Ok(out)
}

pub fn read_pack(engine_dir: &str, area: &str, filename: &str) -> Result<String, String> {
    ensure_default_packs(engine_dir)?;
    let clean_name = validate_pack_filename(filename)?;
    let path = area_dir(engine_dir, area)?.join(clean_name);
    fs::read_to_string(&path).map_err(|e| format!("read_pack {:?}: {}", path, e))
}

pub(crate) fn validate_pack_schema(area: &str, content: &str) -> Result<(), String> {
    match area {
        "worlds" => {
            let p: WorldBlueprint = serde_json::from_str(content)
                .map_err(|e| format!("esquema .bdworld.json inválido: {}", e))?;
            if p.schema_version == 0 || p.id.trim().is_empty() {
                return Err("schema_version >= 1 e id requeridos".to_string());
            }
        }
        "bedrock" => {
            let p: BedrockEditionPack = serde_json::from_str(content)
                .map_err(|e| format!("esquema .bdbedrock.json inválido: {}", e))?;
            if p.schema_version == 0 || p.id.trim().is_empty() {
                return Err("schema_version >= 1 e id requeridos".to_string());
            }
        }
        _ => {
            let p: JavaEditionPack = serde_json::from_str(content)
                .map_err(|e| format!("esquema .bdjava.json inválido: {}", e))?;
            if p.schema_version == 0 || p.id.trim().is_empty() {
                return Err("schema_version >= 1 e id requeridos".to_string());
            }
        }
    }
    Ok(())
}

pub fn save_pack(
    engine_dir: &str,
    area: &str,
    filename: &str,
    content: &str,
) -> Result<String, String> {
    ensure_default_packs(engine_dir)?;
    let canon_area = normalize_area(area)?;
    let clean_name = validate_pack_filename(filename)?;
    validate_pack_schema(canon_area, content)?;
    let path = area_dir(engine_dir, canon_area)?.join(&clean_name);
    fs::write(&path, content).map_err(|e| format!("save_pack {:?}: {}", path, e))?;
    Ok(clean_name)
}

pub fn select_active_pack(
    engine_dir: &str,
    area: &str,
    filename: &str,
) -> Result<ActivePacksSelection, String> {
    // Entrada de usuario: limpiar el aviso anterior antes de releer.
    crate::storage::clear_blueprint_parse_warning();
    let canon_area = normalize_area(area)?;
    let clean_name = validate_pack_filename(filename)?;
    let target_path = area_dir(engine_dir, canon_area)?.join(&clean_name);
    if !target_path.exists() {
        return Err(format!(
            "el pack '{}' no existe en {}",
            clean_name, canon_area
        ));
    }
    let raw_target =
        fs::read_to_string(&target_path).map_err(|e| format!("read target pack: {}", e))?;
    validate_pack_schema(canon_area, &raw_target)?;

    let mut sel = load_active_packs(engine_dir)?;
    match canon_area {
        "worlds" => sel.worlds = clean_name,
        "bedrock" => sel.bedrock = clean_name,
        _ => sel.java = clean_name,
    }
    let active_path = packs_root(engine_dir)?.join("active_packs.json");
    let json =
        serde_json::to_string_pretty(&sel).map_err(|e| format!("serialize active_packs: {}", e))?;
    fs::write(&active_path, json).map_err(|e| format!("write active_packs: {}", e))?;
    let _ = reload_active_packs(engine_dir);
    Ok(sel)
}

pub fn load_selected_world_blueprint(engine_dir: &str) -> Option<WorldBlueprint> {
    let sel = match load_active_packs(engine_dir) {
        Ok(sel) => sel,
        Err(err) => {
            crate::storage::note_blueprint_parse_warning(format!(
                "active_packs en {}: {}",
                engine_dir, err
            ));
            return None;
        }
    };
    let raw = match read_pack(engine_dir, "worlds", &sel.worlds) {
        Ok(raw) => raw,
        Err(err) => {
            crate::storage::note_blueprint_parse_warning(format!(
                "no se pudo leer packs/worlds/{} en {}: {}",
                sel.worlds, engine_dir, err
            ));
            return None;
        }
    };
    match serde_json::from_str::<WorldBlueprint>(&raw) {
        Ok(bp) => Some(bp),
        Err(err) => {
            crate::storage::note_blueprint_parse_warning(format!(
                "JSON inválido en packs/worlds/{} en {}: {}",
                sel.worlds, engine_dir, err
            ));
            None
        }
    }
}

pub fn reload_active_packs(engine_dir: &str) -> Result<ActivePacksSelection, String> {
    set_active_packs_engine_dir(engine_dir);
    let sel = load_active_packs(engine_dir)?;

    match read_pack(engine_dir, "worlds", &sel.worlds) {
        Ok(raw_world) => match serde_json::from_str::<WorldBlueprint>(&raw_world) {
            Ok(bp) => set_active_world_blueprint(Some(bp)),
            Err(err) => crate::storage::note_blueprint_parse_warning(format!(
                "JSON inválido en packs/worlds/{} en {}: {}",
                sel.worlds, engine_dir, err
            )),
        },
        Err(err) => crate::storage::note_blueprint_parse_warning(format!(
            "no se pudo leer packs/worlds/{} en {}: {}",
            sel.worlds, engine_dir, err
        )),
    }
    if let Ok(raw_be) = read_pack(engine_dir, "bedrock", &sel.bedrock) {
        if let Ok(be) = serde_json::from_str::<BedrockEditionPack>(&raw_be) {
            set_active_bedrock_pack(be);
        }
    }
    if let Ok(raw_je) = read_pack(engine_dir, "java", &sel.java) {
        if let Ok(je) = serde_json::from_str::<JavaEditionPack>(&raw_je) {
            set_active_java_pack(je);
        }
    }
    Ok(sel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_engine_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bdr_packs_{}_{}",
            label,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn ensure_default_packs_seeds_without_overwriting_user_edits() {
        let dir = temp_engine_dir("seed");
        let dir_str = dir.to_str().unwrap();
        ensure_default_packs(dir_str).unwrap();

        let worlds = list_packs(dir_str, "worlds").unwrap();
        assert_eq!(worlds.len(), 5);
        assert!(worlds
            .iter()
            .any(|w| w.filename == "vanilla_26_60.bdworld.json"));
        assert!(worlds
            .iter()
            .any(|w| w.filename == "amplified.bdworld.json"));
        assert!(worlds
            .iter()
            .any(|w| w.filename == "superflat_redstone.bdworld.json"));
        assert!(worlds
            .iter()
            .any(|w| w.filename == "cave_survival.bdworld.json"));
        assert!(worlds
            .iter()
            .any(|w| w.filename == "void_skyblock.bdworld.json"));

        // Editar vanilla_26_60.bdworld.json y verificar que re-semillar NO lo sobrescribe
        let custom_vanilla = WorldBlueprint {
            name: "Mi Vanilla Editado".to_string(),
            ..WorldBlueprint::default()
        };
        save_pack(
            dir_str,
            "worlds",
            "vanilla_26_60.bdworld.json",
            &serde_json::to_string_pretty(&custom_vanilla).unwrap(),
        )
        .unwrap();

        ensure_default_packs(dir_str).unwrap();
        let reloaded: WorldBlueprint = serde_json::from_str(
            &read_pack(dir_str, "worlds", "vanilla_26_60.bdworld.json").unwrap(),
        )
        .unwrap();
        assert_eq!(reloaded.name, "Mi Vanilla Editado");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_path_traversal_and_malformed_json_fail_closed() {
        let dir = temp_engine_dir("fail_closed");
        let dir_str = dir.to_str().unwrap();
        ensure_default_packs(dir_str).unwrap();

        assert!(validate_pack_filename("../evil.json").is_err());
        assert!(validate_pack_filename("sub/evil.json").is_err());
        assert!(validate_pack_filename("bad\\evil.json").is_err());
        assert!(validate_pack_filename("not_json.txt").is_err());
        assert!(save_pack(dir_str, "worlds", "../evil.json", "{}").is_err());
        assert!(save_pack(dir_str, "bedrock", "bad.json", "{not-json").is_err());
        assert!(save_pack(
            dir_str,
            "java",
            "empty.json",
            r#"{"schema_version":0,"id":""}"#
        )
        .is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hot_reload_updates_active_bedrock_and_java_packs() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = temp_engine_dir("hot_reload");
        let dir_str = dir.to_str().unwrap();
        ensure_default_packs(dir_str).unwrap();

        let custom_be = BedrockEditionPack {
            id: "custom_be".to_string(),
            name: "Custom BE".to_string(),
            motd_suffix: " [VIP]".to_string(),
            ..BedrockEditionPack::default()
        };
        save_pack(
            dir_str,
            "bedrock",
            "custom_be.bdbedrock.json",
            &serde_json::to_string_pretty(&custom_be).unwrap(),
        )
        .unwrap();
        select_active_pack(dir_str, "bedrock", "custom_be.bdbedrock.json").unwrap();
        assert_eq!(active_bedrock_pack().motd_suffix, " [VIP]");

        let custom_je = JavaEditionPack {
            id: "custom_je".to_string(),
            name: "Custom Purpur".to_string(),
            brand: "Purpur".to_string(),
            game_version: "1.21.4".to_string(),
            ..JavaEditionPack::default()
        };
        save_pack(
            dir_str,
            "java",
            "custom_je.bdjava.json",
            &serde_json::to_string_pretty(&custom_je).unwrap(),
        )
        .unwrap();
        select_active_pack(dir_str, "java", "custom_je.bdjava.json").unwrap();
        assert_eq!(active_java_pack().brand, "Purpur");

        // Restaurar defaults globales
        set_active_bedrock_pack(BedrockEditionPack::default());
        set_active_java_pack(JavaEditionPack::default());
        set_active_world_blueprint(None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_active_packs_clears_warning_after_fixing_blueprint_json() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = temp_engine_dir("warnclear");
        let dir_str = dir.to_str().unwrap();
        ensure_default_packs(dir_str).unwrap();

        let sel = load_active_packs(dir_str).unwrap();
        let path = area_dir(dir_str, "worlds").unwrap().join(&sel.worlds);
        let valid_json = fs::read_to_string(&path).unwrap();

        fs::write(&path, "{ json roto").unwrap();
        crate::storage::clear_blueprint_parse_warning();
        let raw_bad = crate::runtime::reload_json_packs(dir_str);
        let bad: serde_json::Value = serde_json::from_str(&raw_bad).unwrap();
        assert!(
            !bad["warning"].as_str().unwrap_or_default().is_empty(),
            "el JSON corrupto debe registrar warning: {}",
            raw_bad
        );

        // La recarga de entrada de usuario limpia y relee.
        fs::write(&path, valid_json).unwrap();
        let raw_ok = crate::runtime::reload_json_packs(dir_str);
        let ok: serde_json::Value = serde_json::from_str(&raw_ok).unwrap();
        assert!(
            ok["warning"].as_str().unwrap_or_default().is_empty(),
            "recargar el pack corregido debe limpiar el aviso previo: {}",
            raw_ok
        );

        set_active_world_blueprint(None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_packs_and_world_keeps_pack_warning_without_engine_ctx() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = temp_engine_dir("packwarn");
        let dir_str = dir.to_str().unwrap();
        ensure_default_packs(dir_str).unwrap();

        let sel = load_active_packs(dir_str).unwrap();
        let path = area_dir(dir_str, "worlds").unwrap().join(&sel.worlds);
        let valid_json = fs::read_to_string(&path).unwrap();

        fs::write(&path, "{ json roto").unwrap();
        crate::storage::clear_blueprint_parse_warning();

        // Recarga con engine_dir explicito (servidor detenido): packs + world stores.
        let raw = crate::runtime::reload_packs_and_world(dir_str);
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(
            !parsed["warning"].as_str().unwrap_or_default().is_empty(),
            "el warning del pack debe sobrevivir al reload de world stores: {}",
            raw
        );

        fs::write(&path, valid_json).unwrap();
        let raw2 = crate::runtime::reload_packs_and_world(dir_str);
        let parsed2: serde_json::Value = serde_json::from_str(&raw2).unwrap();
        assert!(
            parsed2["warning"].as_str().unwrap_or_default().is_empty(),
            "tras corregir el pack el warning debe quedar vacio: {}",
            raw2
        );

        set_active_world_blueprint(None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_json_packs_clears_previous_pack_warning() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = temp_engine_dir("reloadjsonwarn");
        let dir_str = dir.to_str().unwrap();
        ensure_default_packs(dir_str).unwrap();

        let sel = load_active_packs(dir_str).unwrap();
        let path = area_dir(dir_str, "worlds").unwrap().join(&sel.worlds);
        let valid_json = fs::read_to_string(&path).unwrap();

        fs::write(&path, "{ json roto").unwrap();
        crate::storage::clear_blueprint_parse_warning();
        let raw_bad = crate::runtime::reload_json_packs(dir_str);
        let bad: serde_json::Value = serde_json::from_str(&raw_bad).unwrap();
        assert!(
            !bad["warning"].as_str().unwrap_or_default().is_empty(),
            "el JSON corrupto debe registrar warning: {}",
            raw_bad
        );

        fs::write(&path, valid_json).unwrap();
        let raw = crate::runtime::reload_json_packs(dir_str);
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["ok"], true, "respuesta: {}", raw);
        assert!(
            parsed["warning"].as_str().unwrap_or_default().is_empty(),
            "Recargar debe limpiar el aviso previo: {}",
            raw
        );

        set_active_world_blueprint(None);
        let _ = fs::remove_dir_all(&dir);
    }
}
