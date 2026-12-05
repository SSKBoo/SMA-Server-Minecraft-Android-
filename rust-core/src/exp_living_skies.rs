//! Ola 38A — Pack Experimental `LivingSkiesWeather` (cielos vivos, auroras, meteoros y partículas por bioma).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkyAtmosphereEvent {
    Clear,
    AuroraBorealis,
    MeteorShower,
    DuskFireflies,
    LushCaveSpores,
    DesertSandstorm,
    SnowBlizzard,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AtmosphereSnapshot {
    pub event: SkyAtmosphereEvent,
    pub wind_x: f32,
    pub wind_z: f32,
    pub fog_density: f32,
    pub particle_id: &'static str,
    pub spawn_rate: u8,
}

/// Evalúa el evento atmosférico determinista según bioma, hora del día (`0..24000`), altura `y` y lluvia.
pub fn evaluate_living_sky(
    enabled: bool,
    biome_name: &str,
    world_time: i32,
    player_y: i32,
    raining: bool,
    day_count: u64,
) -> AtmosphereSnapshot {
    let clear = AtmosphereSnapshot {
        event: SkyAtmosphereEvent::Clear,
        wind_x: 0.0,
        wind_z: 0.0,
        fog_density: 0.0,
        particle_id: "",
        spawn_rate: 0,
    };
    if !enabled {
        return clear;
    }

    let time_mod = world_time.rem_euclid(24_000);
    let is_night = (13_000..=22_500).contains(&time_mod);
    let is_dusk = (11_500..=14_000).contains(&time_mod);
    let b = biome_name.to_ascii_lowercase();

    if player_y < 48 && (b.contains("lush") || b.contains("cave")) {
        return AtmosphereSnapshot {
            event: SkyAtmosphereEvent::LushCaveSpores,
            wind_x: 0.05,
            wind_z: -0.03,
            fog_density: 0.25,
            particle_id: "minecraft:spore_blossom_ambient_particle",
            spawn_rate: 6,
        };
    }

    if raining && (b.contains("desert") || b.contains("badlands")) {
        return AtmosphereSnapshot {
            event: SkyAtmosphereEvent::DesertSandstorm,
            wind_x: 0.85,
            wind_z: 0.35,
            fog_density: 0.65,
            particle_id: "minecraft:falling_dust_sand_particle",
            spawn_rate: 12,
        };
    }

    if raining
        && (b.contains("snow") || b.contains("ice") || b.contains("frozen") || b.contains("taiga"))
    {
        return AtmosphereSnapshot {
            event: SkyAtmosphereEvent::SnowBlizzard,
            wind_x: -0.7,
            wind_z: 0.45,
            fog_density: 0.55,
            particle_id: "minecraft:falling_dust_top_snow_particle",
            spawn_rate: 10,
        };
    }

    if is_night
        && (b.contains("snow") || b.contains("ice") || b.contains("taiga") || b.contains("frozen"))
    {
        return AtmosphereSnapshot {
            event: SkyAtmosphereEvent::AuroraBorealis,
            wind_x: 0.1,
            wind_z: 0.0,
            fog_density: 0.15,
            particle_id: "minecraft:endrod",
            spawn_rate: 5,
        };
    }

    if is_night && day_count % 3 == 0 {
        return AtmosphereSnapshot {
            event: SkyAtmosphereEvent::MeteorShower,
            wind_x: 0.4,
            wind_z: -0.2,
            fog_density: 0.05,
            particle_id: "minecraft:sparkler_emitter",
            spawn_rate: 4,
        };
    }

    if is_dusk
        && (b.contains("swamp")
            || b.contains("forest")
            || b.contains("mangrove")
            || b.contains("plains"))
    {
        return AtmosphereSnapshot {
            event: SkyAtmosphereEvent::DuskFireflies,
            wind_x: 0.08,
            wind_z: 0.08,
            fog_density: 0.12,
            particle_id: "minecraft:villager_happy",
            spawn_rate: 7,
        };
    }

    clear
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_mode_always_returns_clear() {
        let s = evaluate_living_sky(false, "snowy_taiga", 16_000, 70, false, 3);
        assert_eq!(s.event, SkyAtmosphereEvent::Clear);
    }

    #[test]
    fn triggers_aurora_sandstorm_and_fireflies_by_biome_and_time() {
        let aurora = evaluate_living_sky(true, "snowy_taiga", 16_000, 70, false, 1);
        assert_eq!(aurora.event, SkyAtmosphereEvent::AuroraBorealis);

        let storm = evaluate_living_sky(true, "desert", 6_000, 70, true, 1);
        assert_eq!(storm.event, SkyAtmosphereEvent::DesertSandstorm);
        assert!(storm.wind_x > 0.5);

        let flies = evaluate_living_sky(true, "swamp", 12_500, 64, false, 1);
        assert_eq!(flies.event, SkyAtmosphereEvent::DuskFireflies);
    }
}
