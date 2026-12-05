use crate::inventory::{InvSlot, PlayerInventory};
use crate::item_catalog::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Pickaxe,
    Axe,
    Shovel,
    Sword,
    Hoe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolTier {
    Wood,
    Gold,
    Stone,
    Iron,
    Diamond,
    Netherite,
}

impl ToolTier {
    pub const fn max_durability(self) -> u16 {
        match self {
            Self::Wood => 59,
            Self::Gold => 32,
            Self::Stone => 131,
            Self::Iron => 250,
            Self::Diamond => 1561,
            Self::Netherite => 2031,
        }
    }

    pub const fn mining_multiplier(self) -> f32 {
        match self {
            Self::Wood => 2.0,
            Self::Gold => 12.0,
            Self::Stone => 4.0,
            Self::Iron => 6.0,
            Self::Diamond => 8.0,
            Self::Netherite => 9.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolSpec {
    pub kind: ToolKind,
    pub tier: ToolTier,
    pub max_durability: u16,
    pub mining_multiplier: f32,
    pub melee_damage: f32,
}

impl ToolSpec {
    pub const fn new(kind: ToolKind, tier: ToolTier) -> Self {
        let melee_damage = match (kind, tier) {
            (ToolKind::Sword, ToolTier::Wood) | (ToolKind::Sword, ToolTier::Gold) => 4.0,
            (ToolKind::Sword, ToolTier::Stone) => 5.0,
            (ToolKind::Sword, ToolTier::Iron) => 6.0,
            (ToolKind::Sword, ToolTier::Diamond) => 7.0,
            (ToolKind::Sword, ToolTier::Netherite) => 8.0,
            (ToolKind::Axe, ToolTier::Wood) | (ToolKind::Axe, ToolTier::Gold) => 3.0,
            (ToolKind::Axe, ToolTier::Stone) => 4.0,
            (ToolKind::Axe, ToolTier::Iron) => 5.0,
            (ToolKind::Axe, ToolTier::Diamond) => 6.0,
            (ToolKind::Axe, ToolTier::Netherite) => 7.0,
            (ToolKind::Pickaxe, ToolTier::Wood) | (ToolKind::Pickaxe, ToolTier::Gold) => 2.0,
            (ToolKind::Pickaxe, ToolTier::Stone) => 3.0,
            (ToolKind::Pickaxe, ToolTier::Iron) => 4.0,
            (ToolKind::Pickaxe, ToolTier::Diamond) => 5.0,
            (ToolKind::Pickaxe, ToolTier::Netherite) => 6.0,
            (ToolKind::Shovel, ToolTier::Wood) | (ToolKind::Shovel, ToolTier::Gold) => 1.5,
            (ToolKind::Shovel, ToolTier::Stone) => 2.5,
            (ToolKind::Shovel, ToolTier::Iron) => 3.5,
            (ToolKind::Shovel, ToolTier::Diamond) => 4.5,
            (ToolKind::Shovel, ToolTier::Netherite) => 5.5,
            (ToolKind::Hoe, _) => 1.0,
        };
        Self {
            kind,
            tier,
            max_durability: tier.max_durability(),
            mining_multiplier: tier.mining_multiplier(),
            melee_damage,
        }
    }
}

/// Resuelve `ToolSpec` a partir del `network_id` canónico de Bedrock 1.26.60.
pub const fn tool_spec(network_id: i32) -> Option<ToolSpec> {
    match network_id {
        ITEM_WOODEN_SWORD => Some(ToolSpec::new(ToolKind::Sword, ToolTier::Wood)),
        ITEM_WOODEN_SHOVEL => Some(ToolSpec::new(ToolKind::Shovel, ToolTier::Wood)),
        ITEM_WOODEN_PICKAXE => Some(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Wood)),
        ITEM_WOODEN_AXE => Some(ToolSpec::new(ToolKind::Axe, ToolTier::Wood)),
        ITEM_WOODEN_HOE => Some(ToolSpec::new(ToolKind::Hoe, ToolTier::Wood)),

        ITEM_STONE_SWORD => Some(ToolSpec::new(ToolKind::Sword, ToolTier::Stone)),
        ITEM_STONE_SHOVEL => Some(ToolSpec::new(ToolKind::Shovel, ToolTier::Stone)),
        ITEM_STONE_PICKAXE => Some(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Stone)),
        ITEM_STONE_AXE => Some(ToolSpec::new(ToolKind::Axe, ToolTier::Stone)),
        ITEM_STONE_HOE => Some(ToolSpec::new(ToolKind::Hoe, ToolTier::Stone)),

        ITEM_IRON_SWORD => Some(ToolSpec::new(ToolKind::Sword, ToolTier::Iron)),
        ITEM_IRON_SHOVEL => Some(ToolSpec::new(ToolKind::Shovel, ToolTier::Iron)),
        ITEM_IRON_PICKAXE => Some(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Iron)),
        ITEM_IRON_AXE => Some(ToolSpec::new(ToolKind::Axe, ToolTier::Iron)),
        ITEM_IRON_HOE => Some(ToolSpec::new(ToolKind::Hoe, ToolTier::Iron)),

        ITEM_GOLDEN_SWORD => Some(ToolSpec::new(ToolKind::Sword, ToolTier::Gold)),
        ITEM_GOLDEN_SHOVEL => Some(ToolSpec::new(ToolKind::Shovel, ToolTier::Gold)),
        ITEM_GOLDEN_PICKAXE => Some(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Gold)),
        ITEM_GOLDEN_AXE => Some(ToolSpec::new(ToolKind::Axe, ToolTier::Gold)),
        ITEM_GOLDEN_HOE => Some(ToolSpec::new(ToolKind::Hoe, ToolTier::Gold)),

