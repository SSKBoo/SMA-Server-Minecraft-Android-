# LOG FASE 9 - JNI B-02, Spawn Custom, UI Android y Release Firmado

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main` (base `7e42f48` + Fases 7-8 sin commitear)
- **Modo**: offline (`CARGO_NET_OFFLINE=true`, Gradle `--offline`)
- **Target Rust**: `$env:TEMP\bdr-target` (nunca `rust-core/target`)
- **Alcance**: Rust + Kotlin/Android + docs + APKs Release firmados. Sin commit.
- **Biometria**: se mantiene el bypass automatico en `BuildConfig.DEBUG`; ningun `forcePrompt = true` nuevo en acciones destructivas.

---

## 1. Parte A - Rust

### 1.1 Anillo de spawn para blueprints custom (`runtime/session_dispatch.rs`)

- `pump_pending_chunks_batch` y `send_spawn_chunks` calculan ahora
  `spawn_surface_y = world_store().spawn_surface_y(0, 0)`.
- `use_dynamic_chunks` es verdadero si hay overrides, si el generador es `overworld`
  **o si `spawn_surface_y != 63`**. En ese caso el chunk se construye desde
  `snapshot_chunk_build(...).build_chunk_payload_for_dim(...)` y se cachea en
  `chunk_payload_cache()`, en vez de reenviar la plantilla fija.
- `NetworkChunkPublisherUpdatePacket` usa `spawn_surface_y + 1` como `new_view_position.y`.
- El log del primer chunk ya no afirma `y=63`: reporta `superficie y={}` y `dinamico={}`.

Efecto: Superflat (`-61` de superficie) y Amplified (`>=76`) coinciden desde el primer frame.

### 1.2 Limpieza de warnings (B-02)

- `runtime/world_io.rs::reload_world_stores` llama a
  `storage::clear_blueprint_parse_warning()` al inicio.
- `json_packs.rs::reload_active_packs` hace lo mismo antes de releer `active_packs.json`.
- Resultado: un aviso viejo desaparece cuando el usuario corrige el JSON.

### 1.3 Puente JNI

- `lib.rs`: nuevo export
  `Java_com_bedrockdroid_rs_nativebridge_RustCoreBridge_getLastBlueprintParseWarning`
  con `catch_unwind`; devuelve `""` si no hay aviso.
- Verificado en el `.so` Release:
  `00000000002672f4 T Java_..._getLastBlueprintParseWarning`.
- `RustCoreBridge.kt`: `external fun getLastBlueprintParseWarning(): String` y
  `getLastBlueprintParseWarningSafe()` (devuelve `""` si la lib no cargo o hay excepcion).

---

## 2. Parte B - Android, seguridad y UI

### 2.1 B-07 - Puerto Mesh y arranque sin parpadeo

- `LauncherModels.resolveMeshPlayPort`: si `serverRunning` y `bedrockPort + 2 > 65535`,
  usa `bedrockPort - 2`. Rango garantizado 1024..65535.
- `PanelScreen`: mismo criterio al calcular `clientBedrockPort`.
- `MainActivity`:
  - `appUnlockedState.value = !BiometricAuthManager.isAuthRequired(this)` antes de `setContent`.
  - La llave Mesh se carga en un `LaunchedEffect(unlocked)` con bandera `meshKeyLoaded`
    (una sola vez), y `keyLoadFailed` evita un bucle de reautenticacion si el KeyStore falla.
  - `onAuthSuccess` ya solo desbloquea; la carga de llave es unica y centralizada.
  - Dialogo "Novedades" actualizado a Fases 7-9.

### 2.2 B-05 - Acciones destructivas sin bloquear equipos sin PIN

- `PanelScreen.withStepUpAuth`: si `isAuthRequired(context)` es false (Release sin bloqueo o
  Debug con bypass), muestra un `AlertDialog` de confirmacion explicita en espanol.
  Si es true, mantiene `BiometricAuthManager.requireAuth` (sin `forcePrompt`).
  Cubre restaurar backup y rotar llave X25519.
- `WorldsAdminScreen`: helper `runDestructive()` aplicado a la instalacion de `.bdpack`
  y a la importacion `.mcworld` que sobrescribe mundo. Sin `forcePrompt`.
- `README.md`: nueva seccion "Distribucion a la comunidad" (solo Release firmados; nunca Debug;
  `apksigner` + `zipalign` antes de publicar).

### 2.3 B-02 UI - Aviso de blueprint invalido

- `WorldsAdminScreen` guarda `blueprintWarning` leido con
  `RustCoreBridge.getLastBlueprintParseWarningSafe()` en cada `refreshAll()`
  (entrada a la pantalla, seleccion de mundo, importaciones, `/reload`).
- Banner `errorContainer` con el detalle del error y boton "Reintentar" que vuelve a `refreshAll()`.

---

## 3. Tests nuevos

### Rust (2)

| Test | Archivo |
|---|---|
| `superflat_spawn_chunk_is_not_the_flat_template` | `src/world.rs` |
| `reload_active_packs_clears_warning_after_fixing_blueprint_json` | `src/json_packs.rs` |

- El primero comprueba `spawn_surface_y(0,0) == -61` y que el payload del chunk `(0,0)`
  difiere del template plano (`build_spawn_chunk_payload_nbtx()`).
- El segundo corrompe el `.bdworld.json` activo, verifica warning, restaura el JSON y
  comprueba que `reload_active_packs` deja `last_blueprint_parse_warning() == None`.

### Kotlin (2)

| Test | Archivo |
|---|---|
| `meshPlayPortFallsBackBelowWhenPlusTwoOverflows` | `LauncherStartupModelsTest.kt` |
| `destructiveConfirmationNeverForcesPromptWithoutLock` | `LauncherStartupModelsTest.kt` |

- 65534 -> 65532 y 65535 -> 65533, ambos dentro de 1024..65535.
- Release sin bloqueo -> `shouldBypassAuth` true (la UI confirma sin SystemUI);
  Release con bloqueo -> false (prompt); Debug -> true (bots/agy).

---

## 4. Compuerta completa

### 4.1 Rust

```
cargo fmt --check                                        -> exit 0
cargo clippy --offline --all-targets -- -D warnings      -> exit 0 (0 warnings)
cargo test --offline --lib -- --test-threads=12          -> 250 passed; 0 failed; 2 ignored (2.93s)
cargo test --offline --test multi_bot_village_house_e2e  -> 1 passed; 0 failed
cargo deny --offline check licenses                      -> licenses ok (exit 0)
```

### 4.2 NDK ARM64 + ELF 16 KB

```
cargo ndk -t arm64-v8a -o ..\app\src\main\jniLibs build --release --offline --locked
  -> Finished release in 2m 28s
  -> libbedrock_android_core.so = 7,966,896 bytes
