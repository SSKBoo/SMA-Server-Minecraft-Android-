use crate::enchanting::{EnchantId, Enchantment};
use crate::inventory::InvSlot;
use crate::item_catalog::*;

pub const ANVIL_SURVIVAL_MAX_COST: u32 = 39;
pub use crate::item_catalog::ITEM_ENCHANTED_BOOK;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnvilResult {
    pub output: InvSlot,
    pub custom_name: Option<String>,
    pub xp_cost: u32,
    pub consume_right: u16,
    pub new_prior_work: u32,
}

pub fn prior_work_penalty(prior_work: u32) -> u32 {
    (1u32 << prior_work.min(6)).saturating_sub(1)
}

/// Devuelve el ID de material de reparación para una herramienta o armadura canónica.
pub fn repair_material_for_item(network_id: i32) -> Option<i32> {
    match network_id {
        ITEM_WOODEN_SWORD..=ITEM_WOODEN_AXE | ITEM_WOODEN_HOE => Some(ITEM_OAK_PLANKS),
        ITEM_STONE_SWORD..=ITEM_STONE_AXE | ITEM_STONE_HOE => Some(ITEM_COBBLESTONE),
        ITEM_IRON_SWORD
        | ITEM_IRON_SHOVEL..=ITEM_IRON_AXE
        | ITEM_IRON_HOE
        | ITEM_IRON_HELMET..=ITEM_IRON_BOOTS => Some(ITEM_IRON_INGOT),
        ITEM_GOLDEN_SWORD..=ITEM_GOLDEN_AXE
        | ITEM_GOLDEN_HOE
        | ITEM_GOLDEN_HELMET..=ITEM_GOLDEN_BOOTS => Some(ITEM_GOLD_INGOT),
        ITEM_DIAMOND_SWORD..=ITEM_DIAMOND_AXE
        | ITEM_DIAMOND_HOE
        | ITEM_DIAMOND_HELMET..=ITEM_DIAMOND_BOOTS => Some(ITEM_DIAMOND),
        ITEM_NETHERITE_SWORD..=ITEM_NETHERITE_HOE
        | ITEM_NETHERITE_HELMET..=ITEM_NETHERITE_BOOTS => Some(ITEM_NETHERITE_INGOT),
        ITEM_LEATHER_HELMET..=ITEM_LEATHER_BOOTS => Some(ITEM_LEATHER),
        ITEM_TURTLE_HELMET => Some(ITEM_TURTLE_SCUTE),
        ITEM_ELYTRA => Some(ITEM_PHANTOM_MEMBRANE),
        ITEM_SHIELD => Some(ITEM_OAK_PLANKS),
        _ => None,
    }
}

fn max_durability_for_item(network_id: i32) -> Option<u16> {
    if let Some(spec) = crate::tools::tool_spec(network_id) {
        return Some(spec.max_durability);
    }
    if let Some((_, _, max_dur)) = crate::tools::armor_spec(network_id) {
        return Some(max_dur);
    }
    match network_id {
        ITEM_ELYTRA => Some(crate::combat_mobility::ELYTRA_MAX_DURABILITY),
        ITEM_SHIELD => Some(crate::combat_mobility::SHIELD_MAX_DURABILITY),
        ITEM_TRIDENT => Some(250),
        ITEM_CROSSBOW => Some(465),
        ITEM_BOW => Some(384),
        _ => None,
    }
}

fn max_enchant_level(id: EnchantId) -> u8 {
    match id {
        EnchantId::Sharpness | EnchantId::Efficiency | EnchantId::Power | EnchantId::Impaling => 5,
        EnchantId::Protection | EnchantId::FeatherFalling | EnchantId::Piercing => 4,
        EnchantId::Unbreaking
        | EnchantId::Riptide
        | EnchantId::Loyalty
        | EnchantId::QuickCharge => 3,
        EnchantId::Channeling | EnchantId::Multishot => 1,
    }
}

