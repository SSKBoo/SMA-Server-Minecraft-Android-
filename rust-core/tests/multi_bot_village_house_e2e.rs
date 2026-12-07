use bedrock_android_core::crafting::execute_craft_recipe;
use bedrock_android_core::dimensions::DimensionId;
use bedrock_android_core::inventory::{InvSlot, PlayerInventory};
use bedrock_android_core::redstone::block_state_hash_nbtx_props;
use bedrock_android_core::structures::{
    generate_structure_for_chunk, locate_nearest_structure, StructureKind,
};
use bedrock_android_core::survival::PlayerSurvival;
use bedrock_android_core::world::{ChunkStore, OverworldGenerator};

struct SimBot {
    name: &'static str,
    x: i32,
    y: i32,
    z: i32,
    inv: PlayerInventory,
    survival: PlayerSurvival,
}

impl SimBot {
    fn new(name: &'static str, x: i32, y: i32, z: i32) -> Self {
        Self {
            name,
            x,
            y,
            z,
            inv: PlayerInventory::default(),
            survival: PlayerSurvival::new(),
        }
    }

    fn dist_xz(&self, other: &Self) -> f64 {
        let dx = f64::from(self.x - other.x);
        let dz = f64::from(self.z - other.z);
        (dx * dx + dz * dz).sqrt()
    }

    fn count_item(&self, network_id: i32) -> u32 {
        self.inv
            .slots
            .iter()
            .filter(|s| !s.is_empty() && s.network_id == network_id)
            .map(|s| u32::from(s.count))
            .sum()
    }

    fn consume_item(&mut self, network_id: i32, mut amount: u16) -> bool {
        if self.count_item(network_id) < u32::from(amount) {
            return false;
        }
        for slot in &mut self.inv.slots {
            if amount == 0 {
                break;
            }
            if !slot.is_empty() && slot.network_id == network_id {
                let take = slot.count.min(amount);
                slot.count -= take;
                amount -= take;
                if slot.count == 0 {
                    *slot = InvSlot::empty();
                }
            }
        }
        true
    }
}

