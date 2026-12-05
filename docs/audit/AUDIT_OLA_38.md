# Auditoría — Ola 38 (Experimental · Gameplay Exclusivo, 0 IA/LLM)

## Commit principal
- `2ce6665` — `feat(experimental): implement Olas 36-38 /lab isolation, BLAKE3 CAS, Vesta, RetroForge STUN/Ed25519/FEC, 2-bot QA harness, WFC, Tactical AI, rstar claims, LivingWorld, and PartyMode`

## Archivos implicados
- `rust-core/Cargo.toml` (`rstar = "0.12"`)
- `rust-core/src/wfc_dungeons.rs`
- `rust-core/src/tactical_ai.rs`
- `rust-core/src/claims_rstar.rs`
- `rust-core/src/living_world.rs`
- `rust-core/src/party_mode.rs`
- `rust-core/src/runtime.rs`
- `rust-core/src/lib.rs` (exportación JNI `pushSensorTelemetry`)

## Cobertura implementada verificada (100% determinista / 0 LLM)
1. **Mazmorras Modulares WFC (`wfc_dungeons.rs`)**
   - Generador Wave Function Collapse con semilla determinista para mallas modulares conectadas (`stamp_wfc_dungeon`) + poblamiento automático de cofres con botín.
2. **Mobs y Jefes Tácticos por Behavior Trees + Utility AI (`tactical_ai.rs`, `runtime.rs`)**
   - Árboles de comportamiento (`BehaviorNode`), evaluación de utilidad (`score_tactical_utilities`) y coordinación de escuadra (`TacticalSquadCoordinator`) para flanqueo y retirada táctica de mobs hostiles sin llamadas externas.
3. **Zonas y Claims espaciales 3D con `rstar` (`claims_rstar.rs`, `runtime.rs`)**
   - `ClaimsIndex` respaldado por R-Tree (`rstar::RTree<ClaimRegion>` con `AABB<[i32; 3]>`) para consultas O(log N) de solapamiento, comando `/claim`, gestión de confianza (`trust`) y reglas de PvP/protección de rotura/colocación de bloques.
4. **Mundo Vivo (`living_world.rs`, `runtime.rs`)**
   - `LivingWorldState`: ciclos estacionales con multiplicadores de crecimiento agrícola, reputación del jugador y prosperidad/caravanas de facciones avanzadas por ciclo diario.
5. **Modo Fiesta por Acelerómetro (`party_mode.rs`, `runtime.rs`, `lib.rs`)**
   - `PartyModeEngine` consumiendo telemetría `(ax, ay, az, timestamp_ms)` desde Android SensorManager vía JNI `pushSensorTelemetry`, detectando sacudidas sobre umbral gravitacional con cooldown anti-spam y broadcast in-game.

## Pruebas unitarias
- `wfc_dungeons.rs`: `wfc_dungeon_generates_connected_layout_and_stamps_blocks_and_loot`
- `tactical_ai.rs`: `tactical_bt_and_utility_ai_coordinate_flanks_and_retreat`
- `claims_rstar.rs`: índice R-Tree 3D, solapamiento, trust y PvP arena
- `living_world.rs`: progresión estacional y reputación de facciones
- `party_mode.rs`: `party_mode_detects_accelerometer_shake_with_cooldown`
- `runtime.rs`: `ola36_37_38_lab_isolation_vesta_claims_and_party_mode_wire_cleanly`
