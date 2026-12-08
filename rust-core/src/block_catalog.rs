use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

/// Nombres que el motor usa (redstone/fisica/alias legacy) pero que no estan en
/// `build_canonical_block_pairs`. Se aceptan al validar blueprints (B-03).
const EXTRA_ENGINE_BLOCKS: &[&str] = &[
    "minecraft:acacia_fence",
    "minecraft:acacia_slab",
    "minecraft:acacia_stairs",
    "minecraft:activator_rail",
    "minecraft:barrier",
    "minecraft:birch_door",
    "minecraft:birch_fence",
    "minecraft:birch_slab",
    "minecraft:birch_stairs",
    "minecraft:birch_trapdoor",
    "minecraft:blackstone_slab",
    "minecraft:blackstone_wall",
    "minecraft:brick_slab",
    "minecraft:brick_stairs",
    "minecraft:cake",
    "minecraft:campfire",
    "minecraft:carpet",
    "minecraft:cave_air",
    "minecraft:cobblestone_wall",
    "minecraft:copper_door",
    "minecraft:copper_trapdoor",
    "minecraft:dandelion",
    "minecraft:dark_oak_fence",
    "minecraft:dark_oak_slab",
    "minecraft:dark_oak_stairs",
    "minecraft:daylight_detector",
    "minecraft:daylight_detector_inverted",
    "minecraft:detector_rail",
    "minecraft:dragon_egg",
    "minecraft:end_portal_frame",
    "minecraft:farmland",
    "minecraft:flowing_lava",
    "minecraft:flowing_water",
    "minecraft:glass_pane",
    "minecraft:golden_rail",
    "minecraft:heavy_weighted_pressure_plate",
    "minecraft:honey_block",
    "minecraft:iron_bars",
    "minecraft:jungle_fence",
    "minecraft:jungle_slab",
    "minecraft:jungle_stairs",
    "minecraft:ladder",
    "minecraft:lectern",
    "minecraft:light_weighted_pressure_plate",
    "minecraft:lit_furnace",
    "minecraft:lit_redstone_lamp",
    "minecraft:moss_carpet",
    "minecraft:nether_brick_slab",
    "minecraft:nether_wart",
    "minecraft:oak_button",
    "minecraft:oak_pressure_plate",
    "minecraft:piston_arm_collision",
    "minecraft:poppy",
    "minecraft:powered_comparator",
    "minecraft:powered_repeater",
    "minecraft:rail",
    "minecraft:redstone_wire",
    "minecraft:sandstone_slab",
    "minecraft:sandstone_stairs",
    "minecraft:short_grass",
    "minecraft:slime",
    "minecraft:smooth_stone_slab",
    "minecraft:snow_layer",
    "minecraft:soul_campfire",
    "minecraft:soul_torch",
    "minecraft:spruce_door",
    "minecraft:spruce_slab",
    "minecraft:spruce_stairs",
    "minecraft:spruce_trapdoor",
    "minecraft:sticky_piston_arm_collision",
    "minecraft:stone_block_slab",
    "minecraft:stone_block_slab2",
    "minecraft:stone_block_slab3",
    "minecraft:stone_block_slab4",
    "minecraft:stone_brick_wall",
    "minecraft:stone_button",
    "minecraft:stone_pressure_plate",
    "minecraft:stone_slab",
    "minecraft:stone_stairs",
    "minecraft:tallgrass",
    "minecraft:trapdoor",
    "minecraft:trapped_chest",
    "minecraft:trip_wire",
    "minecraft:tripwire_hook",
    "minecraft:unlit_redstone_torch",
    "minecraft:vine",
    "minecraft:void_air",
    "minecraft:white_carpet",
    "minecraft:wooden_button",
    "minecraft:wooden_door",
    "minecraft:wooden_pressure_plate",
    "minecraft:wooden_slab",
];

