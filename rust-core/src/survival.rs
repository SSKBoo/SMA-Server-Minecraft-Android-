use crate::inventory::PlayerInventory;
use crate::item_catalog::*;

pub const MAX_HEALTH: f32 = 20.0;
pub const MAX_HUNGER: f32 = 20.0;
pub const DEFAULT_SATURATION: f32 = 5.0;
pub const INVULN_TICKS_AFTER_DAMAGE: u8 = 10;
pub const REGEN_STARVE_INTERVAL_TICKS: u16 = 80;
pub const VOID_DAMAGE_INTERVAL_TICKS: u8 = 10;
pub const VOID_Y_THRESHOLD: f32 = -64.0;
pub const VOID_DAMAGE_AMOUNT: f32 = 4.0;
pub const KNOCKBACK_Y: f32 = 0.36;
pub const KNOCKBACK_HORIZ_STRENGTH: f32 = 0.4;
pub const MAX_AIR_TICKS: u16 = 300;
pub const DROWN_DAMAGE_INTERVAL_TICKS: u8 = 20;
pub const DROWN_DAMAGE_AMOUNT: f32 = 2.0;
pub const LAVA_DAMAGE_INTERVAL_TICKS: u8 = 10;
pub const LAVA_DAMAGE_AMOUNT: f32 = 4.0;
pub const FIRE_TICKS_ON_LAVA: u16 = 300;
pub const FIRE_DAMAGE_INTERVAL_TICKS: u8 = 20;
pub const FIRE_DAMAGE_AMOUNT: f32 = 1.0;

/// Eventos de `ActorEventPacket` (0x1b).
pub const ACTOR_EVENT_HURT: i8 = 2;
pub const ACTOR_EVENT_DEATH: i8 = 3;
pub const ACTOR_EVENT_ARM_SWING: i8 = 4;
pub const ACTOR_EVENT_EATING_ITEM: i8 = 57;

