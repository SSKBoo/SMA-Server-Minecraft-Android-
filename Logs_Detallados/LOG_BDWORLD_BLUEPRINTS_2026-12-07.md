# LOG `.bdworld.json` Real + Presets + Congelamiento por Mundo — BedrockDroid RS

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main`

---

## 1. Cambios Implementados

1. **División clara entre `.bdworld.json` y `.bdpack`**:
   - `.bdworld.json` permanece como receta de texto plano editable e importable/exportable en 1 toque (`packs/worlds/`).
   - `.bdpack` (ZIP con SHA-256) mantiene su rol de contenedor distribuible de combos cerrados (registros V2225, packs y entradas opcionales `blueprints/*.bdworld.json`). En [bdpack.rs](file:///c:/IA/bedrockdroid-rs-android-arm64/rust-core/src/bdpack.rs), `import_and_activate_bdpack` extrae blueprints bajo `blueprints/*.bdworld.json` tras validar SHA-256 y esquema, sin sobrescribir recetas ya editadas localmente.
   - Aclarado explícitamente en la UI de [WorldsAdminScreen.kt](file:///c:/IA/bedrockdroid-rs-android-arm64/app/src/main/java/com/bedrockdroid/rs/ui/WorldsAdminScreen.kt).
2. **Presets en Rust parametrizados desde `.bdworld.json` (`json_packs.rs`, `world.rs`, `dimensions.rs`)**:
   - Añadido enum `WorldPreset` (`overworld`, `superflat`, `amplified`, `single_biome`, `void_skyblock`) y sembrado de 5 recetas base incluyendo `void_skyblock.bdworld.json`.
   - Expuestos en `TerrainBlueprint`, `OreRule` y secciones opcionales `nether` / `the_end`: `sea_level`, `base_height`, `height_scale`, `caves_enabled`, `cave_threshold`, `aquifers_enabled`, `tree_chance`, `allowed_biomes`, `ores` (`block`, `min_y`, `max_y`, `rarity`), `nether` y `the_end`.
   - `OverworldGenerator::base_block()` y `fill_chunk_column()` ahora resuelven cualquier bloque en `flat_layers` vía `block_state_hash_nbtx_props` (`resolve_blueprint_block_id`) eliminando los 4 `if/else` fijos, y usan `self.blueprint` compilado en vez del singleton global.
3. **Congelamiento hermético por mundo (`worlds/<world_id>/world_blueprint.json`)**:
   - [storage.rs](file:///c:/IA/bedrockdroid-rs-android-arm64/rust-core/src/storage.rs): `create_world_bundle` congela el `.bdworld.json` activo en `worlds/<world_id>/world_blueprint.json`.
   - [world_io.rs](file:///c:/IA/bedrockdroid-rs-android-arm64/rust-core/src/runtime/world_io.rs): `reload_world_stores` carga el blueprint congelado propio del mundo activo para Overworld, Nether y The End, evitando cortes de chunks ("paredes") cuando cambia el blueprint global.
4. **Lógica 100% custom (`plugins_wasm.rs`)**:
   - Preservada la separación entre presets `.bdworld.json` y plugins `.wasm` para generadores exóticos sin tocar código del APK.

---

## 2. Verificación Técnica Ejecutada

- **Rust offline (`CARGO_TARGET_DIR=%TEMP%\bdr-target`)**:
  - `cargo fmt --check`: **PASS**
  - `cargo clippy --offline --lib -- -D warnings`: **PASS** (`0` warnings)
  - `cargo test --offline --lib`: **`240 passed; 0 failed; 2 ignored`** en `0.49s` (incluyendo `world_blueprint_superflat_vs_amplified_produces_distinct_terrain`, `world_blueprint_presets_and_params_work_end_to_end`, `nether_and_end_blueprints_override_terrain`, `bdpack_extracts_bundled_bdworld_json_without_overwriting_local_edits` y `per_world_frozen_blueprint_prevents_chunk_walls_when_global_changes`).
  - `cargo deny --offline check licenses`: **`licenses ok`** (`exit 0`).
- **Compilación nativa Android `arm64-v8a` + ELF 16 KB**:
  - `cargo ndk -t arm64-v8a -o ../app/src/main/jniLibs build --release --offline --locked`: **`libbedrock_android_core.so` (`7,947,728 B`)** en `2m 09s`.
  - `llvm-readelf.exe -l`: **4/4 segmentos `LOAD` con `Align 0x4000`**.
- **Tests Kotlin + APKs firmados (`Release` + `Debug`)**:
  - `gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest assembleDebug assembleRelease --offline --no-daemon`: **`BUILD SUCCESSFUL`** (`19` tests en `server` + `19` en `client`, `0 failures`, `0 errors`).
  - `apksigner verify`: **`Verifies`** (`APK Signature Scheme v2 = true`, SHA-256 `1e606e74a9f8fc97dc0fb721a9e6886d87e2bf7b086896133bbc7c1da743213c`) en `app-server-arm64-v8a-release.apk` (`9.55 MB`) y `app-client-arm64-v8a-release.apk` (`8.96 MB`).
  - `zipalign -c -P 16 4`: **`OK (16KB)`** en los 4 APKs; copias actualizadas en `C:\IA\Mi-Unidad-Drive\BedrockDroid-*-v0.21.1*.apk`.
