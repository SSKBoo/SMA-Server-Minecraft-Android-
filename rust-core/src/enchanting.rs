use crate::inventory::InvSlot;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EnchantId {
    Protection = 0,
    FeatherFalling = 2,
    Sharpness = 9,
    Efficiency = 15,
    Unbreaking = 17,
    Power = 19,
    Impaling = 29,
    Riptide = 30,
    Loyalty = 31,
    Channeling = 32,
    Multishot = 33,
    Piercing = 34,
    QuickCharge = 35,
}

impl EnchantId {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Protection),
            2 => Some(Self::FeatherFalling),
            9 => Some(Self::Sharpness),
            15 => Some(Self::Efficiency),
            17 => Some(Self::Unbreaking),
            19 => Some(Self::Power),
            29 => Some(Self::Impaling),
            30 => Some(Self::Riptide),
            31 => Some(Self::Loyalty),
            32 => Some(Self::Channeling),
            33 => Some(Self::Multishot),
            34 => Some(Self::Piercing),
            35 => Some(Self::QuickCharge),
            _ => None,
        }
    }
}

pub fn crossbow_charge_ticks(quick_charge_level: u8) -> u16 {
    25u16.saturating_sub(u16::from(quick_charge_level.min(3)) * 5)
}

pub fn riptide_launch_velocity(
    riptide_level: u8,
    in_water_or_rain: bool,
    look_dir: (f32, f32, f32),
) -> Option<(f32, f32, f32)> {
    if !in_water_or_rain || riptide_level == 0 {
        return None;
    }
    let len = (look_dir.0 * look_dir.0 + look_dir.1 * look_dir.1 + look_dir.2 * look_dir.2)
        .sqrt()
        .max(0.001);
    let speed = 1.2 + 0.4 * f32::from(riptide_level.min(3));
    Some((
        (look_dir.0 / len) * speed,
        (look_dir.1 / len) * speed,
        (look_dir.2 / len) * speed,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enchantment {
    pub id: EnchantId,
    pub level: u8,
}

pub fn get_enchant_level(slot: &InvSlot, id: EnchantId) -> u8 {
    slot.enchants
        .iter()
        .flatten()
        .find(|e| e.id == id)
        .map(|e| e.level)
        .unwrap_or(0)
}

/// Aplica o mejora un encantamiento en `slot` validando que `xp_level >= cost_levels`.
pub fn apply_enchantment(
    slot: &mut InvSlot,
    xp_level: &mut u32,
    id: EnchantId,
    level: u8,
    cost_levels: u32,
) -> bool {
    if slot.is_empty() || *xp_level < cost_levels {
        return false;
    }
    let lvl = level.clamp(1, 5);
    if let Some(existing) = slot.enchants.iter_mut().flatten().find(|e| e.id == id) {
        *xp_level -= cost_levels;
        existing.level = existing.level.max(lvl);
        return true;
    }
    if let Some(empty_entry) = slot.enchants.iter_mut().find(|e| e.is_none()) {
        *xp_level -= cost_levels;
        *empty_entry = Some(Enchantment { id, level: lvl });
        return true;
    }
    false
}

pub fn sharpness_bonus(level: u8) -> f32 {
    if level == 0 {
        0.0
    } else {
        0.5 * f32::from(level) + 0.5
    }
}

pub fn efficiency_bonus(level: u8) -> f32 {
    if level == 0 {
        0.0
    } else {
        f32::from(level) * f32::from(level) + 1.0
    }
}

pub fn unbreaking_should_negate(level: u8, roll: u32) -> bool {
    level > 0 && !roll.is_multiple_of(u32::from(level) + 1)
}

pub fn protection_reduction(level: u8) -> f32 {
    (f32::from(level) * 0.04).min(0.64)
}

pub fn feather_falling_reduction(level: u8) -> f32 {
    (f32::from(level) * 0.12).min(0.80)
}

pub fn power_bonus(level: u8) -> f32 {
    if level == 0 {
        0.0
    } else {
        0.5 * f32::from(level) + 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enchanting_checks_xp_cost_and_applies_bonuses() {
        let mut slot = InvSlot {
            network_id: 278, // diamond_pickaxe
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 0,
            enchants: [None; 3],
        };
        let mut xp_lvl = 2u32;

        // Sin XP suficiente
        assert!(!apply_enchantment(
            &mut slot,
            &mut xp_lvl,
            EnchantId::Efficiency,
            3,
            5
        ));
        assert_eq!(xp_lvl, 2);

        // Con XP suficiente
        xp_lvl = 10;
        assert!(apply_enchantment(
            &mut slot,
            &mut xp_lvl,
            EnchantId::Efficiency,
            3,
            3
        ));
        assert!(apply_enchantment(
            &mut slot,
            &mut xp_lvl,
            EnchantId::Unbreaking,
            3,
            3
        ));
        assert_eq!(xp_lvl, 4);
        assert_eq!(get_enchant_level(&slot, EnchantId::Efficiency), 3);
        assert_eq!(efficiency_bonus(3), 10.0);
        assert_eq!(sharpness_bonus(5), 3.0);
        assert!((feather_falling_reduction(4) - 0.48).abs() < 1e-5);
        assert!(unbreaking_should_negate(3, 1));
        assert!(!unbreaking_should_negate(3, 4));
    }
}
