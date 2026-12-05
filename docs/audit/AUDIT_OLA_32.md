# Auditoría — Ola 32 (Vanilla · Biomas, Flora, Fauna y Clima)

## Commit principal
- `0aca0cb` — `feat(vanilla): implement Olas 31-32 marine world, biomes, caves, weather, farming, and natural spawning`

## Archivos implicados
- `rust-core/src/world.rs`
- `rust-core/src/block_catalog.rs`
- `rust-core/src/entities.rs`
- `rust-core/src/weather.rs`
- `rust-core/src/farming.rs`
- `rust-core/src/runtime.rs`

## Cobertura implementada verificada
1. **Biomas completos y cuevas (`world.rs`, `block_catalog.rs`)**
   - Cherry Grove, Mangrove Swamp, Pale Garden (1.21.4 con Pale Oak, Creaking Heart, Resin Clump, Eyeblossom), Mushroom Fields (Mycelium y champiñones gigantes), además de cuevas 3D Lush Caves, Dripstone Caves y Deep Dark.
2. **Deepslate y menas completas (`world.rs`)**
   - Transición gradual a Deepslate en Y < 8 y variantes Deepslate de todas las menas (Carbón, Hierro, Cobre, Oro, Redstone, Lapislázuli, Esmeralda, Diamante).
3. **Spawning natural y Creaking (`entities.rs`, `runtime.rs`)**
   - Spawner natural sensible a bioma, nivel de luz y medio (agua vs tierra) en Overworld y Nether; congelamiento del Creaking cuando el jugador lo mira (`set_player_look` / `ola31_32_marine_swimming_creaking_freeze_and_natural_spawner_work`).
4. **Clima real y Pararrayos (`weather.rs`, `runtime.rs`)**
   - `WeatherState` (`WeatherKind::Clear | Rain | Thunder`), transición automática/comandos, paquetes `LevelEvent` (`build_v2225_weather_level_event_bytes`), y redirección de rayos (`strike_lightning`) hacia pararrayos (`lightning_rod`).
5. **Cultivos y Bone Meal (`farming.rs`, `runtime.rs`)**
   - `apply_bone_meal` y `tick_random_crop_growth` soportando trigo, zanahorias, patatas, remolacha, melón/calabaza, caña, cactus, retoños de árbol y kelp.

## Pruebas unitarias
- `weather.rs`: `weather_transitions_and_lightning_rod_redirect_work`
- `farming.rs`: `bone_meal_grows_crops_saplings_and_kelp`
- `world.rs`: `ola31_and_ola32_ocean_subbiomes_deepslate_ores_and_caves_generate`
- `entities.rs`: `ola31_32_marine_swimming_creaking_freeze_and_natural_spawner_work`
- `runtime.rs`: `ola31_and_ola32_weather_crops_conduit_and_riptide_wire_cleanly`