```

`llvm-readelf -l` (NDK 27.2.12479018):

```
LOAD 0x000000 ... 0x262408  R   0x4000
LOAD 0x262440 ... 0x4e4750  R E 0x4000
LOAD 0x746ba0 ... 0x04af58  RW  0x4000
LOAD 0x791b00 ... 0x006b90  RW  0x4000
```

4/4 segmentos `Align 0x4000`.

### 4.3 Gradle (offline, firmado)

Variables de firma cargadas con `. C:\IA\keystore\keystore.env.ps1`
(`BDROID_KEYSTORE_PATH`, `BDROID_KEY_ALIAS`, `BDROID_KEYSTORE_PASS`, `BDROID_KEY_PASS`).

```
gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest \
       assembleDebug assembleRelease --offline --no-daemon
  -> BUILD SUCCESSFUL in 3m 24s (188 tasks)
```

Tests unitarios (XML de resultados):

- `testServerDebugUnitTest`: 21 tests, 0 failures (6 suites).
- `testClientDebugUnitTest`: 21 tests, 0 failures (6 suites).

APKs generados:

| APK | Tamano |
|---|---:|
| `server/debug/app-server-arm64-v8a-debug.apk` | 32.24 MB |
| `client/debug/app-client-arm64-v8a-debug.apk` | 32.31 MB |
| `server/release/app-server-arm64-v8a-release.apk` | 9.59 MB |
| `client/release/app-client-arm64-v8a-release.apk` | 8.97 MB |

### 4.4 Firma (apksigner 36.0.0)

Ambos Release:

```
Verifies
v2 scheme (APK Signature Scheme v2): true
Signer #1 certificate DN: CN=BedrockDroid RS, OU=Community Release, O=SSKBoo, L=Local, ST=NA, C=MX
SHA-256 digest: 1e606e74a9f8fc97dc0fb721a9e6886d87e2bf7b086896133bbc7c1da743213c
public key SHA-256: 083e7665b3f1548e2fc39f0aa30ccf38663b62b12332dcf35ea52e92d4304500
```

### 4.5 zipalign 16 KB

```
app-client-arm64-v8a-debug.apk   -> exit 0
app-client-arm64-v8a-release.apk -> exit 0
app-server-arm64-v8a-debug.apk   -> exit 0
app-server-arm64-v8a-release.apk -> exit 0
```

### 4.6 Sincronizacion a Drive (solo Release)

| Destino | SHA-256 |
|---|---|
| `C:\IA\Mi-Unidad-Drive\BedrockDroid-Server-v0.21.1.apk` | `CB2D266E8B35C3D59698D645FD9BE6B6ED2727ABBD855E190666E0D326BC9F43` |
| `C:\IA\Mi-Unidad-Drive\BedrockDroid-MeshClient-v0.21.1.apk` | `9E169C7A3767BD51A2D20FDA7AFEFA0184777EF98E073480E902DB0CDCAE1BAE` |

- **No** se copiaron APKs Debug (las antiguas `*-v0.21.1-debug.apk` siguen en Drive pero no se actualizaron).
- `BedrockDroid-*-v0.21.0.apk` quedan como historico.

### 4.7 `rust-core/target`

```
Test-Path rust-core\target -> False
```

---

## 5. Incidente de build (resuelto)

Dos tareas de Gradle fallaron con `AccessDeniedException` / `Unable to delete directory`
sobre `app\build\intermediates\merged_native_libs\...` y
`app\build\test-results\server...\binary`.

Causa: esos directorios tenian el atributo **ReadOnly** (heredado del arbol sincronizado),
no un lock de proceso (no habia `java.exe` vivo).

Solucion: `attrib -R /S /D app\build\*` y se elimino el intermedio
`merged_native_libs` (artefacto de build, regenerado). No se borro ningun archivo fuente,
test ni log.

---

## 6. Archivos modificados en Fase 9

Rust:

```
rust-core/src/lib.rs
rust-core/src/json_packs.rs
rust-core/src/runtime.rs
rust-core/src/runtime/session_dispatch.rs
rust-core/src/runtime/world_io.rs
rust-core/src/world.rs
```

Kotlin/docs:

```
app/src/main/java/com/bedrockdroid/rs/MainActivity.kt
app/src/main/java/com/bedrockdroid/rs/model/LauncherModels.kt
app/src/main/java/com/bedrockdroid/rs/nativebridge/RustCoreBridge.kt
app/src/main/java/com/bedrockdroid/rs/ui/PanelScreen.kt
app/src/main/java/com/bedrockdroid/rs/ui/WorldsAdminScreen.kt
app/src/test/java/com/bedrockdroid/rs/LauncherStartupModelsTest.kt
README.md
```

Sin commit. Fases 7 y 8 siguen en el mismo working tree.

---

## 7. Notas para el cierre

- La UI consulta el warning en cada `refreshAll`; el estado se limpia del lado Rust al recargar
  (`reload_world_stores` y `reload_active_packs`), que es lo que evita el aviso pegado.
- `getLastBlueprintParseWarningSafe()` devuelve `""` si la lib nativa no cargo, asi que la UI
  nunca muestra un falso positivo por JNI ausente.
- Los APKs Debug no deben publicarse: mantienen el bypass de biometria (`BuildConfig.DEBUG`).
  Queda documentado en `README.md`.
- Pendiente de revision antes del commit: humo en emulador del banner B-02 (corromper JSON ->
  ver banner -> corregir -> "Reintentar" lo quita) y del spawn Superflat (chunk inicial real).

---

## 8. Correcciones posteriores a la revision (2026-12-07, tarde)

### 8.1 B-02 "Reintentar" no limpiaba el aviso

Primer intento: el boton ejecutaba `/reload`. La revision encontro dos bordes:

1. Con el servidor detenido, `current_world_base()` devuelve `""` y `/reload` no hace nada.
2. Estando activo, `reload_active_packs` registraba el warning del pack pero
   `reload_world_stores` lo borraba al iniciar si el `world_blueprint.json` del mundo estaba sano.

Diseno final (sin depender de `ENGINE_CTX` y sin pisar avisos):

- `clear_blueprint_parse_warning()` vive **solo en entradas de usuario**: `/reload` (una vez),
  `select_active_pack`, `select_active_world` y el nuevo `reload_packs_and_world`.
- `reload_active_packs` y `reload_world_stores` ya **no limpian**: solo registran el error que
  encuentran al leer.
- Nuevo JNI `reloadPacksAndWorld(engineDir)` -> `runtime::reload_packs_and_world`:
  limpia una vez, recarga packs + bdpacks + stores con el `laneDir` explicito y devuelve JSON
  con `ok`, `warning`, `packs_error` y `bdpacks_error`. Funciona con el servidor detenido.
- `Reintentar` llama `RustCoreBridge.reloadPacksAndWorldSafe(laneDir)` y despues `refreshAll()`.
  Si el JSON sigue roto, el warning vuelve con el error actual; si se corrigio, queda vacio.
- Test nuevo: `reload_packs_and_world_keeps_pack_warning_without_engine_ctx` (pack roto +
  store sano -> warning sobrevive; pack corregido -> warning vacio).

### 8.2 `use_dynamic_chunks` falso en VoidSkyblock / Superflat con superficie 63

Se agrego `WorldGenerator::uses_blueprint()` (default false) y `ChunkStore::uses_blueprint()`.
`OverworldGenerator` devuelve `self.blueprint.is_some()`. La condicion de chunks dinamicos en
`pump_pending_chunks_batch` y `send_spawn_chunks` ahora es:

```
has_overrides || uses_blueprint || spawn_surface_y != 63 || generator == "overworld"
```

Asi un `VoidSkyblock` (superficie 63) o un Superflat de 128 capas que termina en 63 ya no
reciben la plantilla plana.

### 8.3 D-03: generator=flat legacy y doble lectura de level.dat

- `frozen_blueprint_for_world` consulta `server_config().generator`; si es `"flat"` congela
  `legacy_flat_blueprint()` (preset Superflat, 127 stone + dirt, superficie 63) en vez de
  `WorldBlueprint::default()` (Overworld). Los mundos legacy planos conservan su terreno.
- `current_world_spawn_y` ya no lee `level.dat` dos veces: si no existe, congela/usa el
  blueprint y calcula la superficie con `seed = None` (fallback de config).

Test nuevo: `legacy_flat_world_freezes_flat_blueprint_instead_of_overworld` (world_io).
Total Rust: **252 passed; 0 failed; 2 ignored**.

### 8.4 README

Las rutas de salida ahora listan `*-release.apk` (firmado) y aclaran que CI publica
`*-release-unsigned.apk` cuando no hay keystore.

### 8.5 Rebuild y nueva firma

```
cargo fmt --check                     -> 0
cargo clippy --all-targets -D warnings-> 0
cargo test --lib --test-threads=12     -> 252 passed; 0 failed; 2 ignored
cargo test --test multi_bot_...        -> 1 passed
cargo ndk ... --release --locked       -> OK en 2m 12s
llvm-readelf LOAD                      -> 4/4 Align 0x4000
gradle tests + assembleDebug/Release   -> BUILD SUCCESSFUL (3m 09s)
Kotlin tests (server/client)           -> 21 + 21, 0 failures
apksigner (Release)                    -> Verifies (v2)
zipalign -c -P 16 4 (4 APKs)           -> 0,0,0,0
rust-core/target                       -> False
```

APKs:

- `app-server-arm64-v8a-debug.apk` 32.25 MB
- `app-client-arm64-v8a-debug.apk` 32.31 MB
- `app-server-arm64-v8a-release.apk` 9.59 MB
- `app-client-arm64-v8a-release.apk` 8.98 MB

Drive (solo Release, actualizados a las 18:31):

| Archivo | SHA-256 |
|---|---|
| `BedrockDroid-Server-v0.21.1.apk` | `C3AD01E41492255E18BA5D507A804090454F0CBF72B23A56C991B0DCC819F1C5` |
| `BedrockDroid-MeshClient-v0.21.1.apk` | `C1D1F3337A97E6F8BD51CC59B01B990F365251A05AC76131DA66C927342A4742` |

APKs Debug retirados de Drive y movidos a `C:\IA\_retired_debug_apks\`
(`BedrockDroid-Server-v0.21.1-debug.apk`, `BedrockDroid-MeshClient-v0.21.1-debug.apk`).

Logs 07/08/09 copiados tambien a `C:\IA\BedrockDroid_Audit_Logs\`.

### 8.6 "Recargar" propio de JsonPackSection (nota menor)

`reloadJsonPacks` (JNI) llamaba `packs::reload_active_packs` directo, sin limpiar el aviso previo.
Ahora delega en `runtime::reload_json_packs(engine_dir)`, que:

- Devuelve error sin tocar el aviso si `current_packs_engine_dir()` esta vacio.
- Limpia `clear_blueprint_parse_warning()` una vez (entrada de usuario).
- Recarga `reload_active_packs` y devuelve JSON con `ok`/`error`/`warning`.

Test: `reload_json_packs_clears_previous_pack_warning` (pack roto -> warning; corregido ->
`warning` vacio y `ok=true`).

Rebuild asociado:

```
cargo test --lib --test-threads=12 -> 253 passed; 0 failed; 2 ignored
cargo ndk ... --release --locked    -> OK en 2m 40s
llvm-readelf LOAD                   -> 4/4 Align 0x4000
gradle tests + debug + release      -> BUILD SUCCESSFUL (41s, cache)
Kotlin tests server/client          -> 21 + 21, 0 failures
apksigner / zipalign                -> OK
```

Drive (supersede los hashes de 8.5):

| Archivo | SHA-256 |
|---|---|
| `BedrockDroid-Server-v0.21.1.apk` | `ED49F7B4986420207346E137C868C1B71D6DE66B7F28F10C6D2D258466019717` |
| `BedrockDroid-MeshClient-v0.21.1.apk` | `814D317D92B8FA43853D50DD5010EAB43A21150FE5AC6E7D93AE7AF0B6C00F34` |

> **Ola 49 (posterior)**: estos tamanos/hashes son historicos. Los vigentes
> (server 9.60 MiB / client 2.54 MiB, `.so` por flavor) estan en
> `Logs_Detallados/LOG_OLA49_SLIM_CLIENT.md`.