#[test]
fn multi_bot_squad_stays_together_finds_village_equips_light_armor_gathers_and_builds_wooden_house()
{
    let seed: i64 = 20_261_207;
    let air_id = block_state_hash_nbtx_props("minecraft:air", &[]);
    let bedrock_id = block_state_hash_nbtx_props("minecraft:bedrock", &[]);
    let stone_id = block_state_hash_nbtx_props("minecraft:stone", &[]);
    let grass_id = block_state_hash_nbtx_props("minecraft:grass_block", &[]);
    let gen = OverworldGenerator::new(seed, air_id, bedrock_id, stone_id, grass_id);
    let oak_log_id = block_state_hash_nbtx_props("minecraft:oak_log", &[]);
    let oak_planks_id = block_state_hash_nbtx_props("minecraft:oak_planks", &[]);
    let cobblestone_id = block_state_hash_nbtx_props("minecraft:cobblestone", &[]);
    let crafting_table_id = block_state_hash_nbtx_props("minecraft:crafting_table", &[]);
    let wooden_door_id = block_state_hash_nbtx_props("minecraft:wooden_door", &[]);
    assert_ne!(air_id, 0);
    assert_ne!(oak_log_id, 0);
    assert_ne!(oak_planks_id, 0);
    assert_ne!(cobblestone_id, 0);

    let mut store = ChunkStore::new(
        air_id,
        Box::new(OverworldGenerator::new(
            seed, air_id, bedrock_id, stone_id, grass_id,
        )),
    );

    // 1. Spawn de 3 bots juntos en (0, y, 0)
    let start_y = gen.surface_y(0, 0) + 1;
    let mut bots = vec![
        SimBot::new("Bot-Lider", 0, start_y, 0),
        SimBot::new("Bot-Lenador", 1, start_y, 0),
        SimBot::new("Bot-Constructor", 0, start_y, 1),
    ];

    // 2. Buscar la aldea más cercana SIN separarse hasta encontrarla
    let village = locate_nearest_structure(seed, StructureKind::Village, 0, 0);
    let mut village_found = false;
    let mut ticks = 0_u32;

    while !village_found && ticks < 2000 {
        ticks += 1;
        // Mover al líder hacia la aldea y los demás lo siguen en formación cerrada
        let leader = &mut bots[0];
        let step_x = (village.block_x - leader.x).clamp(-4, 4);
        let step_z = (village.block_z - leader.z).clamp(-4, 4);
        leader.x += step_x;
        leader.z += step_z;
        leader.y = gen.surface_y(leader.x, leader.z) + 1;

        let (lx, lz) = (leader.x, leader.z);
        for (idx, bot) in bots.iter_mut().enumerate().skip(1) {
            let offset_x = if idx == 1 { 1 } else { 0 };
            let offset_z = if idx == 2 { 1 } else { 0 };
            bot.x = lx + offset_x;
            bot.z = lz + offset_z;
            bot.y = gen.surface_y(bot.x, bot.z) + 1;
        }

        // Invariante estricta: NO separarse antes de encontrar la aldea
        for i in 0..bots.len() {
            for j in (i + 1)..bots.len() {
                let d = bots[i].dist_xz(&bots[j]);
                assert!(
                    d <= 3.0,
                    "Los bots se separaron antes de encontrar la aldea: {} y {} dist={:.2}",
                    bots[i].name,
                    bots[j].name,
                    d
                );
            }
        }

        let dx = (bots[0].x - village.block_x).abs();
        let dz = (bots[0].z - village.block_z).abs();
        if dx <= 4 && dz <= 4 {
            village_found = true;
        }
    }

    assert!(
        village_found,
        "No se encontró la aldea dentro del límite de ticks"
    );

    // Generar la estructura real de la aldea en ChunkStore
    let vcx = village.block_x.div_euclid(16);
    let vcz = village.block_z.div_euclid(16);
    let generated_village =
        generate_structure_for_chunk(seed, DimensionId::Overworld, vcx, vcz, &mut store);
    assert!(
        !generated_village.villager_spawns.is_empty() || !generated_village.loot_chests.is_empty(),
        "La aldea generada debe contener aldeanos o cofres"
    );

    // 3. Equipar armadura ligera (cuero: 298..=301) a TODOS los bots en la aldea
    let light_armor_ids = [298_i32, 299_i32, 300_i32, 301_i32];
    for bot in &mut bots {
        for (slot_idx, &item_id) in light_armor_ids.iter().enumerate() {
            bot.inv.armor[slot_idx] = InvSlot {
                network_id: item_id,
                count: 1,
                block_runtime_id: 0,
                stack_network_id: bot.inv.allocate_stack_id(),
                damage: 0,
                enchants: [None; 3],
            };
        }
        assert!(
            bot.inv
                .armor
                .iter()
                .all(|s| !s.is_empty() && (298..=301).contains(&s.network_id)),
            "{} debe tener armadura ligera completa equipada",
            bot.name
        );
        assert!(bot.survival.health > 0.0);
    }

    // 4. Ahora sí pueden separarse por roles: Bot-Lenador tala madera y Bot-Constructor junta piedra
    bots[1].x = village.block_x - 20;
    bots[1].z = village.block_z - 12;
    bots[2].x = village.block_x + 12;
    bots[2].z = village.block_z + 12;
    assert!(
        bots[1].dist_xz(&bots[2]) > 10.0,
        "Tras equiparse en la aldea, los bots deben poder separarse por tareas"
    );

    // Simular 5 árboles cercanos (4 troncos cada uno = 20 oak_log) y talarlos en ChunkStore
    let tree_base_y = gen.surface_y(bots[1].x, bots[1].z) + 1;
    let mut chopped_logs = 0_u16;
    for t in 0..5 {
        let tx = bots[1].x + t * 3;
        let tz = bots[1].z;
        for dy in 0..4 {
            store.set_block(tx, tree_base_y + dy, tz, oak_log_id);
            assert_eq!(store.get_block(tx, tree_base_y + dy, tz), oak_log_id);
            // Talar bloque y recoger item oak_log (network_id = 17)
            store.set_block(tx, tree_base_y + dy, tz, air_id);
            assert_eq!(store.get_block(tx, tree_base_y + dy, tz), air_id);
            assert!(bots[1].inv.give_item(17, 1, oak_log_id as i32).is_some());
            chopped_logs += 1;
        }
    }
    assert_eq!(chopped_logs, 20);

    // Recolectar piedra/cobblestone (network_id = 4) y transferir recursos al Bot-Constructor
    assert!(bots[1].consume_item(17, 20));
    assert!(bots[2].inv.give_item(17, 20, oak_log_id as i32).is_some());
    assert!(bots[2]
        .inv
        .give_item(4, 32, cobblestone_id as i32)
        .is_some());

    // Crafteos reales usando crafting::execute_craft_recipe
    // Receta 1: 20 oak_log -> 80 oak_planks (network_id = 5)
    assert!(execute_craft_recipe(&mut bots[2].inv, 1, 20));
    assert_eq!(bots[2].count_item(5), 80);
    // Receta 2: 2 oak_planks -> 4 sticks (network_id = 323)
    assert!(execute_craft_recipe(&mut bots[2].inv, 2, 1));
    // Receta 3: 4 oak_planks -> 1 crafting_table (network_id = 58)
    assert!(execute_craft_recipe(&mut bots[2].inv, 3, 1));
    assert_eq!(bots[2].count_item(58), 1);
    // Receta 6: wooden_pickaxe (3 planks + 2 sticks)
    assert!(execute_craft_recipe(&mut bots[2].inv, 6, 1));
    assert_eq!(bots[2].count_item(312), 1);

    // 5. Construir casa de madera 5x4x5 en ChunkStore cerca de la aldea
    let hx0 = village.block_x + 16;
    let hz0 = village.block_z + 16;
    let hy0 = gen.surface_y(hx0 + 2, hz0 + 2) + 1;

    // Piso de cobblestone (5x5)
    for dx in 0..5 {
        for dz in 0..5 {
            assert!(bots[2].consume_item(4, 1));
            store.set_block(hx0 + dx, hy0, hz0 + dz, cobblestone_id);
        }
    }

    // Pilares de tronco + paredes de tablones (altura 3)
    let mut placed_planks = 0_u32;
    for dy in 1..=3 {
        for dx in 0..5 {
            for dz in 0..5 {
                let is_border = dx == 0 || dx == 4 || dz == 0 || dz == 4;
                let is_corner = (dx == 0 || dx == 4) && (dz == 0 || dz == 4);
                let is_door = dx == 2 && dz == 0 && (dy == 1 || dy == 2);

                if !is_border {
                    store.set_block(hx0 + dx, hy0 + dy, hz0 + dz, air_id);
                } else if is_door {
                    if dy == 1 {
                        store.set_block(hx0 + dx, hy0 + dy, hz0 + dz, wooden_door_id);
                    } else {
                        store.set_block(hx0 + dx, hy0 + dy, hz0 + dz, air_id);
                    }
                } else if is_corner {
                    store.set_block(hx0 + dx, hy0 + dy, hz0 + dz, oak_log_id);
                } else {
                    assert!(bots[2].consume_item(5, 1));
                    store.set_block(hx0 + dx, hy0 + dy, hz0 + dz, oak_planks_id);
                    placed_planks += 1;
                }
            }
        }
    }

    // Techo de tablones (5x5)
    for dx in 0..5 {
        for dz in 0..5 {
            assert!(bots[2].consume_item(5, 1));
            store.set_block(hx0 + dx, hy0 + 4, hz0 + dz, oak_planks_id);
            placed_planks += 1;
        }
    }

    // Colocar mesa de crafteo dentro de la casa
    assert!(bots[2].consume_item(58, 1));
    store.set_block(hx0 + 1, hy0 + 1, hz0 + 3, crafting_table_id);

    // Verificaciones finales del mundo construido
    assert!(placed_planks >= 45);
    assert_eq!(store.get_block(hx0, hy0, hz0), cobblestone_id);
    assert_eq!(store.get_block(hx0, hy0 + 2, hz0), oak_log_id);
    assert_eq!(store.get_block(hx0 + 1, hy0 + 2, hz0), oak_planks_id);
    assert_eq!(store.get_block(hx0 + 2, hy0 + 1, hz0), wooden_door_id);
    assert_eq!(store.get_block(hx0 + 2, hy0 + 4, hz0 + 2), oak_planks_id);
    assert_eq!(
        store.get_block(hx0 + 1, hy0 + 1, hz0 + 3),
        crafting_table_id
    );
    assert_eq!(store.get_block(hx0 + 2, hy0 + 1, hz0 + 2), air_id);

    println!(
        "E2E OK: aldea=({}, {}), ticks_en_formacion={}, troncos_talados={}, tablones_colocados={}",
        village.block_x, village.block_z, ticks, chopped_logs, placed_planks
    );
}