fn merge_enchantments(
    target: &mut [Option<Enchantment>; 3],
    incoming: &[Option<Enchantment>; 3],
) -> u32 {
    let mut cost = 0u32;
    for inc in incoming.iter().flatten() {
        let max_lvl = max_enchant_level(inc.id);
        if let Some(existing) = target.iter_mut().flatten().find(|e| e.id == inc.id) {
            let new_lvl = if existing.level == inc.level {
                (existing.level + 1).min(max_lvl)
            } else {
                existing.level.max(inc.level).min(max_lvl)
            };
            if new_lvl > existing.level {
                existing.level = new_lvl;
                cost = cost.saturating_add(u32::from(new_lvl));
            }
        } else if let Some(empty_slot) = target.iter_mut().find(|s| s.is_none()) {
            let lvl = inc.level.clamp(1, max_lvl);
            *empty_slot = Some(Enchantment {
                id: inc.id,
                level: lvl,
            });
            cost = cost.saturating_add(u32::from(lvl));
        }
    }
    cost
}

/// Calcula la operación del Yunque: reparación con material o ítem gemelo,
/// combinación de libros encantados, renombrado y penalización por trabajos previos.
pub fn combine_anvil(
    left: &InvSlot,
    right: Option<&InvSlot>,
    rename: Option<&str>,
    left_prior_work: u32,
    right_prior_work: u32,
    survival_mode: bool,
) -> Result<AnvilResult, String> {
    if left.is_empty() {
        return Err("La ranura izquierda del yunque está vacía".to_string());
    }

    let mut out = *left;
    let mut base_cost = 0u32;
    let mut consume_right = 0u16;
    let mut did_work = false;

    if let Some(r) = right.filter(|s| !s.is_empty()) {
        if repair_material_for_item(left.network_id) == Some(r.network_id) {
            let max_dur = max_durability_for_item(left.network_id)
                .ok_or_else(|| "El ítem no tiene durabilidad reparable".to_string())?;
            if out.damage == 0 {
                return Err("El ítem ya está a máxima durabilidad".to_string());
            }
            let repair_per_unit = (max_dur / 4).max(1);
            let mut units = 0u16;
            while out.damage > 0 && units < r.count {
                out.damage = out.damage.saturating_sub(repair_per_unit);
                units += 1;
            }
            consume_right = units;
            base_cost = base_cost.saturating_add(u32::from(units));
            did_work = true;
        } else if r.network_id == left.network_id {
            if let Some(max_dur) = max_durability_for_item(left.network_id) {
                let left_rem = max_dur.saturating_sub(out.damage);
                let right_rem = max_dur.saturating_sub(r.damage);
                let bonus = (max_dur * 12) / 100;
                let total_rem = left_rem
                    .saturating_add(right_rem)
                    .saturating_add(bonus)
                    .min(max_dur);
                let new_damage = max_dur.saturating_sub(total_rem);
                if new_damage < out.damage {
                    out.damage = new_damage;
                    base_cost = base_cost.saturating_add(2);
                    did_work = true;
                }
            }
            let ench_cost = merge_enchantments(&mut out.enchants, &r.enchants);
            if ench_cost > 0 {
                base_cost = base_cost.saturating_add(ench_cost);
                did_work = true;
            }
            if !did_work {
                return Err("La combinación no produce cambios".to_string());
            }
            consume_right = 1;
        } else if r.network_id == ITEM_ENCHANTED_BOOK {
            let ench_cost = merge_enchantments(&mut out.enchants, &r.enchants);
            if ench_cost == 0 {
                return Err("El libro encantado no aporta encantamientos nuevos".to_string());
            }
            base_cost = base_cost.saturating_add(ench_cost);
            consume_right = 1;
            did_work = true;
        } else {
            return Err("Combinación de ítems incompatible en el yunque".to_string());
        }
    }

    let custom_name = rename
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(32).collect::<String>());
    if custom_name.is_some() {
        base_cost = base_cost.saturating_add(1);
        did_work = true;
    }

    if !did_work || base_cost == 0 {
        return Err("No hay operación válida para el yunque".to_string());
    }

    let penalty = prior_work_penalty(left_prior_work)
        + if right.is_some_and(|r| !r.is_empty()) {
            prior_work_penalty(right_prior_work)
        } else {
            0
        };
    let xp_cost = base_cost.saturating_add(penalty);
    if survival_mode && xp_cost > ANVIL_SURVIVAL_MAX_COST {
        return Err(format!(
            "Demasiado caro ({} > {} niveles)",
            xp_cost, ANVIL_SURVIVAL_MAX_COST
        ));
    }

    let new_prior_work = if consume_right > 0 {
        left_prior_work.max(right_prior_work).saturating_add(1)
    } else {
        left_prior_work
    };

    Ok(AnvilResult {
        output: out,
        custom_name,
        xp_cost,
        consume_right,
        new_prior_work,
    })
}

