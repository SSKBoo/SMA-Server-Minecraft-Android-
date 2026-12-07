# LOG FASE 02 — Cableado Crítico Kotlin ↔ JNI ↔ Rust + `.bdpack v1` + UI Humana

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main`

---

## 1. Resumen de Brechas Cerradas en Fase 2
- **GAP-00 (`.bdpack v1` + CLI `bdpack-tool`)**:
  - Implementado `rust-core/src/bdpack.rs` (`BdpackManifest`, `inspect_bdpack_plan`, `import_and_activate_bdpack`, `list_installed_bdpacks`, `set_bdpack_active`, `reload_active_bdpacks`) usando `flate2`, `crc32fast`, `sha2` y `serde_json` sin nuevas dependencias.
  - Añadido `rust-core/src/bin/bdpack_tool.rs` (`build` / `inspect`) y feature `embedded-registries` por defecto en `rust-core/Cargo.toml` conservando todos los datos embebidos como fallback hasta la Fase 6.
  - Cableado `build_v2225_item_component_registry_bytes()`, `build_v2225_biome_definition_list_bytes()` y `build_v2225_available_entity_identifiers_bytes()` para priorizar `.bdpack` activo con validación de cabecera de paquete y SHA-256.
- **GAP-01 y GAP-02 (UI Humana sin borrados)**:
  - `UiHelpers.kt`: `HelpTooltipIcon`, `StatusBadge`, `OnlinePlayersDialog`.
  - `MinecraftTheme.kt` / `BedrockDroidTheme.kt` / `MainActivity.kt`: **Modo Oscuro OLED Negro Puro (`#000000`)** combinable con los 5 temas Minecraft, **toggle de barra inferior** (Iconos + Texto vs Solo Iconos) y diálogo **Novedades y Cambios** en UserHub.
  - `PanelScreen.kt`: Tarjeta superior **Iniciar / Detener Servidor**, banner **`.bdpack v1`** con importación SAF en 1 toque, métricas interactivas de jugadores (`OnlinePlayersDialog`), comandos `/weather clear` y `/reload`, diálogo **+ Nueva tarea**, puertos dinámicos en Host/Client/QR y corrección de `Jugar` para usar `clientBedrockPort` (`config.bedrockPort + 2`, ej. `19134`) cuando `meshRole == "client"`.
  - `ConsoleScreen.kt`: Migración del visor de logs a `LazyColumn`, botones `Iniciar`/`Detener`, `OnlinePlayersDialog` en lugar de `Toast` JSON crudo y chips `/save`, `/list`, `/weather clear`, `/reload`.
  - `WorldsAdminScreen.kt`: Selector de `gamemode` y `generator` (`overworld`/`flat`), tarjeta **Paquetes de Mundo (`.bdpack v1`)** con previsualización SHA-256 e interruptor Activar/Desactivar, y botón `/reload` + tooltip `?`.
  - `SettingsScreen.kt`: Editor real de `server.properties` (`getServerConfigJsonSafe` / `updateServerConfigJsonSafe`), selector de Paridad Redstone + slider `128..2048` + `HardwareTier` + tooltips `?` + bloque **Apariencia y Navegación Humana**.
  - `EnginesScreen.kt`: Etiqueta `1. Bedrock Nativo (NetherNet WebRTC · V2225)` y `StatusBadge` explícitos (`LISTO`, `LEGACY / SOLO PERFIL`, `BETA NATIVO (1.21.4)`, `PENDIENTE RUNTIME EXTERNO`) conservando todos los controles.
  - `SurvivalNetworkScreen.kt` y `CrashScreen.kt`: Corrección de textos reales de WakeLock (con inicio automático al pulsar) y alcance de CrashHandler (Rust Panics + Kotlin/OOM).