/// Estados de `RespawnPacket` (0x2d).
pub const RESPAWN_STATE_SEARCHING: i8 = 0;
pub const RESPAWN_STATE_SERVER_READY: i8 = 1;
pub const RESPAWN_STATE_CLIENT_READY: i8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageResult {
    pub applied: bool,
    pub died: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SurvivalTickOutcome {
    pub damage_taken: f32,
    pub hurt_animation: bool,
    pub died: bool,
    pub attributes_dirty: bool,
}

#[derive(Debug, Clone)]
pub struct PlayerSurvival {
    pub health: f32,
    pub hunger: f32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub fall_distance: f32,
    pub invuln_ticks: u8,
    pub dead: bool,
    pub spawn_pos: Option<(i32, i32, i32)>,
    pub xp_total: u32,
    pub xp_level: u32,
    pub xp_progress: f32,
    pub air_ticks: u16,
    pub fire_ticks: u16,
    pub effects: crate::effects::PlayerEffects,
    pub advancements: crate::advancements::AdvancementProgress,
    pub dimension: i32,
    effect_tick_counter: u16,
    regen_starve_ticks: u16,
    void_ticks: u8,
    drown_ticks: u8,
    lava_ticks: u8,
    fire_damage_ticks: u8,
    was_on_ground: bool,
    last_synced_health: f32,
    last_synced_hunger: f32,
    last_synced_saturation: f32,
    last_synced_exhaustion: f32,
    last_synced_xp_level: u32,
    last_synced_xp_progress: f32,
}

impl Default for PlayerSurvival {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerSurvival {
    pub fn new() -> Self {
        Self {
            health: MAX_HEALTH,
            hunger: MAX_HUNGER,
            saturation: DEFAULT_SATURATION,
            exhaustion: 0.0,
            fall_distance: 0.0,
            invuln_ticks: 0,
            dead: false,
            spawn_pos: None,
            xp_total: 0,
            xp_level: 0,
            xp_progress: 0.0,
            air_ticks: MAX_AIR_TICKS,
            fire_ticks: 0,
            effects: crate::effects::PlayerEffects::default(),
            advancements: crate::advancements::AdvancementProgress::default(),
            dimension: 0,
            effect_tick_counter: 0,
            regen_starve_ticks: 0,
            void_ticks: 0,
            drown_ticks: 0,
            lava_ticks: 0,
            fire_damage_ticks: 0,
            was_on_ground: true,
            last_synced_health: MAX_HEALTH,
            last_synced_hunger: MAX_HUNGER,
            last_synced_saturation: DEFAULT_SATURATION,
            last_synced_exhaustion: 0.0,
            last_synced_xp_level: 0,
            last_synced_xp_progress: 0.0,
        }
    }

    /// Devuelve `true` si algún atributo sincronizable cambió desde la última sincronización,
    /// actualizando los valores cacheados para evitar spam de `UpdateAttributes (0x1d)` cada tick.
    pub fn take_dirty_attributes(&mut self) -> bool {
        let changed = !self.last_synced_health.is_finite()
            || (self.health - self.last_synced_health).abs() > 1e-4
            || (self.hunger - self.last_synced_hunger).abs() > 1e-4
            || (self.saturation - self.last_synced_saturation).abs() > 1e-4
            || (self.exhaustion - self.last_synced_exhaustion).abs() > 1e-4
            || self.xp_level != self.last_synced_xp_level
            || (self.xp_progress - self.last_synced_xp_progress).abs() > 1e-4;
        if changed {
            self.last_synced_health = self.health;
            self.last_synced_hunger = self.hunger;
            self.last_synced_saturation = self.saturation;
            self.last_synced_exhaustion = self.exhaustion;
            self.last_synced_xp_level = self.xp_level;
            self.last_synced_xp_progress = self.xp_progress;
        }
        changed
    }

    /// Fuerza que el próximo `take_dirty_attributes()` devuelva `true`.
    pub fn mark_attributes_dirty(&mut self) {
        self.last_synced_health = f32::NAN;
    }

    fn step_fall_internal(&mut self, on_ground: bool, dy: f32, ff_reduction: f32) -> f32 {
        if self.dead {
            self.fall_distance = 0.0;
            self.was_on_ground = on_ground;
            return 0.0;
        }
        if !on_ground && dy < 0.0 && dy.is_finite() {
            self.fall_distance += -dy;
        }
        let mut applied_damage = 0.0;
        if on_ground && !self.was_on_ground {
            if self.fall_distance > 3.0 {
                let raw = (self.fall_distance - 3.0).floor();
                let dmg = (raw * (1.0 - ff_reduction)).max(0.0);
                if dmg > 0.0 && self.apply_damage(dmg).applied {
                    applied_damage = dmg;
                }
            }
            self.fall_distance = 0.0;
        } else if on_ground {
            self.fall_distance = 0.0;
        }
        self.was_on_ground = on_ground;
        applied_damage
    }

    /// Acumula `fall_distance` mientras cae (`!on_ground && dy < 0.0`) y aplica daño al aterrizar.
    /// Retorna el daño aplicado (0.0 si no hubo daño o si `fall_distance <= 3.0`).
    pub fn step_fall(&mut self, on_ground: bool, dy: f32) -> f32 {
        self.step_fall_internal(on_ground, dy, 0.0)
    }

    /// Aplica daño respetando `invuln_ticks` (10 ticks = 0.5 s).
    pub fn apply_damage(&mut self, amount: f32) -> DamageResult {
        if self.dead || self.invuln_ticks > 0 || !amount.is_finite() || amount <= 0.0 {
            return DamageResult {
                applied: false,
                died: false,
            };
        }
        self.health = (self.health - amount).max(0.0);
        self.invuln_ticks = INVULN_TICKS_AFTER_DAMAGE;
        let died = self.health <= 0.0;
        if died {
            self.dead = true;
            self.health = 0.0;
        }
        DamageResult {
            applied: true,
            died,
        }
    }

    /// Aplica daño físico mitigado por las 4 ranuras de armadura y desgasta 1 punto por impacto.
    /// Devuelve `(DamageResult, armadura_rota)`.
    pub fn apply_damage_with_armor(
        &mut self,
        raw_amount: f32,
        inv: &mut PlayerInventory,
    ) -> (DamageResult, bool) {
        if self.dead || self.invuln_ticks > 0 || !raw_amount.is_finite() || raw_amount <= 0.0 {
            return (
                DamageResult {
                    applied: false,
                    died: false,
                },
                false,
            );
        }
        let defense = crate::tools::total_armor_defense(&inv.armor);
        let prot_lvl: u8 = inv
            .armor
            .iter()
            .map(|s| {
                crate::enchanting::get_enchant_level(s, crate::enchanting::EnchantId::Protection)
            })
            .sum();
        let mitigated = crate::tools::mitigate_damage(raw_amount, defense)
            * (1.0 - crate::enchanting::protection_reduction(prot_lvl));
        let res = self.apply_damage(mitigated);
        let broke = if res.applied && defense > 0.0 {
            crate::tools::damage_armor(&mut inv.armor)
        } else {
            false
        };
        (res, broke)
    }

    /// Daño por caída con soporte para `FeatherFalling` en las botas (`inv.armor[3]`).
    pub fn step_fall_with_armor(&mut self, on_ground: bool, dy: f32, inv: &PlayerInventory) -> f32 {
        let ff_lvl = crate::enchanting::get_enchant_level(
            &inv.armor[3],
            crate::enchanting::EnchantId::FeatherFalling,
        );
        let red = crate::enchanting::feather_falling_reduction(ff_lvl);
        self.step_fall_internal(on_ground, dy, red)
    }

    /// Otorga XP y recalcula `xp_level` y `xp_progress` (`0.0..1.0`).
    pub fn add_xp(&mut self, amount: u32) {
        if amount == 0 {
            return;
        }
        self.xp_total = self.xp_total.saturating_add(amount);
        let mut remaining = self.xp_total;
        let mut level = 0u32;
        loop {
            let need = xp_for_next_level(level);
            if remaining < need {
                self.xp_level = level;
                self.xp_progress = (remaining as f32 / need as f32).clamp(0.0, 0.999);
                break;
            }
            remaining -= need;
            level += 1;
        }
    }

    /// Fija el spawn personal en `(x, y + 1, z)` al interactuar con una cama.
    pub fn set_bed_spawn(&mut self, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
        let pos = (x, y + 1, z);
        self.spawn_pos = Some(pos);
        pos
    }

    /// Devuelve `true` si el reloj del mundo está en rango nocturno (`12541..=23458`).
    pub fn can_sleep_in_bed(world_time: i32) -> bool {
        let t = world_time.rem_euclid(24_000);
        (12_541..=23_458).contains(&t)
    }

    /// Aplica daño letal inmediato (p. ej. `/kill`), ignorando `invuln_ticks`.
    pub fn apply_lethal_damage(&mut self) -> bool {
        if self.dead {
            return false;
        }
        self.health = 0.0;
        self.dead = true;
        self.invuln_ticks = 0;
        true
    }

    /// Acumula `exhaustion`; al alcanzar `4.0` consume `1.0` de `saturation` (o `hunger` si `saturation == 0`).
    pub fn add_exhaustion(&mut self, amount: f32) {
        if self.dead || !amount.is_finite() || amount <= 0.0 {
            return;
        }
        self.exhaustion += amount;
        while self.exhaustion >= 4.0 {
            self.exhaustion -= 4.0;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else {
                self.hunger = (self.hunger - 1.0).max(0.0);
            }
        }
    }

    /// Avanza 1 tick (20 TPS) de supervivencia: invulnerabilidad, vacío, regeneración natural e inanición.
    /// `difficulty`: 0 = Peaceful, 1 = Easy, 2 = Normal, 3 = Hard.
    pub fn tick(&mut self, feet_y: f32, difficulty: u32) -> SurvivalTickOutcome {
        self.tick_with_env(feet_y, difficulty, false, false, None)
    }

    /// Avanza 1 tick (20 TPS) incluyendo entorno (`in_water`, `in_lava`) y mitigación de armadura opcional.
    pub fn tick_with_env(
        &mut self,
        feet_y: f32,
        difficulty: u32,
        in_water: bool,
        in_lava: bool,
        mut inv: Option<&mut PlayerInventory>,
    ) -> SurvivalTickOutcome {
        let mut out = SurvivalTickOutcome::default();
        if self.dead {
            out.attributes_dirty = self.take_dirty_attributes();
            return out;
        }

        if self.invuln_ticks > 0 {
            self.invuln_ticks -= 1;
        }

        // Ahogamiento (air_ticks: max 300 = 15 s) y extinción de fuego al tocar agua.
        let has_water_breathing = self.effects.has(crate::effects::EffectKind::WaterBreathing);
        let has_fire_resistance = self.effects.has(crate::effects::EffectKind::FireResistance);

        if in_water {
            self.fire_ticks = 0;
            self.fire_damage_ticks = 0;
            if has_water_breathing {
                self.air_ticks = MAX_AIR_TICKS;
                self.drown_ticks = 0;
            } else if self.air_ticks > 0 {
                self.air_ticks -= 1;
                self.drown_ticks = 0;
            } else {
                self.drown_ticks = self.drown_ticks.saturating_add(1);
                if self.drown_ticks >= DROWN_DAMAGE_INTERVAL_TICKS {
                    self.drown_ticks = 0;
                    let res = self.apply_damage(DROWN_DAMAGE_AMOUNT);
                    if res.applied {
                        out.damage_taken += DROWN_DAMAGE_AMOUNT;
                        out.hurt_animation = true;
                        out.died = res.died;
                    }
                }
            }
        } else {
            self.air_ticks = MAX_AIR_TICKS;
            self.drown_ticks = 0;
        }

        // Lava (4.0 cada 10 ticks + fire_ticks = 300) y Fuego (1.0 cada 20 ticks), anulados por FireResistance.
        if has_fire_resistance {
            self.fire_ticks = 0;
            self.lava_ticks = 0;
            self.fire_damage_ticks = 0;
        } else if !self.dead && in_lava {
            self.fire_ticks = FIRE_TICKS_ON_LAVA;
            self.lava_ticks = self.lava_ticks.saturating_add(1);
            if self.lava_ticks >= LAVA_DAMAGE_INTERVAL_TICKS {
                self.lava_ticks = 0;
                let res = if let Some(ref mut player_inv) = inv {
                    self.apply_damage_with_armor(LAVA_DAMAGE_AMOUNT, player_inv)
                        .0
                } else {
                    self.apply_damage(LAVA_DAMAGE_AMOUNT)
                };
                if res.applied {
                    out.damage_taken += LAVA_DAMAGE_AMOUNT;
                    out.hurt_animation = true;
                    out.died = res.died;
                }
            }
        } else {
            self.lava_ticks = 0;
        }

        if !self.dead && self.fire_ticks > 0 && !in_water {
            self.fire_ticks -= 1;
            self.fire_damage_ticks = self.fire_damage_ticks.saturating_add(1);
            if self.fire_damage_ticks >= FIRE_DAMAGE_INTERVAL_TICKS {
                self.fire_damage_ticks = 0;
                let res = self.apply_damage(FIRE_DAMAGE_AMOUNT);
                if res.applied {
                    out.damage_taken += FIRE_DAMAGE_AMOUNT;
                    out.hurt_animation = true;
                    out.died = res.died;
                }
            }
        } else if self.fire_ticks == 0 {
            self.fire_damage_ticks = 0;
        }

        if !self.dead {
            self.effect_tick_counter = self.effect_tick_counter.wrapping_add(1);
            if let Some(regen) = self.effects.get(crate::effects::EffectKind::Regeneration) {
                let interval = (50u16 >> regen.amplifier.min(2)).max(10);
                if self.effect_tick_counter.is_multiple_of(interval) && self.health < MAX_HEALTH {
                    self.health = (self.health + 1.0).min(MAX_HEALTH);
                }
            }
            if let Some(poison) = self.effects.get(crate::effects::EffectKind::Poison) {
                let interval = (25u16 >> poison.amplifier.min(2)).max(6);
                if self.effect_tick_counter.is_multiple_of(interval) && self.health > 1.0 {
                    self.health = (self.health - 1.0).max(1.0);
                    out.damage_taken += 1.0;
                    out.hurt_animation = true;
                }
            }
        }

        // Daño por vacío cada 10 ticks cuando y < -64.0.
        if !self.dead && feet_y.is_finite() && feet_y < VOID_Y_THRESHOLD {
            self.void_ticks = self.void_ticks.saturating_add(1);
            if self.void_ticks >= VOID_DAMAGE_INTERVAL_TICKS {
                self.void_ticks = 0;
                let res = self.apply_damage(VOID_DAMAGE_AMOUNT);
                if res.applied {
                    out.damage_taken += VOID_DAMAGE_AMOUNT;
                    out.hurt_animation = true;
                    out.died = res.died;
                }
            }
        } else {
            self.void_ticks = 0;
        }

        if !self.dead {
            self.regen_starve_ticks = self.regen_starve_ticks.saturating_add(1);
            if self.regen_starve_ticks >= REGEN_STARVE_INTERVAL_TICKS {
                self.regen_starve_ticks = 0;
                if self.hunger >= 18.0 && self.health < MAX_HEALTH {
                    self.health = (self.health + 1.0).min(MAX_HEALTH);
                    self.add_exhaustion(6.0);
                } else if self.hunger <= 0.0 {
                    let min_hp = if difficulty >= 3 { 0.0 } else { 1.0 };
                    if self.health > min_hp {
                        let prev_hp = self.health;
                        self.health = (self.health - 1.0).max(min_hp);
                        let delta = prev_hp - self.health;
                        if delta > 0.0 {
                            out.damage_taken += delta;
                            out.hurt_animation = true;
                            if self.health <= 0.0 {
                                self.dead = true;
                                out.died = true;
                            }
                        }
                    }
                }
            }
        }

        out.attributes_dirty = self.take_dirty_attributes();
        out
    }

    /// Consume 1 unidad del ítem comestible en el slot activo del jugador, si tiene hambre (`hunger < 20.0`).
    /// Devuelve `true` si se consumió comida y se actualizaron hambre/saturación.
    pub fn eat_held_item(&mut self, inv: &mut PlayerInventory) -> bool {
        if self.dead || self.hunger >= MAX_HUNGER {
            return false;
        }
        let idx = (inv.selected_hotbar_slot as usize).min(8);
        let held = inv.slots[idx];
        if held.is_empty() {
            return false;
        }
        let Some((food_pts, sat_pts)) = food_stats(held.network_id) else {
            return false;
        };

        if held.count <= 1 {
            inv.set_slot(idx, 0, 0, 0);
        } else {
            inv.slots[idx].count -= 1;
        }

        self.hunger = (self.hunger + food_pts).min(MAX_HUNGER);
        self.saturation = (self.saturation + sat_pts).min(self.hunger);
        true
    }

    /// Restaura el estado completo del jugador al hacer respawn.
    pub fn respawn(&mut self) {
        self.health = MAX_HEALTH;
        self.hunger = MAX_HUNGER;
        self.saturation = DEFAULT_SATURATION;
        self.exhaustion = 0.0;
        self.fall_distance = 0.0;
        self.invuln_ticks = 0;
        self.dead = false;
        self.regen_starve_ticks = 0;
        self.void_ticks = 0;
        self.drown_ticks = 0;
        self.lava_ticks = 0;
        self.fire_damage_ticks = 0;
        self.air_ticks = MAX_AIR_TICKS;
        self.fire_ticks = 0;
        self.was_on_ground = true;
        self.mark_attributes_dirty();
    }
}

pub fn xp_for_next_level(level: u32) -> u32 {
    if level <= 15 {
        2 * level + 7
    } else if level <= 30 {
        5 * level - 38
    } else {
        9 * level - 158
    }
}

/// Tabla canónica de ítems comestibles (`(hunger, saturation)` para Bedrock 1.26.60).
pub fn food_stats(network_id: i32) -> Option<(f32, f32)> {
    match network_id {
        ITEM_COOKED_BEEF => Some((8.0, 12.8)),
        ITEM_COOKED_PORKCHOP => Some((8.0, 12.8)),
        ITEM_COOKED_MUTTON => Some((6.0, 9.6)),
        ITEM_COOKED_CHICKEN => Some((6.0, 7.2)),
        ITEM_COOKED_SALMON => Some((6.0, 9.6)),
        ITEM_COOKED_COD => Some((5.0, 6.0)),
        ITEM_BAKED_POTATO => Some((5.0, 6.0)),
        ITEM_BREAD => Some((5.0, 6.0)),
        ITEM_PUMPKIN_PIE => Some((8.0, 4.8)),
        ITEM_GOLDEN_CARROT => Some((6.0, 14.4)),
        ITEM_GOLDEN_APPLE => Some((4.0, 9.6)),
        ITEM_APPLE => Some((4.0, 2.4)),
        ITEM_CARROT => Some((3.0, 3.6)),
        ITEM_BEEF | ITEM_PORKCHOP => Some((3.0, 1.8)),
        ITEM_MUTTON | ITEM_CHICKEN | ITEM_COD | ITEM_SALMON | ITEM_MELON_SLICE => Some((2.0, 1.2)),
        ITEM_SWEET_BERRIES | ITEM_GLOW_BERRIES => Some((2.0, 0.4)),
        ITEM_DRIED_KELP | ITEM_BEETROOT | ITEM_POTATO => Some((1.0, 0.6)),
        _ => None,
    }
}

/// Calcula vector de knockback normalizado alejándose de `attacker_xz` hacia `target_xz`, con `vy = 0.36`.
pub fn compute_knockback(
    attacker_xz: (f32, f32),
    target_xz: (f32, f32),
    strength: f32,
) -> (f32, f32, f32) {
    let dx = target_xz.0 - attacker_xz.0;
    let dz = target_xz.1 - attacker_xz.1;
    let dist_sq = dx * dx + dz * dz;
    if dist_sq > 1e-6 && dist_sq.is_finite() {
        let dist = dist_sq.sqrt();
        ((dx / dist) * strength, KNOCKBACK_Y, (dz / dist) * strength)
    } else {
        (0.0, KNOCKBACK_Y, strength)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fall_above_3_blocks_damages_and_below_does_not() {
        let mut s = PlayerSurvival::new();
        // Caída de exactamente 3.0 bloques: no debe dañar.
        assert_eq!(s.step_fall(false, -1.5), 0.0);
        assert_eq!(s.step_fall(false, -1.5), 0.0);
        assert_eq!(s.step_fall(true, 0.0), 0.0);
        assert_eq!(s.health, 20.0);
        assert_eq!(s.fall_distance, 0.0);

        // Caída de 6.5 bloques -> (6.5 - 3.0).floor() = 3.0 de daño.
        assert_eq!(s.step_fall(false, -3.5), 0.0);
        assert_eq!(s.step_fall(false, -3.0), 0.0);
        let dmg = s.step_fall(true, 0.0);
        assert_eq!(dmg, 3.0);
        assert_eq!(s.health, 17.0);
        assert_eq!(s.fall_distance, 0.0);
    }

    #[test]
    fn invuln_ticks_blocks_double_damage() {
        let mut s = PlayerSurvival::new();
        let first = s.apply_damage(4.0);
        assert!(first.applied);
        assert_eq!(s.health, 16.0);
        assert_eq!(s.invuln_ticks, 10);

        // Segundo golpe inmediato dentro de la ventana de 10 ticks: bloqueado.
        let second = s.apply_damage(4.0);
        assert!(!second.applied);
        assert_eq!(s.health, 16.0);

        // Avanzar 10 ticks -> vuelve a aceptar daño.
        for _ in 0..10 {
            let _ = s.tick(64.0, 2);
        }
        assert_eq!(s.invuln_ticks, 0);
        let third = s.apply_damage(4.0);
        assert!(third.applied);
        assert_eq!(s.health, 12.0);
    }

    #[test]
    fn hunger_regenerates_at_18_and_eat_item_restores() {
        let mut s = PlayerSurvival::new();
        s.health = 16.0;
        s.hunger = 18.0;
        s.saturation = 5.0;

        for _ in 0..79 {
            let _ = s.tick(64.0, 2);
        }
        assert_eq!(s.health, 16.0);

        // Al tick 80 regenera +1.0 HP y suma 6.0 de exhaustion (drena 1.0 saturation y deja 2.0 exhaustion).
        let out = s.tick(64.0, 2);
        assert_eq!(s.health, 17.0);
        assert_eq!(s.saturation, 4.0);
        assert_eq!(s.exhaustion, 2.0);
        assert!(out.attributes_dirty);

        // Comer cooked_beef (network_id 274) con hambre baja restaura hunger y descuenta del slot activo.
        s.hunger = 10.0;
        s.saturation = 1.0;
        let mut inv = PlayerInventory {
            selected_hotbar_slot: 0,
            ..Default::default()
        };
        inv.set_slot(0, 274, 3, 0);

        assert!(s.eat_held_item(&mut inv));
        assert_eq!(inv.slots[0].count, 2);
        assert_eq!(s.hunger, 18.0);
        assert_eq!(s.saturation, 13.8);
    }

    #[test]
    fn starvation_respects_difficulty_floor() {
        // Normal (difficulty = 2): baja hasta 1.0 HP.
        let mut normal = PlayerSurvival::new();
        normal.hunger = 0.0;
        normal.saturation = 0.0;
        normal.health = 2.0;
        for _ in 0..80 {
            let _ = normal.tick(64.0, 2);
        }
        assert_eq!(normal.health, 1.0);
        for _ in 0..80 {
            let _ = normal.tick(64.0, 2);
        }
        assert_eq!(normal.health, 1.0);
        assert!(!normal.dead);

        // Hard (difficulty = 3): baja hasta 0.0 HP y muere.
        let mut hard = PlayerSurvival::new();
        hard.hunger = 0.0;
        hard.saturation = 0.0;
        hard.health = 1.0;
        for _ in 0..80 {
            let _ = hard.tick(64.0, 3);
        }
        assert_eq!(hard.health, 0.0);
        assert!(hard.dead);
    }

    #[test]
    fn death_and_respawn_restore_20_hp() {
        let mut s = PlayerSurvival::new();
        let res = s.apply_damage(25.0);
        assert!(res.applied);
        assert!(res.died);
        assert!(s.dead);
        assert_eq!(s.health, 0.0);

        s.hunger = 4.0;
        s.saturation = 0.0;
        // Mientras no llegue Respawn state=2, la salud sigue en 0 aunque pasen ticks.
        for _ in 0..40 {
            let out = s.tick(64.0, 2);
            assert_eq!(s.health, 0.0);
            assert!(s.dead);
            assert!(!out.died);
        }
        s.respawn();
        assert!(!s.dead);
        assert_eq!(s.health, 20.0);
        assert_eq!(s.hunger, 20.0);
        assert_eq!(s.saturation, 5.0);
        assert!(s.take_dirty_attributes());
    }

    #[test]
    fn void_damage_ticks_every_10_ticks() {
        let mut s = PlayerSurvival::new();
        for _ in 0..9 {
            let out = s.tick(-65.0, 2);
            assert_eq!(out.damage_taken, 0.0);
        }
        let tenth = s.tick(-65.0, 2);
        assert_eq!(tenth.damage_taken, 4.0);
        assert_eq!(s.health, 16.0);
        assert!(tenth.hurt_animation);
    }

    #[test]
    fn knockback_vector_points_away_from_attacker() {
        let (vx, vy, vz) = compute_knockback((0.0, 0.0), (3.0, 4.0), 0.5);
        assert!((vx - 0.3).abs() < 1e-5);
        assert!((vy - 0.36).abs() < 1e-5);
        assert!((vz - 0.4).abs() < 1e-5);
    }

    #[test]
    fn armor_bed_xp_drowning_and_lava_fire_work() {
        let mut s = PlayerSurvival::new();
        let mut inv = PlayerInventory::default();
        // Armadura de diamante completa (defensa 20 -> 80% mitigación)
        inv.armor[0].network_id = ITEM_DIAMOND_HELMET;
        inv.armor[0].count = 1;
        inv.armor[1].network_id = ITEM_DIAMOND_CHESTPLATE;
        inv.armor[1].count = 1;
        inv.armor[2].network_id = ITEM_DIAMOND_LEGGINGS;
        inv.armor[2].count = 1;
        inv.armor[3].network_id = ITEM_DIAMOND_BOOTS;
        inv.armor[3].count = 1;

        let (res, broke) = s.apply_damage_with_armor(10.0, &mut inv);
        assert!(res.applied);
        assert!(!broke);
        assert!((s.health - 18.0).abs() < 1e-4);
        assert_eq!(inv.armor[0].damage, 1);

        // Cama + salto de noche
        assert_eq!(s.set_bed_spawn(10, 64, -5), (10, 65, -5));
        assert!(PlayerSurvival::can_sleep_in_bed(13_000));
        assert!(!PlayerSurvival::can_sleep_in_bed(6_000));

        // XP
        s.add_xp(7);
        assert_eq!(s.xp_level, 1);
        assert!(s.take_dirty_attributes());

        // Ahogamiento: 300 ticks agotando aire + 20 ticks aplicando 2.0 (sin regeneración natural)
        s.hunger = 10.0;
        s.invuln_ticks = 0;
        let hp_before_drown = s.health;
        for _ in 0..320 {
            let _ = s.tick_with_env(64.0, 2, true, false, None);
        }
        assert_eq!(s.air_ticks, 0);
        assert!((s.health - (hp_before_drown - 2.0)).abs() < 1e-4);

        // Lava (4.0 cada 10 ticks + fire_ticks = 300) y extinción al tocar agua
        s.invuln_ticks = 0;
        let hp_before_lava = s.health;
        for _ in 0..10 {
            let _ = s.tick_with_env(64.0, 2, false, true, None);
        }
        assert_eq!(s.fire_ticks, FIRE_TICKS_ON_LAVA - 1);
        assert!((s.health - (hp_before_lava - LAVA_DAMAGE_AMOUNT)).abs() < 1e-4);

        // Tocar agua apaga el fuego
        let _ = s.tick_with_env(64.0, 2, true, false, None);
        assert_eq!(s.fire_ticks, 0);

        // FireResistance anula lava/fuego y WaterBreathing evita ahogamiento
        s.effects
            .apply(crate::effects::EffectKind::FireResistance, 0, 100);
        s.effects
            .apply(crate::effects::EffectKind::WaterBreathing, 0, 100);
        let hp_fx = s.health;
        for _ in 0..20 {
            let _ = s.tick_with_env(64.0, 2, true, true, None);
        }
        assert_eq!(s.health, hp_fx);
        assert_eq!(s.air_ticks, MAX_AIR_TICKS);

        // Regeneration y Poison
        s.effects.clear();
        s.health = 10.0;
        s.effects
            .apply(crate::effects::EffectKind::Regeneration, 0, 60);
        for _ in 0..50 {
            let _ = s.tick_with_env(64.0, 2, false, false, None);
        }
        assert_eq!(s.health, 11.0);
        s.effects.clear();
        s.effects.apply(crate::effects::EffectKind::Poison, 0, 30);
        for _ in 0..25 {
            let _ = s.tick_with_env(64.0, 2, false, false, None);
        }
        assert_eq!(s.health, 10.0);
    }
}
