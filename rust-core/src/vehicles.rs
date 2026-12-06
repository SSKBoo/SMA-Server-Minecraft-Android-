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

impl VehicleEntity {
    pub fn half_extent_xz(&self) -> f32 {
        match self.kind {
            VehicleKind::Boat => 0.68,
            VehicleKind::Minecart => 0.49,
        }
    }

    pub fn height(&self) -> f32 {
        match self.kind {
            VehicleKind::Boat => 0.56,
            VehicleKind::Minecart => 0.70,
        }
    }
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

    /// Desmonta al jugador buscando una posición libre de 2 bloques de alto sin atascarlo en sólidos.
    pub fn safe_dismount(
        &mut self,
        runtime_id: u64,
        store: &ChunkStore,
    ) -> Option<(f32, f32, f32)> {
        let v = self.vehicles.get_mut(&runtime_id)?;
        v.rider.take()?;
        let candidates = [
            (0.0f32, 0.5f32, 0.0f32),
            (1.0, 0.0, 0.0),
            (-1.0, 0.0, 0.0),
            (0.0, 0.0, 1.0),
            (0.0, 0.0, -1.0),
            (0.0, 1.0, 0.0),
            (1.0, 1.0, 0.0),
            (-1.0, 1.0, 0.0),
            (0.0, 1.0, 1.0),
            (0.0, 1.0, -1.0),
        ];
        for (ox, oy, oz) in candidates {
            let cx = v.x + ox;
            let cy = v.y + oy;
            let cz = v.z + oz;
            let bx = cx.floor() as i32;
            let by = cy.floor() as i32;
            let bz = cz.floor() as i32;
            if !store.is_solid(bx, by, bz) && !store.is_solid(bx, by + 1, bz) {
                return Some((cx, cy, cz));
            }
        }
        Some((v.x, v.y + 2.0, v.z))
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
        self.step_with_entities(store, &[])
    }

    /// Avanza la física de vehículos con colisión AABB contra bloques sólidos y entidades externas `(x, y, z, half_extent)`.
    pub fn step_with_entities(
        &mut self,
        store: &ChunkStore,
        entity_aabbs: &[(f32, f32, f32, f32)],
    ) -> Vec<VehicleEntity> {
        let ft = shared_fluid_table();
        let rail_id = block_state_hash_nbtx_props("minecraft:rail", &[]);
        let powered_rail_id = block_state_hash_nbtx_props("minecraft:golden_rail", &[]);
        let mut moved = Vec::new();
        let ids: Vec<u64> = self.vehicles.keys().copied().collect();

        for id in ids {
            let other_vehicles: Vec<(f32, f32, f32, f32)> = self
                .vehicles
                .iter()
                .filter(|(&oid, _)| oid != id)
                .map(|(_, ov)| (ov.x, ov.y, ov.z, ov.half_extent_xz()))
                .collect();

            let Some(v) = self.vehicles.get_mut(&id) else {
                continue;
            };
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
                        v.vx *= 0.94;
                        v.vz *= 0.94;
                    } else {
                        v.vy = (v.vy - 0.04).max(-0.8);
                        v.vx *= 0.50;
                        v.vz *= 0.50;
                    }
                }
            }
            if v.vx.abs() < 0.002 {
                v.vx = 0.0;
            }
            if v.vz.abs() < 0.002 {
                v.vz = 0.0;
            }

            let half = v.half_extent_xz();
            let height = v.height();
            let is_passable_block = |px: i32, py: i32, pz: i32| -> bool {
                let bid = store.get_block(px, py, pz);
                !store.is_solid(px, py, pz)
                    || ft.classify(bid).is_some()
                    || bid == rail_id
                    || bid == powered_rail_id
            };
            let aabb_free = |cx: f32, cy: f32, cz: f32| -> bool {
                let min_x = (cx - half).floor() as i32;
                let max_x = (cx + half).floor() as i32;
                let min_y = cy.floor() as i32;
                let max_y = (cy + height - 0.05).floor() as i32;
                let min_z = (cz - half).floor() as i32;
                let max_z = (cz + half).floor() as i32;
                for ix in min_x..=max_x {
                    for iy in min_y..=max_y {
                        for iz in min_z..=max_z {
                            if !is_passable_block(ix, iy, iz) {
                                return false;
                            }
                        }
                    }
                }
                for &(ex, ey, ez, e_half) in entity_aabbs.iter().chain(other_vehicles.iter()) {
                    if (cx - ex).abs() < (half + e_half)
                        && (cz - ez).abs() < (half + e_half)
                        && (cy - ey).abs() < 1.2
                    {
                        return false;
                    }
                }
                true
            };

            let nx = v.x + v.vx;
            let ny = v.y + v.vy;
            let nz = v.z + v.vz;
            let mut changed = false;
            if aabb_free(nx, v.y, v.z) {
                if (nx - v.x).abs() > 1e-4 {
                    v.x = nx;
                    changed = true;
                }
            } else {
                v.vx = 0.0;
            }
            if aabb_free(v.x, v.y, nz) {
                if (nz - v.z).abs() > 1e-4 {
                    v.z = nz;
                    changed = true;
                }
            } else {
                v.vz = 0.0;
            }
            if aabb_free(v.x, ny, v.z) {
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

    #[test]
    fn vehicle_aabb_collision_braking_and_safe_dismount_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let rail = block_state_hash_nbtx_props("minecraft:rail", &[]);
        store.set_block(4, 64, 4, rail);
        store.set_block(4, 64, 5, 1); // Muro sólido delante
        store.set_block(4, 65, 5, 1);

        let mut vw = VehicleWorld::new();
        let cart = vw.spawn(VehicleKind::Minecart, 4.5, 64.0, 4.3).unwrap();
        assert!(vw.mount(cart.runtime_id, "Alex"));
        assert!(vw.steer(cart.runtime_id, 1.0, 0.0)); // +Z hacia el muro

        // Colisión contra entidad externa bloquea el avance
        let _ = vw.step_with_entities(&store, &[(4.5, 64.0, 4.9, 0.4)]);
        assert!((vw.get(cart.runtime_id).unwrap().z - 4.3).abs() < 1e-4);

        // Desmontaje seguro evita el muro sólido y coloca al jugador en espacio libre
        let pos = vw.safe_dismount(cart.runtime_id, &store).unwrap();
        let bx = pos.0.floor() as i32;
        let by = pos.1.floor() as i32;
        let bz = pos.2.floor() as i32;
        assert!(!store.is_solid(bx, by, bz) && !store.is_solid(bx, by + 1, bz));
    }
}
