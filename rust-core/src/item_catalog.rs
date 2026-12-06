//! Catálogo canónico unificado de IDs de ítems Bedrock para evitar colisiones entre módulos.

pub const ITEM_WOODEN_PICKAXE: i32 = 270;
pub const ITEM_STONE_PICKAXE: i32 = 274;
pub const ITEM_IRON_PICKAXE: i32 = 257;
pub const ITEM_IRON_AXE: i32 = 258;
pub const ITEM_IRON_SWORD: i32 = 267;
pub const ITEM_DIAMOND_SWORD: i32 = 276;
pub const ITEM_DIAMOND_PICKAXE: i32 = 278;
pub const ITEM_DIAMOND_AXE: i32 = 279;

pub const ITEM_BOW: i32 = 261;
pub const ITEM_ARROW: i32 = 262;
pub const ITEM_COAL: i32 = 263;
pub const ITEM_DIAMOND: i32 = 264;
pub const ITEM_IRON_INGOT: i32 = 265;
pub const ITEM_GOLD_INGOT: i32 = 266;
pub const ITEM_STICK: i32 = 280;
pub const ITEM_BOWL: i32 = 281;
pub const ITEM_WHEAT: i32 = 296;
pub const ITEM_BREAD: i32 = 297;

pub const ITEM_DIAMOND_HELMET: i32 = 310;
pub const ITEM_DIAMOND_CHESTPLATE: i32 = 311;
pub const ITEM_DIAMOND_LEGGINGS: i32 = 340;
pub const ITEM_DIAMOND_BOOTS: i32 = 313;

pub const ITEM_FLINT: i32 = 318;
pub const ITEM_PORKCHOP: i32 = 319;
pub const ITEM_COOKED_PORKCHOP: i32 = 320;
pub const ITEM_APPLE: i32 = 260;
pub const ITEM_BOOK: i32 = 386;
pub const ITEM_GLASS_BOTTLE: i32 = 374;
pub const ITEM_EMERALD: i32 = 388;
pub const ITEM_ENCHANTED_BOOK: i32 = 403;
pub const ITEM_PRISMARINE_SHARD: i32 = 409;
pub const ITEM_PRISMARINE_CRYSTALS: i32 = 410;
pub const ITEM_FIREWORK_ROCKET: i32 = 401;
pub const ITEM_ELYTRA: i32 = 444;
pub const ITEM_TOTEM_OF_UNDYING: i32 = 449;
pub const ITEM_TRIDENT: i32 = 455;
pub const ITEM_CROSSBOW: i32 = 471;
pub const ITEM_SHIELD: i32 = 513;

pub const ITEM_NETHERITE_UPGRADE_TEMPLATE: i32 = 741;
pub const ITEM_NETHERITE_INGOT: i32 = 742;
pub const ITEM_NETHERITE_SWORD: i32 = 743;
pub const ITEM_NETHERITE_AXE: i32 = 746;
pub const ITEM_NETHERITE_LEGGINGS: i32 = 750;

// Ola 39: Armor Trims, Decorativos y Loot Tables de Estructuras
pub const ITEM_PAINTING: i32 = 321;
pub const ITEM_ENCHANTED_GOLDEN_APPLE: i32 = 466;
pub const ITEM_WRITTEN_BOOK: i32 = 387;
pub const ITEM_ITEM_FRAME: i32 = 389;
pub const ITEM_BANNER: i32 = 446;
pub const ITEM_GLOW_ITEM_FRAME: i32 = 625;
pub const ITEM_ECHO_SHARD: i32 = 640;
pub const ITEM_DISC_FRAGMENT_5: i32 = 641;
pub const ITEM_DIAMOND_HOE: i32 = 293;
pub const ITEM_WET_SPONGE: i32 = 19;
pub const ITEM_GOLD_BLOCK: i32 = 41;
pub const ITEM_WIND_CHARGE: i32 = 650;
pub const ITEM_BREEZE_ROD: i32 = 651;
pub const ITEM_HEAVY_CORE: i32 = 652;
pub const ITEM_OMINOUS_BOTTLE: i32 = 653;

pub const ITEM_TRIM_WARD: i32 = 760;
pub const ITEM_TRIM_SILENCE: i32 = 761;
pub const ITEM_TRIM_FLOW: i32 = 762;
pub const ITEM_TRIM_BOLT: i32 = 763;
pub const ITEM_TRIM_SPIRE: i32 = 764;
pub const ITEM_TRIM_EYE: i32 = 765;
pub const ITEM_TRIM_VEX: i32 = 766;
pub const ITEM_TRIM_TIDE: i32 = 767;
pub const ITEM_TRIM_SNOUT: i32 = 768;
pub const ITEM_TRIM_RIB: i32 = 769;

pub fn is_armor_trim_template(id: i32) -> bool {
    (ITEM_TRIM_WARD..=ITEM_TRIM_RIB).contains(&id)
}

