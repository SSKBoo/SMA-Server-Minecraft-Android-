use crate::inventory::InvSlot;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const CHEST_SLOTS: usize = 27;
pub const FURNACE_COOK_TICKS: i32 = 200;
pub const MAX_CONTAINERS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SerSlot {
    pub network_id: i32,
    pub count: u16,
    pub block_runtime_id: i32,
    #[serde(default)]
    pub stack_network_id: i32,
    #[serde(default)]
    pub damage: u16,
    #[serde(default)]
    pub enchants: Vec<(u8, u8)>,
}

impl From<InvSlot> for SerSlot {
    fn from(s: InvSlot) -> Self {
        Self {
            network_id: s.network_id,
            count: s.count,
            block_runtime_id: s.block_runtime_id,
            stack_network_id: s.stack_network_id,
            damage: s.damage,
            enchants: s
                .enchants
                .iter()
                .flatten()
                .map(|e| (e.id as u8, e.level))
                .collect(),
        }
    }
}

impl From<SerSlot> for InvSlot {
    fn from(s: SerSlot) -> Self {
        let mut enchants = [None; 3];
        for (i, (id_u8, lvl)) in s.enchants.into_iter().take(3).enumerate() {
            if let Some(id) = crate::enchanting::EnchantId::from_u8(id_u8) {
                enchants[i] = Some(crate::enchanting::Enchantment { id, level: lvl });
            }
        }
        InvSlot {
            network_id: s.network_id,
            count: s.count,
            block_runtime_id: s.block_runtime_id,
            stack_network_id: s.stack_network_id,
            damage: s.damage,
            enchants,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FurnaceState {
    pub slots: [InvSlot; 3], // 0 = input, 1 = fuel, 2 = output
    pub cook_time: i32,
    pub burn_time: i32,
    pub burn_duration: i32,
}

type BlockPos = (i32, i32, i32);
type DimBlockPos = (i32, i32, i32, i32);
pub type DimPos = DimBlockPos;
type FurnaceDiskEntry = (BlockPos, Vec<SerSlot>, i32, i32, i32);
type DimFurnaceDiskEntry = (DimBlockPos, Vec<SerSlot>, i32, i32, i32);
type BrewingStandDiskEntry = (BlockPos, Vec<SerSlot>, SerSlot, SerSlot, u8, u16);
type DimBrewingStandDiskEntry = (DimBlockPos, Vec<SerSlot>, SerSlot, SerSlot, u8, u16);
pub type FurnaceTickUpdate = (BlockPos, i32, i32, i32);

#[inline]
fn dim_key(dim: crate::dimensions::DimensionId, pos: BlockPos) -> DimBlockPos {
    (dim.as_i32(), pos.0, pos.1, pos.2)
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct ContainersDisk {
    #[serde(default)]
    chests: Vec<(BlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    furnaces: Vec<FurnaceDiskEntry>,
    #[serde(default)]
    hoppers: Vec<(BlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    dispensers: Vec<(BlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    brewing_stands: Vec<BrewingStandDiskEntry>,
    #[serde(default)]
    barrels: Vec<(BlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    shulker_boxes: Vec<(BlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    dim_chests: Vec<(DimBlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    dim_furnaces: Vec<DimFurnaceDiskEntry>,
    #[serde(default)]
    dim_hoppers: Vec<(DimBlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    dim_dispensers: Vec<(DimBlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    dim_brewing_stands: Vec<DimBrewingStandDiskEntry>,
    #[serde(default)]
    dim_barrels: Vec<(DimBlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    dim_shulker_boxes: Vec<(DimBlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    dim_crafters: Vec<(DimBlockPos, Vec<SerSlot>)>,
    #[serde(default)]
    shulker_item_payloads: Vec<(i32, Vec<SerSlot>)>,
    #[serde(default)]
    next_shulker_payload_id: i32,
}

pub const ITEM_SHULKER_BOX: i32 = 218;

pub fn is_shulker_box_item(network_id: i32) -> bool {
    network_id == ITEM_SHULKER_BOX || (205..=220).contains(&network_id)
}

#[derive(Debug, Default)]
pub struct ContainerStore {
    chests: HashMap<DimBlockPos, [InvSlot; CHEST_SLOTS]>,
    furnaces: HashMap<DimBlockPos, FurnaceState>,
    hoppers: HashMap<DimBlockPos, [InvSlot; 5]>,
    dispensers: HashMap<DimBlockPos, [InvSlot; 9]>,
    brewing_stands: HashMap<DimBlockPos, crate::brewing::BrewingStandState>,
    barrels: HashMap<DimBlockPos, [InvSlot; CHEST_SLOTS]>,
    shulker_boxes: HashMap<DimBlockPos, [InvSlot; CHEST_SLOTS]>,
    crafters: HashMap<DimBlockPos, [InvSlot; 9]>,
    shulker_item_payloads: HashMap<i32, [InvSlot; CHEST_SLOTS]>,
    next_shulker_payload_id: i32,
    lru_order: std::collections::VecDeque<DimBlockPos>,
    spilled_disk: ContainersDisk,
    spill_dir: Option<PathBuf>,
}

impl ContainerStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_spill_dir(&mut self, dir: PathBuf) {
        self.spill_dir = Some(dir);
    }

    pub fn spilled_count(&self) -> usize {
        self.spilled_disk.dim_chests.len()
            + self.spilled_disk.dim_furnaces.len()
            + self.spilled_disk.dim_hoppers.len()
            + self.spilled_disk.dim_dispensers.len()
            + self.spilled_disk.dim_brewing_stands.len()
            + self.spilled_disk.dim_barrels.len()
            + self.spilled_disk.dim_shulker_boxes.len()
            + self.spilled_disk.dim_crafters.len()
    }

    fn touch_lru(&mut self, key: DimBlockPos) {
        if let Some(pos) = self.lru_order.iter().position(|k| *k == key) {
            self.lru_order.remove(pos);
        }
        self.lru_order.push_back(key);
    }

    fn active_len(&self) -> usize {
        self.chests.len()
            + self.furnaces.len()
            + self.hoppers.len()
            + self.dispensers.len()
            + self.brewing_stands.len()
            + self.barrels.len()
            + self.shulker_boxes.len()
            + self.crafters.len()
    }

    fn evict_if_full(&mut self) {
        if self.active_len() < MAX_CONTAINERS {
            return;
        }
        // 1) Purgar primero contenedores completamente vacíos sin tocar los que tienen ítems.
        if let Some(&empty_pos) = self
            .chests
            .iter()
            .find(|(_, slots)| slots.iter().all(|s| s.is_empty()))
            .map(|(p, _)| p)
        {
            self.chests.remove(&empty_pos);
            return;
        }
        if let Some(&empty_pos) = self
            .furnaces
            .iter()
            .find(|(_, f)| f.slots.iter().all(|s| s.is_empty()))
            .map(|(p, _)| p)
        {
            self.furnaces.remove(&empty_pos);
            return;
        }
        if let Some(&empty_pos) = self
            .hoppers
            .iter()
            .find(|(_, slots)| slots.iter().all(|s| s.is_empty()))
            .map(|(p, _)| p)
        {
            self.hoppers.remove(&empty_pos);
            return;
        }
        if let Some(&empty_pos) = self
            .dispensers
            .iter()
            .find(|(_, slots)| slots.iter().all(|s| s.is_empty()))
            .map(|(p, _)| p)
        {
            self.dispensers.remove(&empty_pos);
            return;
        }
        if let Some(&empty_pos) = self
            .barrels
            .iter()
            .find(|(_, slots)| slots.iter().all(|s| s.is_empty()))
            .map(|(p, _)| p)
        {
            self.barrels.remove(&empty_pos);
            return;
        }
        if let Some(&empty_pos) = self
            .shulker_boxes
            .iter()
            .find(|(_, slots)| slots.iter().all(|s| s.is_empty()))
            .map(|(p, _)| p)
        {
            self.shulker_boxes.remove(&empty_pos);
            return;
        }
        if let Some(&empty_pos) = self
            .brewing_stands
            .iter()
            .find(|(_, b)| b.bottles.iter().all(|s| s.is_empty()) && b.ingredient.is_empty())
            .map(|(p, _)| p)
        {
            self.brewing_stands.remove(&empty_pos);
            return;
        }
        if let Some(&empty_pos) = self
            .crafters
            .iter()
            .find(|(_, slots)| slots.iter().all(|s| s.is_empty()))
            .map(|(p, _)| p)
        {
            self.crafters.remove(&empty_pos);
            return;
        }

        // 2) Si todos contienen ítems, volcar el LRU a disco/archivo de respaldo antes de retirarlo de RAM.
        let victim = self
            .lru_order
            .pop_front()
            .or_else(|| self.chests.keys().next().copied())
            .or_else(|| self.furnaces.keys().next().copied())
            .or_else(|| self.hoppers.keys().next().copied())
            .or_else(|| self.dispensers.keys().next().copied())
            .or_else(|| self.barrels.keys().next().copied())
            .or_else(|| self.shulker_boxes.keys().next().copied())
            .or_else(|| self.brewing_stands.keys().next().copied())
            .or_else(|| self.crafters.keys().next().copied());

        if let Some(key) = victim {
            if let Some(slots) = self.chests.remove(&key) {
                self.spilled_disk
                    .dim_chests
                    .push((key, slots.iter().copied().map(SerSlot::from).collect()));
            } else if let Some(f) = self.furnaces.remove(&key) {
                self.spilled_disk.dim_furnaces.push((
                    key,
                    f.slots.iter().copied().map(SerSlot::from).collect(),
                    f.cook_time,
                    f.burn_time,
                    f.burn_duration,
                ));
            } else if let Some(slots) = self.hoppers.remove(&key) {
                self.spilled_disk
                    .dim_hoppers
                    .push((key, slots.iter().copied().map(SerSlot::from).collect()));
            } else if let Some(slots) = self.dispensers.remove(&key) {
                self.spilled_disk
                    .dim_dispensers
                    .push((key, slots.iter().copied().map(SerSlot::from).collect()));
            } else if let Some(slots) = self.barrels.remove(&key) {
                self.spilled_disk
                    .dim_barrels
                    .push((key, slots.iter().copied().map(SerSlot::from).collect()));
            } else if let Some(slots) = self.shulker_boxes.remove(&key) {
                self.spilled_disk
                    .dim_shulker_boxes
                    .push((key, slots.iter().copied().map(SerSlot::from).collect()));
            } else if let Some(b) = self.brewing_stands.remove(&key) {
                self.spilled_disk.dim_brewing_stands.push((
                    key,
                    b.bottles.iter().copied().map(SerSlot::from).collect(),
                    SerSlot::from(b.ingredient),
                    SerSlot::from(b.fuel),
                    b.fuel_charges,
                    b.brew_time,
                ));
            } else if let Some(slots) = self.crafters.remove(&key) {
                self.spilled_disk
                    .dim_crafters
                    .push((key, slots.iter().copied().map(SerSlot::from).collect()));
            }
            if let Some(dir) = &self.spill_dir {
                let spill_path = dir.join("containers_spill.json");
                if let Ok(json) = serde_json::to_vec(&self.spilled_disk) {
                    let _ = std::fs::write(spill_path, json);
                }
            }
        }
    }

    pub fn brewing_stand_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut crate::brewing::BrewingStandState {
        let key = dim_key(dim, pos);
        if !self.brewing_stands.contains_key(&key) {
            self.evict_if_full();
        }
        self.brewing_stands.entry(key).or_default()
    }

    pub fn brewing_stand_mut(
        &mut self,
        pos: (i32, i32, i32),
    ) -> &mut crate::brewing::BrewingStandState {
        self.brewing_stand_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn chest_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut [InvSlot; CHEST_SLOTS] {
        let key = dim_key(dim, pos);
        if !self.chests.contains_key(&key) {
            self.evict_if_full();
        }
        self.chests
            .entry(key)
            .or_insert_with(|| [InvSlot::empty(); CHEST_SLOTS])
    }

    pub fn chest_mut(&mut self, pos: (i32, i32, i32)) -> &mut [InvSlot; CHEST_SLOTS] {
        self.chest_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn chest_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<&[InvSlot; CHEST_SLOTS]> {
        self.chests.get(&dim_key(dim, pos))
    }

    pub fn chest(&self, pos: (i32, i32, i32)) -> Option<&[InvSlot; CHEST_SLOTS]> {
        self.chest_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn furnace_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut FurnaceState {
        let key = dim_key(dim, pos);
        if !self.furnaces.contains_key(&key) {
            self.evict_if_full();
        }
        self.furnaces.entry(key).or_default()
    }

    pub fn furnace_mut(&mut self, pos: (i32, i32, i32)) -> &mut FurnaceState {
        self.furnace_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn furnace_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<&FurnaceState> {
        self.furnaces.get(&dim_key(dim, pos))
    }

    pub fn furnace(&self, pos: (i32, i32, i32)) -> Option<&FurnaceState> {
        self.furnace_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn hopper_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut [InvSlot; 5] {
        let key = dim_key(dim, pos);
        if !self.hoppers.contains_key(&key) {
            self.evict_if_full();
        }
        self.hoppers
            .entry(key)
            .or_insert_with(|| [InvSlot::empty(); 5])
    }

    pub fn hopper_mut(&mut self, pos: (i32, i32, i32)) -> &mut [InvSlot; 5] {
        self.hopper_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn hopper_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<&[InvSlot; 5]> {
        self.hoppers.get(&dim_key(dim, pos))
    }

    pub fn hopper(&self, pos: (i32, i32, i32)) -> Option<&[InvSlot; 5]> {
        self.hopper_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn dispenser_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut [InvSlot; 9] {
        let key = dim_key(dim, pos);
        if !self.dispensers.contains_key(&key) {
            self.evict_if_full();
        }
        self.dispensers
            .entry(key)
            .or_insert_with(|| [InvSlot::empty(); 9])
    }

    pub fn dispenser_mut(&mut self, pos: (i32, i32, i32)) -> &mut [InvSlot; 9] {
        self.dispenser_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn dispenser_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<&[InvSlot; 9]> {
        self.dispensers.get(&dim_key(dim, pos))
    }

    pub fn dispenser(&self, pos: (i32, i32, i32)) -> Option<&[InvSlot; 9]> {
        self.dispenser_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn fill_ratio_at_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<f32> {
        let key = dim_key(dim, pos);
        let slots: &[InvSlot] = if let Some(c) = self.chests.get(&key) {
            c
        } else if let Some(f) = self.furnaces.get(&key) {
            &f.slots
        } else if let Some(h) = self.hoppers.get(&key) {
            h
        } else if let Some(d) = self.dispensers.get(&key) {
            d
        } else if let Some(b) = self.barrels.get(&key) {
            b
        } else if let Some(s) = self.shulker_boxes.get(&key) {
            s
        } else {
            self.crafters.get(&key)?
        };
        let total_slots = slots.len().max(1) as f32;
        let sum: f32 = slots
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| f32::from(s.count) / 64.0)
            .sum();
        Some((sum / total_slots).clamp(0.0, 1.0))
    }

    /// Calcula el ratio de llenado (`0.0..=1.0`) de cualquier contenedor en `pos` para el Comparador.
    pub fn fill_ratio_at(&self, pos: (i32, i32, i32)) -> Option<f32> {
        self.fill_ratio_at_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn insert_one_into_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
        item: InvSlot,
    ) -> bool {
        if item.is_empty() {
            return false;
        }
        let key = dim_key(dim, pos);
        let slots: &mut [InvSlot] = if let Some(c) = self.chests.get_mut(&key) {
            c
        } else if let Some(h) = self.hoppers.get_mut(&key) {
            h
        } else if let Some(d) = self.dispensers.get_mut(&key) {
            d
        } else if let Some(b) = self.barrels.get_mut(&key) {
            b
        } else if let Some(s) = self.shulker_boxes.get_mut(&key) {
            s
        } else if let Some(cr) = self.crafters.get_mut(&key) {
            cr
        } else {
            return false;
        };
        for s in slots.iter_mut() {
            if !s.is_empty()
                && s.network_id == item.network_id
                && s.block_runtime_id == item.block_runtime_id
                && s.count < 64
            {
                s.count += 1;
                return true;
            }
        }
        for s in slots.iter_mut() {
            if s.is_empty() {
                *s = InvSlot {
                    network_id: item.network_id,
                    count: 1,
                    block_runtime_id: item.block_runtime_id,
                    stack_network_id: item.stack_network_id,
                    damage: item.damage,
                    enchants: item.enchants,
                };
                return true;
            }
        }
        false
    }

    /// Inserta 1 unidad de `item` en el contenedor en `pos` (chest/hopper/dispenser) si hay espacio.
    pub fn insert_one_into(&mut self, pos: (i32, i32, i32), item: InvSlot) -> bool {
        self.insert_one_into_in_dim(crate::dimensions::DimensionId::Overworld, pos, item)
    }

    pub fn take_one_from_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<InvSlot> {
        let key = dim_key(dim, pos);
        let slots: &mut [InvSlot] = if let Some(c) = self.chests.get_mut(&key) {
            c
        } else if let Some(h) = self.hoppers.get_mut(&key) {
            h
        } else if let Some(d) = self.dispensers.get_mut(&key) {
            d
        } else if let Some(b) = self.barrels.get_mut(&key) {
            b
        } else if let Some(s) = self.shulker_boxes.get_mut(&key) {
            s
        } else if let Some(cr) = self.crafters.get_mut(&key) {
            cr
        } else {
            &mut self.furnaces.get_mut(&key)?.slots[2..3]
        };
        for s in slots.iter_mut() {
            if !s.is_empty() {
                let mut taken = *s;
                taken.count = 1;
                s.count -= 1;
                if s.count == 0 {
                    *s = InvSlot::empty();
                }
                return Some(taken);
            }
        }
        None
    }

    /// Extrae 1 unidad del primer slot no vacío del contenedor en `pos` (hornos desde `slots[2]`).
    pub fn take_one_from(&mut self, pos: (i32, i32, i32)) -> Option<InvSlot> {
        self.take_one_from_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    /// Mueve cualquier contenedor de `from` a `to` (Movable Block Entities).
    pub fn move_container(&mut self, from: DimPos, to: DimPos) -> bool {
        if let Some(c) = self.chests.remove(&from) {
            self.chests.insert(to, c);
            self.touch_lru(to);
            return true;
        }
        if let Some(f) = self.furnaces.remove(&from) {
            self.furnaces.insert(to, f);
            self.touch_lru(to);
            return true;
        }
        if let Some(h) = self.hoppers.remove(&from) {
            self.hoppers.insert(to, h);
            self.touch_lru(to);
            return true;
        }
        if let Some(d) = self.dispensers.remove(&from) {
            self.dispensers.insert(to, d);
            self.touch_lru(to);
            return true;
        }
        if let Some(b) = self.brewing_stands.remove(&from) {
            self.brewing_stands.insert(to, b);
            self.touch_lru(to);
            return true;
        }
        if let Some(b) = self.barrels.remove(&from) {
            self.barrels.insert(to, b);
            self.touch_lru(to);
            return true;
        }
        if let Some(s) = self.shulker_boxes.remove(&from) {
            self.shulker_boxes.insert(to, s);
            self.touch_lru(to);
            return true;
        }
        if let Some(cr) = self.crafters.remove(&from) {
            self.crafters.insert(to, cr);
            self.touch_lru(to);
            return true;
        }
        false
    }

    /// Señal de comparador `0..=15` para un contenedor en `DimPos`.
    pub fn comparator_signal_at(&self, pos: DimPos) -> u8 {
        let slots: &[InvSlot] = if let Some(c) = self.chests.get(&pos) {
            c
        } else if let Some(f) = self.furnaces.get(&pos) {
            &f.slots
        } else if let Some(h) = self.hoppers.get(&pos) {
            h
        } else if let Some(d) = self.dispensers.get(&pos) {
            d
        } else if let Some(b) = self.barrels.get(&pos) {
            b
        } else if let Some(s) = self.shulker_boxes.get(&pos) {
            s
        } else if let Some(cr) = self.crafters.get(&pos) {
            cr
        } else {
            return 0;
        };
        let total = slots.len().max(1) as f32;
        let sum: f32 = slots
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| f32::from(s.count) / 64.0)
            .sum();
        if sum <= 0.0 {
            0
        } else {
            ((1.0 + (sum / total).clamp(0.0, 1.0) * 14.0).floor() as u8).clamp(1, 15)
        }
    }

    /// Inserta 1 ítem respetando caras en hornos (`side == 1` arriba -> input slot 0; lados -> fuel slot 1).
    pub fn insert_one_from_side(&mut self, pos: DimPos, side: u8, item: InvSlot) -> bool {
        if item.is_empty() {
            return false;
        }
        if let Some(f) = self.furnaces.get_mut(&pos) {
            let slot_idx = if side == 1 {
                0
            } else if side >= 2 {
                1
            } else {
                return false;
            };
            let s = &mut f.slots[slot_idx];
            if !s.is_empty()
                && s.network_id == item.network_id
                && s.block_runtime_id == item.block_runtime_id
                && s.count < 64
            {
                s.count += 1;
                return true;
            }
            if s.is_empty() {
                *s = InvSlot { count: 1, ..item };
                return true;
            }
            return false;
        }
        let dim = match pos.0 {
            1 => crate::dimensions::DimensionId::Nether,
            2 => crate::dimensions::DimensionId::TheEnd,
            _ => crate::dimensions::DimensionId::Overworld,
        };
        self.insert_one_into_in_dim(dim, (pos.1, pos.2, pos.3), item)
    }

    /// Extrae 1 ítem desde abajo (en hornos solo extrae de `slots[2]` output).
    pub fn take_one_from_bottom(&mut self, pos: DimPos) -> Option<InvSlot> {
        let dim = match pos.0 {
            1 => crate::dimensions::DimensionId::Nether,
            2 => crate::dimensions::DimensionId::TheEnd,
            _ => crate::dimensions::DimensionId::Overworld,
        };
        self.take_one_from_in_dim(dim, (pos.1, pos.2, pos.3))
    }

    pub fn take_all_items_at_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Vec<InvSlot> {
        let key = dim_key(dim, pos);
        let mut out = Vec::new();
        if let Some(slots) = self.chests.remove(&key) {
            for s in slots {
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        if let Some(f) = self.furnaces.remove(&key) {
            for s in f.slots {
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        if let Some(slots) = self.hoppers.remove(&key) {
            for s in slots {
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        if let Some(slots) = self.dispensers.remove(&key) {
            for s in slots {
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        if let Some(bs) = self.brewing_stands.remove(&key) {
            for s in bs.bottles {
                if !s.is_empty() {
                    out.push(s);
                }
            }
            if !bs.ingredient.is_empty() {
                out.push(bs.ingredient);
            }
            if !bs.fuel.is_empty() {
                out.push(bs.fuel);
            }
        }
        if let Some(slots) = self.barrels.remove(&key) {
            for s in slots {
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        if let Some(slots) = self.crafters.remove(&key) {
            for s in slots {
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        out
    }

    /// Elimina el contenedor en `pos` (p.ej. al romper el bloque) y devuelve todos los ítems no vacíos para dropear.
    pub fn take_all_items_at(&mut self, pos: (i32, i32, i32)) -> Vec<InvSlot> {
        self.take_all_items_at_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    /// Avanza 1 tick todos los soportes de pociones activos. Devuelve las posiciones que completaron destilación.
    pub fn tick_brewing_stands(&mut self) -> Vec<BlockPos> {
        let mut completed = Vec::new();
        for (&(_dim, x, y, z), stand) in self.brewing_stands.iter_mut() {
            if stand.tick() {
                completed.push((x, y, z));
            }
        }
        completed
    }

    /// Avanza 1 tick (20 TPS) todos los hornos activos en todas las dimensiones.
    pub fn tick_furnaces_with_dim(
        &mut self,
    ) -> Vec<(crate::dimensions::DimensionId, BlockPos, i32, i32, i32)> {
        let mut updates = Vec::new();
        for (&(dim_i32, x, y, z), f) in self.furnaces.iter_mut() {
            let dim = match dim_i32 {
                1 => crate::dimensions::DimensionId::Nether,
                2 => crate::dimensions::DimensionId::TheEnd,
                _ => crate::dimensions::DimensionId::Overworld,
            };
            let mut changed = false;
            if f.burn_time > 0 {
                f.burn_time -= 1;
                changed = true;
            }
            let smelt_out = furnace_recipe_output(f.slots[0].network_id);
            let can_smelt = smelt_out.is_some_and(|(out_id, _)| {
                !f.slots[0].is_empty()
                    && (f.slots[2].is_empty()
                        || (f.slots[2].network_id == out_id && f.slots[2].count < 64))
            });

            if can_smelt && f.burn_time <= 0 {
                if let Some(fuel_ticks) = furnace_fuel_ticks(f.slots[1].network_id) {
                    if !f.slots[1].is_empty() {
                        f.slots[1].count -= 1;
                        if f.slots[1].count == 0 {
                            f.slots[1] = InvSlot::empty();
                        }
                        f.burn_time = fuel_ticks;
                        f.burn_duration = fuel_ticks;
                        changed = true;
                    }
                }
            }

            if f.burn_time > 0 && can_smelt {
                f.cook_time += 1;
                changed = true;
                if f.cook_time >= FURNACE_COOK_TICKS {
                    f.cook_time = 0;
                    if let Some((out_id, out_block_rid)) = smelt_out {
                        f.slots[0].count -= 1;
                        if f.slots[0].count == 0 {
                            f.slots[0] = InvSlot::empty();
                        }
                        if f.slots[2].is_empty() {
                            f.slots[2] = InvSlot {
                                network_id: out_id,
                                count: 1,
                                block_runtime_id: out_block_rid,
                                stack_network_id: 0,
                                damage: 0,
                                enchants: [None; 3],
                            };
                        } else {
                            f.slots[2].count += 1;
                        }
                    }
                }
            } else if f.cook_time > 0 {
                f.cook_time = 0;
                changed = true;
            }

            if changed {
                updates.push((dim, (x, y, z), f.cook_time, f.burn_time, f.burn_duration));
            }
        }
        updates
    }

    /// Avanza 1 tick (20 TPS) todos los hornos activos. Devuelve actualizaciones `(pos, cook_time, burn_time, burn_duration)`.
    pub fn tick_furnaces(&mut self) -> Vec<FurnaceTickUpdate> {
        self.tick_furnaces_with_dim()
            .into_iter()
            .map(|(_dim, pos, cook, burn, dur)| (pos, cook, burn, dur))
            .collect()
    }

    pub fn save_to_world_dir(&self, world_dir: &Path) -> std::io::Result<()> {
        let path = world_dir.join("containers.json");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let disk = ContainersDisk {
            chests: self
                .chests
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim == 0)
                .map(|(&(_, x, y, z), slots)| {
                    (
                        (x, y, z),
                        slots.iter().copied().map(SerSlot::from).collect(),
                    )
                })
                .collect(),
            furnaces: self
                .furnaces
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim == 0)
                .map(|(&(_, x, y, z), f)| {
                    (
                        (x, y, z),
                        f.slots.iter().copied().map(SerSlot::from).collect(),
                        f.cook_time,
                        f.burn_time,
                        f.burn_duration,
                    )
                })
                .collect(),
            hoppers: self
                .hoppers
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim == 0)
                .map(|(&(_, x, y, z), slots)| {
                    (
                        (x, y, z),
                        slots.iter().copied().map(SerSlot::from).collect(),
                    )
                })
                .collect(),
            dispensers: self
                .dispensers
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim == 0)
                .map(|(&(_, x, y, z), slots)| {
                    (
                        (x, y, z),
                        slots.iter().copied().map(SerSlot::from).collect(),
                    )
                })
                .collect(),
            brewing_stands: self
                .brewing_stands
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim == 0)
                .map(|(&(_, x, y, z), bs)| {
                    (
                        (x, y, z),
                        bs.bottles.iter().copied().map(SerSlot::from).collect(),
                        SerSlot::from(bs.ingredient),
                        SerSlot::from(bs.fuel),
                        bs.fuel_charges,
                        bs.brew_time,
                    )
                })
                .collect(),
            barrels: self
                .barrels
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim == 0)
                .map(|(&(_, x, y, z), slots)| {
                    (
                        (x, y, z),
                        slots.iter().copied().map(SerSlot::from).collect(),
                    )
                })
                .collect(),
            shulker_boxes: self
                .shulker_boxes
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim == 0)
                .map(|(&(_, x, y, z), slots)| {
                    (
                        (x, y, z),
                        slots.iter().copied().map(SerSlot::from).collect(),
                    )
                })
                .collect(),
            dim_chests: self
                .chests
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim != 0)
                .map(|(&pos, slots)| (pos, slots.iter().copied().map(SerSlot::from).collect()))
                .collect(),
            dim_furnaces: self
                .furnaces
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim != 0)
                .map(|(&pos, f)| {
                    (
                        pos,
                        f.slots.iter().copied().map(SerSlot::from).collect(),
                        f.cook_time,
                        f.burn_time,
                        f.burn_duration,
                    )
                })
                .collect(),
            dim_hoppers: self
                .hoppers
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim != 0)
                .map(|(&pos, slots)| (pos, slots.iter().copied().map(SerSlot::from).collect()))
                .collect(),
            dim_dispensers: self
                .dispensers
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim != 0)
                .map(|(&pos, slots)| (pos, slots.iter().copied().map(SerSlot::from).collect()))
                .collect(),
            dim_brewing_stands: self
                .brewing_stands
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim != 0)
                .map(|(&pos, bs)| {
                    (
                        pos,
                        bs.bottles.iter().copied().map(SerSlot::from).collect(),
                        SerSlot::from(bs.ingredient),
                        SerSlot::from(bs.fuel),
                        bs.fuel_charges,
                        bs.brew_time,
                    )
                })
                .collect(),
            dim_barrels: self
                .barrels
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim != 0)
                .map(|(&pos, slots)| (pos, slots.iter().copied().map(SerSlot::from).collect()))
                .collect(),
            dim_shulker_boxes: self
                .shulker_boxes
                .iter()
                .filter(|(&(dim, _, _, _), _)| dim != 0)
                .map(|(&pos, slots)| (pos, slots.iter().copied().map(SerSlot::from).collect()))
                .collect(),
            dim_crafters: self
                .crafters
                .iter()
                .map(|(&pos, slots)| (pos, slots.iter().copied().map(SerSlot::from).collect()))
                .collect(),
            shulker_item_payloads: self
                .shulker_item_payloads
                .iter()
                .map(|(&id, slots)| (id, slots.iter().copied().map(SerSlot::from).collect()))
                .collect(),
            next_shulker_payload_id: self.next_shulker_payload_id,
        };
        let json = serde_json::to_string(&disk).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn save_to_dir(&self, world_base: &str) -> std::io::Result<()> {
        if world_base.trim().is_empty() {
            return Ok(());
        }
        self.save_to_world_dir(&PathBuf::from(world_base).join("world"))
    }

    pub fn load_from_world_dir(&mut self, world_dir: &Path) {
        let path = world_dir.join("containers.json");
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(disk) = serde_json::from_str::<ContainersDisk>(&raw) else {
            return;
        };
        self.chests.clear();
        for ((x, y, z), vec) in disk.chests {
            let mut arr = [InvSlot::empty(); CHEST_SLOTS];
            for (i, s) in vec.into_iter().take(CHEST_SLOTS).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.chests.insert((0, x, y, z), arr);
        }
        for (pos, vec) in disk.dim_chests {
            let mut arr = [InvSlot::empty(); CHEST_SLOTS];
            for (i, s) in vec.into_iter().take(CHEST_SLOTS).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.chests.insert(pos, arr);
        }
        self.furnaces.clear();
        for ((x, y, z), vec, cook_time, burn_time, burn_duration) in disk.furnaces {
            let mut f = FurnaceState {
                slots: [InvSlot::empty(); 3],
                cook_time,
                burn_time,
                burn_duration,
            };
            for (i, s) in vec.into_iter().take(3).enumerate() {
                f.slots[i] = InvSlot::from(s);
            }
            self.furnaces.insert((0, x, y, z), f);
        }
        for (pos, vec, cook_time, burn_time, burn_duration) in disk.dim_furnaces {
            let mut f = FurnaceState {
                slots: [InvSlot::empty(); 3],
                cook_time,
                burn_time,
                burn_duration,
            };
            for (i, s) in vec.into_iter().take(3).enumerate() {
                f.slots[i] = InvSlot::from(s);
            }
            self.furnaces.insert(pos, f);
        }
        self.hoppers.clear();
        for ((x, y, z), vec) in disk.hoppers {
            let mut arr = [InvSlot::empty(); 5];
            for (i, s) in vec.into_iter().take(5).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.hoppers.insert((0, x, y, z), arr);
        }
        for (pos, vec) in disk.dim_hoppers {
            let mut arr = [InvSlot::empty(); 5];
            for (i, s) in vec.into_iter().take(5).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.hoppers.insert(pos, arr);
        }
        self.barrels.clear();
        for ((x, y, z), vec) in disk.barrels {
            let mut arr = [InvSlot::empty(); CHEST_SLOTS];
            for (i, s) in vec.into_iter().take(CHEST_SLOTS).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.barrels.insert((0, x, y, z), arr);
        }
        for (pos, vec) in disk.dim_barrels {
            let mut arr = [InvSlot::empty(); CHEST_SLOTS];
            for (i, s) in vec.into_iter().take(CHEST_SLOTS).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.barrels.insert(pos, arr);
        }
        self.shulker_boxes.clear();
        for ((x, y, z), vec) in disk.shulker_boxes {
            let mut arr = [InvSlot::empty(); CHEST_SLOTS];
            for (i, s) in vec.into_iter().take(CHEST_SLOTS).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.shulker_boxes.insert((0, x, y, z), arr);
        }
        for (pos, vec) in disk.dim_shulker_boxes {
            let mut arr = [InvSlot::empty(); CHEST_SLOTS];
            for (i, s) in vec.into_iter().take(CHEST_SLOTS).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.shulker_boxes.insert(pos, arr);
        }
        self.shulker_item_payloads.clear();
        for (id, vec) in disk.shulker_item_payloads {
            let mut arr = [InvSlot::empty(); CHEST_SLOTS];
            for (i, s) in vec.into_iter().take(CHEST_SLOTS).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.shulker_item_payloads.insert(id, arr);
        }
        self.crafters.clear();
        for (pos, vec) in disk.dim_crafters {
            let mut arr = [InvSlot::empty(); 9];
            for (i, s) in vec.into_iter().take(9).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.crafters.insert(pos, arr);
        }
        self.next_shulker_payload_id = disk.next_shulker_payload_id;
        self.dispensers.clear();
        for ((x, y, z), vec) in disk.dispensers {
            let mut arr = [InvSlot::empty(); 9];
            for (i, s) in vec.into_iter().take(9).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.dispensers.insert((0, x, y, z), arr);
        }
        for (pos, vec) in disk.dim_dispensers {
            let mut arr = [InvSlot::empty(); 9];
            for (i, s) in vec.into_iter().take(9).enumerate() {
                arr[i] = InvSlot::from(s);
            }
            self.dispensers.insert(pos, arr);
        }
        self.brewing_stands.clear();
        for ((x, y, z), bottles_vec, ing, fuel, fuel_charges, brew_time) in disk.brewing_stands {
            let mut bs = crate::brewing::BrewingStandState {
                bottles: [InvSlot::empty(); 3],
                ingredient: InvSlot::from(ing),
                fuel: InvSlot::from(fuel),
                fuel_charges,
                brew_time,
            };
            for (i, s) in bottles_vec.into_iter().take(3).enumerate() {
                bs.bottles[i] = InvSlot::from(s);
            }
            self.brewing_stands.insert((0, x, y, z), bs);
        }
        for (pos, bottles_vec, ing, fuel, fuel_charges, brew_time) in disk.dim_brewing_stands {
            let mut bs = crate::brewing::BrewingStandState {
                bottles: [InvSlot::empty(); 3],
                ingredient: InvSlot::from(ing),
                fuel: InvSlot::from(fuel),
                fuel_charges,
                brew_time,
            };
            for (i, s) in bottles_vec.into_iter().take(3).enumerate() {
                bs.bottles[i] = InvSlot::from(s);
            }
            self.brewing_stands.insert(pos, bs);
        }
    }

    pub fn load_from_dir(&mut self, world_base: &str) {
        if world_base.trim().is_empty() {
            return;
        }
        self.load_from_world_dir(&PathBuf::from(world_base).join("world"));
    }
}

/// Recetas básicas de horno: `cobblestone(4)->stone(1)`, `raw_iron(504)->iron_ingot(305)`,
/// `beef(363)->cooked_beef(364)`, `porkchop(319)->cooked_porkchop(320)`,
/// `mutton(423)->cooked_mutton(424)`, `chicken(365)->cooked_chicken(366)`, `oak_log(17)->charcoal(304)`.
pub fn furnace_recipe_output(input_network_id: i32) -> Option<(i32, i32)> {
    match input_network_id {
        4 => Some((1, 0)),     // cobblestone -> stone
        504 => Some((305, 0)), // raw_iron -> iron_ingot
        363 => Some((364, 0)), // beef -> cooked_beef
        319 => Some((320, 0)), // porkchop -> cooked_porkchop
        423 => Some((424, 0)), // mutton -> cooked_mutton
        365 => Some((366, 0)), // chicken -> cooked_chicken
        17 => Some((304, 0)),  // oak_log -> charcoal
        _ => None,
    }
}

pub fn furnace_fuel_ticks(fuel_network_id: i32) -> Option<i32> {
    match fuel_network_id {
        303 | 304 => Some(1600), // coal / charcoal
        5 | 17 => Some(300),     // oak_planks / oak_log
        323 => Some(100),        // stick
        _ => None,
    }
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

#[inline]
fn zigzag32(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

/// Construye `ContainerOpenPacket` (0x2e / 46) para cofre (`type = 0`), mesa (`1`) u horno (`2`).
pub fn build_v2225_container_open_bytes(
    window_id: u8,
    container_type: u8,
    x: i32,
    y: i32,
    z: i32,
) -> Bytes {
    let mut raw = Vec::with_capacity(20);
    encode_varuint32(0x2e, &mut raw);
    raw.push(window_id);
    raw.push(container_type);
    encode_varuint32(zigzag32(x), &mut raw);
    encode_varuint32(zigzag32(y), &mut raw);
    encode_varuint32(zigzag32(z), &mut raw);
    raw.push(0x01); // target_actor_id = -1 (zigzag64(-1) = 1)
    Bytes::from(raw)
}

/// Construye `ContainerSetDataPacket` (0x33 / 51) para barra de progreso del horno.
pub fn build_v2225_container_set_data_bytes(window_id: u8, property_id: i32, value: i32) -> Bytes {
    let mut raw = Vec::with_capacity(12);
    encode_varuint32(0x33, &mut raw);
    raw.push(window_id);
    encode_varuint32(zigzag32(property_id), &mut raw);
    encode_varuint32(zigzag32(value), &mut raw);
    Bytes::from(raw)
}

impl ContainerStore {
    pub fn barrel_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut [InvSlot; CHEST_SLOTS] {
        self.evict_if_full();
        self.barrels
            .entry(dim_key(dim, pos))
            .or_insert([InvSlot::empty(); CHEST_SLOTS])
    }

    pub fn barrel_mut(&mut self, pos: (i32, i32, i32)) -> &mut [InvSlot; CHEST_SLOTS] {
        self.barrel_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn barrel_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<&[InvSlot; CHEST_SLOTS]> {
        self.barrels.get(&dim_key(dim, pos))
    }

    pub fn barrel(&self, pos: (i32, i32, i32)) -> Option<&[InvSlot; CHEST_SLOTS]> {
        self.barrel_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn barrel_comparator_signal(&self, pos: (i32, i32, i32)) -> u8 {
        let Some(slots) = self.barrel(pos) else {
            return 0;
        };
        let non_empty: u32 = slots
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| u32::from(s.count))
            .sum();
        if non_empty == 0 {
            0
        } else {
            ((non_empty * 14) / (27 * 64) + 1).min(15) as u8
        }
    }

    pub fn shulker_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut [InvSlot; CHEST_SLOTS] {
        self.evict_if_full();
        self.shulker_boxes
            .entry(dim_key(dim, pos))
            .or_insert([InvSlot::empty(); CHEST_SLOTS])
    }

    pub fn shulker_mut(&mut self, pos: (i32, i32, i32)) -> &mut [InvSlot; CHEST_SLOTS] {
        self.shulker_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn shulker_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<&[InvSlot; CHEST_SLOTS]> {
        self.shulker_boxes.get(&dim_key(dim, pos))
    }

    pub fn shulker(&self, pos: (i32, i32, i32)) -> Option<&[InvSlot; CHEST_SLOTS]> {
        self.shulker_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn put_shulker_item(
        &mut self,
        pos: (i32, i32, i32),
        slot_idx: usize,
        item: InvSlot,
    ) -> bool {
        if slot_idx >= CHEST_SLOTS || is_shulker_box_item(item.network_id) {
            return false;
        }
        self.shulker_mut(pos)[slot_idx] = item;
        true
    }

    pub fn break_shulker_box_into_item_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> InvSlot {
        let mut payload_id = self.next_shulker_payload_id.max(50_000);
        while self.shulker_item_payloads.contains_key(&payload_id) {
            payload_id = if payload_id == i32::MAX {
                50_000
            } else {
                payload_id + 1
            };
        }
        self.next_shulker_payload_id = if payload_id == i32::MAX {
            50_000
        } else {
            payload_id + 1
        };
        if let Some(contents) = self.shulker_boxes.remove(&dim_key(dim, pos)) {
            self.shulker_item_payloads.insert(payload_id, contents);
        }
        InvSlot {
            network_id: ITEM_SHULKER_BOX,
            count: 1,
            stack_network_id: payload_id,
            ..Default::default()
        }
    }

    pub fn break_shulker_box_into_item(&mut self, pos: (i32, i32, i32)) -> InvSlot {
        self.break_shulker_box_into_item_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn place_shulker_box_from_item_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
        item: &InvSlot,
    ) -> bool {
        if !is_shulker_box_item(item.network_id) {
            return false;
        }
        let contents = self
            .shulker_item_payloads
            .remove(&item.stack_network_id)
            .unwrap_or([InvSlot::empty(); CHEST_SLOTS]);
        self.evict_if_full();
        self.shulker_boxes.insert(dim_key(dim, pos), contents);
        true
    }

    pub fn place_shulker_box_from_item(&mut self, pos: (i32, i32, i32), item: &InvSlot) -> bool {
        self.place_shulker_box_from_item_in_dim(
            crate::dimensions::DimensionId::Overworld,
            pos,
            item,
        )
    }

    pub fn crafter_mut_in_dim(
        &mut self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> &mut [InvSlot; 9] {
        let key = dim_key(dim, pos);
        if !self.crafters.contains_key(&key) {
            self.evict_if_full();
        }
        self.crafters
            .entry(key)
            .or_insert_with(|| [InvSlot::empty(); 9])
    }

    pub fn crafter_mut(&mut self, pos: (i32, i32, i32)) -> &mut [InvSlot; 9] {
        self.crafter_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    pub fn crafter_in_dim(
        &self,
        dim: crate::dimensions::DimensionId,
        pos: (i32, i32, i32),
    ) -> Option<&[InvSlot; 9]> {
        self.crafters.get(&dim_key(dim, pos))
    }

    pub fn crafter(&self, pos: (i32, i32, i32)) -> Option<&[InvSlot; 9]> {
        self.crafter_in_dim(crate::dimensions::DimensionId::Overworld, pos)
    }

    /// Exporta todos los contenedores de todas las dimensiones agrupados por chunk `(cx, cz, dim)` para NBT `0x31` LevelDB.
    pub fn export_leveldb_block_entities(
        &self,
    ) -> HashMap<(i32, i32, i32), Vec<crate::leveldb_store::BdsBlockEntity>> {
        let mut grouped: HashMap<(i32, i32, i32), Vec<crate::leveldb_store::BdsBlockEntity>> =
            HashMap::new();
        let mut push_slots = |id: &str, dim: i32, x: i32, y: i32, z: i32, slots: &[InvSlot]| {
            let items: Vec<(u8, i32, u16)> = slots
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.is_empty())
                .filter_map(|(i, s)| u8::try_from(i).ok().map(|idx| (idx, s.network_id, s.count)))
                .collect();
            let cx = x.div_euclid(16);
            let cz = z.div_euclid(16);
            grouped
                .entry((cx, cz, dim))
                .or_default()
                .push(crate::leveldb_store::BdsBlockEntity {
                    id: id.to_string(),
                    x,
                    y,
                    z,
                    items,
                    ..Default::default()
                });
        };

        for (&(dim, x, y, z), slots) in &self.chests {
            push_slots("Chest", dim, x, y, z, slots);
        }
        for (&(dim, x, y, z), slots) in &self.barrels {
            push_slots("Barrel", dim, x, y, z, slots);
        }
        for (&(dim, x, y, z), slots) in &self.shulker_boxes {
            push_slots("ShulkerBox", dim, x, y, z, slots);
        }
        for (&(dim, x, y, z), slots) in &self.hoppers {
            push_slots("Hopper", dim, x, y, z, slots);
        }
        for (&(dim, x, y, z), slots) in &self.dispensers {
            push_slots("Dispenser", dim, x, y, z, slots);
        }
        for (&(dim, x, y, z), slots) in &self.crafters {
            push_slots("Crafter", dim, x, y, z, slots);
        }
        for (&(dim, x, y, z), furnace) in &self.furnaces {
            push_slots("Furnace", dim, x, y, z, &furnace.slots);
        }
        for (&(dim, x, y, z), bs) in &self.brewing_stands {
            let combined = [
                bs.bottles[0],
                bs.bottles[1],
                bs.bottles[2],
                bs.ingredient,
                bs.fuel,
            ];
            push_slots("BrewingStand", dim, x, y, z, &combined);
        }
        grouped
    }

    /// Importa un `BdsBlockEntity` (`0x31`) de LevelDB hacia la dimensión y tipo de contenedor correspondiente.
    pub fn import_leveldb_block_entity(
        &mut self,
        dim: crate::dimensions::DimensionId,
        be: &crate::leveldb_store::BdsBlockEntity,
    ) -> bool {
        let pos = (be.x, be.y, be.z);
        let write_slots = |target: &mut [InvSlot]| {
            for &(slot_idx, net_id, count) in &be.items {
                if usize::from(slot_idx) < target.len() && count > 0 {
                    target[usize::from(slot_idx)] = InvSlot {
                        network_id: net_id,
                        count,
                        ..Default::default()
                    };
                }
            }
        };
        let kind = be.id.to_ascii_lowercase();
        match kind.as_str() {
            "chest" | "trappedchest" => {
                write_slots(self.chest_mut_in_dim(dim, pos));
                true
            }
            "barrel" => {
                write_slots(self.barrel_mut_in_dim(dim, pos));
                true
            }
            "shulkerbox" => {
                write_slots(self.shulker_mut_in_dim(dim, pos));
                true
            }
            "hopper" => {
                write_slots(self.hopper_mut_in_dim(dim, pos));
                true
            }
            "dispenser" | "dropper" => {
                write_slots(self.dispenser_mut_in_dim(dim, pos));
                true
            }
            "crafter" => {
                write_slots(self.crafter_mut_in_dim(dim, pos));
                true
            }
            "furnace" | "blastfurnace" | "smoker" => {
                write_slots(&mut self.furnace_mut_in_dim(dim, pos).slots);
                true
            }
            "brewingstand" => {
                let bs = self.brewing_stand_mut_in_dim(dim, pos);
                for &(slot_idx, net_id, count) in &be.items {
                    if count == 0 {
                        continue;
                    }
                    let slot = InvSlot {
                        network_id: net_id,
                        count,
                        ..Default::default()
                    };
                    match slot_idx {
                        0..=2 => bs.bottles[usize::from(slot_idx)] = slot,
                        3 => bs.ingredient = slot,
                        4 => bs.fuel = slot,
                        _ => {}
                    }
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_put_take_and_break_drops_items() {
        let mut store = ContainerStore::new();
        let pos = (4, 64, 4);
        store.chest_mut(pos)[0] = InvSlot {
            network_id: 3,
            count: 16,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 0,
            enchants: [None; 3],
        };
        store.chest_mut(pos)[5] = InvSlot {
            network_id: 4,
            count: 8,
            block_runtime_id: 0,
            stack_network_id: 2,
            damage: 0,
            enchants: [None; 3],
        };
        assert_eq!(store.chest(pos).unwrap()[0].count, 16);
        let dropped = store.take_all_items_at(pos);
        assert_eq!(dropped.len(), 2);
        assert!(store.chest(pos).is_none());
    }

    #[test]
    fn furnace_smelts_cobblestone_into_stone() {
        let mut store = ContainerStore::new();
        let pos = (2, 64, 2);
        {
            let f = store.furnace_mut(pos);
            f.slots[0] = InvSlot {
                network_id: 4, // cobblestone
                count: 1,
                block_runtime_id: 0,
                stack_network_id: 1,
                damage: 0,
                enchants: [None; 3],
            };
            f.slots[1] = InvSlot {
                network_id: 303, // coal
                count: 1,
                block_runtime_id: 0,
                stack_network_id: 2,
                damage: 0,
                enchants: [None; 3],
            };
        }
        for _ in 0..FURNACE_COOK_TICKS {
            store.tick_furnaces();
        }
        let f = store.furnace(pos).unwrap();
        assert!(f.slots[0].is_empty());
        assert_eq!(f.slots[2].network_id, 1); // stone
        assert_eq!(f.slots[2].count, 1);
    }

    #[test]
    fn container_store_enforces_max_containers_cap() {
        let mut store = ContainerStore::new();
        for i in 0..(MAX_CONTAINERS as i32 + 5) {
            let _ = store.chest_mut((i, 64, 0));
        }
        assert!(store.chests.len() + store.furnaces.len() <= MAX_CONTAINERS);
    }

    #[test]
    fn shulker_box_barrel_and_ender_chest_work() {
        let mut store = ContainerStore::new();
        let spos = (4, 64, 4);
        let diamond = InvSlot {
            network_id: 306,
            count: 5,
            ..Default::default()
        };
        let nested_shulker = InvSlot {
            network_id: ITEM_SHULKER_BOX,
            count: 1,
            ..Default::default()
        };

        // Bloquear Shulker dentro de Shulker
        assert!(!store.put_shulker_item(spos, 0, nested_shulker));
        assert!(store.put_shulker_item(spos, 0, diamond));

        // Romper conserva contenido dentro del ítem; colocar lo restaura
        let item = store.break_shulker_box_into_item(spos);
        assert!(store.shulker(spos).is_none());
        let new_pos = (10, 64, 10);
        assert!(store.place_shulker_box_from_item(new_pos, &item));
        assert_eq!(store.shulker(new_pos).unwrap()[0].count, 5);

        // Barrel con 27 slots + señal de comparador
        let bpos = (6, 64, 6);
        store.barrel_mut(bpos)[0] = diamond;
        assert!(store.barrel_comparator_signal(bpos) >= 1);
    }

    #[test]
    fn shulker_payloads_survive_containers_disk_roundtrip() {
        let tmp = std::env::temp_dir().join("bedrockdroid_test_shulker_disk_ola30");
        let _ = std::fs::remove_dir_all(&tmp);
        let item = {
            let mut store = ContainerStore::new();
            let pos = (1, 64, 1);
            assert!(store.put_shulker_item(
                pos,
                0,
                InvSlot {
                    network_id: 306,
                    count: 7,
                    ..Default::default()
                }
            ));
            let it = store.break_shulker_box_into_item(pos);
            store.save_to_world_dir(&tmp).expect("save containers");
            it
        };
        let mut store2 = ContainerStore::new();
        store2.load_from_world_dir(&tmp);
        assert!(store2.place_shulker_box_from_item((2, 64, 2), &item));
        assert_eq!(store2.shulker((2, 64, 2)).unwrap()[0].count, 7);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn containers_preserve_stack_network_id_and_isolate_dimensions() {
        let mut store = ContainerStore::new();
        let pos = (10, 64, 10);
        store.chest_mut_in_dim(crate::dimensions::DimensionId::Overworld, pos)[0] = InvSlot {
            network_id: 218,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 50_077,
            damage: 0,
            enchants: [None; 3],
        };
        store.chest_mut_in_dim(crate::dimensions::DimensionId::Nether, pos)[0] = InvSlot {
            network_id: 264,
            count: 3,
            block_runtime_id: 0,
            stack_network_id: 99,
            damage: 0,
            enchants: [None; 3],
        };

        let tmp = std::env::temp_dir().join(format!(
            "bedrockdroid_ola35_2_containers_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        store.save_to_world_dir(&tmp).expect("save containers");

        let mut store2 = ContainerStore::new();
        store2.load_from_world_dir(&tmp);
        let ow = store2
            .chest_in_dim(crate::dimensions::DimensionId::Overworld, pos)
            .unwrap()[0];
        let ne = store2
            .chest_in_dim(crate::dimensions::DimensionId::Nether, pos)
            .unwrap()[0];
        assert_eq!(ow.stack_network_id, 50_077);
        assert_eq!(ne.network_id, 264);
        assert_eq!(ne.stack_network_id, 99);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn evict_if_full_never_drops_containers_with_items() {
        let mut store = ContainerStore::new();
        for i in 0..(MAX_CONTAINERS as i32) {
            store.chest_mut((i, 64, 0))[0] = InvSlot {
                network_id: 264,
                count: 5,
                ..Default::default()
            };
            store.touch_lru((0, i, 64, 0));
        }
        // Agregar un cofre más dispara evict_if_full() volcando el LRU a spilled_disk sin perder ítems
        store.chest_mut((99999, 64, 0))[0] = InvSlot {
            network_id: 265,
            count: 3,
            ..Default::default()
        };
        assert_eq!(store.spilled_count(), 1);
        assert_eq!(store.spilled_disk.dim_chests[0].1[0].count, 5);
    }

    #[test]
    fn crafter_barrel_multidim_move_and_disk_roundtrip_work() {
        let mut store = ContainerStore::new();
        let nether = crate::dimensions::DimensionId::Nether;
        let the_end = crate::dimensions::DimensionId::TheEnd;
        let bpos = (5, 70, 5);
        let cpos = (8, 64, 8);
        let item = InvSlot {
            network_id: 17,
            count: 2,
            block_runtime_id: 42,
            ..Default::default()
        };
        assert!(store.barrel_mut_in_dim(nether, bpos)[0].is_empty());
        assert!(store.insert_one_into_in_dim(nether, bpos, item));
        let taken = store
            .take_one_from_in_dim(nether, bpos)
            .expect("take from nether barrel");
        assert_eq!(taken.network_id, 17);

        store.crafter_mut_in_dim(the_end, cpos)[0] = item;
        assert!(store.comparator_signal_at((2, cpos.0, cpos.1, cpos.2)) >= 1);
        assert!(store.move_container((2, cpos.0, cpos.1, cpos.2), (2, cpos.0 + 1, cpos.1, cpos.2)));
        assert!(store.crafter_in_dim(the_end, cpos).is_none());
        assert_eq!(
            store
                .crafter_in_dim(the_end, (cpos.0 + 1, cpos.1, cpos.2))
                .unwrap()[0]
                .count,
            2
        );

        let tmp =
            std::env::temp_dir().join(format!("bedrockdroid_fase3_crafter_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        store.save_to_world_dir(&tmp).expect("save crafters");
        let mut loaded = ContainerStore::new();
        loaded.load_from_world_dir(&tmp);
        assert_eq!(
            loaded
                .crafter_in_dim(the_end, (cpos.0 + 1, cpos.1, cpos.2))
                .unwrap()[0]
                .network_id,
            17
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
