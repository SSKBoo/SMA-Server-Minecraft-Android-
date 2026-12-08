# LOG FASE 8 - Paridad de Generadores, Spawn Seguro y Validacion de Bloques

- **Fecha**: 2026-12-07
- **Repositorio**: `C:\IA\bedrockdroid-rs-android-arm64`
- **Rama**: `main` (base `7e42f48` + Fase 7 sin commitear)
- **Modo**: offline (`CARGO_NET_OFFLINE=true`)
- **Target dir**: `$env:TEMP\bdr-target` (nunca `rust-core/target`)
- **Alcance**: solo Rust. Sin Kotlin/Android, sin borrar archivos/tests/logs, sin APK, sin commit.

---

## 1. B-03 - Validacion de bloques y propiedades NBTX (`block_catalog.rs`, `world.rs`)

### 1.1 Catalogo consultable

`block_catalog.rs` ahora registra cada nombre que entra al catalogo y expone:

- `pub fn is_known_block_name(name: &str) -> bool`
  - Construye el catalogo una sola vez (`OnceLock<()>`), con cache en `Mutex<Option<HashSet<String>>>`.
  - Acepta ademas `EXTRA_ENGINE_BLOCKS`: 92 nombres que el motor usa en `world.rs`/`redstone.rs`/`dimensions.rs`/`physics.rs` y que no estaban en `build_canonical_block_pairs` (escaleras/losas legacy, `redstone_wire`, `unlit_redstone_torch`, `flowing_water`, etc.).
- `record_block_name()` se llama en los 8 puntos de construccion (core, agua/lava, survival, escaleras, losas, puertas, cultivos y `push_unique`), sin duplicar tablas.

### 1.2 Resolucion con validacion y props por defecto

`world.rs::resolve_blueprint_block_id`:

1. Normaliza (`trim`, minusculas, prefijo `minecraft:` si falta namespace).
2. `air`/vacio -> `air_id`.
3. `water`/`flowing_water` -> `liquid_depth=0`; idem `lava`.
4. Si el nombre no esta en el catalogo: `log::warn!` con el nombre original y devuelve `minecraft:stone` (nunca aire ni hash huerfano).
5. Si existe: aplica `blueprint_default_props()`:
   - `pillar_axis="y"`: troncos (`*_log`, `*_stem`, `*_wood`, `*_hyphae`, `stripped_*`), `deepslate`, `basalt`, `polished_basalt`, `smooth_basalt`, `quartz_pillar`, `hay_block`, `bamboo_block`, `stripped_bamboo_block`.
   - Losas (`*_slab` y `stone_block_slab*`): `minecraft:vertical_half="bottom"`.
   - Escaleras (`*_stairs`): `weirdo_direction=0`, `upside_down_bit=0`.
   - Resto: sin props (compatible con los hashes actuales del motor).

### 1.3 Blindaje NaN residual

En `CompiledOverworldBlueprint::from_blueprint`:

- `tree_chance`: si `!is_finite()` -> `0.45`; si no, `clamp(0.0, 1.0)`.
- `continent_freq`: si `!is_finite()` -> `0.008`; si no, `max(0.001)`.
- `cave_threshold`: si `!is_finite()` -> `0.72`; si no, `clamp(0.05, 0.99)`.

---

## 2. D-01 - Spawn seguro dinamico (`world.rs`, `storage.rs`, `runtime.rs`, `runtime/session_dispatch.rs`, `runtime/world_io.rs`)

### 2.1 API de superficie

- `WorldGenerator::spawn_surface_y(&self, x, z) -> i32` (default `63`).
- `FlatSpawnGenerator` -> `Self::SURFACE_Y` (63).
- `OverworldGenerator` -> `self.surface_y(x, z)`.
- `ChunkStore::spawn_surface_y(x, z)` delega al generador.

### 2.2 Congelamiento y `LevelDat`

`storage.rs::create_world_bundle`:

1. Carga/congela el blueprint primero y le fija la semilla.
2. `surface_y = crate::runtime::world_io::surface_y_for_blueprint(Some(&bp), Some(seed))`.
3. `LevelDat.spawn_y = surface_y + 1` (y `spawn_x/z = 0`), luego guarda `level.dat` y el blueprint.

Resultados: Overworld por defecto sigue en `spawn_y = 64` (superficie 63); Superflat de 4 capas desde `-64` da superficie `-61` y `spawn_y = -60`.

### 2.3 Runtime

Nuevo `runtime/world_io.rs`:

- `surface_y_for_blueprint(bp, seed)` construye el store sin generar chunks.
- `current_world_spawn_y()` lee `LevelDat.spawn_y` del mundo activo; si no hay mundo, `64`; si falta `level.dat`, congela/usa el blueprint y calcula superficie + 1.

Uso:

- `StartGamePacket`: `default_spawn_block_position.y = spawn_y - 1`; posicion de ojos `spawn_y + PLAYER_EYE_HEIGHT`; log con la altura real.
- `SetSpawnPosition` inicial: mismo `spawn_y - 1` (se castea a `u32` porque el encoder aplica ZigZag a `y as i32`, por lo que negativos viajan correctos).
- Respawn: `handle_player_respawn` (sin cama) y `RESPAWN_STATE_SEARCHING` usan `spawn_y + PLAYER_EYE_HEIGHT` del mundo activo.

