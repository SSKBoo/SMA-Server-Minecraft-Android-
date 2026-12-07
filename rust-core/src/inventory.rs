use bytes::Bytes;

/// Ranura simplificada de inventario en servidor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InvSlot {
    pub network_id: i32,
    pub count: u16,
    pub block_runtime_id: i32,
    pub stack_network_id: i32,
    pub damage: u16,
    pub enchants: [Option<crate::enchanting::Enchantment>; 3],
}

impl InvSlot {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.network_id == 0 || self.count == 0
    }
}

/// Estado de inventario de un jugador (36 ranuras + 4 ranuras de armadura + slot activo en hotbar).
#[derive(Debug, Clone)]
pub struct PlayerInventory {
    pub slots: [InvSlot; 36],
    pub armor: [InvSlot; 4],
    pub offhand: InvSlot,
    pub ender_chest: [InvSlot; 27],
    pub books: Vec<crate::maps_books::EditableBook>,
    pub selected_hotbar_slot: u8,
    pub next_stack_id: i32,
}

impl Default for PlayerInventory {
    fn default() -> Self {
        Self {
            slots: [InvSlot::empty(); 36],
            armor: [InvSlot::empty(); 4],
            offhand: InvSlot::empty(),
            ender_chest: [InvSlot::empty(); 27],
            books: Vec::new(),
            selected_hotbar_slot: 0,
            next_stack_id: 100,
        }
    }
}

impl PlayerInventory {
    pub fn allocate_stack_id(&mut self) -> i32 {
        let id = self.next_stack_id;
        self.next_stack_id = self.next_stack_id.saturating_add(1);
        id
    }

    pub fn set_slot(&mut self, index: usize, network_id: i32, count: u16, block_runtime_id: i32) {
        if index < self.slots.len() {
            let sid = if network_id == 0 || count == 0 {
                0
            } else {
                self.allocate_stack_id()
            };
            self.slots[index] = InvSlot {
                network_id,
                count,
                block_runtime_id,
                stack_network_id: sid,
                damage: 0,
                enchants: [None; 3],
            };
        }
    }

    pub fn can_fit(&self, network_id: i32, count: u16) -> bool {
        if network_id == 0 || count == 0 {
            return true;
        }
        let mut rem = count;
        for s in &self.slots {
            if !s.is_empty() && s.network_id == network_id && s.count < 64 {
                let space = 64 - s.count;
                if space >= rem {
                    return true;
                }
                rem -= space;
            }
        }
        for s in &self.slots {
            if s.is_empty() {
                if 64 >= rem {
                    return true;
                }
                rem -= 64;
            }
        }
        false
    }

    pub fn give_item(
        &mut self,
        network_id: i32,
        count: u16,
        block_runtime_id: i32,
    ) -> Option<usize> {
        if network_id == 0 || count == 0 {
            return None;
        }
        let mut remaining = count;
        let mut first_slot: Option<usize> = None;

        // 1. Apilar en ranuras existentes del mismo ítem y block_runtime_id.
        for (i, s) in self.slots.iter_mut().enumerate() {
            if remaining == 0 {
                break;
            }
            if s.network_id == network_id && s.block_runtime_id == block_runtime_id && s.count < 64
            {
                let add = (64 - s.count).min(remaining);
                s.count += add;
                remaining -= add;
                first_slot.get_or_insert(i);
            }
        }
        // 2. Repartir el resto en ranuras vacías (máximo 64 por stack).
        for i in 0..self.slots.len() {
            if remaining == 0 {
                break;
            }
            if self.slots[i].is_empty() {
                let put = remaining.min(64);
                self.set_slot(i, network_id, put, block_runtime_id);
                remaining -= put;
                first_slot.get_or_insert(i);
            }
        }
        first_slot
    }

    pub fn clear(&mut self) {
        self.slots = [InvSlot::empty(); 36];
        self.armor = [InvSlot::empty(); 4];
    }

