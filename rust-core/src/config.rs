use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

fn atomic_write(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(content)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

fn sanitize_prop_value(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\r' && c != '\n' && !c.is_control())
        .collect()
}

/// Perfil de Hardware Fallback (Estudio Globo): Auto / Eco / Standard / Full.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HardwareTier {
    #[default]
    Auto = 0,
    Eco = 1,
    Standard = 2,
    Full = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareProfile {
    pub effective_tier: HardwareTier,
    pub simulation_distance: u8,
    pub max_view_distance: u8,
    pub max_mobs: usize,
    pub fluid_tick_divisor: u64,
    pub particle_budget_per_tick: usize,
}

impl HardwareProfile {
    pub fn chunk_cache_capacity(self) -> usize {
        match self.effective_tier {
            HardwareTier::Eco | HardwareTier::Auto => 64,
            HardwareTier::Standard => 128,
            HardwareTier::Full => 256,
        }
    }

    pub fn max_ticking_areas(self) -> usize {
        match self.effective_tier {
            HardwareTier::Eco | HardwareTier::Auto => 2,
            HardwareTier::Standard => 4,
            HardwareTier::Full => 8,
        }
    }
}

impl HardwareTier {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "eco" | "low" | "1" => Self::Eco,
            "standard" | "std" | "mid" | "medium" | "2" => Self::Standard,
            "full" | "high" | "ultra" | "3" => Self::Full,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Eco => "Eco",
            Self::Standard => "Standard",
            Self::Full => "Full",
        }
    }

    pub fn resolve(self, ram_mb: u32, cpu_cores: usize) -> Self {
        match self {
            Self::Auto => {
                if ram_mb <= 4096 || cpu_cores <= 4 {
                    Self::Eco
                } else if ram_mb <= 7168 || cpu_cores <= 6 {
                    Self::Standard
                } else {
                    Self::Full
                }
            }
            explicit => explicit,
        }
    }

    pub fn profile(self, ram_mb: u32, cpu_cores: usize) -> HardwareProfile {
        let effective = self.resolve(ram_mb, cpu_cores);
        match effective {
            Self::Eco | Self::Auto => HardwareProfile {
                effective_tier: Self::Eco,
                simulation_distance: 2,
                max_view_distance: 4,
                max_mobs: 48,
                fluid_tick_divisor: 2,
                particle_budget_per_tick: 16,
            },
            Self::Standard => HardwareProfile {
                effective_tier: Self::Standard,
                simulation_distance: 4,
                max_view_distance: 6,
                max_mobs: 120,
                fluid_tick_divisor: 1,
                particle_budget_per_tick: 48,
            },
            Self::Full => HardwareProfile {
                effective_tier: Self::Full,
                simulation_distance: 6,
                max_view_distance: 10,
                max_mobs: 256,
                fluid_tick_divisor: 1,
                particle_budget_per_tick: 128,
            },
        }
    }
}

/// Configuración del servidor compatible con `server.properties` de BDS.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub server_name: String,
    pub gamemode: String,
    pub difficulty: i32,
    pub max_players: usize,
    pub level_seed: i64,
    pub generator: String,
    pub online_mode: bool,
    pub allow_list: bool,
    pub view_distance: u8,
    pub java_port: u16,
    pub redstone_parity: String,
    pub max_redstone_updates_per_tick: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            server_name: "BedrockDroid Survival ARM64".to_string(),
            gamemode: "survival".to_string(),
            difficulty: 1,
            max_players: 10,
            level_seed: 12345,
            generator: "flat".to_string(),
            online_mode: false,
            allow_list: false,
            view_distance: 4,
            java_port: 25565,
            redstone_parity: "bedrock".to_string(),
            max_redstone_updates_per_tick: 512,
        }
    }
}

