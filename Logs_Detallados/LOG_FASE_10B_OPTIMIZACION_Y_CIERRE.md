# LOG FASE 10B - Optimización, bdpack base y cierre Release

- **Fecha**: 2026-12-07
- **Repo**: `C:\IA\bedrockdroid-rs-android-arm64` (main)
- **Modo**: offline (`CARGO_TARGET_DIR=%TEMP%\bdr-target`, `CARGO_NET_OFFLINE=true`, Gradle `--offline --no-daemon`)
- **Alcance**: Rust + Android + docs + APKs Release. Sin commit.

---

## A. Pulidos de Fase 10A

### A1. Paleta hotbar con props NBTX exactas
- `JAVA_HOTBAR_SPECS` define las 9 entradas con sus props reales:
  - `oak_log` -> `pillar_axis="y"`
  - `torch` -> `torch_facing_direction="top"`
  - resto sin props.
- `block_catalog.rs` ya no duplica `state_id` java: las variantes con props se
  registran como **alias hash->java_state** en `CanonicalBlockMap` (bridge.rs), evitando
  romper `je_to_be` y los tests de unicidad del catalogo.
- Test: `java_hotbar_blocks_roundtrip_distinct_non_stone_java_states` (9 estados > 0,
  distintos, y solo el slot de stone cae a 1).

### A2. Cross-play multi-Java sin eco
- `UnifiedEvent::BlockUpdate` ahora lleva `actor_entity_id: Option<u64>`
  (Bedrock `None`, Java `Some(entity_id)`).
- El subscriber Java reenvia cuando `actor_entity_id != Some(entity_id_u64)`.
- `tick_loop` reenvia a Bedrock solo `origin == ClientEdition::Java`.

### A3. Antighost y mano
- `UseItemOn`: solo coloca con `hand == 0`; con `hand != 0` responde unicamente
  `BlockChangedAck (0x05)`.
- Rechazos de `PlayerAction`/`UseItemOn` (y=-64, fuera de alcance, AABB, cara invalida,
  destino ocupado) responden `BlockUpdate (0x09)` con el bloque real de `world_store`
  + `BlockChangedAck (0x05)` con el `sequence`.

---

## B. Recorte de `material-icons-extended` (D-05b)

- Auditoria: **0 imports** `androidx.compose.material.icons.*` en `app/src/main`,
  `server` y `client`. La app ya usa `BedrockIcons` (36/36 iconos definidos, ninguno
  huerfano).
- Eliminada la dependencia `androidx.compose.material:material-icons-extended`;
  se mantiene `material-icons-core`.
- Compilacion server/client Debug+Release correcta sin referencias huerfanas.

Tamanos (antes Fase 9 -> ahora 10B):

| APK | Antes (B) | Ahora (B) | Delta |
|---|---:|---:|---:|
| server debug | 33,816,933 | 33,835,573 | +18,640 |
| server release | 10,061,616 | 10,080,152 | +18,536 |
| client debug | 25,902,909 | 25,902,797 | -112 |
| client release | 2,663,522 | 2,679,690 | +16,168 |

El delta ~0 confirma que el artefacto extended no aportaba clases al APK (no habia
referencias); el pequeno aumento viene del codigo Rust nuevo de 10A/10B.

---

## C. `.bdpack` base y `embedded-registries`

- `bdpack-tool` (default/server-full) genera e inspecciona en `%TEMP%`:
  - `base.bdpack` = **26,369 B**, `size_bytes` descomprimido 129,028, 7 entradas,
    `sha256_verified: true` (`aaaffc92cd64...eb3a`).
- `embedded-registries` sigue ACTIVADO por defecto:
  `default = ["server-full", "embedded-registries"]` (el APK comunitario funciona
  plug-and-play).
- Compilacion con el perfil sin registros embebidos:
  `cargo check --offline --lib --no-default-features --features server-full` -> OK.
  Se marcaron con `cfg_attr(not(feature = "embedded-registries"), allow(dead_code))`
  las 3 constantes zlib y `decode_zlib_b64_bytes` para dejar 0 warnings.
- Ahorro medido en `.so` server (NDK release):

| Perfil | `.so` bytes |
|---|---:|
| server-full + embedded | 7,993,328 |
| server-full sin embedded | 7,958,128 |
| Ahorro | **35,200 B (~34.4 KiB)** |

- `README.md`: fusionada la vineta de flavors (solo existia una duplicada en el texto
  previo) y anotado que el almacen LevelDB es propio en Rust, sin `libleveldb.so`.

---

## D. Compuerta completa y Release

### Rust (ambos perfiles)

```
cargo fmt --check                                              -> 0
cargo clippy --offline --all-targets -- -D warnings            -> 0
cargo clippy --offline --no-default-features \
             --features mesh-client-only --all-targets -D      -> 0
cargo test --offline --lib -- --test-threads=12                -> 257 passed; 0 failed; 2 ignored
cargo test --offline --no-default-features \
             --features mesh-client-only --lib                 -> 12 passed; 0 failed
cargo test --offline --test multi_bot_village_house_e2e        -> 1 passed
cargo deny --offline check licenses                            -> licenses ok
```

