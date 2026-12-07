use crate::inventory::PlayerInventory;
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
        ingredients: &[(17, 1)],
        output_network_id: 5,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 2,
        recipe_id: "minecraft:stick",
        ingredients: &[(5, 2)],
        output_network_id: 323,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 3,
        recipe_id: "minecraft:crafting_table",
        ingredients: &[(5, 4)],
        output_network_id: 58,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 4,
        recipe_id: "minecraft:chest",
        ingredients: &[(5, 8)],
        output_network_id: 54,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 5,
        recipe_id: "minecraft:furnace",
        ingredients: &[(4, 8)],
        output_network_id: 61,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 6,
        recipe_id: "minecraft:wooden_pickaxe",
        ingredients: &[(5, 3), (323, 2)],
        output_network_id: 312,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 7,
        recipe_id: "minecraft:stone_pickaxe",
        ingredients: &[(4, 3), (323, 2)],
        output_network_id: 316,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 8,
        recipe_id: "minecraft:wooden_axe",
        ingredients: &[(5, 3), (323, 2)],
        output_network_id: 313,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 9,
        recipe_id: "minecraft:wooden_sword",
        ingredients: &[(5, 2), (323, 1)],
        output_network_id: 310,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 10,
        recipe_id: "minecraft:torch",
        ingredients: &[(303, 1), (323, 1)],
        output_network_id: 50,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 11,
        recipe_id: "minecraft:redstone_block",
        ingredients: &[(331, 9)],
        output_network_id: 152,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 12,
        recipe_id: "minecraft:lever",
        ingredients: &[(4, 1), (323, 1)],
        output_network_id: 69,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 13,
        recipe_id: "minecraft:repeater",
        ingredients: &[(1, 3), (331, 1), (76, 2)],
        output_network_id: 356,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 14,
        recipe_id: "minecraft:piston",
        ingredients: &[(5, 3), (4, 4), (305, 1), (331, 1)],
        output_network_id: 33,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    // Herramientas adicionales (Piedra, Hierro, Diamante)
    CraftRecipeDef {
        recipe_net_id: 15,
        recipe_id: "minecraft:wooden_shovel",
        ingredients: &[(5, 1), (323, 2)],
        output_network_id: 311,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 16,
        recipe_id: "minecraft:stone_sword",
        ingredients: &[(4, 2), (323, 1)],
        output_network_id: 314,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 17,
        recipe_id: "minecraft:stone_shovel",
        ingredients: &[(4, 1), (323, 2)],
        output_network_id: 315,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 18,
        recipe_id: "minecraft:stone_axe",
        ingredients: &[(4, 3), (323, 2)],
        output_network_id: 317,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 19,
        recipe_id: "minecraft:iron_sword",
        ingredients: &[(305, 2), (323, 1)],
        output_network_id: 267,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 20,
        recipe_id: "minecraft:iron_pickaxe",
        ingredients: &[(305, 3), (323, 2)],
        output_network_id: 257,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 21,
        recipe_id: "minecraft:iron_axe",
        ingredients: &[(305, 3), (323, 2)],
        output_network_id: 258,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 22,
        recipe_id: "minecraft:iron_shovel",
        ingredients: &[(305, 1), (323, 2)],
        output_network_id: 256,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 23,
        recipe_id: "minecraft:diamond_sword",
        ingredients: &[(306, 2), (323, 1)],
        output_network_id: 276,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 24,
        recipe_id: "minecraft:diamond_pickaxe",
        ingredients: &[(306, 3), (323, 2)],
        output_network_id: 278,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 25,
        recipe_id: "minecraft:diamond_axe",
        ingredients: &[(306, 3), (323, 2)],
        output_network_id: 279,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 26,
        recipe_id: "minecraft:diamond_shovel",
        ingredients: &[(306, 1), (323, 2)],
        output_network_id: 277,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    // Armaduras (Hierro y Diamante)
    CraftRecipeDef {
        recipe_net_id: 27,
        recipe_id: "minecraft:iron_helmet",
        ingredients: &[(305, 5)],
        output_network_id: 334,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 28,
        recipe_id: "minecraft:iron_chestplate",
        ingredients: &[(305, 8)],
        output_network_id: 335,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 29,
        recipe_id: "minecraft:iron_leggings",
        ingredients: &[(305, 7)],
        output_network_id: 336,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 30,
        recipe_id: "minecraft:iron_boots",
        ingredients: &[(305, 4)],
        output_network_id: 337,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 31,
        recipe_id: "minecraft:diamond_helmet",
        ingredients: &[(306, 5)],
        output_network_id: 338,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 32,
        recipe_id: "minecraft:diamond_chestplate",
        ingredients: &[(306, 8)],
        output_network_id: 339,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 33,
        recipe_id: "minecraft:diamond_leggings",
        ingredients: &[(306, 7)],
        output_network_id: 340,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 34,
        recipe_id: "minecraft:diamond_boots",
        ingredients: &[(306, 4)],
        output_network_id: 341,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    // Puertas, escaleras, losas y mesas de trabajo
    CraftRecipeDef {
        recipe_net_id: 35,
        recipe_id: "minecraft:oak_door",
        ingredients: &[(5, 6)],
        output_network_id: 324,
        output_block_runtime_id: 0,
        output_count: 3,
    },
    CraftRecipeDef {
        recipe_net_id: 36,
        recipe_id: "minecraft:oak_stairs",
        ingredients: &[(5, 6)],
        output_network_id: 53,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 37,
        recipe_id: "minecraft:oak_slab",
        ingredients: &[(5, 3)],
        output_network_id: 158,
        output_block_runtime_id: 0,
        output_count: 6,
    },
    CraftRecipeDef {
        recipe_net_id: 38,
        recipe_id: "minecraft:cobblestone_stairs",
        ingredients: &[(4, 6)],
        output_network_id: 67,
        output_block_runtime_id: 0,
        output_count: 4,
    },
    CraftRecipeDef {
        recipe_net_id: 39,
        recipe_id: "minecraft:cobblestone_slab",
        ingredients: &[(4, 3)],
        output_network_id: 44,
        output_block_runtime_id: 0,
        output_count: 6,
    },
    CraftRecipeDef {
        recipe_net_id: 40,
        recipe_id: "minecraft:anvil",
        ingredients: &[(42, 3), (305, 4)],
        output_network_id: 145,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 41,
        recipe_id: "minecraft:brewing_stand",
        ingredients: &[(369, 1), (4, 3)],
        output_network_id: 379,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 42,
        recipe_id: "minecraft:stonecutter_block",
        ingredients: &[(305, 1), (1, 3)],
        output_network_id: 245,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 43,
        recipe_id: "minecraft:smithing_table",
        ingredients: &[(305, 2), (5, 4)],
        output_network_id: 246,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 44,
        recipe_id: "minecraft:hopper",
        ingredients: &[(305, 5), (54, 1)],
        output_network_id: 154,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 45,
        recipe_id: "minecraft:dispenser",
        ingredients: &[(4, 7), (331, 1), (261, 1)],
        output_network_id: 23,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 46,
        recipe_id: "minecraft:dropper",
        ingredients: &[(4, 7), (331, 1)],
        output_network_id: 125,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 47,
        recipe_id: "minecraft:barrel",
        ingredients: &[(5, 6), (158, 2)],
        output_network_id: 458,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 48,
        recipe_id: "minecraft:crafter",
        ingredients: &[(305, 5), (58, 1), (331, 2), (125, 1)],
        output_network_id: 780,
        output_block_runtime_id: 0,
        output_count: 1,
    },
    CraftRecipeDef {
        recipe_net_id: 49,
        recipe_id: "minecraft:copper_bulb",
        ingredients: &[(720, 3), (369, 1), (331, 1)],
        output_network_id: 781,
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
    inv.give_item(
        r.output_network_id,
        total_out,
        resolve_recipe_block_runtime_id(r.recipe_id),
    )
    .is_some()
}

pub const ITEM_NETHERITE_UPGRADE_TEMPLATE: i32 = 741;
pub const ITEM_NETHERITE_INGOT: i32 = 742;

pub fn smithing_netherite_output(diamond_network_id: i32) -> Option<i32> {
    match diamond_network_id {
        276 | 318 => Some(743), // netherite_sword
        277 => Some(744),       // netherite_shovel
        278 | 319 => Some(745), // netherite_pickaxe
        279 => Some(746),       // netherite_axe
        293 => Some(747),       // netherite_hoe
        338 => Some(748),       // netherite_helmet
        339 => Some(749),       // netherite_chestplate
        340 => Some(750),       // netherite_leggings
        341 => Some(751),       // netherite_boots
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
    if crate::item_catalog::is_armor_trim_template(template.network_id) {
        let is_trim_material = matches!(
            ingot.network_id,
            264 | 265 | 266 | 388 | 742 | 351 | 406 // diamond, iron, gold, emerald, netherite, lapis, quartz
        );
        if !is_trim_material {
            return Err("Material de Armor Trim inválido".to_string());
        }
        let trimmed = *gear;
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
        return Ok(trimmed);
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

pub fn resolve_recipe_block_runtime_id(recipe_id: &str) -> i32 {
    let block_name = match recipe_id {
        "minecraft:oak_planks" => "minecraft:oak_planks",
        "minecraft:crafting_table" => "minecraft:crafting_table",
        "minecraft:chest" => "minecraft:chest",
        "minecraft:furnace" => "minecraft:furnace",
        "minecraft:torch" => "minecraft:torch",
        "minecraft:redstone_block" => "minecraft:redstone_block",
        "minecraft:lever" => "minecraft:lever",
        "minecraft:repeater" => "minecraft:unpowered_repeater",
        "minecraft:comparator" => "minecraft:unpowered_comparator",
        "minecraft:piston" => "minecraft:piston",
        "minecraft:sticky_piston" => "minecraft:sticky_piston",
        "minecraft:hopper" => "minecraft:hopper",
        "minecraft:dispenser" => "minecraft:dispenser",
        "minecraft:dropper" => "minecraft:dropper",
        "minecraft:observer" => "minecraft:observer",
        "minecraft:oak_door" => "minecraft:wooden_door",
        "minecraft:oak_stairs" => "minecraft:oak_stairs",
        "minecraft:oak_slab" => "minecraft:oak_slab",
        "minecraft:cobblestone_stairs" => "minecraft:stone_stairs",
        "minecraft:cobblestone_slab" => "minecraft:cobblestone_slab",
        "minecraft:anvil" => "minecraft:anvil",
        "minecraft:brewing_stand" => "minecraft:brewing_stand",
        "minecraft:stonecutter_block" => "minecraft:stonecutter_block",
        "minecraft:smithing_table" => "minecraft:smithing_table",
        "minecraft:barrel" => "minecraft:barrel",
        "minecraft:shulker_box" => "minecraft:shulker_box",
        "minecraft:ender_chest" => "minecraft:ender_chest",
        "minecraft:crafter" => "minecraft:crafter",
        "minecraft:copper_bulb" => "minecraft:copper_bulb",
        "minecraft:stone_bricks_from_stone" => "minecraft:stonebrick",
        "minecraft:stone_brick_stairs_from_stone" => "minecraft:stone_brick_stairs",
        "minecraft:stone_slab_from_stone"
        | "minecraft:stone_brick_slab_from_stone_bricks"
        | "minecraft:cobblestone_slab_from_cobblestone"
        | "minecraft:quartz_slab_from_quartz" => "minecraft:stone_block_slab",
        "minecraft:cobblestone_stairs_from_cobblestone" => "minecraft:stone_stairs",
        "minecraft:quartz_pillar_from_quartz" => "minecraft:quartz_block",
        _ => return 0,
    };
    crate::redstone::block_state_hash_nbtx_props(block_name, &[]) as i32
}

fn matches_ingredients(slots: &[crate::inventory::InvSlot; 9], ingredients: &[(i32, u16)]) -> bool {
    if ingredients.is_empty() {
        return false;
    }
    for &(ing_id, need) in ingredients {
        let available: u32 = slots
            .iter()
            .filter(|s| !s.is_empty() && s.network_id == ing_id)
            .map(|s| u32::from(s.count))
            .sum();
        if available < u32::from(need) {
            return false;
        }
    }
    true
}

fn covers_all_grid_items(
    slots: &[crate::inventory::InvSlot; 9],
    ingredients: &[(i32, u16)],
) -> bool {
    slots.iter().filter(|s| !s.is_empty()).all(|s| {
        ingredients
            .iter()
            .any(|&(ing_id, _)| ing_id == s.network_id)
    })
}

fn try_consume_from_grid(
    slots: &mut [crate::inventory::InvSlot; 9],
    ingredients: &[(i32, u16)],
) -> bool {
    if !matches_ingredients(slots, ingredients) {
        return false;
    }
    for &(ing_id, mut rem) in ingredients {
        for slot in slots.iter_mut() {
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
    true
}

/// Intenta craftear la receta coincidente más específica usando los ingredientes presentes en una cuadrícula 3x3 de `Crafter`.
pub fn try_craft_from_grid(
    slots: &mut [crate::inventory::InvSlot; 9],
) -> Option<crate::inventory::InvSlot> {
    let pick_essential = |exact: bool| -> Option<&'static CraftRecipeDef> {
        ESSENTIAL_RECIPES
            .iter()
            .filter(|r| {
                matches_ingredients(slots, r.ingredients)
                    && (!exact || covers_all_grid_items(slots, r.ingredients))
            })
            .max_by_key(|r| r.ingredients.len())
    };
    if let Some(r) = pick_essential(true).or_else(|| pick_essential(false)) {
        if try_consume_from_grid(slots, r.ingredients) {
            let block_rid = if r.output_block_runtime_id != 0 {
                r.output_block_runtime_id
            } else {
                resolve_recipe_block_runtime_id(r.recipe_id)
            };
            return Some(crate::inventory::InvSlot {
                network_id: r.output_network_id,
                count: r.output_count,
                block_runtime_id: block_rid,
                stack_network_id: 0,
                damage: 0,
                enchants: [None; 3],
            });
        }
    }
    let custom_snapshot: Vec<DynamicCraftRecipe> = custom_recipes_store()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    for cr in custom_snapshot {
        if try_consume_from_grid(slots, &cr.ingredients) {
            let block_rid = resolve_recipe_block_runtime_id(&cr.recipe_id);
            return Some(crate::inventory::InvSlot {
                network_id: cr.output_network_id,
                count: cr.output_count,
                block_runtime_id: block_rid,
                stack_network_id: 0,
                damage: 0,
                enchants: [None; 3],
            });
        }
    }
    None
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
            let resolved_rid = if r.output_block_runtime_id != 0 {
                r.output_block_runtime_id
            } else {
                resolve_recipe_block_runtime_id(r.recipe_id)
            };
            (
                r.ingredients.to_vec(),
                r.output_network_id,
                r.output_count,
                resolved_rid,
            )
        } else if let Some(cr) = custom_opt {
            let resolved_rid = resolve_recipe_block_runtime_id(&cr.recipe_id);
            (
                cr.ingredients,
                cr.output_network_id,
                cr.output_count,
                resolved_rid,
            )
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
            network_id: 278, // diamond_pickaxe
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
        assert_eq!(up.network_id, 745);
        assert_eq!(up.damage, 42);
        assert_eq!(up.enchants[0].unwrap().level, 4);
        assert!(tmpl.is_empty());
        assert!(ingot.is_empty());
    }

    #[test]
    fn crafted_block_items_carry_nonzero_nbtx_runtime_id() {
        let mut inv = PlayerInventory::default();
        assert!(inv.give_item(17, 16, 0).is_some()); // troncos

        // Receta 1: oak_planks -> block_runtime_id != 0
        assert!(execute_craft_recipe(&mut inv, 1, 2));
        let planks_slot = inv
            .slots
            .iter()
            .find(|s| s.network_id == 5 && s.count == 8)
            .expect("oak_planks en inventario");
        assert_ne!(planks_slot.block_runtime_id, 0);

        // Receta 3: crafting_table -> block_runtime_id != 0
        assert!(execute_craft_recipe(&mut inv, 3, 1));
        let table_slot = inv
            .slots
            .iter()
            .find(|s| s.network_id == 58)
            .expect("crafting_table en inventario");
        assert_ne!(table_slot.block_runtime_id, 0);

        // Receta 4: chest -> block_runtime_id != 0 (no necesita más madera si le damos 4 más)
        assert!(inv.give_item(5, 8, 0).is_some());
        assert!(execute_craft_recipe(&mut inv, 4, 1));
        let chest_slot = inv
            .slots
            .iter()
            .find(|s| s.network_id == 54)
            .expect("chest en inventario");
        assert_ne!(chest_slot.block_runtime_id, 0);

        // Receta 2: stick (ítem no-bloque) mantiene block_runtime_id == 0
        assert!(execute_craft_recipe(&mut inv, 2, 1));
        let stick_slot = inv
            .slots
            .iter()
            .find(|s| s.network_id == 323)
            .expect("stick en inventario");
        assert_eq!(stick_slot.block_runtime_id, 0);
    }

    #[test]
    fn stonecutter_and_crafter_grid_preserve_nonzero_block_runtime_id() {
        let mut inv = PlayerInventory::default();
        inv.give_item(1, 1, 0); // stone
        assert!(execute_stonecutter(
            &mut inv,
            "minecraft:stone_bricks_from_stone",
            1
        ));
        assert_eq!(inv.slots[0].network_id, 98);
        assert_ne!(inv.slots[0].block_runtime_id, 0);

        let mut grid = [crate::inventory::InvSlot::empty(); 9];
        grid[4] = crate::inventory::InvSlot {
            network_id: 17, // oak_log -> oak_planks x4
            count: 1,
            ..Default::default()
        };
        let crafted = try_craft_from_grid(&mut grid).expect("crafter oak_planks");
        assert_eq!(crafted.network_id, 5);
        assert_eq!(crafted.count, 4);
        assert_ne!(crafted.block_runtime_id, 0);
        assert!(grid[4].is_empty());

        grid[0] = crate::inventory::InvSlot {
            network_id: 5,
            count: 6,
            ..Default::default()
        };
        grid[1] = crate::inventory::InvSlot {
            network_id: 158,
            count: 2,
            ..Default::default()
        };
        let barrel = try_craft_from_grid(&mut grid).expect("crafter barrel");
        assert_eq!(barrel.network_id, 458);
        assert_eq!(barrel.count, 1);
        assert_ne!(barrel.block_runtime_id, 0);
    }
}
