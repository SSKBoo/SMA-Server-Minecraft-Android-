# LOG FASE 05 — GAP-09 + GAP-10: Refactor Arquitectónico + Compuerta Android API 36 / 16 KB + LicenseGuard P0

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main`

---

## 1. Refactor Arquitectónico de `runtime.rs` en 5 Submódulos (GAP-09)

Dividido el monolito `rust-core/src/runtime.rs` (`15,308` líneas previas) conservando su API pública completa mediante re-exportaciones en el módulo raíz y visibilidad interna `pub(crate)`:

| Archivo | Líneas | Responsabilidad principal |
| --- | ---: | --- |
| `rust-core/src/runtime.rs` | 6,281 | Contexto central, codecs/paquetes NBTX V2225, mutaciones base, crash hook y suite `#[cfg(test)]` |
| `rust-core/src/runtime/commands.rs` | 1,519 | `execute_console_command`, `peer_op_level`, `handle_player_survival_command`, `handle_world_command` |
| `rust-core/src/runtime/net_signaling.rs` | 811 | Señalización HTTP `/v1/join`, MOTD Bedrock, ICE/SDP, dual-stack IPv6, JWT login, Mesh wrappers y `send_ping_command` |
| `rust-core/src/runtime/session_dispatch.rs` | 2,972 | Streaming de chunks, packs de recursos, despacho de sesión `handle_bedrock_session_data`, GUIs y `ItemStackRequest` |
| `rust-core/src/runtime/tick_loop.rs` | 2,584 | Tick 20 TPS Overworld/Nether/TheEnd, redstone/sculk/command blocks, watchdog de memoria, lifecycle runtime y `HardwareTier` |
| `rust-core/src/runtime/world_io.rs` | 1,240 | `DimensionShards`, NivelDB `.mcworld` + deduplicación de arranque, backups, scheduler y puentes JNI de mundos/packs/lab |

---

## 2. Pines SHA Reproducibles y LicenseGuard P0 (`cargo deny`)

1. **Pines git exactos verificados en `rust-core/Cargo.toml`**:
   - `bedrock` (`bedrock-crustaceans/bedrock-rs.git`): `rev = "a730b6bbf28c80dee37ff82d2275f1db9078c03e"`
   - `nbtx` (`SSKBoo/nbtx-SD.git`, incl. `[patch]`): `rev = "956fe5425c57c918087cfb8ef0e556004d97e892"`
   - `facet`, `facet-core`, `facet-reflect`, `facet-macros`, `facet-macros-impl` (`SSKBoo/facet-SD.git`): `rev = "58a4b2daa0f522257b96fc9ce70bd395596c2e3b"`
2. **LicenseGuard P0 (`rust-core/deny.toml`)**:
   - Añadido `rust-core/deny.toml` (`version = 2`) permitiendo únicamente licencias comerciales permisivas (`MIT`, `MIT-0`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `Unicode-DFS-2016`, `BSL-1.0`, `CC0-1.0`, `Unlicense`, `CDLA-Permissive-2.0`, `OpenSSL`) y aclarando `Apache-2.0` (`LICENSE` hash `0x2b21f020`) para el workspace `bedrock-rs`.
   - Metadatos añadidos en `rust-core/Cargo.toml` (`license = "Apache-2.0"`, `publish = false`).
   - `cargo deny --offline check licenses`: **`licenses ok`** (exit `0`, **0** dependencias GPL/AGPL/LGPL/MPL/NC).

---

## 3. Compuerta Android API 36 y Alineación 16 KB (GAP-10)

- **`gradle.properties`**: añadido `android.suppressUnsupportedCompileSdk=36`.
- **`app/build.gradle.kts`**:
  - Actualizado `targetSdk = 36` (compuerta Google Play API 36).
  - Resuelto `compileSdk` dinámico: usa `36` cuando `platforms/android-36` esté instalado localmente, y conserva respaldo `35` en compilación offline actual (`platforms/android-35` + `android-37.0` presentes en el host). Para instalar el paquete SDK 36 cuando haya red: `android sdk install "platforms;android-36"`.
- **`app/src/main/AndroidManifest.xml`**:
  - Activado Predictive Back API 36 con `android:enableOnBackInvokedCallback="true"`.
  - Documentada la justificación para Play Console de `FOREGROUND_SERVICE_SPECIAL_USE` (`PROPERTY_SPECIAL_USE_FGS_SUBTYPE`) y `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`.
- **Alineación ELF 16 KB (`llvm-readelf -l app/src/main/jniLibs/arm64-v8a/libbedrock_android_core.so`)**:
  - Segmento `LOAD 0` (`R`): `Align 0x4000`
  - Segmento `LOAD 1` (`R E`): `Align 0x4000`
  - Segmento `LOAD 2` (`RW`): `Align 0x4000`
  - Segmento `LOAD 3` (`RW`): `Align 0x4000`
- **Alineación ZIP APK 16 KB (`build-tools/36.0.0/zipalign -c -P 16 4`)**:
  - `app-server-arm64-v8a-debug.apk` (`25,800,264 B` / `24.61 MB`): **`PASS` (`exit 0`)**
  - `app-client-arm64-v8a-debug.apk` (`25,849,715 B` / `24.65 MB`): **`PASS` (`exit 0`)**
  - `app-server-arm64-v8a-release-unsigned.apk` (R8 + `isShrinkResources`): **`9,753,822 B` / `9.30 MB` — `PASS` (`exit 0`)**
  - `app-client-arm64-v8a-release-unsigned.apk` (R8 + `isShrinkResources`): **`9,345,458 B` / `8.91 MB` — `PASS` (`exit 0`)**

---

## 4. Resultados de Verificación Offline

- `cargo fmt --check`: **PASS** (exit `0`)
- `cargo clippy --offline --all-targets -- -D warnings`: **PASS** (`0` warnings)
- `cargo test --offline --lib -- --test-threads=12`: **236 passed; 0 failed; 2 ignored** (`2.35s`)
- `cargo test --offline --test multi_bot_village_house_e2e`: **1 passed; 0 failed** (`0.00s`)
- `cargo deny --offline check licenses`: **PASS** (`licenses ok`, exit `0`)
- Auditoría estática de panics fuera de `#[cfg(test)]` en `runtime.rs` y los 5 submódulos: **`TOTAL_PROD_HITS=0`**
- `cargo ndk -t arm64-v8a -o ..\app\src\main\jniLibs build --release --offline`: **PASS** (`2m 26s`, `libbedrock_android_core.so` = `7,913,448 bytes` / `7.55 MB`)
- `gradle --offline --no-daemon :app:testServerDebugUnitTest :app:testClientDebugUnitTest :app:assembleServerDebug :app:assembleClientDebug :app:assembleServerRelease :app:assembleClientRelease`: **BUILD SUCCESSFUL in 4m 4s**
  - `testServerDebugUnitTest`: **15 tests, 0 failures, 0 errors, 0 skipped**
  - `testClientDebugUnitTest`: **15 tests, 0 failures, 0 errors, 0 skipped**
  - `lintVitalServerRelease` & `lintVitalClientRelease` & R8 minification: **PASS**
- **Reglas de integridad**: `BiometricAuthManager.kt` permanece intacto sin commitear, flavors `client` (`MeshClientActivity.kt`, `MeshClientService.kt`, `app/src/client/AndroidManifest.xml`) sin modificaciones y `0` eliminaciones hasta Fase 6.
