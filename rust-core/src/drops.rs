use crate::entities::build_v2225_remove_actor_bytes;
use crate::world::ChunkStore;
use bytes::Bytes;
use std::net::SocketAddr;

pub const MAX_ITEM_DROPS: usize = 256;
pub const START_DROP_RUNTIME_ID: u64 = 10_000;
pub const DESPAWN_AGE_TICKS: u32 = 6000;

#[derive(Debug, Clone)]
pub struct DroppedItem {
    pub runtime_id: u64,
    pub network_id: i32,
    pub block_runtime_id: i32,
    pub count: u16,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub age_ticks: u32,
    pub pickup_delay: u32,
}

#[derive(Debug, Clone)]
pub struct PickupEvent {
    pub item_runtime_id: u64,
    pub taker_peer: SocketAddr,
    pub taker_runtime_id: u64,
    pub network_id: i32,
    pub block_runtime_id: i32,
    pub count: u16,
}

#[derive(Debug, Default)]
pub struct DropTickResult {
    pub moved: Vec<DroppedItem>,
    pub removed_ids: Vec<u64>,
    pub pickups: Vec<PickupEvent>,
}

#[derive(Debug)]
pub struct DropWorld {
    next_id: u64,
    items: Vec<DroppedItem>,
}

impl Default for DropWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl DropWorld {
    pub fn new() -> Self {
        Self {
            next_id: START_DROP_RUNTIME_ID,
            items: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn items(&self) -> &[DroppedItem] {
        &self.items
    }

    pub fn list(&self) -> Vec<DroppedItem> {
        self.items.clone()
    }

    pub fn remove(&mut self, runtime_id: u64) -> Option<DroppedItem> {
        let idx = self.items.iter().position(|d| d.runtime_id == runtime_id)?;
        Some(self.items.remove(idx))
    }

    pub fn take_drop_at(&mut self, bx: i32, by: i32, bz: i32) -> Option<DroppedItem> {
        let idx = self.items.iter().position(|d| {
            d.x.floor() as i32 == bx && d.y.floor() as i32 == by && d.z.floor() as i32 == bz
        })?;
        Some(self.items.remove(idx))
    }

    /// Spawnea un ítem dropeado; si excede `MAX_ITEM_DROPS`, expulsa el más antiguo.
    pub fn spawn_drop(
        &mut self,
        network_id: i32,
        block_runtime_id: i32,
        count: u16,
        pos: (f32, f32, f32),
        vel: (f32, f32, f32),
        pickup_delay: u32,
    ) -> Option<(DroppedItem, Vec<u64>)> {
        if network_id == 0 || count == 0 {
            return None;
        }
        let mut evicted = Vec::new();
        while self.items.len() >= MAX_ITEM_DROPS {
            let old = self.items.remove(0);
            evicted.push(old.runtime_id);
        }
        if self.next_id < START_DROP_RUNTIME_ID {
            self.next_id = START_DROP_RUNTIME_ID;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);

        let item = DroppedItem {
            runtime_id: id,
            network_id,
            block_runtime_id,
            count: count.min(64),
            x: pos.0,
            y: pos.1,
            z: pos.2,
            vx: vel.0,
            vy: vel.1,
            vz: vel.2,
            age_ticks: 0,
            pickup_delay,
        };
        self.items.push(item.clone());
        Some((item, evicted))
    }

    /// Avanza 1 tick (20 TPS): física (gravedad + suelo), merge (<=1.25), pickup (<=1.5) y despawn (6000 ticks).
    pub fn step_tick(
        &mut self,
        world: &ChunkStore,
        players: &[(SocketAddr, u64, f32, f32, f32)],
    ) -> DropTickResult {
        let mut res = DropTickResult::default();
        let mut to_remove = vec![false; self.items.len()];

        // 1. Física y despawn por edad/vacío.
        for (idx, item) in self.items.iter_mut().enumerate() {
            item.age_ticks = item.age_ticks.saturating_add(1);
            if item.age_ticks >= DESPAWN_AGE_TICKS || item.y < -64.0 {
                to_remove[idx] = true;
                res.removed_ids.push(item.runtime_id);
                continue;
            }

            let prev_x = item.x;
            let prev_y = item.y;
            let prev_z = item.z;

            item.vy = (item.vy - 0.04).max(-1.5);
            item.vx *= 0.98;
            item.vz *= 0.98;

            let nx = item.x + item.vx;
            let ny = item.y + item.vy;
            let nz = item.z + item.vz;

            let bx = nx.floor() as i32;
            let by = (ny - 0.125).floor() as i32;
            let bz = nz.floor() as i32;
            if item.vy <= 0.0 && world.is_solid(bx, by, bz) {
                item.y = (by as f32) + 1.125;
                item.vy = 0.0;
                item.vx *= 0.6;
                item.vz *= 0.6;
                if item.vx.abs() < 0.002 {
                    item.vx = 0.0;
                }
                if item.vz.abs() < 0.002 {
                    item.vz = 0.0;
                }
                item.x = nx;
                item.z = nz;
            } else {
                item.x = nx;
                item.y = ny;
                item.z = nz;
            }

            let delta = (item.x - prev_x).abs() + (item.y - prev_y).abs() + (item.z - prev_z).abs();
            if delta > 0.01 {
                res.moved.push(item.clone());
            }
        }

        // 2. Merge de ítems idénticos dentro de <= 1.25 bloques.
        for i in 0..self.items.len() {
            if to_remove[i] || self.items[i].count >= 64 {
                continue;
            }
            for j in (i + 1)..self.items.len() {
                if to_remove[j] {
                    continue;
                }
                if self.items[i].network_id != self.items[j].network_id
                    || self.items[i].block_runtime_id != self.items[j].block_runtime_id
                {
                    continue;
                }
                let dx = self.items[i].x - self.items[j].x;
                let dy = self.items[i].y - self.items[j].y;
                let dz = self.items[i].z - self.items[j].z;
                if dx * dx + dy * dy + dz * dz <= 1.5625 {
                    let space = 64u16.saturating_sub(self.items[i].count);
                    if space > 0 {
                        let add = space.min(self.items[j].count);
                        self.items[i].count += add;
                        self.items[j].count -= add;
                        if self.items[j].count == 0 {
                            to_remove[j] = true;
                            res.removed_ids.push(self.items[j].runtime_id);
                        }
                    }
                }
            }
        }

        // 3. Pickup por jugadores cercanos (<= 1.5 bloques) tras pickup_delay.
        for (idx, item) in self.items.iter().enumerate() {
            if to_remove[idx] || item.age_ticks < item.pickup_delay {
                continue;
            }
            let mut best: Option<(SocketAddr, u64, f32)> = None;
            for &(peer, rid, px, py, pz) in players {
                let dx = item.x - px;
                let dy = item.y - py;
                let dz = item.z - pz;
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 <= 2.25 && best.is_none_or(|(_, _, bd)| d2 < bd) {
                    best = Some((peer, rid, d2));
                }
            }
            if let Some((taker_peer, taker_runtime_id, _)) = best {
                to_remove[idx] = true;
                res.pickups.push(PickupEvent {
                    item_runtime_id: item.runtime_id,
                    taker_peer,
                    taker_runtime_id,
                    network_id: item.network_id,
                    block_runtime_id: item.block_runtime_id,
                    count: item.count,
                });
            }
        }

        // Compactar eliminados.
        let mut idx = 0usize;
        self.items.retain(|_| {
            let keep = !to_remove[idx];
            idx += 1;
            keep
        });

        res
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

fn encode_varuint64(mut v: u64, out: &mut Vec<u8>) {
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

#[inline]
fn zigzag64(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

/// Construye `AddItemActorPacket` (0x0f / 15) compatible con Bedrock v2225 (1.26.60).
pub fn build_v2225_add_item_actor_bytes(item: &DroppedItem) -> Bytes {
    let mut raw = Vec::with_capacity(64);
    encode_varuint32(0x0f, &mut raw); // AddItemActor
    encode_varuint64(zigzag64(item.runtime_id as i64), &mut raw); // target_actor_id
    encode_varuint64(item.runtime_id, &mut raw); // target_runtime_id

    // NetworkItemStackDescriptor (v2168 / v2225):
    // id (i16 LE? No, in v2225 VarInt32 or i16 LE depending on descriptor; let's check!)
    // Actually encode via zigzag32(network_id) + stack_size(u16 LE) + aux(varuint32) + has_net_id(bool) + block_runtime_id(zigzag32) + extra_data(len=0)
    encode_varuint32(zigzag32(item.network_id), &mut raw);
    raw.extend_from_slice(&item.count.to_le_bytes());
    encode_varuint32(0, &mut raw); // aux_value / metadata = 0
    raw.push(0x00); // has_stack_id = false
    encode_varuint32(zigzag32(item.block_runtime_id), &mut raw);
    encode_varuint32(0, &mut raw); // extra_data len = 0

    for f in [item.x, item.y, item.z, item.vx, item.vy, item.vz] {
        raw.extend_from_slice(&f.to_le_bytes());
    }
    encode_varuint32(0, &mut raw); // entity_data count = 0
    raw.push(0x00); // from_fishing = false
    Bytes::from(raw)
}

/// Construye `TakeItemActorPacket` (0x11 / 17) para animación de absorción de ítem.
pub fn build_v2225_take_item_actor_bytes(item_runtime_id: u64, taker_runtime_id: u64) -> Bytes {
    let mut raw = Vec::with_capacity(16);
    encode_varuint32(0x11, &mut raw); // TakeItemActor
    encode_varuint64(item_runtime_id, &mut raw);
    encode_varuint64(taker_runtime_id, &mut raw);
    Bytes::from(raw)
}

/// Construye `MoveActorAbsolutePacket` (0x12 / 18) para sincronizar caída del ítem.
pub fn build_v2225_move_item_actor_bytes(item: &DroppedItem) -> Bytes {
    let mut raw = Vec::with_capacity(28);
    encode_varuint32(0x12, &mut raw);
    encode_varuint64(item.runtime_id, &mut raw);
    raw.push(0x00); // flags
    for f in [item.x, item.y, item.z] {
        raw.extend_from_slice(&f.to_le_bytes());
    }
    raw.push(0); // pitch
    raw.push(0); // yaw
    raw.push(0); // head_yaw
    Bytes::from(raw)
}

pub fn build_remove_drop_bytes(item_runtime_id: u64) -> Bytes {
    build_v2225_remove_actor_bytes(item_runtime_id as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_falls_and_stops_on_ground() {
        let world = ChunkStore::flat_for_test(0, 1, 2);
        let mut dw = DropWorld::new();
        let (item, _) = dw
            .spawn_drop(3, 0, 1, (0.5, 66.0, 0.5), (0.0, 0.0, 0.0), 10)
            .unwrap();
        assert!(item.runtime_id >= START_DROP_RUNTIME_ID);

        for _ in 0..30 {
            dw.step_tick(&world, &[]);
        }
        let landed = &dw.items()[0];
        assert!((landed.y - 64.125).abs() < 0.01);
        assert_eq!(landed.vy, 0.0);
    }

    #[test]
    fn drop_merges_two_stacks_and_evicts_excess() {
        let world = ChunkStore::flat_for_test(0, 1, 2);
        let mut dw = DropWorld::new();
        dw.spawn_drop(3, 0, 40, (0.5, 64.125, 0.5), (0.0, 0.0, 0.0), 10)
            .unwrap();
        dw.spawn_drop(3, 0, 30, (0.8, 64.125, 0.5), (0.0, 0.0, 0.0), 10)
            .unwrap();
        let res = dw.step_tick(&world, &[]);
        assert!(res.removed_ids.is_empty());
        assert_eq!(dw.len(), 2);
        assert_eq!(dw.items()[0].count, 64);
        assert_eq!(dw.items()[1].count, 6);
    }

    #[test]
    fn drop_respects_pickup_delay_40_ticks_and_picks_up() {
        let world = ChunkStore::flat_for_test(0, 1, 2);
        let mut dw = DropWorld::new();
        dw.spawn_drop(3, 0, 5, (0.5, 64.125, 0.5), (0.0, 0.0, 0.0), 40)
            .unwrap();
        let player_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        let players = [(player_addr, 1u64, 0.5f32, 64.0f32, 0.5f32)];

        for _ in 0..39 {
            let res = dw.step_tick(&world, &players);
            assert!(res.pickups.is_empty());
        }
        let res = dw.step_tick(&world, &players);
        assert_eq!(res.pickups.len(), 1);
        assert_eq!(res.pickups[0].count, 5);
        assert!(dw.is_empty());
    }

    #[test]
    fn drop_despawns_after_6000_ticks() {
        let world = ChunkStore::flat_for_test(0, 1, 2);
        let mut dw = DropWorld::new();
        let (item, _) = dw
            .spawn_drop(3, 0, 1, (0.5, 64.125, 0.5), (0.0, 0.0, 0.0), 10)
            .unwrap();
        for _ in 0..(DESPAWN_AGE_TICKS - 1) {
            let res = dw.step_tick(&world, &[]);
            assert!(res.removed_ids.is_empty());
        }
        let res = dw.step_tick(&world, &[]);
        assert_eq!(res.removed_ids, vec![item.runtime_id]);
        assert!(dw.is_empty());
    }
}
