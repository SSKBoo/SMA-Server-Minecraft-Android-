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
    // 7 = LevelEntity (Chest), 8 = FurnaceIngredient/Fuel/Result, 13 = Container
    if matches!(container_id, 7 | 8 | 13) {
        container_slots
    } else {
        Some(&mut inv.slots)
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
                let src_is_ext = matches!(sc, 7 | 8 | 13);
                let dst_is_ext = matches!(dc, 7 | 8 | 13);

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
                        || (dst_sid != 0 && dst.stack_network_id != dst_sid)
                        || dst.count + (cnt as u16) > 64)
                {
                    return false;
                }
                if src_is_ext == dst_is_ext && s_idx == d_idx {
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
                let src_is_ext = matches!(sc, 7 | 8 | 13);
                let dst_is_ext = matches!(dc, 7 | 8 | 13);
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
                if src_is_ext == dst_is_ext {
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
    fn item_stack_request_gui_anvil_smithing_and_stonecutter_work() {
        use crate::item_catalog::*;
        let mut inv = PlayerInventory::default();
        inv.give_item(1, 2, 0); // 2 stone
        let mut gui = [InvSlot::empty(); 4];
        let mut xp = 20u32;
        // Stonecutter (ctype=26): count=1, req_id=-1, actions=1, action=14 (workstation_craft), sub=1, index=0 (stone_slab), times=2
        let req_sc = [0x01u8, 0x01, 0x01, 14, 1, 0, 2];
        let (resp, _) = handle_item_stack_request_bytes_with_gui(
            &mut inv,
            None,
            Some(&mut gui),
            26,
            Some(&mut xp),
            &req_sc,
        )
        .expect("stonecutter");
        assert_eq!(resp[3], 0x00);
        assert_eq!(inv.slots[0].network_id, 44);
        assert_eq!(inv.slots[0].count, 4);

        // Anvil (ctype=5): left=diamond sword (damage=400), right=1 diamond -> repair
        gui[0] = InvSlot {
            network_id: ITEM_DIAMOND_SWORD,
            count: 1,
            damage: 400,
            ..Default::default()
        };
        gui[1] = InvSlot {
            network_id: ITEM_DIAMOND,
            count: 1,
            ..Default::default()
        };
        let req_anvil = [0x01u8, 0x01, 0x01, 15, 0]; // execute anvil/smithing op, rename len 0
        let (resp2, _) = handle_item_stack_request_bytes_with_gui(
            &mut inv,
            None,
            Some(&mut gui),
            5,
            Some(&mut xp),
            &req_anvil,
        )
        .expect("anvil");
        assert_eq!(resp2[3], 0x00);
        assert!(gui[2].damage < 400);
        assert!(xp < 20);
    }
}

/// Versión extendida de `ItemStackRequest (0x93)` para GUIs nativas (Yunque ctype=5, Destilador ctype=4,
/// Cortapiedras ctype=26, Herrería ctype=29, Shulker/EnderChest/Cofre ctype=0).
pub fn handle_item_stack_request_bytes_with_gui(
    inv: &mut PlayerInventory,
    mut container_slots: Option<&mut [InvSlot]>,
    mut workstation_slots: Option<&mut [InvSlot]>,
    container_type: u8,
    mut xp_level: Option<&mut u32>,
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
    let ws_backup = workstation_slots.as_ref().map(|s| s.to_vec());
    let mut dropped = Vec::new();

    let ok = if body.get(pos + 1).is_some_and(|&act| act == 14 || act == 15) {
        let act_count = read_varuint32(body, &mut pos).unwrap_or(0).min(16);
        let mut all_ok = act_count > 0;
        for _ in 0..act_count {
            let Some(&act) = body.get(pos) else {
                all_ok = false;
                break;
            };
            pos += 1;
            match act {
                14 => {
                    // Workstation craft (Stonecutter ctype=26)
                    let _sub = body.get(pos).copied().unwrap_or(0);
                    pos += usize::from(pos < body.len());
                    let idx = usize::from(body.get(pos).copied().unwrap_or(0));
                    pos += usize::from(pos < body.len());
                    let times = u16::from(body.get(pos).copied().unwrap_or(1).max(1));
                    pos += usize::from(pos < body.len());
                    if container_type == 26 {
                        if let Some(rec) = crate::crafting::STONECUTTER_RECIPES.get(idx) {
                            all_ok &=
                                crate::crafting::execute_stonecutter(inv, rec.recipe_id, times);
                        } else {
                            all_ok = false;
                        }
                    } else {
                        all_ok = false;
                    }
                }
                15 => {
                    // Anvil (ctype=5) o Smithing (ctype=29)
                    let rlen = usize::from(body.get(pos).copied().unwrap_or(0));
                    pos += usize::from(pos < body.len());
                    let rename_opt = if rlen > 0 && pos + rlen <= body.len() {
                        let s = String::from_utf8_lossy(&body[pos..pos + rlen]).to_string();
                        pos += rlen;
                        Some(s)
                    } else {
                        None
                    };
                    match container_type {
                        5 => {
                            if let (Some(ws), Some(xp_ref)) =
                                (workstation_slots.as_deref_mut(), xp_level.as_deref_mut())
                            {
                                if ws.len() >= 3 {
                                    let mut left = ws[0];
                                    let mut right = ws[1];
                                    let r_arg = if right.is_empty() {
                                        None
                                    } else {
                                        Some(&mut right)
                                    };
                                    if crate::anvil::execute_anvil(
                                        &mut left,
                                        r_arg,
                                        rename_opt.as_deref(),
                                        0,
                                        0,
                                        xp_ref,
                                        true,
                                    )
                                    .is_ok()
                                    {
                                        ws[0] = InvSlot::empty();
                                        ws[1] = right;
                                        ws[2] = left;
                                        inv.give_item(
                                            left.network_id,
                                            left.count,
                                            left.block_runtime_id,
                                        );
                                    } else {
                                        all_ok = false;
                                    }
                                } else {
                                    all_ok = false;
                                }
                            } else {
                                all_ok = false;
                            }
                        }
                        29 => {
                            if let Some(ws) = workstation_slots.as_deref_mut() {
                                if ws.len() >= 4 {
                                    let (mut gear, mut tmpl, mut ingot) = (ws[0], ws[1], ws[2]);
                                    if let Ok(upgraded) = crate::crafting::execute_smithing(
                                        &mut gear, &mut tmpl, &mut ingot,
                                    ) {
                                        ws[0] = InvSlot::empty();
                                        ws[1] = tmpl;
                                        ws[2] = ingot;
                                        ws[3] = upgraded;
                                        inv.give_item(
                                            upgraded.network_id,
                                            upgraded.count,
                                            upgraded.block_runtime_id,
                                        );
                                    } else {
                                        all_ok = false;
                                    }
                                } else {
                                    all_ok = false;
                                }
                            } else {
                                all_ok = false;
                            }
                        }
                        _ => all_ok = false,
                    }
                }
                _ => all_ok = false,
            }
        }
        all_ok
    } else {
        let slice_for_std = if container_slots.is_some() {
            container_slots.as_deref_mut()
        } else {
            workstation_slots.as_deref_mut()
        };
        try_apply_stack_actions(inv, slice_for_std, body, &mut pos, &mut dropped)
    };

    if !ok {
        *inv = inv_backup;
        if let (Some(dst), Some(src)) = (container_slots, container_backup) {
            dst.copy_from_slice(&src);
        }
        if let (Some(dst), Some(src)) = (workstation_slots, ws_backup) {
            dst.copy_from_slice(&src);
        }
    }

    let mut out = Vec::with_capacity(16);
    encode_varuint32(0x94, &mut out);
    encode_varuint32(1, &mut out);
    out.push(if ok { 0x00 } else { 0x01 });
    encode_varuint32(zigzag32(first_id), &mut out);
    if ok {
        out.push(0x01);
        encode_varuint32(0, &mut out);
    } else {
        out.push(0x00);
        dropped.clear();
    }
    Some((Bytes::from(out), dropped))
}
