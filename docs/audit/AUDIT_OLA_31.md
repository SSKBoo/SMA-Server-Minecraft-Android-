# Auditoría — Ola 31 (Vanilla · El Mar Completo)

## Commit principal
- `0aca0cb` — `feat(vanilla): implement Olas 31-32 marine world, biomes, caves, weather, farming, and natural spawning`

## Archivos implicados
- `rust-core/src/world.rs`
- `rust-core/src/fluids.rs`
- `rust-core/src/structures.rs`
- `rust-core/src/entities.rs`
- `rust-core/src/fishing.rs`
- `rust-core/src/vehicles.rs`
- `rust-core/src/projectiles.rs`
- `rust-core/src/runtime.rs`

## Cobertura implementada verificada
1. **Sub-biomas oceánicos y flora marina (`world.rs`, `block_catalog.rs`)**
   - Generación determinista de Warm Ocean (arrecifes de coral), Deep Ocean, Cold Ocean y Frozen Ocean (icebergs y packed ice), junto con `kelp`, `seagrass`, `sea_pickle`, bloques de coral y esponja/esponja húmeda.
2. **Estructuras oceánicas (`structures.rs`)**
   - `Shipwreck`, `OceanRuin`, `BuriedTreasure` y `OceanMonument` integrados en `locate_nearest_structure` y `generate_structure_for_chunk` con loot tables dedicadas.
3. **Fauna marina con IA de nado (`entities.rs`)**
   - Clasificación `is_aquatic`, desplazamiento dentro de columnas de agua y patrullaje para `squid`, `glow_squid`, `cod`, `salmon`, `tropical_fish`, `pufferfish`, `dolphin`, `turtle`, `guardian`, `elder_guardian` y `drowned`.
4. **Conduit, Bubble Columns y Waterlogging (`fluids.rs`, `world.rs`, `leveldb_store.rs`)**
   - `BubbleColumnKind` (`detect_bubble_column` con Soul Sand y Magma), `check_conduit_frame` y `conduit_effect_radius` con buff Conduit Power en `runtime.rs`, más almacenamiento dual-layer (layer 1 waterlogging) serializado en chunks v2225 y LevelDB.
5. **Riptide, Botes y Pesca (`projectiles.rs`, `vehicles.rs`, `fishing.rs`, `runtime.rs`)**
   - Lanzamiento con Tridente Riptide en agua/lluvia, manejo de entrada/salida y navegación de botes (`Boat`), y lanzamiento/recogida de caña de pescar cableados en `runtime.rs`.

## Pruebas unitarias
- `fluids.rs`: `bubble_columns_and_conduit_frame_detect_correctly`
- `world.rs`: `waterlogged_layer1_emits_two_storages_and_dirty_chunks_drain`, `ola31_and_ola32_ocean_subbiomes_deepslate_ores_and_caves_generate`
- `entities.rs`: `ola31_32_marine_swimming_creaking_freeze_and_natural_spawner_work`
- `runtime.rs`: `ola31_and_ola32_weather_crops_conduit_and_riptide_wire_cleanly`, `ola21_vehicles_fishing_barter_and_villager_restock_wire_cleanly`
