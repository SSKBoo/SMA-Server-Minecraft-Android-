//! Ola 38A — Pack Experimental `FurnitureVillagersPlus` (muebles funcionales, 4 profesiones extra y micro-estructuras).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FurnitureKind {
    WoodenChair,
    OakTable,
    DisplayShelf,
    DecorBarrel,
    HangingPlanter,
    SmokingChimney,
    HangingLantern,
    WoodPostSign,
}

impl FurnitureKind {
    pub fn is_sittable(self) -> bool {
        matches!(self, Self::WoodenChair)
    }

    pub fn emits_smoke(self) -> bool {
        matches!(self, Self::SmokingChimney)
    }

    pub fn block_id(self) -> &'static str {
        match self {
            Self::WoodenChair => "bedrockdroid:wooden_chair",
            Self::OakTable => "bedrockdroid:oak_table",
            Self::DisplayShelf => "bedrockdroid:display_shelf",
            Self::DecorBarrel => "bedrockdroid:decor_barrel",
            Self::HangingPlanter => "bedrockdroid:hanging_planter",
            Self::SmokingChimney => "bedrockdroid:smoking_chimney",
            Self::HangingLantern => "bedrockdroid:hanging_lantern",
            Self::WoodPostSign => "bedrockdroid:wood_post_sign",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraVillagerProfession {
    Carpenter,
    Herbalist,
    Chef,
    Artificer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraTradeSpec {
    pub tier: u8,
    pub cost_emeralds: u8,
    pub reward_item: &'static str,
    pub reward_count: u8,
}

impl ExtraVillagerProfession {
    pub fn workstation(self) -> &'static str {
        match self {
            Self::Carpenter => "minecraft:stonecutter",
            Self::Herbalist => "minecraft:composter",
            Self::Chef => "minecraft:smoker",
            Self::Artificer => "minecraft:smithing_table",
        }
    }

    pub fn trades(self, enabled: bool) -> &'static [ExtraTradeSpec] {
        if !enabled {
            return &[];
        }
        match self {
            Self::Carpenter => &[
                ExtraTradeSpec {
                    tier: 1,
                    cost_emeralds: 2,
                    reward_item: "bedrockdroid:wooden_chair",
                    reward_count: 2,
                },
                ExtraTradeSpec {
                    tier: 2,
                    cost_emeralds: 3,
                    reward_item: "bedrockdroid:oak_table",
                    reward_count: 1,
                },
                ExtraTradeSpec {
                    tier: 3,
                    cost_emeralds: 5,
                    reward_item: "bedrockdroid:smoking_chimney",
                    reward_count: 1,
                },
            ],
            Self::Herbalist => &[
                ExtraTradeSpec {
                    tier: 1,
                    cost_emeralds: 2,
                    reward_item: "bedrockdroid:hanging_planter",
                    reward_count: 2,
                },
                ExtraTradeSpec {
                    tier: 2,
                    cost_emeralds: 3,
                    reward_item: "minecraft:glow_berries",
                    reward_count: 6,
                },
                ExtraTradeSpec {
                    tier: 4,
                    cost_emeralds: 6,
                    reward_item: "minecraft:spore_blossom",
                    reward_count: 1,
                },
            ],
            Self::Chef => &[
                ExtraTradeSpec {
                    tier: 1,
                    cost_emeralds: 2,
                    reward_item: "bedrockdroid:tomato_soup",
                    reward_count: 2,
                },
                ExtraTradeSpec {
                    tier: 2,
                    cost_emeralds: 3,
                    reward_item: "bedrockdroid:street_taco",
                    reward_count: 3,
                },
                ExtraTradeSpec {
                    tier: 4,
                    cost_emeralds: 5,
                    reward_item: "bedrockdroid:hearty_pie",
                    reward_count: 1,
                },
            ],
            Self::Artificer => &[
                ExtraTradeSpec {
                    tier: 1,
                    cost_emeralds: 3,
                    reward_item: "bedrockdroid:ruby_torch",
                    reward_count: 4,
                },
                ExtraTradeSpec {
                    tier: 2,
                    cost_emeralds: 4,
                    reward_item: "bedrockdroid:prismarine_lantern",
                    reward_count: 2,
                },
                ExtraTradeSpec {
                    tier: 5,
                    cost_emeralds: 10,
                    reward_item: "bedrockdroid:climbing_rope",
                    reward_count: 4,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VillageMicroStructure {
    RoadsideInn,
    BotanicalGreenhouse,
    TimberWatchtower,
    TravelerCamp,
}

impl VillageMicroStructure {
    pub fn footprint(self) -> (u8, u8, u8) {
        match self {
            Self::RoadsideInn => (11, 8, 9),
            Self::BotanicalGreenhouse => (9, 6, 9),
            Self::TimberWatchtower => (5, 14, 5),
            Self::TravelerCamp => (7, 4, 7),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chair_is_sittable_and_trades_respect_toggle() {
        assert!(FurnitureKind::WoodenChair.is_sittable());
        assert!(FurnitureKind::SmokingChimney.emits_smoke());
        assert!(ExtraVillagerProfession::Chef.trades(false).is_empty());
        assert_eq!(ExtraVillagerProfession::Chef.trades(true).len(), 3);
    }

    #[test]
    fn microstructures_have_valid_footprints() {
        let (w, h, d) = VillageMicroStructure::TimberWatchtower.footprint();
        assert_eq!((w, h, d), (5, 14, 5));
    }
}
