/// Catálogo canónico unificado de `network_id` (Bedrock Edition 1.26.60 / protocolo v2225).
/// Todos los IDs aquí definidos coinciden con `VANILLA_ITEM_REGISTRY_ZLIB_B64` (`0xa2`) y
/// garantizan cero colisiones entre crafting, herramientas, armaduras, comida, pesca,
/// comercio, herrería, destilación, estructuras y combate.

// --- Bloques básicos y construcción ---
pub const ITEM_STONE: i32 = 1;
pub const ITEM_GRASS_BLOCK: i32 = 2;
pub const ITEM_DIRT: i32 = 3;
pub const ITEM_COBBLESTONE: i32 = 4;
pub const ITEM_OAK_PLANKS: i32 = 5;
pub const ITEM_OAK_SAPLING: i32 = 6;
pub const ITEM_BEDROCK: i32 = 7;
pub const ITEM_SAND: i32 = 12;
pub const ITEM_GOLD_ORE: i32 = 14;
pub const ITEM_IRON_ORE: i32 = 15;
pub const ITEM_COAL_ORE: i32 = 16;
pub const ITEM_OAK_LOG: i32 = 17;
pub const ITEM_SPONGE: i32 = 19;
pub const ITEM_GLASS: i32 = 20;
pub const ITEM_LAPIS_ORE: i32 = 21;
pub const ITEM_DISPENSER: i32 = 23;
pub const ITEM_STICKY_PISTON: i32 = 29;
pub const ITEM_PISTON: i32 = 33;
pub const ITEM_BROWN_MUSHROOM: i32 = 39;
pub const ITEM_RED_MUSHROOM: i32 = 40;
pub const ITEM_IRON_BLOCK: i32 = 42;
pub const ITEM_DOUBLE_STONE_SLAB: i32 = 43;
pub const ITEM_STONE_SLAB: i32 = 44;
pub const ITEM_TNT: i32 = 46;
pub const ITEM_OBSIDIAN: i32 = 49;
pub const ITEM_BOOKSHELF: i32 = 47;
pub const ITEM_TORCH: i32 = 50;
pub const ITEM_LANTERN: i32 = -208;
pub const ITEM_OAK_STAIRS: i32 = 53;
pub const ITEM_CHEST: i32 = 54;
pub const ITEM_DIAMOND_ORE: i32 = 56;
pub const ITEM_CRAFTING_TABLE: i32 = 58;
pub const ITEM_FURNACE: i32 = 61;
pub const ITEM_RAIL: i32 = 66;
pub const ITEM_COBBLESTONE_STAIRS: i32 = 67;
pub const ITEM_LEVER: i32 = 69;
pub const ITEM_STONE_PRESSURE_PLATE: i32 = 70;
pub const ITEM_WOODEN_PRESSURE_PLATE: i32 = 72;
pub const ITEM_REDSTONE_ORE: i32 = 73;
pub const ITEM_REDSTONE_TORCH: i32 = 76;
pub const ITEM_STONE_BUTTON: i32 = 77;
pub const ITEM_NETHERRACK: i32 = 87;
pub const ITEM_SOUL_SAND: i32 = 88;
pub const ITEM_TRAPDOOR: i32 = 96;
pub const ITEM_STONE_BRICKS: i32 = 98;
pub const ITEM_STONE_BRICK_STAIRS: i32 = 109;
pub const ITEM_MYCELIUM: i32 = 110;
pub const ITEM_END_STONE: i32 = 121;
pub const ITEM_DRAGON_EGG: i32 = 122;
pub const ITEM_EMERALD_ORE: i32 = 129;
pub const ITEM_ENDER_CHEST: i32 = 130;
pub const ITEM_WOODEN_BUTTON: i32 = 143;
pub const ITEM_ANVIL: i32 = 145;
pub const ITEM_REDSTONE_BLOCK: i32 = 152;
pub const ITEM_QUARTZ_ORE: i32 = 153;
pub const ITEM_QUARTZ_BLOCK: i32 = 155;
pub const ITEM_OAK_SLAB: i32 = 158;
pub const ITEM_ACACIA_LOG: i32 = 162;
pub const ITEM_PRISMARINE: i32 = 168;
pub const ITEM_PACKED_ICE: i32 = 174;
pub const ITEM_MAGMA: i32 = 213;
pub const ITEM_BONE_BLOCK: i32 = 216;
pub const ITEM_PODZOL: i32 = 243;
pub const ITEM_OBSERVER: i32 = 251;

