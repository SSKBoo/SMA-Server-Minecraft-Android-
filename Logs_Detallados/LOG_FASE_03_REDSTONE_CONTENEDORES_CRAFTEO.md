# LOG FASE 03 — GAP-07: Motor Redstone 26.x + Contenedores + Crafteo en vivo

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main`

---

## 1. Resumen de Brechas Cerradas en Fase 3 (GAP-07)

1. **`rust-core/src/crafting.rs` (Preservación `output_block_runtime_id` y Auto-Crafteo 3×3 para `Crafter`)**:
   - Ampliado `resolve_recipe_block_runtime_id()` con los bloques de `STONECUTTER_RECIPES` (`stonebrick`, `stone_brick_stairs`, `stone_block_slab`, `stone_stairs`, `quartz_block`) manteniendo todos los mapeos existentes.
   - Actualizado `execute_stonecutter()` para emitir `InvSlot` con `block_runtime_id = resolve_recipe_block_runtime_id(r.recipe_id)` (no-cero en bloques).
   - Añadidas las recetas `44..49` en `ESSENTIAL_RECIPES` (`hopper`, `dispenser`, `dropper`, `barrel`, `crafter`, `copper_bulb`).
   - Implementado `try_craft_from_grid(&mut [InvSlot; 9]) -> Option<InvSlot>` con prioridad a coincidencia exacta de conjunto de ingredientes de la cuadrícula (`covers_all_grid_items`) para el auto-crafteo del `Crafter`, conservando `block_runtime_id != 0` en ítems de bloque.

2. **`rust-core/src/containers.rs` (`Crafter` 9 slots, tolvas multi-dimensión y `tick_furnaces_with_dim`)**:
   - Añadido `crafters: HashMap<DimBlockPos, [InvSlot; 9]>` y `dim_crafters` en `ContainersDisk` (LRU purge, spill a disco `containers_spill.json` y persistencia compatible con versiones previas de `containers.json`).
   - Implementados `crafter_mut_in_dim`, `crafter_mut`, `crafter_in_dim` y `crafter`.
   - Ampliados `move_container`, `fill_ratio_at_in_dim`, `comparator_signal_at`, `insert_one_into_in_dim`, `take_one_from_in_dim` y `take_all_items_at_in_dim` para soportar también `barrels`, `shulker_boxes` y `crafters`.
   - Añadido `tick_furnaces_with_dim()` devolviendo `(DimensionId, BlockPos, cook_time, burn_time, burn_duration)` (manteniendo `tick_furnaces()` como wrapper compatible).

3. **`rust-core/src/inventory.rs` (`OpenGuiKind` y buckets de contenedor)**:
   - Ampliado `slot_slice_mut()` y los checks `src_bucket`/`dst_bucket` de `Take`/`Place`/`Swap` para aceptar `53` (`Barrel`), `58` (`Hopper`), `59` (`Dispenser`/`Dropper`) y `63` (`Crafter`) junto a `7`, `8` y `13`.
   - Ampliado `OpenGuiKind` (`Barrel`, `Dispenser`, `Dropper`, `Hopper`, `Crafter`) y `OpenGuiKind::from_container_type()` (`6, 7, 8, 30, 36`).

4. **`rust-core/src/redstone.rs` (Pistones Slime/Honey + Movable Block Entities, Burnout, `CopperBulb`, `Crafter`, Multi-Dimensión)**:
   - Añadido `RedstoneUpdate::MoveBlockEntity { from, to, applied }` y `is_movable_block_entity()` ampliado con `minecraft:lit_furnace`.
   - Integrado `resolve_piston_push()` (Slime/Honey sin adherirse entre sí, límite 12, bloques inamovibles y `Movable Block Entities` en `BedrockVanilla` / bloqueados en `JavaTechnical`) tanto en `try_extend_piston()` como en `try_retract_piston()`, migrando metadatos de redstone y contenedores en orden inverso para evitar colisiones.
   - Integrado `BurnoutTracker` (8 cambios en 60 ticks) en el tick de antorchas (`Torch`).
   - Creado `drain_tick_budgeted_in_dim(dim, world, budget, ...)` (delegando `drain_tick_budgeted` a `Overworld`):
     - Lectura de señal de comparador combinando `ContainerStore`, `CrafterState::comparator_signal` y `CopperBulbState::comparator_signal`.
     - Tolvas y Dispensadores/Droppers operando en su `DimensionId` real (`take_one_from_in_dim` / `insert_one_into_in_dim`).
     - `CopperBulb` T-Flip-Flop conmutando `lit` únicamente en flanco ascendente y notificando comparadores vecinos.
     - `Crafter` auto-crafteando en flanco ascendente de redstone con inserción a contenedor frontal o drop en mundo con `block_runtime_id` preservado.

5. **`rust-core/src/runtime.rs` (Cableado en vivo 20 TPS multi-dimensión, GUIs, Sculk y CommandBlockWorld sin deadlocks)**:
   - Añadidos helpers por dimensión sin contención cruzada: `redstone_engine_for_dim`, `sculk_world_for_dim`, `command_block_world_for_dim`, `drop_world_for_dim` y `broadcast_redstone_updates_in_dim`.
   - Desacoplado registro/limpieza de `sculk_world_for_dim`, `copper_world`, `weather_state`, `conduit_positions` y `command_block_world_for_dim` fuera del lock de `store_for_dimension` (`register_auxiliary_block_in_dim` / `unregister_auxiliary_block_in_dim`), y dividido `collect_command_block_power_in_dim` en `snapshot_command_block_positions` (previo al lock de mundo) + `eval_command_block_power` (puro) + `step_command_blocks_for_dim` (ejecución fuera de todos los locks).
   - Añadido `open_container_on_click_block()` y `process_item_stack_request_for_player()` en vivo para `barrel`, `hopper`, `dispenser`, `dropper` y `crafter` (junto con `chest`, `furnace`, `brewing_stand`, `shulker_box`, `ender_chest`) con sincronización dimensional de contenedores y notificación de comparadores.
   - Cableado `emit_sculk_vibration_in_dim()` en tiempo real en `apply_block_place_in_dim`, `apply_block_break_in_dim` y `ClickBlock` (`on_player_interact`), respetando el orden canónico de locks (`store_for_dimension` -> `sculk_world_for_dim` -> liberar -> `publish_to_dim` / alerta Shrieker).
   - Cableado el tick 20 TPS para procesar **Overworld -> Nether -> TheEnd** (`tick_secondary_dimension`), difusión por dimensión de `RedstoneUpdate`, `FluidUpdate`, oxidación de `CopperWorld` y barras de progreso de hornos por dimensión (`tick_furnaces_with_dim`).
   - Alineado el orden de locks en el test `ola28_catalog_copper_sculk_and_containers_wire_cleanly` (`world_store` -> `sculk_world`) para eliminar deadlock AB-BA en ejecución paralela.

---

## 2. Resultados de Verificación Offline

### Rust (`C:\IA\bedrockdroid-rs-android-arm64\rust-core`)
- `cargo fmt --check`: **PASS** (exit 0)
- `cargo clippy --offline --all-targets -- -D warnings`: **PASS** (`0` warnings)
- `cargo test --offline --lib -- --test-threads=12`: **231 passed; 0 failed; 2 ignored** (0.35s)
  - Nuevos tests de Fase 3 en verde:
    - `crafting::tests::stonecutter_and_crafter_grid_preserve_nonzero_block_runtime_id`
    - `containers::tests::crafter_barrel_multidim_move_and_disk_roundtrip_work`
    - `inventory::tests::item_stack_request_moves_items_with_barrel_hopper_dispenser_and_crafter_containers`
    - `redstone::tests::slime_piston_moves_chest_and_copper_bulb_and_crafter_tick_live`
    - `runtime::tests::fase3_multidim_tick_guis_sculk_and_command_blocks_wire_cleanly`
- `cargo test --offline --test multi_bot_village_house_e2e`: **1 passed; 0 failed** (0.00s)
- `cargo ndk -t arm64-v8a -o ..\app\src\main\jniLibs build --release --offline`: **PASS** (1m 26s)
- Auditoría estática de panics en producción (fuera de `#[cfg(test)]`) en `crafting.rs`, `containers.rs`, `inventory.rs`, `redstone.rs` y `runtime.rs`: **`0`** ocurrencias de `.unwrap()`, `.expect(` o `panic!(`.

### Android (`gradle --offline --no-daemon :app:testServerDebugUnitTest :app:testClientDebugUnitTest :app:assembleServerDebug :app:assembleClientDebug`)
- **BUILD SUCCESSFUL in 11s**
- `testServerDebugUnitTest`: **14 tests, 0 failures, 0 errors, 0 skipped** (7 suites)
- `testClientDebugUnitTest`: **14 tests, 0 failures, 0 errors, 0 skipped** (7 suites)
- **APKs generados**:
  - `app-server-arm64-v8a-debug.apk`: **24.53 MB** (`25720800 bytes`)
  - `app-client-arm64-v8a-debug.apk`: **24.59 MB** (`25786647 bytes`)
- **Integridad / Sin regresiones**:
  - `BiometricAuthManager.kt` se mantiene intacto (sin commitear) hasta finalizar las pruebas según lo solicitado.
  - Flavor `client` (`MeshClientActivity.kt` / `MeshClientService.kt`) sin modificaciones.
