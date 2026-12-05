use crate::world::ChunkStore;
use bytes::Bytes;
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;

pub const MAX_ENTITIES: usize = 128;
pub const HOSTILE_CHASE_RANGE: f32 = 16.0;
pub const HOSTILE_ATTACK_RANGE: f32 = 2.0;
pub const HOSTILE_CHASE_SPEED: f32 = 0.23;
pub const HOSTILE_ATTACK_COOLDOWN_TICKS: u8 = 20;
pub const SUNLIGHT_BURN_INTERVAL_TICKS: u8 = 20;

/// Entidad/mob del servidor (P2 + Ola 4 IA hostil).
#[derive(Debug, Clone, PartialEq)]
pub struct MobEntity {
    pub runtime_id: u64,
    pub entity_type: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub health: f32,
    pub max_health: f32,
    pub tick_phase: u64,
    pub invuln_ticks: u8,
    pub attack_cooldown: u8,
    pub burn_ticks: u8,
}

impl MobEntity {
    pub fn is_hostile(&self) -> bool {
        matches!(
            self.entity_type.as_str(),
            "minecraft:zombie"
                | "minecraft:skeleton"
                | "minecraft:creeper"
                | "minecraft:spider"
                | "minecraft:enderman"
                | "minecraft:blaze"
                | "minecraft:ghast"
                | "minecraft:wither_skeleton"
                | "minecraft:shulker"
                | "minecraft:pillager"
                | "minecraft:vindicator"
                | "minecraft:evoker"
                | "minecraft:ravager"
                | "minecraft:guardian"
                | "minecraft:elder_guardian"
                | "minecraft:drowned"
                | "minecraft:creaking"
                | "minecraft:breeze"
                | "minecraft:bogged"
                | "minecraft:phantom"
        )
    }

    pub fn is_aquatic(&self) -> bool {
        matches!(
            self.entity_type.as_str(),
            "minecraft:squid"
                | "minecraft:glow_squid"
                | "minecraft:cod"
                | "minecraft:salmon"
                | "minecraft:tropical_fish"
                | "minecraft:pufferfish"
                | "minecraft:dolphin"
                | "minecraft:turtle"
                | "minecraft:guardian"
                | "minecraft:elder_guardian"
                | "minecraft:drowned"
        )
    }

    pub fn is_hostile_at(&self, world_time: i32) -> bool {
        match self.entity_type.as_str() {
            "minecraft:spider" => (13_000..=23_000).contains(&world_time.rem_euclid(24_000)),
            "minecraft:enderman" | "minecraft:piglin" => false,
            _ => self.is_hostile(),
        }
    }

    pub fn attack_damage(&self) -> f32 {
        match self.entity_type.as_str() {
            "minecraft:zombie" => 3.0,
            "minecraft:skeleton" | "minecraft:spider" => 2.0,
            "minecraft:enderman" => 7.0,
            "minecraft:blaze" => 5.0,
            "minecraft:ghast" => 6.0,
            "minecraft:wither_skeleton" => 8.0,
            "minecraft:shulker" | "minecraft:wolf" => 4.0,
            "minecraft:pillager" | "minecraft:bogged" => 4.0,
            "minecraft:vindicator" => 9.0,
            "minecraft:evoker" | "minecraft:guardian" => 6.0,
            "minecraft:drowned" | "minecraft:creaking" => 3.0,
            "minecraft:ravager" => 12.0,
            "minecraft:elder_guardian" => 8.0,
            "minecraft:breeze" => 3.0,
            "minecraft:phantom" => 6.0,
            _ => 0.0,
        }
    }

