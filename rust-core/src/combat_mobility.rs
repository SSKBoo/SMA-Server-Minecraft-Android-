use crate::effects::EffectKind;
use crate::inventory::{InvSlot, PlayerInventory};
use crate::survival::{PlayerSurvival, INVULN_TICKS_AFTER_DAMAGE};

pub const ITEM_ELYTRA: i32 = 444;
pub const ELYTRA_MAX_DURABILITY: u16 = 432;
pub const ITEM_FIREWORK_ROCKET: i32 = 401;
pub const ITEM_SHIELD: i32 = 513;
pub const SHIELD_MAX_DURABILITY: u16 = 336;
pub const ITEM_TOTEM_OF_UNDYING: i32 = 449;
pub const ITEM_TRIDENT: i32 = 455;
pub const ITEM_CROSSBOW: i32 = 471;

#[derive(Clone, Debug, Default)]
pub struct ElytraState {
    pub gliding: bool,
    pub glide_ticks: u32,
    pub boost_ticks: u16,
}

impl ElytraState {
    pub fn can_glide(inv: &PlayerInventory, on_ground: bool) -> bool {
        if on_ground {
            return false;
        }
        let chest = &inv.armor[1];
        !chest.is_empty()
            && chest.network_id == ITEM_ELYTRA
            && chest.damage.saturating_add(1) < ELYTRA_MAX_DURABILITY
    }

    pub fn start_glide(&mut self, inv: &PlayerInventory, on_ground: bool) -> bool {
        if Self::can_glide(inv, on_ground) {
            self.gliding = true;
            true
        } else {
            false
        }
    }

    /// Avanza 1 tick de planeo: desgasta 1 punto cada 20 ticks y calcula daño cinético si impacta pared.
    pub fn step_glide(
        &mut self,
        inv: &mut PlayerInventory,
        on_ground: bool,
        vx: &mut f32,
        vy: &mut f32,
        vz: &mut f32,
        hit_wall: bool,
    ) -> f32 {
        if !self.gliding || !Self::can_glide(inv, on_ground) {
            self.gliding = false;
            self.boost_ticks = 0;
            return 0.0;
        }

        if self.boost_ticks > 0 {
            self.boost_ticks -= 1;
        } else {
            *vy = (*vy).max(-0.08);
        }

        self.glide_ticks = self.glide_ticks.wrapping_add(1);
        if self.glide_ticks.is_multiple_of(20) {
            let chest = &mut inv.armor[1];
            chest.damage = chest
                .damage
                .saturating_add(1)
                .min(ELYTRA_MAX_DURABILITY - 1);
            if chest.damage + 1 >= ELYTRA_MAX_DURABILITY {
                self.gliding = false;
            }
        }

        if hit_wall {
            let horiz_speed = (*vx * *vx + *vz * *vz).sqrt();
            if horiz_speed > 0.6 {
                *vx = 0.0;
                *vz = 0.0;
                self.gliding = false;
                return (horiz_speed * 10.0 - 3.0).max(1.0);
            }
        }
        0.0
    }

    pub fn use_firework_rocket(
        &mut self,
        inv: &mut PlayerInventory,
        flight_duration: u8,
        look_dir: (f32, f32, f32),
        vx: &mut f32,
        vy: &mut f32,
        vz: &mut f32,
    ) -> bool {
        if !self.gliding {
            return false;
        }
        let consumed = consume_one_item(inv, ITEM_FIREWORK_ROCKET);
        if !consumed {
            return false;
        }
        let dur = flight_duration.clamp(1, 3);
        let len = (look_dir.0 * look_dir.0 + look_dir.1 * look_dir.1 + look_dir.2 * look_dir.2)
            .sqrt()
            .max(0.001);
        let boost = 0.8 + 0.3 * f32::from(dur);
        *vx = (look_dir.0 / len) * boost;
        *vy = (look_dir.1 / len) * boost;
        *vz = (look_dir.2 / len) * boost;
        self.boost_ticks = u16::from(dur) * 20;
        true
    }
}

fn consume_one_item(inv: &mut PlayerInventory, network_id: i32) -> bool {
    let sel = (inv.selected_hotbar_slot as usize).min(8);
    if !inv.slots[sel].is_empty() && inv.slots[sel].network_id == network_id {
        inv.slots[sel].count -= 1;
        if inv.slots[sel].count == 0 {
            inv.slots[sel] = InvSlot::empty();
        }
        return true;
    }
    if !inv.offhand.is_empty() && inv.offhand.network_id == network_id {
        inv.offhand.count -= 1;
        if inv.offhand.count == 0 {
            inv.offhand = InvSlot::empty();
        }
        return true;
    }
    false
}

#[derive(Clone, Debug, Default)]
pub struct ShieldState {
    pub blocking: bool,
    pub cooldown_ticks: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShieldBlockResult {
    pub blocked: bool,
    pub absorbed_damage: f32,
    pub disabled_by_axe: bool,
}

impl ShieldState {
    pub fn tick(&mut self) {
        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
        }
    }

    fn find_usable_shield_mut(inv: &mut PlayerInventory) -> Option<&mut InvSlot> {
        let sel = (inv.selected_hotbar_slot as usize).min(8);
        if !inv.slots[sel].is_empty()
            && inv.slots[sel].network_id == ITEM_SHIELD
            && inv.slots[sel].damage < SHIELD_MAX_DURABILITY
        {
            return Some(&mut inv.slots[sel]);
        }
        if !inv.offhand.is_empty()
            && inv.offhand.network_id == ITEM_SHIELD
            && inv.offhand.damage < SHIELD_MAX_DURABILITY
        {
            return Some(&mut inv.offhand);
        }
        None
    }

