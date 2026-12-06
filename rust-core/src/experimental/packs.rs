use crate::config::HardwareTier;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::Path;

pub const WCAG_MAX_FLASHES_PER_SEC: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreativePackId {
    ActionFx,
    LivingSkies,
    BossArena,
    LivingVillages,
    WfcDungeons,
    DynamicEvents,
    RelicItems,
    TacticalRedstone,
    BiomeAudioHooks,
    ParkourTrials,
}

impl CreativePackId {
    pub const ALL: [Self; 10] = [
        Self::ActionFx,
        Self::LivingSkies,
        Self::BossArena,
        Self::LivingVillages,
        Self::WfcDungeons,
        Self::DynamicEvents,
        Self::RelicItems,
        Self::TacticalRedstone,
        Self::BiomeAudioHooks,
        Self::ParkourTrials,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ActionFx => "action_fx",
            Self::LivingSkies => "living_skies",
            Self::BossArena => "boss_arena",
            Self::LivingVillages => "living_villages",
            Self::WfcDungeons => "wfc_dungeons",
            Self::DynamicEvents => "dynamic_events",
            Self::RelicItems => "relic_items",
            Self::TacticalRedstone => "tactical_redstone",
            Self::BiomeAudioHooks => "biome_audio_hooks",
            Self::ParkourTrials => "parkour_trials",
        }
    }

    pub fn from_str_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "action_fx" => Some(Self::ActionFx),
            "living_skies" => Some(Self::LivingSkies),
            "boss_arena" => Some(Self::BossArena),
            "living_villages" => Some(Self::LivingVillages),
            "wfc_dungeons" => Some(Self::WfcDungeons),
            "dynamic_events" => Some(Self::DynamicEvents),
            "relic_items" => Some(Self::RelicItems),
            "tactical_redstone" => Some(Self::TacticalRedstone),
            "biome_audio_hooks" => Some(Self::BiomeAudioHooks),
            "parkour_trials" => Some(Self::ParkourTrials),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ActionFx => "ActionFX Combate (WCAG 2.3.1)",
            Self::LivingSkies => "Cielos Vivos (Auroras/Meteoros)",
            Self::BossArena => "Boss Arena (Utility AI / BT)",
            Self::LivingVillages => "Aldeas Vivas (Behavior Trees)",
            Self::WfcDungeons => "Mazmorras WFC (Terr PlanGate)",
            Self::DynamicEvents => "Eventos Dinámicos (wf-* + Cicada)",
            Self::RelicItems => "Reliquias de Laboratorio",
            Self::TacticalRedstone => "Redstone Táctica",
            Self::BiomeAudioHooks => "Biome Audio Hooks (Fallback silencioso)",
            Self::ParkourTrials => "Pruebas de Parkour",
        }
    }

    pub fn load_cost_for_tier(self, tier: HardwareTier) -> &'static str {
        match (self, tier) {
            (Self::WfcDungeons | Self::BossArena | Self::LivingVillages, HardwareTier::Eco) => {
                "Alta (Eco: limitado por ResourceGuard)"
            }
            (Self::ActionFx | Self::DynamicEvents | Self::TacticalRedstone, HardwareTier::Eco) => {
                "Media"
            }
            (_, HardwareTier::Full) => "Ligera",
            _ => "Baja-Media",
        }
    }
}

/// Compuerta estricta WCAG 2.3.1 para `action_fx`: máximo 3 destellos/s y 0 flashes rojos a pantalla completa.
#[derive(Debug, Default)]
pub struct WcagFlashLimiter {
    timestamps_ms: VecDeque<u64>,
}

impl WcagFlashLimiter {
    pub fn allow_flash(&mut self, now_ms: u64, is_fullscreen_red: bool) -> bool {
        if is_fullscreen_red {
            return false;
        }
        while let Some(&front) = self.timestamps_ms.front() {
            if now_ms.saturating_sub(front) >= 1_000 {
                self.timestamps_ms.pop_front();
            } else {
                break;
            }
        }
        if self.timestamps_ms.len() >= WCAG_MAX_FLASHES_PER_SEC {
            return false;
        }
        self.timestamps_ms.push_back(now_ms);
        true
    }
}

/// Utility AI / Behavior Tree determinista para `boss_arena`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossBtDecision {
    EnragePhase,
    RangedVolley,
    AreaShockwave,
    MeleePursuit,
}

pub fn evaluate_boss_arena_bt(
    hp_ratio: f32,
    target_dist: f32,
    cooldown_ready: bool,
) -> BossBtDecision {
    if hp_ratio < 0.35 && cooldown_ready {
        BossBtDecision::EnragePhase
    } else if target_dist > 10.0 {
        BossBtDecision::RangedVolley
    } else if target_dist <= 4.0 && cooldown_ready {
        BossBtDecision::AreaShockwave
    } else {
        BossBtDecision::MeleePursuit
    }
}

