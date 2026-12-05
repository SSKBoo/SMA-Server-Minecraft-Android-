use crate::inventory::InvSlot;
use serde::{Deserialize, Serialize};

pub const BREW_TICKS: u16 = 400;
pub const BLAZE_FUEL_CHARGES: u8 = 20;

pub const ITEM_POTION: i32 = 373;
pub const ITEM_NETHER_WART: i32 = 372;
pub const ITEM_REDSTONE: i32 = 331;
pub const ITEM_GLOWSTONE_DUST: i32 = 348;
pub const ITEM_SUGAR: i32 = 353;
pub const ITEM_BLAZE_POWDER: i32 = 377;
pub const ITEM_MAGMA_CREAM: i32 = 378;
pub const ITEM_GLISTERING_MELON: i32 = 382;
pub const ITEM_SPIDER_EYE: i32 = 375;
pub const ITEM_GOLDEN_CARROT: i32 = 396;
pub const ITEM_PHANTOM_MEMBRANE: i32 = 470;

/// Tipos de poción codificados en `InvSlot.damage` para `ITEM_POTION (373)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u16)]
pub enum PotionKind {
    WaterBottle = 0,
    Awkward = 4,
    NightVision = 5,
    NightVisionLong = 6,
    FireResistance = 12,
    FireResistanceLong = 13,
    Speed = 14,
    SpeedLong = 15,
    SpeedStrong = 16,
    Healing = 21,
    HealingStrong = 22,
    Poison = 25,
    PoisonLong = 26,
    PoisonStrong = 27,
    SlowFalling = 40,
    SlowFallingLong = 41,
}

impl PotionKind {
    pub fn from_damage(dmg: u16) -> Option<Self> {
        match dmg {
            0 => Some(Self::WaterBottle),
            4 => Some(Self::Awkward),
            5 => Some(Self::NightVision),
            6 => Some(Self::NightVisionLong),
            12 => Some(Self::FireResistance),
            13 => Some(Self::FireResistanceLong),
            14 => Some(Self::Speed),
            15 => Some(Self::SpeedLong),
            16 => Some(Self::SpeedStrong),
            21 => Some(Self::Healing),
            22 => Some(Self::HealingStrong),
            25 => Some(Self::Poison),
            26 => Some(Self::PoisonLong),
            27 => Some(Self::PoisonStrong),
            40 => Some(Self::SlowFalling),
            41 => Some(Self::SlowFallingLong),
            _ => None,
        }
    }
}

pub fn brew_output(bottle: &InvSlot, ingredient_id: i32) -> Option<u16> {
    if bottle.is_empty() || bottle.network_id != ITEM_POTION {
        return None;
    }
    let kind = PotionKind::from_damage(bottle.damage)?;
    let next = match (kind, ingredient_id) {
        (PotionKind::WaterBottle, ITEM_NETHER_WART) => PotionKind::Awkward,
        (PotionKind::Awkward, ITEM_SUGAR) => PotionKind::Speed,
        (PotionKind::Awkward, ITEM_MAGMA_CREAM) => PotionKind::FireResistance,
        (PotionKind::Awkward, ITEM_GLISTERING_MELON) => PotionKind::Healing,
        (PotionKind::Awkward, ITEM_SPIDER_EYE) => PotionKind::Poison,
        (PotionKind::Awkward, ITEM_GOLDEN_CARROT) => PotionKind::NightVision,
        (PotionKind::Awkward, ITEM_PHANTOM_MEMBRANE) => PotionKind::SlowFalling,
        // Modificador Redstone (extender duración)
        (PotionKind::Speed, ITEM_REDSTONE) => PotionKind::SpeedLong,
        (PotionKind::FireResistance, ITEM_REDSTONE) => PotionKind::FireResistanceLong,
        (PotionKind::Poison, ITEM_REDSTONE) => PotionKind::PoisonLong,
        (PotionKind::NightVision, ITEM_REDSTONE) => PotionKind::NightVisionLong,
        (PotionKind::SlowFalling, ITEM_REDSTONE) => PotionKind::SlowFallingLong,
        // Modificador Glowstone (amplificar potencia)
        (PotionKind::Speed, ITEM_GLOWSTONE_DUST) => PotionKind::SpeedStrong,
        (PotionKind::Healing, ITEM_GLOWSTONE_DUST) => PotionKind::HealingStrong,
        (PotionKind::Poison, ITEM_GLOWSTONE_DUST) => PotionKind::PoisonStrong,
        _ => return None,
    };
    Some(next as u16)
}