        ITEM_DIAMOND_SWORD => Some(ToolSpec::new(ToolKind::Sword, ToolTier::Diamond)),
        ITEM_DIAMOND_SHOVEL => Some(ToolSpec::new(ToolKind::Shovel, ToolTier::Diamond)),
        ITEM_DIAMOND_PICKAXE => Some(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Diamond)),
        ITEM_DIAMOND_AXE => Some(ToolSpec::new(ToolKind::Axe, ToolTier::Diamond)),
        ITEM_DIAMOND_HOE => Some(ToolSpec::new(ToolKind::Hoe, ToolTier::Diamond)),

        ITEM_NETHERITE_SWORD => Some(ToolSpec::new(ToolKind::Sword, ToolTier::Netherite)),
        ITEM_NETHERITE_SHOVEL => Some(ToolSpec::new(ToolKind::Shovel, ToolTier::Netherite)),
        ITEM_NETHERITE_PICKAXE => Some(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Netherite)),
        ITEM_NETHERITE_AXE => Some(ToolSpec::new(ToolKind::Axe, ToolTier::Netherite)),
        ITEM_NETHERITE_HOE => Some(ToolSpec::new(ToolKind::Hoe, ToolTier::Netherite)),
        _ => None,
    }
}

/// Tiempo de picado en ticks (20 TPS) según dureza del bloque y herramienta.
pub fn break_time_ticks(hardness: f32, tool: Option<ToolSpec>, matching_tool: bool) -> u32 {
    if !hardness.is_finite() || hardness <= 0.0 {
        return 0;
    }
    let seconds = if let Some(spec) = tool {
        if matching_tool {
            (hardness * 1.5) / spec.mining_multiplier
        } else {
            hardness * 5.0
        }
    } else {
        hardness * 5.0
    };
    (seconds * 20.0).ceil().max(1.0) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToolDamageResult {
    pub damaged: bool,
    pub broken: bool,
    pub remaining_durability: u16,
}

/// Tiempo de picado en ticks (20 TPS) con soporte para `Efficiency`.
pub fn effective_break_time_ticks(hardness: f32, slot: &InvSlot, matching_tool: bool) -> u32 {
    if !hardness.is_finite() || hardness <= 0.0 {
        return 0;
    }
    let eff_lvl =
        crate::enchanting::get_enchant_level(slot, crate::enchanting::EnchantId::Efficiency);
    let spec = tool_spec(slot.network_id);
    let seconds = if let Some(s) = spec {
        if matching_tool {
            let mult = s.mining_multiplier + crate::enchanting::efficiency_bonus(eff_lvl);
            (hardness * 1.5) / mult
        } else {
            hardness * 5.0
        }
    } else {
        hardness * 5.0
    };
    (seconds * 20.0).ceil().max(1.0) as u32
}

/// Daño melee efectivo considerando `Sharpness`.
pub fn effective_melee_damage(slot: &InvSlot) -> f32 {
    let base = tool_spec(slot.network_id)
        .map(|s| s.melee_damage)
        .unwrap_or(4.0);
    let sharp = crate::enchanting::get_enchant_level(slot, crate::enchanting::EnchantId::Sharpness);
    base + crate::enchanting::sharpness_bonus(sharp)
}

/// Desgasta `amount` puntos de durabilidad de la herramienta equipada en la mano principal.
/// Si alcanza `max_durability`, destruye la herramienta (`InvSlot::empty()`).
static UNBREAKING_ROLL_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn damage_held_tool(inv: &mut PlayerInventory, amount: u16) -> ToolDamageResult {
    let roll = UNBREAKING_ROLL_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    damage_held_tool_with_roll(inv, amount, roll)
}

pub fn damage_held_tool_with_roll(
    inv: &mut PlayerInventory,
    amount: u16,
    unbreaking_roll: u32,
) -> ToolDamageResult {
    if amount == 0 {
        return ToolDamageResult::default();
    }
    let idx = (inv.selected_hotbar_slot as usize).min(8);
    let slot = inv.slots[idx];
    if slot.is_empty() {
        return ToolDamageResult::default();
    }
    let Some(spec) = tool_spec(slot.network_id) else {
        return ToolDamageResult::default();
    };
    let unb_lvl =
        crate::enchanting::get_enchant_level(&slot, crate::enchanting::EnchantId::Unbreaking);
    if crate::enchanting::unbreaking_should_negate(unb_lvl, unbreaking_roll) {
        return ToolDamageResult {
            damaged: false,
            broken: false,
            remaining_durability: spec.max_durability.saturating_sub(slot.damage),
        };
    }
    let next_dmg = slot.damage.saturating_add(amount);
    if next_dmg >= spec.max_durability {
        inv.slots[idx] = InvSlot::empty();
        ToolDamageResult {
            damaged: true,
            broken: true,
            remaining_durability: 0,
        }
    } else {
        inv.slots[idx].damage = next_dmg;
        ToolDamageResult {
            damaged: true,
            broken: false,
            remaining_durability: spec.max_durability - next_dmg,
        }
    }
}

/// Especificación de armadura canónica: `(slot_index 0..3, defensa, max_durability)`.
pub const fn armor_spec(network_id: i32) -> Option<(usize, f32, u16)> {
    match network_id {
        ITEM_LEATHER_HELMET => Some((0, 1.0, 55)),
        ITEM_LEATHER_CHESTPLATE => Some((1, 3.0, 80)),
        ITEM_LEATHER_LEGGINGS => Some((2, 2.0, 75)),
        ITEM_LEATHER_BOOTS => Some((3, 1.0, 65)),

        ITEM_CHAINMAIL_HELMET => Some((0, 2.0, 165)),
        ITEM_CHAINMAIL_CHESTPLATE => Some((1, 5.0, 240)),
        ITEM_CHAINMAIL_LEGGINGS => Some((2, 4.0, 225)),
        ITEM_CHAINMAIL_BOOTS => Some((3, 1.0, 195)),

        ITEM_IRON_HELMET => Some((0, 2.0, 165)),
        ITEM_IRON_CHESTPLATE => Some((1, 6.0, 240)),
        ITEM_IRON_LEGGINGS => Some((2, 5.0, 225)),
        ITEM_IRON_BOOTS => Some((3, 2.0, 195)),

        ITEM_GOLDEN_HELMET => Some((0, 2.0, 77)),
        ITEM_GOLDEN_CHESTPLATE => Some((1, 5.0, 112)),
        ITEM_GOLDEN_LEGGINGS => Some((2, 3.0, 105)),
        ITEM_GOLDEN_BOOTS => Some((3, 1.0, 91)),

        ITEM_DIAMOND_HELMET => Some((0, 3.0, 363)),
        ITEM_DIAMOND_CHESTPLATE => Some((1, 8.0, 528)),
        ITEM_DIAMOND_LEGGINGS => Some((2, 6.0, 495)),
        ITEM_DIAMOND_BOOTS => Some((3, 3.0, 429)),

        ITEM_NETHERITE_HELMET => Some((0, 3.0, 407)),
        ITEM_NETHERITE_CHESTPLATE => Some((1, 8.0, 592)),
        ITEM_NETHERITE_LEGGINGS => Some((2, 6.0, 555)),
        ITEM_NETHERITE_BOOTS => Some((3, 3.0, 481)),

        ITEM_TURTLE_HELMET => Some((0, 2.0, 275)),
        _ => None,
    }
}

/// Calcula la defensa total de las 4 ranuras de armadura (`0.0..=20.0`).
pub fn total_armor_defense(armor: &[InvSlot; 4]) -> f32 {
    let mut sum = 0.0f32;
    for slot in armor {
        if !slot.is_empty() {
            if let Some((_, def, _)) = armor_spec(slot.network_id) {
                sum += def;
            }
        }
    }
    sum.clamp(0.0, 20.0)
}

/// Mitiga el daño físico usando la fórmula `damage * (1.0 - defense.min(20.0) * 0.04)`.
pub fn mitigate_damage(raw_damage: f32, defense: f32) -> f32 {
    if !raw_damage.is_finite() || raw_damage <= 0.0 {
        return 0.0;
    }
    let factor = 1.0 - defense.clamp(0.0, 20.0) * 0.04;
    (raw_damage * factor).max(0.0)
}

/// Desgasta 1 punto de durabilidad a cada pieza de armadura equipada tras recibir un impacto.
/// Devuelve `true` si al menos una pieza se rompió.
pub fn damage_armor(armor: &mut [InvSlot; 4]) -> bool {
    let mut any_broken = false;
    for slot in armor.iter_mut() {
        if slot.is_empty() {
            continue;
        }
        if let Some((_, _, max_dur)) = armor_spec(slot.network_id) {
            let next = slot.damage.saturating_add(1);
            if next >= max_dur {
                *slot = InvSlot::empty();
                any_broken = true;
            } else {
                slot.damage = next;
            }
        }
    }
    any_broken
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn break_time_scales_with_tool_tier_and_breaks_at_max_durability() {
        let hand_ticks = break_time_ticks(1.5, None, false);
        let wood_ticks = break_time_ticks(1.5, tool_spec(ITEM_WOODEN_PICKAXE), true);
        let stone_ticks = break_time_ticks(1.5, tool_spec(ITEM_STONE_PICKAXE), true);
        let iron_ticks = break_time_ticks(1.5, tool_spec(ITEM_IRON_PICKAXE), true);
        let diamond_ticks = break_time_ticks(1.5, tool_spec(ITEM_DIAMOND_PICKAXE), true);

        assert_eq!(hand_ticks, 150); // 1.5 * 5.0 * 20 = 150
        assert_eq!(wood_ticks, 23); // ceil(1.5 * 1.5 / 2.0 * 20) = 23
        assert_eq!(stone_ticks, 12);
        assert_eq!(iron_ticks, 8);
        assert_eq!(diamond_ticks, 6);

        let mut inv = PlayerInventory::default();
        inv.set_slot(0, ITEM_WOODEN_PICKAXE, 1, 0); // max_durability = 59
        for i in 0..58 {
            let res = damage_held_tool(&mut inv, 1);
            assert!(res.damaged);
            assert!(!res.broken, "no debe romperse en uso {}", i + 1);
            assert_eq!(res.remaining_durability, 58 - i);
        }
        let final_hit = damage_held_tool(&mut inv, 1);
        assert!(final_hit.damaged);
        assert!(final_hit.broken);
        assert!(inv.held_item().is_empty());
    }

    #[test]
    fn armor_mitigates_damage_and_wears_down() {
        let mut armor = [InvSlot::empty(); 4];
        armor[0] = InvSlot {
            network_id: ITEM_DIAMOND_HELMET,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 0,
            enchants: [None; 3],
        }; // +3
        armor[1] = InvSlot {
            network_id: ITEM_DIAMOND_CHESTPLATE,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 2,
            damage: 0,
            enchants: [None; 3],
        }; // +8
        armor[2] = InvSlot {
            network_id: ITEM_DIAMOND_LEGGINGS,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 3,
            damage: 0,
            enchants: [None; 3],
        }; // +6
        armor[3] = InvSlot {
            network_id: ITEM_DIAMOND_BOOTS,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 4,
            damage: 0,
            enchants: [None; 3],
        }; // +3 -> total 20

        let def = total_armor_defense(&armor);
        assert_eq!(def, 20.0);
        // 20 puntos => 80% mitigación => 10.0 de daño se vuelve 2.0
        assert!((mitigate_damage(10.0, def) - 2.0).abs() < 1e-5);

        assert!(!damage_armor(&mut armor));
        assert_eq!(armor[0].damage, 1);
        assert_eq!(armor[1].damage, 1);
    }
}
