use crate::inventory::PlayerInventory;
use crate::item_catalog::*;
use bytes::Bytes;

#[derive(Debug, Clone)]
pub struct CraftRecipeDef {
    pub recipe_net_id: u32,
    pub recipe_id: &'static str,
    /// `(network_id, count)` requeridos en inventario.
    pub ingredients: &'static [(i32, u16)],
    pub output_network_id: i32,
    pub output_block_runtime_id: i32,
    pub output_count: u16,
}

/// Catálogo inicial de recetas esenciales (madera -> tablones -> palos, mesa, cofre, horno, herramientas, antorchas, redstone).
pub const ESSENTIAL_RECIPES: &[CraftRecipeDef] = &[
    CraftRecipeDef {
        recipe_net_id: 1,
        recipe_id: "minecraft:oak_planks",
        ingredients: &[(ITEM_OAK_LOG, 1)],
        output_network_id: ITEM_OAK_PLANKS,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 2,
        recipe_id: "minecraft:stick",
        ingredients: &[(ITEM_OAK_PLANKS, 2)],
        output_network_id: ITEM_STICK,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 3,
        recipe_id: "minecraft:crafting_table",
        ingredients: &[(ITEM_OAK_PLANKS, 4)],
        output_network_id: ITEM_CRAFTING_TABLE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 4,
        recipe_id: "minecraft:chest",
        ingredients: &[(ITEM_OAK_PLANKS, 8)],
        output_network_id: ITEM_CHEST,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 5,
        recipe_id: "minecraft:furnace",
        ingredients: &[(ITEM_COBBLESTONE, 8)],
        output_network_id: ITEM_FURNACE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 6,
        recipe_id: "minecraft:wooden_pickaxe",
        ingredients: &[(ITEM_OAK_PLANKS, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_WOODEN_PICKAXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 7,
        recipe_id: "minecraft:stone_pickaxe",
        ingredients: &[(ITEM_COBBLESTONE, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_STONE_PICKAXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 8,
        recipe_id: "minecraft:wooden_axe",
        ingredients: &[(ITEM_OAK_PLANKS, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_WOODEN_AXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 9,
        recipe_id: "minecraft:wooden_sword",
        ingredients: &[(ITEM_OAK_PLANKS, 2), (ITEM_STICK, 1)],
        output_network_id: ITEM_WOODEN_SWORD,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 10,
        recipe_id: "minecraft:torch",
        ingredients: &[(ITEM_COAL, 1), (ITEM_STICK, 1)],
        output_network_id: ITEM_TORCH,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 11,
        recipe_id: "minecraft:redstone_block",
        ingredients: &[(ITEM_REDSTONE, 9)],
        output_network_id: ITEM_REDSTONE_BLOCK,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 12,
        recipe_id: "minecraft:lever",
        ingredients: &[(ITEM_COBBLESTONE, 1), (ITEM_STICK, 1)],
        output_network_id: ITEM_LEVER,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 13,
        recipe_id: "minecraft:repeater",
        ingredients: &[
            (ITEM_STONE, 3),
            (ITEM_REDSTONE, 1),
            (ITEM_REDSTONE_TORCH, 2),
        ],
        output_network_id: ITEM_REPEATER,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 14,
        recipe_id: "minecraft:piston",
        ingredients: &[
            (ITEM_OAK_PLANKS, 3),
            (ITEM_COBBLESTONE, 4),
            (ITEM_IRON_INGOT, 1),
            (ITEM_REDSTONE, 1),
        ],
        output_network_id: ITEM_PISTON,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    // Herramientas adicionales (Piedra, Hierro, Diamante)
    CraftRecipeDef {
        recipe_net_id: 15,
        recipe_id: "minecraft:wooden_shovel",
        ingredients: &[(ITEM_OAK_PLANKS, 1), (ITEM_STICK, 2)],
        output_network_id: ITEM_WOODEN_SHOVEL,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 16,
        recipe_id: "minecraft:stone_sword",
        ingredients: &[(ITEM_COBBLESTONE, 2), (ITEM_STICK, 1)],
        output_network_id: ITEM_STONE_SWORD,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 17,
        recipe_id: "minecraft:stone_shovel",
        ingredients: &[(ITEM_COBBLESTONE, 1), (ITEM_STICK, 2)],
        output_network_id: ITEM_STONE_SHOVEL,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 18,
        recipe_id: "minecraft:stone_axe",
        ingredients: &[(ITEM_COBBLESTONE, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_STONE_AXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 19,
        recipe_id: "minecraft:iron_sword",
        ingredients: &[(ITEM_IRON_INGOT, 2), (ITEM_STICK, 1)],
        output_network_id: ITEM_IRON_SWORD,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 20,
        recipe_id: "minecraft:iron_pickaxe",
        ingredients: &[(ITEM_IRON_INGOT, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_IRON_PICKAXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 21,
        recipe_id: "minecraft:iron_axe",
        ingredients: &[(ITEM_IRON_INGOT, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_IRON_AXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 22,
        recipe_id: "minecraft:iron_shovel",
        ingredients: &[(ITEM_IRON_INGOT, 1), (ITEM_STICK, 2)],
        output_network_id: ITEM_IRON_SHOVEL,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 23,
        recipe_id: "minecraft:diamond_sword",
        ingredients: &[(ITEM_DIAMOND, 2), (ITEM_STICK, 1)],
        output_network_id: ITEM_DIAMOND_SWORD,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 24,
        recipe_id: "minecraft:diamond_pickaxe",
        ingredients: &[(ITEM_DIAMOND, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_DIAMOND_PICKAXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 25,
        recipe_id: "minecraft:diamond_axe",
        ingredients: &[(ITEM_DIAMOND, 3), (ITEM_STICK, 2)],
        output_network_id: ITEM_DIAMOND_AXE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 26,
        recipe_id: "minecraft:diamond_shovel",
        ingredients: &[(ITEM_DIAMOND, 1), (ITEM_STICK, 2)],
        output_network_id: ITEM_DIAMOND_SHOVEL,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    // Armaduras (Hierro y Diamante)
    CraftRecipeDef {
        recipe_net_id: 27,
        recipe_id: "minecraft:iron_helmet",
        ingredients: &[(ITEM_IRON_INGOT, 5)],
        output_network_id: ITEM_IRON_HELMET,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 28,
        recipe_id: "minecraft:iron_chestplate",
        ingredients: &[(ITEM_IRON_INGOT, 8)],
        output_network_id: ITEM_IRON_CHESTPLATE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 29,
        recipe_id: "minecraft:iron_leggings",
        ingredients: &[(ITEM_IRON_INGOT, 7)],
        output_network_id: ITEM_IRON_LEGGINGS,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 30,
        recipe_id: "minecraft:iron_boots",
        ingredients: &[(ITEM_IRON_INGOT, 4)],
        output_network_id: ITEM_IRON_BOOTS,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 31,
        recipe_id: "minecraft:diamond_helmet",
        ingredients: &[(ITEM_DIAMOND, 5)],
        output_network_id: ITEM_DIAMOND_HELMET,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 32,
        recipe_id: "minecraft:diamond_chestplate",
        ingredients: &[(ITEM_DIAMOND, 8)],
        output_network_id: ITEM_DIAMOND_CHESTPLATE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 33,
        recipe_id: "minecraft:diamond_leggings",
        ingredients: &[(ITEM_DIAMOND, 7)],
        output_network_id: ITEM_DIAMOND_LEGGINGS,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 34,
        recipe_id: "minecraft:diamond_boots",
        ingredients: &[(ITEM_DIAMOND, 4)],
        output_network_id: ITEM_DIAMOND_BOOTS,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    // Puertas, escaleras, losas y mesas de trabajo
    CraftRecipeDef {
        recipe_net_id: 35,
        recipe_id: "minecraft:oak_door",
        ingredients: &[(ITEM_OAK_PLANKS, 6)],
        output_network_id: ITEM_WOODEN_DOOR,
        output_block_runtime_id: 0,
        output_count: 3,
    },
    CraftRecipeDef {
        recipe_net_id: 36,
        recipe_id: "minecraft:oak_stairs",
        ingredients: &[(ITEM_OAK_PLANKS, 6)],
        output_network_id: ITEM_OAK_STAIRS,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 37,
        recipe_id: "minecraft:oak_slab",
        ingredients: &[(ITEM_OAK_PLANKS, 3)],
        output_network_id: ITEM_OAK_SLAB,
        output_block_runtime_id: 0,
        output_count: 6,
    },
    CraftRecipeDef {
        recipe_net_id: 38,
        recipe_id: "minecraft:cobblestone_stairs",
        ingredients: &[(ITEM_COBBLESTONE, 6)],
        output_network_id: ITEM_COBBLESTONE_STAIRS,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 39,
        recipe_id: "minecraft:cobblestone_slab",
        ingredients: &[(ITEM_COBBLESTONE, 3)],
        output_network_id: ITEM_COBBLESTONE_SLAB,
        output_block_runtime_id: 0,
        output_count: 6,
    },
    CraftRecipeDef {
        recipe_net_id: 40,
        recipe_id: "minecraft:anvil",
        ingredients: &[(ITEM_IRON_BLOCK, 3), (ITEM_IRON_INGOT, 4)],
        output_network_id: ITEM_ANVIL,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 41,
        recipe_id: "minecraft:brewing_stand",
        ingredients: &[(ITEM_BLAZE_ROD, 1), (ITEM_COBBLESTONE, 3)],
        output_network_id: ITEM_BREWING_STAND,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 42,
        recipe_id: "minecraft:stonecutter_block",
        ingredients: &[(ITEM_IRON_INGOT, 1), (ITEM_STONE, 3)],
        output_network_id: ITEM_STONECUTTER_BLOCK,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 43,
        recipe_id: "minecraft:smithing_table",
        ingredients: &[(ITEM_IRON_INGOT, 2), (ITEM_OAK_PLANKS, 4)],
        output_network_id: ITEM_SMITHING_TABLE,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 44,
        recipe_id: "minecraft:conduit",
        ingredients: &[(ITEM_NAUTILUS_SHELL, 8), (ITEM_HEART_OF_THE_SEA, 1)],
        output_network_id: ITEM_CONDUIT,
        output_block_runtime_id: 0,
        output_count: 1,
    },
];

/// Recetas de Cortapiedras (`1:1` para escaleras/ladrillos, `1:2` para losas).
#[derive(Debug, Clone)]
pub struct StonecutterRecipeDef {
    pub recipe_id: &'static str,
    pub input_network_id: i32,
    pub output_network_id: i32,
    pub output_count: u16,
}

pub const STONECUTTER_RECIPES: &[StonecutterRecipeDef] = &[
    StonecutterRecipeDef {
        recipe_id: "minecraft:stone_bricks_from_stone",
        input_network_id: 1,
        output_network_id: 98,
        output_count: 1,
    },
    StonecutterRecipeDef {
        recipe_id: "minecraft:stone_brick_stairs_from_stone",
        input_network_id: 1,
        output_network_id: 109,
        output_count: 1,
    },
    StonecutterRecipeDef {
        recipe_id: "minecraft:stone_slab_from_stone",
        input_network_id: 1,
        output_network_id: 44,
        output_count: 2,
    },
    StonecutterRecipeDef {
        recipe_id: "minecraft:stone_brick_slab_from_stone_bricks",
        input_network_id: 98,
        output_network_id: 44,
        output_count: 2,
    },
    StonecutterRecipeDef {
        recipe_id: "minecraft:cobblestone_stairs_from_cobblestone",
        input_network_id: 4,
        output_network_id: 67,
        output_count: 1,
    },
    StonecutterRecipeDef {
        recipe_id: "minecraft:cobblestone_slab_from_cobblestone",
        input_network_id: 4,
        output_network_id: 44,
        output_count: 2,
    },
    StonecutterRecipeDef {
        recipe_id: "minecraft:quartz_pillar_from_quartz",
        input_network_id: 155,
        output_network_id: 155,
        output_count: 1,
    },
    StonecutterRecipeDef {
        recipe_id: "minecraft:quartz_slab_from_quartz",
        input_network_id: 155,
        output_network_id: 44,
        output_count: 2,
    },
];

pub fn execute_stonecutter(inv: &mut PlayerInventory, recipe_id: &str, times: u16) -> bool {
    if times == 0 || times > 64 {
        return false;
    }
    let Some(r) = STONECUTTER_RECIPES
        .iter()
        .find(|r| r.recipe_id == recipe_id)
    else {
        return false;
    };
    let available: u32 = inv
        .slots
        .iter()
        .filter(|s| !s.is_empty() && s.network_id == r.input_network_id)
        .map(|s| u32::from(s.count))
        .sum();
    if available < u32::from(times) {
        return false;
    }
    let total_out = r.output_count.saturating_mul(times);
    if !inv.can_fit(r.output_network_id, total_out) {
        return false;
    }
    let mut rem = times;
    for slot in inv.slots.iter_mut() {
        if rem == 0 {
            break;
        }
        if !slot.is_empty() && slot.network_id == r.input_network_id {
            let take = slot.count.min(rem);
            slot.count -= take;
            rem -= take;
            if slot.count == 0 {
                *slot = crate::inventory::InvSlot::empty();
            }
        }
    }
    inv.give_item(r.output_network_id, total_out, 0).is_some()
}

pub use crate::item_catalog::{ITEM_NETHERITE_INGOT, ITEM_NETHERITE_UPGRADE_TEMPLATE};

pub fn smithing_netherite_output(diamond_network_id: i32) -> Option<i32> {
    match diamond_network_id {
        ITEM_DIAMOND_SWORD => Some(ITEM_NETHERITE_SWORD),
        ITEM_DIAMOND_SHOVEL => Some(ITEM_NETHERITE_SHOVEL),
        ITEM_DIAMOND_PICKAXE => Some(ITEM_NETHERITE_PICKAXE),
        ITEM_DIAMOND_AXE => Some(ITEM_NETHERITE_AXE),
        ITEM_DIAMOND_HOE => Some(ITEM_NETHERITE_HOE),
        ITEM_DIAMOND_HELMET => Some(ITEM_NETHERITE_HELMET),
        ITEM_DIAMOND_CHESTPLATE => Some(ITEM_NETHERITE_CHESTPLATE),
        ITEM_DIAMOND_LEGGINGS => Some(ITEM_NETHERITE_LEGGINGS),
        ITEM_DIAMOND_BOOTS => Some(ITEM_NETHERITE_BOOTS),
        _ => None,
    }
}

/// Mejora de Mesa de Herrería: `Diamond + netherite_upgrade_smithing_template + netherite_ingot -> Netherite`
/// preservando encantamientos y durabilidad (`damage`).
pub fn execute_smithing(
    gear: &mut crate::inventory::InvSlot,
    template: &mut crate::inventory::InvSlot,
    ingot: &mut crate::inventory::InvSlot,
) -> Result<crate::inventory::InvSlot, String> {
    if gear.is_empty() || template.is_empty() || ingot.is_empty() {
        return Err("Faltan materiales en la mesa de herrería".to_string());
    }
    if template.network_id != ITEM_NETHERITE_UPGRADE_TEMPLATE {
        return Err("Se requiere netherite_upgrade_smithing_template".to_string());
    }
    if ingot.network_id != ITEM_NETHERITE_INGOT {
        return Err("Se requiere netherite_ingot".to_string());
    }
    let netherite_id = smithing_netherite_output(gear.network_id)
        .ok_or_else(|| "El equipo no es mejorable a Netherite".to_string())?;
    let upgraded = crate::inventory::InvSlot {
        network_id: netherite_id,
        count: gear.count,
        block_runtime_id: 0,
        stack_network_id: gear.stack_network_id,
        damage: gear.damage,
        enchants: gear.enchants,
    };
    *gear = upgraded;
    if template.count <= 1 {
        *template = crate::inventory::InvSlot::empty();
    } else {
        template.count -= 1;
    }
    if ingot.count <= 1 {
        *ingot = crate::inventory::InvSlot::empty();
    } else {
        ingot.count -= 1;
    }
    Ok(upgraded)
}

pub fn find_recipe(recipe_net_id: u32) -> Option<&'static CraftRecipeDef> {
    ESSENTIAL_RECIPES
        .iter()
        .find(|r| r.recipe_net_id == recipe_net_id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicCraftRecipe {
    pub recipe_net_id: u32,
    pub recipe_id: String,
    pub output_network_id: i32,
    pub output_count: u16,
    pub ingredients: Vec<(i32, u16)>,
}

static CUSTOM_RECIPES: std::sync::OnceLock<std::sync::Mutex<Vec<DynamicCraftRecipe>>> =
    std::sync::OnceLock::new();

fn custom_recipes_store() -> &'static std::sync::Mutex<Vec<DynamicCraftRecipe>> {
    CUSTOM_RECIPES.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn clear_custom_recipes() {
    if let Ok(mut guard) = custom_recipes_store().lock() {
        guard.clear();
    }
}

pub fn register_custom_recipe(recipe: DynamicCraftRecipe) {
    if let Ok(mut guard) = custom_recipes_store().lock() {
        guard.retain(|r| r.recipe_id != recipe.recipe_id);
        guard.push(recipe);
    }
}

pub fn custom_recipes_count() -> usize {
    custom_recipes_store().lock().map(|g| g.len()).unwrap_or(0)
}

fn find_custom_recipe(recipe_net_id: u32) -> Option<DynamicCraftRecipe> {
    custom_recipes_store()
        .lock()
        .ok()?
        .iter()
        .find(|r| r.recipe_net_id == recipe_net_id)
        .cloned()
}

/// Valida ingredientes reales en `inv` y acredita el resultado si alcanza; devuelve `false` si faltan materiales.
pub fn execute_craft_recipe(inv: &mut PlayerInventory, recipe_net_id: u32, times: u16) -> bool {
    let custom_opt = if find_recipe(recipe_net_id).is_none() {
        find_custom_recipe(recipe_net_id)
    } else {
        None
    };
    let (ingredients_owned, output_network_id, output_count, out_block_rid) =
        if let Some(r) = find_recipe(recipe_net_id) {
            (
                r.ingredients.to_vec(),
                r.output_network_id,
                r.output_count,
                r.output_block_runtime_id,
            )
        } else if let Some(cr) = custom_opt {
            (cr.ingredients, cr.output_network_id, cr.output_count, 0)
        } else {
            return false;
        };
    if times == 0 || times > 64 {
        return false;
    }
    // 1. Verificar que existan todos los ingredientes en cantidades suficientes.
    for &(ing_id, need_per) in &ingredients_owned {
        let total_needed = need_per.saturating_mul(times);
        let available: u32 = inv
            .slots
            .iter()
            .filter(|s| !s.is_empty() && s.network_id == ing_id)
            .map(|s| u32::from(s.count))
            .sum();
        if available < u32::from(total_needed) {
            return false;
        }
    }
    let total_out = output_count.saturating_mul(times);
    if !inv.can_fit(output_network_id, total_out) {
        return false;
    }
    // 2. Descontar ingredientes.
    for &(ing_id, need_per) in &ingredients_owned {
        let mut rem = need_per.saturating_mul(times);
        for slot in inv.slots.iter_mut() {
            if rem == 0 {
                break;
            }
            if !slot.is_empty() && slot.network_id == ing_id {
                let take = slot.count.min(rem);
                slot.count -= take;
                rem -= take;
                if slot.count == 0 {
                    *slot = crate::inventory::InvSlot::empty();
                }
            }
        }
    }
    // 3. Acreditar resultado.
    inv.give_item(output_network_id, total_out, out_block_rid)
        .is_some()
}

fn encode_varuint32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

/// Construye `CraftingDataPacket` (0x34 / 52) vacío/limpio compatible con v2225 (`clear_recipes = true`).
pub fn build_v2225_crafting_data_bytes() -> Bytes {
    let mut raw = Vec::with_capacity(24);
    encode_varuint32(0x34, &mut raw); // CraftingDataPacket
    for _ in 0..11 {
        encode_varuint32(0, &mut raw); // listas vacías de recetas
    }
    raw.push(0x01); // clear_recipes = true
    Bytes::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crafting_rejects_without_materials_and_succeeds_with_materials() {
        let mut inv = PlayerInventory::default();
        // Sin madera: rechaza craftear tablones (id=1).
        assert!(!execute_craft_recipe(&mut inv, 1, 1));

        // Con 1 tronco de roble (id=17): produce 4 tablones (id=5).
        inv.give_item(17, 1, 0);
        assert!(execute_craft_recipe(&mut inv, 1, 1));
        assert_eq!(inv.slots[0].network_id, 5);
        assert_eq!(inv.slots[0].count, 4);

        // Con 4 tablones: produce 4 palos (id=323) consumiendo 2 tablones.
        assert!(execute_craft_recipe(&mut inv, 2, 1));
        assert_eq!(inv.slots[0].count, 2);
        assert_eq!(inv.slots[1].network_id, 323);
        assert_eq!(inv.slots[1].count, 4);
    }

    #[test]
    fn stonecutter_and_smithing_preserve_enchants_and_durability() {
        let mut inv = PlayerInventory::default();
        inv.give_item(1, 2, 0); // 2 stone
        assert!(execute_stonecutter(
            &mut inv,
            "minecraft:stone_slab_from_stone",
            2
        ));
        assert_eq!(inv.slots[0].network_id, 44);
        assert_eq!(inv.slots[0].count, 4);

        let mut gear = crate::inventory::InvSlot {
            network_id: ITEM_DIAMOND_PICKAXE,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 10,
            damage: 42,
            enchants: [
                Some(crate::enchanting::Enchantment {
                    id: crate::enchanting::EnchantId::Efficiency,
                    level: 4,
                }),
                None,
                None,
            ],
        };
        let mut tmpl = crate::inventory::InvSlot {
            network_id: ITEM_NETHERITE_UPGRADE_TEMPLATE,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 11,
            damage: 0,
            enchants: [None; 3],
        };
        let mut ingot = crate::inventory::InvSlot {
            network_id: ITEM_NETHERITE_INGOT,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 12,
            damage: 0,
            enchants: [None; 3],
        };
        let up = execute_smithing(&mut gear, &mut tmpl, &mut ingot).expect("netherite upgrade");
        assert_eq!(up.network_id, ITEM_NETHERITE_PICKAXE);
        assert_eq!(up.damage, 42);
        assert_eq!(up.enchants[0].unwrap().level, 4);
        assert!(tmpl.is_empty());
        assert!(ingot.is_empty());
    }
}
