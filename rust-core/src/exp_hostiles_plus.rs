//! Ola 38B — Pack Experimental `IllagersHostilesPlus` (pillagers extra y hostiles balanceados por bioma).
//! Dificultad moderada, daño y cooldowns justos, con cap de densidad por chunk.

use serde::{Deserialize, Serialize};

pub const MAX_EXTRA_HOSTILES_PER_CHUNK: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraHostileKind {
    Iceologer,
    Firecaller,
    Archivist,
    DesertMummy,
    BogSkeleton,
    TaigaStalker,
    CaveCrawler,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HostileProfile {
    pub kind: ExtraHostileKind,
    pub is_illager: bool,
    pub max_hp: f32,
    pub base_damage: f32,
    pub attack_cooldown_ticks: u16,
    pub drop_item: &'static str,
}

pub fn hostile_profile(kind: ExtraHostileKind) -> HostileProfile {
    match kind {
        ExtraHostileKind::Iceologer => HostileProfile {
            kind,
            is_illager: true,
            max_hp: 26.0,
            base_damage: 5.0,
            attack_cooldown_ticks: 45,
            drop_item: "minecraft:emerald",
        },
        ExtraHostileKind::Firecaller => HostileProfile {
            kind,
            is_illager: true,
            max_hp: 28.0,
            base_damage: 6.0,
            attack_cooldown_ticks: 50,
            drop_item: "minecraft:blaze_powder",
        },
        ExtraHostileKind::Archivist => HostileProfile {
            kind,
            is_illager: true,
            max_hp: 24.0,
            base_damage: 3.0,
            attack_cooldown_ticks: 60,
            drop_item: "minecraft:book",
        },
        ExtraHostileKind::DesertMummy => HostileProfile {
            kind,
            is_illager: false,
            max_hp: 24.0,
            base_damage: 4.5,
            attack_cooldown_ticks: 24,
            drop_item: "minecraft:gold_nugget",
        },
        ExtraHostileKind::BogSkeleton => HostileProfile {
            kind,
            is_illager: false,
            max_hp: 20.0,
            base_damage: 4.0,
            attack_cooldown_ticks: 32,
            drop_item: "minecraft:arrow",
        },
        ExtraHostileKind::TaigaStalker => HostileProfile {
            kind,
            is_illager: false,
            max_hp: 22.0,
            base_damage: 5.0,
            attack_cooldown_ticks: 28,
            drop_item: "minecraft:bone",
        },
        ExtraHostileKind::CaveCrawler => HostileProfile {
            kind,
            is_illager: false,
            max_hp: 18.0,
            base_damage: 4.0,
            attack_cooldown_ticks: 22,
            drop_item: "minecraft:coal",
        },
    }
}

/// Selecciona refuerzos illager balanceados para una oleada de raid (`wave >= 2`).
pub fn raid_wave_illagers(enabled: bool, wave: u8) -> Vec<ExtraHostileKind> {
    if !enabled || wave < 2 {
        return Vec::new();
    }
    match wave {
        2 => vec![ExtraHostileKind::Iceologer],
        3 => vec![ExtraHostileKind::Iceologer, ExtraHostileKind::Archivist],
        _ => vec![
            ExtraHostileKind::Iceologer,
            ExtraHostileKind::Firecaller,
            ExtraHostileKind::Archivist,
        ],
    }
}

/// Elige un hostil temático de bioma respetando el cap de densidad para no exagerar el spawneo.
pub fn pick_biome_hostile(
    enabled: bool,
    biome_name: &str,
    existing_in_chunk: usize,
) -> Option<ExtraHostileKind> {
    if !enabled || existing_in_chunk >= MAX_EXTRA_HOSTILES_PER_CHUNK {
        return None;
    }
    let b = biome_name.to_ascii_lowercase();
    if b.contains("desert") || b.contains("badlands") {
        Some(ExtraHostileKind::DesertMummy)
    } else if b.contains("swamp") || b.contains("mangrove") {
        Some(ExtraHostileKind::BogSkeleton)
    } else if b.contains("taiga") || b.contains("snow") {
        Some(ExtraHostileKind::TaigaStalker)
    } else if b.contains("cave") || b.contains("deep") {
        Some(ExtraHostileKind::CaveCrawler)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_toggle_and_chunk_density_cap() {
        assert!(pick_biome_hostile(false, "desert", 0).is_none());
        assert_eq!(
            pick_biome_hostile(true, "desert", 0),
            Some(ExtraHostileKind::DesertMummy)
        );
        assert!(pick_biome_hostile(true, "desert", MAX_EXTRA_HOSTILES_PER_CHUNK).is_none());
    }

    #[test]
    fn raid_waves_scale_moderately() {
        assert!(raid_wave_illagers(true, 1).is_empty());
        assert_eq!(
            raid_wave_illagers(true, 2),
            vec![ExtraHostileKind::Iceologer]
        );
        assert_eq!(raid_wave_illagers(true, 4).len(), 3);
        assert!(hostile_profile(ExtraHostileKind::Firecaller).base_damage <= 6.0);
    }
}