    pub fn attack_effect(&self) -> Option<(crate::effects::EffectKind, u32)> {
        match self.entity_type.as_str() {
            "minecraft:wither_skeleton" => Some((crate::effects::EffectKind::Wither, 200)),
            "minecraft:shulker" => Some((crate::effects::EffectKind::Levitation, 200)),
            "minecraft:bogged" => Some((crate::effects::EffectKind::Poison, 80)),
            "minecraft:elder_guardian" => Some((crate::effects::EffectKind::MiningFatigue, 6000)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CreeperExplosion {
    pub mob_runtime_id: u64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub radius: f32,
    pub destroyed_blocks: Vec<(i32, i32, i32)>,
}

#[derive(Debug, Clone)]
pub struct MobAttackEvent {
    pub mob_runtime_id: u64,
    pub mob_xz: (f32, f32),
    pub target_peer: SocketAddr,
    pub damage: f32,
}

#[derive(Debug, Clone)]
pub struct MobRangedAttackEvent {
    pub mob_runtime_id: u64,
    pub shooter_type: String,
    pub origin: (f32, f32, f32),
    pub target_peer: SocketAddr,
    pub target_pos: (f32, f32, f32),
}

#[derive(Debug, Default)]
pub struct MobTickResult {
    pub moved: Vec<MobEntity>,
    pub attacks: Vec<MobAttackEvent>,
    pub ranged_attacks: Vec<MobRangedAttackEvent>,
    pub hurt_ids: Vec<u64>,
    pub died_mobs: Vec<MobEntity>,
    pub spawned_mobs: Vec<MobEntity>,
    pub explosions: Vec<CreeperExplosion>,
}

#[derive(Debug, Default)]
pub struct EntityWorld {
    next_id: u64,
    entities: HashMap<u64, MobEntity>,
    creeper_fuses: HashMap<u64, u8>,
    love_ticks: HashMap<u64, u16>,
    baby_ticks: HashMap<u64, u16>,
    breed_cooldown: HashMap<u64, u16>,
    tamed_by: HashMap<u64, String>,
    saddled: HashSet<u64>,
    path_cache: crate::pathfinding::PathCache,
    player_looks: HashMap<SocketAddr, (f32, f32, f32)>,
    enderman_aggro: HashSet<u64>,
}

fn shared_fluid_table() -> &'static crate::fluids::FluidTable {
    static FT: std::sync::OnceLock<crate::fluids::FluidTable> = std::sync::OnceLock::new();
    FT.get_or_init(crate::fluids::FluidTable::new)
}

impl EntityWorld {
    pub fn new() -> Self {
        Self {
            next_id: 1000,
            entities: HashMap::new(),
            creeper_fuses: HashMap::new(),
            love_ticks: HashMap::new(),
            baby_ticks: HashMap::new(),
            breed_cooldown: HashMap::new(),
            tamed_by: HashMap::new(),
            saddled: HashSet::new(),
            path_cache: crate::pathfinding::PathCache::default(),
            player_looks: HashMap::new(),
            enderman_aggro: HashSet::new(),
        }
    }

    pub fn set_player_look(&mut self, addr: SocketAddr, yaw_deg: f32, pitch_deg: f32) {
        let yaw = yaw_deg.to_radians();
        let pitch = pitch_deg.to_radians();
        let cp = pitch.cos();
        let dir = (-yaw.sin() * cp, -pitch.sin(), yaw.cos() * cp);
        self.player_looks.insert(addr, dir);
    }

    pub fn is_creaking_watched(
        &self,
        mob: &MobEntity,
        players: &[(SocketAddr, f32, f32, f32, bool)],
    ) -> bool {
        Self::is_creaking_watched_with(&self.player_looks, mob, players)
    }

    fn is_creaking_watched_with(
        player_looks: &HashMap<SocketAddr, (f32, f32, f32)>,
        mob: &MobEntity,
        players: &[(SocketAddr, f32, f32, f32, bool)],
    ) -> bool {
        if mob.entity_type != "minecraft:creaking" {
            return false;
        }
        for &(addr, px, py, pz, dead) in players {
            if dead {
                continue;
            }
            let Some(&(lx, ly, lz)) = player_looks.get(&addr) else {
                continue;
            };
            let dx = mob.x - px;
            let dy = mob.y - py;
            let dz = mob.z - pz;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > 0.01 && dist <= 32.0 {
                let dot = (dx * lx + dy * ly + dz * lz) / dist;
                if dot > 0.65 {
                    return true;
                }
            }
        }
        false
    }

    pub fn spawn_mob(&mut self, entity_type: &str, x: f32, y: f32, z: f32) -> Option<MobEntity> {
        if self.entities.len() >= MAX_ENTITIES {
            return None;
        }
        if self.next_id < 1000 {
            self.next_id = 1000;
        }
        let id = self.next_id;
        self.next_id += 1;
        let max_hp = match entity_type {
            "minecraft:cow" | "minecraft:pig" => 10.0,
            "minecraft:sheep" | "minecraft:wolf" => 8.0,
            "minecraft:chicken" => 4.0,
            "minecraft:ghast" => 10.0,
            "minecraft:spider" | "minecraft:piglin" => 16.0,
            "minecraft:horse" => 22.0,
            "minecraft:shulker" => 30.0,
            "minecraft:enderman" => 40.0,
            "minecraft:zombie"
            | "minecraft:skeleton"
            | "minecraft:creeper"
            | "minecraft:villager"
            | "minecraft:blaze"
            | "minecraft:wither_skeleton" => 20.0,
            _ => 20.0,
        };
        let mob = MobEntity {
            runtime_id: id,
            entity_type: entity_type.to_string(),
            x,
            y,
            z,
            yaw: 0.0,
            health: max_hp,
            max_health: max_hp,
            tick_phase: id,
            invuln_ticks: 0,
            attack_cooldown: 0,
            burn_ticks: 0,
        };
        self.entities.insert(id, mob.clone());
        Some(mob)
    }

    /// Siembra mobs pasivos iniciales si el mundo está vacío.
    pub fn ensure_starter_mobs(&mut self) {
        if !self.entities.is_empty() {
            return;
        }
        let _ = self.spawn_mob("minecraft:cow", 6.5, 64.0, 6.5);
        let _ = self.spawn_mob("minecraft:pig", -5.5, 64.0, 7.5);
        let _ = self.spawn_mob("minecraft:sheep", 8.5, 64.0, -4.5);
    }

    pub fn list(&self) -> Vec<MobEntity> {
        self.entities.values().cloned().collect()
    }

    pub fn get(&self, runtime_id: u64) -> Option<MobEntity> {
        self.entities.get(&runtime_id).cloned()
    }

    /// Aplica daño a una entidad respetando `invuln_ticks`; devuelve `(entidad_murió, salud_restante)`.
    pub fn damage_mob(&mut self, runtime_id: u64, amount: f32) -> Option<(bool, f32)> {
        self.damage_mob_with_store(runtime_id, amount, None)
    }

    /// Aplica daño con acceso opcional a `ChunkStore` (para teletransporte de `minecraft:enderman`).
    pub fn damage_mob_with_store(
        &mut self,
        runtime_id: u64,
        amount: f32,
        store: Option<&ChunkStore>,
    ) -> Option<(bool, f32)> {
        if !amount.is_finite() || amount <= 0.0 {
            return None;
        }
        let mob = self.entities.get_mut(&runtime_id)?;
        if mob.invuln_ticks > 0 {
            return None;
        }
        mob.health = (mob.health - amount).max(0.0);
        mob.invuln_ticks = 10;
        let dead = mob.health <= 0.0;
        let rem = mob.health;
        let is_enderman = mob.entity_type == "minecraft:enderman";
        if dead {
            self.entities.remove(&runtime_id);
            self.creeper_fuses.remove(&runtime_id);
            self.love_ticks.remove(&runtime_id);
            self.path_cache.remove_mob(runtime_id);
        } else if is_enderman {
            let _ = self.teleport_enderman(runtime_id, store);
        }
        Some((dead, rem))
    }

    /// Teletransporta un `minecraft:enderman` a suelo sólido aleatorio dentro de `±6` bloques.
    pub fn teleport_enderman(
        &mut self,
        runtime_id: u64,
        store: Option<&ChunkStore>,
    ) -> Option<(f32, f32, f32)> {
        let mob = self.entities.get_mut(&runtime_id)?;
        let seed = mob
            .runtime_id
            .wrapping_mul(6364136223846793005)
            .wrapping_add(mob.tick_phase);
        for attempt in 0..16u64 {
            let h = seed.wrapping_add(attempt.wrapping_mul(1442695040888963407));
            let dx = ((h % 13) as i32) - 6;
            let dz = (((h >> 8) % 13) as i32) - 6;
            if dx == 0 && dz == 0 {
                continue;
            }
            let nx = mob.x + dx as f32;
            let nz = mob.z + dz as f32;
            let ny = if let Some(s) = store {
                Self::resolve_step_y_max(s, nx, mob.y, nz, 3)
            } else {
                Some(mob.y)
            };
            if let Some(y_ok) = ny {
                mob.x = nx;
                mob.y = y_ok;
                mob.z = nz;
                mob.tick_phase = mob.tick_phase.wrapping_add(1);
                return Some((mob.x, mob.y, mob.z));
            }
        }
        None
    }

    /// Alimenta un animal (`cow`/`pig`/`sheep`/`chicken`); si hay otro adulto cercano en celo, genera una cría respetando `MAX_ENTITIES`.
    pub fn feed_animal(&mut self, runtime_id: u64) -> Option<MobEntity> {
        if self.baby_ticks.get(&runtime_id).copied().unwrap_or(0) > 0
            || self.breed_cooldown.get(&runtime_id).copied().unwrap_or(0) > 0
        {
            return None;
        }
        let (etype, ax, ay, az) = {
            let m = self.entities.get(&runtime_id)?;
            if !matches!(
                m.entity_type.as_str(),
                "minecraft:cow" | "minecraft:pig" | "minecraft:sheep" | "minecraft:chicken"
            ) {
                return None;
            }
            (m.entity_type.clone(), m.x, m.y, m.z)
        };
        self.love_ticks.insert(runtime_id, 600);

        let partner_id = self
            .entities
            .values()
            .find(|other| {
                other.runtime_id != runtime_id
                    && other.entity_type == etype
                    && self.baby_ticks.get(&other.runtime_id).copied().unwrap_or(0) == 0
                    && self
                        .breed_cooldown
                        .get(&other.runtime_id)
                        .copied()
                        .unwrap_or(0)
                        == 0
                    && self.love_ticks.get(&other.runtime_id).copied().unwrap_or(0) > 0
                    && (other.x - ax).hypot(other.z - az) <= 6.0
            })
            .map(|o| o.runtime_id);

        if let Some(pid) = partner_id {
            self.love_ticks.remove(&runtime_id);
            self.love_ticks.remove(&pid);
            self.breed_cooldown.insert(runtime_id, 6000);
            self.breed_cooldown.insert(pid, 6000);
            if let Some(baby) = self.spawn_mob(&etype, ax + 0.5, ay, az + 0.5) {
                self.baby_ticks.insert(baby.runtime_id, 24_000);
                return Some(baby);
            }
        }
        None
    }

    pub fn is_baby(&self, runtime_id: u64) -> bool {
        self.baby_ticks.get(&runtime_id).copied().unwrap_or(0) > 0
    }

    /// Domestica un lobo (`minecraft:wolf`) con hueso y sube su vida máxima a 20 HP.
    pub fn tame_wolf(&mut self, runtime_id: u64, owner: &str) -> bool {
        let Some(mob) = self.entities.get_mut(&runtime_id) else {
            return false;
        };
        if mob.entity_type != "minecraft:wolf" {
            return false;
        }
        mob.max_health = 20.0;
        mob.health = 20.0;
        self.tamed_by.insert(runtime_id, owner.to_string());
        true
    }

    /// Domestica un caballo (`minecraft:horse`) y opcionalmente equipa silla de montar.
    pub fn tame_and_saddle_horse(&mut self, runtime_id: u64, owner: &str, saddle: bool) -> bool {
        let Some(mob) = self.entities.get(&runtime_id) else {
            return false;
        };
        if mob.entity_type != "minecraft:horse" {
            return false;
        }
        self.tamed_by.insert(runtime_id, owner.to_string());
        if saddle {
            self.saddled.insert(runtime_id);
        }
        true
    }

    pub fn tamed_owner(&self, runtime_id: u64) -> Option<&str> {
        self.tamed_by.get(&runtime_id).map(String::as_str)
    }

    pub fn is_saddled(&self, runtime_id: u64) -> bool {
        self.saddled.contains(&runtime_id)
    }

    /// Trueque con Piglin usando `gold_ingot`: devuelve `(item_network_id, count)`.
    pub fn barter_piglin(&self, runtime_id: u64, roll: u32) -> Option<(i32, u16)> {
        let mob = self.entities.get(&runtime_id)?;
        if mob.entity_type != "minecraft:piglin" {
            return None;
        }
        let table = [
            (368, 2), // ender_pearl
            (49, 1),  // obsidian
            (505, 2), // crying_obsidian
            (385, 1), // fire_charge
            (88, 4),  // soul_sand
            (348, 4), // glowstone_dust
        ];
        Some(table[(roll as usize) % table.len()])
    }

    /// Avanza un paso de IA simple (deambular determinista en torno al punto actual).
    pub fn tick_wander(&mut self, tick: u64) -> Vec<MobEntity> {
        let mut moved = Vec::new();
        for mob in self.entities.values_mut() {
            if mob.invuln_ticks > 0 {
                mob.invuln_ticks -= 1;
            }
            if !(tick + mob.tick_phase).is_multiple_of(20) {
                continue;
            }
            let angle = ((tick + mob.tick_phase * 7) % 360) as f32 * std::f32::consts::PI / 180.0;
            mob.x += angle.cos() * 0.35;
            mob.z += angle.sin() * 0.35;
            mob.yaw = angle.to_degrees();
            moved.push(mob.clone());
        }
        moved
    }

    fn is_solid(store: &ChunkStore, x: i32, y: i32, z: i32) -> bool {
        let b = store.get_block(x, y, z);
        b != 0 && b != store.air_id()
    }

    fn has_solid_roof(store: &ChunkStore, x: f32, y: f32, z: f32) -> bool {
        let bx = x.floor() as i32;
        let bz = z.floor() as i32;
        let start_y = y.floor() as i32 + 2;
        let end_y = (start_y + 16).min(319);
        for cy in start_y..=end_y {
            if Self::is_solid(store, bx, cy, bz) {
                return true;
            }
        }
        false
    }

    fn resolve_step_y_max(
        store: &ChunkStore,
        x: f32,
        cur_y: f32,
        z: f32,
        max_step: i32,
    ) -> Option<f32> {
        let bx = x.floor() as i32;
        let bz = z.floor() as i32;
        let by = cur_y.floor() as i32;
        if !Self::is_solid(store, bx, by, bz) && !Self::is_solid(store, bx, by + 1, bz) {
            if Self::is_solid(store, bx, by - 1, bz) {
                return Some(by as f32);
            }
            if !Self::is_solid(store, bx, by - 1, bz) && Self::is_solid(store, bx, by - 2, bz) {
                return Some((by - 1) as f32);
            }
            return Some(cur_y);
        }
        for step in 1..=max_step {
            if !Self::is_solid(store, bx, by + step, bz)
                && !Self::is_solid(store, bx, by + step + 1, bz)
            {
                return Some((by + step) as f32);
            }
        }
        None
    }

    fn resolve_step_y(store: &ChunkStore, x: f32, cur_y: f32, z: f32) -> Option<f32> {
        Self::resolve_step_y_max(store, x, cur_y, z, 1)
    }

    /// Mueve una entidad un paso hacia `target` respetando colisión/escalón de 1 bloque.
    pub fn step_toward_target(
        &mut self,
        runtime_id: u64,
        target: (f32, f32, f32),
        speed: f32,
        store: &ChunkStore,
    ) -> Option<MobEntity> {
        let mob = self.entities.get_mut(&runtime_id)?;
        let dx = target.0 - mob.x;
        let dz = target.2 - mob.z;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist <= 0.15 {
            return None;
        }
        let step = speed.clamp(0.05, dist);
        let nx = mob.x + (dx / dist) * step;
        let nz = mob.z + (dz / dist) * step;
        let ny = Self::resolve_step_y(store, nx, mob.y, nz)?;
        mob.x = nx;
        mob.y = ny;
        mob.z = nz;
        mob.yaw = dz.atan2(dx).to_degrees();
        Some(mob.clone())
    }

    /// Avanza 1 tick de IA completa: spawn nocturno, persecución, ataque melee con cooldown y quemadura solar.
    /// `players`: `(SocketAddr, x, feet_y, z, dead)`.
    pub fn tick_ai(
        &mut self,
        tick: u64,
        world_time: i32,
        store: &ChunkStore,
        players: &[(SocketAddr, f32, f32, f32, bool)],
    ) -> MobTickResult {
        let mut res = MobTickResult::default();

        // 1. Spawn nocturno (13000..=23000), respetando MAX_ENTITIES y distancia 12..32 bloques.
        let is_night = (13000..=23000).contains(&world_time);
        if is_night
            && tick.is_multiple_of(100)
            && !players.is_empty()
            && self.entities.len() < MAX_ENTITIES
        {
            let hostile_count = self.entities.values().filter(|m| m.is_hostile()).count();
            let max_hostiles = (players.len() * 6).min(MAX_ENTITIES / 2);
            if hostile_count < max_hostiles {
                if let Some(&(_, px, py, pz, _dead)) = players.iter().find(|p| !p.4) {
                    let angle =
                        ((tick.wrapping_mul(37)) % 360) as f32 * std::f32::consts::PI / 180.0;
                    let dist = 14.0 + ((tick / 100) % 16) as f32;
                    let sx = (px + angle.cos() * dist).floor() + 0.5;
                    let sz = (pz + angle.sin() * dist).floor() + 0.5;
                    let sy = Self::resolve_step_y(store, sx, py, sz).unwrap_or(py.max(64.0));
                    let blk_light = crate::lighting::block_light_at(
                        store,
                        sx.floor() as i32,
                        sy.floor() as i32,
                        sz.floor() as i32,
                    );
                    if blk_light <= 7 {
                        let kind = if (tick / 100).is_multiple_of(2) {
                            "minecraft:zombie"
                        } else {
                            "minecraft:skeleton"
                        };
                        if let Some(mob) = self.spawn_mob(kind, sx, sy, sz) {
                            res.spawned_mobs.push(mob);
                        }
                    }
                }
            }
        }

        let mut dead_ids = Vec::new();
        let mut exploded_creepers: Vec<(u64, f32, f32, f32)> = Vec::new();
        let mut enderman_to_tp: Vec<u64> = Vec::new();
        let mob_ids: Vec<u64> = self.entities.keys().copied().collect();
        for mob_id in mob_ids {
            let Some(mob) = self.entities.get_mut(&mob_id) else {
                continue;
            };
            if mob.invuln_ticks > 0 {
                mob.invuln_ticks -= 1;
            }
            if mob.attack_cooldown > 0 {
                mob.attack_cooldown -= 1;
            }
            if let Some(lt) = self.love_ticks.get_mut(&mob_id) {
                *lt = lt.saturating_sub(1);
            }

            if mob.entity_type == "minecraft:enderman" {
                let in_water_y = mob.y.floor() as i32;
                let bx = mob.x.floor() as i32;
                let bz = mob.z.floor() as i32;
                let blk = store.get_block(bx, in_water_y, bz);
                let blk_head = store.get_block(bx, in_water_y + 1, bz);
                let ft = shared_fluid_table();
                let in_water =
                    matches!(ft.classify(blk), Some((crate::fluids::FluidKind::Water, _)))
                        || matches!(
                            ft.classify(blk_head),
                            Some((crate::fluids::FluidKind::Water, _))
                        )
                        || (blk != 0
                            && blk != store.air_id()
                            && !store.is_solid(bx, in_water_y, bz));
                if in_water {
                    enderman_to_tp.push(mob_id);
                    continue;
                }
            }

            if mob.is_hostile_at(world_time) {
                // 2. Quemadura solar diurna (solo zombie/skeleton, world_time < 12000 sin techo sólido).
                if matches!(
                    mob.entity_type.as_str(),
                    "minecraft:zombie" | "minecraft:skeleton"
                ) && world_time < 12000
                    && !Self::has_solid_roof(store, mob.x, mob.y, mob.z)
                {
                    mob.burn_ticks = mob.burn_ticks.saturating_add(1);
                    if mob.burn_ticks >= SUNLIGHT_BURN_INTERVAL_TICKS {
                        mob.burn_ticks = 0;
                        mob.health = (mob.health - 1.0).max(0.0);
                        res.hurt_ids.push(mob.runtime_id);
                        if mob.health <= 0.0 {
                            dead_ids.push(mob.runtime_id);
                            continue;
                        }
                    }
                } else {
                    mob.burn_ticks = 0;
                }

                // 3. Persecución (con A* acotado + fallback lineal), fuse de Creeper y ataque melee.
                let nearest = players
                    .iter()
                    .filter(|p| !p.4)
                    .map(|&(addr, px, py, pz, _)| {
                        let dx = px - mob.x;
                        let dz = pz - mob.z;
                        (addr, px, py, pz, (dx * dx + dz * dz).sqrt())
                    })
                    .filter(|t| t.4 <= HOSTILE_CHASE_RANGE)
                    .min_by(|a, b| a.4.total_cmp(&b.4));

                if mob.entity_type == "minecraft:creaking"
                    && Self::is_creaking_watched_with(&self.player_looks, mob, players)
                {
                    continue;
                }
                if let Some((taddr, px, py, pz, dist)) = nearest {
                    if mob.entity_type == "minecraft:creeper" {
                        if dist <= 3.0 {
                            let fuse = self.creeper_fuses.entry(mob_id).or_insert(30);
                            if *fuse == 0 {
                                exploded_creepers.push((mob_id, mob.x, mob.y, mob.z));
                                continue;
                            }
                            *fuse -= 1;
                            if *fuse == 0 {
                                exploded_creepers.push((mob_id, mob.x, mob.y, mob.z));
                                continue;
                            }
                        } else if dist > 7.0 {
                            self.creeper_fuses.remove(&mob_id);
                        }
                    }

                    let mut target_x = px;
                    let mut target_z = pz;
                    if dist > 1.5 {
                        let lava_id =
                            shared_fluid_table().state_id(crate::fluids::FluidKind::Lava, 0);
                        if let Some(wp) = self.path_cache.next_waypoint(
                            mob_id,
                            tick,
                            store,
                            (
                                mob.x.floor() as i32,
                                mob.y.floor() as i32,
                                mob.z.floor() as i32,
                            ),
                            (px.floor() as i32, py.floor() as i32, pz.floor() as i32),
                            lava_id,
                        ) {
                            target_x = wp.0 as f32 + 0.5;
                            target_z = wp.2 as f32 + 0.5;
                        }
                    }
                    let dx = target_x - mob.x;
                    let dz = target_z - mob.z;
                    let tdist = (dx * dx + dz * dz).sqrt().max(1e-4);
                    mob.yaw = (-(px - mob.x)).atan2(pz - mob.z).to_degrees();
                    if dist > 1.25 {
                        let step = HOSTILE_CHASE_SPEED.min(tdist);
                        let nx = mob.x + (dx / tdist) * step;
                        let nz = mob.z + (dz / tdist) * step;
                        let max_step = if mob.entity_type == "minecraft:spider" {
                            2
                        } else {
                            1
                        };
                        if let Some(ny) = Self::resolve_step_y_max(store, nx, mob.y, nz, max_step) {
                            mob.x = nx;
                            mob.y = ny;
                            mob.z = nz;
                            res.moved.push(mob.clone());
                        }
                    }
                    if matches!(
                        mob.entity_type.as_str(),
                        "minecraft:skeleton" | "minecraft:blaze" | "minecraft:ghast"
                    ) && mob.attack_cooldown == 0
                        && dist <= HOSTILE_CHASE_RANGE
                    {
                        mob.attack_cooldown = if mob.entity_type == "minecraft:ghast" {
                            60
                        } else {
                            40
                        };
                        res.ranged_attacks.push(MobRangedAttackEvent {
                            mob_runtime_id: mob.runtime_id,
                            shooter_type: mob.entity_type.clone(),
                            origin: (mob.x, mob.y + 1.4, mob.z),
                            target_peer: taddr,
                            target_pos: (px, py + 1.0, pz),
                        });
                    }
                    if mob.entity_type != "minecraft:creeper"
                        && !matches!(
                            mob.entity_type.as_str(),
                            "minecraft:skeleton" | "minecraft:blaze" | "minecraft:ghast"
                        )
                        && dist <= HOSTILE_ATTACK_RANGE
                        && (py - mob.y).abs() <= 2.5
                        && mob.attack_cooldown == 0
                    {
                        mob.attack_cooldown = HOSTILE_ATTACK_COOLDOWN_TICKS;
                        res.attacks.push(MobAttackEvent {
                            mob_runtime_id: mob.runtime_id,
                            mob_xz: (mob.x, mob.z),
                            target_peer: taddr,
                            damage: mob.attack_damage(),
                        });
                    }
                } else if mob.entity_type == "minecraft:creeper" {
                    self.creeper_fuses.remove(&mob_id);
                }
            } else if mob.entity_type == "minecraft:enderman" {
                let mut provoked = self.enderman_aggro.contains(&mob_id);
                if !provoked {
                    for &(addr, px, py, pz, dead) in players {
                        if dead {
                            continue;
                        }
                        if let Some(&(lx, ly, lz)) = self.player_looks.get(&addr) {
                            let dx = mob.x - px;
                            let dy = (mob.y + 1.6) - (py + 1.6);
                            let dz = mob.z - pz;
                            let d = (dx * dx + dy * dy + dz * dz).sqrt();
                            if d > 0.1 && d <= 32.0 && ((dx * lx + dy * ly + dz * lz) / d) > 0.85 {
                                provoked = true;
                                self.enderman_aggro.insert(mob_id);
                                break;
                            }
                        }
                    }
                }
                if provoked {
                    if let Some((taddr, px, py, pz, dist)) = players
                        .iter()
                        .filter(|p| !p.4)
                        .map(|&(addr, px, py, pz, _)| {
                            let d = ((px - mob.x).powi(2) + (pz - mob.z).powi(2)).sqrt();
                            (addr, px, py, pz, d)
                        })
                        .filter(|t| t.4 <= 32.0)
                        .min_by(|a, b| a.4.total_cmp(&b.4))
                    {
                        if dist > HOSTILE_ATTACK_RANGE {
                            let nx = mob.x + ((px - mob.x) / dist) * 0.35;
                            let nz = mob.z + ((pz - mob.z) / dist) * 0.35;
                            if let Some(ny) = Self::resolve_step_y_max(store, nx, mob.y, nz, 1) {
                                mob.x = nx;
                                mob.y = ny;
                                mob.z = nz;
                                res.moved.push(mob.clone());
                            }
                        } else if (py - mob.y).abs() <= 2.5 && mob.attack_cooldown == 0 {
                            mob.attack_cooldown = HOSTILE_ATTACK_COOLDOWN_TICKS;
                            res.attacks.push(MobAttackEvent {
                                mob_runtime_id: mob.runtime_id,
                                mob_xz: (mob.x, mob.z),
                                target_peer: taddr,
                                damage: mob.attack_damage(),
                            });
                        }
                    }
                }
            } else if (tick + mob.tick_phase).is_multiple_of(20) {
                if mob.is_aquatic() {
                    let angle =
                        ((tick + mob.tick_phase * 7) % 360) as f32 * std::f32::consts::PI / 180.0;
                    let nx = mob.x + angle.cos() * 0.45;
                    let nz = mob.z + angle.sin() * 0.45;
                    let dy = if ((tick / 20 + mob.tick_phase) & 1) == 0 {
                        0.15
                    } else {
                        -0.15
                    };
                    let ny = (mob.y + dy).clamp(-60.0, 62.0);
                    let ft = shared_fluid_table();
                    let bx = nx.floor() as i32;
                    let by = ny.floor() as i32;
                    let bz = nz.floor() as i32;
                    let target_blk = store.get_block(bx, by, bz);
                    let in_water = matches!(
                        ft.classify(target_blk),
                        Some((crate::fluids::FluidKind::Water, _))
                    ) || store
                        .get_liquid_layer1(bx, by, bz)
                        .and_then(|id| ft.classify(id))
                        .is_some_and(|(k, _)| k == crate::fluids::FluidKind::Water);
                    if in_water {
                        mob.x = nx;
                        mob.y = ny;
                        mob.z = nz;
                        mob.yaw = angle.to_degrees();
                        res.moved.push(mob.clone());
                    }
                } else {
                    let angle =
                        ((tick + mob.tick_phase * 7) % 360) as f32 * std::f32::consts::PI / 180.0;
                    mob.x += angle.cos() * 0.35;
                    mob.z += angle.sin() * 0.35;
                    mob.yaw = angle.to_degrees();
                    res.moved.push(mob.clone());
                }
            }
        }

        for eid in enderman_to_tp {
            if self.teleport_enderman(eid, Some(store)).is_some() {
                if let Some(m) = self.entities.get(&eid) {
                    res.moved.push(m.clone());
                }
            }
        }

        let bedrock_hash = crate::redstone::block_state_hash_nbtx_props("minecraft:bedrock", &[]);
        let obsidian_hash = shared_fluid_table().obsidian_id;
        for (cid, cx, cy, cz) in exploded_creepers {
            self.creeper_fuses.remove(&cid);
            self.path_cache.remove_mob(cid);
            if let Some(m) = self.entities.remove(&cid) {
                res.died_mobs.push(m);
            }
            let radius = 3.0f32;
            let mut destroyed = Vec::new();
            let bx0 = cx.floor() as i32;
            let by0 = cy.floor() as i32;
            let bz0 = cz.floor() as i32;
            for dx in -3..=3 {
                for dy in -2..=3 {
                    for dz in -3..=3 {
                        if ((dx * dx + dy * dy + dz * dz) as f32).sqrt() <= radius {
                            let by = by0 + dy;
                            if by > -64 && store.is_solid(bx0 + dx, by, bz0 + dz) {
                                let b = store.get_block(bx0 + dx, by, bz0 + dz);
                                if b != 7 && b != 49 && b != bedrock_hash && b != obsidian_hash {
                                    destroyed.push((bx0 + dx, by, bz0 + dz));
                                }
                            }
                        }
                    }
                }
            }
            for &(addr, px, py, pz, dead) in players {
                if dead {
                    continue;
                }
                let d = ((px - cx).powi(2) + (py - cy).powi(2) + (pz - cz).powi(2)).sqrt();
                if d <= radius + 1.0 {
                    let dmg = (24.0 * (1.0 - d / (radius + 1.5))).clamp(2.0, 24.0);
                    res.attacks.push(MobAttackEvent {
                        mob_runtime_id: cid,
                        mob_xz: (cx, cz),
                        target_peer: addr,
                        damage: dmg,
                    });
                }
            }
            res.explosions.push(CreeperExplosion {
                mob_runtime_id: cid,
                x: cx,
                y: cy,
                z: cz,
                radius,
                destroyed_blocks: destroyed,
            });
        }

        for id in dead_ids {
            self.creeper_fuses.remove(&id);
            self.love_ticks.remove(&id);
            self.path_cache.remove_mob(id);
            if let Some(m) = self.entities.remove(&id) {
                res.died_mobs.push(m);
            }
        }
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
fn zigzag64(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    encode_varuint32(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

/// Construye `AddActorPacket` (0x0d / 13) para materializar un mob en el cliente.
pub fn build_v2225_add_actor_bytes(mob: &MobEntity) -> Bytes {
    let mut raw = Vec::with_capacity(96);
    encode_varuint32(0x0d, &mut raw); // AddActor
    encode_varuint64(zigzag64(mob.runtime_id as i64), &mut raw); // entity_unique_id
    encode_varuint64(mob.runtime_id, &mut raw); // entity_runtime_id
    write_str(&mut raw, &mob.entity_type);
    for f in [
        mob.x, mob.y, mob.z, 0.0f32, 0.0f32, 0.0f32, 0.0f32, mob.yaw, mob.yaw, mob.yaw,
    ] {
        raw.extend_from_slice(&f.to_le_bytes());
    }
    encode_varuint32(0, &mut raw); // attributes
    encode_varuint32(0, &mut raw); // metadata
    encode_varuint32(0, &mut raw); // property_sync_data (ints)
    encode_varuint32(0, &mut raw); // property_sync_data (floats)
    encode_varuint32(0, &mut raw); // links
    raw.push(0x00); // passenger_of_block = None (v2225 / 1.26.60)
    Bytes::from(raw)
}

/// Construye `MoveActorAbsolutePacket` (0x12 / 18) para mover un actor por runtime_id.
pub fn build_v2225_move_actor_pos_bytes(
    runtime_id: u64,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    on_ground: bool,
) -> Bytes {
    let mut raw = Vec::with_capacity(32);
    encode_varuint32(0x12, &mut raw); // MoveActorAbsolute
    encode_varuint64(runtime_id, &mut raw);
    raw.push(if on_ground { 0x01 } else { 0x00 });
    for f in [x, y, z] {
        raw.extend_from_slice(&f.to_le_bytes());
    }
    let rot_byte = ((yaw / 360.0) * 256.0) as i32 as u8;
    raw.push(0); // pitch
    raw.push(rot_byte); // yaw
    raw.push(rot_byte); // head_yaw
    Bytes::from(raw)
}

/// Construye `MoveActorAbsolutePacket` (0x12 / 18) para mover un mob.
pub fn build_v2225_move_actor_absolute_bytes(mob: &MobEntity) -> Bytes {
    build_v2225_move_actor_pos_bytes(mob.runtime_id, mob.x, mob.y, mob.z, mob.yaw, true)
}

/// Construye `RemoveActorPacket` (0x0e / 14) para despawnear un mob en el cliente.
pub fn build_v2225_remove_actor_bytes(entity_unique_id: i64) -> Bytes {
    let mut raw = Vec::with_capacity(12);
    encode_varuint32(0x0e, &mut raw); // RemoveActor
    encode_varuint64(zigzag64(entity_unique_id), &mut raw);
    Bytes::from(raw)
}

pub fn mob_cookable_drop(entity_type: &str, on_fire: bool) -> (i32, i32, u16) {
    match entity_type {
        "minecraft:cow" => (if on_fire { 364 } else { 363 }, 0, 2),
        "minecraft:pig" => (if on_fire { 320 } else { 319 }, 0, 2),
        "minecraft:sheep" => (if on_fire { 424 } else { 423 }, 0, 1),
        "minecraft:chicken" => (if on_fire { 366 } else { 365 }, 0, 1),
        "minecraft:blaze" => (369, 0, 1),           // blaze_rod
        "minecraft:ghast" => (370, 0, 1),           // ghast_tear
        "minecraft:wither_skeleton" => (397, 0, 1), // wither_skeleton_skull
        "minecraft:shulker" => (450, 0, 1),         // shulker_shell
        _ => (367, 0, 1),                           // rotten_flesh / fallback
    }
}

pub fn mob_special_drop(entity_type: &str) -> Option<(i32, u16)> {
    match entity_type {
        "minecraft:evoker" => Some((449, 1)),  // totem_of_undying
        "minecraft:phantom" => Some((470, 1)), // phantom_membrane
        "minecraft:breeze" => Some((760, 1)),  // breeze_rod
        "minecraft:guardian" | "minecraft:elder_guardian" => Some((409, 2)), // prismarine_shard
        _ => None,
    }
}

pub fn should_spawn_phantom(days_without_sleep: u32, is_night_and_open_sky: bool) -> bool {
    is_night_and_open_sky && days_without_sleep >= 3
}

pub fn breeze_wind_charge_impulse(
    charge_pos: (f32, f32, f32),
    target_pos: (f32, f32, f32),
) -> (f32, f32, f32) {
    let dx = target_pos.0 - charge_pos.0;
    let dz = target_pos.2 - charge_pos.2;
    let len = (dx * dx + dz * dz).sqrt().max(0.001);
    ((dx / len) * 0.85, 0.65, (dz / len) * 0.85)
}

/// Allay recoge únicamente los ítems del suelo cuyo `network_id` coincide con el que lleva en mano.
pub fn allay_collect_same_item(held_item_id: i32, ground_items: &[(u64, i32, u16)]) -> Vec<u64> {
    if held_item_id == 0 {
        return Vec::new();
    }
    ground_items
        .iter()
        .filter(|&&(_, net_id, count)| net_id == held_item_id && count > 0)
        .map(|&(drop_id, _, _)| drop_id)
        .collect()
}

/// Selecciona un mob natural sensible a dimensión, bioma, nivel de luz, medio (agua/tierra) y hora del día.
pub fn select_natural_spawn_type(
    dim: crate::dimensions::DimensionId,
    biome: crate::world::Biome,
    light_level: u8,
    in_water: bool,
    world_time: i32,
    roll: u64,
) -> Option<&'static str> {
    match dim {
        crate::dimensions::DimensionId::TheEnd => Some("minecraft:enderman"),
        crate::dimensions::DimensionId::Nether => {
            let pool = [
                "minecraft:piglin",
                "minecraft:hoglin",
                "minecraft:ghast",
                "minecraft:blaze",
            ];
            Some(pool[(roll as usize) % pool.len()])
        }
        crate::dimensions::DimensionId::Overworld => {
            if in_water {
                if biome.is_ocean() {
                    if light_level == 0 && roll.is_multiple_of(5) {
                        return Some("minecraft:drowned");
                    }
                    let pool = [
                        "minecraft:cod",
                        "minecraft:salmon",
                        "minecraft:dolphin",
                        "minecraft:squid",
                        "minecraft:tropical_fish",
                    ];
                    return Some(pool[(roll as usize) % pool.len()]);
                }
                return Some(if roll.is_multiple_of(2) {
                    "minecraft:squid"
                } else {
                    "minecraft:cod"
                });
            }
            let is_night = (13_000..=23_000).contains(&world_time.rem_euclid(24_000));
            if biome == crate::world::Biome::PaleGarden && is_night {
                return Some("minecraft:creaking");
            }
            if biome == crate::world::Biome::MushroomFields {
                return Some("minecraft:mooshroom");
            }
            if light_level <= 7 && is_night {
                let hostiles = [
                    "minecraft:zombie",
                    "minecraft:skeleton",
                    "minecraft:creeper",
                    "minecraft:spider",
                ];
                return Some(hostiles[(roll as usize) % hostiles.len()]);
            }
            let passives = match biome {
                crate::world::Biome::Mountains | crate::world::Biome::CherryGrove => [
                    "minecraft:sheep",
                    "minecraft:llama",
                    "minecraft:cow",
                    "minecraft:chicken",
                ],
                crate::world::Biome::Taiga => [
                    "minecraft:wolf",
                    "minecraft:fox",
                    "minecraft:sheep",
                    "minecraft:pig",
                ],
                _ => [
                    "minecraft:cow",
                    "minecraft:sheep",
                    "minecraft:pig",
                    "minecraft:chicken",
                ],
            };
            Some(passives[(roll as usize) % passives.len()])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_world_spawns_wanders_and_takes_damage() {
        let mut ew = EntityWorld::new();
        ew.ensure_starter_mobs();
        assert_eq!(ew.list().len(), 3);
        let mob = ew
            .spawn_mob("minecraft:zombie", 2.0, 64.0, 2.0)
            .expect("spawn mob");
        let moved = ew.tick_wander(20 - (mob.tick_phase % 20));
        assert!(!moved.is_empty());
        assert!(ew.damage_mob(mob.runtime_id, -1.0).is_none());
        assert!(ew.damage_mob(mob.runtime_id, f32::NAN).is_none());
        let (dead, rem) = ew.damage_mob(mob.runtime_id, 25.0).unwrap();
        assert!(dead);
        assert_eq!(rem, 0.0);
        // Verificar tope MAX_ENTITIES
        while ew.list().len() < MAX_ENTITIES {
            assert!(ew.spawn_mob("minecraft:cow", 0.0, 64.0, 0.0).is_some());
        }
        assert!(ew.spawn_mob("minecraft:cow", 0.0, 64.0, 0.0).is_none());
    }

    #[test]
    fn zombie_chases_player_in_range_and_attacks_with_20_tick_cooldown() {
        let mut ew = EntityWorld::new();
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let z = ew.spawn_mob("minecraft:zombie", 8.0, 64.0, 0.0).unwrap();
        let addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        let players = vec![(addr, 0.0, 64.0, 0.0, false)];

        let r1 = ew.tick_ai(1, 14000, &store, &players);
        assert_eq!(r1.moved.len(), 1);
        assert!(r1.moved[0].x < 8.0);
        assert!(r1.attacks.is_empty());

        for _ in 0..35 {
            let _ = ew.tick_ai(2, 14000, &store, &players);
        }
        let z_close = ew.get(z.runtime_id).unwrap();
        assert!(z_close.x <= 2.0);
        let mut attacks_seen = 0;
        for t in 3..=45 {
            let r = ew.tick_ai(t, 14000, &store, &players);
            attacks_seen += r.attacks.len();
        }
        assert!(attacks_seen >= 2);
    }

    #[test]
    fn hostile_burns_in_daylight_without_roof_and_survives_under_roof() {
        let mut ew = EntityWorld::new();
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let z_sun = ew.spawn_mob("minecraft:zombie", 0.5, 64.0, 0.5).unwrap();
        let z_shade = ew.spawn_mob("minecraft:skeleton", 5.5, 64.0, 5.5).unwrap();
        store.set_block(5, 67, 5, 1);

        for t in 1..=20 {
            let _ = ew.tick_ai(t, 6000, &store, &[]);
        }
        assert_eq!(ew.get(z_sun.runtime_id).unwrap().health, 19.0);
        assert_eq!(ew.get(z_shade.runtime_id).unwrap().health, 20.0);
    }

    #[test]
    fn creeper_explodes_after_fuse_and_enderman_teleports_on_damage() {
        let mut ew = EntityWorld::new();
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let addr: SocketAddr = "127.0.0.1:50001".parse().unwrap();
        let players = vec![(addr, 0.5, 64.0, 0.5, false)];

        let c = ew.spawn_mob("minecraft:creeper", 2.0, 64.0, 0.5).unwrap();
        let mut exploded = false;
        for t in 1..=35 {
            let r = ew.tick_ai(t, 14000, &store, &players);
            if !r.explosions.is_empty() {
                assert_eq!(r.explosions[0].mob_runtime_id, c.runtime_id);
                assert!(!r.explosions[0].destroyed_blocks.is_empty());
                assert!(!r.attacks.is_empty());
                assert!(r.died_mobs.iter().any(|m| m.runtime_id == c.runtime_id));
                exploded = true;
                break;
            }
        }
        assert!(exploded, "el creeper debe explotar tras fuse_ticks = 30");
        assert!(ew.get(c.runtime_id).is_none());

        // Enderman teletransporte al recibir daño
        let em = ew.spawn_mob("minecraft:enderman", 0.5, 64.0, 0.5).unwrap();
        let res = ew.damage_mob_with_store(em.runtime_id, 4.0, Some(&store));
        assert_eq!(res, Some((false, 36.0)));
        let moved_em = ew.get(em.runtime_id).unwrap();
        assert!((moved_em.x - 0.5).abs() > 0.1 || (moved_em.z - 0.5).abs() > 0.1);
    }

    #[test]
    fn breeding_pets_mounts_and_nether_end_mobs_work() {
        let mut ew = EntityWorld::new();
        let c1 = ew.spawn_mob("minecraft:cow", 0.0, 64.0, 0.0).unwrap();
        let c2 = ew.spawn_mob("minecraft:cow", 1.0, 64.0, 0.0).unwrap();
        assert!(ew.feed_animal(c1.runtime_id).is_none());
        let baby = ew.feed_animal(c2.runtime_id).expect("cría generada");
        assert!(ew.is_baby(baby.runtime_id));
        // Cooldown impide cría inmediata
        assert!(ew.feed_animal(c1.runtime_id).is_none());

        let wolf = ew.spawn_mob("minecraft:wolf", 2.0, 64.0, 0.0).unwrap();
        assert!(ew.tame_wolf(wolf.runtime_id, "Steve"));
        assert_eq!(ew.tamed_owner(wolf.runtime_id), Some("Steve"));
        assert_eq!(ew.get(wolf.runtime_id).unwrap().max_health, 20.0);

        let horse = ew.spawn_mob("minecraft:horse", 3.0, 64.0, 0.0).unwrap();
        assert!(ew.tame_and_saddle_horse(horse.runtime_id, "Steve", true));
        assert!(ew.is_saddled(horse.runtime_id));

        let piglin = ew.spawn_mob("minecraft:piglin", 4.0, 64.0, 0.0).unwrap();
        assert!(ew.barter_piglin(piglin.runtime_id, 0).is_some());

        let ws = ew
            .spawn_mob("minecraft:wither_skeleton", 5.0, 64.0, 0.0)
            .unwrap();
        assert_eq!(
            ws.attack_effect(),
            Some((crate::effects::EffectKind::Wither, 200))
        );
        let sh = ew.spawn_mob("minecraft:shulker", 6.0, 64.0, 0.0).unwrap();
        assert_eq!(
            sh.attack_effect(),
            Some((crate::effects::EffectKind::Levitation, 200))
        );
        assert_eq!(mob_cookable_drop("minecraft:cow", true).0, 364);
        assert_eq!(mob_cookable_drop("minecraft:blaze", false).0, 369);
    }

    #[test]
    fn secondary_mobs_phantom_allay_breeze_bogged_guardian_work() {
        let mut ew = EntityWorld::new();
        let bogged = ew.spawn_mob("minecraft:bogged", 0.0, 64.0, 0.0).unwrap();
        assert_eq!(
            bogged.attack_effect(),
            Some((crate::effects::EffectKind::Poison, 80))
        );
        let elder = ew
            .spawn_mob("minecraft:elder_guardian", 1.0, 64.0, 0.0)
            .unwrap();
        assert_eq!(
            elder.attack_effect(),
            Some((crate::effects::EffectKind::MiningFatigue, 6000))
        );
        let evoker = ew.spawn_mob("minecraft:evoker", 2.0, 64.0, 0.0).unwrap();
        assert!(evoker.is_hostile());
        assert_eq!(mob_special_drop("minecraft:evoker"), Some((449, 1)));
        assert_eq!(mob_special_drop("minecraft:phantom"), Some((470, 1)));

        assert!(!should_spawn_phantom(2, true));
        assert!(should_spawn_phantom(3, true));

        let imp = breeze_wind_charge_impulse((0.0, 0.0, 0.0), (0.0, 0.0, 3.0));
        assert!(imp.1 > 0.0 && imp.2 > 0.0);

        let collected = allay_collect_same_item(264, &[(1, 264, 3), (2, 3, 5), (3, 264, 2)]);
        assert_eq!(collected, vec![1, 3]);
    }

    #[test]
    fn aquatic_mobs_swim_only_inside_water() {
        let ft = shared_fluid_table();
        let water = ft.state_id(crate::fluids::FluidKind::Water, 0);
        let mut store = ChunkStore::flat_for_test(ft.air_id, 1, 2);
        for x in -4..=4 {
            for y in 58..=62 {
                for z in -4..=4 {
                    store.set_block(x, y, z, water);
                }
            }
        }
        let mut ew = EntityWorld::new();
        let mob = ew.spawn_mob("minecraft:dolphin", 0.0, 60.0, 0.0).unwrap();
        assert!(mob.is_aquatic());
        let res = ew.tick_ai(0, 6000, &store, &[]);
        assert!(res.moved.iter().any(|m| m.runtime_id == mob.runtime_id));
    }

    #[test]
    fn creaking_freezes_when_player_looks_at_it_and_natural_spawner_respects_biome() {
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let mut ew = EntityWorld::new();
        let creaking = ew.spawn_mob("minecraft:creaking", 0.0, 64.0, 5.0).unwrap();
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        // Mirando hacia +Z (yaw = 0, pitch = 0)
        ew.set_player_look(addr, 0.0, 0.0);
        let res_watched = ew.tick_ai(0, 18000, &store, &[(addr, 0.0, 64.0, 0.0, false)]);
        assert!(!res_watched
            .moved
            .iter()
            .any(|m| m.runtime_id == creaking.runtime_id));
        assert!(res_watched.attacks.is_empty());

        // Mirando al lado opuesto (-Z, yaw = 180)
        ew.set_player_look(addr, 180.0, 0.0);
        let res_free = ew.tick_ai(1, 18000, &store, &[(addr, 0.0, 64.0, 0.0, false)]);
        assert!(res_free
            .moved
            .iter()
            .any(|m| m.runtime_id == creaking.runtime_id));

        assert_eq!(
            select_natural_spawn_type(
                crate::dimensions::DimensionId::Overworld,
                crate::world::Biome::MushroomFields,
                15,
                false,
                6000,
                0
            ),
            Some("minecraft:mooshroom")
        );
        assert_eq!(
            select_natural_spawn_type(
                crate::dimensions::DimensionId::Overworld,
                crate::world::Biome::WarmOcean,
                15,
                true,
                6000,
                2
            ),
            Some("minecraft:dolphin")
        );
    }

    #[test]
    fn entity_step_toward_target_moves_villager_along_path() {
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let mut ew = EntityWorld::new();
        let v = ew.spawn_mob("minecraft:villager", 0.5, 64.0, 0.5).unwrap();
        let moved = ew
            .step_toward_target(v.runtime_id, (5.5, 64.0, 0.5), 0.25, &store)
            .unwrap();
        assert!(moved.x > 0.5);
    }

    #[test]
    fn ranged_skeleton_blaze_ghast_and_enderman_look_aggro_work() {
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let mut ew = EntityWorld::new();
        let skel = ew.spawn_mob("minecraft:skeleton", 0.0, 64.0, 6.0).unwrap();
        let ender = ew.spawn_mob("minecraft:enderman", 0.0, 64.0, 10.0).unwrap();
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        ew.set_player_look(addr, 0.0, 0.0);

        let res = ew.tick_ai(0, 18000, &store, &[(addr, 0.0, 64.0, 0.0, false)]);
        assert!(
            res.ranged_attacks
                .iter()
                .any(|r| r.mob_runtime_id == skel.runtime_id
                    && r.shooter_type == "minecraft:skeleton")
        );
        assert!(res.moved.iter().any(|m| m.runtime_id == ender.runtime_id));
    }
}
