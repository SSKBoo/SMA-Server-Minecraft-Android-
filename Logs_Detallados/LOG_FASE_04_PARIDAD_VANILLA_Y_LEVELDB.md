# LOG FASE 04 — GAP-08: Paridad Vanilla 26.60 Completa + Consolidación LevelDB

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main`

---

## 1. Resumen de Brechas Cerradas en Fase 4 (GAP-08)

1. **Biomas 3D End-to-End (`rust-core/src/dimensions.rs`, `rust-core/src/world.rs`, `rust-core/src/runtime.rs`)**:
   - Añadido `NetherBiome::bedrock_id()` (`8`, `178..=181`) y cableado `NetherGenerator::column_biome()` al clasificador determinista `nether_biome_at()`.
   - Expuesto `ChunkStore::biome_at_3d(x, y, z) -> i32` y el catálogo `world::biome_id_name(id) -> &'static str` con todos los biomas de Overworld, cuevas 3D (`187..=196`), Nether (`8`, `178..=181`) y End (`9`).
   - Eliminada la bifurcación `if dim_id == 0` en `ChunkBuildSnapshot::build_chunk_payload_for_dim()` para unificar la serialización 3D por subchunk en todas las dimensiones.
   - Actualizado `/biome` en `runtime.rs` para consultar `store_for_dimension(progress.dimension).lock()` y `biome_at_3d(px, py, pz)` en lugar del generador 2D de superficie.

2. **Cobertura Completa de `PartialAabbCache` + Corrección de Escalón e Hilo Multi-Dimensión (`rust-core/src/physics.rs`, `rust-core/src/runtime.rs`)**:
   - Ampliados `block_collision_boxes()` y `PartialAabbCache` (O(1) lookup por `block_runtime_id` NBTX) para cubrir losas (`bottom`/`top` de piedra, madera, pizarra, cobre, tuff, cerezo, bambú), escaleras (`weirdo_direction 0..=3`), vallas/muros/rejas/paneles (`1.5` de alto), trampillas y puertas (`open_bit 0/1`), 16 colores de alfombras y camas, capas de nieve, `soul_sand` (`0.875`), `farmland`/`dirt_path` (`0.9375`), `chest`/`trapped_chest`/`ender_chest` (`0.875`), `enchanting_table` (`0.75`), detectores de luz (`0.375`), repetidores/comparadores (`0.125`), yunques, atriles, cortapiedras, hogueras, soporte de pociones, tarta y bloques explícitos no colisionables (`lever`, botones, placas de presión, cultivos `growth 0..=7`, raíles, antorchas, flores, polvo redstone).
   - Corregido bug en `try_step_horizontal()`: reemplazado `(feet_y + PLAYER_STEP_HEIGHT).floor()` (que truncaba `64.0 + 0.6` a `64.0` e impedía subir a losas de `0.5`) por consulta a `supporting_floor_y()` con ordenación ascendente de candidatos válidos `<= 0.6`.
   - Corregida la validación de movimiento de `PlayerAuthInput` en `runtime.rs` para usar `store_for_dimension(progress.dimension).lock()` en lugar de `world_store().lock()`, evitando colisiones contra terreno del Overworld dentro de Nether/End.

3. **Parser Completo de `PlayerAuthInput (0x90)` v2225 (`rust-core/src/runtime.rs`)**:
   - Ampliado `AuthInputExtras` con `has_item_interaction` y `has_item_stack_request`.
   - Implementada la deserialización defensiva v2225 en `parse_player_auth_input_extras()` mediante `bedrock::protocol::ProtoCodec::deserialize` (`PackedItemUseLegacyInventoryTransaction<V2225>` y `PerformItemStackRequestData<V2225>`) sobre `Cursor<&[u8]>` para avanzar exactamente hasta `player_block_actions` cuando `has_item_interaction` o `has_item_stack_request` son `true` (con fallback fail-safe a `block_actions_skipped` en payloads truncados o compilaciones sin `protocol-core`).

