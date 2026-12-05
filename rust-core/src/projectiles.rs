use bytes::Bytes;

use crate::entities::{
    build_v2225_add_actor_bytes, build_v2225_move_actor_absolute_bytes, MobEntity,
};
use crate::world::ChunkStore;

pub const PROJECTILE_RUNTIME_ID_BASE: u64 = 20_000;
pub const MAX_PROJECTILES: usize = 128;
pub const ARROW_GRAVITY: f32 = 0.05;
pub const ARROW_DRAG: f32 = 0.99;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProjectileKind {
    #[default]
    Arrow,
    Trident,
    CrossbowBolt,
}

#[derive(Debug, Clone)]
pub struct Projectile {
    pub runtime_id: u64,
    pub shooter_entity_id: u64,
    pub kind: ProjectileKind,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub age_ticks: u16,
    pub in_ground: bool,
    pub loyalty_level: u8,
    pub impaling_level: u8,
    pub channeling: bool,
    pub piercing_remaining: u8,
    pub ignores_shield: bool,
    pub returning: bool,
    pub hit_entities: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct ProjectileMobHit {
    pub mob_runtime_id: u64,
    pub shooter_entity_id: u64,
    pub damage: f32,
    pub died: bool,
    pub mob_type: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vz: f32,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectileStepOutcome {
    pub moved: Vec<Projectile>,
    pub removed_runtime_ids: Vec<u64>,
    pub hit_mobs: Vec<ProjectileMobHit>,
    pub lightning_strikes: Vec<(f32, f32, f32)>,
}

#[derive(Debug, Clone, Default)]
pub struct CrossbowState {
    pub charged: bool,
    pub charge_ticks_remaining: u16,
}

impl CrossbowState {
    pub fn start_charge(&mut self, quick_charge_level: u8) {
        self.charged = false;
        self.charge_ticks_remaining = crate::enchanting::crossbow_charge_ticks(quick_charge_level);
    }

    pub fn tick_charge(&mut self) -> bool {
        if self.charged {
            return true;
        }
        if self.charge_ticks_remaining > 0 {
            self.charge_ticks_remaining -= 1;
        }
        if self.charge_ticks_remaining == 0 {
            self.charged = true;
        }
        self.charged
    }
}

fn is_aquatic_mob(entity_type: &str) -> bool {
    matches!(
        entity_type,
        "minecraft:drowned"
            | "minecraft:guardian"
            | "minecraft:elder_guardian"
            | "minecraft:squid"
            | "minecraft:glow_squid"
            | "minecraft:cod"
            | "minecraft:salmon"
            | "minecraft:pufferfish"
            | "minecraft:tropical_fish"
            | "minecraft:dolphin"
            | "minecraft:axolotl"
            | "minecraft:turtle"
    )
}

#[derive(Debug, Default)]
pub struct ProjectileWorld {
    projectiles: Vec<Projectile>,
    next_runtime_id: u64,
}

impl ProjectileWorld {
    pub fn new() -> Self {
        Self {
            projectiles: Vec::new(),
            next_runtime_id: PROJECTILE_RUNTIME_ID_BASE,
        }
    }

    pub fn len(&self) -> usize {
        self.projectiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.projectiles.is_empty()
    }

    pub fn list(&self) -> &[Projectile] {
        &self.projectiles
    }

    /// Spawnea una flecha en `ProjectileWorld`. Respeta el tope `MAX_PROJECTILES = 128`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_arrow(
        &mut self,
        shooter_entity_id: u64,
        x: f32,
        y: f32,
        z: f32,
        vx: f32,
        vy: f32,
        vz: f32,
    ) -> Option<Projectile> {
        if self.projectiles.len() >= MAX_PROJECTILES {
            let pos = self.projectiles.iter().position(|p| p.in_ground)?;
            self.projectiles.remove(pos);
        }
        let runtime_id = self.next_runtime_id.max(PROJECTILE_RUNTIME_ID_BASE);
        self.next_runtime_id = runtime_id.saturating_add(1);
        let horiz = (vx * vx + vz * vz).sqrt();
        let yaw = (-vx).atan2(vz).to_degrees();
        let pitch = (-vy).atan2(horiz.max(1e-6)).to_degrees();
        let proj = Projectile {
            runtime_id,
            shooter_entity_id,
            kind: ProjectileKind::Arrow,
            x,
            y,
            z,
            vx,
            vy,
            vz,
            yaw,
            pitch,
            age_ticks: 0,
            in_ground: false,
            loyalty_level: 0,
            impaling_level: 0,
            channeling: false,
            piercing_remaining: 0,
            ignores_shield: false,
            returning: false,
            hit_entities: Vec::new(),
        };
        self.projectiles.push(proj.clone());
        Some(proj)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_trident(
        &mut self,
        shooter_entity_id: u64,
        x: f32,
        y: f32,
        z: f32,
        vx: f32,
        vy: f32,
        vz: f32,
        loyalty_level: u8,
        impaling_level: u8,
        channeling: bool,
    ) -> Option<Projectile> {
        let mut p = self.spawn_arrow(shooter_entity_id, x, y, z, vx, vy, vz)?;
        p.kind = ProjectileKind::Trident;
        p.loyalty_level = loyalty_level.min(3);
        p.impaling_level = impaling_level.min(5);
        p.channeling = channeling;
        if let Some(last) = self.projectiles.last_mut() {
            *last = p.clone();
        }
        Some(p)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_crossbow(
        &mut self,
        shooter_entity_id: u64,
        x: f32,
        y: f32,
        z: f32,
        vx: f32,
        vy: f32,
        vz: f32,
        multishot: bool,
        piercing_level: u8,
    ) -> Vec<Projectile> {
        let angles_deg: &[f32] = if multishot {
            &[-10.0, 0.0, 10.0]
        } else {
            &[0.0]
        };
        let pierce = piercing_level.min(4);
        let mut spawned = Vec::with_capacity(angles_deg.len());
        for &deg in angles_deg {
            let rad = deg.to_radians();
            let rvx = vx * rad.cos() - vz * rad.sin();
            let rvz = vx * rad.sin() + vz * rad.cos();
            if let Some(mut p) = self.spawn_arrow(shooter_entity_id, x, y, z, rvx, vy, rvz) {
                p.kind = ProjectileKind::CrossbowBolt;
                p.piercing_remaining = if pierce > 0 { pierce + 1 } else { 0 };
                p.ignores_shield = pierce > 0;
                if let Some(last) = self.projectiles.last_mut() {
                    *last = p.clone();
                }
                spawned.push(p);
            }
        }
        spawned
    }

    /// Avanza 1 tick (20 TPS): gravedad (`vy -= 0.05`), drag (`0.99`), colisión con bloques sólidos y AABB de mobs.
    pub fn step(
        &mut self,
        store: &ChunkStore,
        entities: &mut crate::entities::EntityWorld,
    ) -> ProjectileStepOutcome {
        self.step_with_weather(store, entities, false, &[])
    }

    pub fn step_with_weather(
        &mut self,
        store: &ChunkStore,
        entities: &mut crate::entities::EntityWorld,
        is_thunderstorm: bool,
        shooter_positions: &[(u64, (f32, f32, f32))],
    ) -> ProjectileStepOutcome {
        let mut out = ProjectileStepOutcome::default();
        let mut kept = Vec::with_capacity(self.projectiles.len());

        for mut proj in self.projectiles.drain(..) {
            proj.age_ticks = proj.age_ticks.saturating_add(1);
            if proj.returning && proj.loyalty_level > 0 {
                if let Some(&(_, (sx, sy, sz))) = shooter_positions
                    .iter()
                    .find(|&&(id, _)| id == proj.shooter_entity_id)
                {
                    let dx = sx - proj.x;
                    let dy = (sy + 1.0) - proj.y;
                    let dz = sz - proj.z;
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    if dist <= 1.2 {
                        out.removed_runtime_ids.push(proj.runtime_id);
                        continue;
                    }
                    let spd = 0.6 + 0.2 * f32::from(proj.loyalty_level);
                    proj.x += (dx / dist.max(0.001)) * spd;
                    proj.y += (dy / dist.max(0.001)) * spd;
                    proj.z += (dz / dist.max(0.001)) * spd;
                    out.moved.push(proj.clone());
                    kept.push(proj);
                    continue;
                }
            }
            if proj.in_ground {
                if proj.kind == ProjectileKind::Trident && proj.loyalty_level > 0 {
                    proj.in_ground = false;
                    proj.returning = true;
                    kept.push(proj);
                    continue;
                }
                if proj.age_ticks > 200 {
                    out.removed_runtime_ids.push(proj.runtime_id);
                } else {
                    kept.push(proj);
                }
                continue;
            }
            if proj.age_ticks > 600 || proj.y < -80.0 {
                out.removed_runtime_ids.push(proj.runtime_id);
                continue;
            }

            proj.vy -= ARROW_GRAVITY;
            proj.vx *= ARROW_DRAG;
            proj.vy *= ARROW_DRAG;
            proj.vz *= ARROW_DRAG;

            let nx = proj.x + proj.vx;
            let ny = proj.y + proj.vy;
            let nz = proj.z + proj.vz;

            // 1) Colisión con AABB de mobs (`[x-0.45, x+0.45] x [y, y+1.9] x [z-0.45, z+0.45]`).
            let hit_mob_id = entities
                .list()
                .into_iter()
                .find(|m| {
                    !proj.hit_entities.contains(&m.runtime_id)
                        && nx >= m.x - 0.45
                        && nx <= m.x + 0.45
                        && ny >= m.y
                        && ny <= m.y + 1.9
                        && nz >= m.z - 0.45
                        && nz <= m.z + 0.45
                })
                .map(|m| m.runtime_id);

            if let Some(mob_id) = hit_mob_id {
                let speed = (proj.vx * proj.vx + proj.vy * proj.vy + proj.vz * proj.vz).sqrt();
                let mob_info = entities.get(mob_id);
                let mob_type = mob_info
                    .as_ref()
                    .map(|m| m.entity_type.clone())
                    .unwrap_or_else(|| "minecraft:zombie".to_string());
                let mut dmg = match proj.kind {
                    ProjectileKind::Trident => {
                        let base = 8.0;
                        let bonus = if is_aquatic_mob(&mob_type) {
                            2.5 * f32::from(proj.impaling_level)
                        } else {
                            0.0
                        };
                        base + bonus
                    }
                    ProjectileKind::CrossbowBolt => (speed * 2.5).clamp(4.0, 11.0),
                    ProjectileKind::Arrow => (speed * 2.0).clamp(1.0, 10.0),
                };
                if dmg < 1.0 {
                    dmg = 1.0;
                }
                if let Some((died, _rem)) = entities.damage_mob(mob_id, dmg) {
                    out.hit_mobs.push(ProjectileMobHit {
                        mob_runtime_id: mob_id,
                        shooter_entity_id: proj.shooter_entity_id,
                        damage: dmg,
                        died,
                        mob_type,
                        x: nx,
                        y: ny,
                        z: nz,
                        vx: proj.vx,
                        vz: proj.vz,
                    });
                }
                if proj.kind == ProjectileKind::Trident && proj.channeling && is_thunderstorm {
                    out.lightning_strikes.push((nx, ny, nz));
                }
                proj.hit_entities.push(mob_id);
                if proj.piercing_remaining > 1 {
                    proj.piercing_remaining -= 1;
                    proj.x = nx;
                    proj.y = ny;
                    proj.z = nz;
                    out.moved.push(proj.clone());
                    kept.push(proj);
                    continue;
                }
                if proj.kind == ProjectileKind::Trident && proj.loyalty_level > 0 {
                    proj.returning = true;
                    proj.x = nx;
                    proj.y = ny;
                    proj.z = nz;
                    out.moved.push(proj.clone());
                    kept.push(proj);
                    continue;
                }
                out.removed_runtime_ids.push(proj.runtime_id);
                continue;
            }

            // 2) Colisión con bloque sólido en `ChunkStore`.
            let bx = nx.floor() as i32;
            let by = ny.floor() as i32;
            let bz = nz.floor() as i32;
            if store.is_solid(bx, by, bz) {
                proj.x = nx;
                proj.y = ny;
                proj.z = nz;
                proj.vx = 0.0;
                proj.vy = 0.0;
                proj.vz = 0.0;
                proj.in_ground = true;
                out.moved.push(proj.clone());
                kept.push(proj);
                continue;
            }

            proj.x = nx;
            proj.y = ny;
            proj.z = nz;
            let horiz = (proj.vx * proj.vx + proj.vz * proj.vz).sqrt();
            proj.yaw = (-proj.vx).atan2(proj.vz).to_degrees();
            proj.pitch = (-proj.vy).atan2(horiz.max(1e-6)).to_degrees();
            out.moved.push(proj.clone());
            kept.push(proj);
        }

        self.projectiles = kept;
        out
    }
}

fn projectile_as_mob(proj: &Projectile) -> MobEntity {
    MobEntity {
        runtime_id: proj.runtime_id,
        entity_type: "minecraft:arrow".to_string(),
        x: proj.x,
        y: proj.y,
        z: proj.z,
        yaw: proj.yaw,
        health: 1.0,
        max_health: 1.0,
        tick_phase: 0,
        invuln_ticks: 0,
        attack_cooldown: 0,
        burn_ticks: 0,
    }
}

/// Construye `AddActorPacket (0x0d)` para `minecraft:arrow`.
pub fn build_v2225_add_arrow_bytes(proj: &Projectile) -> Bytes {
    build_v2225_add_actor_bytes(&projectile_as_mob(proj))
}

/// Construye `MoveActorAbsolutePacket` para `minecraft:arrow`.
pub fn build_v2225_move_arrow_bytes(proj: &Projectile) -> Bytes {
    build_v2225_move_actor_absolute_bytes(&projectile_as_mob(proj))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::EntityWorld;

    #[test]
    fn arrow_follows_parabolic_trajectory_and_stops_on_solid_block() {
        let store = ChunkStore::flat_for_test(0, 1, 2); // sólido en y <= 63
        let mut ew = EntityWorld::new();
        let mut pw = ProjectileWorld::new();

        let p = pw
            .spawn_arrow(1, 0.0, 66.0, 0.0, 0.8, 0.25, 0.0)
            .expect("spawn");
        assert!(p.runtime_id >= PROJECTILE_RUNTIME_ID_BASE);

        let mut hit_ground = false;
        let mut prev_x = 0.0f32;
        for _ in 0..80 {
            let res = pw.step(&store, &mut ew);
            if let Some(curr) = pw.list().first() {
                assert!(curr.x >= prev_x);
                prev_x = curr.x;
                if curr.in_ground {
                    hit_ground = true;
                    assert!(curr.y <= 64.0);
                    break;
                }
            }
            let _ = res;
        }
        assert!(
            hit_ground,
            "la flecha debe caer por gravedad y clavarse en el suelo"
        );
    }

    #[test]
    fn arrow_hits_mob_aabb_scales_damage_and_despawns() {
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let mut ew = EntityWorld::new();
        let mob = ew.spawn_mob("minecraft:zombie", 3.0, 64.0, 0.0).unwrap();
        let mut pw = ProjectileWorld::new();

        let p = pw
            .spawn_arrow(1, 0.0, 65.0, 0.0, 1.5, 0.0, 0.0)
            .expect("spawn");
        let mut hit = false;
        for _ in 0..10 {
            let res = pw.step(&store, &mut ew);
            if !res.hit_mobs.is_empty() {
                assert_eq!(res.hit_mobs[0].mob_runtime_id, mob.runtime_id);
                assert!(res.hit_mobs[0].damage >= 2.0);
                assert!(res.removed_runtime_ids.contains(&p.runtime_id));
                hit = true;
                break;
            }
        }
        assert!(hit, "la flecha debe impactar al mob y emitir RemoveActor");
        assert!(pw.is_empty());
    }

    #[test]
    fn trident_loyalty_channeling_impaling_and_crossbow_multishot_piercing_work() {
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let mut ew = EntityWorld::new();
        let drowned = ew.spawn_mob("minecraft:drowned", 1.5, 64.0, 0.0).unwrap();
        let mut pw = ProjectileWorld::new();

        // Tridente con Loyalty 3 + Impaling 5 + Channeling en tormenta
        let trident = pw
            .spawn_trident(99, 0.0, 65.0, 0.0, 1.5, 0.0, 0.0, 3, 5, true)
            .expect("trident");
        let mut got_lightning = false;
        let mut returned = false;
        for _ in 0..15 {
            let res = pw.step_with_weather(&store, &mut ew, true, &[(99, (0.0, 64.0, 0.0))]);
            if !res.hit_mobs.is_empty() {
                assert_eq!(res.hit_mobs[0].mob_runtime_id, drowned.runtime_id);
                assert_eq!(res.hit_mobs[0].damage, 8.0 + 12.5); // Impaling 5 vs drowned
            }
            if !res.lightning_strikes.is_empty() {
                got_lightning = true;
            }
            if res.removed_runtime_ids.contains(&trident.runtime_id) {
                returned = true;
                break;
            }
        }
        assert!(got_lightning);
        assert!(returned);

        // Ballesta Quick Charge + Multishot (-10, 0, +10) + Piercing
        let mut cb = CrossbowState::default();
        cb.start_charge(3);
        assert_eq!(cb.charge_ticks_remaining, 10);
        for _ in 0..10 {
            let _ = cb.tick_charge();
        }
        assert!(cb.charged);

        let bolts = pw.spawn_crossbow(99, 0.0, 65.0, 0.0, 1.5, 0.0, 0.0, true, 2);
        assert_eq!(bolts.len(), 3);
        assert!(bolts[0].ignores_shield);
        assert_eq!(bolts[0].piercing_remaining, 3); // level + 1

        // Riptide
        let vel = crate::enchanting::riptide_launch_velocity(3, true, (0.0, 1.0, 0.0));
        assert!(vel.is_some());
        assert!(crate::enchanting::riptide_launch_velocity(3, false, (0.0, 1.0, 0.0)).is_none());
    }
}
