# LOG FASE 7 - Endurecimiento de Blueprints y `.bdpack`

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main` (base `7e42f48`, sin commit nuevo)
- **Modo**: offline (`CARGO_NET_OFFLINE=true`)
- **Target dir**: `$env:TEMP\bdr-target` (nunca `rust-core/target`)
- **Alcance**: solo Rust. Sin cambios Kotlin/Android, sin borrar archivos/tests/logs, sin APK.

---

## 1. Cambios implementados

### B-01 - Topes anti-DoS/OOM en Overworld (`rust-core/src/world.rs`)

En `CompiledOverworldBlueprint::from_blueprint`:

- `bedrock_floor_y = clamp(-64, 256)`
- `build_limit_y = clamp(bedrock_floor_y + 16, 320)`
- `base_height = clamp(bedrock_floor_y + 1, build_limit_y - 4)`
- `sea_level = clamp(bedrock_floor_y, build_limit_y - 1)`
- `height_scale`: si `!is_finite()` -> `1.0`; si `Amplified` y venia en `1.0` -> `2.2`; si no, `clamp(0.0, 8.0)`.
- `flat_layers`: `.take(384)` + `log::warn!` si se recorta.
- `allowed_biomes`: `.take(64)` + `log::warn!`.
- `ores`: `.take(64)` + `log::warn!`.

Constantes nuevas en el modulo: `MAX_BLUEPRINT_FLAT_LAYERS=384`, `MAX_BLUEPRINT_ORES=64`, `MAX_BLUEPRINT_BIOMES=64`.

Los `Self { ... }` usan ahora las variables ya acotadas (antes escribian crudo `bp.terrain.*` y el `max()` sin techo).

### B-04 - Clamps completos en Nether y End (`rust-core/src/dimensions.rs`)

- `NetherGenerator::with_blueprint`:
  - `floor_height = clamp(1, 120)`, `ceiling_height = clamp(floor_height + 2, 126)`.
  - `lava_max = floor_height.min(ceiling_height.saturating_sub(4)).max(0)` (evita `clamp(0, negativo)` que paniquea).
  - `lava_level = clamp(0, lava_max)` (ya no puede superar el suelo).
  - `flat_layers`: `.take(128)` + `log::warn!`.
- `TheEndGenerator::with_blueprint`:
  - `main_island_radius = clamp(4, 256)` (antes solo `.max(4)`, sin techo).
  - `flat_layers`: `.take(256)` + `log::warn!`.

Constantes: `MAX_NETHER_FLAT_LAYERS=128`, `MAX_END_FLAT_LAYERS=256`.

### B-02 - Fin de errores JSON silenciosos (`storage.rs`, `json_packs.rs`)

`storage.rs`:

- Nuevo estado global `LAST_BLUEPRINT_PARSE_WARNING: Mutex<Option<String>>`.
- API nueva (sin romper firmas): `last_blueprint_parse_warning() -> Option<String>`, `clear_blueprint_parse_warning()`, `note_blueprint_parse_warning()` (pub(crate), usada tambien por `json_packs`).
- `load_world_blueprint`: distingue `NotFound` (silencio) de error de lectura (warn + registro) y de error de `serde_json` (warn + registro con ruta y error exacto). Ya no usa `.ok()?`.

`json_packs.rs`:

- `load_selected_world_blueprint`: `match` sobre `load_active_packs`, `read_pack` y `serde_json`; cada fallo registra warning con archivo y error.
- `reload_active_packs`: `match` sobre `read_pack`/`serde_json` para `worlds`; registra warning y conserva el blueprint anterior (no pisa con basura).
- `validate_pack_schema` pasa a `pub(crate)` para poder pre-validar blueprints de `.bdpack` sin escribir.

### D-03 - Congelamiento retroactivo de mundos previos (`runtime/world_io.rs`)

- Nueva funcion `frozen_blueprint_for_world(world_dir) -> Option<WorldBlueprint>`:
  - Si `world_blueprint.json` existe -> `load_world_blueprint` (respeta errores y warnings).
  - Si no existe y la carpeta del mundo existe -> congela `WorldBlueprint::default()` con `seed` de `level.dat` si esta disponible, guarda y emite `log::info!`.
  - No sobrescribe nunca un archivo existente (aunque sea invalido).
- `reload_world_stores` usa `frozen_blueprint_for_world(&wdir)` en lugar de leer directo.

### B-06 - Extraccion atomica y limpia en `.bdpack` (`bdpack.rs`)

- `collect_bundled_blueprints(entries)`: valida ruta, nombre (`validate_pack_filename`), UTF-8 y esquema (`validate_pack_schema("worlds", ...)`) **antes** de tocar el destino. Si algo falla, `import_and_activate_bdpack` devuelve `Err` sin crear `bdpacks/<pack>`.
- `ensure_default_packs` se llama **una sola vez** (fuera del bucle), ya no por cada blueprint.
- La instalacion escribe con `atomic_write_bytes` y sigue sin sobrescribir recetas locales.
- Si la instalacion falla despues del `rename`, se hace rollback: `remove_dir_all(final_dir)` + `Err`.
- `log::info!` con cantidad y nombres de blueprints instalados (antes el `Vec` se descartaba).

---

## 2. Tests nuevos (5)

| # | Test | Archivo |
|---|---|---|
| 1 | `malicious_world_blueprint_payload_is_clamped_without_panic` | `src/world.rs` |
| 2 | `malicious_nether_and_end_blueprints_are_clamped` | `src/dimensions.rs` |
| 3 | `corrupt_world_blueprint_records_warning_instead_of_silent_none` | `src/storage.rs` |
| 4 | `previous_world_without_blueprint_freezes_default_and_ignores_global` | `src/runtime/world_io.rs` (nuevo modulo `tests`) |
| 5 | `bdpack_invalid_blueprint_does_not_leave_half_installed_pack` | `src/bdpack.rs` |

Detalle de lo que verifican:

1. Payload con `build_limit_y=2_000_000_000`, 2000 capas, 200 ores, 200 biomas y `height_scale=NaN` queda acotado y sin panico; ademas `Amplified` con `1.0` sigue dando `2.2`.
2. Nether `lava_level=100, floor_height=10` y End `main_island_radius=999999` + 1000 capas quedan acotados.
3. JSON corrupto deja `last_blueprint_parse_warning().is_some()` con la ruta.
4. Mundo preexistente sin freeze: se congela default con semilla de `level.dat`, y un cambio de blueprint global despues no lo altera.
5. `.bdpack` con blueprint JSON invalido: `Err`, sin `bdpacks/bad_bp` y sin blueprint en `packs/worlds/`.

---

## 3. Compuerta de verificacion (offline)

Entorno:

```powershell
$env:CARGO_TARGET_DIR = "$env:TEMP\bdr-target"
$env:CARGO_HOME = "C:\IA\rust\cargo"
$env:CARGO_NET_OFFLINE = "true"
```

### 3.1 `cargo fmt --check`

```
exit 0
```

### 3.2 `cargo clippy --offline --all-targets -- -D warnings`

```
    Checking bedrock_android_core v0.2.0
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 6.96s
exit 0  (0 warnings)
```

### 3.3 `cargo test --offline --lib -- --test-threads=12`

```
test result: ok. 245 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.54s
exit 0
```

Incluye los 5 tests nuevos; los 2 ignored son los gates de entorno Windows ya existentes.

### 3.4 `cargo test --offline --test multi_bot_village_house_e2e`

```
running 1 test
test multi_bot_squad_stays_together_finds_village_equips_light_armor_gathers_and_builds_wooden_house ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
exit 0
```

### 3.5 Extra: `cargo check --offline --all-targets`

```
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 10.34s
exit 0
```

---

## 4. Estado del arbol

```
 M rust-core/src/bdpack.rs
 M rust-core/src/dimensions.rs
 M rust-core/src/json_packs.rs
 M rust-core/src/runtime/world_io.rs
 M rust-core/src/storage.rs
 M rust-core/src/world.rs