#[derive(Debug, Clone)]
pub struct BrewingStandState {
    pub bottles: [InvSlot; 3],
    pub ingredient: InvSlot,
    pub fuel: InvSlot,
    pub fuel_charges: u8,
    pub brew_time: u16,
}

impl Default for BrewingStandState {
    fn default() -> Self {
        Self {
            bottles: [InvSlot::empty(); 3],
            ingredient: InvSlot::empty(),
            fuel: InvSlot::empty(),
            fuel_charges: 0,
            brew_time: 0,
        }
    }
}

impl BrewingStandState {
    pub fn can_brew(&self) -> bool {
        if self.ingredient.is_empty() {
            return false;
        }
        self.bottles
            .iter()
            .any(|b| brew_output(b, self.ingredient.network_id).is_some())
    }

    /// Avanza 1 tick (20 TPS). Devuelve `true` cuando completa una destilación (400 ticks).
    pub fn tick(&mut self) -> bool {
        if !self.can_brew() {
            self.brew_time = 0;
            return false;
        }
        if self.fuel_charges == 0 {
            if !self.fuel.is_empty() && self.fuel.network_id == ITEM_BLAZE_POWDER {
                self.fuel_charges = BLAZE_FUEL_CHARGES;
                if self.fuel.count <= 1 {
                    self.fuel = InvSlot::empty();
                } else {
                    self.fuel.count -= 1;
                }
            } else {
                self.brew_time = 0;
                return false;
            }
        }
        if self.brew_time == 0 {
            self.brew_time = BREW_TICKS;
        }
        self.brew_time -= 1;
        if self.brew_time > 0 {
            return false;
        }

        let ing_id = self.ingredient.network_id;
        for b in &mut self.bottles {
            if let Some(next_dmg) = brew_output(b, ing_id) {
                b.damage = next_dmg;
            }
        }
        if self.ingredient.count <= 1 {
            self.ingredient = InvSlot::empty();
        } else {
            self.ingredient.count -= 1;
        }
        self.fuel_charges = self.fuel_charges.saturating_sub(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(network_id: i32, count: u16, damage: u16) -> InvSlot {
        InvSlot {
            network_id,
            count,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage,
            enchants: [None; 3],
        }
    }

    #[test]
    fn brewing_stand_brews_awkward_then_speed_and_modifiers() {
        let mut stand = BrewingStandState::default();
        stand.bottles[0] = slot(ITEM_POTION, 1, PotionKind::WaterBottle as u16);
        stand.bottles[1] = slot(ITEM_POTION, 1, PotionKind::WaterBottle as u16);
        stand.fuel = slot(ITEM_BLAZE_POWDER, 1, 0);
        stand.ingredient = slot(ITEM_NETHER_WART, 1, 0);

        let mut completed = false;
        for _ in 0..BREW_TICKS {
            if stand.tick() {
                completed = true;
            }
        }
        assert!(completed);
        assert_eq!(stand.fuel_charges, 19);
        assert!(stand.fuel.is_empty());
        assert_eq!(stand.bottles[0].damage, PotionKind::Awkward as u16);
        assert_eq!(stand.bottles[1].damage, PotionKind::Awkward as u16);

        // Awkward + Sugar -> Speed
        stand.ingredient = slot(ITEM_SUGAR, 1, 0);
        for _ in 0..BREW_TICKS {
            stand.tick();
        }
        assert_eq!(stand.bottles[0].damage, PotionKind::Speed as u16);

        // Speed + Glowstone -> SpeedStrong
        stand.ingredient = slot(ITEM_GLOWSTONE_DUST, 1, 0);
        for _ in 0..BREW_TICKS {
            stand.tick();
        }
        assert_eq!(stand.bottles[0].damage, PotionKind::SpeedStrong as u16);
        assert_eq!(stand.fuel_charges, 17);
    }
}