    pub fn try_block_attack(
        &mut self,
        inv: &mut PlayerInventory,
        look_dir: (f32, f32, f32),
        attack_dir: (f32, f32, f32),
        damage: f32,
        from_axe: bool,
        ignores_shield: bool,
    ) -> ShieldBlockResult {
        if ignores_shield || !self.blocking || self.cooldown_ticks > 0 || damage <= 0.0 {
            return ShieldBlockResult::default();
        }
        let dot = look_dir.0 * attack_dir.0 + look_dir.1 * attack_dir.1 + look_dir.2 * attack_dir.2;
        if dot >= 0.0 {
            return ShieldBlockResult::default();
        }
        let Some(shield) = Self::find_usable_shield_mut(inv) else {
            return ShieldBlockResult::default();
        };
        let wear = 1u16.saturating_add(damage.floor().max(1.0) as u16);
        shield.damage = shield
            .damage
            .saturating_add(wear)
            .min(SHIELD_MAX_DURABILITY);
        if from_axe {
            self.cooldown_ticks = 100;
            self.blocking = false;
        }
        ShieldBlockResult {
            blocked: true,
            absorbed_damage: damage,
            disabled_by_axe: from_axe,
        }
    }
}

/// Intercepta daño letal (no vacío) si hay un `Totem of Undying` en mano principal u offhand.
pub fn try_trigger_totem(
    survival: &mut PlayerSurvival,
    inv: &mut PlayerInventory,
    is_void_damage: bool,
) -> bool {
    if is_void_damage {
        return false;
    }
    if !consume_one_item(inv, ITEM_TOTEM_OF_UNDYING) {
        return false;
    }
    survival.dead = false;
    survival.health = 1.0;
    survival.invuln_ticks = INVULN_TICKS_AFTER_DAMAGE;
    survival.effects.clear_negative();
    let _ = survival.effects.apply(EffectKind::Regeneration, 1, 45 * 20);
    let _ = survival.effects.apply(EffectKind::Absorption, 1, 5 * 20);
    let _ = survival
        .effects
        .apply(EffectKind::FireResistance, 0, 40 * 20);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elytra_glides_wears_every_20_ticks_boosts_and_applies_wall_kinetic_damage() {
        let mut inv = PlayerInventory::default();
        inv.armor[1] = InvSlot {
            network_id: ITEM_ELYTRA,
            count: 1,
            ..Default::default()
        };
        inv.slots[0] = InvSlot {
            network_id: ITEM_FIREWORK_ROCKET,
            count: 2,
            ..Default::default()
        };
        let mut elytra = ElytraState::default();
        assert!(!elytra.start_glide(&inv, true));
        assert!(elytra.start_glide(&inv, false));

        let (mut vx, mut vy, mut vz) = (0.0, -0.5, 0.0);
        assert!(elytra.use_firework_rocket(
            &mut inv,
            2,
            (1.0, 0.0, 0.0),
            &mut vx,
            &mut vy,
            &mut vz
        ));
        assert_eq!(inv.slots[0].count, 1);
        assert!(vx > 1.0);

        for _ in 0..20 {
            let _ = elytra.step_glide(&mut inv, false, &mut vx, &mut vy, &mut vz, false);
        }
        assert_eq!(inv.armor[1].damage, 1);

        let kinetic = elytra.step_glide(&mut inv, false, &mut vx, &mut vy, &mut vz, true);
        assert!(kinetic > 5.0);
        assert!(!elytra.gliding);
    }

    #[test]
    fn shield_blocks_frontal_and_axe_triggers_100_tick_cooldown() {
        let mut inv = PlayerInventory {
            offhand: InvSlot {
                network_id: ITEM_SHIELD,
                count: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut shield = ShieldState {
            blocking: true,
            cooldown_ticks: 0,
        };

        // Golpe por la espalda (dot > 0) no bloquea
        let back = shield.try_block_attack(
            &mut inv,
            (0.0, 0.0, 1.0),
            (0.0, 0.0, 1.0),
            6.0,
            false,
            false,
        );
        assert!(!back.blocked);

        // Golpe frontal con hacha (dot < 0) bloquea y desactiva por 100 ticks
        let front = shield.try_block_attack(
            &mut inv,
            (0.0, 0.0, 1.0),
            (0.0, 0.0, -1.0),
            8.0,
            true,
            false,
        );
        assert!(front.blocked);
        assert!(front.disabled_by_axe);
        assert_eq!(shield.cooldown_ticks, 100);
        assert!(inv.offhand.damage > 0);
    }

    #[test]
    fn totem_intercepts_lethal_non_void_damage_and_applies_buffs() {
        let mut inv = PlayerInventory {
            offhand: InvSlot {
                network_id: ITEM_TOTEM_OF_UNDYING,
                count: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut surv = PlayerSurvival::default();
        let _ = surv.effects.apply(EffectKind::Poison, 0, 200);

        // Daño de vacío no activa Totem
        assert!(!try_trigger_totem(&mut surv, &mut inv, true));
        assert_eq!(inv.offhand.count, 1);

        // Daño normal letal sí activa Totem
        assert!(try_trigger_totem(&mut surv, &mut inv, false));
        assert!(inv.offhand.is_empty());
        assert_eq!(surv.health, 1.0);
        assert!(!surv.effects.has(EffectKind::Poison));
        assert!(surv.effects.has(EffectKind::Regeneration));
        assert!(surv.effects.has(EffectKind::Absorption));
        assert!(surv.effects.has(EffectKind::FireResistance));
    }
}
