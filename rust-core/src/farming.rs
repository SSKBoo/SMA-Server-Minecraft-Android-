use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
use crate::world::ChunkStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CropKind {
    Wheat,
    Carrots,
    Potatoes,
    Beetroot,
    MelonStem,
    PumpkinStem,
    SugarCane,
    Cactus,
    Sapling,
    Kelp,
}

impl CropKind {
    pub fn block_name(self) -> &'static str {
        match self {
            Self::Wheat => "minecraft:wheat",
            Self::Carrots => "minecraft:carrots",
            Self::Potatoes => "minecraft:potatoes",
            Self::Beetroot => "minecraft:beetroot",
            Self::MelonStem => "minecraft:melon_stem",
            Self::PumpkinStem => "minecraft:pumpkin_stem",
            Self::SugarCane => "minecraft:reeds",
            Self::Cactus => "minecraft:cactus",
            Self::Sapling => "minecraft:oak_sapling",
            Self::Kelp => "minecraft:kelp",
        }
    }

    pub fn max_age(self) -> i32 {
        match self {
            Self::Wheat | Self::Carrots | Self::Potatoes | Self::MelonStem | Self::PumpkinStem => 7,
            Self::Beetroot => 3,
            Self::SugarCane | Self::Cactus | Self::Sapling | Self::Kelp => 0,
        }
    }
}

fn crop_state_id(kind: CropKind, age: i32) -> u32 {
    match kind {
        CropKind::Wheat | CropKind::Carrots | CropKind::Potatoes | CropKind::Beetroot => {
            block_state_hash_nbtx_props(
                kind.block_name(),
                &[NbtProp::Int("growth", age.clamp(0, kind.max_age()))],
            )
        }
        _ => block_state_hash_nbtx_props(kind.block_name(), &[]),
    }
}

fn current_crop_age(store: &ChunkStore, pos: (i32, i32, i32), kind: CropKind) -> Option<i32> {
    let cur = store.get_block(pos.0, pos.1, pos.2);
    (0..=kind.max_age()).find(|&age| cur == crop_state_id(kind, age))
}

fn grow_vertical_plant(
    store: &mut ChunkStore,
    pos: (i32, i32, i32),
    kind: CropKind,
    max_height: i32,
    max_y: i32,
) -> Option<(i32, i32, i32, u32)> {
    let plant_id = crop_state_id(kind, 0);
    if store.get_block(pos.0, pos.1, pos.2) != plant_id {
        return None;
    }
    let mut base_y = pos.1;
    while base_y > -64 && store.get_block(pos.0, base_y - 1, pos.2) == plant_id {
        base_y -= 1;
    }
    let mut top_y = pos.1;
    while top_y < max_y && store.get_block(pos.0, top_y + 1, pos.2) == plant_id {
        top_y += 1;
    }
    let height = top_y - base_y + 1;
    if height >= max_height || top_y >= max_y {
        return None;
    }
    let next_y = top_y + 1;
    let can_grow = match kind {
        CropKind::Kelp => {
            let water_id =
                block_state_hash_nbtx_props("minecraft:water", &[NbtProp::Int("liquid_depth", 0)]);
            next_y < 61 && store.get_block(pos.0, next_y, pos.2) == water_id
        }
        _ => store.get_block(pos.0, next_y, pos.2) == store.air_id(),
    };
    if can_grow {
        store.set_block(pos.0, next_y, pos.2, plant_id);
        return Some((pos.0, next_y, pos.2, plant_id));
    }
    None
}

fn grow_sapling_tree(store: &mut ChunkStore, pos: (i32, i32, i32)) -> bool {
    let sapling_id = crop_state_id(CropKind::Sapling, 0);
    if store.get_block(pos.0, pos.1, pos.2) != sapling_id {
        return false;
    }
    let log_id = block_state_hash_nbtx_props("minecraft:oak_log", &[]);
    let leaves_id = block_state_hash_nbtx_props("minecraft:oak_leaves", &[]);
    for dy in 0..4 {
        store.set_block(pos.0, pos.1 + dy, pos.2, log_id);
    }
    for dx in -1..=1 {
        for dz in -1..=1 {
            if dx != 0 || dz != 0 {
                store.set_block(pos.0 + dx, pos.1 + 3, pos.2 + dz, leaves_id);
            }
        }
    }
    store.set_block(pos.0, pos.1 + 4, pos.2, leaves_id);
    true
}

