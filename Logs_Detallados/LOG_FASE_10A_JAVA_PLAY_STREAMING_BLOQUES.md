# LOG FASE 10A - Streaming dinámico de chunks y bloques Java 1.21.4 (proto 769)

- **Fecha**: 2026-12-07
- **Repo**: `C:\IA\bedrockdroid-rs-android-arm64` (main)
- **Modo**: offline (`CARGO_TARGET_DIR=%TEMP%\bdr-target`, `CARGO_NET_OFFLINE=true`)
- **Alcance**: solo Rust. Sin Kotlin, sin APK, sin commit.
- **Referencia de protocolo**: `PrismarineJS/minecraft-data` `data/pc/1.21.4/protocol.json` (consultado online; los builds siguen offline).

---

## 1. Verificación de packet IDs (1.21.4 / 769)

| Paquete | ID | Campos |
|---|---:|---|
| Clientbound `acknowledge_player_digging` (BlockChangedAck) | 0x05 | `sequenceId: VarInt` |
| Clientbound `block_change` (BlockUpdate) | 0x09 | `position: i64`, `type: VarInt` |
| Clientbound `unload_chunk` (ForgetLevelChunk) | 0x22 | **`chunkZ: i32 BE`, `chunkX: i32 BE`** |
| Clientbound `update_view_position` (SetChunkCacheCenter) | 0x58 | `chunkX: VarInt`, `chunkZ: VarInt` |
| Clientbound `spawn_position` (SetDefaultSpawnPosition) | 0x5b | `position: i64`, `angle: f32` |
| Serverbound `block_dig` (PlayerAction) | 0x27 | `status`, `location`, `face: i8`, `sequence` |
| Serverbound `held_item_slot` (SetCarriedItem) | 0x33 | `slotId: i16` |
| Serverbound `block_place` (UseItemOn) | 0x3c | `hand`, `location`, `direction`, 3x cursor, 2 bool, `sequence` |

Se corrigieron dos IDs que estaban mal en el codigo previo:
- `build_set_chunk_cache_center_packet`: 0x57 (Camera) -> **0x58**.
- `build_set_default_spawn_position_packet`: 0x5a (SetCursorItem) -> **0x5b**.

`unload_chunk` usa `chunkZ` antes de `chunkX` (confirmado en la especificacion 769).

---

## 2. Cambios

### 2.1 `bridge.rs`
- `unpack_java_block_pos(packed) -> (i32,i32,i32)` con extension de signo 26/26/12.
- `UnifiedEvent::BlockUpdate` agrega `origin: ClientEdition` para filtrar ecos.
- Constructores Bedrock actualizados (`runtime.rs` x2, `commands.rs`, `tick_loop.rs` x2).

### 2.2 `java_proto.rs`
- Spawn dinamico: `current_world_spawn_y()` para `SynchronizePlayerPosition`,
  `SetDefaultSpawnPosition`, `JavaPlayerInfo`, `OnlinePlayerSnapshot` y `PlayerJoin`.
- Streaming:
  - `radius = view_distance.clamp(2,6)`, `center_cx/cz`, `loaded_chunks`, `pending_chunks`,
    `pending_set`.
  - Al cambiar de chunk en `MovePlayerPos(0x1c)`/`MovePlayerPosRot(0x1d)`:
    `UpdateViewPosition(0x58)`, poda de pendientes, encolado del cuadrado ordenado por
    distancia y `UnloadChunk(0x22)` para chunks a mas de `radius+1`.
  - Cada `LevelChunkWithLight(0x28)` enviado se inserta en `loaded_chunks`.
- Romper: `PlayerAction(0x27)` status 0/2, `y in -63..=319`, alcance <= 8,
  `world_store().set_block(air)`, invalidacion de cache, `light_engine` (orden world -> light),
  `BlockUpdate(0x09)` + `BlockChangedAck(0x05)` y publicacion en el bus (origin Java).
- Colocar: `UseItemOn(0x3c)` con desplazamiento por `face`, validacion de altura/alcance/AABB
  del jugador y paleta de 9 bloques (`SetCarriedItem 0x33`, slot 0..=8): cobblestone,
  oak_planks, dirt, stone, glass, oak_log, sandstone, bricks, torch.
- El bus Java solo reenvia `BlockUpdate` con `origin == Bedrock` (evita eco del propio cambio).

### 2.3 Bedrock (`runtime/tick_loop.rs`)
- El subscriber de `cross_play_bus()` ahora reenvia `BlockUpdate` con `origin == Java`
  como `UpdateBlock` a los clientes Bedrock. Bedrock ya difundia los suyos, por eso el filtro.

---

## 3. Tests nuevos

