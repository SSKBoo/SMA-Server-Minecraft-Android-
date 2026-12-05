use crate::fluids::{FluidKind, FluidTable};
use crate::redstone::block_state_hash_nbtx_props;
use crate::world::ChunkStore;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const MAX_VEHICLES: usize = 64;
pub const VEHICLE_RUNTIME_ID_BASE: u64 = 40_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleKind {
    Boat,
    Minecart,
}

#[derive(Debug, Clone)]
pub struct VehicleEntity {
    pub runtime_id: u64,
    pub kind: VehicleKind,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub yaw: f32,
    pub rider: Option<String>,
}

fn shared_fluid_table() -> &'static FluidTable {
    static FT: OnceLock<FluidTable> = OnceLock::new();
    FT.get_or_init(FluidTable::new)
}

#[derive(Debug, Default)]
pub struct VehicleWorld {
    next_id: u64,
    vehicles: HashMap<u64, VehicleEntity>,
}

impl VehicleWorld {
    pub fn new() -> Self {
        Self {
            next_id: VEHICLE_RUNTIME_ID_BASE,
            vehicles: HashMap::new(),
        }
    }

    pub fn spawn(&mut self, kind: VehicleKind, x: f32, y: f32, z: f32) -> Option<VehicleEntity> {
        if self.vehicles.len() >= MAX_VEHICLES {
            return None;
        }
        let rid = self.next_id.max(VEHICLE_RUNTIME_ID_BASE);
        self.next_id = rid.saturating_add(1);
        let v = VehicleEntity {
            runtime_id: rid,
            kind,
            x,
            y,
            z,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            rider: None,
        };
        self.vehicles.insert(rid, v.clone());
        Some(v)
    }

    pub fn get(&self, runtime_id: u64) -> Option<VehicleEntity> {
        self.vehicles.get(&runtime_id).cloned()
    }

    pub fn mount(&mut self, runtime_id: u64, player: &str) -> bool {
        let Some(v) = self.vehicles.get_mut(&runtime_id) else {
            return false;
        };
        if v.rider.is_some() {
            return false;
        }
        v.rider = Some(player.to_string());
        true
    }

    pub fn dismount(&mut self, runtime_id: u64) -> bool {
        let Some(v) = self.vehicles.get_mut(&runtime_id) else {
            return false;
        };
        v.rider.take().is_some()
    }

    pub fn first_id(&self) -> Option<u64> {
        self.vehicles.keys().next().copied()
    }

    pub fn dismount_player(&mut self, player: &str) -> usize {
        let mut count = 0;
        for v in self.vehicles.values_mut() {
            if v.rider.as_deref() == Some(player) {
                v.rider = None;
                count += 1;
            }
        }
        count
    }

    pub fn steer(&mut self, runtime_id: u64, forward: f32, yaw_deg: f32) -> bool {
        let Some(v) = self.vehicles.get_mut(&runtime_id) else {
            return false;
        };
        v.yaw = yaw_deg;
        let rad = yaw_deg.to_radians();
        let spd = forward.clamp(-1.0, 1.0) * 0.22;
        v.vx = -rad.sin() * spd;
        v.vz = rad.cos() * spd;
        true
    }

    pub fn step(&mut self, store: &ChunkStore) -> Vec<VehicleEntity> {
        let ft = shared_fluid_table();
        let rail_id = block_state_hash_nbtx_props("minecraft:rail", &[]);
        let powered_rail_id = block_state_hash_nbtx_props("minecraft:golden_rail", &[]);
        let mut moved = Vec::new();

        for v in self.vehicles.values_mut() {
            let bx = v.x.floor() as i32;
            let by = v.y.floor() as i32;
            let bz = v.z.floor() as i32;
            let blk = store.get_block(bx, by, bz);

            match v.kind {
                VehicleKind::Boat => {
                    let in_water = matches!(ft.classify(blk), Some((FluidKind::Water, _)));
                    if in_water {
                        let above_water = matches!(
                            ft.classify(store.get_block(bx, by + 1, bz)),
                            Some((FluidKind::Water, _))
                        );
                        v.vy = if above_water { 0.04 } else { 0.0 };
                        v.vx *= 0.90;
                        v.vz *= 0.90;
                    } else {
                        v.vy = (v.vy - 0.04).max(-0.8);
                        v.vx *= 0.50;
                        v.vz *= 0.50;
                    }
                }
                VehicleKind::Minecart => {
                    if blk == powered_rail_id {
                        let rad = v.yaw.to_radians();
                        let dir_x = -rad.sin();
                        let dir_z = rad.cos();
                        v.vx = (v.vx + dir_x * 0.08).clamp(-0.40, 0.40);
                        v.vz = (v.vz + dir_z * 0.08).clamp(-0.40, 0.40);
                        v.vy = 0.0;
                    } else if blk == rail_id {
                        v.vy = 0.0;
                        v.vx *= 0.95;
                        v.vz *= 0.95;
                    } else {
                        v.vy = (v.vy - 0.04).max(-0.8);
                        v.vx *= 0.50;
                        v.vz *= 0.50;
                    }
                }
            }

            let nx = v.x + v.vx;
            let ny = v.y + v.vy;
            let nz = v.z + v.vz;
            let is_passable = |px: i32, py: i32, pz: i32| -> bool {
                let id = store.get_block(px, py, pz);
                !store.is_solid(px, py, pz)
                    || ft.classify(id).is_some()
                    || id == rail_id
                    || id == powered_rail_id
            };
            let mut changed = false;
            if is_passable(nx.floor() as i32, by, bz) {
                if (nx - v.x).abs() > 1e-4 {
                    v.x = nx;
                    changed = true;
                }
            } else {
                v.vx = 0.0;
            }
            if is_passable(bx, by, nz.floor() as i32) {
                if (nz - v.z).abs() > 1e-4 {
                    v.z = nz;
                    changed = true;
                }
            } else {
                v.vz = 0.0;
            }
            if is_passable(bx, ny.floor() as i32, bz) {
                if (ny - v.y).abs() > 1e-4 {
                    v.y = ny;
                    changed = true;
                }
            } else {
                v.vy = 0.0;
            }
            if changed {
                moved.push(v.clone());
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boat_floats_in_water_and_minecart_accelerates_on_powered_rail() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let ft = FluidTable::new();
        let water_id = ft.state_id(FluidKind::Water, 0);
        for x in 0..=8 {
            store.set_block(x, 64, 0, water_id);
        }
        let mut vw = VehicleWorld::new();
        let boat = vw.spawn(VehicleKind::Boat, 1.5, 64.0, 0.5).unwrap();
        assert!(vw.mount(boat.runtime_id, "Steve"));
        assert!(vw.steer(boat.runtime_id, 1.0, -90.0)); // +X
        let moved = vw.step(&store);
        assert!(!moved.is_empty());
        assert!(vw.get(boat.runtime_id).unwrap().x > 1.5);

        let powered = block_state_hash_nbtx_props("minecraft:golden_rail", &[]);
        for z in 0..=8 {
            store.set_block(10, 64, z, powered);
        }
        let cart = vw.spawn(VehicleKind::Minecart, 10.5, 64.0, 1.5).unwrap();
        let _ = vw.step(&store);
        assert!(vw.get(cart.runtime_id).unwrap().z > 1.5);
    }
}