    pub fn held_item(&self) -> InvSlot {
        let idx = (self.selected_hotbar_slot as usize).min(8);
        self.slots[idx]
    }
}

fn read_varuint32(buf: &[u8], pos: &mut usize) -> Option<u32> {
    let mut result = 0u32;
    let mut shift = 0u32;
    for _ in 0..5 {
        let b = *buf.get(*pos)?;
        *pos += 1;
        result |= u32::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

fn read_varint32(buf: &[u8], pos: &mut usize) -> Option<i32> {
    let raw = read_varuint32(buf, pos)?;
    Some(((raw >> 1) as i32) ^ -((raw & 1) as i32))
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

fn read_slot_info(buf: &[u8], pos: &mut usize) -> Option<(u8, u8, i32)> {
    let container_id = *buf.get(*pos)?;
    *pos += 1;
    // FullContainerName (v2225): optional dynamic_container_id (bool + optional u32_le)
    let has_dynamic = *buf.get(*pos)?;
    *pos += 1;
    if has_dynamic != 0 {
        *pos = pos.checked_add(4)?;
        if *pos > buf.len() {
            return None;
        }
    }
    let slot = *buf.get(*pos)?;
    *pos += 1;
    let stack_net_id = read_varint32(buf, pos)?;
    Some((container_id, slot, stack_net_id))
}

fn slot_slice_mut<'a>(
    inv: &'a mut PlayerInventory,
    container_slots: Option<&'a mut [InvSlot]>,
    container_id: u8,
) -> Option<&'a mut [InvSlot]> {
    // 6 = Armor, 7 = LevelEntity (Chest), 8 = Furnace, 13 = Container/Shulker,
    // 53 = Barrel, 58 = Hopper, 59 = Dispenser/Dropper, 63 = Crafter, 33 = Offhand
    match container_id {
        6 => Some(&mut inv.armor),
        7 | 8 | 13 | 53 | 58 | 59 | 63 => container_slots,
        33 => Some(std::slice::from_mut(&mut inv.offhand)),
        _ => Some(&mut inv.slots),
    }
}

fn try_apply_stack_actions(
    inv: &mut PlayerInventory,
    mut container_slots: Option<&mut [InvSlot]>,
    body: &[u8],
    pos: &mut usize,
    dropped: &mut Vec<InvSlot>,
) -> bool {
    let Some(actions_count) = read_varuint32(body, pos) else {
        // Payload mínimo sin acciones (p.ej. tests unitarios): aceptar.
        return *pos == body.len();
    };
    if actions_count > 32 {
        return false;
    }
    for _ in 0..actions_count {
        let Some(&action_type) = body.get(*pos) else {
            return false;
        };
        *pos += 1;
        match action_type {
            // Take (0) / Place (1): count(u8), src, dst
            0 | 1 => {
                let Some(&cnt) = body.get(*pos) else {
                    return false;
                };
                *pos += 1;
                let Some((sc, src_slot, src_sid)) = read_slot_info(body, pos) else {
                    return false;
                };
                let Some((dc, dst_slot, dst_sid)) = read_slot_info(body, pos) else {
                    return false;
                };
                if cnt == 0 {
                    return false;
                }
                let s_idx = src_slot as usize;
                let d_idx = dst_slot as usize;
                let src_bucket = match sc {
                    6 => 1u8,
                    7 | 8 | 13 | 53 | 58 | 59 | 63 => 2u8,
                    33 => 3u8,
                    _ => 0u8,
                };
                let dst_bucket = match dc {
                    6 => 1u8,
                    7 | 8 | 13 | 53 | 58 | 59 | 63 => 2u8,
                    33 => 3u8,
                    _ => 0u8,
                };

                let src = {
                    let Some(s_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), sc)
                    else {
                        return false;
                    };
                    let Some(&s) = s_slice.get(s_idx) else {
                        return false;
                    };
                    s
                };
                if src.is_empty()
                    || (src_sid != 0 && src.stack_network_id != src_sid)
                    || (cnt as u16) > src.count
                {
                    return false;
                }
                let dst = {
                    let Some(d_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), dc)
                    else {
                        return false;
                    };
                    let Some(&d) = d_slice.get(d_idx) else {
                        return false;
                    };
                    d
                };
                if !dst.is_empty()
                    && (dst.network_id != src.network_id
                        || dst.block_runtime_id != src.block_runtime_id
                        || dst.damage != src.damage
                        || dst.enchants != src.enchants
                        || (dst_sid != 0 && dst.stack_network_id != dst_sid)
                        || dst.count + (cnt as u16) > 64)
                {
                    return false;
                }
                if src_bucket == dst_bucket && s_idx == d_idx {
                    return true;
                }
                if let Some(s_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), sc) {
                    s_slice[s_idx].count -= cnt as u16;
                    if s_slice[s_idx].count == 0 {
                        s_slice[s_idx] = InvSlot::empty();
                    }
                }
                let new_sid = if dst.is_empty() {
                    inv.allocate_stack_id()
                } else {
                    dst.stack_network_id
                };
                if let Some(d_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), dc) {
                    if d_slice[d_idx].is_empty() {
                        d_slice[d_idx] = InvSlot {
                            network_id: src.network_id,
                            count: cnt as u16,
                            block_runtime_id: src.block_runtime_id,
                            stack_network_id: new_sid,
                            damage: src.damage,
                            enchants: src.enchants,
                        };
                    } else {
                        d_slice[d_idx].count += cnt as u16;
                    }
                }
            }
            // Swap (2): src, dst
            2 => {
                let Some((sc, src_slot, src_sid)) = read_slot_info(body, pos) else {
                    return false;
                };
                let Some((dc, dst_slot, dst_sid)) = read_slot_info(body, pos) else {
                    return false;
                };
                let s_idx = src_slot as usize;
                let d_idx = dst_slot as usize;
                let src_bucket = match sc {
                    6 => 1u8,
                    7 | 8 | 13 | 53 | 58 | 59 | 63 => 2u8,
                    33 => 3u8,
                    _ => 0u8,
                };
                let dst_bucket = match dc {
                    6 => 1u8,
                    7 | 8 | 13 | 53 | 58 | 59 | 63 => 2u8,
                    33 => 3u8,
                    _ => 0u8,
                };
                let src = {
                    let Some(s_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), sc)
                    else {
                        return false;
                    };
                    let Some(&s) = s_slice.get(s_idx) else {
                        return false;
                    };
                    s
                };
                let dst = {
                    let Some(d_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), dc)
                    else {
                        return false;
                    };
                    let Some(&d) = d_slice.get(d_idx) else {
                        return false;
                    };
                    d
                };
                if (src_sid != 0 && src.stack_network_id != src_sid)
                    || (dst_sid != 0 && dst.stack_network_id != dst_sid)
                {
                    return false;
                }
                if src_bucket == dst_bucket {
                    if let Some(slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), sc) {
                        slice.swap(s_idx, d_idx);
                    }
                } else {
                    if let Some(s_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), sc) {
                        s_slice[s_idx] = dst;
                    }
                    if let Some(d_slice) = slot_slice_mut(inv, container_slots.as_deref_mut(), dc) {
                        d_slice[d_idx] = src;
                    }
                }
            }
            // Drop (3): count(u8), src, randomly(bool)
            3 => {
                let Some(&cnt) = body.get(*pos) else {
                    return false;
                };
                *pos += 1;
                let Some((_sc, src_slot, src_sid)) = read_slot_info(body, pos) else {
                    return false;
                };
                // randomly: u8 (bool)
                if body.get(*pos).is_none() {
                    return false;
                }
                *pos += 1;
                let s_idx = src_slot as usize;
                if s_idx >= inv.slots.len() || cnt == 0 {
                    return false;
                }
                let src = inv.slots[s_idx];
                if src.is_empty()
                    || (src_sid != 0 && src.stack_network_id != src_sid)
                    || (cnt as u16) > src.count
                {
                    return false;
                }
                inv.slots[s_idx].count -= cnt as u16;
                if inv.slots[s_idx].count == 0 {
                    inv.slots[s_idx] = InvSlot::empty();
                }
                dropped.push(InvSlot {
                    network_id: src.network_id,
                    count: cnt as u16,
                    block_runtime_id: src.block_runtime_id,
                    stack_network_id: 0,
                    damage: src.damage,
                    enchants: src.enchants,
                });
            }
            // CraftRecipe (10/12) / CraftRecipeAuto (11/13)
            10 | 11 => {
                // 1.26.60: legacy_type_id (u8), recipe_network_id (varint), times_crafted (u8)
                if body.get(*pos).is_none() {
                    return false;
                }
                *pos += 1;
                let Some(recipe_net_id) = read_varuint32(body, pos) else {
                    return false;
                };
                let times = body.get(*pos).copied().map(u16::from).unwrap_or(1).max(1);
                if body.get(*pos).is_some() {
                    *pos += 1;
                }
                if !crate::crafting::execute_craft_recipe(inv, recipe_net_id, times) {
                    return false;
                }
            }
            12 | 13 => {
                let Some(recipe_net_id) = read_varuint32(body, pos) else {
                    return false;
                };
                let times = if action_type == 13 {
                    let Some(&t) = body.get(*pos) else {
                        return false;
                    };
                    *pos += 1;
                    u16::from(t.max(1))
                } else {
                    1u16
                };
                if !crate::crafting::execute_craft_recipe(inv, recipe_net_id, times) {
                    return false;
                }
            }
            // Otras acciones no soportadas explícitamente -> rechazar con Error (0x01)
            _ => return false,
        }
    }
    true
}

