use crate::world::ChunkStore;

pub const MAX_FALLING_BLOCKS: usize = 64;
pub const FALLING_GRAVITY: f32 = 0.04;
pub const FALLING_RUNTIME_ID_BASE: u64 = 30_000;

#[derive(Debug, Clone)]
pub struct FallingBlock {
    pub runtime_id: u64,
    pub block_runtime_id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vy: f32,
}

#[derive(Debug, Clone, Default)]
pub struct FallingStepOutcome {
    pub moved: Vec<FallingBlock>,
    pub landed: Vec<((i32, i32, i32), u32, u64)>,
}

#[derive(Debug, Default)]
pub struct FallingBlockWorld {
    blocks: Vec<FallingBlock>,
    next_runtime_id: u64,
}

impl FallingBlockWorld {
    pub fn new() -> Self {
        Self {
            blocks: Vec::new(),
            next_runtime_id: FALLING_RUNTIME_ID_BASE,
        }
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Activa una entidad `FallingBlock` si `block_runtime_id` es `sand`/`gravel` y no tiene soporte debajo.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_if_unsupported(
        &mut self,
        store: &mut ChunkStore,
        x: i32,
        y: i32,
        z: i32,
        block_runtime_id: u32,
        sand_id: u32,
        gravel_id: u32,
    ) -> Option<FallingBlock> {
        if block_runtime_id != sand_id && block_runtime_id != gravel_id {
            return None;
        }
        if y <= -63 || store.is_solid(x, y - 1, z) {
            return None;
        }
        if self.blocks.len() >= MAX_FALLING_BLOCKS {
            return None;
        }
        store.set_block(x, y, z, store.air_id());
        let rid = self.next_runtime_id.max(FALLING_RUNTIME_ID_BASE);
        self.next_runtime_id = rid.saturating_add(1);
        let fb = FallingBlock {
            runtime_id: rid,
            block_runtime_id,
            x: x as f32 + 0.5,
            y: y as f32,
            z: z as f32 + 0.5,
            vy: 0.0,
        };
        self.blocks.push(fb.clone());
        Some(fb)
    }

    /// Al romper `(x, y, z)`, revisa hacia arriba `y + 1..` si hay arena/grava sin soporte y las convierte en `FallingBlock`.
    pub fn trigger_column_above(
        &mut self,
        store: &mut ChunkStore,
        x: i32,
        y: i32,
        z: i32,
        sand_id: u32,
        gravel_id: u32,
    ) -> Vec<(i32, i32, i32)> {
        self.trigger_column_above_spawned(store, x, y, z, sand_id, gravel_id)
            .into_iter()
            .map(|(pos, _)| pos)
            .collect()
    }

    pub fn trigger_column_above_spawned(
        &mut self,
        store: &mut ChunkStore,
        x: i32,
        y: i32,
        z: i32,
        sand_id: u32,
        gravel_id: u32,
    ) -> Vec<((i32, i32, i32), FallingBlock)> {
        let mut spawned = Vec::new();
        for cy in (y + 1)..=319 {
            let bid = store.get_block(x, cy, z);
            if bid != sand_id && bid != gravel_id {
                break;
            }
            if let Some(fb) = self.spawn_if_unsupported(store, x, cy, z, bid, sand_id, gravel_id) {
                spawned.push(((x, cy, z), fb));
            } else {
                break;
            }
        }
        spawned
    }

    /// Avanza 1 tick (20 TPS): `vy -= 0.04`, y al impactar un bloque sólido asienta el bloque en `store`.
    pub fn step(&mut self, store: &mut ChunkStore) -> FallingStepOutcome {
        let mut out = FallingStepOutcome::default();
        let mut kept = Vec::with_capacity(self.blocks.len());

        for mut fb in self.blocks.drain(..) {
            fb.vy = (fb.vy - FALLING_GRAVITY).max(-2.0);
            let next_y = fb.y + fb.vy;
            let bx = fb.x.floor() as i32;
            let bz = fb.z.floor() as i32;
            let check_y = next_y.floor() as i32;

            if next_y <= -63.0 || store.is_solid(bx, check_y, bz) {
                let mut land_y = if next_y <= -63.0 { -63 } else { check_y + 1 };
                while land_y < 319 && store.is_solid(bx, land_y, bz) {
                    land_y += 1;
                }
                store.set_block(bx, land_y, bz, fb.block_runtime_id);
                out.landed
                    .push(((bx, land_y, bz), fb.block_runtime_id, fb.runtime_id));
            } else {
                fb.y = next_y;
                out.moved.push(fb.clone());
                kept.push(fb);
            }
        }

        self.blocks = kept;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sand_falls_with_gravity_and_lands_on_solid_floor() {
        const SAND: u32 = 12;
        const GRAVEL: u32 = 13;
        let mut store = ChunkStore::flat_for_test(0, 1, 2); // sólido en y <= 63
        let mut fbw = FallingBlockWorld::new();

        store.set_block(0, 68, 4, SAND);
        let fb = fbw
            .spawn_if_unsupported(&mut store, 0, 68, 4, SAND, SAND, GRAVEL)
            .expect("debe iniciar caída");
        assert_eq!(fb.block_runtime_id, SAND);
        assert_eq!(store.get_block(0, 68, 4), 0);

        let mut landed = false;
        for _ in 0..40 {
            let res = fbw.step(&mut store);
            if !res.landed.is_empty() {
                assert_eq!(res.landed[0].0, (0, 64, 4));
                assert_eq!(res.landed[0].1, SAND);
                landed = true;
                break;
            }
        }
        assert!(landed, "la arena debe aterrizar en (0, 64, 4)");
        assert_eq!(store.get_block(0, 64, 4), SAND);
        assert!(fbw.is_empty());
    }
}