?? AUDITORIA_BEDROCKDROID_RS_2026-12-07.txt
```

- Sin cambios en Kotlin/Android (`app/` intacto), sin tocar `BiometricAuthManager.kt`.
- Sin commit (pendiente para el cierre de fases).
- Sin recompilar APK (Fase 9).

---

## 5. Incidente y limpieza

Durante la revision previa se ejecuto `rust-analyzer diagnostics .` para medir su coste; ese proceso creo `rust-core/target/` (292 MB, 16:36-16:41). Se detecto en la revision de cierre y **se elimino**. Todas las compuertas de esta fase usaron `%TEMP%\bdr-target`.

Verificacion final: `rust-core/target` no existe.

---

## 6. Pendiente para fases siguientes

### Fase 8 - endurecer NaN residual en `world.rs` (opcional, no bloquea Fase 7)

Dos campos de `TerrainBlueprint` todavia aceptan `NaN` sin acotarse:

- `cave_threshold`: `f32::NAN.clamp(0.05, 0.99)` devuelve `NaN` (no paniquea ni causa OOM). Efecto: `noise > NaN` siempre es `false`, asi que las cuevas quedan desactivadas.
- `tree_chance`: `NaN.clamp(0.0, 1.0)` devuelve `NaN`; al castear `(NaN * 100.0).round() as u64` el cast saturante da `0`, asi que no se generan arboles.

Verificado empiricamente con `rustc 1.100.0` (sin tocar el repo): `cave_nan=true`, `clamp_nan=true`, `tree_pct=0`, `freq=0.001`.

Blindaje propuesto (mismo patron que B-01):

```rust
let cave_threshold = if bp.terrain.cave_threshold.is_finite() {
    (bp.terrain.cave_threshold as f32).clamp(0.05, 0.99)
} else {
    0.72 // default historico
};
let tree_chance = if bp.terrain.tree_chance.is_finite() {
    bp.terrain.tree_chance.clamp(0.0, 1.0)
} else {
    0.45 // default de TerrainBlueprint
};
```

Test sugerido en Fase 8: blueprint con `cave_threshold = f64::NAN` y `tree_chance = f64::NAN` compila con `cave_threshold == 0.72` y `tree_chance_pct == 45`, sin panico.

Nota: `continent_freq` no requiere cambio; `f64::max(NaN, 0.001)` devuelve `0.001`.

### Fase 9 - conectar el aviso de blueprint a la UI

- Exponer `last_blueprint_parse_warning()` en `WorldsAdminScreen`.
- **Invocar `clear_blueprint_parse_warning()` al inicio de cada recarga/seleccion de mundo**, no solo al corregir el JSON. Si no, un aviso viejo queda pegado en pantalla tras arreglar el archivo, porque el estado global solo se sobrescribe en el siguiente error.
- Ruta de enlace: `reload_world_stores` -> `frozen_blueprint_for_world` -> `load_world_blueprint` (warning), y `select_active_pack` -> `reload_active_packs` (warning).

### Otros

- Evaluar si conviene convertir el audit de `unwrap` de `wiring-auditor` en gate de CI (hoy es script manual).
- Commit de esta fase cuando se cierre el bloque.