- **GAP-03 (Cableado `javaPort` + fail-closed `engine_dir`)**:
  - `initRuntime` y `start_async_engine` reciben `bedrock_port` + `java_port`, rechazan `engine_dir` vacío en fail-closed, cargan `ServerConfig` y `.bdpack` al iniciar, y `ServerForegroundService.kt` pasa ambos puertos en los 3 carriles (`BEDROCK`, `JAVA`, `HYBRID`). Eliminado el literal `/data/local/tmp` de `start_runtime`.
- **GAP-04 (Recarga en caliente de mundos en RAM)**:
  - `reload_world_stores(&world_base)` reconstruye `WORLD_STORE`, `NETHER_STORE` y `END_STORE`, limpia `DimensionShard::chunk_cache` y `chunk_payload_cache()`, y recarga overrides desde `select_active_world` y `update_server_config_json`.
- **GAP-05 (Ruteo unificado por `send_session_batch`)**:
  - Todas las respuestas post-handshake en `runtime.rs` (`send_chunk_radius_updated`, `send_spawn_chunks`, `send_spawn_finish_sequence`, `send_resource_packs_*`, `send_world_start_and_spawn`, `NetworkStackLatency`, `ContainerOpen`/`Close`, `UpdateTrade`) enrutadas por `send_session_batch`.
- **GAP-06 (Consola unificada)**:
  - `execute_console_command` ampliado con `/help`, `/weather`, `/gamemode`, `/tp`, `/op`, `/deop`, `/kick`, `/allowlist`, `/tickingarea`, `/reload` y `/seed`.

---

## 2. Resultados de Verificación

### Rust (`C:\IA\bedrockdroid-rs-android-arm64\rust-core`)
- `cargo fmt --check`: **PASS** (exit 0)
- `cargo clippy --offline --all-targets -- -D warnings`: **PASS** (0 warnings)
- `cargo test --offline --lib -- --test-threads=12`: **226 passed; 0 failed; 2 ignored** (0.31s)
- `cargo test --offline --test multi_bot_village_house_e2e`: **1 passed; 0 failed**
- Smoke test `bdpack-tool`:
  - `cargo run --offline --bin bdpack-tool -- build target\test_core.bdpack`: `valid=true`, `pack_id="vanilla_core_26_60"`, `format_version=1`, `kind="world_core"`, `target_protocol=2225`, `size_bytes=129028`, `entry_count=7`, `global_sha256="2aa302e36953338ca70cf95e82dfca40982a6dbccca69bf6127a6e83bee9f235"`, `sha256_verified=true`
  - `cargo run --offline --bin bdpack-tool -- inspect target\test_core.bdpack`: `valid=true`, `sha256_verified=true`
- `cargo ndk -t arm64-v8a -o ..\app\src\main\jniLibs build --release --offline`: **PASS** (1m 31s)

### Android (`gradle --offline --no-daemon :app:testServerDebugUnitTest :app:testClientDebugUnitTest :app:assembleServerDebug :app:assembleClientDebug`)
- **BUILD SUCCESSFUL in 43s**
- `testServerDebugUnitTest`: **14 tests, 0 failures, 0 errors, 0 skipped** (7 suites)
- `testClientDebugUnitTest`: **14 tests, 0 failures, 0 errors, 0 skipped** (7 suites)
- **Tamaños finales de APKs**:
  - `app-server-arm64-v8a-debug.apk`: **24.48 MB** (`25671328 bytes`)
  - `app-client-arm64-v8a-debug.apk`: **24.54 MB** (`25737175 bytes`)
- **Aislamiento flavor `client`**: `0` referencias a `bdpack`, `packs`, `JsonPack`, `WorldsAdminScreen`, `EnginesScreen`, `SettingsScreen` en `MeshClientActivity.kt` y `MeshClientService.kt`.
- **Auditoría Rust no-test**: `0` usos de `.unwrap()`, `.expect(` o `panic!(` fuera de `#[cfg(test)]` en `bdpack.rs` y `bdpack_tool.rs`.