Suite ejecutada dos veces con 12 hilos: estable (257/257).

### NDK ARM64 + ELF 16 KB

```
cargo ndk ... -o app/src/server/jniLibs build --release --locked
  -> 7,993,328 B (7.62 MiB)
cargo ndk ... -o app/src/client/jniLibs build --release --locked \
  --no-default-features --features mesh-client-only
  -> 1,221,152 B (1.16 MiB)
```

Ambos: 4/4 segmentos `LOAD` con `Align 0x4000`; `NEEDED` solo `liblog/libdl/libm/libc`
(sin `libleveldb`).

### Android

```
gradle :app:testServerDebugUnitTest :app:testClientDebugUnitTest \
       assembleDebug assembleRelease --offline --no-daemon
  -> BUILD SUCCESSFUL (4m 20s)
Kotlin tests server/client -> 21 + 21, 0 failures
apksigner verify (server/client release) -> Verifies
zipalign -c -P 16 4 (4 APKs)             -> 0,0,0,0
```

Contenido nativo: cliente solo `libbedrock_android_core.so` (1.16 MB); servidor
`libbedrock_android_core.so` (7.62 MB), sin LevelDB externo.

### Drive (solo Release)

| Archivo | Bytes | SHA-256 |
|---|---:|---|
| `BedrockDroid-Server-v0.21.1.apk` | 10,080,152 | `C2A2C9FB979A157B80B06D6CEB0B361D70DE0CA4CAECCA2C0698C3DA002EA3DF` |
| `BedrockDroid-MeshClient-v0.21.1.apk` | 2,679,690 | `5044D0740334582D6C23A98F3CCA126EBBDAEBCCC16618C1C884F502A55DEC24` |

`rust-core/target` no existe.

---

## E. Notas

- Los tests de catalogo (`catalog_has_over_500/900...`) se mantenian en verde al no
  duplicar `state_id`: los props obligatorios son alias en `CanonicalBlockMap`.
- Sin commit (auditoria de cierre de Fase 10 pendiente).
- Redstone/Sculk desde Java sigue sin evaluarse (nota de 10A), fuera de 10B.

--------------------------------------------------------------------------------
F. Correcciones de cierre (notas menores)
--------------------------------------------------------------------------------
- PlayerAction 0x27: el resync de rechazo ahora se limita a `(0..=2).contains(&status)`.
  Los status 3/4/5 (drop/swap de items, location (0,0,0), sequence 0) ya no generan
  un BlockUpdate espurio.
- README: encabezado actualizado a "Fases 1-10 + Ola 49".
- Rebuild final del servidor tras el cambio:
  - `.so` 7,993,328 B, 4/4 LOAD 0x4000.
  - APK server release 10,080,152 B, firmado y zipalign 16 KB.
  - APK client release 2,679,690 B (sin cambios; java_proto no entra al perfil slim).
  - SHA-256 finales:
    * Server:     D7B73F5F1B0FCC58CF4EC34EBC6423B84615B996B695B2C50B8CDF19557EDE29
    * MeshClient: 5044D0740334582D6C23A98F3CCA126EBBDAEBCCC16618C1C884F502A55DEC24
- NOTA_MAESTRA sigue en Google Docs (puntero .gdoc): requiere actualizacion manual
  (HEAD de fase 10, 257 tests server / 12 client, .so 7.99/1.22 MB, APKs 10.08/2.68 MB).

--------------------------------------------------------------------------------
G. Fix de riesgo runtime en BedrockIcons.Hub (post-review)
--------------------------------------------------------------------------------
- `Hub` era el unico icono con flags de arco SVG pegados (`a2 2 0 100 4 ...`).
  Como `BedrockIcons` usa `addPathNodes(...)` en `by lazy`, un parser estricto podia
  lanzar `IllegalArgumentException` al abrir pantallas que lo usan (Panel).
- Path reescrito con flags explicitos:
  `a2 2 0 1 0 0 4 2 2 0 0 0 0 -4z` (los tres circulos).
- Test nuevo `app/src/test/.../ui/BedrockIconsTest.kt`: instancia los 36 iconos,
  valida 24x24 dp / viewport 24 y que tengan nodos (0 IllegalArgumentException).

Rebuild y resellado:
  Kotlin tests server/client -> 22 + 22, 0 failures
  apksigner -> OK; zipalign -c -P 16 4 -> 0,0,0,0
  SHA-256 finales:
    Server     BA2BBA7A77DC73D4C31688032B1600D1E5D19192CC7BC5965A4B0AACB4D4A2DD
    MeshClient E3F014ED426C6C834493785CD9B7A7EFD3013B6E805992DC168F5E0D8DE60690
  (mismos bytes que el corte anterior; el cambio es de contenido de path/firma)
