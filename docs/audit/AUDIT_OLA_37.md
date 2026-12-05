# Auditoría — Ola 37 (Experimental · Multijugador RetroForge)

## Commit principal
- `2ce6665` — `feat(experimental): implement Olas 36-38 /lab isolation, BLAKE3 CAS, Vesta, RetroForge STUN/Ed25519/FEC, 2-bot QA harness, WFC, Tactical AI, rstar claims, LivingWorld, and PartyMode`

## Archivos implicados
- `rust-core/Cargo.toml` (`ed25519-dalek = { version = "2.1", features = ["rand_core"] }`, `[[bin]] name = "qa_harness"`)
- `rust-core/src/retroforge.rs`
- `rust-core/src/mesh_tunnel.rs` (`FRAME_KIND_FEC_SHARD = 0x04`)
- `rust-core/src/runtime.rs` (`host_world_policy`, JNI `get_retroforge_policy_json` / `set_retroforge_policy_json`)
- `rust-core/src/bin/qa_harness.rs`

## Cobertura implementada verificada
1. **STUN RFC 5389 y detección NAT (`retroforge.rs`)**
   - `build_stun_binding_request`, `build_stun_binding_response` y `parse_stun_binding_response` con decodificación de `XOR-MAPPED-ADDRESS` (IPv4 e IPv6) y `MAPPED-ADDRESS` + clasificación `NatReachability`.
2. **Despair / Discovery autenticado con Ed25519 (`retroforge.rs`)**
   - `sign_disco` y `verify_disco` sobre `DiscoBeacon` validando llave pública `ed25519-dalek` y ventana anti-replay de reloj (`DISCO_MAX_SKEW_SECS = 120s`).
3. **FEC XOR sobre UDP y túnel Noise (`retroforge.rs`, `mesh_tunnel.rs`)**
   - `encode_fec_xor_group`, `FecXorPacket` y `FecXorDecoder` capaces de reconstruir un datagrama perdido por grupo sin reenvío TCP.
   - Multiplexación en `mesh_tunnel.rs` mediante `FRAME_KIND_FEC_SHARD = 0x04`.
4. **HostWorldPolicy & Nodos Ayudantes (`retroforge.rs`, `runtime.rs`)**
   - `HostWorldPolicy` (cuotas por peer, whitelist/blacklist de pubkeys Ed25519, control de acceso a nodos ayudantes).
   - Roles `HelperRole::{None, ChunkHelper, RelayHelper}` y validación criptográfica `DelegatedChunkResult::verify_digest()` con BLAKE3.
5. **Harness QA NDJSON de 2 bots (`src/bin/qa_harness.rs`)**
   - Escenario completo offline (`BotAlpha` y `BotBeta`) emitiendo eventos estructurados NDJSON verificando STUN, `verify_disco`, recuperación FEC XOR, Vesta, `/lab`, hibernación, CAS BLAKE3, watchdog térmico, WFC, Claims `rstar`, Tactical AI, LivingWorld y PartyMode.

## Pruebas unitarias y QA
- `retroforge.rs`: `stun_binding_ed25519_verify_disco_fec_and_policy_work`
- `mesh_tunnel.rs`: `retroforge_fec_shard_multiplexes_inside_noise_tunnel`
- `bin/qa_harness.rs`: ejecutable en CI vía `cargo run --bin qa_harness`