/// Aplica polvo de hueso (`bone_meal`) sobre un cultivo, caña, cactus, retoño o kelp.
pub fn apply_bone_meal(
    store: &mut ChunkStore,
    pos: (i32, i32, i32),
    kind: CropKind,
    rng_step: u32,
) -> bool {
    match kind {
        CropKind::Wheat | CropKind::Carrots | CropKind::Potatoes | CropKind::Beetroot => {
            let Some(age) = current_crop_age(store, pos, kind) else {
                return false;
            };
            if age >= kind.max_age() {
                return false;
            }
            let inc = 2 + (rng_step % 4) as i32;
            let next_age = (age + inc).min(kind.max_age());
            store.set_block(pos.0, pos.1, pos.2, crop_state_id(kind, next_age));
            true
        }
        CropKind::MelonStem | CropKind::PumpkinStem => {
            let fruit_name = if kind == CropKind::MelonStem {
                "minecraft:melon_block"
            } else {
                "minecraft:pumpkin"
            };
            let fruit_id = block_state_hash_nbtx_props(fruit_name, &[]);
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let fx = pos.0 + dx;
                let fz = pos.2 + dz;
                if store.get_block(fx, pos.1, fz) == store.air_id()
                    && store.is_solid(fx, pos.1 - 1, fz)
                {
                    store.set_block(fx, pos.1, fz, fruit_id);
                    return true;
                }
            }
            false
        }
        CropKind::SugarCane | CropKind::Cactus => {
            grow_vertical_plant(store, pos, kind, 3, 318).is_some()
        }
        CropKind::Kelp => grow_vertical_plant(store, pos, kind, 16, 60).is_some(),
        CropKind::Sapling => grow_sapling_tree(store, pos),
    }
}

/// Avanza el crecimiento aleatorio por tick para cultivos rastreados.
pub fn tick_random_crop_growth(
    store: &mut ChunkStore,
    tracked: &[(i32, i32, i32, CropKind)],
    tick: u64,
) -> Vec<(i32, i32, i32, u32)> {
    let mut updates = Vec::new();
    for (idx, &(x, y, z, kind)) in tracked.iter().enumerate() {
        let phase = tick.wrapping_add((idx as u64).wrapping_mul(17));
        if !phase.is_multiple_of(40) {
            continue;
        }
        match kind {
            CropKind::Wheat | CropKind::Carrots | CropKind::Potatoes | CropKind::Beetroot => {
                if let Some(age) = current_crop_age(store, (x, y, z), kind) {
                    if age < kind.max_age() {
                        let next_id = crop_state_id(kind, age + 1);
                        store.set_block(x, y, z, next_id);
                        updates.push((x, y, z, next_id));
                    }
                }
            }
            CropKind::SugarCane | CropKind::Cactus => {
                if let Some(u) = grow_vertical_plant(store, (x, y, z), kind, 3, 318) {
                    updates.push(u);
                }
            }
            CropKind::Kelp => {
                if let Some(u) = grow_vertical_plant(store, (x, y, z), kind, 16, 60) {
                    updates.push(u);
                }
            }
            CropKind::Sapling => {
                if grow_sapling_tree(store, (x, y, z)) {
                    updates.push((x, y, z, store.get_block(x, y, z)));
                }
            }
            CropKind::MelonStem | CropKind::PumpkinStem => {
                if apply_bone_meal(store, (x, y, z), kind, 1) {
                    updates.push((x, y, z, store.get_block(x, y, z)));
                }
            }
        }
    }
    updates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bone_meal_and_random_crop_growth_work_for_crops_saplings_and_kelp() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let wheat0 = crop_state_id(CropKind::Wheat, 0);
        store.set_block(0, 64, 0, wheat0);
        assert!(apply_bone_meal(&mut store, (0, 64, 0), CropKind::Wheat, 2));
        assert_ne!(store.get_block(0, 64, 0), wheat0);

        let sapling = crop_state_id(CropKind::Sapling, 0);
        store.set_block(5, 64, 5, sapling);
        assert!(apply_bone_meal(
            &mut store,
            (5, 64, 5),
            CropKind::Sapling,
            0
        ));
        assert_eq!(
            store.get_block(5, 64, 5),
            block_state_hash_nbtx_props("minecraft:oak_log", &[])
        );

        let water =
            block_state_hash_nbtx_props("minecraft:water", &[NbtProp::Int("liquid_depth", 0)]);
        let kelp = crop_state_id(CropKind::Kelp, 0);
        store.set_block(10, 58, 10, kelp);
        store.set_block(10, 59, 10, water);
        assert!(apply_bone_meal(&mut store, (10, 58, 10), CropKind::Kelp, 0));
        assert_eq!(store.get_block(10, 59, 10), kelp);
    }
}
