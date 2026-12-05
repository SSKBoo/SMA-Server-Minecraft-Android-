use std::collections::{HashMap, HashSet};

use crate::redstone::{block_state_hash_nbtx_props, NbtProp};
use crate::world::ChunkStore;

pub const MAX_COPPER_BLOCKS: usize = 2048;
pub const MAX_SCULK_SENSORS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CopperOxidationStage {
    Unaffected = 0,
    Exposed = 1,
    Weathered = 2,
    Oxidized = 3,
}

impl CopperOxidationStage {
    pub fn next(self) -> Option<Self> {
        match self {
            Self::Unaffected => Some(Self::Exposed),
            Self::Exposed => Some(Self::Weathered),
            Self::Weathered => Some(Self::Oxidized),
            Self::Oxidized => None,
        }
    }

    pub fn prev(self) -> Option<Self> {
        match self {
            Self::Unaffected => None,
            Self::Exposed => Some(Self::Unaffected),
            Self::Weathered => Some(Self::Exposed),
            Self::Oxidized => Some(Self::Weathered),
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            Self::Unaffected => "",
            Self::Exposed => "exposed_",
            Self::Weathered => "weathered_",
            Self::Oxidized => "oxidized_",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CopperBlockState {
    pub base_variant: String, // e.g. "copper_block", "cut_copper", "copper_bulb"
    pub stage: CopperOxidationStage,
    pub waxed: bool,
    pub age_ticks: u32,
}

impl CopperBlockState {
    pub fn new(base_variant: &str) -> Self {
        Self {
            base_variant: base_variant.to_string(),
            stage: CopperOxidationStage::Unaffected,
            waxed: false,
            age_ticks: 0,
        }
    }

    pub fn block_name(&self) -> String {
        let wax = if self.waxed { "waxed_" } else { "" };
        if self.stage == CopperOxidationStage::Unaffected && self.base_variant == "copper_block" {
            format!("minecraft:{}copper_block", wax)
        } else {
            let v = if self.base_variant == "copper_block" {
                "copper"
            } else {
                self.base_variant.as_str()
            };
            format!("minecraft:{}{}{}", wax, self.stage.prefix(), v)
        }
    }

    pub fn runtime_hash(&self) -> u32 {
        block_state_hash_nbtx_props(&self.block_name(), &[])
    }

    pub fn wax(&mut self) -> bool {
        if self.waxed {
            return false;
        }
        self.waxed = true;
        true
    }

    /// Raspa con hacha: si está encerado quita cera; si no, retrocede 1 etapa de oxidación.
    pub fn scrape_with_axe(&mut self) -> bool {
        if self.waxed {
            self.waxed = false;
            return true;
        }
        if let Some(prev) = self.stage.prev() {
            self.stage = prev;
            self.age_ticks = 0;
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopperBulbState {
    pub lit: bool,
    pub powered: bool,
}

impl CopperBulbState {
    /// Biestable: conmuta `lit` únicamente en el flanco de subida de redstone.
    pub fn on_redstone_pulse(&mut self, power_on: bool) -> bool {
        let rising = power_on && !self.powered;
        self.powered = power_on;
        if rising {
            self.lit = !self.lit;
        }
        self.lit
    }

    pub fn runtime_hash(&self, stage: CopperOxidationStage, waxed: bool) -> u32 {
        let wax = if waxed { "waxed_" } else { "" };
        let name = format!("minecraft:{}{}copper_bulb", wax, stage.prefix());
        block_state_hash_nbtx_props(&name, &[NbtProp::Byte("lit", u8::from(self.lit))])
    }
}

#[derive(Default)]
pub struct CopperWorld {
    pub blocks: HashMap<(i32, i32, i32), CopperBlockState>,
    pub bulbs: HashMap<(i32, i32, i32), CopperBulbState>,
}

impl CopperWorld {
    pub fn register(&mut self, pos: (i32, i32, i32), base_variant: &str) {
        if self.blocks.len() >= MAX_COPPER_BLOCKS && !self.blocks.contains_key(&pos) {
            return;
        }
        self.blocks.insert(pos, CopperBlockState::new(base_variant));
        if base_variant == "copper_bulb" {
            self.bulbs.entry(pos).or_default();
        }
    }

    pub fn tick_oxidation(
        &mut self,
        store: &mut ChunkStore,
        stage_ticks: u32,
    ) -> Vec<(i32, i32, i32)> {
        let mut changed = Vec::new();
        for (&pos, st) in &mut self.blocks {
            if st.waxed {
                continue;
            }
            st.age_ticks = st.age_ticks.saturating_add(1);
            if st.age_ticks >= stage_ticks {
                st.age_ticks = 0;
                if let Some(next) = st.stage.next() {
                    st.stage = next;
                    store.set_block(pos.0, pos.1, pos.2, st.runtime_hash());
                    changed.push(pos);
                }
            }
        }
        changed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VibrationKind {
    Step,
    Flap,
    ProjectileLand,
    EntityInteract,
    BlockPlace,
    BlockDestroy,
    Explosion,
}

impl VibrationKind {
    pub fn signal_strength(self) -> u8 {
        match self {
            Self::Step => 1,
            Self::Flap => 2,
            Self::ProjectileLand => 3,
            Self::EntityInteract => 6,
            Self::BlockPlace => 12,
            Self::BlockDestroy => 13,
            Self::Explosion => 15,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SculkSensor {
    pub pos: (i32, i32, i32),
    pub calibrated: bool,
    pub filter_freq: u8,
    pub active_ticks: u8,
    pub current_power: u8,
}

impl SculkSensor {
    pub fn radius(&self) -> f32 {
        if self.calibrated {
            16.0
        } else {
            8.0
        }
    }
}

fn wool_block_hashes() -> HashSet<u32> {
    let colors = [
        "white",
        "orange",
        "magenta",
        "light_blue",
        "yellow",
        "lime",
        "pink",
        "gray",
        "light_gray",
        "cyan",
        "purple",
        "blue",
        "brown",
        "green",
        "red",
        "black",
    ];
    colors
        .into_iter()
        .map(|c| block_state_hash_nbtx_props(&format!("minecraft:{}_wool", c), &[]))
        .collect()
}

pub fn is_occluded_by_wool(
    store: &ChunkStore,
    sensor: (i32, i32, i32),
    src: (i32, i32, i32),
    wool_hashes: &HashSet<u32>,
) -> bool {
    let dx = (src.0 - sensor.0) as f32;
    let dy = (src.1 - sensor.1) as f32;
    let dz = (src.2 - sensor.2) as f32;
    let steps = dx.abs().max(dy.abs()).max(dz.abs()).ceil() as i32;
    if steps <= 1 {
        return false;
    }
    for s in 1..steps {
        let t = (s as f32) / (steps as f32);
        let x = (sensor.0 as f32 + dx * t).round() as i32;
        let y = (sensor.1 as f32 + dy * t).round() as i32;
        let z = (sensor.2 as f32 + dz * t).round() as i32;
        if (x, y, z) == sensor || (x, y, z) == src {
            continue;
        }
        if wool_hashes.contains(&store.get_block(x, y, z)) {
            return true;
        }
    }
    false
}

#[derive(Clone, Debug, Default)]
pub struct ShriekerState {
    pub warning_level: u8,
    pub cooldown_ticks: u16,
    pub shrieking: bool,
}

impl ShriekerState {
    pub fn trigger(&mut self, from_sculk_sensor: bool) -> bool {
        if !from_sculk_sensor || self.cooldown_ticks > 0 {
            return false;
        }
        self.warning_level = self.warning_level.saturating_add(1).min(4);
        self.cooldown_ticks = 200;
        self.shrieking = true;
        self.warning_level >= 4
    }

    pub fn tick(&mut self) {
        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
            if self.cooldown_ticks == 0 {
                self.shrieking = false;
            }
        }
    }
}

pub struct SculkWorld {
    pub sensors: HashMap<(i32, i32, i32), SculkSensor>,
    pub shriekers: HashMap<(i32, i32, i32), ShriekerState>,
    wool_hashes: HashSet<u32>,
}

impl Default for SculkWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl SculkWorld {
    pub fn new() -> Self {
        Self {
            sensors: HashMap::new(),
            shriekers: HashMap::new(),
            wool_hashes: wool_block_hashes(),
        }
    }

    pub fn register_shrieker(&mut self, pos: (i32, i32, i32)) {
        self.shriekers.entry(pos).or_default();
    }

    pub fn on_vibration_near_shrieker(&mut self, src: (i32, i32, i32)) -> Option<(i32, i32, i32)> {
        let mut summon_at = None;
        for (&pos, shrieker) in &mut self.shriekers {
            let dx = (pos.0 - src.0).abs();
            let dy = (pos.1 - src.1).abs();
            let dz = (pos.2 - src.2).abs();
            if dx <= 8 && dy <= 8 && dz <= 8 && shrieker.trigger(true) {
                summon_at = Some(pos);
            }
        }
        summon_at
    }

    pub fn register_sensor(&mut self, pos: (i32, i32, i32), calibrated: bool, filter_freq: u8) {
        if self.sensors.len() >= MAX_SCULK_SENSORS && !self.sensors.contains_key(&pos) {
            return;
        }
        self.sensors.insert(
            pos,
            SculkSensor {
                pos,
                calibrated,
                filter_freq: filter_freq.clamp(1, 15),
                active_ticks: 0,
                current_power: 0,
            },
        );
    }

    pub fn emit_vibration(
        &mut self,
        store: &ChunkStore,
        src: (i32, i32, i32),
        kind: VibrationKind,
    ) -> Vec<((i32, i32, i32), u8)> {
        let freq = kind.signal_strength();
        let mut triggered = Vec::new();
        for (&pos, sensor) in &mut self.sensors {
            let dx = (pos.0 - src.0) as f32;
            let dy = (pos.1 - src.1) as f32;
            let dz = (pos.2 - src.2) as f32;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > sensor.radius() {
                continue;
            }
            if sensor.calibrated && sensor.filter_freq != freq {
                continue;
            }
            if is_occluded_by_wool(store, pos, src, &self.wool_hashes) {
                continue;
            }
            sensor.active_ticks = 30;
            sensor.current_power = freq;
            triggered.push((pos, freq));
        }
        triggered
    }

    pub fn tick(&mut self) {
        for s in self.sensors.values_mut() {
            if s.active_ticks > 0 {
                s.active_ticks -= 1;
                if s.active_ticks == 0 {
                    s.current_power = 0;
                }
            }
        }
        for sh in self.shriekers.values_mut() {
            sh.tick();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copper_oxidation_wax_scrape_and_bulb_toggle_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let mut cw = CopperWorld::default();
        cw.register((0, 64, 0), "copper_block");
        cw.register((2, 64, 0), "copper_bulb");

        // Progresión de oxidación
        let changed = cw.tick_oxidation(&mut store, 10);
        assert!(changed.is_empty());
        for _ in 0..9 {
            let _ = cw.tick_oxidation(&mut store, 10);
        }
        assert_eq!(cw.blocks[&(0, 64, 0)].stage, CopperOxidationStage::Exposed);

        // Encerar detiene oxidación; hacha quita cera y luego desoxida
        assert!(cw.blocks.get_mut(&(0, 64, 0)).unwrap().wax());
        for _ in 0..20 {
            let _ = cw.tick_oxidation(&mut store, 10);
        }
        assert_eq!(cw.blocks[&(0, 64, 0)].stage, CopperOxidationStage::Exposed);

        assert!(cw.blocks.get_mut(&(0, 64, 0)).unwrap().scrape_with_axe()); // quita cera
        assert!(!cw.blocks[&(0, 64, 0)].waxed);
        assert!(cw.blocks.get_mut(&(0, 64, 0)).unwrap().scrape_with_axe()); // Exposed -> Unaffected
        assert_eq!(
            cw.blocks[&(0, 64, 0)].stage,
            CopperOxidationStage::Unaffected
        );

        // Copper bulb biestable
        let bulb = cw.bulbs.get_mut(&(2, 64, 0)).unwrap();
        assert!(bulb.on_redstone_pulse(true));
        assert!(bulb.on_redstone_pulse(true)); // sigue encendido sin flanco
        assert!(bulb.on_redstone_pulse(false)); // flanco bajada no apaga
        assert!(!bulb.on_redstone_pulse(true)); // segundo flanco subida apaga
    }

    #[test]
    fn sculk_sensor_calibrated_frequency_and_wool_occlusion_work() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let mut sw = SculkWorld::new();
        sw.register_sensor((0, 64, 0), false, 0);
        sw.register_sensor((12, 64, 0), true, 13); // radio 16, solo BlockDestroy(13)

        // BlockPlace(12) en (2,64,0) -> activa sensor normal (radio 8), NO calibrado (filtro 13)
        let res1 = sw.emit_vibration(&store, (2, 64, 0), VibrationKind::BlockPlace);
        assert_eq!(res1, vec![((0, 64, 0), 12)]);

        // BlockDestroy(13) en (2,64,0) -> activa ambos (calibrado está a 10 <= 16)
        let res2 = sw.emit_vibration(&store, (2, 64, 0), VibrationKind::BlockDestroy);
        assert_eq!(res2.len(), 2);

        // Oclusión con bloque de lana entre (0,64,0) y (4,64,0)
        let red_wool = block_state_hash_nbtx_props("minecraft:red_wool", &[]);
        store.set_block(2, 64, 0, red_wool);
        let res3 = sw.emit_vibration(&store, (4, 64, 0), VibrationKind::Explosion);
        assert!(!res3.iter().any(|&(p, _)| p == (0, 64, 0)));
    }

    #[test]
    fn shrieker_accumulates_warnings_and_summons_warden() {
        let mut sw = SculkWorld::new();
        sw.register_shrieker((10, -50, 10));
        for w in 1..=3 {
            assert!(sw.on_vibration_near_shrieker((12, -50, 12)).is_none());
            assert_eq!(sw.shriekers[&(10, -50, 10)].warning_level, w);
            for _ in 0..200 {
                sw.tick();
            }
        }
        assert_eq!(
            sw.on_vibration_near_shrieker((12, -50, 12)),
            Some((10, -50, 10))
        );
    }
}