impl ServerConfig {
    pub fn redstone_parity_mode(&self) -> crate::redstone::RedstoneParity {
        if self.redstone_parity.eq_ignore_ascii_case("java") {
            crate::redstone::RedstoneParity::JavaTechnical
        } else {
            crate::redstone::RedstoneParity::BedrockVanilla
        }
    }
    pub fn properties_path(base: &str) -> PathBuf {
        Path::new(base).join("server.properties")
    }

    pub fn allowlist_path(base: &str) -> PathBuf {
        Path::new(base).join("allowlist.json")
    }

    pub fn load_or_create(base: &str) -> Self {
        let mut cfg = Self::default();
        if base.trim().is_empty() {
            return cfg;
        }
        let path = Self::properties_path(base);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                for line in text.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    if let Some((k, v)) = line.split_once('=') {
                        let key = k.trim();
                        let val = v.trim();
                        match key {
                            "server-name" if !val.is_empty() => {
                                cfg.server_name = sanitize_prop_value(val);
                            }
                            "gamemode" => {
                                let gm = val.to_ascii_lowercase();
                                if matches!(
                                    gm.as_str(),
                                    "survival" | "creative" | "adventure" | "spectator"
                                ) {
                                    cfg.gamemode = gm;
                                }
                            }
                            "difficulty" => {
                                cfg.difficulty = match val.to_ascii_lowercase().as_str() {
                                    "peaceful" | "0" => 0,
                                    "easy" | "1" => 1,
                                    "normal" | "2" => 2,
                                    "hard" | "3" => 3,
                                    _ => cfg.difficulty,
                                };
                            }
                            "max-players" => {
                                if let Ok(n) = val.parse::<usize>() {
                                    cfg.max_players = n.clamp(1, 100);
                                }
                            }
                            "level-seed" => {
                                if let Ok(s) = val.parse::<i64>() {
                                    cfg.level_seed = s;
                                }
                            }
                            "generator" | "level-type" => {
                                let gen_val = val.to_ascii_lowercase();
                                if matches!(gen_val.as_str(), "flat" | "overworld") {
                                    cfg.generator = gen_val;
                                }
                            }
                            "online-mode" => cfg.online_mode = val.eq_ignore_ascii_case("true"),
                            "allow-list" | "white-list" => {
                                cfg.allow_list = val.eq_ignore_ascii_case("true");
                            }
                            "view-distance" => {
                                if let Ok(vd) = val.parse::<u8>() {
                                    cfg.view_distance = vd.clamp(2, 12);
                                }
                            }
                            "java-port" => {
                                if let Ok(jp) = val.parse::<u16>() {
                                    if jp >= 1024 {
                                        cfg.java_port = jp;
                                    }
                                }
                            }
                            "redstone-parity" => {
                                let mode = val.to_ascii_lowercase();
                                if matches!(mode.as_str(), "bedrock" | "java") {
                                    cfg.redstone_parity = mode;
                                }
                            }
                            "max-redstone-updates-per-tick" => {
                                if let Ok(limit) = val.parse::<usize>() {
                                    cfg.max_redstone_updates_per_tick = limit.clamp(64, 8192);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let _ = cfg.save(base);
            }
            Err(e) => {
                log::warn!(
                    "[Config] No se pudo leer {:?} ({}); se conservan defaults en memoria sin sobrescribir disco",
                    path,
                    e
                );
            }
        }
        cfg
    }

    pub fn save(&self, base: &str) -> std::io::Result<()> {
        if base.trim().is_empty() {
            return Ok(());
        }
        let path = Self::properties_path(base);
        let content = format!(
            "# BedrockDroid RS server.properties\n\
             server-name={}\n\
             gamemode={}\n\
             difficulty={}\n\
             max-players={}\n\
             level-seed={}\n\
             generator={}\n\
             online-mode={}\n\
             allow-list={}\n\
             view-distance={}\n\
             java-port={}\n\
             redstone-parity={}\n\
             max-redstone-updates-per-tick={}\n",
            sanitize_prop_value(&self.server_name),
            sanitize_prop_value(&self.gamemode),
            self.difficulty,
            self.max_players,
            self.level_seed,
            sanitize_prop_value(&self.generator),
            self.online_mode,
            self.allow_list,
            self.view_distance,
            self.java_port.max(1024),
            sanitize_prop_value(&self.redstone_parity),
            self.max_redstone_updates_per_tick.clamp(64, 8192)
        );
        atomic_write(&path, content.as_bytes())
    }

    pub fn to_json_string(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn validate_and_normalize(&mut self) -> Result<(), String> {
        self.server_name = sanitize_prop_value(self.server_name.trim());
        if self.server_name.is_empty() {
            return Err("server_name no puede estar vacío".to_string());
        }
        let gm = self.gamemode.trim().to_ascii_lowercase();
        if !matches!(
            gm.as_str(),
            "survival" | "creative" | "adventure" | "spectator"
        ) {
            return Err(format!("gamemode inválido: '{}'", self.gamemode));
        }
        self.gamemode = gm;
        if !(0..=3).contains(&self.difficulty) {
            return Err(format!(
                "difficulty fuera de rango 0..=3: {}",
                self.difficulty
            ));
        }
        let gen_norm = self.generator.trim().to_ascii_lowercase();
        if !matches!(gen_norm.as_str(), "overworld" | "flat") {
            return Err(format!("generator inválido: '{}'", self.generator));
        }
        self.generator = gen_norm;
        if !(1..=100).contains(&self.max_players) {
            return Err(format!(
                "max_players fuera de 1..=100: {}",
                self.max_players
            ));
        }
        if !(2..=16).contains(&self.view_distance) {
            return Err(format!(
                "view_distance fuera de 2..=16: {}",
                self.view_distance
            ));
        }
        if self.java_port < 1024 {
            return Err(format!(
                "java_port fuera de 1024..=65535: {}",
                self.java_port
            ));
        }
        let rs = self.redstone_parity.trim().to_ascii_lowercase();
        if !matches!(rs.as_str(), "bedrock" | "java") {
            return Err(format!(
                "redstone_parity inválido: '{}'",
                self.redstone_parity
            ));
        }
        self.redstone_parity = rs;
        if !(128..=2048).contains(&self.max_redstone_updates_per_tick) {
            return Err(format!(
                "max_redstone_updates_per_tick fuera de 128..=2048: {}",
                self.max_redstone_updates_per_tick
            ));
        }
        Ok(())
    }
}

pub fn get_server_config_json(base: &str) -> String {
    ServerConfig::load_or_create(base).to_json_string()
}

pub fn update_server_config_json(base: &str, json: &str) -> Result<ServerConfig, String> {
    if base.trim().is_empty() {
        return Err("world_base vacío".to_string());
    }
    let mut cfg: ServerConfig =
        serde_json::from_str(json).map_err(|e| format!("JSON config inválido: {}", e))?;
    cfg.validate_and_normalize()?;
    cfg.save(base)
        .map_err(|e| format!("Error guardando server.properties: {}", e))?;
    Ok(cfg)
}

/// Lista de jugadores permitidos (`allowlist.json` fail-closed).
#[derive(Debug, Clone, Default)]
pub struct AllowList {
    names: HashSet<String>,
}

impl AllowList {
    pub fn load(base: &str) -> Self {
        let mut out = Self::default();
        if base.trim().is_empty() {
            return out;
        }
        let path = ServerConfig::allowlist_path(base);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return out;
        };
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(arr) = val.as_array() {
                for entry in arr {
                    if let Some(name) = entry.get("name").and_then(|v| v.as_str()) {
                        out.add(name);
                    } else if let Some(name) = entry.as_str() {
                        out.add(name);
                    }
                }
            }
        }
        out
    }

    /// Fail-closed: cuando `allow-list=true`, solo pasan usuarios presentes en `names`.
    pub fn is_allowed(&self, username: &str) -> bool {
        let norm = username.trim().to_ascii_lowercase();
        !norm.is_empty() && self.names.contains(&norm)
    }

    pub fn add(&mut self, username: &str) {
        let norm = username.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            self.names.insert(norm);
        }
    }

