use std::collections::HashMap;

use crate::dimensions::{end_pillar_crystal_positions, open_end_exit_portal, DimensionId};
use crate::effects::{EffectKind, PlayerEffects};
use crate::redstone::block_state_hash_nbtx_props;
use crate::world::ChunkStore;

pub const MAX_WITHERS: usize = 8;
pub const MAX_WARDENS: usize = 16;
pub const MAX_BEACONS: usize = 64;

pub const DRAGON_MAX_HP: f32 = 200.0;
pub const WITHER_MAX_HP: f32 = 300.0;
pub const WARDEN_MAX_HP: f32 = 500.0;
pub const WARDEN_MAX_ANGER: u32 = 150;
pub const WARDEN_ATTACK_ANGER: u32 = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnderDragonPhase {
    Orbiting,
    Charging,
    Perching,
    Dead,
}

#[derive(Clone, Debug)]
pub struct EndCrystal {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub alive: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragonStepOutcome {
    pub healed_hp: f32,
    pub breath_active: bool,
    pub phase_changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragonDefeatOutcome {
    pub xp: u32,
    pub drop_egg: bool,
    pub open_exit_portal: bool,
}

#[derive(Clone, Debug)]
pub struct EnderDragonState {
    pub runtime_id: u64,
    pub hp: f32,
    pub max_hp: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub phase: EnderDragonPhase,
    pub phase_ticks: u32,
    pub heal_ticks: u32,
    pub breath_active: bool,
    pub first_kill_awarded: bool,
    pub times_defeated: u32,
    pub crystals: Vec<EndCrystal>,
}

impl EnderDragonState {
    pub fn spawn(runtime_id: u64, first_kill_awarded: bool) -> Self {
        let crystals = end_pillar_crystal_positions()
            .into_iter()
            .enumerate()
            .map(|(i, (cx, cy, cz))| EndCrystal {
                id: 90_000 + i as u64,
                x: cx as f32 + 0.5,
                y: cy as f32,
                z: cz as f32 + 0.5,
                alive: true,
            })
            .collect();
        Self {
            runtime_id,
            hp: DRAGON_MAX_HP,
            max_hp: DRAGON_MAX_HP,
            x: 18.0,
            y: 76.0,
            z: 0.0,
            phase: EnderDragonPhase::Orbiting,
            phase_ticks: 0,
            heal_ticks: 0,
            breath_active: false,
            first_kill_awarded,
            times_defeated: 0,
            crystals,
        }
    }

    pub fn alive_crystals(&self) -> usize {
        self.crystals.iter().filter(|c| c.alive).count()
    }

    pub fn destroy_crystal(&mut self, crystal_id: u64) -> bool {
        let Some(c) = self
            .crystals
            .iter_mut()
            .find(|c| c.id == crystal_id && c.alive)
        else {
            return false;
        };
        c.alive = false;
        if self.phase != EnderDragonPhase::Dead {
            // Retroalimentación explosiva del cristal al romperse
            self.hp = (self.hp - 10.0).max(1.0);
        }
        true
    }

    pub fn respawn_with_four_crystals(&mut self, placed_crystals: usize) -> bool {
        if self.phase != EnderDragonPhase::Dead || placed_crystals < 4 {
            return false;
        }
        for c in &mut self.crystals {
            c.alive = true;
        }
        self.hp = self.max_hp;
        self.phase = EnderDragonPhase::Orbiting;
        self.phase_ticks = 0;
        self.heal_ticks = 0;
        self.breath_active = false;
        self.x = 18.0;
        self.y = 76.0;
        self.z = 0.0;
        true
    }