/// Ejecuta la operación del yunque descontando `xp_level` en servidor.
pub fn execute_anvil(
    left: &mut InvSlot,
    right: Option<&mut InvSlot>,
    rename: Option<&str>,
    left_prior_work: u32,
    right_prior_work: u32,
    xp_level: &mut u32,
    survival_mode: bool,
) -> Result<AnvilResult, String> {
    let res = combine_anvil(
        left,
        right.as_deref(),
        rename,
        left_prior_work,
        right_prior_work,
        survival_mode,
    )?;
    if survival_mode && *xp_level < res.xp_cost {
        return Err(format!(
            "XP insuficiente (requiere {}, tienes {})",
            res.xp_cost, *xp_level
        ));
    }
    if survival_mode {
        *xp_level -= res.xp_cost;
    }
    *left = res.output;
    if res.consume_right > 0 {
        if let Some(r) = right {
            if r.count <= res.consume_right {
                *r = InvSlot::empty();
            } else {
                r.count -= res.consume_right;
            }
        }
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anvil_repairs_with_material_and_enforces_39_level_cap() {
        let mut sword = InvSlot {
            network_id: ITEM_DIAMOND_SWORD,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 800,
            enchants: [None; 3],
        };
        let mut diamonds = InvSlot {
            network_id: ITEM_DIAMOND,
            count: 2,
            block_runtime_id: 0,
            stack_network_id: 2,
            damage: 0,
            enchants: [None; 3],
        };
        let mut xp = 10;
        let res = execute_anvil(
            &mut sword,
            Some(&mut diamonds),
            Some("Filo Real"),
            0,
            0,
            &mut xp,
            true,
        )
        .expect("reparación válida");
        assert_eq!(res.consume_right, 2);
        assert!(sword.damage < 800);
        assert_eq!(res.custom_name.as_deref(), Some("Filo Real"));
        assert_eq!(res.xp_cost, 3); // 2 materiales + 1 rename
        assert_eq!(xp, 7);
        assert!(diamonds.is_empty());

        // Tope de 39 niveles en Survival con prior_work_penalty alto
        let err = combine_anvil(&sword, None, Some("Caro"), 6, 0, true).unwrap_err();
        assert!(err.contains("Demasiado caro"));
    }

    #[test]
    fn anvil_combines_enchanted_book_and_upgrades_same_enchant() {
        let mut pick = InvSlot {
            network_id: ITEM_DIAMOND_PICKAXE,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 0,
            enchants: [
                Some(Enchantment {
                    id: EnchantId::Efficiency,
                    level: 2,
                }),
                None,
                None,
            ],
        };
        let mut book = InvSlot {
            network_id: ITEM_ENCHANTED_BOOK,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 2,
            damage: 0,
            enchants: [
                Some(Enchantment {
                    id: EnchantId::Efficiency,
                    level: 2,
                }),
                Some(Enchantment {
                    id: EnchantId::Unbreaking,
                    level: 1,
                }),
                None,
            ],
        };
        let mut xp = 20;
        let res = execute_anvil(&mut pick, Some(&mut book), None, 0, 0, &mut xp, true)
            .expect("combinación válida");
        assert_eq!(res.xp_cost, 4); // Efficiency III (3) + Unbreaking I (1)
        assert_eq!(pick.enchants[0].unwrap().level, 3);
        assert_eq!(pick.enchants[1].unwrap().id, EnchantId::Unbreaking);
        assert!(book.is_empty());
    }
}
