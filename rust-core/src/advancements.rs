use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AdvancementId {
    MineStone,
    SmeltIron,
    EnterTheNether,
    FindFortress,
    KillDragon,
    HeroOfTheVillage,
    NetheriteArmor,
    WhatADeal,
    MonsterHunter,
}

impl AdvancementId {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::MineStone => "mine_stone",
            Self::SmeltIron => "smelt_iron",
            Self::EnterTheNether => "enter_the_nether",
            Self::FindFortress => "find_fortress",
            Self::KillDragon => "kill_dragon",
            Self::HeroOfTheVillage => "hero_of_the_village",
            Self::NetheriteArmor => "netherite_armor",
            Self::WhatADeal => "what_a_deal",
            Self::MonsterHunter => "monster_hunter",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mine_stone" | "minecraft:story/mine_stone" => Some(Self::MineStone),
            "smelt_iron" | "minecraft:story/smelt_iron" => Some(Self::SmeltIron),
            "enter_the_nether" | "minecraft:story/enter_the_nether" => Some(Self::EnterTheNether),
            "find_fortress" | "minecraft:nether/find_fortress" => Some(Self::FindFortress),
            "kill_dragon" | "minecraft:end/kill_dragon" => Some(Self::KillDragon),
            "hero_of_the_village" | "minecraft:adventure/hero_of_the_village" => {
                Some(Self::HeroOfTheVillage)
            }
            "netherite_armor" | "minecraft:nether/netherite_armor" => Some(Self::NetheriteArmor),
            "what_a_deal" | "minecraft:adventure/trade" => Some(Self::WhatADeal),
            "monster_hunter" | "minecraft:adventure/kill_a_mob" => Some(Self::MonsterHunter),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::MineStone => "Edad de Piedra",
            Self::SmeltIron => "Adquiere Hardware",
            Self::EnterTheNether => "Tenemos que ir más profundo",
            Self::FindFortress => "Una terrible fortaleza",
            Self::KillDragon => "Libera el End",
            Self::HeroOfTheVillage => "Héroe de la Aldea",
            Self::NetheriteArmor => "Cúbreme de escombros",
            Self::WhatADeal => "¡Qué ganga!",
            Self::MonsterHunter => "Cazador de monstruos",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AdvancementProgress {
    pub unlocked: HashSet<String>,
}

impl AdvancementProgress {
    pub fn grant(&mut self, id: AdvancementId, player_name: &str) -> Option<String> {
        if !self.unlocked.insert(id.as_key().to_string()) {
            return None;
        }
        Some(format!(
            "{} ha conseguido el logro [{}]",
            player_name,
            id.title()
        ))
    }

    pub fn has(&self, id: AdvancementId) -> bool {
        self.unlocked.contains(id.as_key())
    }

    pub fn export_keys(&self) -> Vec<String> {
        let mut v: Vec<String> = self.unlocked.iter().cloned().collect();
        v.sort();
        v
    }

    pub fn import_keys(&mut self, keys: &[String]) {
        self.unlocked.clear();
        for k in keys {
            if AdvancementId::from_key(k).is_some() {
                self.unlocked.insert(k.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advancements_grant_once_and_roundtrip_keys() {
        let mut ap = AdvancementProgress::default();
        let msg = ap
            .grant(AdvancementId::KillDragon, "Steve")
            .expect("first grant");
        assert!(msg.contains("Libera el End"));
        assert!(ap.grant(AdvancementId::KillDragon, "Steve").is_none());
        assert!(ap.has(AdvancementId::KillDragon));

        let exported = ap.export_keys();
        let mut ap2 = AdvancementProgress::default();
        ap2.import_keys(&exported);
        assert!(ap2.has(AdvancementId::KillDragon));
    }
}