---

## 3. D-02 - Oceanos y rios reales bajo `sea_level` (`world.rs`)

`OverworldGenerator::surface_y` reescrito:

- Flat/Void se mantienen igual (retorno temprano).
- **El bioma se evalua siempre**; desaparece el `return` temprano que en Amplified/base custom ignoraba `biome_at`.
- Perfil por defecto (preset != Amplified, `height_scale == 1`, `base_height == 61`, `continent_freq == 0.008`): conserva exactamente la tabla historica (incluida la zona de spawn plana en ±4) para no romper tests ni terreno vanilla.
- Perfil custom:
  - Oceanos/rios: `sea_level + offset + ruido`, acotado a `[floor, sea_level - 1]` (nunca iguala ni supera el nivel del mar).
  - Terrestre: `perfil_bioma + (base_height - 61) + 12 * height_scale * ruido`, acotado a `[floor, build_limit - 4]` y con `.max(base_height)` para garantizar que los biomas terrestres se eleven.
- `DeepOcean` usa offset -14; Oceanos -8; River -5 (amplitud 2).

---

## 4. Tests nuevos (3)

| # | Test | Archivo |
|---|---|---|
| 1 | `resolve_blueprint_block_id_validates_and_applies_default_props` | `src/world.rs` |
| 2 | `superflat_world_freezes_spawn_y_and_overworld_keeps_64` | `src/storage.rs` |
| 3 | `amplified_keeps_oceans_and_rivers_below_sea_level` | `src/world.rs` |

Cobertura:

1. `gold_blok` y `bloque_inventado` -> hash de `stone` (ni aire ni hash arbitrario); `gold_block` sin namespace se normaliza; `oak_log`/`deepslate` aplican `pillar_axis=y`; `water` aplica `liquid_depth=0`.
2. Superflat 4 capas: `LevelDat.spawn_y == -60` y `ChunkStore::spawn_surface_y(0,0) == -61`; Overworld normal `spawn_y == 64`.
3. Amplified (76 / 2.35): columnas terrestres `>= 76`; Ocean/DeepOcean/River con superficie `< 62` y `water` en `y == 62` (FrozenOcean admite hielo).

---

## 5. Compuerta de verificacion (offline)

```powershell
$env:CARGO_TARGET_DIR = "$env:TEMP\bdr-target"
$env:CARGO_HOME = "C:\IA\rust\cargo"
$env:CARGO_NET_OFFLINE = "true"
```

### 5.1 `cargo fmt --check`

```
exit 0
```

### 5.2 `cargo clippy --offline --all-targets -- -D warnings`

```
    Checking bedrock_android_core v0.2.0
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.25s
exit 0  (0 warnings)
```

### 5.3 `cargo test --offline --lib -- --test-threads=12`

```
test result: ok. 248 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.52s
exit 0
```

(245 antes de Fase 8 + 3 tests nuevos.)

### 5.4 `cargo test --offline --test multi_bot_village_house_e2e`

```
running 1 test
test multi_bot_squad_stays_together_finds_village_equips_light_armor_gathers_and_builds_wooden_house ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
exit 0
```

### 5.5 `rust-core/target`

```
Test-Path .\target -> False
```

---

## 6. Archivos modificados en Fase 8

```
rust-core/src/block_catalog.rs             (+134)
rust-core/src/world.rs                     (+428/-...)
rust-core/src/storage.rs                   (+127)
rust-core/src/runtime.rs                   (+17)
rust-core/src/runtime/session_dispatch.rs  (+17)
rust-core/src/runtime/world_io.rs          (+118)
```

(`bdpack.rs`, `dimensions.rs` y `json_packs.rs` siguen modificados por Fase 7, sin cambios nuevos aqui.)

- `app/` intacto (0 archivos), `BiometricAuthManager.kt` sin tocar.
- Sin commit y sin APK.

---

## 7. Riesgos residuales y notas para Fase 9

1. **Plantilla de chunks de spawn**: `cached_spawn_chunk_payload()` sigue siendo el payload fijo (piedra hasta 62, dirt en 63). En Superflat con spawn en -60 el cliente recibe ese template para el anillo inicial y puede ver terreno desalineado hasta que lleguen los chunks reales. Corregir en Fase 9/10 generando el anillo desde el `ChunkStore`.
2. **`MIN_SPAWN_SAFE_Y` / `clamp_player_auth_y`**: siguen con el suelo fijo en 64. Hoy solo se usan en tests; si se reactivan en el pipeline de `PlayerAuthInput`, romperian Superflat. Parametrizar por spawn del mundo cuando se use.
3. **Props NBTX**: la tabla cubre troncos, losas y escaleras (las que exigen estado obligatorio en los packs actuales). Cultivos/farmland/snow_layer siguen sin props por defecto; si un blueprint los usa, el hash puede no coincidir con el registro del cliente.
4. **Blueprints con nombres validos pero props no soportadas** (p. ej. `oak_log` con eje X): se fuerzan a `pillar_axis=y`. Es una simplificacion consciente; un `.bdworld.json` no expresa props por ahora.
5. **Cache del catalogo**: `is_known_block_name` construye el catalogo completo la primera vez (~500 entradas) y luego hace lookup O(1) en `HashSet`. Si en el futuro se agregan bloques al catalogo, no hace falta tocar la validacion.