static KNOWN_BLOCK_NAMES: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn record_block_name(name: &str) {
    let mut guard = KNOWN_BLOCK_NAMES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .get_or_insert_with(HashSet::new)
        .insert(name.to_string());
}

/// B-03: true si el nombre normalizado existe en el catalogo del motor.
pub fn is_known_block_name(name: &str) -> bool {
    static READY: OnceLock<()> = OnceLock::new();
    READY.get_or_init(|| {
        let _ = build_canonical_block_pairs();
    });
    if EXTRA_ENGINE_BLOCKS.contains(&name) {
        return true;
    }
    let guard = KNOWN_BLOCK_NAMES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.as_ref().is_some_and(|names| names.contains(name))
}

/// Construye el catálogo bidireccional ampliado Bedrock (`nbtx` hash) ↔ Java 1.21.4 (`state_id`),
/// cubriendo 120+ bloques Survival, variantes Deepslate, construcción y bloques con estado/propiedades.
pub fn build_canonical_block_pairs() -> Vec<(u32, i32)> {
    let mut pairs: Vec<(u32, i32)> = Vec::with_capacity(220);

    // 1. Núcleo base (IDs Java preservados de Olas 1–18)
    let core_blocks: &[(&str, i32)] = &[
        ("minecraft:air", 0),
        ("minecraft:stone", 1),
        ("minecraft:grass_block", 9),
        ("minecraft:dirt", 10),
        ("minecraft:cobblestone", 14),
        ("minecraft:oak_planks", 15),
        ("minecraft:bedrock", 85),
        ("minecraft:oak_log", 135),
        ("minecraft:oak_leaves", 238),
        ("minecraft:chest", 2993),
        ("minecraft:crafting_table", 3985),
        ("minecraft:furnace", 4050),
        ("minecraft:redstone_block", 8810),
        ("minecraft:redstone_lamp", 7530),
        ("minecraft:lever", 4350),
        ("minecraft:coal_ore", 126),
        ("minecraft:iron_ore", 122),
        ("minecraft:redstone_ore", 4518),
    ];
    for &(name, je) in core_blocks {
        record_block_name(name);
        pairs.push((block_state_hash_nbtx_props(name, &[]), je));
    }

    // Fluidos base (liquid_depth = 0)
    record_block_name("minecraft:water");
    pairs.push((
        block_state_hash_nbtx_props("minecraft:water", &[NbtProp::Int("liquid_depth", 0)]),
        86,
    ));
    record_block_name("minecraft:lava");
    pairs.push((
        block_state_hash_nbtx_props("minecraft:lava", &[NbtProp::Int("liquid_depth", 0)]),
        102,
    ));

    // 2. Catálogo Survival ampliado (IDs Java canónicos en rango 11_000+ sin colisiones)
    let survival_blocks: &[&str] = &[
        // Maderas, troncos, tablones y hojas
        "minecraft:spruce_planks",
        "minecraft:birch_planks",
        "minecraft:jungle_planks",
        "minecraft:acacia_planks",
        "minecraft:dark_oak_planks",
        "minecraft:mangrove_planks",
        "minecraft:cherry_planks",
        "minecraft:crimson_planks",
        "minecraft:warped_planks",
        "minecraft:spruce_log",
        "minecraft:birch_log",
        "minecraft:jungle_log",
        "minecraft:acacia_log",
        "minecraft:dark_oak_log",
        "minecraft:mangrove_log",
        "minecraft:cherry_log",
        "minecraft:crimson_stem",
        "minecraft:warped_stem",
        "minecraft:spruce_leaves",
        "minecraft:birch_leaves",
        "minecraft:jungle_leaves",
        "minecraft:acacia_leaves",
        "minecraft:dark_oak_leaves",
        // Todas las menas + variantes Deepslate + Ancient Debris
        "minecraft:gold_ore",
        "minecraft:diamond_ore",
        "minecraft:emerald_ore",
        "minecraft:lapis_ore",
        "minecraft:copper_ore",
        "minecraft:nether_quartz_ore",
        "minecraft:nether_gold_ore",
        "minecraft:ancient_debris",
        "minecraft:deepslate",
        "minecraft:cobbled_deepslate",
        "minecraft:deepslate_coal_ore",
        "minecraft:deepslate_iron_ore",
        "minecraft:deepslate_gold_ore",
        "minecraft:deepslate_diamond_ore",
        "minecraft:deepslate_emerald_ore",
        "minecraft:deepslate_lapis_ore",
        "minecraft:deepslate_redstone_ore",
        "minecraft:deepslate_copper_ore",
        "minecraft:coal_block",
        "minecraft:iron_block",
        "minecraft:gold_block",
        "minecraft:diamond_block",
        "minecraft:emerald_block",
        "minecraft:lapis_block",
        "minecraft:copper_block",
        "minecraft:netherite_block",
        // Piedras, tierra, arena, grava y construcción
        "minecraft:granite",
        "minecraft:diorite",
        "minecraft:andesite",
        "minecraft:polished_granite",
        "minecraft:polished_diorite",
        "minecraft:polished_andesite",
        "minecraft:stone_bricks",
        "minecraft:mossy_stone_bricks",
        "minecraft:cracked_stone_bricks",
        "minecraft:chiseled_stone_bricks",
        "minecraft:mossy_cobblestone",
        "minecraft:smooth_stone",
        "minecraft:sand",
        "minecraft:red_sand",
        "minecraft:gravel",
        "minecraft:sandstone",
        "minecraft:chiseled_sandstone",
        "minecraft:cut_sandstone",
        "minecraft:netherrack",
        "minecraft:soul_sand",
        "minecraft:soul_soil",
        "minecraft:basalt",
        "minecraft:blackstone",
        "minecraft:polished_blackstone",
        "minecraft:nether_bricks",
        "minecraft:red_nether_bricks",
        "minecraft:quartz_block",
        "minecraft:quartz_pillar",
        "minecraft:chiseled_quartz_block",
        "minecraft:smooth_quartz",
        "minecraft:end_stone",
        "minecraft:end_stone_bricks",
        "minecraft:obsidian",
        "minecraft:crying_obsidian",
        "minecraft:glowstone",
        "minecraft:sea_lantern",
        "minecraft:glass",
        "minecraft:tinted_glass",
        "minecraft:bricks",
        "minecraft:bookshelf",
        "minecraft:tnt",
        "minecraft:hay_block",
        "minecraft:pumpkin",
        "minecraft:melon_block",
        "minecraft:sponge",
        "minecraft:ice",
        "minecraft:packed_ice",
        "minecraft:blue_ice",
        "minecraft:snow",
        "minecraft:clay",
        "minecraft:terracotta",
        // Lanas (16 colores)
        "minecraft:white_wool",
        "minecraft:orange_wool",
        "minecraft:magenta_wool",
        "minecraft:light_blue_wool",
        "minecraft:yellow_wool",
        "minecraft:lime_wool",
        "minecraft:pink_wool",
        "minecraft:gray_wool",
        "minecraft:light_gray_wool",
        "minecraft:cyan_wool",
        "minecraft:purple_wool",
        "minecraft:blue_wool",
        "minecraft:brown_wool",
        "minecraft:green_wool",
        "minecraft:red_wool",
        "minecraft:black_wool",
        // Concreto (16 colores)
        "minecraft:white_concrete",
        "minecraft:orange_concrete",
        "minecraft:magenta_concrete",
        "minecraft:light_blue_concrete",
        "minecraft:yellow_concrete",
        "minecraft:lime_concrete",
        "minecraft:pink_concrete",
        "minecraft:gray_concrete",
        "minecraft:light_gray_concrete",
        "minecraft:cyan_concrete",
        "minecraft:purple_concrete",
        "minecraft:blue_concrete",
        "minecraft:brown_concrete",
        "minecraft:green_concrete",
        "minecraft:red_concrete",
        "minecraft:black_concrete",
        // Mesas de trabajo, utilidad y redstone
        "minecraft:anvil",
        "minecraft:brewing_stand",
        "minecraft:stonecutter_block",
        "minecraft:smithing_table",
        "minecraft:enchanting_table",
        "minecraft:ender_chest",
        "minecraft:hopper",
        "minecraft:dispenser",
        "minecraft:dropper",
        "minecraft:observer",
        "minecraft:piston",
        "minecraft:sticky_piston",
        "minecraft:unpowered_repeater",
        "minecraft:unpowered_comparator",
        "minecraft:torch",
        "minecraft:redstone_torch",
        "minecraft:bed",
        "minecraft:portal",
        "minecraft:end_portal",
        "minecraft:oak_fence",
        "minecraft:spruce_fence",
        "minecraft:nether_brick_fence",
    ];

    let mut next_je: i32 = 11_000;
    for &name in survival_blocks {
        record_block_name(name);
        pairs.push((block_state_hash_nbtx_props(name, &[]), next_je));
        next_je += 1;
    }

    // 3. Bloques con estado/propiedades
    // Escaleras (4 orientaciones)
    for stair in [
        "minecraft:oak_stairs",
        "minecraft:cobblestone_stairs",
        "minecraft:stone_brick_stairs",
        "minecraft:nether_brick_stairs",
        "minecraft:quartz_stairs",
    ] {
        record_block_name(stair);
        for dir in 0..=3i32 {
            pairs.push((
                block_state_hash_nbtx_props(stair, &[NbtProp::Int("weirdo_direction", dir)]),
                next_je,
            ));
            next_je += 1;
        }
    }

    // Losas (bottom / top)
    for slab in [
        "minecraft:oak_slab",
        "minecraft:cobblestone_slab",
        "minecraft:stone_brick_slab",
        "minecraft:quartz_slab",
    ] {
        record_block_name(slab);
        for half in ["bottom", "top"] {
            pairs.push((
                block_state_hash_nbtx_props(slab, &[NbtProp::Str("minecraft:vertical_half", half)]),
                next_je,
            ));
            next_je += 1;
        }
    }

    // Puertas y trampillas (open_bit 0/1)
    for door_or_trap in [
        "minecraft:oak_door",
        "minecraft:iron_door",
        "minecraft:oak_trapdoor",
        "minecraft:iron_trapdoor",
    ] {
        record_block_name(door_or_trap);
        for open in [0u8, 1u8] {
            pairs.push((
                block_state_hash_nbtx_props(door_or_trap, &[NbtProp::Byte("open_bit", open)]),
                next_je,
            ));
            next_je += 1;
        }
    }

    // Cultivos (growth 0..=7)
    for crop in [
        "minecraft:wheat",
        "minecraft:carrots",
        "minecraft:potatoes",
        "minecraft:beetroot",
    ] {
        record_block_name(crop);
        for age in 0..=7i32 {
            pairs.push((
                block_state_hash_nbtx_props(crop, &[NbtProp::Int("growth", age)]),
                next_je,
            ));
            next_je += 1;
        }
    }

    // 3. Expansión data-driven Ola 28 (>500 bloques bidireccionales)
    let mut seen_be: std::collections::HashSet<u32> = pairs.iter().map(|&(be, _)| be).collect();
    let mut push_unique = |name: &str, props: &[NbtProp<'_>]| {
        record_block_name(name);
        let h = block_state_hash_nbtx_props(name, props);
        if seen_be.insert(h) {
            pairs.push((h, next_je));
            next_je += 1;
        }
    };

    let colors = [
        "white",
        "orange",
        "magenta",
        "light_blue",
        "yellow",
        "lime",
        "pink",
        "gray",
        "light_gray",
        "cyan",
        "purple",
        "blue",
        "brown",
        "green",
        "red",
        "black",
    ];
    let colored_families = [
        "wool",
        "concrete",
        "concrete_powder",
        "terracotta",
        "stained_glass",
        "carpet",
        "bed",
        "candle",
        "shulker_box",
    ];
    for fam in colored_families {
        for col in colors {
            let name = format!("minecraft:{}_{}", col, fam);
            push_unique(&name, &[]);
        }
    }

    // Familias completas de cobre (4 oxidación × encerado × variantes)
    let ox_states = ["", "exposed_", "weathered_", "oxidized_"];
    let wax_states = ["", "waxed_"];
    let copper_variants = [
        "copper",
        "cut_copper",
        "chiseled_copper",
        "copper_grate",
        "copper_bulb",
        "copper_door",
        "copper_trapdoor",
        "cut_copper_slab",
        "cut_copper_stairs",
    ];
    for wax in wax_states {
        for ox in ox_states {
            for var in copper_variants {
                let name = if ox.is_empty() && var == "copper" {
                    format!("minecraft:{}copper_block", wax)
                } else {
                    format!("minecraft:{}{}{}", wax, ox, var)
                };
                push_unique(&name, &[]);
            }
        }
    }

    // Tuff, Deepslate, Prismarine, Sculk, Bamboo, Cherry y End-Game
    for name in [
        "minecraft:copper_ore",
        "minecraft:deepslate_copper_ore",
        "minecraft:raw_copper_block",
        "minecraft:lightning_rod",
        "minecraft:tuff",
        "minecraft:polished_tuff",
        "minecraft:tuff_bricks",
        "minecraft:chiseled_tuff",
        "minecraft:chiseled_tuff_bricks",
        "minecraft:tuff_stairs",
        "minecraft:tuff_slab",
        "minecraft:tuff_wall",
        "minecraft:polished_tuff_stairs",
        "minecraft:polished_tuff_slab",
        "minecraft:tuff_brick_stairs",
        "minecraft:tuff_brick_slab",
        "minecraft:deepslate",
        "minecraft:cobbled_deepslate",
        "minecraft:polished_deepslate",
        "minecraft:deepslate_bricks",
        "minecraft:cracked_deepslate_bricks",
        "minecraft:deepslate_tiles",
        "minecraft:cracked_deepslate_tiles",
        "minecraft:chiseled_deepslate",
        "minecraft:cobbled_deepslate_stairs",
        "minecraft:cobbled_deepslate_slab",
        "minecraft:cobbled_deepslate_wall",
        "minecraft:deepslate_brick_stairs",
        "minecraft:deepslate_brick_slab",
        "minecraft:deepslate_tile_stairs",
        "minecraft:deepslate_tile_slab",
        "minecraft:prismarine",
        "minecraft:prismarine_bricks",
        "minecraft:dark_prismarine",
        "minecraft:sea_lantern",
        "minecraft:prismarine_stairs",
        "minecraft:prismarine_slab",
        "minecraft:prismarine_wall",
        "minecraft:prismarine_brick_stairs",
        "minecraft:prismarine_brick_slab",
        "minecraft:dark_prismarine_stairs",
        "minecraft:dark_prismarine_slab",
        "minecraft:sculk",
        "minecraft:sculk_vein",
        "minecraft:sculk_catalyst",
        "minecraft:sculk_shrieker",
        "minecraft:sculk_sensor",
        "minecraft:calibrated_sculk_sensor",
        "minecraft:bamboo_block",
        "minecraft:stripped_bamboo_block",
        "minecraft:bamboo_planks",
        "minecraft:bamboo_mosaic",
        "minecraft:bamboo_stairs",
        "minecraft:bamboo_slab",
        "minecraft:bamboo_fence",
        "minecraft:bamboo_door",
        "minecraft:bamboo_trapdoor",
        "minecraft:cherry_log",
        "minecraft:stripped_cherry_log",
        "minecraft:cherry_wood",
        "minecraft:cherry_leaves",
        "minecraft:cherry_sapling",
        "minecraft:cherry_stairs",
        "minecraft:cherry_slab",
        "minecraft:cherry_fence",
        "minecraft:cherry_door",
        "minecraft:cherry_trapdoor",
        "minecraft:pink_petals",
        "minecraft:barrel",
        "minecraft:ender_chest",
        "minecraft:shulker_box",
        "minecraft:trial_spawner",
        "minecraft:vault",
        "minecraft:heavy_core",
        "minecraft:crafter",
        // Bloques marinos (Ola 31)
        "minecraft:kelp",
        "minecraft:seagrass",
        "minecraft:sea_pickle",
        "minecraft:tube_coral_block",
        "minecraft:brain_coral_block",
        "minecraft:bubble_coral_block",
        "minecraft:fire_coral_block",
        "minecraft:horn_coral_block",
        "minecraft:tube_coral",
        "minecraft:brain_coral",
        "minecraft:bubble_coral",
        "minecraft:fire_coral",
        "minecraft:horn_coral",
        "minecraft:sponge",
        "minecraft:wet_sponge",
        "minecraft:conduit",
        "minecraft:bubble_column",
        "minecraft:packed_ice",
        "minecraft:blue_ice",
        "minecraft:soul_sand",
        "minecraft:magma",
        // Biomas, cuevas, Pale Garden, menas Deepslate y Pararrayos (Ola 32)
        "minecraft:pale_oak_log",
        "minecraft:pale_oak_leaves",
        "minecraft:pale_oak_planks",
        "minecraft:creaking_heart",
        "minecraft:resin_clump",
        "minecraft:open_eyeblossom",
        "minecraft:closed_eyeblossom",
        "minecraft:mangrove_roots",
        "minecraft:muddy_mangrove_roots",
        "minecraft:mud",
        "minecraft:mycelium",
        "minecraft:red_mushroom_block",
        "minecraft:brown_mushroom_block",
        "minecraft:mushroom_stem",
        "minecraft:moss_block",
        "minecraft:glow_lichen",
        "minecraft:azalea",
        "minecraft:pointed_dripstone",
        "minecraft:dripstone_block",
        "minecraft:copper_ore",
        "minecraft:gold_ore",
        "minecraft:lapis_ore",
        "minecraft:emerald_ore",
        "minecraft:diamond_ore",
        "minecraft:deepslate_coal_ore",
        "minecraft:deepslate_iron_ore",
        "minecraft:deepslate_copper_ore",
        "minecraft:deepslate_gold_ore",
        "minecraft:deepslate_redstone_ore",
        "minecraft:deepslate_lapis_ore",
        "minecraft:deepslate_emerald_ore",
        "minecraft:deepslate_diamond_ore",
        "minecraft:lightning_rod",
        "minecraft:bell",
        "minecraft:dirt_path",
    ] {
        push_unique(name, &[]);
    }

    // Estados extra para variantes de escaleras (upside_down_bit) y losas (top_slot_bit) de familias nuevas
    for stair in [
        "minecraft:tuff_stairs",
        "minecraft:deepslate_brick_stairs",
        "minecraft:prismarine_stairs",
        "minecraft:bamboo_stairs",
        "minecraft:cherry_stairs",
        "minecraft:cut_copper_stairs",
    ] {
        for dir in 0..=3i32 {
            for upside in [0u8, 1u8] {
                push_unique(
                    stair,
                    &[
                        NbtProp::Int("weirdo_direction", dir),
                        NbtProp::Byte("upside_down_bit", upside),
                    ],
                );
            }
        }
    }

    // Estados de encendido/potencia para copper_bulb y sculk_sensor
    for bulb in [
        "minecraft:copper_bulb",
        "minecraft:exposed_copper_bulb",
        "minecraft:weathered_copper_bulb",
        "minecraft:oxidized_copper_bulb",
        "minecraft:waxed_copper_bulb",
    ] {
        for lit in [0u8, 1u8] {
            push_unique(bulb, &[NbtProp::Byte("lit", lit)]);
        }
    }
    for sig in 0..=15i32 {
        push_unique(
            "minecraft:sculk_sensor",
            &[NbtProp::Int("powered_bit", sig)],
        );
        push_unique(
            "minecraft:calibrated_sculk_sensor",
            &[NbtProp::Int("powered_bit", sig)],
        );
    }

    // Ola 39: Tuff completo
    for tuff in [
        "minecraft:polished_tuff",
        "minecraft:tuff_bricks",
        "minecraft:chiseled_tuff",
        "minecraft:chiseled_tuff_bricks",
        "minecraft:tuff_wall",
        "minecraft:polished_tuff_wall",
        "minecraft:tuff_brick_wall",
    ] {
        push_unique(tuff, &[]);
    }
    for stair in [
        "minecraft:polished_tuff_stairs",
        "minecraft:tuff_brick_stairs",
        "minecraft:pale_oak_stairs",
        "minecraft:resin_brick_stairs",
        "minecraft:bamboo_mosaic_stairs",
        "minecraft:exposed_cut_copper_stairs",
        "minecraft:weathered_cut_copper_stairs",
        "minecraft:oxidized_cut_copper_stairs",
        "minecraft:waxed_cut_copper_stairs",
        "minecraft:waxed_exposed_cut_copper_stairs",
        "minecraft:waxed_weathered_cut_copper_stairs",
        "minecraft:waxed_oxidized_cut_copper_stairs",
    ] {
        for dir in 0..=3i32 {
            for upside in [0u8, 1u8] {
                push_unique(
                    stair,
                    &[
                        NbtProp::Int("weirdo_direction", dir),
                        NbtProp::Byte("upside_down_bit", upside),
                    ],
                );
            }
        }
    }
    for slab in [
        "minecraft:tuff_slab",
        "minecraft:polished_tuff_slab",
        "minecraft:tuff_brick_slab",
        "minecraft:pale_oak_slab",
        "minecraft:resin_brick_slab",
        "minecraft:bamboo_mosaic_slab",
        "minecraft:cherry_slab",
        "minecraft:cut_copper_slab",
        "minecraft:exposed_cut_copper_slab",
        "minecraft:weathered_cut_copper_slab",
        "minecraft:oxidized_cut_copper_slab",
        "minecraft:waxed_cut_copper_slab",
    ] {
        for top in [0u8, 1u8] {
            push_unique(slab, &[NbtProp::Byte("top_slot_bit", top)]);
        }
    }

    // Ola 39: Cobre completo (4 oxidaciones x normal/waxed)
    for ox in ["", "exposed_", "weathered_", "oxidized_"] {
        for prefix in ["", "waxed_"] {
            for kind in [
                "cut_copper",
                "chiseled_copper",
                "copper_grate",
                "copper_door",
            ] {
                push_unique(&format!("minecraft:{}{}{}", prefix, ox, kind), &[]);
            }
            for open in [0u8, 1u8] {
                push_unique(
                    &format!("minecraft:{}{}copper_trapdoor", prefix, ox),
                    &[NbtProp::Byte("open_bit", open)],
                );
            }
            if !(prefix.is_empty() && ox.is_empty()) {
                for lit in [0u8, 1u8] {
                    push_unique(
                        &format!("minecraft:{}{}copper_bulb", prefix, ox),
                        &[NbtProp::Byte("lit", lit)],
                    );
                }
            }
        }
    }

    // Ola 39: Pale Oak / Pale Garden + Bamboo/Cherry madera completa
    for name in [
        "minecraft:pale_oak_wood",
        "minecraft:stripped_pale_oak_log",
        "minecraft:stripped_pale_oak_wood",
        "minecraft:pale_oak_planks",
        "minecraft:pale_oak_fence",
        "minecraft:pale_oak_fence_gate",
        "minecraft:pale_oak_door",
        "minecraft:pale_oak_trapdoor",
        "minecraft:pale_oak_sapling",
        "minecraft:pale_moss_block",
        "minecraft:pale_moss_carpet",
        "minecraft:pale_hanging_moss",
        "minecraft:open_eyeblossom",
        "minecraft:closed_eyeblossom",
        "minecraft:resin_block",
        "minecraft:resin_bricks",
        "minecraft:chiseled_resin_bricks",
        "minecraft:resin_brick_wall",
        "minecraft:bamboo_mosaic",
        "minecraft:bamboo_fence",
        "minecraft:bamboo_fence_gate",
        "minecraft:bamboo_door",
        "minecraft:bamboo_trapdoor",
        "minecraft:cherry_wood",
        "minecraft:stripped_cherry_log",
        "minecraft:stripped_cherry_wood",
        "minecraft:cherry_fence",
        "minecraft:cherry_fence_gate",
        "minecraft:cherry_door",
        "minecraft:cherry_trapdoor",
    ] {
        push_unique(name, &[]);
    }

    // Ola 39: 16 colores (banners, glazed_terracotta, concrete, concrete_powder, stained_glass/panes, candles)
    for color in [
        "white",
        "orange",
        "magenta",
        "light_blue",
        "yellow",
        "lime",
        "pink",
        "gray",
        "light_gray",
        "cyan",
        "purple",
        "blue",
        "brown",
        "green",
        "red",
        "black",
    ] {
        for suffix in [
            "_banner",
            "_wall_banner",
            "_glazed_terracotta",
            "_terracotta",
            "_concrete",
            "_concrete_powder",
            "_stained_glass",
            "_stained_glass_pane",
            "_carpet",
            "_bed",
            "_shulker_box",
        ] {
            push_unique(&format!("minecraft:{}{}", color, suffix), &[]);
        }
        for dir in 0..=3i32 {
            push_unique(
                &format!("minecraft:{}_glazed_terracotta", color),
                &[NbtProp::Int("facing_direction", dir + 2)],
            );
        }
        for lit in [0u8, 1u8] {
            push_unique(
                &format!("minecraft:{}_candle", color),
                &[NbtProp::Byte("lit", lit)],
            );
        }
    }

    // Variantes NBTX con estado obligatorio (p.ej. pillar_axis en troncos) se
    // registran como alias hash->java_state en CanonicalBlockMap, sin duplicar
    // state_ids en la tabla bidireccional (ver bridge.rs).

    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_over_500_unique_bidirectional_blocks() {
        let pairs = build_canonical_block_pairs();
        assert!(
            pairs.len() > 500,
            "se esperaban >500 bloques, hay {}",
            pairs.len()
        );
        let mut be_seen = HashSet::new();
        let mut je_seen = HashSet::new();
        for &(be, je) in &pairs {
            assert!(be_seen.insert(be), "hash bedrock duplicado: 0x{:08x}", be);
            assert!(je_seen.insert(je), "state_id java duplicado: {}", je);
        }
    }

    #[test]
    fn catalog_has_over_900_unique_bidirectional_blocks() {
        let pairs = build_canonical_block_pairs();
        assert!(
            pairs.len() >= 900,
            "se esperaban >=900 bloques, hay {}",
            pairs.len()
        );
        let mut be_seen = HashSet::new();
        let mut je_seen = HashSet::new();
        for &(be, je) in &pairs {
            assert!(be_seen.insert(be), "hash bedrock duplicado: 0x{:08x}", be);
            assert!(je_seen.insert(je), "state_id java duplicado: {}", je);
        }
    }
}