    pub fn step(&mut self, player_pos: (f32, f32, f32)) -> DragonStepOutcome {
        if self.phase == EnderDragonPhase::Dead {
            return DragonStepOutcome::default();
        }
        let mut out = DragonStepOutcome::default();
        self.heal_ticks = self.heal_ticks.wrapping_add(1);
        if self.heal_ticks.is_multiple_of(10) && self.alive_crystals() > 0 && self.hp < self.max_hp
        {
            let before = self.hp;
            self.hp = (self.hp + 1.0).min(self.max_hp);
            out.healed_hp = self.hp - before;
        }

        self.phase_ticks = self.phase_ticks.wrapping_add(1);
        match self.phase {
            EnderDragonPhase::Orbiting => {
                let angle = (self.phase_ticks as f32) * 0.08;
                self.x = angle.cos() * 18.0;
                self.y = 76.0;
                self.z = angle.sin() * 18.0;
                self.breath_active = false;
                if self.phase_ticks >= 80 {
                    self.phase = EnderDragonPhase::Charging;
                    self.phase_ticks = 0;
                    out.phase_changed = true;
                }
            }
            EnderDragonPhase::Charging => {
                let dx = player_pos.0 - self.x;
                let dy = (player_pos.1 + 2.0) - self.y;
                let dz = player_pos.2 - self.z;
                let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
                let step = 0.8_f32.min(dist);
                self.x += (dx / dist) * step;
                self.y += (dy / dist) * step;
                self.z += (dz / dist) * step;
                self.breath_active = false;
                if self.phase_ticks >= 40 || dist <= 2.0 {
                    self.phase = EnderDragonPhase::Perching;
                    self.phase_ticks = 0;
                    self.x = 0.0;
                    self.y = 66.0;
                    self.z = 0.0;
                    self.breath_active = true;
                    out.phase_changed = true;
                }
            }
            EnderDragonPhase::Perching => {
                self.x = 0.0;
                self.y = 66.0;
                self.z = 0.0;
                self.breath_active = true;
                if self.phase_ticks >= 60 {
                    self.phase = EnderDragonPhase::Orbiting;
                    self.phase_ticks = 0;
                    self.breath_active = false;
                    out.phase_changed = true;
                }
            }
            EnderDragonPhase::Dead => {}
        }
        out.breath_active = self.breath_active;
        out
    }