    pub fn remove(&mut self, username: &str) -> bool {
        self.names.remove(&username.trim().to_ascii_lowercase())
    }

    pub fn names_sorted(&self) -> Vec<String> {
        let mut out: Vec<String> = self.names.iter().cloned().collect();
        out.sort();
        out
    }

    pub fn save(&self, base: &str) -> std::io::Result<()> {
        if base.trim().is_empty() {
            return Ok(());
        }
        let mut sorted: Vec<&String> = self.names.iter().collect();
        sorted.sort();
        let entries: Vec<serde_json::Value> = sorted
            .into_iter()
            .map(|n| serde_json::json!({ "name": n }))
            .collect();
        let json = serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_string());
        atomic_write(&ServerConfig::allowlist_path(base), json.as_bytes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameMode {
    #[default]
    Survival = 0,
    Creative = 1,
    Adventure = 2,
    Spectator = 6,
}

impl GameMode {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "survival" | "s" | "0" => Some(Self::Survival),
            "creative" | "c" | "1" => Some(Self::Creative),
            "adventure" | "a" | "2" => Some(Self::Adventure),
            "spectator" | "sp" | "3" | "6" => Some(Self::Spectator),
            _ => None,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Creative,
            2 => Self::Adventure,
            3 | 6 => Self::Spectator,
            _ => Self::Survival,
        }
    }

