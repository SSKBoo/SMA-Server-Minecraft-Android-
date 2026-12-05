use bytes::Bytes;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum EffectKind {
    Speed = 1,
    Slowness = 2,
    Haste = 3,
    MiningFatigue = 4,
    Strength = 5,
    InstantHealth = 6,
    JumpBoost = 8,
    Regeneration = 10,
    Resistance = 11,
    FireResistance = 12,
    WaterBreathing = 13,
    Poison = 19,
    Wither = 20,
    Absorption = 22,
    Levitation = 25,
    ConduitPower = 26,
    BadOmen = 28,
    HeroOfTheVillage = 29,
    Darkness = 30,
}

impl EffectKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "speed" => Some(Self::Speed),
            "slowness" => Some(Self::Slowness),
            "haste" => Some(Self::Haste),
            "mining_fatigue" => Some(Self::MiningFatigue),
            "strength" => Some(Self::Strength),
            "instant_health" | "healing" => Some(Self::InstantHealth),
            "jump_boost" | "jump" => Some(Self::JumpBoost),
            "regeneration" => Some(Self::Regeneration),
            "resistance" => Some(Self::Resistance),
            "fire_resistance" => Some(Self::FireResistance),
            "water_breathing" => Some(Self::WaterBreathing),
            "poison" => Some(Self::Poison),
            "wither" => Some(Self::Wither),
            "absorption" => Some(Self::Absorption),
            "levitation" => Some(Self::Levitation),
            "conduit_power" => Some(Self::ConduitPower),
            "bad_omen" => Some(Self::BadOmen),
            "hero_of_the_village" => Some(Self::HeroOfTheVillage),
            "darkness" => Some(Self::Darkness),
            _ => None,
        }
    }

    pub fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            1 => Some(Self::Speed),
            2 => Some(Self::Slowness),
            3 => Some(Self::Haste),
            4 => Some(Self::MiningFatigue),
            5 => Some(Self::Strength),
            6 => Some(Self::InstantHealth),
            8 => Some(Self::JumpBoost),
            10 => Some(Self::Regeneration),
            11 => Some(Self::Resistance),
            12 => Some(Self::FireResistance),
            13 => Some(Self::WaterBreathing),
            19 => Some(Self::Poison),
            20 => Some(Self::Wither),
            22 => Some(Self::Absorption),
            25 => Some(Self::Levitation),
            26 => Some(Self::ConduitPower),
            28 => Some(Self::BadOmen),
            29 => Some(Self::HeroOfTheVillage),
            30 => Some(Self::Darkness),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveEffect {
    pub kind: EffectKind,
    pub amplifier: u8,
    pub duration_ticks: u32,
}

#[derive(Debug, Clone, Default)]
pub struct PlayerEffects {
    active: HashMap<EffectKind, ActiveEffect>,
}

impl PlayerEffects {
    pub fn iter(&self) -> impl Iterator<Item = &ActiveEffect> {
        self.active.values()
    }

    /// Aplica un efecto y devuelve `1` (Add) o `2` (Modify) para `MobEffectPacket (0x1c)`.
    pub fn apply(&mut self, kind: EffectKind, amplifier: u8, duration_ticks: u32) -> u8 {
        let existed = self.active.contains_key(&kind);
        self.active.insert(
            kind,
            ActiveEffect {
                kind,
                amplifier,
                duration_ticks,
            },
        );
        if existed {
            2
        } else {
            1
        }
    }

    pub fn remove(&mut self, kind: EffectKind) -> bool {
        self.active.remove(&kind).is_some()
    }

    pub fn clear(&mut self) {
        self.active.clear();
    }

    pub fn clear_negative(&mut self) {
        for neg in [
            EffectKind::Slowness,
            EffectKind::Poison,
            EffectKind::Wither,
            EffectKind::Levitation,
            EffectKind::Darkness,
        ] {
            self.active.remove(&neg);
        }
    }

    pub fn has(&self, kind: EffectKind) -> bool {
        self.active.contains_key(&kind)
    }

    pub fn get(&self, kind: EffectKind) -> Option<ActiveEffect> {
        self.active.get(&kind).copied()
    }

    /// Avanza 1 tick (20 TPS) y devuelve los efectos que expiraron (`event_id = 3` Remove).
    pub fn tick(&mut self) -> Vec<EffectKind> {
        let mut expired = Vec::new();
        for (&k, eff) in self.active.iter_mut() {
            if eff.duration_ticks <= 1 {
                expired.push(k);
            } else {
                eff.duration_ticks -= 1;
            }
        }
        for k in &expired {
            self.active.remove(k);
        }
        expired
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

/// Construye `MobEffectPacket (0x1c)`: `event_id` (1=Add, 2=Modify, 3=Remove).
pub fn build_v2225_mob_effect_bytes(
    runtime_id: u64,
    event_id: u8,
    effect_id: i32,
    amplifier: i32,
    duration_ticks: i32,
) -> Bytes {
    let mut raw = Vec::with_capacity(24);
    encode_varuint32(0x1c, &mut raw); // Packet ID 28 (MobEffect)
    encode_varuint64(runtime_id, &mut raw);
    raw.push(event_id);
    encode_varuint32(zigzag32(effect_id), &mut raw);
    encode_varuint32(zigzag32(amplifier), &mut raw);
    raw.push(1); // particles = true
    encode_varuint32(zigzag32(duration_ticks), &mut raw);
    encode_varuint64(0, &mut raw); // tick = 0
    raw.push(0); // ambient = false
    Bytes::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_apply_expire_and_build_packet() {
        let mut fx = PlayerEffects::default();
        assert_eq!(fx.apply(EffectKind::FireResistance, 0, 3), 1);
        assert_eq!(fx.apply(EffectKind::FireResistance, 1, 2), 2);
        assert!(fx.has(EffectKind::FireResistance));

        assert!(fx.tick().is_empty());
        let expired = fx.tick();
        assert_eq!(expired, vec![EffectKind::FireResistance]);
        assert!(!fx.has(EffectKind::FireResistance));

        let pkt = build_v2225_mob_effect_bytes(1, 1, EffectKind::FireResistance.as_i32(), 0, 600);
        assert_eq!(pkt[0], 0x1c);
    }
}
