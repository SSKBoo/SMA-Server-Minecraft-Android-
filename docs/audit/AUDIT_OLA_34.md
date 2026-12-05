# Auditoría — Ola 34 (Vanilla · Jefes, Mobs y Combate Real)

## Commit principal
- `f1ead0e` — `feat(vanilla): implement Olas 33-35 living villages, bosses, raids, GUIs, copper/sculk, and gameplay triggers`

## Archivos implicados
- `rust-core/src/bosses.rs`
- `rust-core/src/raids.rs`
- `rust-core/src/entities.rs`
- `rust-core/src/combat_mobility.rs`
- `rust-core/src/projectiles.rs`
- `rust-core/src/runtime.rs`

## Cobertura implementada verificada
1. **Ender Dragon, Wither y Warden (`bosses.rs`, `runtime.rs`)**
   - `EnderDragonState` con fases de vuelo/percha, End Crystals curativos (`alive_crystals`, `destroy_crystal`), respiración de aliento del dragón y apertura de portal de salida + `DragonEgg` al derrotarlo (`DragonDefeatOutcome`).
   - `WitherState` con estructura T de Soul Sand + calaveras (`detect_wither_t_structure`), carga inicial invulnerable, fase de armadura (<50% HP), lanzamiento de calaveras con explosión/proximidad y drop de Nether Star.
   - `WardenState` con detección por vibración Sculk (`sculk.rs`), medidor de ira (`anger`), efecto Darkness y Sonic Boom que atraviesa obstáculos.
   - Cableado real de `AddActor`, `BossEvent` y daño en bucle principal de `runtime.rs`.
2. **Raids naturales (`raids.rs`, `runtime.rs`)**
   - Activación automática al entrar a una aldea con efecto `Bad Omen`, oleadas escalonadas (Pillagers, Vindicators, Ravagers, Evokers, Witches), drop de `Totem of Undying` y efecto `Hero of the Village` al completar.
3. **Conducta por especie y movilidad/combate del jugador (`entities.rs`, `combat_mobility.rs`, `projectiles.rs`)**
   - Disparo y cooldowns reales para esqueletos, blazes (bolas de fuego), ghasts (bolas explosivas), teleportación y aggro por mirada en endermen, doma de lobos/gatos y montura de caballos/cerdos/striders.
   - Uso en runtime de Escudo (`ShieldState::try_block_attack`, cooldown 100 ticks por hacha), Elytra + cohetes pirotécnicos (`ElytraState::step_glide`, `use_firework_rocket`), Ballesta (carga, Multishot, Piercing) y Tridente (lanzamiento, Loyalty, Channeling, Impaling).

## Pruebas unitarias
- `bosses.rs`: `ender_dragon_phases_crystals_and_portal_progression_work`, `wither_t_structure_charging_armor_and_beacon_levels_work`, `warden_vibration_anger_darkness_melee_and_sonic_boom_work`, `boss_world_unified_damage_outcomes_and_boss_event_packet_work`
- `raids.rs`: `raid_spawns_waves_drops_totem_and_grants_hero_discount`
- `combat_mobility.rs`: `elytra_glides_wears_every_20_ticks_boosts_and_applies_wall_kinetic_damage`, `shield_blocks_frontal_and_axe_triggers_100_tick_cooldown`, `totem_intercepts_lethal_non_void_damage_and_applies_buffs`
- `projectiles.rs`: `trident_loyalty_channeling_impaling_and_crossbow_multishot_piercing_work`
- `entities.rs`: `ola34_ranged_skeleton_blaze_enderman_aggro_and_cat_taming_work`
- `runtime.rs`: `ola34_bosses_raids_ranged_mobs_and_mobility_wire_cleanly`