    pub fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Lista de operadores (`ops.json`) con niveles `0..=4`.
#[derive(Debug, Clone, Default)]
pub struct OpList {
    levels: HashMap<String, u8>,
}

impl OpList {
    pub fn entries(&self) -> &HashMap<String, u8> {
        &self.levels
    }

    pub fn ops_path(base: &str) -> PathBuf {
        Path::new(base).join("ops.json")
    }

    pub fn load(base: &str) -> Self {
        let mut out = Self::default();
        if base.trim().is_empty() {
            return out;
        }
        let Ok(text) = std::fs::read_to_string(Self::ops_path(base)) else {
            return out;
        };
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(arr) = val.as_array() {
                for entry in arr {
                    if let Some(name) = entry.get("name").and_then(|v| v.as_str()) {
                        let lvl = entry
                            .get("level")
                            .and_then(|v| v.as_u64())
                            .map(|v| (v as u8).clamp(0, 4))
                            .unwrap_or(4);
                        out.set_op(name, lvl);
                    } else if let Some(name) = entry.as_str() {
                        out.set_op(name, 4);
                    }
                }
            }
        }
        out
    }

    pub fn level_of(&self, username: &str) -> u8 {
        let norm = username.trim().to_ascii_lowercase();
        if norm.is_empty() {
            0
        } else {
            self.levels.get(&norm).copied().unwrap_or(0)
        }
    }

    pub fn set_op(&mut self, username: &str, level: u8) {
        let norm = username.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            if level == 0 {
                self.levels.remove(&norm);
            } else {
                self.levels.insert(norm, level.clamp(1, 4));
            }
        }
    }

    pub fn remove_op(&mut self, username: &str) -> bool {
        self.levels
            .remove(&username.trim().to_ascii_lowercase())
            .is_some()
    }

    pub fn save(&self, base: &str) -> std::io::Result<()> {
        if base.trim().is_empty() {
            return Ok(());
        }
        let mut sorted: Vec<(&String, &u8)> = self.levels.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(b.0));
        let entries: Vec<serde_json::Value> = sorted
            .into_iter()
            .map(|(n, lvl)| serde_json::json!({ "name": n, "level": lvl }))
            .collect();
        let json = serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_string());
        atomic_write(&Self::ops_path(base), json.as_bytes())
    }
}