/// Behavior Tree determinista para `living_villages`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VillagerBtDecision {
    GuardPatrol,
    FairMarket,
    SeekShelter,
    WorkstationRoutine,
}

pub fn evaluate_living_village_bt(
    is_night: bool,
    is_raid: bool,
    is_guard: bool,
) -> VillagerBtDecision {
    if is_raid {
        if is_guard {
            VillagerBtDecision::GuardPatrol
        } else {
            VillagerBtDecision::SeekShelter
        }
    } else if is_night {
        VillagerBtDecision::SeekShelter
    } else if is_guard {
        VillagerBtDecision::GuardPatrol
    } else {
        VillagerBtDecision::FairMarket
    }
}

/// Hook de audio para `biome_audio_hooks`: usa `.mcpack` solo si está instalado; fallback silencioso si falta.
pub fn resolve_biome_audio_cue(biome: &str, heavy_audio_installed: bool) -> Option<String> {
    if !heavy_audio_installed {
        return None;
    }
    Some(format!(
        "ambient.experimental.{}",
        biome.trim().to_ascii_lowercase()
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreativePackDescriptor {
    pub pack_id: String,
    pub display_name: String,
    pub enabled: bool,
    pub load_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CreativePacksRegistry {
    pub switches: BTreeMap<String, bool>,
}

impl CreativePacksRegistry {
    pub fn new() -> Self {
        let mut switches = BTreeMap::new();
        for p in CreativePackId::ALL {
            switches.insert(p.as_str().to_string(), false);
        }
        Self { switches }
    }

    pub fn load_from_world_dir(exp_world_dir: &Path) -> Self {
        let mut reg = Self::new();
        let path = exp_world_dir.join("packs_config.json");
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(disk) = serde_json::from_str::<Self>(&raw) {
                for (k, v) in disk.switches {
                    if CreativePackId::from_str_id(&k).is_some() {
                        reg.switches.insert(k, v);
                    }
                }
            }
        }
        reg
    }

    pub fn save_to_world_dir(&self, exp_world_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(exp_world_dir)?;
        let path = exp_world_dir.join("packs_config.json");
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &path)
    }

    pub fn is_enabled(&self, id: CreativePackId) -> bool {
        self.switches.get(id.as_str()).copied().unwrap_or(false)
    }

    pub fn set_enabled(&mut self, pack_id: &str, enabled: bool) -> bool {
        let Some(id) = CreativePackId::from_str_id(pack_id) else {
            return false;
        };
        self.switches.insert(id.as_str().to_string(), enabled);
        true
    }

    pub fn descriptors(&self, tier: HardwareTier) -> Vec<CreativePackDescriptor> {
        CreativePackId::ALL
            .iter()
            .map(|&id| CreativePackDescriptor {
                pack_id: id.as_str().to_string(),
                display_name: id.display_name().to_string(),
                enabled: self.is_enabled(id),
                load_label: id.load_cost_for_tier(tier).to_string(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creative_packs_switches_wcag_bt_and_audio_fallback_work() {
        let tmp =
            std::env::temp_dir().join(format!("bedrockdroid_ola37_packs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);

        let mut reg = CreativePacksRegistry::new();
        assert_eq!(reg.descriptors(HardwareTier::Eco).len(), 10);
        assert!(!reg.is_enabled(CreativePackId::ActionFx));
        assert!(reg.set_enabled("action_fx", true));
        assert!(reg.set_enabled("parkour_trials", true));
        assert!(!reg.set_enabled("unknown_pack", true));
        reg.save_to_world_dir(&tmp).unwrap();

        let reloaded = CreativePacksRegistry::load_from_world_dir(&tmp);
        assert!(reloaded.is_enabled(CreativePackId::ActionFx));
        assert!(reloaded.is_enabled(CreativePackId::ParkourTrials));
        assert!(!reloaded.is_enabled(CreativePackId::BossArena));

        // WCAG 2.3.1: max 3 flashes/s, never fullscreen red
        let mut wcag = WcagFlashLimiter::default();
        assert!(!wcag.allow_flash(100, true));
        assert!(wcag.allow_flash(100, false));
        assert!(wcag.allow_flash(300, false));
        assert!(wcag.allow_flash(500, false));
        assert!(!wcag.allow_flash(700, false)); // 4th within 1s blocked
        assert!(wcag.allow_flash(1150, false)); // window slid past 100ms

        // Behavior Trees & audio silent fallback
        assert_eq!(
            evaluate_boss_arena_bt(0.2, 5.0, true),
            BossBtDecision::EnragePhase
        );
        assert_eq!(
            evaluate_living_village_bt(false, true, true),
            VillagerBtDecision::GuardPatrol
        );
        assert_eq!(resolve_biome_audio_cue("cherry_grove", false), None);
        assert_eq!(
            resolve_biome_audio_cue("cherry_grove", true).as_deref(),
            Some("ambient.experimental.cherry_grove")
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
