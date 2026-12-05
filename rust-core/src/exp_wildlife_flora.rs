//! Ola 38A — Pack Experimental `WildlifeFloraPlus` (fauna pasiva ambiental y flora por bioma).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WildlifeSpecies {
    Deer,
    Duck,
    Owl,
    Crab,
    Jellyfish,
    ArcticFox,
    FireflySwarm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraFloraKind {
    GlowBloom,
    WildBerryBush,
    GiantCaveShroom,
    RiverLotus,
    GoldenReed,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WildlifeProfile {
    pub species: WildlifeSpecies,
    pub max_hp: f32,
    pub speed: f32,
    pub drop_item: &'static str,
    pub max_per_chunk: u8,
}

pub fn wildlife_profile(species: WildlifeSpecies) -> WildlifeProfile {
    match species {
        WildlifeSpecies::Deer => WildlifeProfile {
            species,
            max_hp: 12.0,
            speed: 0.28,
            drop_item: "minecraft:leather",
            max_per_chunk: 3,
        },
        WildlifeSpecies::Duck => WildlifeProfile {
            species,
            max_hp: 6.0,
            speed: 0.22,
            drop_item: "minecraft:feather",
            max_per_chunk: 4,
        },
        WildlifeSpecies::Owl => WildlifeProfile {
            species,
            max_hp: 8.0,
            speed: 0.30,
            drop_item: "minecraft:feather",
            max_per_chunk: 2,
        },
        WildlifeSpecies::Crab => WildlifeProfile {
            species,
            max_hp: 8.0,
            speed: 0.18,
            drop_item: "minecraft:kelp",
            max_per_chunk: 4,
        },
        WildlifeSpecies::Jellyfish => WildlifeProfile {
            species,
            max_hp: 6.0,
            speed: 0.14,
            drop_item: "minecraft:glow_ink_sac",
            max_per_chunk: 3,
        },
        WildlifeSpecies::ArcticFox => WildlifeProfile {
            species,
            max_hp: 10.0,
            speed: 0.32,
            drop_item: "minecraft:sweet_berries",
            max_per_chunk: 2,
        },
        WildlifeSpecies::FireflySwarm => WildlifeProfile {
            species,
            max_hp: 2.0,
            speed: 0.16,
            drop_item: "minecraft:glowstone_dust",
            max_per_chunk: 2,
        },
    }
}

pub fn biome_wildlife_candidates(enabled: bool, biome_name: &str) -> &'static [WildlifeSpecies] {
    if !enabled {
        return &[];
    }
    let b = biome_name.to_ascii_lowercase();
    if b.contains("ocean") || b.contains("beach") {
        &[WildlifeSpecies::Crab, WildlifeSpecies::Jellyfish]
    } else if b.contains("snow") || b.contains("taiga") || b.contains("frozen") {
        &[
            WildlifeSpecies::ArcticFox,
            WildlifeSpecies::Owl,
            WildlifeSpecies::Deer,
        ]
    } else if b.contains("swamp") || b.contains("river") || b.contains("mangrove") {
        &[WildlifeSpecies::Duck, WildlifeSpecies::FireflySwarm]
    } else {
        &[
            WildlifeSpecies::Deer,
            WildlifeSpecies::Duck,
            WildlifeSpecies::Owl,
        ]
    }
}

pub fn biome_flora_candidates(enabled: bool, biome_name: &str) -> &'static [ExtraFloraKind] {
    if !enabled {
        return &[];
    }
    let b = biome_name.to_ascii_lowercase();
    if b.contains("cave") || b.contains("lush") {
        &[ExtraFloraKind::GlowBloom, ExtraFloraKind::GiantCaveShroom]
    } else if b.contains("swamp") || b.contains("river") {
        &[ExtraFloraKind::RiverLotus, ExtraFloraKind::GoldenReed]
    } else {
        &[ExtraFloraKind::WildBerryBush, ExtraFloraKind::GlowBloom]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_returns_empty_candidates() {
        assert!(biome_wildlife_candidates(false, "forest").is_empty());
        assert!(biome_flora_candidates(false, "lush_caves").is_empty());
    }

    #[test]
    fn biome_tables_map_cleanly_with_chunk_caps() {
        let ocean = biome_wildlife_candidates(true, "warm_ocean");
        assert!(ocean.contains(&WildlifeSpecies::Crab));
        assert!(wildlife_profile(WildlifeSpecies::Crab).max_per_chunk <= 4);

        let cave_flora = biome_flora_candidates(true, "lush_caves");
        assert!(cave_flora.contains(&ExtraFloraKind::GiantCaveShroom));
    }
}