// --- Bloques modernos (IDs negativos oficiales de Bedrock) ---
pub const ITEM_CREAKING_HEART: i32 = -1012;
pub const ITEM_OPEN_EYEBLOSSOM: i32 = -1018;
pub const ITEM_CLOSED_EYEBLOSSOM: i32 = -1019;
pub const ITEM_RESIN_CLUMP: i32 = -1022;
pub const ITEM_PALE_OAK_SAPLING: i32 = -1006;
pub const ITEM_PALE_OAK_LEAVES: i32 = -1007;
pub const ITEM_PALE_OAK_PLANKS: i32 = -996;
pub const ITEM_PALE_OAK_LOG: i32 = -995;
pub const ITEM_WET_SPONGE: i32 = -984;
pub const ITEM_COBBLESTONE_SLAB: i32 = -873;
pub const ITEM_COPPER_DOOR: i32 = -784;
pub const ITEM_COPPER_BULB: i32 = -776;
pub const ITEM_BRAIN_CORAL: i32 = -581;
pub const ITEM_DARK_OAK_LOG: i32 = -572;
pub const ITEM_JUNGLE_LOG: i32 = -571;
pub const ITEM_BIRCH_LOG: i32 = -570;
pub const ITEM_SPRUCE_LOG: i32 = -569;
pub const ITEM_CHERRY_LEAVES: i32 = -548;
pub const ITEM_CHERRY_SAPLING: i32 = -547;
pub const ITEM_CHERRY_PLANKS: i32 = -537;
pub const ITEM_CHERRY_LOG: i32 = -536;
pub const ITEM_MANGROVE_LOG: i32 = -484;
pub const ITEM_MANGROVE_PLANKS: i32 = -486;
pub const ITEM_MANGROVE_LEAVES: i32 = -472;
pub const ITEM_MANGROVE_PROPAGULE: i32 = -474;
pub const ITEM_SCULK_SHRIEKER: i32 = -461;
pub const ITEM_SCULK_CATALYST: i32 = -460;
pub const ITEM_SCULK: i32 = -458;
pub const ITEM_DEEPSLATE_DIAMOND_ORE: i32 = -405;
pub const ITEM_DEEPSLATE_IRON_ORE: i32 = -401;
pub const ITEM_DEEPSLATE: i32 = -378;
pub const ITEM_WAXED_COPPER: i32 = -344;
pub const ITEM_OXIDIZED_COPPER: i32 = -343;
pub const ITEM_WEATHERED_COPPER: i32 = -342;
pub const ITEM_EXPOSED_COPPER: i32 = -341;
pub const ITEM_COPPER_BLOCK: i32 = -340;
pub const ITEM_FLOWERING_AZALEA: i32 = -338;
pub const ITEM_AZALEA: i32 = -337;
pub const ITEM_MOSS_BLOCK: i32 = -320;
pub const ITEM_HEAVY_CORE: i32 = -316;
pub const ITEM_LIGHTNING_ROD: i32 = -312;
pub const ITEM_COPPER_ORE: i32 = -311;
pub const ITEM_POINTED_DRIPSTONE: i32 = -308;
pub const ITEM_SCULK_SENSOR: i32 = -307;
pub const ITEM_CRYING_OBSIDIAN: i32 = -289;
pub const ITEM_NETHER_GOLD_ORE: i32 = -288;
pub const ITEM_ANCIENT_DEBRIS: i32 = -271;
pub const ITEM_BELL: i32 = -206;
pub const ITEM_LOOM: i32 = -204;
pub const ITEM_BARREL: i32 = -203;
pub const ITEM_SMITHING_TABLE: i32 = -202;
pub const ITEM_FLETCHING_TABLE: i32 = -201;
pub const ITEM_CARTOGRAPHY_TABLE: i32 = -200;
pub const ITEM_SMOKER: i32 = -198;
pub const ITEM_STONECUTTER_BLOCK: i32 = -197;
pub const ITEM_BLAST_FURNACE: i32 = -196;
pub const ITEM_GRINDSTONE: i32 = -195;
pub const ITEM_LECTERN: i32 = -194;
pub const ITEM_CONDUIT: i32 = -157;
pub const ITEM_SEA_PICKLE: i32 = -156;
pub const ITEM_TUBE_CORAL: i32 = -131;
pub const ITEM_SEAGRASS: i32 = -130;
pub const ITEM_BLUE_ICE: i32 = -11;

// --- Comida y peces ---
pub const ITEM_GOLDEN_APPLE: i32 = 258;
pub const ITEM_BREAD: i32 = 261;
pub const ITEM_PORKCHOP: i32 = 262;
pub const ITEM_COOKED_PORKCHOP: i32 = 263;
pub const ITEM_COD: i32 = 264;
pub const ITEM_SALMON: i32 = 265;
pub const ITEM_TROPICAL_FISH: i32 = 266;
pub const ITEM_PUFFERFISH: i32 = 267;
pub const ITEM_COOKED_COD: i32 = 268;
pub const ITEM_COOKED_SALMON: i32 = 269;
pub const ITEM_DRIED_KELP: i32 = 270;
pub const ITEM_COOKIE: i32 = 271;
pub const ITEM_MELON_SLICE: i32 = 272;
pub const ITEM_BEEF: i32 = 273;
pub const ITEM_COOKED_BEEF: i32 = 274;
pub const ITEM_CHICKEN: i32 = 275;
pub const ITEM_COOKED_CHICKEN: i32 = 276;
pub const ITEM_ROTTEN_FLESH: i32 = 277;
pub const ITEM_SPIDER_EYE: i32 = 278;
pub const ITEM_CARROT: i32 = 279;
pub const ITEM_POTATO: i32 = 280;
pub const ITEM_BAKED_POTATO: i32 = 281;
pub const ITEM_GOLDEN_CARROT: i32 = 283;
pub const ITEM_PUMPKIN_PIE: i32 = 284;
pub const ITEM_BEETROOT: i32 = 285;
pub const ITEM_SWEET_BERRIES: i32 = 287;
pub const ITEM_WHEAT_SEEDS: i32 = 291;
pub const ITEM_PUMPKIN_SEEDS: i32 = 292;
pub const ITEM_MELON_SEEDS: i32 = 293;
pub const ITEM_NETHER_WART: i32 = 294;
pub const ITEM_BEETROOT_SEEDS: i32 = 295;
pub const ITEM_APPLE: i32 = 883;
pub const ITEM_GLOW_BERRIES: i32 = 884;
pub const ITEM_MUTTON: i32 = 560;
pub const ITEM_COOKED_MUTTON: i32 = 561;

// --- Herramientas, armas y utilidades ---
pub const ITEM_IRON_SHOVEL: i32 = 298;
pub const ITEM_IRON_PICKAXE: i32 = 299;
pub const ITEM_IRON_AXE: i32 = 300;
pub const ITEM_FLINT_AND_STEEL: i32 = 301;
pub const ITEM_BOW: i32 = 302;
pub const ITEM_ARROW: i32 = 303;
pub const ITEM_COAL: i32 = 304;
pub const ITEM_CHARCOAL: i32 = 305;
pub const ITEM_DIAMOND: i32 = 306;
pub const ITEM_IRON_INGOT: i32 = 307;
pub const ITEM_GOLD_INGOT: i32 = 308;
pub const ITEM_IRON_SWORD: i32 = 309;
pub const ITEM_WOODEN_SWORD: i32 = 310;
pub const ITEM_WOODEN_SHOVEL: i32 = 311;
pub const ITEM_WOODEN_PICKAXE: i32 = 312;
pub const ITEM_WOODEN_AXE: i32 = 313;
pub const ITEM_STONE_SWORD: i32 = 314;
pub const ITEM_STONE_SHOVEL: i32 = 315;
pub const ITEM_STONE_PICKAXE: i32 = 316;
pub const ITEM_STONE_AXE: i32 = 317;
pub const ITEM_DIAMOND_SWORD: i32 = 318;
pub const ITEM_DIAMOND_SHOVEL: i32 = 319;
pub const ITEM_DIAMOND_PICKAXE: i32 = 320;
pub const ITEM_DIAMOND_AXE: i32 = 321;
pub const ITEM_MACE: i32 = 322;
pub const ITEM_STICK: i32 = 323;
pub const ITEM_BOWL: i32 = 324;
pub const ITEM_GOLDEN_SWORD: i32 = 325;
pub const ITEM_GOLDEN_SHOVEL: i32 = 326;
pub const ITEM_GOLDEN_PICKAXE: i32 = 327;
pub const ITEM_GOLDEN_AXE: i32 = 328;
pub const ITEM_STRING: i32 = 329;
pub const ITEM_FEATHER: i32 = 330;
pub const ITEM_GUNPOWDER: i32 = 331;
pub const ITEM_WOODEN_HOE: i32 = 332;
pub const ITEM_STONE_HOE: i32 = 333;
pub const ITEM_IRON_HOE: i32 = 334;
pub const ITEM_DIAMOND_HOE: i32 = 335;
pub const ITEM_GOLDEN_HOE: i32 = 336;
pub const ITEM_WHEAT: i32 = 337;