pub const CANONICAL_ITEMS: &[(&str, i32)] = &[
    ("minecraft:iron_pickaxe", ITEM_IRON_PICKAXE),
    ("minecraft:iron_axe", ITEM_IRON_AXE),
    ("minecraft:apple", ITEM_APPLE),
    ("minecraft:bow", ITEM_BOW),
    ("minecraft:arrow", ITEM_ARROW),
    ("minecraft:coal", ITEM_COAL),
    ("minecraft:diamond", ITEM_DIAMOND),
    ("minecraft:iron_ingot", ITEM_IRON_INGOT),
    ("minecraft:gold_ingot", ITEM_GOLD_INGOT),
    ("minecraft:iron_sword", ITEM_IRON_SWORD),
    ("minecraft:wooden_pickaxe", ITEM_WOODEN_PICKAXE),
    ("minecraft:stone_pickaxe", ITEM_STONE_PICKAXE),
    ("minecraft:diamond_sword", ITEM_DIAMOND_SWORD),
    ("minecraft:diamond_pickaxe", ITEM_DIAMOND_PICKAXE),
    ("minecraft:diamond_axe", ITEM_DIAMOND_AXE),
    ("minecraft:stick", ITEM_STICK),
    ("minecraft:bowl", ITEM_BOWL),
    ("minecraft:wheat", ITEM_WHEAT),
    ("minecraft:bread", ITEM_BREAD),
    ("minecraft:diamond_helmet", ITEM_DIAMOND_HELMET),
    ("minecraft:diamond_chestplate", ITEM_DIAMOND_CHESTPLATE),
    ("minecraft:diamond_boots", ITEM_DIAMOND_BOOTS),
    ("minecraft:flint", ITEM_FLINT),
    ("minecraft:porkchop", ITEM_PORKCHOP),
    ("minecraft:cooked_porkchop", ITEM_COOKED_PORKCHOP),
    ("minecraft:diamond_leggings", ITEM_DIAMOND_LEGGINGS),
    ("minecraft:glass_bottle", ITEM_GLASS_BOTTLE),
    ("minecraft:book", ITEM_BOOK),
    ("minecraft:emerald", ITEM_EMERALD),
    ("minecraft:firework_rocket", ITEM_FIREWORK_ROCKET),
    ("minecraft:enchanted_book", ITEM_ENCHANTED_BOOK),
    ("minecraft:prismarine_shard", ITEM_PRISMARINE_SHARD),
    ("minecraft:prismarine_crystals", ITEM_PRISMARINE_CRYSTALS),
    ("minecraft:elytra", ITEM_ELYTRA),
    ("minecraft:totem_of_undying", ITEM_TOTEM_OF_UNDYING),
    ("minecraft:trident", ITEM_TRIDENT),
    ("minecraft:crossbow", ITEM_CROSSBOW),
    ("minecraft:shield", ITEM_SHIELD),
    (
        "minecraft:netherite_upgrade_template",
        ITEM_NETHERITE_UPGRADE_TEMPLATE,
    ),
    ("minecraft:netherite_ingot", ITEM_NETHERITE_INGOT),
    ("minecraft:netherite_sword", ITEM_NETHERITE_SWORD),
    ("minecraft:netherite_axe", ITEM_NETHERITE_AXE),
    ("minecraft:netherite_leggings", ITEM_NETHERITE_LEGGINGS),
    ("minecraft:painting", ITEM_PAINTING),
    (
        "minecraft:enchanted_golden_apple",
        ITEM_ENCHANTED_GOLDEN_APPLE,
    ),
    ("minecraft:written_book", ITEM_WRITTEN_BOOK),
    ("minecraft:item_frame", ITEM_ITEM_FRAME),
    ("minecraft:banner", ITEM_BANNER),
    ("minecraft:glow_item_frame", ITEM_GLOW_ITEM_FRAME),
    ("minecraft:echo_shard", ITEM_ECHO_SHARD),
    ("minecraft:disc_fragment_5", ITEM_DISC_FRAGMENT_5),
    ("minecraft:diamond_hoe", ITEM_DIAMOND_HOE),
    ("minecraft:wet_sponge", ITEM_WET_SPONGE),
    ("minecraft:gold_block", ITEM_GOLD_BLOCK),
    ("minecraft:wind_charge", ITEM_WIND_CHARGE),
    ("minecraft:breeze_rod", ITEM_BREEZE_ROD),
    ("minecraft:heavy_core", ITEM_HEAVY_CORE),
    ("minecraft:ominous_bottle", ITEM_OMINOUS_BOTTLE),
    (
        "minecraft:ward_armor_trim_smithing_template",
        ITEM_TRIM_WARD,
    ),
    (
        "minecraft:silence_armor_trim_smithing_template",
        ITEM_TRIM_SILENCE,
    ),
    (
        "minecraft:flow_armor_trim_smithing_template",
        ITEM_TRIM_FLOW,
    ),
    (
        "minecraft:bolt_armor_trim_smithing_template",
        ITEM_TRIM_BOLT,
    ),
    (
        "minecraft:spire_armor_trim_smithing_template",
        ITEM_TRIM_SPIRE,
    ),
    ("minecraft:eye_armor_trim_smithing_template", ITEM_TRIM_EYE),
    ("minecraft:vex_armor_trim_smithing_template", ITEM_TRIM_VEX),
    (
        "minecraft:tide_armor_trim_smithing_template",
        ITEM_TRIM_TIDE,
    ),
    (
        "minecraft:snout_armor_trim_smithing_template",
        ITEM_TRIM_SNOUT,
    ),
    ("minecraft:rib_armor_trim_smithing_template", ITEM_TRIM_RIB),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn item_catalog_has_zero_id_or_name_collisions() {
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        for &(name, id) in CANONICAL_ITEMS {
            assert!(
                names.insert(name),
                "nombre duplicado en item_catalog: {}",
                name
            );
            assert!(
                ids.insert(id),
                "ID duplicado en item_catalog: {} ({})",
                id,
                name
            );
        }
    }
}
