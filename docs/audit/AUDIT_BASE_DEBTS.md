# Auditoría — Deudas Base (Ola 30) + Catálogo Canónico y Almacenamiento Multi-Dimensión

## Resumen de commits
- `c34d58f` — `fix(base): resolve crypto, upnp, mesh rekey/mux, java rsa/cfb8, and runtime lock/bypass debts` (6 archivos, +1221 / -304)
- `7d017ea` — `refactor(catalog,storage): unify canonical item_catalog IDs and multi-dim waterlog/incremental LevelDB storage` (17 archivos, +1797 / -445)

## Hallazgos resueltos (Deuda Técnica Ola 30)
1. **Criptografía & RNG (`auth_online.rs`, `mesh_tunnel.rs`, `Cargo.toml`)**
   - Eliminada generación de llaves/nonces con relojes o contadores débiles; habilitado `rand_core` (`getrandom`) CSPRNG del SO y firma/intercambio X25519/P-384 + Noise IKpsk2 con `snow` y `x25519-dalek`.
2. **UPnP IGD & NAT (`net/upnp_nat.rs`)**
   - Resolución real de `controlURL` SOAP en SSDP, envío de `AddPortMapping` UDP/TCP y detección de rangos privados y CGNAT (`100.64.0.0/10`).
3. **Túnel Mesh (`mesh_tunnel.rs`)**
   - Ventana anti-replay de 64 bits, rotación automática de llaves (`rekey`) con periodo de gracia para paquetes en vuelo y multiplexación `FRAME_KIND_*` (`0x01..0x03`).
4. **Java Protocol (`java_proto.rs`)**
   - Descifrado PKCS#1 v1.5 RSA (`rsa` + `sha1`) en Encryption Response `0x01` y cifrado de flujo AES/CFB8 (`aes` + `ctr` + CFB8 shift register) + compresión zlib simétrica.
5. **Locking & Runtime (`runtime.rs`)**
   - Resuelto orden de locks sin deadlocks (nunca retener `peers()` al adquirir locks de mundo/entidades/WASM) y removido bypasses de login/validación.
6. **Catálogo Canónico Unificado (`item_catalog.rs`, 771 líneas)**
   - Consolidación de **351 constantes únicas** (`UniqueIDs = 351`, **0 duplicados de ID**, **0 duplicados de nombre**) alineadas con `VANILLA_ITEM_REGISTRY_ZLIB_B64` (`0xa2`) de v2225 (`1.26.60`).
7. **Persistencia Multi-Dimensión + Waterlogging (`leveldb_store.rs`, `world.rs`)**
   - Claves `encode_waterlog_key`, guardado incremental de chunks sucios (`save_dirty_dimension_chunks`), y aislamiento de overrides por dimensión (Overworld, Nether, End).

## Evidencia de pruebas unitarias declaradas
- `java_proto.rs`: handshakes RSA/CFB8 y codecs Java Edition.
- `mesh_tunnel.rs`: `noise_ikpsk2_handshake_and_replay_window`, `automatic_rekey_preserves_inflight_packets_during_grace_window`, `nm2_relay_and_mesh_invite_roundtrip`.
- `net/upnp_nat.rs`: `detects_carrier_grade_nat_range`, `parses_igd_control_url_and_builds_soap_port_mappings`.
- `leveldb_store.rs`: `waterlog_keys_and_incremental_dirty_chunk_flush_roundtrip`, `bds_v8_v9_subchunk_and_mcworld_zip_roundtrip_and_rejects_traversal`.
- `runtime.rs`: `wasm_dispatch_tick_calling_get_and_set_block_does_not_deadlock`.

## Verificación estática local
- Paridad de delimitadores `.rs`: **0 errores**.
- Colisiones en `item_catalog.rs`: **0** (351 constantes / 351 IDs únicos).
- Nota de compilación: `rustc`/`cargo` no están instalados en el sandbox; la compilación nativa y `cargo test` se ejecutan en CI (`android-rust-ci.yml`).