// --- Armaduras (cuero, malla, hierro, diamante, oro, netherite) ---
pub const ITEM_LEATHER_HELMET: i32 = 338;
pub const ITEM_LEATHER_CHESTPLATE: i32 = 339;
pub const ITEM_LEATHER_LEGGINGS: i32 = 340;
pub const ITEM_LEATHER_BOOTS: i32 = 341;
pub const ITEM_CHAINMAIL_HELMET: i32 = 342;
pub const ITEM_CHAINMAIL_CHESTPLATE: i32 = 343;
pub const ITEM_CHAINMAIL_LEGGINGS: i32 = 344;
pub const ITEM_CHAINMAIL_BOOTS: i32 = 345;
pub const ITEM_IRON_HELMET: i32 = 346;
pub const ITEM_IRON_CHESTPLATE: i32 = 347;
pub const ITEM_IRON_LEGGINGS: i32 = 348;
pub const ITEM_IRON_BOOTS: i32 = 349;
pub const ITEM_DIAMOND_HELMET: i32 = 350;
pub const ITEM_DIAMOND_CHESTPLATE: i32 = 351;
pub const ITEM_DIAMOND_LEGGINGS: i32 = 352;
pub const ITEM_DIAMOND_BOOTS: i32 = 353;
pub const ITEM_GOLDEN_HELMET: i32 = 354;
pub const ITEM_GOLDEN_CHESTPLATE: i32 = 355;
pub const ITEM_GOLDEN_LEGGINGS: i32 = 356;
pub const ITEM_GOLDEN_BOOTS: i32 = 357;
pub const ITEM_SHIELD: i32 = 358;
pub const ITEM_WOODEN_DOOR: i32 = 362;
pub const ITEM_BUCKET: i32 = 363;
pub const ITEM_WATER_BUCKET: i32 = 365;
pub const ITEM_LAVA_BUCKET: i32 = 366;
pub const ITEM_SADDLE: i32 = 374;
pub const ITEM_REDSTONE: i32 = 376;
pub const ITEM_OAK_BOAT: i32 = 378;
pub const ITEM_LEATHER: i32 = 384;
pub const ITEM_KELP: i32 = 385;
pub const ITEM_PAPER: i32 = 389;
pub const ITEM_BOOK: i32 = 390;
pub const ITEM_SLIME_BALL: i32 = 391;
pub const ITEM_COMPASS: i32 = 394;
pub const ITEM_FISHING_ROD: i32 = 395;
pub const ITEM_CLOCK: i32 = 396;
pub const ITEM_GLOWSTONE_DUST: i32 = 397;
pub const ITEM_BONE_MEAL: i32 = 414;
pub const ITEM_INK_SAC: i32 = 416;
pub const ITEM_LAPIS_LAZULI: i32 = 417;
pub const ITEM_BONE: i32 = 418;
pub const ITEM_SUGAR: i32 = 419;
pub const ITEM_CAKE: i32 = 420;
pub const ITEM_BED: i32 = 421;
pub const ITEM_REPEATER: i32 = 422;
pub const ITEM_FILLED_MAP: i32 = 423;
pub const ITEM_SHEARS: i32 = 424;
pub const ITEM_ENDER_PEARL: i32 = 425;
pub const ITEM_BLAZE_ROD: i32 = 426;
pub const ITEM_GHAST_TEAR: i32 = 428;
pub const ITEM_POTION: i32 = 430;
pub const ITEM_GLASS_BOTTLE: i32 = 431;
pub const ITEM_BLAZE_POWDER: i32 = 433;
pub const ITEM_MAGMA_CREAM: i32 = 434;
pub const ITEM_BREWING_STAND: i32 = 435;
pub const ITEM_CAULDRON: i32 = 436;
pub const ITEM_ENDER_EYE: i32 = 437;
pub const ITEM_GLISTERING_MELON: i32 = 438;
pub const ITEM_GLOW_INK_SAC: i32 = 514;
pub const ITEM_COPPER_INGOT: i32 = 515;
pub const ITEM_RAW_IRON: i32 = 516;
pub const ITEM_RAW_GOLD: i32 = 517;
pub const ITEM_RAW_COPPER: i32 = 518;
pub const ITEM_EXPERIENCE_BOTTLE: i32 = 519;
pub const ITEM_WRITABLE_BOOK: i32 = 521;
pub const ITEM_WRITTEN_BOOK: i32 = 522;
pub const ITEM_EMERALD: i32 = 523;
pub const ITEM_EMPTY_MAP: i32 = 526;
pub const ITEM_NETHER_STAR: i32 = 528;
pub const ITEM_FIREWORK_ROCKET: i32 = 529;
pub const ITEM_ENCHANTED_BOOK: i32 = 531;
pub const ITEM_COMPARATOR: i32 = 532;
pub const ITEM_QUARTZ: i32 = 534;
pub const ITEM_HOPPER: i32 = 537;
pub const ITEM_TRIDENT: i32 = 556;
pub const ITEM_NAME_TAG: i32 = 558;
pub const ITEM_PRISMARINE_CRYSTALS: i32 = 559;
pub const ITEM_SPLASH_POTION: i32 = 571;
pub const ITEM_ELYTRA: i32 = 574;
pub const ITEM_PRISMARINE_SHARD: i32 = 575;
pub const ITEM_TOTEM_OF_UNDYING: i32 = 578;
pub const ITEM_NAUTILUS_SHELL: i32 = 580;
pub const ITEM_HEART_OF_THE_SEA: i32 = 581;
pub const ITEM_PHANTOM_MEMBRANE: i32 = 584;
pub const ITEM_CROSSBOW: i32 = 585;
pub const ITEM_HONEYCOMB: i32 = 603;
pub const ITEM_OMINOUS_BOTTLE: i32 = 605;