/// Nivel OP mínimo requerido (0..=4) para ejecutar un comando administrativo.
pub fn required_op_level_for_command(cmd: &str) -> u8 {
    let head = cmd
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match head.as_str() {
        "/stop" | "/save" | "/save-all" | "/backup" | "/restore" | "/reload" => 4,
        "/kick" | "/ban" | "/pardon" | "/op" | "/deop" | "/whitelist" | "/allowlist" => 3,
        "/gamemode" | "/tp" | "/give" | "/time" | "/weather" | "/summon" | "/effect"
        | "/setblock" | "/fill" | "/enchant" | "/anvil" | "/brew" | "/barter" | "/trade"
        | "/advancement" | "/scoreboard" | "/locate" | "/function" | "/lab" | "/tickingarea" => 2,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_permits_added_users_case_insensitively() {
        let mut list = AllowList::default();
        assert!(
            !list.is_allowed("Anyone"),
            "allowlist vacía debe ser fail-closed"
        );
        list.add("Kenry97");
        assert!(list.is_allowed("kenry97"));
        assert!(!list.is_allowed("Intruder"));
        assert!(list.remove("KENRY97"));
        assert!(!list.is_allowed("Kenry97"));
    }

    #[test]
    fn ops_json_levels_0_to_4_and_command_permissions_work() {
        let mut ops = OpList::default();
        assert_eq!(ops.level_of("Steve"), 0);
        ops.set_op("Steve", 2);
        ops.set_op("Admin", 4);
        assert_eq!(ops.level_of("steve"), 2);
        assert_eq!(ops.level_of("ADMIN"), 4);

        assert_eq!(required_op_level_for_command("/help"), 0);
        assert_eq!(required_op_level_for_command("/gamemode creative"), 2);
        assert_eq!(required_op_level_for_command("/kick Bob"), 3);
        assert_eq!(required_op_level_for_command("/stop"), 4);
        assert!(ops.level_of("Steve") >= required_op_level_for_command("/tp 0 64 0"));
        assert!(ops.level_of("Steve") < required_op_level_for_command("/kick Bob"));
        assert!(ops.level_of("Admin") >= required_op_level_for_command("/stop"));
    }

    #[test]
    fn hardware_tier_profiles_resolve_eco_standard_full() {
        let eco = HardwareTier::Auto.profile(3072, 4);
        assert_eq!(eco.effective_tier, HardwareTier::Eco);
        assert_eq!(eco.simulation_distance, 2);
        assert_eq!(eco.max_mobs, 48);

        let std = HardwareTier::Standard.profile(4096, 8);
        assert_eq!(std.effective_tier, HardwareTier::Standard);
        assert_eq!(std.simulation_distance, 4);

        let full = HardwareTier::Full.profile(12288, 8);
        assert_eq!(full.effective_tier, HardwareTier::Full);
        assert_eq!(full.simulation_distance, 6);
        assert_eq!(full.max_mobs, 256);
    }

    #[test]
    fn server_config_json_validates_and_persists_atomically() {
        let dir = std::env::temp_dir().join(format!(
            "bdr_cfg_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.to_string_lossy().to_string();

        let payload = serde_json::json!({
            "server_name": "Survival Pro",
            "gamemode": "creative",
            "difficulty": 2,
            "max_players": 20,
            "level_seed": 777,
            "generator": "overworld",
            "online_mode": true,
            "allow_list": true,
            "view_distance": 8,
            "java_port": 25570,
            "redstone_parity": "java",
            "max_redstone_updates_per_tick": 1024
        })
        .to_string();

        let saved = update_server_config_json(&base, &payload).expect("save valid cfg");
        assert_eq!(saved.generator, "overworld");
        assert_eq!(saved.java_port, 25570);
        assert_eq!(saved.redstone_parity, "java");

        let reloaded = ServerConfig::load_or_create(&base);
        assert_eq!(reloaded.server_name, "Survival Pro");
        assert_eq!(reloaded.level_seed, 777);
        assert!(reloaded.online_mode);
        assert!(reloaded.allow_list);

        // Fail-closed on invalid values
        let bad = serde_json::json!({ "java_port": 80 }).to_string();
        assert!(update_server_config_json(&base, &bad).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
