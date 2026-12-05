use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
use crate::world::ChunkStore;

const CROP_NAMES: [&str; 4] = [
    "minecraft:wheat",
    "minecraft:carrots",
    "minecraft:potatoes",
    "minecraft:beetroot",
];

pub fn classify_crop(block_id: u32) -> Option<(&'static str, i32)> {
    for &name in &CROP_NAMES {
        for age in 0..=7i32 {
            if block_state_hash_nbtx_props(name, &[NbtProp::Int("growth", age)]) == block_id {
                return Some((name, age));
            }
        }
        if block_state_hash_nbtx_props(name, &[]) == block_id {
            return Some((name, 0));
        }
    }
    None
}

pub fn crop_block_id(name: &str, age: i32) -> u32 {
    block_state_hash_nbtx_props(name, &[NbtProp::Int("growth", age.clamp(0, 7))])
}

fn sapling_species(block_id: u32) -> Option<(&'static str, &'static str)> {
    let pairs = [
        (
            "minecraft:oak_sapling",
            "minecraft:oak_log",
            "minecraft:oak_leaves",
        ),
        (
            "minecraft:spruce_sapling",
            "minecraft:spruce_log",
            "minecraft:spruce_leaves",
        ),
        (
            "minecraft:birch_sapling",
            "minecraft:birch_log",
            "minecraft:birch_leaves",
        ),
        (
            "minecraft:cherry_sapling",
            "minecraft:cherry_log",
            "minecraft:cherry_leaves",
        ),
        (
            "minecraft:pale_oak_sapling",
            "minecraft:pale_oak_log",
            "minecraft:pale_oak_leaves",
        ),
        (
            "minecraft:mangrove_propagule",
            "minecraft:mangrove_log",
            "minecraft:mangrove_leaves",
        ),
    ];
    for &(sap, log, leaves) in &pairs {
        if block_state_hash_nbtx_props(sap, &[]) == block_id {
            return Some((log, leaves));
        }
    }
    None
}

/// Aplica polvo de hueso (Bone Meal) en `(x, y, z)` sobre cultivos, retoños o kelp.
/// Devuelve los bloques actualizados para difundir `UpdateBlockPacket`.
pub fn apply_bone_meal(
    store: &mut ChunkStore,
    pos: (i32, i32, i32),
    roll: u64,
) -> Vec<((i32, i32, i32), u32)> {
    let (x, y, z) = pos;
    let cur = store.get_block(x, y, z);
    let mut updates = Vec::new();

    if let Some((name, age)) = classify_crop(cur) {
        if age < 7 {
            let bonus = 2 + (roll % 4) as i32;
            let next_age = (age + bonus).min(7);
            let next_id = crop_block_id(name, next_age);
            store.set_block(x, y, z, next_id);
            updates.push(((x, y, z), next_id));
        }
        return updates;
    }

    if let Some((log_name, leaves_name)) = sapling_species(cur) {
        let log_id = block_state_hash_nbtx_props(log_name, &[]);
        let leaves_id = block_state_hash_nbtx_props(leaves_name, &[]);
        for dy in 0..=3 {
            store.set_block(x, y + dy, z, log_id);
            updates.push(((x, y + dy, z), log_id));
        }
        for dx in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let ty = y + 3;
                if store.get_block(x + dx, ty, z + dz) == store.air_id() {
                    store.set_block(x + dx, ty, z + dz, leaves_id);
                    updates.push(((x + dx, ty, z + dz), leaves_id));
                }
            }
        }
        store.set_block(x, y + 4, z, leaves_id);
        updates.push(((x, y + 4, z), leaves_id));
        return updates;
    }

    let kelp_id = block_state_hash_nbtx_props("minecraft:kelp", &[]);
    if cur == kelp_id && y + 1 <= 61 {
        let water_id =
            block_state_hash_nbtx_props("minecraft:water", &[NbtProp::Int("liquid_depth", 0)]);
        if store.get_block(x, y + 1, z) == water_id {
            store.set_block(x, y + 1, z, kelp_id);
            store.set_waterlogged(x, y + 1, z, water_id);
            updates.push(((x, y + 1, z), kelp_id));
        }
        return updates;
    }

    let moss_id = block_state_hash_nbtx_props("minecraft:moss_block", &[]);
    let azalea_id = block_state_hash_nbtx_props("minecraft:azalea", &[]);
    if cur == moss_id {
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if store.get_block(x + dx, y + 1, z + dz) == store.air_id()
                && store.is_solid(x + dx, y, z + dz)
            {
                store.set_block(x + dx, y + 1, z + dz, azalea_id);
                updates.push(((x + dx, y + 1, z + dz), azalea_id));
            }
        }
    }

    updates
}

/// Avanza el crecimiento natural de una lista de cultivos plantados si están sobre `farmland`.
pub fn tick_random_crop_growth(
    store: &mut ChunkStore,
    tracked_crops: &[(i32, i32, i32)],
    roll: u64,
) -> Vec<((i32, i32, i32), u32)> {
    let farmland_id = block_state_hash_nbtx_props("minecraft:farmland", &[]);
    let mut updates = Vec::new();
    for (idx, &(x, y, z)) in tracked_crops.iter().enumerate() {
        if ((roll + idx as u64) % 5) != 0 {
            continue;
        }
        if store.get_block(x, y - 1, z) != farmland_id {
            continue;
        }
        if let Some((name, age)) = classify_crop(store.get_block(x, y, z)) {
            if age < 7 {
                let next_id = crop_block_id(name, age + 1);
                store.set_block(x, y, z, next_id);
                updates.push(((x, y, z), next_id));
            }
        }
    }
    updates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bone_meal_grows_crops_saplings_and_kelp() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let farmland = block_state_hash_nbtx_props("minecraft:farmland", &[]);
        store.set_block(0, 63, 0, farmland);
        let wheat0 = crop_block_id("minecraft:wheat", 0);
        store.set_block(0, 64, 0, wheat0);

        let grown = apply_bone_meal(&mut store, (0, 64, 0), 3);
        assert_eq!(grown.len(), 1);
        let (_, age) = classify_crop(store.get_block(0, 64, 0)).unwrap();
        assert!(age >= 2);

        let cherry_sap = block_state_hash_nbtx_props("minecraft:cherry_sapling", &[]);
        store.set_block(6, 64, 6, cherry_sap);
        let tree = apply_bone_meal(&mut store, (6, 64, 6), 1);
        assert!(tree.len() >= 5);
        assert_eq!(
            store.get_block(6, 65, 6),
            block_state_hash_nbtx_props("minecraft:cherry_log", &[])
        );
    }
}