    pub fn damage(&mut self, amount: f32) -> Option<DragonDefeatOutcome> {
        if self.phase == EnderDragonPhase::Dead || amount <= 0.0 {
            return None;
        }
        self.hp = (self.hp - amount).max(0.0);
        if self.hp <= 0.0 {
            self.phase = EnderDragonPhase::Dead;
            self.breath_active = false;
            let drop_egg = !self.first_kill_awarded;
            let xp = if drop_egg { 12_000 } else { 500 };
            self.first_kill_awarded = true;
            self.times_defeated = self.times_defeated.saturating_add(1);
            return Some(DragonDefeatOutcome {
                xp,
                drop_egg,
                open_exit_portal: true,
            });
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WitherPhase {
    ChargingInvulnerable,
    Active,
    Armored,
    Dead,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WitherStepOutcome {
    pub initial_explosion: bool,
    pub fired_skull_with_wither: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WitherDamageOutcome {
    pub applied_damage: f32,
    pub blocked_by_armor: bool,
    pub killed_drop_nether_star: bool,
    pub xp: u32,
}

#[derive(Clone, Debug)]
pub struct WitherState {
    pub runtime_id: u64,
    pub hp: f32,
    pub max_hp: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub phase: WitherPhase,
    pub charge_ticks: u32,
    pub skull_cooldown: u32,
}

impl WitherState {
    pub fn spawn(runtime_id: u64, x: f32, y: f32, z: f32) -> Self {
        Self {
            runtime_id,
            hp: WITHER_MAX_HP,
            max_hp: WITHER_MAX_HP,
            x,
            y,
            z,
            phase: WitherPhase::ChargingInvulnerable,
            charge_ticks: 220,
            skull_cooldown: 30,
        }
    }

    pub fn step(&mut self, player_pos: (f32, f32, f32)) -> WitherStepOutcome {
        let mut out = WitherStepOutcome::default();
        match self.phase {
            WitherPhase::Dead => return out,
            WitherPhase::ChargingInvulnerable => {
                if self.charge_ticks > 0 {
                    self.charge_ticks -= 1;
                }
                if self.charge_ticks == 0 {
                    self.phase = WitherPhase::Active;
                    out.initial_explosion = true;
                }
                return out;
            }
            WitherPhase::Active | WitherPhase::Armored => {
                let dx = player_pos.0 - self.x;
                let dy = (player_pos.1 + 3.0) - self.y;
                let dz = player_pos.2 - self.z;
                let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
                if dist > 6.0 {
                    let step = 0.20;
                    self.x += (dx / dist) * step;
                    self.y += (dy / dist) * step;
                    self.z += (dz / dist) * step;
                }
                if self.skull_cooldown > 0 {
                    self.skull_cooldown -= 1;
                } else {
                    self.skull_cooldown = 30;
                    out.fired_skull_with_wither = dist <= 32.0;
                }
            }
        }
        out
    }

    pub fn damage(&mut self, amount: f32, is_projectile: bool) -> WitherDamageOutcome {
        if self.phase == WitherPhase::Dead
            || self.phase == WitherPhase::ChargingInvulnerable
            || amount <= 0.0
        {
            return WitherDamageOutcome::default();
        }
        if is_projectile && self.hp <= self.max_hp * 0.5 {
            self.phase = WitherPhase::Armored;
            return WitherDamageOutcome {
                applied_damage: 0.0,
                blocked_by_armor: true,
                killed_drop_nether_star: false,
                xp: 0,
            };
        }
        let before = self.hp;
        self.hp = (self.hp - amount).max(0.0);
        let applied = before - self.hp;
        if self.hp <= 0.0 {
            self.phase = WitherPhase::Dead;
            return WitherDamageOutcome {
                applied_damage: applied,
                blocked_by_armor: false,
                killed_drop_nether_star: true,
                xp: 50,
            };
        }
        if self.hp <= self.max_hp * 0.5 {
            self.phase = WitherPhase::Armored;
        }
        WitherDamageOutcome {
            applied_damage: applied,
            blocked_by_armor: false,
            killed_drop_nether_star: false,
            xp: 0,
        }
    }
}

/// Detecta la estructura en T del Wither (4 soul_sand + 3 wither_skeleton_skull)
/// con base en `(base_x, base_y, base_z)`.
pub fn detect_wither_t_structure(
    store: &ChunkStore,
    base_x: i32,
    base_y: i32,
    base_z: i32,
) -> Option<bool> {
    let soul_sand = block_state_hash_nbtx_props("minecraft:soul_sand", &[]);
    let skull = block_state_hash_nbtx_props("minecraft:wither_skeleton_skull", &[]);
    if store.get_block(base_x, base_y, base_z) != soul_sand
        || store.get_block(base_x, base_y + 1, base_z) != soul_sand
    {
        return None;
    }
    let x_aligned = store.get_block(base_x - 1, base_y + 1, base_z) == soul_sand
        && store.get_block(base_x + 1, base_y + 1, base_z) == soul_sand
        && (-1..=1).all(|dx| store.get_block(base_x + dx, base_y + 2, base_z) == skull);
    if x_aligned {
        return Some(true);
    }
    let z_aligned = store.get_block(base_x, base_y + 1, base_z - 1) == soul_sand
        && store.get_block(base_x, base_y + 1, base_z + 1) == soul_sand
        && (-1..=1).all(|dz| store.get_block(base_x, base_y + 2, base_z + dz) == skull);
    if z_aligned {
        return Some(false);
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeaconEffect {
    Speed,
    Haste,
    Resistance,
    JumpBoost,
    Strength,
    Regeneration,
}

impl BeaconEffect {
    pub fn to_effect_kind(self) -> EffectKind {
        match self {
            Self::Speed => EffectKind::Speed,
            Self::Haste => EffectKind::Haste,
            Self::Resistance => EffectKind::Resistance,
            Self::JumpBoost => EffectKind::JumpBoost,
            Self::Strength => EffectKind::Strength,
            Self::Regeneration => EffectKind::Regeneration,
        }
    }

    pub fn min_level(self) -> u8 {
        match self {
            Self::Speed | Self::Haste => 1,
            Self::Resistance | Self::JumpBoost => 2,
            Self::Strength => 3,
            Self::Regeneration => 4,
        }
    }
}

pub fn beacon_pyramid_level(store: &ChunkStore, bx: i32, by: i32, bz: i32) -> u8 {
    let valid_bases = [
        block_state_hash_nbtx_props("minecraft:iron_block", &[]),
        block_state_hash_nbtx_props("minecraft:gold_block", &[]),
        block_state_hash_nbtx_props("minecraft:diamond_block", &[]),
        block_state_hash_nbtx_props("minecraft:emerald_block", &[]),
        block_state_hash_nbtx_props("minecraft:netherite_block", &[]),
    ];
    let mut level = 0u8;
    for layer in 1..=4i32 {
        let y = by - layer;
        let mut ok = true;
        for dx in -layer..=layer {
            for dz in -layer..=layer {
                let id = store.get_block(bx + dx, y, bz + dz);
                if !valid_bases.contains(&id) {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
        if ok {
            level = layer as u8;
        } else {
            break;
        }
    }
    level
}

pub fn beacon_range_blocks(level: u8) -> f32 {
    match level {
        1 => 20.0,
        2 => 30.0,
        3 => 40.0,
        4 => 50.0,
        _ => 0.0,
    }
}

pub fn apply_beacon_aura(
    level: u8,
    primary: BeaconEffect,
    secondary: Option<BeaconEffect>,
    effects: &mut PlayerEffects,
) -> bool {
    if level == 0 || level < primary.min_level() {
        return false;
    }
    let duration = (9 + u32::from(level) * 2) * 20;
    let _ = effects.apply(primary.to_effect_kind(), 0, duration);
    if level >= 4 {
        if let Some(sec) = secondary {
            if level >= sec.min_level() {
                let amp = if sec == primary { 1 } else { 0 };
                let _ = effects.apply(sec.to_effect_kind(), amp, duration);
            }
        }
    }
    true
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WardenStepOutcome {
    pub apply_darkness: bool,
    pub melee_damage: f32,
    pub sonic_boom_damage: f32,
}

#[derive(Clone, Debug)]
pub struct WardenState {
    pub runtime_id: u64,
    pub hp: f32,
    pub max_hp: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub anger: u32,
    pub darkness_cooldown: u32,
    pub melee_cooldown: u32,
    pub sonic_boom_cooldown: u32,
    pub alive: bool,
}

impl WardenState {
    pub fn spawn(runtime_id: u64, x: f32, y: f32, z: f32) -> Self {
        Self {
            runtime_id,
            hp: WARDEN_MAX_HP,
            max_hp: WARDEN_MAX_HP,
            x,
            y,
            z,
            anger: 0,
            darkness_cooldown: 0,
            melee_cooldown: 0,
            sonic_boom_cooldown: 0,
            alive: true,
        }
    }

    pub fn register_vibration(&mut self, distance: f32) -> bool {
        if !self.alive || distance > 16.0 {
            return false;
        }
        self.anger = (self.anger + 35).min(WARDEN_MAX_ANGER);
        true
    }

    pub fn is_enraged(&self) -> bool {
        self.anger >= WARDEN_ATTACK_ANGER
    }

    pub fn step(&mut self, player_pos: (f32, f32, f32)) -> WardenStepOutcome {
        let mut out = WardenStepOutcome::default();
        if !self.alive {
            return out;
        }
        let dx = player_pos.0 - self.x;
        let dy = player_pos.1 - self.y;
        let dz = player_pos.2 - self.z;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();

        if self.darkness_cooldown > 0 {
            self.darkness_cooldown -= 1;
        } else if dist <= 20.0 {
            self.darkness_cooldown = 120;
            out.apply_darkness = true;
        }

        if self.melee_cooldown > 0 {
            self.melee_cooldown -= 1;
        }
        if self.sonic_boom_cooldown > 0 {
            self.sonic_boom_cooldown -= 1;
        }

        if self.is_enraged() {
            if dist > 2.0 {
                let step = 0.25_f32.min(dist);
                self.x += (dx / dist.max(0.001)) * step;
                self.z += (dz / dist.max(0.001)) * step;
            }
            if dist <= 3.0 && self.melee_cooldown == 0 {
                self.melee_cooldown = 18;
                out.melee_damage = 30.0;
            } else if dist <= 15.0 && self.sonic_boom_cooldown == 0 {
                // Sonic Boom atraviesa bloques con daño fijo
                self.sonic_boom_cooldown = 60;
                out.sonic_boom_damage = 10.0;
            }
        }
        out
    }

    pub fn damage(&mut self, amount: f32) -> bool {
        if !self.alive || amount <= 0.0 {
            return false;
        }
        self.anger = WARDEN_MAX_ANGER;
        self.hp = (self.hp - amount).max(0.0);
        if self.hp <= 0.0 {
            self.alive = false;
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BossDimensionStepOutcome {
    pub player_damage: f32,
    pub apply_darkness: bool,
}

#[derive(Default)]
pub struct BossWorld {
    next_id: u64,
    pub dragon: Option<EnderDragonState>,
    pub withers: HashMap<u64, WitherState>,
    pub wardens: HashMap<u64, WardenState>,
}

impl BossWorld {
    pub fn new() -> Self {
        Self {
            next_id: 95_000,
            dragon: None,
            withers: HashMap::new(),
            wardens: HashMap::new(),
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id.max(95_000);
        self.next_id = id.saturating_add(1);
        id
    }

    pub fn spawn_ender_dragon(&mut self) -> &EnderDragonState {
        let first_done = self.dragon.as_ref().is_some_and(|d| d.first_kill_awarded);
        let id = self.alloc_id();
        self.dragon.insert(EnderDragonState::spawn(id, first_done))
    }

    pub fn spawn_wither(&mut self, x: f32, y: f32, z: f32) -> Option<WitherState> {
        if self.withers.len() >= MAX_WITHERS {
            return None;
        }
        let id = self.alloc_id();
        let w = WitherState::spawn(id, x, y, z);
        self.withers.insert(id, w.clone());
        Some(w)
    }

    pub fn spawn_warden(&mut self, x: f32, y: f32, z: f32) -> Option<WardenState> {
        if self.wardens.len() >= MAX_WARDENS {
            return None;
        }
        let id = self.alloc_id();
        let w = WardenState::spawn(id, x, y, z);
        self.wardens.insert(id, w.clone());
        Some(w)
    }

    pub fn damage_dragon(
        &mut self,
        amount: f32,
        end_store: &mut ChunkStore,
    ) -> Option<DragonDefeatOutcome> {
        let outcome = self.dragon.as_mut()?.damage(amount)?;
        if outcome.open_exit_portal {
            open_end_exit_portal(end_store, outcome.drop_egg);
        }
        Some(outcome)
    }

    pub fn step_dimension(
        &mut self,
        dim: DimensionId,
        player_pos: (f32, f32, f32),
    ) -> BossDimensionStepOutcome {
        let mut out = BossDimensionStepOutcome::default();
        if dim == DimensionId::TheEnd {
            if let Some(d) = &mut self.dragon {
                let d_out = d.step(player_pos);
                if d_out.breath_active {
                    out.player_damage += 3.0;
                }
            }
        }
        for w in self.withers.values_mut() {
            let w_out = w.step(player_pos);
            if w_out.initial_explosion {
                out.player_damage += 12.0;
            }
            if w_out.fired_skull_with_wither {
                out.player_damage += 8.0;
            }
        }
        for w in self.wardens.values_mut() {
            let wd_out = w.step(player_pos);
            if wd_out.apply_darkness {
                out.apply_darkness = true;
            }
            out.player_damage += wd_out.melee_damage + wd_out.sonic_boom_damage;
        }
        out
    }

    pub fn damage_boss(&mut self, dim: DimensionId, runtime_id: u64, dmg: f32) -> Option<u32> {
        if dmg <= 0.0 || !dmg.is_finite() {
            return None;
        }
        if dim == DimensionId::TheEnd {
            if let Some(d) = &mut self.dragon {
                if d.runtime_id == runtime_id {
                    return Some(d.damage(dmg).map(|o| o.xp).unwrap_or(0));
                }
            }
        }
        if let Some(w) = self.withers.get_mut(&runtime_id) {
            let outcome = w.damage(dmg, false);
            return Some(if outcome.killed_drop_nether_star {
                outcome.xp
            } else {
                0
            });
        }
        if let Some(w) = self.wardens.get_mut(&runtime_id) {
            let killed = w.damage(dmg);
            return Some(if killed { 5 } else { 0 });
        }
        None
    }

    pub fn boss_bar_status(&self, dim: DimensionId) -> Option<String> {
        if dim == DimensionId::TheEnd {
            if let Some(d) = &self.dragon {
                if d.phase != EnderDragonPhase::Dead {
                    return Some(format!(
                        "Ender Dragon: {:.0}/{:.0} HP ({:?}, cristales={})",
                        d.hp,
                        d.max_hp,
                        d.phase,
                        d.alive_crystals()
                    ));
                }
            }
        }
        if let Some(w) = self.withers.values().find(|w| w.phase != WitherPhase::Dead) {
            return Some(format!(
                "Wither: {:.0}/{:.0} HP ({:?})",
                w.hp, w.max_hp, w.phase
            ));
        }
        if let Some(w) = self.wardens.values().find(|w| w.alive) {
            return Some(format!(
                "Warden: {:.0}/{:.0} HP (anger={}/{})",
                w.hp, w.max_hp, w.anger, WARDEN_MAX_ANGER
            ));
        }
        None
    }

    pub fn boss_bar_snapshot(&self, dim: DimensionId) -> Option<(u64, &'static str, f32)> {
        if dim == DimensionId::TheEnd {
            if let Some(d) = &self.dragon {
                if d.phase != EnderDragonPhase::Dead {
                    return Some((
                        d.runtime_id,
                        "Ender Dragon",
                        (d.hp / d.max_hp).clamp(0.0, 1.0),
                    ));
                }
            }
        }
        if let Some(w) = self.withers.values().find(|w| w.phase != WitherPhase::Dead) {
            return Some((w.runtime_id, "Wither", (w.hp / w.max_hp).clamp(0.0, 1.0)));
        }
        if let Some(w) = self.wardens.values().find(|w| w.alive) {
            return Some((w.runtime_id, "Warden", (w.hp / w.max_hp).clamp(0.0, 1.0)));
        }
        None
    }
}

fn encode_varuint32_boss(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn encode_zigzag64_boss(v: i64, out: &mut Vec<u8>) {
    let mut u = ((v << 1) ^ (v >> 63)) as u64;
    loop {
        let b = (u & 0x7F) as u8;
        u >>= 7;
        if u == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

/// Construye el paquete Bedrock `BossEvent (0x4a)` (event_type: 0=Show, 2=Hide, 4=HealthPercent).
pub fn build_v2225_boss_event_bytes(
    boss_entity_id: i64,
    event_type: u32,
    title: &str,
    health_percent: f32,
) -> bytes::Bytes {
    let mut out = Vec::with_capacity(48);
    encode_varuint32_boss(0x4a, &mut out);
    encode_zigzag64_boss(boss_entity_id, &mut out);
    encode_varuint32_boss(event_type, &mut out);
    match event_type {
        0 => {
            encode_varuint32_boss(title.len() as u32, &mut out);
            out.extend_from_slice(title.as_bytes());
            out.extend_from_slice(&health_percent.clamp(0.0, 1.0).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // darken_screen
            encode_varuint32_boss(5, &mut out); // color = purple
            encode_varuint32_boss(0, &mut out); // overlay
        }
        4 => {
            out.extend_from_slice(&health_percent.clamp(0.0, 1.0).to_le_bytes());
        }
        _ => {}
    }
    bytes::Bytes::from(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ender_dragon_phases_crystals_and_portal_progression_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let mut dragon = EnderDragonState::spawn(95_000, false);
        assert_eq!(dragon.phase, EnderDragonPhase::Orbiting);
        assert_eq!(dragon.alive_crystals(), 6);

        // Daño y curación por cristal cada 10 ticks
        assert!(dragon.damage(20.0).is_none());
        assert_eq!(dragon.hp, 180.0);
        for _ in 0..10 {
            let _ = dragon.step((0.0, 64.0, 0.0));
        }
        assert!(dragon.hp > 180.0);

        // Destruir cristal reduce HP y baja conteo
        let cid = dragon.crystals[0].id;
        assert!(dragon.destroy_crystal(cid));
        assert_eq!(dragon.alive_crystals(), 5);

        // Transición Orbiting -> Charging -> Perching (aliento activo)
        for _ in 0..120 {
            let _ = dragon.step((0.0, 64.0, 0.0));
            if dragon.phase == EnderDragonPhase::Perching {
                break;
            }
        }
        assert_eq!(dragon.phase, EnderDragonPhase::Perching);
        assert!(dragon.breath_active);

        // Primera derrota: 12,000 XP + huevo + portal abierto
        let first = dragon.damage(500.0).expect("dragon should die");
        assert_eq!(first.xp, 12_000);
        assert!(first.drop_egg);
        assert!(first.open_exit_portal);
        open_end_exit_portal(&mut store, first.drop_egg);
        let portal_id = block_state_hash_nbtx_props("minecraft:end_portal", &[]);
        let egg_id = block_state_hash_nbtx_props("minecraft:dragon_egg", &[]);
        assert_eq!(store.get_block(0, 63, 0), portal_id);
        assert_eq!(store.get_block(0, 68, 0), egg_id);

        // Reinvocación con 4 cristales -> segunda derrota da 500 XP sin huevo
        assert!(!dragon.respawn_with_four_crystals(3));
        assert!(dragon.respawn_with_four_crystals(4));
        let second = dragon.damage(500.0).expect("second defeat");
        assert_eq!(second.xp, 500);
        assert!(!second.drop_egg);
    }

    #[test]
    fn wither_t_structure_charging_armor_and_beacon_levels_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let soul_sand = block_state_hash_nbtx_props("minecraft:soul_sand", &[]);
        let skull = block_state_hash_nbtx_props("minecraft:wither_skeleton_skull", &[]);
        store.set_block(0, 64, 0, soul_sand);
        store.set_block(0, 65, 0, soul_sand);
        store.set_block(-1, 65, 0, soul_sand);
        store.set_block(1, 65, 0, soul_sand);
        for dx in -1..=1 {
            store.set_block(dx, 66, 0, skull);
        }
        assert_eq!(detect_wither_t_structure(&store, 0, 64, 0), Some(true));

        let mut wither = WitherState::spawn(95_001, 0.0, 66.0, 0.0);
        assert_eq!(wither.phase, WitherPhase::ChargingInvulnerable);
        // Invulnerable durante carga
        assert_eq!(wither.damage(50.0, false).applied_damage, 0.0);
        let mut exploded = false;
        for _ in 0..220 {
            if wither.step((0.0, 64.0, 10.0)).initial_explosion {
                exploded = true;
            }
        }
        assert!(exploded);
        assert_eq!(wither.phase, WitherPhase::Active);

        // Bajar por debajo del 50% HP activa armadura anti-flechas
        let _ = wither.damage(160.0, false);
        assert_eq!(wither.phase, WitherPhase::Armored);
        let arrow_res = wither.damage(25.0, true);
        assert!(arrow_res.blocked_by_armor);
        assert_eq!(arrow_res.applied_damage, 0.0);

        // Melee sí lo remata y dropea nether_star
        let kill_res = wither.damage(200.0, false);
        assert!(kill_res.killed_drop_nether_star);

        // Beacon pirámide nivel 1..4
        let iron = block_state_hash_nbtx_props("minecraft:iron_block", &[]);
        for layer in 1..=4i32 {
            for dx in -layer..=layer {
                for dz in -layer..=layer {
                    store.set_block(20 + dx, 70 - layer, dz, iron);
                }
            }
        }
        let lvl = beacon_pyramid_level(&store, 20, 70, 0);
        assert_eq!(lvl, 4);
        assert_eq!(beacon_range_blocks(lvl), 50.0);
        let mut effects = PlayerEffects::default();
        assert!(apply_beacon_aura(
            lvl,
            BeaconEffect::Haste,
            Some(BeaconEffect::Regeneration),
            &mut effects
        ));
    }

    #[test]
    fn warden_vibration_anger_darkness_melee_and_sonic_boom_work() {
        let mut warden = WardenState::spawn(95_002, 0.0, 64.0, 0.0);
        assert!(!warden.is_enraged());

        // 3 vibraciones dentro de 16 bloques -> anger = 105 >= 80
        assert!(warden.register_vibration(8.0));
        assert!(warden.register_vibration(8.0));
        assert!(warden.register_vibration(8.0));
        assert_eq!(warden.anger, 105);
        assert!(warden.is_enraged());

        // Paso cercano: aplica Darkness + melee pesado (30.0)
        let close = warden.step((1.5, 64.0, 0.0));
        assert!(close.apply_darkness);
        assert_eq!(close.melee_damage, 30.0);

        // Paso a media distancia (10 bloques): Sonic Boom (10.0)
        let mid = warden.step((10.0, 64.0, 0.0));
        assert_eq!(mid.sonic_boom_damage, 10.0);
    }

    #[test]
    fn boss_event_packet_encodes_show_and_health() {
        let pkt = build_v2225_boss_event_bytes(95_000, 0, "Ender Dragon", 0.75);
        assert_eq!(pkt[0], 0x4a);
        let snap_none = BossWorld::new().boss_bar_snapshot(DimensionId::Overworld);
        assert!(snap_none.is_none());

        let mut bw = BossWorld::new();
        let w = bw.spawn_wither(0.0, 64.0, 0.0).unwrap();
        let hit = bw.damage_boss(DimensionId::Overworld, w.runtime_id, 10.0);
        assert_eq!(hit, Some(0));
    }
}
