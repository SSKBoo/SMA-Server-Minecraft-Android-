use crate::block_catalog::block_state_hash_nbtx_props;
use crate::drops::DropWorld;

fn block_state_hash_nbtx(name: &str) -> u32 {
    block_state_hash_nbtx_props(name, &[])
}
use crate::entities::EntityWorld;
use crate::storage::{experimental_world_dir, is_experimental_world_path};
use crate::world::ChunkStore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const LAB_HIBERNATION_TARGET_MS: u64 = 50;
pub const MAX_UNDO_JOURNAL_ENTRIES: usize = 16;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ExperimentalFeature {
    Hibernation,
    ThermalWatchdog,
    VestaFilter,
    RetroForgeNet,
    WfcDungeons,
    TacticalAi,
    ClaimsRstar,
    LivingWorld,
    PartyMode,
    ActionFx,
    DynamicColoredLights,
    LivingSkiesWeather,
    FarmingChef,
    WildlifeFloraPlus,
    FurnitureVillagersPlus,
    ProtectorsPlus,
    IllagersHostilesPlus,
    BossesPlus,
    ParkourBuilderMaterials,
}

impl ExperimentalFeature {
    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hibernation" | "hibernacion" => Some(Self::Hibernation),
            "thermal" | "thermal_watchdog" | "therm" => Some(Self::ThermalWatchdog),
            "vesta" | "vesta_filter" => Some(Self::VestaFilter),
            "retroforge" | "retroforge_net" | "mesh" => Some(Self::RetroForgeNet),
            "wfc" | "wfc_dungeons" | "dungeons" => Some(Self::WfcDungeons),
            "tactical_ai" | "tactical" | "ai" => Some(Self::TacticalAi),
            "claims" | "claims_rstar" => Some(Self::ClaimsRstar),
            "living_world" | "living" => Some(Self::LivingWorld),
            "party" | "party_mode" | "fiesta" => Some(Self::PartyMode),
            "action_fx" | "fx" => Some(Self::ActionFx),
            "dynamic_colored_lights" | "lights" | "torches" => Some(Self::DynamicColoredLights),
            "living_skies_weather" | "skies" => Some(Self::LivingSkiesWeather),
            "farming_chef" | "farming" | "chef" => Some(Self::FarmingChef),
            "wildlife_flora_plus" | "wildlife" => Some(Self::WildlifeFloraPlus),
            "furniture_villagers_plus" | "furniture" | "decor" => {
                Some(Self::FurnitureVillagersPlus)
            }
            "protectors_plus" | "protectors" => Some(Self::ProtectorsPlus),
            "illagers_hostiles_plus" | "hostiles" => Some(Self::IllagersHostilesPlus),
            "bosses_plus" | "bosses" => Some(Self::BossesPlus),
            "parkour_builder_materials" | "parkour" => Some(Self::ParkourBuilderMaterials),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hibernation => "hibernation",
            Self::ThermalWatchdog => "thermal_watchdog",
            Self::VestaFilter => "vesta_filter",
            Self::RetroForgeNet => "retroforge_net",
            Self::WfcDungeons => "wfc_dungeons",
            Self::TacticalAi => "tactical_ai",
            Self::ClaimsRstar => "claims_rstar",
            Self::LivingWorld => "living_world",
            Self::PartyMode => "party_mode",
            Self::ActionFx => "action_fx",
            Self::DynamicColoredLights => "dynamic_colored_lights",
            Self::LivingSkiesWeather => "living_skies_weather",
            Self::FarmingChef => "farming_chef",
            Self::WildlifeFloraPlus => "wildlife_flora_plus",
            Self::FurnitureVillagersPlus => "furniture_villagers_plus",
            Self::ProtectorsPlus => "protectors_plus",
            Self::IllagersHostilesPlus => "illagers_hostiles_plus",
            Self::BossesPlus => "bosses_plus",
            Self::ParkourBuilderMaterials => "parkour_builder_materials",
        }
    }

    pub fn all() -> &'static [ExperimentalFeature] {
        &[
            Self::Hibernation,
            Self::ThermalWatchdog,
            Self::VestaFilter,
            Self::RetroForgeNet,
            Self::WfcDungeons,
            Self::TacticalAi,
            Self::ClaimsRstar,
            Self::LivingWorld,
            Self::PartyMode,
            Self::ActionFx,
            Self::DynamicColoredLights,
            Self::LivingSkiesWeather,
            Self::FarmingChef,
            Self::WildlifeFloraPlus,
            Self::FurnitureVillagersPlus,
            Self::ProtectorsPlus,
            Self::IllagersHostilesPlus,
            Self::BossesPlus,
            Self::ParkourBuilderMaterials,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrebuiltTemplate {
    Arena,
    Tower,
    Bridge,
    Bunker,
    VillagePlaza,
}

impl PrebuiltTemplate {
    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "arena" => Some(Self::Arena),
            "tower" | "torre" => Some(Self::Tower),
            "bridge" | "puente" => Some(Self::Bridge),
            "bunker" | "refugio" => Some(Self::Bunker),
            "village_plaza" | "plaza" => Some(Self::VillagePlaza),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UndoBlockDelta {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub previous_id: u32,
    pub new_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UndoBatch {
    pub label: String,
    pub deltas: Vec<UndoBlockDelta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HibernationSnapshot {
    pub world_name: String,
    pub world_time: i32,
    pub overrides: Vec<(i32, i32, i32, u32)>,
    pub capture_us: u64,
}

impl HibernationSnapshot {
    pub fn encode_binary(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(20 + self.world_name.len() + self.overrides.len() * 16);
        out.extend_from_slice(b"BDRHIB1");
        let name_b = self.world_name.as_bytes();
        out.extend_from_slice(&(name_b.len().min(255) as u16).to_le_bytes());
        out.extend_from_slice(&name_b[..name_b.len().min(255)]);
        out.extend_from_slice(&self.world_time.to_le_bytes());
        out.extend_from_slice(&(self.overrides.len() as u32).to_le_bytes());
        for &(x, y, z, id) in &self.overrides {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            out.extend_from_slice(&id.to_le_bytes());
        }
        out
    }

    pub fn decode_binary(data: &[u8]) -> Option<Self> {
        if data.len() < 17 || &data[0..7] != b"BDRHIB1" {
            return None;
        }
        let nlen = u16::from_le_bytes([data[7], data[8]]) as usize;
        let mut pos = 9;
        if pos + nlen + 8 > data.len() {
            return None;
        }
        let world_name = String::from_utf8_lossy(&data[pos..pos + nlen]).to_string();
        pos += nlen;
        let world_time = i32::from_le_bytes(data[pos..pos + 4].try_into().ok()?);
        pos += 4;
        let count = u32::from_le_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        pos += 4;
        if pos + count * 16 > data.len() {
            return None;
        }
        let mut overrides = Vec::with_capacity(count);
        for _ in 0..count {
            let x = i32::from_le_bytes(data[pos..pos + 4].try_into().ok()?);
            let y = i32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?);
            let z = i32::from_le_bytes(data[pos + 8..pos + 12].try_into().ok()?);
            let id = u32::from_le_bytes(data[pos + 12..pos + 16].try_into().ok()?);
            pos += 16;
            overrides.push((x, y, z, id));
        }
        Some(Self {
            world_name,
            world_time,
            overrides,
            capture_us: 0,
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ThermalStage {
    Normal,
    Warm,
    HotThrottle,
    CriticalSanitize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ThermalSanitizeOutcome {
    pub temp_c: f32,
    pub stage: ThermalStage,
    pub culled_mobs: usize,
    pub culled_drops: usize,
    pub recommended_view_distance: u8,
}

/// Lee la temperatura SoC máxima de `/sys/class/thermal/thermal_zone*/temp` (Android/Linux).
pub fn read_soc_temperature_c() -> Option<f32> {
    let mut max_c: Option<f32> = None;
    for zone in 0..16 {
        let p = format!("/sys/class/thermal/thermal_zone{}/temp", zone);
        let Ok(raw) = std::fs::read_to_string(&p) else {
            continue;
        };
        let Ok(val) = raw.trim().parse::<f32>() else {
            continue;
        };
        let c = if val > 200.0 { val / 1000.0 } else { val };
        if (15.0..=125.0).contains(&c) {
            max_c = Some(max_c.map_or(c, |m| m.max(c)));
        }
    }
    max_c
}

/// Guardián térmico `auto_sanitize_safe()`: recorta entidades pasivas/drops excedentes y sugiere distancia de visión segura sin tocar bloques ni inventario.
pub fn auto_sanitize_safe(
    observed_temp_c: f32,
    thermal_guard_c: i32,
    entities: &mut EntityWorld,
    drops: &mut DropWorld,
) -> ThermalSanitizeOutcome {
    let limit = (thermal_guard_c.clamp(45, 95)) as f32;
    let stage = if observed_temp_c >= limit + 8.0 {
        ThermalStage::CriticalSanitize
    } else if observed_temp_c >= limit {
        ThermalStage::HotThrottle
    } else if observed_temp_c >= limit - 5.0 {
        ThermalStage::Warm
    } else {
        ThermalStage::Normal
    };

    let (max_mobs, max_drops, recommended_view_distance) = match stage {
        ThermalStage::Normal => (usize::MAX, usize::MAX, 8u8),
        ThermalStage::Warm => (96, 96, 6u8),
        ThermalStage::HotThrottle => (48, 32, 4u8),
        ThermalStage::CriticalSanitize => (16, 8, 2u8),
    };

    let mut culled_mobs = 0usize;
    let cur_mobs = entities.list();
    if cur_mobs.len() > max_mobs {
        let to_remove = cur_mobs.len() - max_mobs;
        for m in cur_mobs
            .into_iter()
            .filter(|m| {
                m.entity_type != "minecraft:villager" && m.entity_type != "minecraft:iron_golem"
            })
            .take(to_remove)
        {
            if entities.remove(m.runtime_id) {
                culled_mobs += 1;
            }
        }
    }

    let mut culled_drops = 0usize;
    let cur_drops = drops.list();
    if cur_drops.len() > max_drops {
        let to_remove = cur_drops.len() - max_drops;
        for d in cur_drops.into_iter().take(to_remove) {
            if drops.remove(d.runtime_id).is_some() {
                culled_drops += 1;
            }
        }
    }

    ThermalSanitizeOutcome {
        temp_c: observed_temp_c,
        stage,
        culled_mobs,
        culled_drops,
        recommended_view_distance,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabConfigState {
    pub experimental_enabled: bool,
    pub toggles: HashMap<String, bool>,
    pub undo_depth: usize,
    pub last_hibernation_us: u64,
    pub thermal_guard_c: i32,
}

pub struct LabEngine {
    pub experimental_enabled: bool,
    toggles: HashMap<ExperimentalFeature, bool>,
    undo_journal: Vec<UndoBatch>,
    hibernated: Option<HibernationSnapshot>,
    pub last_hibernation_us: u64,
    pub last_thermal: Option<ThermalSanitizeOutcome>,
}

impl Default for LabEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LabEngine {
    pub fn new() -> Self {
        let mut toggles = HashMap::new();
        for &f in ExperimentalFeature::all() {
            toggles.insert(
                f,
                matches!(
                    f,
                    ExperimentalFeature::Hibernation
                        | ExperimentalFeature::ThermalWatchdog
                        | ExperimentalFeature::VestaFilter
                ),
            );
        }
        Self {
            experimental_enabled: false,
            toggles,
            undo_journal: Vec::new(),
            hibernated: None,
            last_hibernation_us: 0,
            last_thermal: None,
        }
    }

    pub fn is_enabled(&self, feature: ExperimentalFeature) -> bool {
        self.toggles.get(&feature).copied().unwrap_or(false)
    }

    pub fn set_toggle(&mut self, feature: ExperimentalFeature, enabled: bool) {
        self.toggles.insert(feature, enabled);
    }

    pub fn toggle(&mut self, feature: ExperimentalFeature) -> bool {
        let next = !self.is_enabled(feature);
        self.toggles.insert(feature, next);
        next
    }

    pub fn resolve_lab_world_dir(world_base: &str, world_name: &str) -> Result<PathBuf, String> {
        let p = experimental_world_dir(world_base, world_name);
        if !is_experimental_world_path(&p) {
            return Err("violación de aislamiento: ruta fuera de experimental_worlds/".to_string());
        }
        Ok(p)
    }

    pub fn save_config_to_experimental_dir(
        &self,
        world_base: &str,
        world_name: &str,
    ) -> Result<PathBuf, String> {
        let dir = Self::resolve_lab_world_dir(world_base, world_name)?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("lab mkdir: {}", e))?;
        let state = LabConfigState {
            experimental_enabled: self.experimental_enabled,
            toggles: self
                .toggles
                .iter()
                .map(|(k, v)| (k.label().to_string(), *v))
                .collect(),
            undo_depth: self.undo_journal.len(),
            last_hibernation_us: self.last_hibernation_us,
            thermal_guard_c: 75,
        };
        let path = dir.join("lab_state.json");
        let tmp = dir.join("lab_state.json.tmp");
        let bytes = serde_json::to_vec_pretty(&state).map_err(|e| format!("lab json: {}", e))?;
        std::fs::write(&tmp, bytes).map_err(|e| format!("lab write: {}", e))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("lab rename: {}", e))?;
        Ok(path)
    }

    pub fn format_menu(&self) -> String {
        let mut lines = vec![format!(
            "=== /lab Menu [experimental_worlds/={}] ===",
            if self.experimental_enabled {
                "ACTIVO"
            } else {
                "DESACTIVADO"
            }
        )];
        for &f in ExperimentalFeature::all() {
            lines.push(format!(
                " - {} = {}",
                f.label(),
                if self.is_enabled(f) { "ON" } else { "OFF" }
            ));
        }
        lines.push(format!(
            "Comandos: /lab toggle <feat> | /lab build <arena|tower|bridge|bunker|village_plaza> | /lab undo ({}) | /lab hibernate | /lab wake | /lab wfc",
            self.undo_journal.len()
        ));
        lines.join("\n")
    }

    /// Construye una estructura predefinida registrando cada bloque previo en `UndoJournal`.
    pub fn build_prebuilt(
        &mut self,
        store: &mut ChunkStore,
        tpl: PrebuiltTemplate,
        ox: i32,
        oy: i32,
        oz: i32,
    ) -> Vec<(i32, i32, i32, u32)> {
        let stone_bricks = block_state_hash_nbtx("minecraft:stone_bricks");
        let oak_planks = block_state_hash_nbtx("minecraft:oak_planks");
        let glass = block_state_hash_nbtx("minecraft:glass");
        let torch = block_state_hash_nbtx("minecraft:torch");
        let obsidian = block_state_hash_nbtx("minecraft:obsidian");
        let cobblestone = block_state_hash_nbtx("minecraft:cobblestone");
        let air = store.air_id();

        let mut plan: Vec<(i32, i32, i32, u32)> = Vec::new();
        match tpl {
            PrebuiltTemplate::Arena => {
                for dx in -5..=5 {
                    for dz in -5..=5 {
                        plan.push((ox + dx, oy - 1, oz + dz, stone_bricks));
                        let edge = dx.abs() == 5 || dz.abs() == 5;
                        for dy in 0..=2 {
                            plan.push((
                                ox + dx,
                                oy + dy,
                                oz + dz,
                                if edge && dy < 2 {
                                    cobblestone
                                } else if edge && dy == 2 && (dx + dz).rem_euclid(2) == 0 {
                                    torch
                                } else {
                                    air
                                },
                            ));
                        }
                    }
                }
            }
            PrebuiltTemplate::Tower => {
                for dy in 0..8 {
                    for dx in -2i32..=2 {
                        for dz in -2i32..=2 {
                            let shell = dx.abs() == 2 || dz.abs() == 2 || dy == 0 || dy == 7;
                            let id = if dy == 7 && (dx.abs() == 2 && dz.abs() == 2) {
                                torch
                            } else if shell {
                                if dy == 3 && (dx == 0 || dz == 0) {
                                    glass
                                } else {
                                    stone_bricks
                                }
                            } else {
                                air
                            };
                            plan.push((ox + dx, oy + dy, oz + dz, id));
                        }
                    }
                }
            }
            PrebuiltTemplate::Bridge => {
                for dz in 0..16 {
                    for dx in -1..=1 {
                        plan.push((ox + dx, oy - 1, oz + dz, oak_planks));
                        if dx.abs() == 1 {
                            plan.push((
                                ox + dx,
                                oy,
                                oz + dz,
                                if dz % 4 == 0 { torch } else { cobblestone },
                            ));
                        }
                    }
                }
            }
            PrebuiltTemplate::Bunker => {
                for dy in 0..4 {
                    for dx in -3i32..=3 {
                        for dz in -3i32..=3 {
                            let shell = dx.abs() == 3 || dz.abs() == 3 || dy == 0 || dy == 3;
                            let door = dz == -3 && dx == 0 && (dy == 1 || dy == 2);
                            let id = if door {
                                air
                            } else if shell {
                                obsidian
                            } else if dy == 2 && dx == 0 && dz == 0 {
                                torch
                            } else {
                                air
                            };
                            plan.push((ox + dx, oy + dy, oz + dz, id));
                        }
                    }
                }
            }
            PrebuiltTemplate::VillagePlaza => {
                for dx in -4i32..=4 {
                    for dz in -4i32..=4 {
                        let id = if dx == 0 && dz == 0 {
                            block_state_hash_nbtx("minecraft:bell")
                        } else if dx.abs() <= 1 && dz.abs() <= 1 {
                            cobblestone
                        } else {
                            stone_bricks
                        };
                        plan.push((ox + dx, oy - 1, oz + dz, id));
                    }
                }
            }
        }

        let mut deltas = Vec::with_capacity(plan.len());
        for &(x, y, z, new_id) in &plan {
            let previous_id = store.get_block(x, y, z);
            if previous_id != new_id {
                store.set_block(x, y, z, new_id);
                deltas.push(UndoBlockDelta {
                    x,
                    y,
                    z,
                    previous_id,
                    new_id,
                });
            }
        }
        if !deltas.is_empty() {
            if self.undo_journal.len() >= MAX_UNDO_JOURNAL_ENTRIES {
                self.undo_journal.remove(0);
            }
            self.undo_journal.push(UndoBatch {
                label: format!("{:?}", tpl),
                deltas,
            });
        }
        plan
    }

    pub fn undo_last(
        &mut self,
        store: &mut ChunkStore,
    ) -> Option<(String, Vec<(i32, i32, i32, u32)>)> {
        let batch = self.undo_journal.pop()?;
        let mut updates = Vec::with_capacity(batch.deltas.len());
        for d in batch.deltas.into_iter().rev() {
            store.set_block(d.x, d.y, d.z, d.previous_id);
            updates.push((d.x, d.y, d.z, d.previous_id));
        }
        Some((batch.label, updates))
    }

    /// Hibernación rápida (<50 ms) serializando overrides y estado esencial hacia disco experimental.
    pub fn hibernate_world(
        &mut self,
        world_base: &str,
        world_name: &str,
        world_time: i32,
        store: &ChunkStore,
    ) -> Result<HibernationSnapshot, String> {
        let t0 = Instant::now();
        let dir = Self::resolve_lab_world_dir(world_base, world_name)?;
        if !Path::new(&dir).exists() {
            std::fs::create_dir_all(&dir).map_err(|e| format!("hibernation mkdir: {}", e))?;
        }
        let overrides: Vec<(i32, i32, i32, u32)> = store
            .overrides_map()
            .iter()
            .map(|(&(x, y, z), &id)| (x, y, z, id))
            .collect();
        let mut snap = HibernationSnapshot {
            world_name: world_name.to_string(),
            world_time,
            overrides,
            capture_us: 0,
        };
        let encoded = snap.encode_binary();
        let path = dir.join("hibernation.bdr");
        std::fs::write(&path, &encoded).map_err(|e| format!("hibernation write: {}", e))?;
        let elapsed_us = t0.elapsed().as_micros() as u64;
        snap.capture_us = elapsed_us;
        self.last_hibernation_us = elapsed_us;
        self.hibernated = Some(snap.clone());
        Ok(snap)
    }

    pub fn wake_world(
        &mut self,
        world_base: &str,
        world_name: &str,
        store: &mut ChunkStore,
    ) -> Result<(HibernationSnapshot, u64), String> {
        let t0 = Instant::now();
        let snap = if let Some(cached) = self.hibernated.clone() {
            cached
        } else {
            let dir = Self::resolve_lab_world_dir(world_base, world_name)?;
            let raw = std::fs::read(dir.join("hibernation.bdr"))
                .map_err(|e| format!("hibernation read: {}", e))?;
            HibernationSnapshot::decode_binary(&raw)
                .ok_or_else(|| "snapshot de hibernación inválido".to_string())?
        };
        for &(x, y, z, id) in &snap.overrides {
            store.set_block(x, y, z, id);
        }
        let restore_us = t0.elapsed().as_micros() as u64;
        Ok((snap, restore_us))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_isolation_prebuilt_undo_hibernation_and_thermal_sanitize_work() {
        let base = std::env::temp_dir().join(format!("bdr_lab_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vanilla_dir = crate::storage::world_dir(base.to_str().unwrap(), "Survival");
        let exp_dir = LabEngine::resolve_lab_world_dir(base.to_str().unwrap(), "Survival").unwrap();
        assert!(!is_experimental_world_path(&vanilla_dir));
        assert!(is_experimental_world_path(&exp_dir));

        let mut lab = LabEngine::new();
        lab.experimental_enabled = true;
        assert!(lab.toggle(ExperimentalFeature::WfcDungeons));
        assert!(lab
            .save_config_to_experimental_dir(base.to_str().unwrap(), "Survival")
            .is_ok());
        assert!(!vanilla_dir.exists());

        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let placed = lab.build_prebuilt(&mut store, PrebuiltTemplate::Tower, 0, 64, 0);
        assert!(!placed.is_empty());
        assert_ne!(store.get_block(-2, 64, -2), store.air_id());

        let (label, restored) = lab.undo_last(&mut store).expect("undo");
        assert!(label.contains("Tower"));
        assert!(!restored.is_empty());
        assert_eq!(store.get_block(-2, 64, -2), store.air_id());

        // Hibernación y wake < 50 ms
        store.set_block(4, 64, 4, block_state_hash_nbtx("minecraft:diamond_block"));
        let h = lab
            .hibernate_world(base.to_str().unwrap(), "Survival", 9000, &store)
            .unwrap();
        assert!(h.capture_us < LAB_HIBERNATION_TARGET_MS * 1000);
        let mut store2 = ChunkStore::flat_for_test(0, 1, 2);
        let (woke, wake_us) = lab
            .wake_world(base.to_str().unwrap(), "Survival", &mut store2)
            .unwrap();
        assert!(wake_us < LAB_HIBERNATION_TARGET_MS * 1000);
        assert_eq!(woke.world_time, 9000);
        assert_eq!(
            store2.get_block(4, 64, 4),
            block_state_hash_nbtx("minecraft:diamond_block")
        );

        // auto_sanitize_safe sobre temperatura crítica
        let mut ew = EntityWorld::new();
        for i in 0..30 {
            let _ = ew.spawn_mob("minecraft:cow", i as f32, 64.0, 0.0);
        }
        let mut dw = DropWorld::default();
        let outcome = auto_sanitize_safe(86.0, 75, &mut ew, &mut dw);
        assert_eq!(outcome.stage, ThermalStage::CriticalSanitize);
        assert!(outcome.culled_mobs > 0);
        assert!(ew.list().len() <= 16);

        let _ = std::fs::remove_dir_all(&base);
    }
}