// --- Netherite y Trial Chambers ---
pub const ITEM_NETHERITE_SWORD: i32 = 619;
pub const ITEM_NETHERITE_SHOVEL: i32 = 620;
pub const ITEM_NETHERITE_PICKAXE: i32 = 621;
pub const ITEM_NETHERITE_AXE: i32 = 622;
pub const ITEM_NETHERITE_HOE: i32 = 623;
pub const ITEM_NETHERITE_INGOT: i32 = 624;
pub const ITEM_NETHERITE_HELMET: i32 = 625;
pub const ITEM_NETHERITE_CHESTPLATE: i32 = 626;
pub const ITEM_NETHERITE_LEGGINGS: i32 = 627;
pub const ITEM_NETHERITE_BOOTS: i32 = 628;
pub const ITEM_NETHERITE_SCRAP: i32 = 629;
pub const ITEM_AMETHYST_SHARD: i32 = 639;
pub const ITEM_ECHO_SHARD: i32 = 662;
pub const ITEM_NETHERITE_UPGRADE_TEMPLATE: i32 = 696;
pub const ITEM_RESIN_BRICK: i32 = 728;
pub const ITEM_SHULKER_BOX: i32 = 831;
pub const ITEM_BREEZE_ROD: i32 = 879;
pub const ITEM_TRIAL_KEY: i32 = 881;
pub const ITEM_WIND_CHARGE: i32 = 882;
pub const ITEM_FIRE_CHARGE: i32 = 520;
pub const ITEM_WITHER_SKELETON_SKULL: i32 = -965;
pub const ITEM_SHULKER_SHELL: i32 = 576;
pub const ITEM_CARROT_ON_A_STICK: i32 = 527;
pub const ITEM_IRON_DOOR: i32 = 375;
pub const ITEM_DAYLIGHT_DETECTOR: i32 = 151;
pub const ITEM_REDSTONE_LAMP: i32 = 123;
pub const ITEM_DROPPER: i32 = 125;
pub const ITEM_TRAPPED_CHEST: i32 = 146;
pub const ITEM_ENCHANTING_TABLE: i32 = 116;
pub const ITEM_END_PORTAL_FRAME: i32 = 120;
pub const ITEM_END_CRYSTAL: i32 = 852;
pub const ITEM_FERMENTED_SPIDER_EYE: i32 = 432;
pub const ITEM_RABBIT_FOOT: i32 = 538;
pub const ITEM_SUGAR_CANE: i32 = 388;
pub const ITEM_BAMBOO: i32 = -163;
pub const ITEM_PUMPKIN: i32 = 86;
pub const ITEM_CARVED_PUMPKIN: i32 = -155;
pub const ITEM_WATERLILY: i32 = 111;
pub const ITEM_SCULK_VEIN: i32 = -459;
pub const ITEM_DEEPSLATE_COPPER_ORE: i32 = -408;
pub const ITEM_DEEPSLATE_GOLD_ORE: i32 = -402;
pub const ITEM_DEEPSLATE_EMERALD_ORE: i32 = -407;
pub const ITEM_DEEPSLATE_LAPIS_ORE: i32 = -400;
pub const ITEM_DEEPSLATE_REDSTONE_ORE: i32 = -403;
pub const ITEM_DEEPSLATE_COAL_ORE: i32 = -406;
pub const ITEM_MANGROVE_ROOTS: i32 = -482;
pub const ITEM_MUD: i32 = -473;
pub const ITEM_DRIPSTONE_BLOCK: i32 = -317;
pub const ITEM_GLOW_LICHEN: i32 = -411;
pub const ITEM_SPORE_BLOSSOM: i32 = -321;
pub const ITEM_BUBBLE_CORAL: i32 = -582;
pub const ITEM_FIRE_CORAL: i32 = -583;
pub const ITEM_HORN_CORAL: i32 = -584;
pub const ITEM_IRON_TRAPDOOR: i32 = 167;
pub const ITEM_COPPER_TRAPDOOR: i32 = -792;
pub const ITEM_WAXED_COPPER_BULB: i32 = -780;
pub const ITEM_TURTLE_HELMET: i32 = 583;
pub const ITEM_TURTLE_SCUTE: i32 = 582;
pub const ITEM_FLINT: i32 = 359;
pub const ITEM_IRON_NUGGET: i32 = 579;
pub const ITEM_GOLD_NUGGET: i32 = 429;
pub const ITEM_BRICK: i32 = 386;
pub const ITEM_CLAY_BALL: i32 = 387;
pub const ITEM_OAK_CHEST_BOAT: i32 = 653;