1. `bridge::tests::pack_and_unpack_java_block_pos_roundtrips_negative_coords`
   (positivos, negativos y extremos `-64/319/±300000`).
2. `java_proto::tests::java_dynamic_chunk_streaming_loads_new_chunks_and_forgets_distant`
   (login real por TCP, 9 chunks iniciales, `MovePlayerPos` a cx=10, `0x58`, chunks nuevos
   fuera del 5x5 y `0x22` al alejarse).
3. `java_proto::tests::java_break_and_place_block_updates_world_store_and_publishes_cross_play_event`
   (rompe y coloca en sesion Play; verifica `world_store`, `0x05`+`0x09` y
   `UnifiedEvent::BlockUpdate` en el bus; restaura el mundo al final).

Nota de test: los dos tests de sesion corren con runtime multi-hilo y serializan con
`GLOBAL_WORLD_TEST_MUTEX` (allow `await_holding_lock` documentado). El deadline es 90 s
porque el build de chunks en debug (~1.4 s/chunk) es el cuello de botella.

---

## 4. Compuerta (offline)

```
cargo fmt --check                                              -> 0
cargo clippy --offline --all-targets -- -D warnings            -> 0
cargo clippy --offline --no-default-features \
             --features mesh-client-only --all-targets -D      -> 0
cargo test --offline --lib -- --test-threads=12                -> 256 passed; 0 failed; 2 ignored (15-27 s, 3 pasadas estables)
cargo test --offline --no-default-features \
             --features mesh-client-only --lib                 -> 12 passed; 0 failed
cargo test --offline --test multi_bot_village_house_e2e        -> 1 passed; 0 failed
rust-core/target                                               -> False
```

---

## 5. Notas / fuera de alcance

- `build_teleport_entity_packet` sigue usando `0x20` (`sync_entity_position`, deltas) en vez
  de `0x77` (`entity_teleport`). No se toco en 10A; revisar en 10B/paridad Java.
- `spawn_entity` (0x01) tiene un layout antiguo; tampoco entra en 10A.
- El chunk inicial de Java se sigue construyendo desde `ChunkStore` real (no plantilla fija).
- Sin commit y sin rebuild de APK (se hara al cerrar 10B).

- El test existente `corrupt_world_blueprint_records_warning...` ahora toma `GLOBAL_WORLD_TEST_MUTEX`:
  era la fuente de flakiness al limpiar el aviso global en paralelo con los tests de packs.
- Se conservaron los tests previos de `bridge` (no se borro ninguno) y se agregaron los nuevos.


--------------------------------------------------------------------------------
6. CORRECCIONES POST-REVISION (3 bugs reales)
--------------------------------------------------------------------------------
1) Cross-Java: dos clientes Java no veian los bloques del otro.
   - `UnifiedEvent::BlockUpdate` agrega `source_entity_id: Option<u64>`.
   - Bedrock publica `None`; Java publica `Some(entity_id)`.
   - El handler Java reenvia a los demas cuando `source_entity_id != Some(entity_id)`
     (antes filtraba por `origin == Bedrock`, descartando tambien a Java B).
   - `tick_loop` sigue reenviando a Bedrock solo `origin == Java`.

2) Acciones rechazadas dejaban bloques fantasma.
   - Break rechazado (status 1 cancel-dig, `y = -64`, fuera de alcance) responde
     `BlockChangedAck(0x05)` con el sequence y `BlockUpdate(0x09)` con el estado real
     del `world_store` (resync), sin mutar.
   - Place rechazado (off-hand, cara invalida, destino ocupado, fuera de alcance,
     colision con el jugador) hace lo mismo sobre el bloque destino/clicado.

3) `UseItemOn` ahora valida:
   - Solo coloca con `hand == 0` (off-hand solo ack+resync, evita doble colocacion).
   - `face` debe estar en `0..=5` (antes `_` sobrescribia el bloque clicado).
   - El destino debe ser aire/reemplazable (aire, agua, lava, short_grass,
     tallgrass, snow_layer) antes de `set_block`.

Test extendido: tras romper/colocar verifica tambien que un break en `y=-64` devuelve
Ack (seq 79) + resync y NO muta el mundo.

Nota no implementada (10B): `apply_java_block_change` no dispara evaluacion Redstone
ni vibraciones Sculk como `apply_block_place_in_dim`/`apply_block_break_in_dim` de
Bedrock. Un jugador Java puede colocar bloques que no energizan circuitos.

Compuerta final (2 pasadas estables):
  fmt 0; clippy server/client --all-targets 0; tests 256 passed / 2 ignored
  (28-31 s); client 12 passed; e2e 1 passed; rust-core/target False.