/// Parsea `ItemStackRequest (0x93)` con soporte opcional de contenedor abierto (`Chest`/`Furnace`),
/// mutando `inv`/`container_slots` cuando aplica y devolviendo `(ItemStackResponse 0x94, Vec<InvSlot> dropeados)`.
pub fn handle_item_stack_request_bytes_with_container(
    inv: &mut PlayerInventory,
    mut container_slots: Option<&mut [InvSlot]>,
    body: &[u8],
) -> Option<(Bytes, Vec<InvSlot>)> {
    let mut pos = 0usize;
    let count = read_varuint32(body, &mut pos)?.min(32) as usize;
    if count == 0 {
        return None;
    }
    let first_id = read_varint32(body, &mut pos)?;
    let inv_backup = inv.clone();
    let container_backup = container_slots.as_ref().map(|s| s.to_vec());
    let mut dropped = Vec::new();
    let ok = try_apply_stack_actions(
        inv,
        container_slots.as_deref_mut(),
        body,
        &mut pos,
        &mut dropped,
    );
    if !ok {
        *inv = inv_backup;
        if let (Some(dst), Some(src)) = (container_slots, container_backup) {
            dst.copy_from_slice(&src);
        }
    }

    let mut out = Vec::with_capacity(16);
    encode_varuint32(0x94, &mut out); // Packet ID 148 (ItemStackResponse)
    encode_varuint32(1, &mut out);
    out.push(if ok { 0x00 } else { 0x01 }); // Ok (0) o Error (1)
    encode_varuint32(zigzag32(first_id), &mut out);
    if ok {
        out.push(0x01); // Option::Some(containers)
        encode_varuint32(0, &mut out); // container_info count = 0
    } else {
        out.push(0x00); // Option::None
        dropped.clear();
    }
    Some((Bytes::from(out), dropped))
}