pub const ALL_CANONICAL_ITEMS: &[(&str, i32)] = &[
    ("minecraft:stone", ITEM_STONE),
    ("minecraft:grass_block", ITEM_GRASS_BLOCK),
    ("minecraft:dirt", ITEM_DIRT),
    ("minecraft:cobblestone", ITEM_COBBLESTONE),
    ("minecraft:oak_planks", ITEM_OAK_PLANKS),
    ("minecraft:oak_sapling", ITEM_OAK_SAPLING),
    ("minecraft:bedrock", ITEM_BEDROCK),
    ("minecraft:sand", ITEM_SAND),
    ("minecraft:gold_ore", ITEM_GOLD_ORE),
    ("minecraft:iron_ore", ITEM_IRON_ORE),
    ("minecraft:coal_ore", ITEM_COAL_ORE),
    ("minecraft:oak_log", ITEM_OAK_LOG),
    ("minecraft:sponge", ITEM_SPONGE),
    ("minecraft:glass", ITEM_GLASS),
    ("minecraft:lapis_ore", ITEM_LAPIS_ORE),
    ("minecraft:dispenser", ITEM_DISPENSER),
    ("minecraft:sticky_piston", ITEM_STICKY_PISTON),
    ("minecraft:piston", ITEM_PISTON),
    ("minecraft:brown_mushroom", ITEM_BROWN_MUSHROOM),
    ("minecraft:red_mushroom", ITEM_RED_MUSHROOM),
    ("minecraft:iron_block", ITEM_IRON_BLOCK),
    ("minecraft:stone_slab", ITEM_STONE_SLAB),
    ("minecraft:tnt", ITEM_TNT),
    ("minecraft:obsidian", ITEM_OBSIDIAN),
    ("minecraft:bookshelf", ITEM_BOOKSHELF),
    ("minecraft:torch", ITEM_TORCH),
    ("minecraft:lantern", ITEM_LANTERN),
    ("minecraft:oak_stairs", ITEM_OAK_STAIRS),
    ("minecraft:chest", ITEM_CHEST),
    ("minecraft:diamond_ore", ITEM_DIAMOND_ORE),
    ("minecraft:crafting_table", ITEM_CRAFTING_TABLE),
    ("minecraft:furnace", ITEM_FURNACE),
    ("minecraft:rail", ITEM_RAIL),
    ("minecraft:cobblestone_stairs", ITEM_COBBLESTONE_STAIRS),
    ("minecraft:lever", ITEM_LEVER),
    ("minecraft:stone_pressure_plate", ITEM_STONE_PRESSURE_PLATE),
    (
        "minecraft:wooden_pressure_plate",
        ITEM_WOODEN_PRESSURE_PLATE,
    ),
    ("minecraft:redstone_ore", ITEM_REDSTONE_ORE),
    ("minecraft:redstone_torch", ITEM_REDSTONE_TORCH),
    ("minecraft:stone_button", ITEM_STONE_BUTTON),
    ("minecraft:netherrack", ITEM_NETHERRACK),
    ("minecraft:soul_sand", ITEM_SOUL_SAND),
    ("minecraft:trapdoor", ITEM_TRAPDOOR),
    ("minecraft:stone_bricks", ITEM_STONE_BRICKS),
    ("minecraft:stone_brick_stairs", ITEM_STONE_BRICK_STAIRS),
    ("minecraft:mycelium", ITEM_MYCELIUM),
    ("minecraft:end_stone", ITEM_END_STONE),
    ("minecraft:dragon_egg", ITEM_DRAGON_EGG),
    ("minecraft:emerald_ore", ITEM_EMERALD_ORE),
    ("minecraft:ender_chest", ITEM_ENDER_CHEST),
    ("minecraft:wooden_button", ITEM_WOODEN_BUTTON),
    ("minecraft:anvil", ITEM_ANVIL),
    ("minecraft:redstone_block", ITEM_REDSTONE_BLOCK),
    ("minecraft:quartz_ore", ITEM_QUARTZ_ORE),
    ("minecraft:quartz_block", ITEM_QUARTZ_BLOCK),
    ("minecraft:oak_slab", ITEM_OAK_SLAB),
    ("minecraft:acacia_log", ITEM_ACACIA_LOG),
    ("minecraft:prismarine", ITEM_PRISMARINE),
    ("minecraft:packed_ice", ITEM_PACKED_ICE),
    ("minecraft:magma", ITEM_MAGMA),
    ("minecraft:bone_block", ITEM_BONE_BLOCK),
    ("minecraft:podzol", ITEM_PODZOL),
    ("minecraft:observer", ITEM_OBSERVER),
    ("minecraft:creaking_heart", ITEM_CREAKING_HEART),
    ("minecraft:open_eyeblossom", ITEM_OPEN_EYEBLOSSOM),
    ("minecraft:closed_eyeblossom", ITEM_CLOSED_EYEBLOSSOM),
    ("minecraft:resin_clump", ITEM_RESIN_CLUMP),
    ("minecraft:pale_oak_sapling", ITEM_PALE_OAK_SAPLING),
    ("minecraft:pale_oak_leaves", ITEM_PALE_OAK_LEAVES),
    ("minecraft:pale_oak_planks", ITEM_PALE_OAK_PLANKS),
    ("minecraft:pale_oak_log", ITEM_PALE_OAK_LOG),
    ("minecraft:wet_sponge", ITEM_WET_SPONGE),
    ("minecraft:cobblestone_slab", ITEM_COBBLESTONE_SLAB),
    ("minecraft:copper_door", ITEM_COPPER_DOOR),
    ("minecraft:copper_bulb", ITEM_COPPER_BULB),
    ("minecraft:brain_coral", ITEM_BRAIN_CORAL),
    ("minecraft:dark_oak_log", ITEM_DARK_OAK_LOG),
    ("minecraft:jungle_log", ITEM_JUNGLE_LOG),
    ("minecraft:birch_log", ITEM_BIRCH_LOG),
    ("minecraft:spruce_log", ITEM_SPRUCE_LOG),
    ("minecraft:cherry_leaves", ITEM_CHERRY_LEAVES),
    ("minecraft:cherry_sapling", ITEM_CHERRY_SAPLING),
    ("minecraft:cherry_planks", ITEM_CHERRY_PLANKS),
    ("minecraft:cherry_log", ITEM_CHERRY_LOG),
    ("minecraft:mangrove_log", ITEM_MANGROVE_LOG),
    ("minecraft:mangrove_planks", ITEM_MANGROVE_PLANKS),
    ("minecraft:mangrove_leaves", ITEM_MANGROVE_LEAVES),
    ("minecraft:mangrove_propagule", ITEM_MANGROVE_PROPAGULE),
    ("minecraft:sculk_shrieker", ITEM_SCULK_SHRIEKER),
    ("minecraft:sculk_catalyst", ITEM_SCULK_CATALYST),
    ("minecraft:sculk", ITEM_SCULK),
    (
        "minecraft:deepslate_diamond_ore",
        ITEM_DEEPSLATE_DIAMOND_ORE,
    ),
    ("minecraft:deepslate_iron_ore", ITEM_DEEPSLATE_IRON_ORE),
    ("minecraft:deepslate", ITEM_DEEPSLATE),
    ("minecraft:waxed_copper", ITEM_WAXED_COPPER),
    ("minecraft:oxidized_copper", ITEM_OXIDIZED_COPPER),
    ("minecraft:weathered_copper", ITEM_WEATHERED_COPPER),
    ("minecraft:exposed_copper", ITEM_EXPOSED_COPPER),
    ("minecraft:copper_block", ITEM_COPPER_BLOCK),
    ("minecraft:flowering_azalea", ITEM_FLOWERING_AZALEA),
    ("minecraft:azalea", ITEM_AZALEA),
    ("minecraft:moss_block", ITEM_MOSS_BLOCK),
    ("minecraft:heavy_core", ITEM_HEAVY_CORE),
    ("minecraft:lightning_rod", ITEM_LIGHTNING_ROD),
    ("minecraft:copper_ore", ITEM_COPPER_ORE),
    ("minecraft:pointed_dripstone", ITEM_POINTED_DRIPSTONE),
    ("minecraft:sculk_sensor", ITEM_SCULK_SENSOR),
    ("minecraft:crying_obsidian", ITEM_CRYING_OBSIDIAN),
    ("minecraft:nether_gold_ore", ITEM_NETHER_GOLD_ORE),
    ("minecraft:ancient_debris", ITEM_ANCIENT_DEBRIS),
    ("minecraft:bell", ITEM_BELL),
    ("minecraft:loom", ITEM_LOOM),
    ("minecraft:barrel", ITEM_BARREL),
    ("minecraft:smithing_table", ITEM_SMITHING_TABLE),
    ("minecraft:fletching_table", ITEM_FLETCHING_TABLE),
    ("minecraft:cartography_table", ITEM_CARTOGRAPHY_TABLE),
    ("minecraft:smoker", ITEM_SMOKER),
    ("minecraft:stonecutter_block", ITEM_STONECUTTER_BLOCK),
    ("minecraft:blast_furnace", ITEM_BLAST_FURNACE),
    ("minecraft:grindstone", ITEM_GRINDSTONE),
    ("minecraft:lectern", ITEM_LECTERN),
    ("minecraft:conduit", ITEM_CONDUIT),
    ("minecraft:sea_pickle", ITEM_SEA_PICKLE),
    ("minecraft:tube_coral", ITEM_TUBE_CORAL),
    ("minecraft:seagrass", ITEM_SEAGRASS),
    ("minecraft:blue_ice", ITEM_BLUE_ICE),
    ("minecraft:golden_apple", ITEM_GOLDEN_APPLE),
    ("minecraft:bread", ITEM_BREAD),
    ("minecraft:porkchop", ITEM_PORKCHOP),
    ("minecraft:cooked_porkchop", ITEM_COOKED_PORKCHOP),
    ("minecraft:cod", ITEM_COD),
    ("minecraft:salmon", ITEM_SALMON),
    ("minecraft:tropical_fish", ITEM_TROPICAL_FISH),
    ("minecraft:pufferfish", ITEM_PUFFERFISH),
    ("minecraft:cooked_cod", ITEM_COOKED_COD),
    ("minecraft:cooked_salmon", ITEM_COOKED_SALMON),
    ("minecraft:dried_kelp", ITEM_DRIED_KELP),
    ("minecraft:cookie", ITEM_COOKIE),
    ("minecraft:melon_slice", ITEM_MELON_SLICE),
    ("minecraft:beef", ITEM_BEEF),
    ("minecraft:cooked_beef", ITEM_COOKED_BEEF),
    ("minecraft:chicken", ITEM_CHICKEN),
    ("minecraft:cooked_chicken", ITEM_COOKED_CHICKEN),
    ("minecraft:rotten_flesh", ITEM_ROTTEN_FLESH),
    ("minecraft:spider_eye", ITEM_SPIDER_EYE),
    ("minecraft:carrot", ITEM_CARROT),
    ("minecraft:potato", ITEM_POTATO),
    ("minecraft:baked_potato", ITEM_BAKED_POTATO),
    ("minecraft:golden_carrot", ITEM_GOLDEN_CARROT),
    ("minecraft:pumpkin_pie", ITEM_PUMPKIN_PIE),
    ("minecraft:beetroot", ITEM_BEETROOT),
    ("minecraft:sweet_berries", ITEM_SWEET_BERRIES),
    ("minecraft:wheat_seeds", ITEM_WHEAT_SEEDS),
    ("minecraft:pumpkin_seeds", ITEM_PUMPKIN_SEEDS),
    ("minecraft:melon_seeds", ITEM_MELON_SEEDS),
    ("minecraft:nether_wart", ITEM_NETHER_WART),
    ("minecraft:beetroot_seeds", ITEM_BEETROOT_SEEDS),
    ("minecraft:apple", ITEM_APPLE),
    ("minecraft:glow_berries", ITEM_GLOW_BERRIES),
    ("minecraft:mutton", ITEM_MUTTON),
    ("minecraft:cooked_mutton", ITEM_COOKED_MUTTON),
    ("minecraft:iron_shovel", ITEM_IRON_SHOVEL),
    ("minecraft:iron_pickaxe", ITEM_IRON_PICKAXE),
    ("minecraft:iron_axe", ITEM_IRON_AXE),
    ("minecraft:flint_and_steel", ITEM_FLINT_AND_STEEL),
    ("minecraft:bow", ITEM_BOW),
    ("minecraft:arrow", ITEM_ARROW),
    ("minecraft:coal", ITEM_COAL),
    ("minecraft:charcoal", ITEM_CHARCOAL),
    ("minecraft:diamond", ITEM_DIAMOND),
    ("minecraft:iron_ingot", ITEM_IRON_INGOT),
    ("minecraft:gold_ingot", ITEM_GOLD_INGOT),
    ("minecraft:iron_sword", ITEM_IRON_SWORD),
    ("minecraft:wooden_sword", ITEM_WOODEN_SWORD),
    ("minecraft:wooden_shovel", ITEM_WOODEN_SHOVEL),
    ("minecraft:wooden_pickaxe", ITEM_WOODEN_PICKAXE),
    ("minecraft:wooden_axe", ITEM_WOODEN_AXE),
    ("minecraft:stone_sword", ITEM_STONE_SWORD),
    ("minecraft:stone_shovel", ITEM_STONE_SHOVEL),
    ("minecraft:stone_pickaxe", ITEM_STONE_PICKAXE),
    ("minecraft:stone_axe", ITEM_STONE_AXE),
    ("minecraft:diamond_sword", ITEM_DIAMOND_SWORD),
    ("minecraft:diamond_shovel", ITEM_DIAMOND_SHOVEL),
    ("minecraft:diamond_pickaxe", ITEM_DIAMOND_PICKAXE),
    ("minecraft:diamond_axe", ITEM_DIAMOND_AXE),
    ("minecraft:mace", ITEM_MACE),
    ("minecraft:stick", ITEM_STICK),
    ("minecraft:bowl", ITEM_BOWL),
    ("minecraft:golden_sword", ITEM_GOLDEN_SWORD),
    ("minecraft:golden_shovel", ITEM_GOLDEN_SHOVEL),
    ("minecraft:golden_pickaxe", ITEM_GOLDEN_PICKAXE),
    ("minecraft:golden_axe", ITEM_GOLDEN_AXE),
    ("minecraft:string", ITEM_STRING),
    ("minecraft:feather", ITEM_FEATHER),
    ("minecraft:gunpowder", ITEM_GUNPOWDER),
    ("minecraft:wooden_hoe", ITEM_WOODEN_HOE),
    ("minecraft:stone_hoe", ITEM_STONE_HOE),
    ("minecraft:iron_hoe", ITEM_IRON_HOE),
    ("minecraft:diamond_hoe", ITEM_DIAMOND_HOE),
    ("minecraft:golden_hoe", ITEM_GOLDEN_HOE),
    ("minecraft:wheat", ITEM_WHEAT),
    ("minecraft:leather_helmet", ITEM_LEATHER_HELMET),
    ("minecraft:leather_chestplate", ITEM_LEATHER_CHESTPLATE),
    ("minecraft:leather_leggings", ITEM_LEATHER_LEGGINGS),
    ("minecraft:leather_boots", ITEM_LEATHER_BOOTS),
    ("minecraft:chainmail_helmet", ITEM_CHAINMAIL_HELMET),
    ("minecraft:chainmail_chestplate", ITEM_CHAINMAIL_CHESTPLATE),
    ("minecraft:chainmail_leggings", ITEM_CHAINMAIL_LEGGINGS),
    ("minecraft:chainmail_boots", ITEM_CHAINMAIL_BOOTS),
    ("minecraft:iron_helmet", ITEM_IRON_HELMET),
    ("minecraft:iron_chestplate", ITEM_IRON_CHESTPLATE),
    ("minecraft:iron_leggings", ITEM_IRON_LEGGINGS),
    ("minecraft:iron_boots", ITEM_IRON_BOOTS),
    ("minecraft:diamond_helmet", ITEM_DIAMOND_HELMET),
    ("minecraft:diamond_chestplate", ITEM_DIAMOND_CHESTPLATE),
    ("minecraft:diamond_leggings", ITEM_DIAMOND_LEGGINGS),
    ("minecraft:diamond_boots", ITEM_DIAMOND_BOOTS),
    ("minecraft:golden_helmet", ITEM_GOLDEN_HELMET),
    ("minecraft:golden_chestplate", ITEM_GOLDEN_CHESTPLATE),
    ("minecraft:golden_leggings", ITEM_GOLDEN_LEGGINGS),
    ("minecraft:golden_boots", ITEM_GOLDEN_BOOTS),
    ("minecraft:shield", ITEM_SHIELD),
    ("minecraft:wooden_door", ITEM_WOODEN_DOOR),
    ("minecraft:bucket", ITEM_BUCKET),
    ("minecraft:water_bucket", ITEM_WATER_BUCKET),
    ("minecraft:lava_bucket", ITEM_LAVA_BUCKET),
    ("minecraft:saddle", ITEM_SADDLE),
    ("minecraft:redstone", ITEM_REDSTONE),
    ("minecraft:oak_boat", ITEM_OAK_BOAT),
    ("minecraft:leather", ITEM_LEATHER),
    ("minecraft:kelp", ITEM_KELP),
    ("minecraft:paper", ITEM_PAPER),
    ("minecraft:book", ITEM_BOOK),
    ("minecraft:slime_ball", ITEM_SLIME_BALL),
    ("minecraft:compass", ITEM_COMPASS),
    ("minecraft:fishing_rod", ITEM_FISHING_ROD),
    ("minecraft:clock", ITEM_CLOCK),
    ("minecraft:glowstone_dust", ITEM_GLOWSTONE_DUST),
    ("minecraft:bone_meal", ITEM_BONE_MEAL),
    ("minecraft:ink_sac", ITEM_INK_SAC),
    ("minecraft:lapis_lazuli", ITEM_LAPIS_LAZULI),
    ("minecraft:bone", ITEM_BONE),
    ("minecraft:sugar", ITEM_SUGAR),
    ("minecraft:cake", ITEM_CAKE),
    ("minecraft:bed", ITEM_BED),
    ("minecraft:repeater", ITEM_REPEATER),
    ("minecraft:filled_map", ITEM_FILLED_MAP),
    ("minecraft:shears", ITEM_SHEARS),
    ("minecraft:ender_pearl", ITEM_ENDER_PEARL),
    ("minecraft:blaze_rod", ITEM_BLAZE_ROD),
    ("minecraft:ghast_tear", ITEM_GHAST_TEAR),
    ("minecraft:potion", ITEM_POTION),
    ("minecraft:glass_bottle", ITEM_GLASS_BOTTLE),
    ("minecraft:blaze_powder", ITEM_BLAZE_POWDER),
    ("minecraft:magma_cream", ITEM_MAGMA_CREAM),
    ("minecraft:brewing_stand", ITEM_BREWING_STAND),
    ("minecraft:cauldron", ITEM_CAULDRON),
    ("minecraft:ender_eye", ITEM_ENDER_EYE),
    ("minecraft:glistering_melon_slice", ITEM_GLISTERING_MELON),
    ("minecraft:glow_ink_sac", ITEM_GLOW_INK_SAC),
    ("minecraft:copper_ingot", ITEM_COPPER_INGOT),
    ("minecraft:raw_iron", ITEM_RAW_IRON),
    ("minecraft:raw_gold", ITEM_RAW_GOLD),
    ("minecraft:raw_copper", ITEM_RAW_COPPER),
    ("minecraft:experience_bottle", ITEM_EXPERIENCE_BOTTLE),
    ("minecraft:writable_book", ITEM_WRITABLE_BOOK),
    ("minecraft:written_book", ITEM_WRITTEN_BOOK),
    ("minecraft:emerald", ITEM_EMERALD),
    ("minecraft:empty_map", ITEM_EMPTY_MAP),
    ("minecraft:nether_star", ITEM_NETHER_STAR),
    ("minecraft:firework_rocket", ITEM_FIREWORK_ROCKET),
    ("minecraft:enchanted_book", ITEM_ENCHANTED_BOOK),
    ("minecraft:comparator", ITEM_COMPARATOR),
    ("minecraft:quartz", ITEM_QUARTZ),
    ("minecraft:hopper", ITEM_HOPPER),
    ("minecraft:trident", ITEM_TRIDENT),
    ("minecraft:name_tag", ITEM_NAME_TAG),
    ("minecraft:prismarine_crystals", ITEM_PRISMARINE_CRYSTALS),
    ("minecraft:splash_potion", ITEM_SPLASH_POTION),
    ("minecraft:elytra", ITEM_ELYTRA),
    ("minecraft:prismarine_shard", ITEM_PRISMARINE_SHARD),
    ("minecraft:totem_of_undying", ITEM_TOTEM_OF_UNDYING),
    ("minecraft:nautilus_shell", ITEM_NAUTILUS_SHELL),
    ("minecraft:heart_of_the_sea", ITEM_HEART_OF_THE_SEA),
    ("minecraft:phantom_membrane", ITEM_PHANTOM_MEMBRANE),
    ("minecraft:crossbow", ITEM_CROSSBOW),
    ("minecraft:honeycomb", ITEM_HONEYCOMB),
    ("minecraft:ominous_bottle", ITEM_OMINOUS_BOTTLE),
    ("minecraft:netherite_sword", ITEM_NETHERITE_SWORD),
    ("minecraft:netherite_shovel", ITEM_NETHERITE_SHOVEL),
    ("minecraft:netherite_pickaxe", ITEM_NETHERITE_PICKAXE),
    ("minecraft:netherite_axe", ITEM_NETHERITE_AXE),
    ("minecraft:netherite_hoe", ITEM_NETHERITE_HOE),
    ("minecraft:netherite_ingot", ITEM_NETHERITE_INGOT),
    ("minecraft:netherite_helmet", ITEM_NETHERITE_HELMET),
    ("minecraft:netherite_chestplate", ITEM_NETHERITE_CHESTPLATE),
    ("minecraft:netherite_leggings", ITEM_NETHERITE_LEGGINGS),
    ("minecraft:netherite_boots", ITEM_NETHERITE_BOOTS),
    ("minecraft:netherite_scrap", ITEM_NETHERITE_SCRAP),
    ("minecraft:amethyst_shard", ITEM_AMETHYST_SHARD),
    ("minecraft:echo_shard", ITEM_ECHO_SHARD),
    (
        "minecraft:netherite_upgrade_smithing_template",
        ITEM_NETHERITE_UPGRADE_TEMPLATE,
    ),
    ("minecraft:resin_brick", ITEM_RESIN_BRICK),
    ("minecraft:shulker_box", ITEM_SHULKER_BOX),
    ("minecraft:breeze_rod", ITEM_BREEZE_ROD),
    ("minecraft:trial_key", ITEM_TRIAL_KEY),
    ("minecraft:wind_charge", ITEM_WIND_CHARGE),
    ("minecraft:fire_charge", ITEM_FIRE_CHARGE),
    (
        "minecraft:wither_skeleton_skull",
        ITEM_WITHER_SKELETON_SKULL,
    ),
    ("minecraft:shulker_shell", ITEM_SHULKER_SHELL),
    ("minecraft:carrot_on_a_stick", ITEM_CARROT_ON_A_STICK),
    ("minecraft:iron_door", ITEM_IRON_DOOR),
    ("minecraft:daylight_detector", ITEM_DAYLIGHT_DETECTOR),
    ("minecraft:redstone_lamp", ITEM_REDSTONE_LAMP),
    ("minecraft:dropper", ITEM_DROPPER),
    ("minecraft:trapped_chest", ITEM_TRAPPED_CHEST),
    ("minecraft:enchanting_table", ITEM_ENCHANTING_TABLE),
    ("minecraft:end_portal_frame", ITEM_END_PORTAL_FRAME),
    ("minecraft:end_crystal", ITEM_END_CRYSTAL),
    ("minecraft:fermented_spider_eye", ITEM_FERMENTED_SPIDER_EYE),
    ("minecraft:rabbit_foot", ITEM_RABBIT_FOOT),
    ("minecraft:sugar_cane", ITEM_SUGAR_CANE),
    ("minecraft:bamboo", ITEM_BAMBOO),
    ("minecraft:pumpkin", ITEM_PUMPKIN),
    ("minecraft:carved_pumpkin", ITEM_CARVED_PUMPKIN),
    ("minecraft:waterlily", ITEM_WATERLILY),
    ("minecraft:sculk_vein", ITEM_SCULK_VEIN),
    ("minecraft:deepslate_copper_ore", ITEM_DEEPSLATE_COPPER_ORE),
    ("minecraft:deepslate_gold_ore", ITEM_DEEPSLATE_GOLD_ORE),
    (
        "minecraft:deepslate_emerald_ore",
        ITEM_DEEPSLATE_EMERALD_ORE,
    ),
    ("minecraft:deepslate_lapis_ore", ITEM_DEEPSLATE_LAPIS_ORE),
    (
        "minecraft:deepslate_redstone_ore",
        ITEM_DEEPSLATE_REDSTONE_ORE,
    ),
    ("minecraft:deepslate_coal_ore", ITEM_DEEPSLATE_COAL_ORE),
    ("minecraft:mangrove_roots", ITEM_MANGROVE_ROOTS),
    ("minecraft:mud", ITEM_MUD),
    ("minecraft:dripstone_block", ITEM_DRIPSTONE_BLOCK),
    ("minecraft:glow_lichen", ITEM_GLOW_LICHEN),
    ("minecraft:spore_blossom", ITEM_SPORE_BLOSSOM),
    ("minecraft:bubble_coral", ITEM_BUBBLE_CORAL),
    ("minecraft:fire_coral", ITEM_FIRE_CORAL),
    ("minecraft:horn_coral", ITEM_HORN_CORAL),
    ("minecraft:iron_trapdoor", ITEM_IRON_TRAPDOOR),
    ("minecraft:copper_trapdoor", ITEM_COPPER_TRAPDOOR),
    ("minecraft:waxed_copper_bulb", ITEM_WAXED_COPPER_BULB),
    ("minecraft:turtle_helmet", ITEM_TURTLE_HELMET),
    ("minecraft:turtle_scute", ITEM_TURTLE_SCUTE),
    ("minecraft:flint", ITEM_FLINT),
    ("minecraft:iron_nugget", ITEM_IRON_NUGGET),
    ("minecraft:gold_nugget", ITEM_GOLD_NUGGET),
    ("minecraft:brick", ITEM_BRICK),
    ("minecraft:clay_ball", ITEM_CLAY_BALL),
    ("minecraft:oak_chest_boat", ITEM_OAK_CHEST_BOAT),
];