4. **Motor Incremental `LightEngine` en Vivo + Etiquetado Explícito Java 1.21.4 (`rust-core/src/lighting.rs`, `rust-core/src/runtime.rs`, `rust-core/src/java_proto.rs`)**:
   - Ampliado `SubChunkLightMap` (`block_initialized`) y `LightEngine` con caché de `sky_light` (`sky_columns`), `on_block_changed()`, `on_post_set_block_changed()`, `update_sky_column()`, `get_sky_light()`, `evict_if_over_cap(4096)`, `clear()` y `build_java_section_block_light_cached()`.
   - Añadido `DimensionShard::lighting` y `light_engine_for_dim(dim)` en `runtime.rs`, limpiado en `reload_world_stores()`, y conectado en vivo en `apply_block_place_in_dim()`, `apply_block_break_in_dim()` y actualizaciones redstone `SetBlock` en Overworld/Nether/End respetando el orden canónico de locks (`store_for_dimension` -> `light_engine_for_dim`).
   - Integrado `build_java_section_block_light_cached()` en `java_proto::build_level_chunk_with_light_packet()` y etiquetado explícito `"Java Native Beta 1.21.4 (proto 769)"` en el arranque del listener TCP Java y handshake `Brand`.

5. **Consolidación LevelDB `.mcworld` (`0x31`) + Deduplicación de Carga en Arranque (`rust-core/src/leveldb_store.rs`, `rust-core/src/containers.rs`, `rust-core/src/storage.rs`, `rust-core/src/runtime.rs`)**:
   - Añadidos `LevelDbStore::iter_block_entities()` (escaneo sin límite artificial `-32..=32`) y `replace_all_block_entities()` (purga registros `0x31` obsoletos para evitar resurrección de contenedores destruidos).
   - Añadidos `ContainerStore::export_leveldb_block_entities()` y `import_leveldb_block_entity()` soportando los 8 tipos (`Chest`, `Barrel`, `ShulkerBox`, `Hopper`, `Dispenser`/`Dropper`, `Crafter`, `Furnace`, `BrewingStand`) en las 3 dimensiones.
   - Actualizados `storage::load_containers_with_leveldb_fallback()` y añadido `storage::save_containers_to_leveldb()`.
   - Cableado en `load_world_overrides()` y `save_world_overrides()` manteniendo los espejos legado (`overrides.txt`, `containers.json`) intactos hasta Fase 6, y añadida deduplicación de arranque `load_world_overrides_if_stale()` (estado limpiado en `stop_async_engine()`).

---

## 2. Resultados de Verificación Offline

### Rust (`C:\IA\bedrockdroid-rs-android-arm64\rust-core`)
- `cargo fmt --check`: **PASS** (exit 0)
- `cargo clippy --offline --all-targets -- -D warnings`: **PASS** (`0` warnings)
- `cargo test --offline --lib -- --test-threads=12`: **236 passed; 0 failed; 2 ignored** (2.27s)
  - Nuevos tests de Fase 4 verificados en verde:
    - `world::tests::chunk_store_biome_at_3d_reports_cave_and_dimension_biomes`
    - `physics::tests::partial_aabb_step_up_slab_blocks_fence_and_passes_buttons`
    - `runtime::tests::auth_input_parses_block_actions_after_item_interaction_and_stack_request`
    - `lighting::tests::on_block_changed_sky_cap_and_cached_java_section_work`
    - `storage::tests::leveldb_containers_multi_dim_far_coords_and_fallback_roundtrip`
- `cargo test --offline --test multi_bot_village_house_e2e`: **1 passed; 0 failed** (0.00s)
- `cargo ndk -t arm64-v8a -o ..\app\src\main\jniLibs build --release --offline`: **PASS** (2m 30s, `libbedrock_android_core.so` = `7,912,936 bytes` / `7.55 MB`)
- Auditoría `git diff` en producción (`rust-core/src/` fuera de `#[cfg(test)]`): **`0`** ocurrencias de `.unwrap()`, `.expect(` o `panic!(`.

### Android (`gradle --offline --no-daemon :app:testServerDebugUnitTest :app:testClientDebugUnitTest :app:assembleServerDebug :app:assembleClientDebug`)
- **BUILD SUCCESSFUL in 21s** (sin modificaciones en código Kotlin de UI/Cliente).
- **APKs generados**:
  - `app-server-arm64-v8a-debug.apk`: **24.60 MB** (`25,799,712 bytes`)
  - `app-client-arm64-v8a-debug.apk`: **24.65 MB** (`25,849,175 bytes`)
- **Integridad / Sin regresiones**:
  - `BiometricAuthManager.kt` intacto y sin commitear hasta solicitud explícita.
  - Flavor `client` (`MeshClientActivity.kt` / `MeshClientService.kt`) sin modificaciones.
  - `0` archivos eliminados (espejos legado `overrides.txt`, `containers.json`, blobs y logs preservados hasta Fase 6).