pub fn handle_item_stack_request_bytes_with_drops(
    inv: &mut PlayerInventory,
    body: &[u8],
) -> Option<(Bytes, Vec<InvSlot>)> {
    handle_item_stack_request_bytes_with_container(inv, None, body)
}

/// Wrapper compatible para `ItemStackRequest (0x93)` sin drops.
pub fn handle_item_stack_request_bytes(inv: &mut PlayerInventory, body: &[u8]) -> Option<Bytes> {
    handle_item_stack_request_bytes_with_drops(inv, body).map(|(b, _)| b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenGuiKind {
    None,
    Chest,
    Furnace,
    Anvil,
    BrewingStand,
    Dispenser,
    Dropper,
    Hopper,
    Stonecutter,
    SmithingTable,
    ShulkerBox,
    EnderChest,
    Barrel,
    Crafter,
}

impl OpenGuiKind {
    pub fn from_container_type(ctype: u8) -> Self {
        match ctype {
            0 => Self::Chest,
            2 => Self::Furnace,
            4 => Self::BrewingStand,
            5 => Self::Anvil,
            6 => Self::Dispenser,
            7 => Self::Dropper,
            8 => Self::Hopper,
            13 => Self::ShulkerBox,
            26 => Self::Stonecutter,
            27 => Self::EnderChest,
            29 => Self::SmithingTable,
            30 => Self::Barrel,
            36 => Self::Crafter,
            _ => Self::None,
        }
    }
}

/// Dispatcher unificado `ItemStackRequest (0x93)` para todas las GUIs nativas Vanilla.
pub fn handle_item_stack_request_bytes_with_gui(
    inv: &mut PlayerInventory,
    gui_kind: OpenGuiKind,
    container_slots: Option<&mut [InvSlot]>,
    _player_xp_levels: &mut u32,
    body: &[u8],
) -> Option<(Bytes, Vec<InvSlot>)> {
    if gui_kind == OpenGuiKind::EnderChest && container_slots.is_none() {
        let mut ec = inv.ender_chest;
        let res = handle_item_stack_request_bytes_with_container(inv, Some(&mut ec), body);
        inv.ender_chest = ec;
        return res;
    }
    handle_item_stack_request_bytes_with_container(inv, container_slots, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_give_and_clear_works() {
        let mut inv = PlayerInventory::default();
        let slot = inv.give_item(3, 16, 12345).unwrap();
        assert_eq!(slot, 0);
        assert_eq!(inv.held_item().network_id, 3);
        assert_eq!(inv.held_item().count, 16);
        inv.give_item(3, 8, 12345);
        assert_eq!(inv.slots[0].count, 24);
        // Distinto block_runtime_id no se mezcla en el mismo slot; >64 se divide.
        let slot2 = inv.give_item(3, 80, 999).unwrap();
        assert_eq!(slot2, 1);
        assert_eq!(inv.slots[1].count, 64);
        assert_eq!(inv.slots[2].count, 16);
        inv.clear();
        assert!(inv.held_item().is_empty());
    }

    #[test]
    fn item_stack_request_produces_ok_response() {
        let mut inv = PlayerInventory::default();
        // count = 1, request_id = -1 (zigzag = 1)
        let req = [0x01u8, 0x01];
        let resp = handle_item_stack_request_bytes(&mut inv, &req).expect("response");
        // Packet ID 0x94 = varuint32 [0x94, 0x01]
        assert_eq!(resp[0], 0x94);
        assert_eq!(resp[1], 0x01);
        assert_eq!(resp[2], 0x01); // 1 response
        assert_eq!(resp[3], 0x00); // Status Ok
        assert_eq!(resp[4], 0x01); // request_id -1 (zigzag=1)
        assert_eq!(resp[5], 0x01); // Option::Some(containers)
        assert_eq!(resp[6], 0x00); // 0 containers
    }

    #[test]
    fn item_stack_request_rejects_invalid_action_with_error() {
        let mut inv = PlayerInventory::default();
        // count = 1, request_id = -1 (0x01), actions = 1 (0x01), action = 0xff (unsupported)
        let req = [0x01u8, 0x01, 0x01, 0xff];
        let resp = handle_item_stack_request_bytes(&mut inv, &req).expect("response");
        assert_eq!(resp[3], 0x01); // Status Error
        assert_eq!(resp[4], 0x01); // request_id -1
    }

    #[test]
    fn item_stack_request_blocks_stacking_different_damage_or_enchants_and_supports_armor_offhand()
    {
        let mut inv = PlayerInventory::default();
        inv.slots[0] = InvSlot {
            network_id: 257,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 10,
            damage: 5,
            enchants: [None; 3],
        };
        inv.slots[1] = InvSlot {
            network_id: 257,
            count: 1,
            block_runtime_id: 0,
            stack_network_id: 11,
            damage: 12,
            enchants: [None; 3],
        };
        let mut bad_req = Vec::new();
        encode_varuint32(1, &mut bad_req);
        encode_varuint32(1, &mut bad_req);
        bad_req.push(1);
        bad_req.push(0); // Take
        bad_req.push(1);
        bad_req.push(28);
        bad_req.push(0); // has_dynamic = false
        bad_req.push(0);
        encode_varuint32(zigzag32(10), &mut bad_req);
        bad_req.push(28);
        bad_req.push(0); // has_dynamic = false
        bad_req.push(1);
        encode_varuint32(zigzag32(11), &mut bad_req);
        let resp = handle_item_stack_request_bytes(&mut inv, &bad_req).unwrap();
        assert_eq!(resp[3], 0x01);

        let mut ok_req = Vec::new();
        encode_varuint32(1, &mut ok_req);
        encode_varuint32(2, &mut ok_req);
        ok_req.push(1);
        ok_req.push(0);
        ok_req.push(1);
        ok_req.push(28);
        ok_req.push(0); // has_dynamic = false
        ok_req.push(0);
        encode_varuint32(zigzag32(10), &mut ok_req);
        ok_req.push(33); // offhand
        ok_req.push(0); // has_dynamic = false
        ok_req.push(0);
        encode_varuint32(0, &mut ok_req);
        let resp2 = handle_item_stack_request_bytes(&mut inv, &ok_req).unwrap();
        assert_eq!(resp2[3], 0x00);
        assert_eq!(inv.offhand.network_id, 257);
    }

    #[test]
    fn item_stack_request_moves_items_with_barrel_hopper_dispenser_and_crafter_containers() {
        for (container_type, container_id, slots_len) in [
            (30u8, 53u8, 27usize), // Barrel
            (8u8, 58u8, 5usize),   // Hopper
            (6u8, 59u8, 9usize),   // Dispenser / Dropper
            (36u8, 63u8, 9usize),  // Crafter
        ] {
            let mut inv = PlayerInventory::default();
            inv.give_item(5, 4, 123);
            let sid = inv.slots[0].stack_network_id;
            let mut cslots = vec![InvSlot::empty(); slots_len];

            let mut req = Vec::new();
            encode_varuint32(1, &mut req);
            encode_varuint32(zigzag32(5), &mut req);
            req.push(1); // 1 action
            req.push(1); // Place
            req.push(2); // count = 2
            req.push(28); // hotbar/inv
            req.push(0); // has_dynamic = false
            req.push(0); // slot 0
            encode_varuint32(zigzag32(sid), &mut req);
            req.push(container_id);
            req.push(0); // has_dynamic = false
            req.push(0); // dst slot 0
            encode_varuint32(0, &mut req);

            let mut xp = 0u32;
            let (resp, dropped) = handle_item_stack_request_bytes_with_gui(
                &mut inv,
                OpenGuiKind::from_container_type(container_type),
                Some(&mut cslots),
                &mut xp,
                &req,
            )
            .expect("container stack response");
            assert_eq!(resp[3], 0x00);
            assert!(dropped.is_empty());
            assert_eq!(inv.slots[0].count, 2);
            assert_eq!(cslots[0].network_id, 5);
            assert_eq!(cslots[0].count, 2);
        }
    }
}