pub fn resolve_item_id(name: &str) -> Option<i32> {
    let trimmed = name.trim().to_ascii_lowercase();
    let normalized = if trimmed.starts_with("minecraft:") {
        trimmed
    } else {
        format!("minecraft:{}", trimmed)
    };
    ALL_CANONICAL_ITEMS
        .iter()
        .find(|&&(k, _)| k == normalized)
        .map(|&(_, id)| id)
}

pub fn item_name(id: i32) -> &'static str {
    ALL_CANONICAL_ITEMS
        .iter()
        .find(|&&(_, nid)| nid == id)
        .map(|&(name, _)| name)
        .unwrap_or("minecraft:unknown")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn canonical_item_ids_have_zero_collisions() {
        let mut seen_ids = HashSet::new();
        let mut seen_names = HashSet::new();
        for &(name, id) in ALL_CANONICAL_ITEMS {
            assert!(
                seen_names.insert(name),
                "nombre de ítem duplicado en item_catalog: {}",
                name
            );
            assert!(
                seen_ids.insert(id),
                "colisión de network_id {} para {}",
                id,
                name
            );
        }
        assert_eq!(
            resolve_item_id("diamond_pickaxe"),
            Some(ITEM_DIAMOND_PICKAXE)
        );
        assert_eq!(resolve_item_id("minecraft:emerald"), Some(ITEM_EMERALD));
    }
}
